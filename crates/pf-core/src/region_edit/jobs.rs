//! RGN slice 3 commands (spec §9): submit, cancel, retry draft, dismiss. The poll loop is in
//! [`super::runner`]. Inputs are validated at the boundary; a failed command leaves the asset
//! project unchanged (FR-RGN-31), except that a submit the provider refused or timed out keeps
//! its `failed` / `lost` job record (FR-RGN-17/23).

use std::collections::BTreeMap;

use pf_provider::{CancelAck, CostAmount, Provider, ProviderError, ProviderRecord};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use ulid::Ulid;

use super::commands::{DraftRegion, JobDraft, prepare_job};
use super::estimate::EstimateKind;
use super::fit::RectIn;
use super::runner::{self, commit_job_update, emit_spend, emit_state, provider_raw};
use super::spend::{self, Confirmations, Need};
use super::spool::SpoolUpdate;
use crate::core::{Command, Core, State, Validate};
use crate::error::{CoreError, CoreResult, ErrorCode};
use crate::job::{JobFile, JobState, Origin};
use crate::manifest::{CandidateStatus, Extra};
use crate::project::OpenProject;
use crate::project::store::{self, NewJob, ResolveReason};
use crate::prompt;
use crate::references::{self, prepare::JobReference};

/// A job blocks the next submit until it's `fetched` or terminal (#40).
pub fn is_active(state: JobState) -> bool {
    !state.is_terminal() && state != JobState::Fetched
}

fn no_project() -> CoreError {
    CoreError::new(ErrorCode::NoProject, "no asset project is open")
}

/// The open project; `project_id`, when given, must be it.
fn open_project(state: &mut State, project_id: Option<Ulid>) -> CoreResult<&mut OpenProject> {
    let p = state.project.as_mut().ok_or_else(no_project)?;
    if project_id.is_some_and(|id| id != p.manifest.project_id) {
        return Err(
            CoreError::new(ErrorCode::UnknownId, "that asset project is not open")
                .with_field("project_id"),
        );
    }
    Ok(p)
}

/// The newest copy of a job: the runner's while it drives it, else the open project's.
pub(crate) fn find_job(
    state: &State,
    job_id: Ulid,
) -> CoreResult<(Ulid, std::path::PathBuf, JobFile)> {
    if let (Some(j), Some((pid, dir))) = (
        state.rgn.runner.job(job_id),
        state.rgn.runner.project_of(job_id),
    ) {
        return Ok((pid, dir, j.clone()));
    }
    let p = state.project.as_ref().ok_or_else(no_project)?;
    let j = store::job(p, job_id)?;
    Ok((p.manifest.project_id, p.dir.clone(), j.clone()))
}

/// FR-RGN-50 / FR-MCP-27: an agent submit or pick is refused with `job_pending{job_id}` while
/// the project has a `fetched` job the agent didn't submit: the submit would close it, and the
/// owner's accept would then get `repick_unavailable`. The agent's own fetched job doesn't block
/// it (the accepted known limit, #67).
pub(crate) fn check_no_owner_pending(p: &OpenProject) -> CoreResult<()> {
    match p
        .jobs
        .values()
        .find(|j| j.is_unresolved_fetched() && !j.is_agent())
    {
        Some(j) => Err(CoreError::new(
            ErrorCode::JobPending,
            "the owner is still comparing a job's candidates; try again once it is resolved",
        )
        .with_detail(json!({ "job_id": j.id }))),
        None => Ok(()),
    }
}

/// [`find_job`], limited to the open project when `project_id` is given (FR-RGN-54): the runner's
/// jobs of projects that aren't open aren't found then.
fn find_job_in(
    state: &State,
    job_id: Ulid,
    project_id: Option<Ulid>,
) -> CoreResult<(Ulid, std::path::PathBuf, JobFile)> {
    let Some(wanted) = project_id else {
        return find_job(state, job_id);
    };
    let p = state.project.as_ref().ok_or_else(no_project)?;
    crate::project::check_open_id(p, Some(wanted))?;
    match find_job(state, job_id)? {
        found if found.0 == wanted => Ok(found),
        _ => Err(
            CoreError::new(ErrorCode::NotFound, "no such job in that asset project")
                .with_field("job_id"),
        ),
    }
}

// ---------------------------------------------------------------- rgn_job_submit

