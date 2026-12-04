//! The agent confirm (FR-RGN-48, FR-MCP-40/41, OQ-MCP-17/18): an agent's job that needs a
//! confirmation (`threshold`, `unknown_cost`, `set_cap`) is approved in the window, never by its
//! caller. `rgn_confirm_request` takes the needs, cost and summary from the core's own estimate
//! cache, emits `rgn:confirm-requested` and waits up to 120 s without the state lock
//! (FR-MCP-18); the window answers with `rgn_confirm_answer`. An approval is held for that
//! estimate id, used once, only by an `origin: "agent"` submit carrying it (FR-RGN-47), and void
//! at the request's timeout or when the spend settings change. The approval from a `set_cap`
//! dialog is recorded at the answer, after that dialog's own spend write, so the write doesn't
//! void it.

use std::collections::HashMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use ulid::Ulid;

use super::estimate::EstimateKind;
use super::spend::{self, Confirmations};
use crate::commands::Ok_;
use crate::core::{Command, Core, State, Validate};
use crate::error::{CoreError, CoreResult, ErrorCode};
use crate::settings::SpendSettings;
use crate::time::Timestamp;

/// How long a request waits for the window, and how long its approval lives (FR-RGN-48).
pub const CONFIRM_TIMEOUT: Duration = Duration::from_secs(120);

/// Event names (spec §9).
pub const EVENT_CONFIRM_REQUESTED: &str = "rgn:confirm-requested";
pub const EVENT_CONFIRM_CLOSED: &str = "rgn:confirm-closed";

/// The window's answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Approved,
    Declined,
}

/// A request's result. `timeout` is a result, not an error: the caller tells it apart from
/// `declined` (pf-mcp's `confirm_declined` / `confirm_timeout`, FR-MCP-41).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Approved,
    Declined,
    Timeout,
}

/// A request waiting for the window (memory only: a restart drops it, which reads as declined).
#[derive(Debug, Clone)]
pub struct Requested {
    pub estimate_id: String,
    pub kind: EstimateKind,
    pub expires: Timestamp,
}

/// A held approval (FR-RGN-48).
#[derive(Debug, Clone)]
struct Approval {
    estimate_id: String,
    kind: EstimateKind,
    confirmations: Confirmations,
    expires: Timestamp,
    /// The spend settings it was given under: any change voids it.
    limits: (Option<f64>, Option<f64>),
}

/// Approvals held for agent submits, and the requests still waiting.
#[derive(Debug, Default)]
pub struct AgentConfirms {
    approvals: Vec<Approval>,
    pub(crate) requests: HashMap<Ulid, Requested>,
}

fn limits(s: &SpendSettings) -> (Option<f64>, Option<f64>) {
    (s.cap, s.threshold)
}

impl AgentConfirms {
    /// The confirmations an agent submit for `estimate_id` carries: a live approval's, else none
    /// (FR-RGN-47: the caller's own confirmations are ignored).
    pub fn confirmations(
        &self,
        estimate_id: &str,
        kind: EstimateKind,
        now: Timestamp,
        spend: &SpendSettings,
    ) -> Confirmations {
        self.approvals
            .iter()
            .rev()
            .find(|a| {
                a.estimate_id == estimate_id
                    && a.kind == kind
                    && now < a.expires
                    && a.limits == limits(spend)
            })
            .map(|a| a.confirmations)
            .unwrap_or_default()
    }

    /// Uses up the approvals for `estimate_id` (an agent job was recorded with it).
    pub fn take(&mut self, estimate_id: &str, kind: EstimateKind) {
        self.approvals
            .retain(|a| !(a.estimate_id == estimate_id && a.kind == kind));
    }

    /// The spend settings changed: every held approval is void.
    pub fn void_all(&mut self) {
        self.approvals.clear();
    }

    fn hold(&mut self, a: Approval, now: Timestamp) {
        self.approvals.retain(|x| now < x.expires);
        self.approvals.push(a);
    }
}

fn unknown_estimate() -> CoreError {
    CoreError::new(
        ErrorCode::UnknownId,
        "no such estimate in this session; estimate again",
    )
    .with_field("estimate_id")
}

// ---------------------------------------------------------------- rgn_confirm_request

/// `rgn_confirm_request` (FR-RGN-48). Called by the MCP endpoint, never by the window.
pub struct RgnConfirmRequest;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfirmRequestInput {
    pub estimate_id: String,
    pub kind: EstimateKind,
}