/// The confirmations a submit carries: the `needs` the user confirmed (`["threshold",
/// "unknown_cost"]`, the UI's shape) or `{threshold, unknown_cost}`.
pub(crate) fn confirmations<'de, D: Deserializer<'de>>(d: D) -> Result<Confirmations, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Shape {
        List(Vec<Need>),
        Flags(Confirmations),
    }
    Ok(match Shape::deserialize(d)? {
        Shape::Flags(c) => c,
        Shape::List(needs) => Confirmations {
            threshold: needs.contains(&Need::Threshold),
            unknown_cost: needs.contains(&Need::UnknownCost),
        },
    })
}

/// `rgn_job_submit` (FR-RGN-13–17, 23, 34).
pub struct RgnJobSubmit;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobSubmitInput {
    #[serde(default)]
    pub project_id: Option<Ulid>,
    pub draft: JobDraft,
    pub estimate_id: String,
    /// Ignored when `origin` is `"agent"`: only a window approval counts (FR-RGN-47).
    #[serde(default, deserialize_with = "confirmations")]
    pub confirmations: Confirmations,
    /// `"agent"` for a submit through the MCP endpoint (FR-RGN-47); absent = the owner.
    #[serde(default)]
    pub origin: Option<Origin>,
}

impl Validate for JobSubmitInput {
    fn validate(&self) -> CoreResult<()> {
        self.draft.validate()?;
        if self.estimate_id.is_empty() || self.estimate_id.len() > 200 {
            return Err(CoreError::invalid("estimate_id", "not an estimate id"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JobSubmitOutput {
    pub job_id: Ulid,
}

/// A random seed in 0..2³² (JSON-safe; the UI shows it), from the randomness seam.
pub(crate) fn random_seed(core: &Core) -> u64 {
    core.ctx.rng.next_u64() & 0xFFFF_FFFF
}

fn with_job_id(e: CoreError, job_id: Ulid, possible_charge: bool) -> CoreError {
    let mut detail = match e.detail.clone() {
        Value::Object(o) => o,
        _ => serde_json::Map::new(),
    };
    detail.insert("job_id".into(), json!(job_id));
    if possible_charge {
        detail.insert("possible_charge".into(), json!(true));
    }
    e.with_detail(Value::Object(detail))
}

impl Command for RgnJobSubmit {
    const NAME: &'static str = "rgn_job_submit";
    type Input = JobSubmitInput;
    type Output = JobSubmitOutput;

    fn run(core: &Core, input: JobSubmitInput) -> CoreResult<JobSubmitOutput> {
        let draft = &input.draft;
        let prepared = prepare_job(core, input.project_id, draft, true)?;
        if prepared.estimate_id != input.estimate_id {
            return Err(CoreError::new(
                ErrorCode::EstimateStale,
                "the job changed since its estimate; estimate again",
            ));
        }
        let seed = prepared
            .sent
            .seed
            .or_else(|| prepared.caps.seed.then(|| random_seed(core)));
        // FR-RGN-09 / FR-PRM-06: the prompt as sent (typed + helpers + blend instruction); the
        // estimate (cost) never depends on it.
        let final_prompt = prepared.prompt.text.clone();
        let mut request = prepared.request(&draft.model_id, &final_prompt);
        request.seed = seed;
        let fit = prepared.fit;
        let references = prepared
            .references
            .rows()
            .iter()
            .map(serde_json::to_value)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| CoreError::internal(e.to_string()))?;
        let capability_snapshot =
            serde_json::to_value(&prepared.caps).map_err(|e| CoreError::internal(e.to_string()))?;
        let mut extra = Extra::new();
        extra.insert("seed_pinned".into(), json!(draft.seed.is_some()));
        // #55: whether the instruction was appended, and the prompt as typed (Retry, names).
        extra.insert("blend_instruction".into(), json!(draft.blend_instruction));
        extra.insert("typed_prompt".into(), json!(draft.final_prompt));
        // FR-PRM-09: the helpers actually sent, in this `requested` commit (write-once).
        prompt::record_on_job(&mut extra, &prepared.prompt.ticked);
        let new = NewJob {
            operation: crate::job::OPERATION_EDIT.into(),
            model_id: draft.model_id.trim().to_owned(),
            capability_snapshot,
            final_prompt: final_prompt.clone(),
            controls: prepared.sent.controls.clone(),
            candidate_count: prepared.sent.candidate_count,
            seed_requested: seed.map(|s| s as i64),
            region: json!({ "inner": fit.inner, "outer": fit.outer, "margin": fit.margin }),
            fit: json!({ "sent_w": fit.sent_w, "sent_h": fit.sent_h, "scale": fit.scale }),
            // FR-RGN-51: a shapes mask gets its id when it is recorded with the job.
            mask_id: draft.mask_id,
            estimate: Value::Null,
            provider: Value::Null,
            // FR-RGN-43 / FR-REF-25: the files sent, in this `requested` commit; `[]` = none.
            references,
            extra,
        };
        submit_job(
            core,
            SubmitJob {
                project_id: input.project_id,
                estimate_id: &prepared.estimate_id,
                kind: EstimateKind::Rgn,
                confirmations: input.confirmations,
                origin: input.origin,
                request,
                new,
                inputs: Some((
                    prepared.images.region_png.clone(),
                    prepared.images.mask_png.clone(),
                )),
                job_mask: prepared.shape_mask.clone().map(|(r, png)| store::JobMask {
                    rect: crate::manifest::Rect {
                        x: i64::from(r.x),
                        y: i64::from(r.y),
                        w: r.w,
                        h: r.h,
                    },
                    png,
                }),
            },
        )
    }
}

/// What [`submit_job`] records and sends (RGN's region edit or GEN's New image job).
pub(crate) struct SubmitJob<'a> {
    pub project_id: Option<Ulid>,
    pub estimate_id: &'a str,
    /// Which estimate command made `estimate_id` (an agent approval is per kind, FR-RGN-48).
    pub kind: EstimateKind,
    /// The owner's confirmations from the dialog; ignored for an agent submit (FR-RGN-47).
    pub confirmations: Confirmations,
    /// `Some(Agent)`: recorded on the job; only a held window approval confirms it, and an
    /// unresolved `fetched` job of the owner refuses it (`job_pending`, FR-RGN-50).
    pub origin: Option<Origin>,
    /// Sent once, never retried (ADR 0001).
    pub request: pf_provider::JobRequest,
    /// The job record; `estimate` is filled in from the estimate cache.
    pub new: NewJob,
    /// `region.png` and `mask.png` as sent; `None` for a generate job (FR-GEN-22).
    pub inputs: Option<(Vec<u8>, Vec<u8>)>,
    /// FR-RGN-51: the job's own mask from `draft.mask` shapes, recorded in its `requested`
    /// commit. `None` for a painted mask and for a generate job.
    pub job_mask: Option<store::JobMask>,
}

/// The shared submit (FR-RGN-14–17, 23, FR-GEN-21–23): spend guard, the one-active-job rule
/// and the `requested` record under one lock; then the provider submit without it; then
/// `submitted` (handle) / `failed` / `lost`, the spend ledger, the earlier jobs resolved and the
/// job handed to the runner.
pub(crate) fn submit_job(core: &Core, job: SubmitJob<'_>) -> CoreResult<JobSubmitOutput> {
    let SubmitJob {
        project_id: wanted_project,
        estimate_id,
        kind,
        confirmations,
        origin,
        request,
        mut new,
        inputs,
        job_mask,
    } = job;
    let agent = origin == Some(Origin::Agent);
    let now = core.ctx.now();
    // Spend guard, active-job check and the `requested` record: one lock (FR-RGN-14–17).
    let in_flight = {
        let mut state = core.state();
        let estimate = state.rgn.estimates.get(estimate_id, now).ok_or_else(|| {
            CoreError::new(
                ErrorCode::EstimateStale,
                "the estimate expired; estimate again",
            )
        })?;
        let view = spend::assess(
            state.rgn.ledger.total(),
            &state.settings.spend,
            estimate.amount,
        );
        // FR-RGN-47 / FR-MCP-40: an agent's own confirmations never count, only a held approval.
        let confirmations = if agent {
            state
                .rgn
                .agent
                .confirmations(estimate_id, kind, now, &state.settings.spend)
        } else {
            confirmations
        };
        spend::guard(&view, estimate.amount, confirmations)?;
        let install_id = state.settings.install_id;
        let p = open_project(&mut state, wanted_project)?;
        p.require_writable()?;
        if let Some(active) = p.jobs.values().find(|j| is_active(j.state)) {
            return Err(CoreError::new(
                ErrorCode::JobActive,
                "this asset project already has a job running",
            )
            .with_detail(json!({ "job_id": active.id })));
        }
        if agent {
            check_no_owner_pending(p)?;
            new.extra
                .insert(crate::job::ORIGIN_FIELD.into(), json!(Origin::Agent));
        }
        new.estimate = serde_json::to_value(&estimate).unwrap_or(Value::Null);
        let job = match inputs {
            Some((region_png, mask_png)) => match job_mask {
                Some(jm) => store::record_job_with_mask(
                    &core.ctx, install_id, p, new, region_png, mask_png, jm,
                )?,
                None => store::record_job(&core.ctx, install_id, p, new, region_png, mask_png)?,
            },
            None => store::record_job_without_inputs(&core.ctx, install_id, p, new)?,
        };
        let (project_id, project_dir) = (p.manifest.project_id, p.dir.clone());
        if agent {
            // Used once (FR-RGN-48).
            state.rgn.agent.take(estimate_id, kind);
        }
        // R102: in flight until its answer is committed; no sweep calls it lost meanwhile.
        (
            core.ctx.submitting.begin(job.id),
            job,
            project_id,
            project_dir,
            estimate,
        )
    };
    let (_in_flight, job, project_id, project_dir, estimate) = in_flight;
    emit_state(&core.ctx, &job, None);

    // The provider call, without the lock. Submit is never retried (ADR 0001).
    let result = provider_raw(core, core.ctx.provider.submit(&request));
    finish_submit(core, job, project_id, project_dir, estimate.amount, result)
}

/// The second half of [`submit_job`], under the lock: commits the provider's answer to the
/// `requested` job (`submitted` with the handle, `failed` or `lost`), records the spend,
/// resolves the earlier jobs and hands a submitted job to the runner. A handle for a job the
/// open sweep already marked `lost` revives it (R102).
pub(crate) fn finish_submit(
    core: &Core,
    job: JobFile,
    project_id: Ulid,
    project_dir: std::path::PathBuf,
    estimate: CostAmount,
    result: Result<ProviderRecord, ProviderError>,
) -> CoreResult<JobSubmitOutput> {
    let ctx = &core.ctx;
    let mut state = core.state();
    let (update, err, charged) = match &result {
        Ok(record) => (
            SpoolUpdate {
                state: Some(JobState::Submitted),
                provider: Some(record.0.clone()),
                // Clears a `lost` notice the open sweep may have set meanwhile (R102).
                error: Some(Value::Null),
                ..Default::default()
            },
            None,
            true,
        ),
        // FR-RGN-23 / R102: a timeout, or any answer after sending that isn't a clear refusal
        // (the provider maps those to `timeout`), may still have started and charged the job.
        Err(e @ ProviderError::Timeout) => (
            SpoolUpdate {
                state: Some(JobState::Lost),
                error: Some(json!({
                    "code": "timeout",
                    "hint": "The provider didn't confirm the submit. The job may still run and be charged; check the provider before retrying.",
                })),
                ..Default::default()
            },
            Some(with_job_id(CoreError::from(e.clone()), job.id, true)),
            true,
        ),
        Err(e) => (
            SpoolUpdate {
                state: Some(JobState::Failed),
                error: Some(runner::error_value(e)),
                ..Default::default()
            },
            Some(with_job_id(CoreError::from(e.clone()), job.id, false)),
            false,
        ),
    };
    let job = commit_job_update(
        ctx,
        &mut state,
        project_id,
        project_dir.clone(),
        &job,
        update,
    )
    .unwrap_or(job);
    if charged {
        // A lost job counts its estimate (FR-RGN-14).
        state.rgn.ledger.record_submit(job.id, estimate);
    }
    if job.state == JobState::Submitted {
        // The next submit resolves the earlier jobs (FR-RGN-28).
        let install_id = state.settings.install_id;
        if let Some(p) = state
            .project
            .as_mut()
            .filter(|p| p.manifest.project_id == project_id)
        {
            let earlier: Vec<Ulid> = p
                .jobs
                .values()
                .filter(|j| {
                    j.id != job.id
                        && j.resolved_at.is_none()
                        && (j.state == JobState::Fetched || j.state.is_terminal())
                })
                .map(|j| j.id)
                .collect();
            for id in earlier {
                if let Err(e) =
                    store::resolve_job(ctx, install_id, p, id, ResolveReason::NextSubmit)
                {
                    tracing::warn!(job = %id, error = %e, "earlier job not resolved");
                }
            }
        }
        state
            .rgn
            .runner
            .track(project_id, project_dir, job.clone(), ctx.now());
    }
    emit_state(ctx, &job, None);
    emit_spend(ctx, &state);
    match err {
        Some(e) => Err(e),
        None => Ok(JobSubmitOutput { job_id: job.id }),
    }
}

// ---------------------------------------------------------------- rgn_job_cancel

/// `rgn_job_cancel` (FR-RGN-19).
pub struct RgnJobCancel;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobIdInput {
    pub job_id: Ulid,
}

impl Validate for JobIdInput {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CancelOutput {
    pub result: CancelAck,
}

/// `rgn_job_cancel` input: the job, plus `project_id` and `origin` (FR-RGN-50, 54).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobCancelInput {
    pub job_id: Ulid,
    #[serde(default)]
    pub project_id: Option<Ulid>,
    /// `"agent"`: only a job with `origin: "agent"` may be canceled (FR-MCP-28).
    #[serde(default)]
    pub origin: Option<Origin>,
}

impl Validate for JobCancelInput {}

impl Command for RgnJobCancel {
    const NAME: &'static str = "rgn_job_cancel";
    type Input = JobCancelInput;
    type Output = CancelOutput;

    fn run(core: &Core, input: JobCancelInput) -> CoreResult<CancelOutput> {
        let (project_id, dir, job) = find_job_in(&core.state(), input.job_id, input.project_id)?;
        if input.origin == Some(Origin::Agent) && !job.is_agent() {
            // FR-MCP-28: the owner's job runs on; nothing is sent to the provider.
            return Err(CoreError::new(
                ErrorCode::NotAgentJob,
                "an agent cancels only the jobs it submitted",
            )
            .with_detail(json!({ "job_id": job.id })));
        }
        if !matches!(
            job.state,
            JobState::Submitted | JobState::Queued | JobState::Running
        ) {
            return Err(CoreError::invalid(
                "job_id",
                format!("a {} job can't be canceled", job.state.as_str()),
            ));
        }
        let ack = provider_raw(
            core,
            core.ctx
                .provider
                .cancel(&ProviderRecord(job.provider.clone())),
        )?;
        if ack == CancelAck::NotCancellable {
            return Ok(CancelOutput { result: ack });
        }
        let ctx = &core.ctx;
        let mut state = core.state();
        // The runner may have moved the job on meanwhile (and the project may have changed).
        let (_, _, current) = find_job_in(&state, input.job_id, input.project_id)?;
        if !current.state.can_become(JobState::Canceled) {
            return Ok(CancelOutput {
                result: CancelAck::NotCancellable,
            });
        }
        let u = SpoolUpdate {
            state: Some(JobState::Canceled),
            ..Default::default()
        };
        let done = commit_job_update(ctx, &mut state, project_id, dir, &current, u)
            .map_err(CoreError::internal)?;
        state.rgn.runner.replace(done.clone());
        emit_state(ctx, &done, None);
        emit_spend(ctx, &state);
        Ok(CancelOutput { result: ack })
    }
}

// ---------------------------------------------------------------- rgn_job_fetch_again

/// `rgn_job_fetch_again` (R102): a `succeeded` job whose candidates couldn't be downloaded
/// fetches them now. Never submits; nothing is charged again.
pub struct RgnJobFetchAgain;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct FetchAgainOutput {
    pub job_id: Ulid,
}

impl Command for RgnJobFetchAgain {
    const NAME: &'static str = "rgn_job_fetch_again";
    type Input = JobIdInput;
    type Output = FetchAgainOutput;

    fn run(core: &Core, input: JobIdInput) -> CoreResult<FetchAgainOutput> {
        let mut state = core.state();
        let (project_id, dir, job) = find_job(&state, input.job_id)?;
        if job.state != JobState::Succeeded {
            return Err(CoreError::invalid(
                "job_id",
                format!("a {} job has nothing to fetch", job.state.as_str()),
            ));
        }
        if super::spool::has_pending(&core.ctx, project_id) {
            // Its candidates may already be in the spool, waiting to be saved (FR-RGN-37).
            return Err(CoreError::new(
                ErrorCode::Conflict,
                "results are waiting to be saved; resolve the project first",
            ));
        }
        let now = core.ctx.now();
        state
            .rgn
            .runner
            .fetch_now(project_id, dir, job.clone(), now);
        emit_state(&core.ctx, &job, Some(1.0));
        Ok(FetchAgainOutput { job_id: job.id })
    }
}

// ---------------------------------------------------------------- rgn_job_retry_draft

/// `rgn_job_retry_draft` (FR-RGN-21, 44): the job's draft, a new random seed unless pinned.
/// The panel estimates and confirms again; nothing is submitted.
pub struct RgnJobRetryDraft;

/// The job's region as a draft region.
fn draft_region(job: &JobFile) -> CoreResult<DraftRegion> {
    let inner: RectIn = serde_json::from_value(job.region["inner"].clone())
        .map_err(|_| CoreError::new(ErrorCode::Corrupt, "the job has no region"))?;
    let margin = job.region["margin"].as_u64().unwrap_or(0) as u32;
    Ok(DraftRegion { inner, margin })
}

/// `rgn_job_retry_draft` output: the job's draft (its `prompt_helpers` = the job's helper ids,
/// FR-PRM-10) and the prompt block's Retry badges.
#[derive(Debug, Clone, Serialize)]
pub struct RetryDraftOutput {
    #[serde(flatten)]
    pub draft: JobDraft,
    /// FR-PRM-10: helpers changed since the job or missing now; absent = nothing to badge (so a
    /// plain retry draft can be submitted as is).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_retry: Option<prompt::PromptRetry>,
}

impl Command for RgnJobRetryDraft {
    const NAME: &'static str = "rgn_job_retry_draft";
    type Input = JobIdInput;
    type Output = RetryDraftOutput;

    fn run(core: &Core, input: JobIdInput) -> CoreResult<RetryDraftOutput> {
        let (job, mask_id, dir, settings, kind) = {
            let state = core.state();
            let (_, _, job) = find_job(&state, input.job_id)?;
            let p = state.project.as_ref().ok_or_else(no_project)?;
            let mask_id = job
                .mask_id
                .filter(|id| p.manifest.masks.iter().any(|m| m.id == *id))
                .ok_or_else(|| {
                    CoreError::new(
                        ErrorCode::SourceMissing,
                        "the job's mask is gone; paint the mask again",
                    )
                })?;
            (
                job,
                mask_id,
                p.dir.clone(),
                state.settings.clone(),
                p.manifest.kind,
            )
        };
        let pinned = job.extra.get("seed_pinned").and_then(Value::as_bool) == Some(true);
        let references = retry_references(core, &job, &dir, &settings);
        // FR-PRM-10: the job's helpers, ticked; changed ones badged, gone ones listed as missing.
        let ticks = prompt::retry_ticks(
            kind,
            &job.prompt_helpers(),
            &prompt::helpers::effective(&settings),
        );
        let prompt_retry = ticks.badges(&iteration_label(&job));
        let draft = JobDraft {
            region: draft_region(&job)?,
            mask_id: Some(mask_id),
            mask: None,
            model_id: job.model_id.clone(),
            final_prompt: job.typed_prompt().to_owned(),
            controls: retry_controls(&job),
            seed: if pinned {
                job.seed.requested.map(|s| s as u64)
            } else {
                None
            },
            references,
            // #55: as the job had it; a job from before #55 sent no instruction.
            blend_instruction: job.extra.get("blend_instruction").and_then(Value::as_bool)
                == Some(true),
            prompt_helpers: Some(ticks.ticks),
        };
        Ok(RetryDraftOutput {
            draft,
            prompt_retry,
        })
    }
}

/// The job's iteration as `NNN` (Retry badges, FR-RGN-44 / FR-PRM-10), or "the job" before it
/// has one.
fn iteration_label(job: &JobFile) -> String {
    match &job.iteration {
        Some(it) => format!("{:03}", it.n),
        None => "the job".to_owned(),
    }
}

/// FR-RGN-21 / FR-RGN-11: the job's sent controls plus its candidate count under the count
/// control's name (from the job's capability snapshot). The count is sent as
/// `candidate_count`, not in `controls`, so without this a Retry fell back to the model default.
/// A count the current capabilities reject resets in the panel with the FR-RGN-11 notice.
pub(crate) fn retry_controls(job: &JobFile) -> BTreeMap<String, Value> {
    let mut controls = job.controls.clone();
    let count = job.capability_snapshot["controls"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|c| c["role"] == "candidate_count")
        .and_then(|c| c["name"].as_str());
    if let Some(name) = count {
        controls.insert(name.to_owned(), Value::from(job.candidate_count));
    }
    controls
}

/// FR-RGN-44 / FR-REF-26: the job's references as a draft selection (runs without the state
/// lock; it lists folders and hashes the job's local files). The model's slots come from the
/// job's capability snapshot, so a Retry needs no provider call.
pub(crate) fn retry_references(
    core: &Core,
    job: &JobFile,
    dir: &std::path::Path,
    settings: &crate::settings::Settings,
) -> Option<references::DraftReferences> {
    let rows: Vec<JobReference> = job
        .references
        .iter()
        .filter_map(|v| serde_json::from_value(v.clone()).ok())
        .collect();
    let has_slots = job.capability_snapshot["slots"]
        .as_array()
        .is_some_and(|s| !s.is_empty());
    let label = iteration_label(job);
    references::retry::retry_references(
        &core.ctx,
        settings,
        &core.refs.probes,
        dir,
        has_slots,
        &rows,
        &label,
        |p| references::retry::current_hash(core, p),
    )
}

// ---------------------------------------------------------------- rgn_job_dismiss

/// `rgn_job_dismiss` (FR-RGN-28, R9): ends a fetched or terminal job with nothing accepted.
pub struct RgnJobDismiss;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DismissOutput {
    /// Candidates this dismiss sent to the trash.
    pub trashed: usize,
}

impl Command for RgnJobDismiss {
    const NAME: &'static str = "rgn_job_dismiss";
    type Input = JobIdInput;
    type Output = DismissOutput;

    fn run(core: &Core, input: JobIdInput) -> CoreResult<DismissOutput> {
        let mut state = core.state();
        let install_id = state.settings.install_id;
        let p = open_project(&mut state, None)?;
        p.require_writable()?;
        let mut job = store::job(p, input.job_id)?.clone();
        let project_id = p.manifest.project_id;
        if job.state == JobState::Succeeded && job.error.is_some() {
            // R109: its fetch failed at least once; the user gives up on the results.
            if super::spool::has_pending(&core.ctx, project_id) {
                // Its candidates may be in the spool, waiting to be saved (FR-RGN-37).
                return Err(CoreError::new(
                    ErrorCode::Conflict,
                    "results are waiting to be saved; resolve the project first",
                ));
            }
            job = give_up_fetch(core, p, &job)?;
            state.rgn.runner.replace(job.clone());
        }
        let p = open_project(&mut state, None)?;
        if is_active(job.state) {
            return Err(CoreError::new(
                ErrorCode::JobActive,
                "the job is still running; cancel it first",
            ));
        }
        let in_trash = |p: &OpenProject| {
            p.manifest
                .candidates
                .iter()
                .filter(|c| c.job_id == job.id && c.trash_id.is_some())
                .count()
        };
        let before = in_trash(p);
        store::resolve_job(&core.ctx, install_id, p, job.id, ResolveReason::Dismiss)?;
        let trashed = in_trash(p).saturating_sub(before);
        if let Ok(j) = store::job(p, job.id) {
            emit_state(&core.ctx, j, None);
        }
        Ok(DismissOutput { trashed })
    }
}

/// R109: a `succeeded` job whose fetch failed ends `failed` with `fetch_failed`. Its handle
/// stays in `provider{}`; it is never fetched or resubmitted (no automatic edge, R102).
fn give_up_fetch(core: &Core, p: &mut OpenProject, job: &JobFile) -> CoreResult<JobFile> {
    let last = job
        .error
        .as_ref()
        .and_then(|e| e["code"].as_str())
        .unwrap_or("fetch error");
    let update = store::JobUpdate {
        state: Some(JobState::Failed),
        error: Some(json!({
            "code": "fetch_failed",
            "hint": format!(
                "Dismissed after its results couldn't be downloaded ({last}). You may have paid for it."
            ),
        })),
        ..Default::default()
    };
    store::update_job(&core.ctx, p, job.id, update)
}

/// Candidates of a job that are kept (not in the trash, not invalid).
pub fn kept(p: &OpenProject, job_id: Ulid) -> usize {
    p.manifest
        .candidates
        .iter()
        .filter(|c| {
            c.job_id == job_id && c.trash_id.is_none() && c.status != CandidateStatus::Invalid
        })
        .count()
}

/// The estimate amount of a job record (`estimate{amount, unit}`).
pub fn estimate_amount(job: &JobFile) -> CostAmount {
    serde_json::from_value(job.estimate["amount"].clone()).unwrap_or(CostAmount::Unknown)
}