impl Validate for ConfirmRequestInput {
    fn validate(&self) -> CoreResult<()> {
        if self.estimate_id.is_empty() || self.estimate_id.len() > 200 {
            return Err(CoreError::invalid("estimate_id", "not an estimate id"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ConfirmRequestOutput {
    pub outcome: Outcome,
    /// The request the window saw; `null` when the job needed no confirmation (no dialog).
    pub request_id: Option<Ulid>,
}

impl Command for RgnConfirmRequest {
    const NAME: &'static str = "rgn_confirm_request";
    type Input = ConfirmRequestInput;
    type Output = ConfirmRequestOutput;

    fn run(core: &Core, input: ConfirmRequestInput) -> CoreResult<ConfirmRequestOutput> {
        let ctx = &core.ctx;
        // Recorded under the state lock, which is released before the wait (FR-MCP-18).
        let (request_id, expires) = {
            let mut state = core.state();
            let now = ctx.now();
            let cost = state
                .rgn
                .estimates
                .get(&input.estimate_id, now)
                .ok_or_else(unknown_estimate)?;
            let summary = state
                .rgn
                .estimates
                .summary(&input.estimate_id)
                .filter(|s| s.kind == input.kind)
                .cloned()
                .ok_or_else(unknown_estimate)?;
            let view = spend::assess(state.rgn.ledger.total(), &state.settings.spend, cost.amount);
            if view.over_cap {
                // FR-MCP-42: only the owner raises the cap; no dialog.
                return Err(spend::over_cap_error(&view, cost.amount));
            }
            if view.needs.is_empty() {
                // FR-MCP-40: nothing to confirm, so no dialog.
                return Ok(ConfirmRequestOutput {
                    outcome: Outcome::Approved,
                    request_id: None,
                });
            }
            let request_id = ctx.new_id();
            let expires = now.plus(CONFIRM_TIMEOUT);
            core.confirm_waits.register(request_id);
            state.rgn.agent.requests.insert(
                request_id,
                Requested {
                    estimate_id: input.estimate_id.clone(),
                    kind: input.kind,
                    expires,
                },
            );
            ctx.emit(
                EVENT_CONFIRM_REQUESTED,
                json!({
                    "request_id": request_id,
                    "kind": input.kind,
                    "expires_at": expires,
                    "timeout_ms": CONFIRM_TIMEOUT.as_millis() as u64,
                    // The confirm dialog's estimate (RGN §7; GEN adds `output` and `sketch`).
                    "estimate": {
                        "estimate_id": input.estimate_id,
                        "cost": cost,
                        "candidate_count": summary.candidate_count,
                        "references": summary.references,
                        "reference_notices": summary.reference_notices,
                        "spend": view.spend,
                        "cap": view.cap,
                        "threshold": view.threshold,
                        "needs": view.needs,
                        "over_cap": view.over_cap,
                    },
                    "output": summary.output,
                    "sketch": summary.sketch,
                }),
            );
            (request_id, expires)
        };
        let answer = core.confirm_waits.wait(request_id, expires, || ctx.now());
        let outcome = match answer {
            Some(Answer::Approved) => Outcome::Approved,
            Some(Answer::Declined) => Outcome::Declined,
            None => {
                // No answer in time: the dialog closes (FR-RGN-48).
                let mut state = core.state();
                state.rgn.agent.requests.remove(&request_id);
                ctx.emit(
                    EVENT_CONFIRM_CLOSED,
                    json!({ "request_id": request_id, "outcome": Outcome::Timeout }),
                );
                Outcome::Timeout
            }
        };
        Ok(ConfirmRequestOutput {
            outcome,
            request_id: Some(request_id),
        })
    }
}

// ---------------------------------------------------------------- rgn_confirm_answer

/// `rgn_confirm_answer` (FR-RGN-48): the window's Approve or Decline. Never exposed to agents.
pub struct RgnConfirmAnswer;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfirmAnswerInput {
    pub request_id: Ulid,
    pub outcome: Answer,
}

impl Validate for ConfirmAnswerInput {}

/// Records an approval for `req` from the spend settings in force now: the needs a `set_cap`
/// dialog's own write leaves (a threshold below the cost adds `threshold`, which that dialog
/// asked about) are the ones approved.
fn approve(state: &mut State, req: &Requested, now: Timestamp) {
    let amount = state
        .rgn
        .estimates
        .last(&req.estimate_id)
        .map_or(pf_provider::CostAmount::Unknown, |c| c.amount);
    let view = spend::assess(state.rgn.ledger.total(), &state.settings.spend, amount);
    let approval = Approval {
        estimate_id: req.estimate_id.clone(),
        kind: req.kind,
        confirmations: Confirmations::covering(&view.needs),
        expires: req.expires,
        limits: limits(&state.settings.spend),
    };
    state.rgn.agent.hold(approval, now);
}

impl Command for RgnConfirmAnswer {
    const NAME: &'static str = "rgn_confirm_answer";
    type Input = ConfirmAnswerInput;
    type Output = Ok_;

    fn run(core: &Core, input: ConfirmAnswerInput) -> CoreResult<Ok_> {
        let mut state = core.state();
        let gone = || {
            CoreError::new(
                ErrorCode::UnknownId,
                "that confirm request is closed (answered or timed out)",
            )
            .with_field("request_id")
        };
        let req = state
            .rgn
            .agent
            .requests
            .get(&input.request_id)
            .cloned()
            .ok_or_else(gone)?;
        // Same critical section as the approval: a request that timed out meanwhile records
        // nothing.
        if !core.confirm_waits.answer(input.request_id, input.outcome) {
            return Err(gone());
        }
        let now = core.ctx.now();
        if input.outcome == Answer::Approved {
            approve(&mut state, &req, now);
        }
        state.rgn.agent.requests.remove(&input.request_id);
        core.ctx.emit(
            EVENT_CONFIRM_CLOSED,
            json!({ "request_id": input.request_id, "outcome": input.outcome }),
        );
        Ok(Ok_ {})
    }
}
