//! MCP slice 2 (#66, #67): the core amendments the MCP endpoint needs, on a real core with the
//! **fake provider** and a real project on disk. The "window" is a thread that answers confirm
//! and show requests. Generated images only (KQ-22); no real provider, no spend (§3.7).

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use ulid::Ulid;

use super::job_tests::Lab;
use crate::error::{CoreError, ErrorCode};
use crate::job::JobState;

/// An id that names no project, job or candidate here.
fn other_id() -> Ulid {
    Ulid::from_parts(7, 7)
}

fn code<T: std::fmt::Debug>(r: Result<T, CoreError>) -> ErrorCode {
    r.unwrap_err().code
}

fn field<T: std::fmt::Debug>(r: Result<T, CoreError>) -> (ErrorCode, Option<String>) {
    let e = r.unwrap_err();
    (e.code, e.field)
}

/// Waits (real time, ≤ 5 s) until `name` was emitted `n` times; its `n`th payload.
fn wait_event(lab: &Lab, name: &str, n: usize) -> Value {
    let start = Instant::now();
    loop {
        let seen = lab.events_named(name);
        if seen.len() >= n {
            return seen[n - 1].clone();
        }
        assert!(start.elapsed() < Duration::from_secs(5), "no {name} event");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn agent_submit(
    lab: &Lab,
    draft: &Value,
    est: &Value,
    confirmations: Value,
) -> Result<Ulid, CoreError> {
    lab.core
        .dispatch(
            "rgn_job_submit",
            json!({"draft": draft, "estimate_id": est["estimate_id"],
                   "confirmations": confirmations, "origin": "agent"}),
        )
        .map(|v| v["job_id"].as_str().unwrap().parse().unwrap())
}

/// A confirm request answered by the "window" with `answer` (after an optional spend write).
fn request_answered(lab: &Lab, est: &Value, kind: &str, window: impl FnOnce(&Lab, Value)) -> Value {
    let before = lab.events_named("rgn:confirm-requested").len();
    std::thread::scope(|s| {
        let core = &lab.core;
        let id = est["estimate_id"].clone();
        let kind = kind.to_owned();
        let h = s.spawn(move || {
            core.dispatch(
                "rgn_confirm_request",
                json!({"estimate_id": id, "kind": kind}),
            )
        });
        let ev = wait_event(lab, "rgn:confirm-requested", before + 1);
        window(lab, ev);
        h.join().unwrap().unwrap()
    })
}

fn answer(lab: &Lab, ev: &Value, outcome: &str) {
    lab.core
        .dispatch(
            "rgn_confirm_answer",
            json!({"request_id": ev["request_id"], "outcome": outcome}),
        )
        .unwrap();
}

/// A lab whose threshold (1) is below the fake job's cost (3).
fn over_threshold() -> Lab {
    let lab = Lab::new();
    lab.core
        .dispatch("rgn_spend_set", json!({"cap": 100, "threshold": 1}))
        .unwrap();
    lab
}

// ---------------------------------------------------------------- spend (FR-RGN-47/48, FR-MCP-40–42)

#[test]
fn fr_rgn_47_fr_mcp_40_an_agents_own_confirmations_are_ignored() {
    let lab = over_threshold();
    let draft = lab.draft("kitchen");
    let est = lab.estimate(&draft);
    assert_eq!(est["needs"], json!(["threshold"]));
    let e = agent_submit(&lab, &draft, &est, json!(["threshold"])).unwrap_err();
    assert_eq!(e.code, ErrorCode::ConfirmationMissing);
    assert_eq!(e.detail["needs"], json!(["threshold"]));
    assert!(lab.manifest()["jobs"].as_array().unwrap().is_empty());
    // The owner's confirmations still count.
    assert!(lab.submit_draft(draft).is_ok());
}

#[test]
fn fr_mcp_40_a_job_within_the_threshold_runs_without_a_dialog() {
    let lab = Lab::new();
    let draft = lab.draft("kitchen");
    let est = lab.estimate(&draft);
    let out = lab
        .core
        .dispatch(
            "rgn_confirm_request",
            json!({"estimate_id": est["estimate_id"], "kind": "rgn"}),
        )
        .unwrap();
    assert_eq!(out, json!({"outcome": "approved", "request_id": null}));
    assert!(lab.events_named("rgn:confirm-requested").is_empty());
    let id = agent_submit(&lab, &draft, &est, json!([])).unwrap();
    assert_eq!(
        lab.core.dispatch("rgn_spend_get", json!({})).unwrap()["spend"],
        json!(3.0),
        "its cost counts in session spend (FR-RGN-14)"
    );
    assert_eq!(lab.job(id).extra["origin"], json!("agent"));
}

#[test]
fn fr_rgn_48_approve_then_submit_once_the_approval_is_single_use() {
    let lab = over_threshold();
    let draft = lab.draft("kitchen");
    let est = lab.estimate(&draft);
    let out = request_answered(&lab, &est, "rgn", |lab, ev| {
        // What the dialog shows comes from the core's estimate cache.
        assert_eq!(ev["kind"], json!("rgn"));
        assert_eq!(ev["estimate"]["estimate_id"], est["estimate_id"]);
        assert_eq!(ev["estimate"]["cost"]["amount"], json!(3.0));
        assert_eq!(ev["estimate"]["needs"], json!(["threshold"]));
        assert_eq!(ev["estimate"]["threshold"], json!(1.0));
        assert_eq!(ev["output"], Value::Null);
        answer(lab, &ev, "approved");
    });
    assert_eq!(out["outcome"], json!("approved"));
    let closed = lab.events_named("rgn:confirm-closed");
    assert_eq!(closed[0]["outcome"], json!("approved"));
    let first = agent_submit(&lab, &draft, &est, json!([])).unwrap();
    lab.drive();
    assert_eq!(lab.job(first).state, JobState::Fetched);
    // Same estimate id again: the approval was used up.
    assert_eq!(
        code(agent_submit(&lab, &draft, &est, json!([]))),
        ErrorCode::ConfirmationMissing
    );
}

#[test]
fn fr_rgn_48_decline_holds_no_approval() {
    let lab = over_threshold();
    let draft = lab.draft("kitchen");
    let est = lab.estimate(&draft);
    let out = request_answered(&lab, &est, "rgn", |lab, ev| answer(lab, &ev, "declined"));
    assert_eq!(out["outcome"], json!("declined"));
    assert_eq!(
        code(agent_submit(&lab, &draft, &est, json!([]))),
        ErrorCode::ConfirmationMissing
    );
}

#[test]
fn fr_rgn_48_the_approval_expires_at_the_timeout() {
    let lab = over_threshold();
    let draft = lab.draft("kitchen");
    let est = lab.estimate(&draft);
    request_answered(&lab, &est, "rgn", |lab, ev| answer(lab, &ev, "approved"));
    lab.clock.advance(Duration::from_secs(121));
    assert_eq!(
        code(agent_submit(&lab, &draft, &est, json!([]))),
        ErrorCode::ConfirmationMissing
    );
}

#[test]
fn fr_rgn_48_a_spend_settings_change_voids_the_approval() {
    let lab = over_threshold();
    let draft = lab.draft("kitchen");
    let est = lab.estimate(&draft);
    request_answered(&lab, &est, "rgn", |lab, ev| answer(lab, &ev, "approved"));
    lab.core
        .dispatch("rgn_spend_set", json!({"threshold": 2}))
        .unwrap();
    assert_eq!(
        code(agent_submit(&lab, &draft, &est, json!([]))),
        ErrorCode::ConfirmationMissing
    );
}

#[test]
fn fr_mcp_41_a_set_cap_approval_survives_its_own_spend_write() {
    let lab = Lab::new();
    lab.core
        .dispatch("rgn_spend_set", json!({"cap": null, "threshold": null}))
        .unwrap();
    let draft = lab.draft("kitchen");
    let est = lab.estimate(&draft);
    assert_eq!(est["needs"], json!(["set_cap"]));
    request_answered(&lab, &est, "rgn", |lab, ev| {
        assert_eq!(ev["estimate"]["needs"], json!(["set_cap"]));
        // The dialog writes the cap and a threshold below the cost first, then approves: the
        // new `threshold` need is part of what the owner approved.
        lab.core
            .dispatch("rgn_spend_set", json!({"cap": 50, "threshold": 1}))
            .unwrap();
        answer(lab, &ev, "approved");
    });
    let id = agent_submit(&lab, &draft, &est, json!([])).unwrap();
    assert_eq!(lab.job(id).state, JobState::Submitted);
}

#[test]
fn fr_rgn_48_no_answer_times_out_closes_the_dialog_and_refuses_a_late_answer() {
    let lab = over_threshold();
    let draft = lab.draft("kitchen");
    let est = lab.estimate(&draft);
    let out = request_answered(&lab, &est, "rgn", |lab, _| {
        lab.clock.advance(Duration::from_secs(120));
    });
    assert_eq!(out["outcome"], json!("timeout"));
    let ev = &lab.events_named("rgn:confirm-requested")[0];
    let closed = wait_event(&lab, "rgn:confirm-closed", 1);
    assert_eq!(
        closed,
        json!({"request_id": ev["request_id"], "outcome": "timeout"})
    );
    let late = lab.core.dispatch(
        "rgn_confirm_answer",
        json!({"request_id": ev["request_id"], "outcome": "approved"}),
    );
    assert_eq!(
        field(late),
        (ErrorCode::UnknownId, Some("request_id".into()))
    );
    assert_eq!(
        code(agent_submit(&lab, &draft, &est, json!([]))),
        ErrorCode::ConfirmationMissing
    );
}

#[test]
fn fr_mcp_18_commands_run_while_a_confirm_request_waits() {
    let lab = over_threshold();
    let draft = lab.draft("kitchen");
    let est = lab.estimate(&draft);
    request_answered(&lab, &est, "rgn", |lab, ev| {
        // The state lock is free: ordinary commands answer at once.
        assert!(lab.core.dispatch("rgn_spend_get", json!({})).is_ok());
        assert!(
            lab.core
                .dispatch("project_get", json!({}))
                .unwrap()
                .is_object()
        );
        answer(lab, &ev, "approved");
    });
}

#[test]
fn fr_mcp_42_over_the_cap_goes_back_to_the_agent_without_a_dialog() {
    let lab = Lab::new();
    lab.core
        .dispatch("rgn_spend_set", json!({"cap": 2, "threshold": 1}))
        .unwrap();
    let est = lab.estimate(&lab.draft("kitchen"));
    let e = lab
        .core
        .dispatch(
            "rgn_confirm_request",
            json!({"estimate_id": est["estimate_id"], "kind": "rgn"}),
        )
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::OverSpendCap);
    assert_eq!(e.detail, json!({"spend": 0.0, "estimate": 3.0, "cap": 2.0}));
    assert!(lab.events_named("rgn:confirm-requested").is_empty());
}

#[test]
fn fr_rgn_48_unknown_or_other_kind_estimate_is_unknown_id() {
    let lab = over_threshold();
    let est = lab.estimate(&lab.draft("kitchen"));
    for input in [
        json!({"estimate_id": "est-nope", "kind": "rgn"}),
        json!({"estimate_id": est["estimate_id"], "kind": "gen"}),
    ] {
        let r = lab.core.dispatch("rgn_confirm_request", input);
        assert_eq!(field(r), (ErrorCode::UnknownId, Some("estimate_id".into())));
    }
}

// ---------------------------------------------------------------- records (FR-RGN-47, 52, 53, FR-MCP-23, 29)

#[test]
fn fr_mcp_23_fr_rgn_52_53_agent_jobs_carry_origin_and_their_request() {
    let lab = Lab::new();
    let owner = lab.run("owner kitchen");
    lab.core
        .dispatch("rgn_job_dismiss", json!({"job_id": owner}))
        .unwrap();
    let draft = lab.draft("agent kitchen");
    let est = lab.estimate(&draft);
    let agent = agent_submit(&lab, &draft, &est, json!([])).unwrap();
    lab.drive();
    // job.json: a top-level `origin` on the agent's job only (schema §4.6).
    let raw = |id: Ulid| -> Value {
        let path = lab
            .project_dir
            .join(crate::manifest::job_dir(id))
            .join(crate::job::JOB_FILE);
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    };
    assert_eq!(raw(agent)["origin"], json!("agent"));
    assert!(raw(owner).get("origin").is_none());
    let rows = lab.core.dispatch("rgn_iterations_list", json!({})).unwrap();
    let row = |id: Ulid| {
        rows.as_array()
            .unwrap()
            .iter()
            .find(|r| r["job_id"] == json!(id))
            .unwrap()
            .clone()
    };
    let a = row(agent);
    assert_eq!(a["origin"], json!("agent"));
    assert_eq!(a["request"]["model_id"], json!("fake-white-edit"));
    assert!(
        a["request"]["final_prompt"]
            .as_str()
            .unwrap()
            .starts_with("agent kitchen"),
        "the prompt as sent"
    );
    assert!(a["request"]["controls"].is_object());
    let o = row(owner);
    assert_eq!(
        (o["origin"].clone(), o["request"].clone()),
        (Value::Null, Value::Null)
    );
}

// ---------------------------------------------------------------- guards (FR-RGN-50, FR-MCP-27/28)

#[test]
fn fr_rgn_50_fr_mcp_27_job_pending_while_the_owners_fetched_job_is_unresolved() {
    let lab = Lab::new();
    let owner = lab.run("owner kitchen");
    assert_eq!(lab.job(owner).state, JobState::Fetched);
    let draft = lab.draft("agent");
    let est = lab.estimate(&draft);
    let e = agent_submit(&lab, &draft, &est, json!([])).unwrap_err();
    assert_eq!(e.code, ErrorCode::JobPending);
    assert_eq!(e.detail["job_id"], json!(owner));
    // The owner's accept still succeeds afterwards.
    let c = lab.candidates(owner)[0].id;
    lab.core
        .dispatch(
            "rgn_candidate_accept",
            json!({"job_id": owner, "candidate_id": c}),
        )
        .unwrap();
    // Once resolved, the agent may submit; its own fetched job then doesn't block it (the
    // known limit, FR-MCP-27): its next submit closes it.
    lab.core
        .dispatch("rgn_job_dismiss", json!({"job_id": owner}))
        .unwrap();
    let mine = agent_submit(&lab, &draft, &est, json!([])).unwrap();
    lab.drive();
    lab.clock.advance(Duration::from_secs(60));
    let est2 = lab.estimate(&lab.draft("agent again"));
    agent_submit(&lab, &lab.draft("agent again"), &est2, json!([])).unwrap();
    assert_eq!(lab.job(mine).state, JobState::Closed);
}

#[test]
fn fr_mcp_28_an_agent_cancels_only_its_own_jobs() {
    let lab = Lab::new();
    let owner = lab.submit("owner kitchen");
    let r = lab.core.dispatch(
        "rgn_job_cancel",
        json!({"job_id": owner, "origin": "agent"}),
    );
    let e = r.unwrap_err();
    assert_eq!(e.code, ErrorCode::NotAgentJob);
    assert_eq!(e.detail["job_id"], json!(owner));
    assert_eq!(lab.job(owner).state, JobState::Submitted, "the job runs on");
    lab.core
        .dispatch("rgn_job_cancel", json!({"job_id": owner}))
        .unwrap();
    let draft = lab.draft("agent");
    let est = lab.estimate(&draft);
    let mine = agent_submit(&lab, &draft, &est, json!([])).unwrap();
    let out = lab
        .core
        .dispatch("rgn_job_cancel", json!({"job_id": mine, "origin": "agent"}))
        .unwrap();
    assert_eq!(out, json!({"result": "canceled"}));
}

#[test]
fn fr_rgn_54_cancel_with_project_id_finds_only_the_open_projects_jobs() {
    let lab = Lab::new();
    let id = lab.submit("kitchen");
    let pid = lab.core.dispatch("project_get", json!({})).unwrap()["project_id"].clone();
    lab.close();
    // Without `project_id` the runner's job of a closed project is still found (as today).
    let r = lab
        .core
        .dispatch("rgn_job_cancel", json!({"job_id": id, "project_id": pid}));
    assert_eq!(code(r), ErrorCode::NoProject);
    lab.open();
    let other = other_id();
    let r = lab
        .core
        .dispatch("rgn_job_cancel", json!({"job_id": id, "project_id": other}));
    assert_eq!(field(r), (ErrorCode::UnknownId, Some("project_id".into())));
    lab.core
        .dispatch("rgn_job_cancel", json!({"job_id": id, "project_id": pid}))
        .unwrap();
}

// ---------------------------------------------------------------- GEN (FR-GEN-37/38/39)

fn gen_draft(prompt: &str) -> Value {
    json!({
        "model_id": "fake-gen-wh",
        "size": {"mode": "grid", "cols": 30, "rows": 40, "pps": 70},
        "typed_prompt": prompt,
    })
}

fn gen_agent_submit(lab: &Lab, draft: &Value) -> Result<Ulid, CoreError> {
    let est = lab
        .core
        .dispatch("gen_job_estimate", json!({"draft": draft}))
        .unwrap();
    lab.core
        .dispatch(
            "gen_job_submit",
            json!({"draft": draft, "estimate_id": est["estimate_id"],
                   "confirmations": ["threshold", "unknown_cost"], "origin": "agent"}),
        )
        .map(|v| v["job_id"].as_str().unwrap().parse().unwrap())
}

#[test]
fn fr_gen_37_39_agent_new_image_confirm_carries_the_size_line_and_origin() {
    let lab = Lab::new();
    // Below the fake New image job's cost (1 unit per image).
    lab.core
        .dispatch("rgn_spend_set", json!({"cap": 100, "threshold": 0.5}))
        .unwrap();
    let draft = gen_draft("crypt");
    assert_eq!(
        code(gen_agent_submit(&lab, &draft)),
        ErrorCode::ConfirmationMissing,
        "its own confirmations are ignored"
    );
    let est = lab
        .core
        .dispatch("gen_job_estimate", json!({"draft": draft}))
        .unwrap();
    request_answered(&lab, &est, "gen", |lab, ev| {
        assert_eq!(ev["kind"], json!("gen"));
        assert_eq!(ev["output"]["mode"], json!("wh"));
        assert!(ev["output"]["w"].is_u64() && ev["output"]["h"].is_u64());
        assert_eq!(ev["sketch"], json!(false));
        answer(lab, &ev, "approved");
    });
    let id = gen_agent_submit(&lab, &draft).unwrap();
    assert_eq!(lab.job(id).extra["origin"], json!("agent"));
}

#[test]
fn fr_gen_38_agent_pick_job_pending_patches_present_and_drop_patches() {
    let lab = Lab::new();
    // An accepted patch on the canvas, the owner's job then dismissed.
    let owner = lab.run("owner patch");
    let c = lab.candidates(owner)[0].id;
    lab.core
        .dispatch(
            "rgn_candidate_accept",
            json!({"job_id": owner, "candidate_id": c}),
        )
        .unwrap();
    // The owner's New image job, fetched and unresolved: an agent pick is `job_pending`.
    lab.core
        .dispatch("rgn_job_dismiss", json!({"job_id": owner}))
        .unwrap();
    lab.clock.advance(Duration::from_secs(60));
    let est = lab
        .core
        .dispatch("gen_job_estimate", json!({"draft": gen_draft("owner")}))
        .unwrap();
    let owner_gen: Ulid = lab
        .core
        .dispatch(
            "gen_job_submit",
            json!({"draft": gen_draft("owner"), "estimate_id": est["estimate_id"], "confirmations": est["needs"]}),
        )
        .map(|v| v["job_id"].as_str().unwrap().parse().unwrap())
        .unwrap();
    lab.drive();
    let oc = lab.candidates(owner_gen)[0].id;
    let pick = |job: Ulid, cand: Ulid, drop: bool| {
        lab.core.dispatch(
            "gen_candidate_pick",
            json!({"job_id": job, "candidate_id": cand, "origin": "agent", "drop_patches": drop}),
        )
    };
    let e = pick(owner_gen, oc, true).unwrap_err();
    assert_eq!(
        (e.code, e.detail["job_id"].clone()),
        (ErrorCode::JobPending, json!(owner_gen))
    );
    lab.core
        .dispatch("rgn_job_dismiss", json!({"job_id": owner_gen}))
        .unwrap();
    // The agent's own job: patch layers need `drop_patches`.
    lab.clock.advance(Duration::from_secs(60));
    let mine = gen_agent_submit(&lab, &gen_draft("agent")).unwrap();
    lab.drive();
    let mc = lab.candidates(mine)[0].id;
    let e = pick(mine, mc, false).unwrap_err();
    assert_eq!(
        (e.code, e.detail["count"].clone()),
        (ErrorCode::PatchesPresent, json!(1))
    );
    let out = pick(mine, mc, true).unwrap();
    assert!(out["revision_id"].is_string());
    let layers = lab.core.dispatch("project_get", json!({})).unwrap()["layers"].clone();
    assert_eq!(layers.as_array().unwrap().len(), 1, "the base image only");
}

// ---------------------------------------------------------------- project_id (FR-MCP-12, FR-PRJ-63, FR-RGN-54, FR-EXP-35, FR-REF-30)

#[test]
fn fr_mcp_12_fr_prj_63_fr_rgn_54_fr_exp_35_fr_ref_30_project_id_mismatch_on_every_amended_command()
{
    let lab = Lab::new();
    let job = lab.run("kitchen");
    let cand = lab.candidates(job)[0].id;
    let pid: Ulid = lab.core.dispatch("project_get", json!({})).unwrap()["project_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let src = lab.dir.path().join("outside").join("rooms.png");
    let settings = json!({"grid": {"mode": "px", "source_px_per_square": null}, "target_px_per_square": null, "format": "png"});
    let inputs = |id: Ulid| {
        vec![
            ("project_get", json!({"project_id": id})),
            (
                "project_folder_list",
                json!({"project_id": id, "folder": "references"}),
            ),
            (
                "project_folder_add",
                json!({"project_id": id, "folder": "references", "paths": [src.to_string_lossy()]}),
            ),
            ("project_list_revisions", json!({"project_id": id})),
            ("rgn_iterations_list", json!({"project_id": id})),
            ("rgn_job_cancel", json!({"project_id": id, "job_id": job})),
            (
                "rgn_candidate_star",
                json!({"project_id": id, "job_id": job, "candidate_id": cand, "starred": true}),
            ),
            (
                "rgn_candidate_discard",
                json!({"project_id": id, "job_id": job, "candidate_id": cand}),
            ),
            (
                "rgn_candidate_accept",
                json!({"project_id": id, "job_id": job, "candidate_id": cand}),
            ),
            (
                "gen_candidate_pick",
                json!({"project_id": id, "job_id": job, "candidate_id": cand}),
            ),
            (
                "ref_resolve",
                json!({"project_id": id, "model_id": "fake-white-edit"}),
            ),
            (
                "export_plan",
                json!({"project_id": id, "settings": settings}),
            ),
            (
                "export_start",
                json!({"project_id": id, "settings": settings, "format_override": "png"}),
            ),
            (
                "mcp_image_get",
                json!({"project_id": id, "source": "working"}),
            ),
        ]
    };
    let before = lab.persisted();
    for (name, input) in inputs(other_id()) {
        let r = lab.core.dispatch(name, input);
        assert_eq!(
            field(r),
            (ErrorCode::UnknownId, Some("project_id".into())),
            "{name}"
        );
    }
    assert_eq!(lab.persisted(), before, "nothing written");
    // The right id works as before.
    for name in [
        "project_get",
        "project_list_revisions",
        "rgn_iterations_list",
    ] {
        assert!(
            lab.core.dispatch(name, json!({"project_id": pid})).is_ok(),
            "{name}"
        );
    }
    lab.core
        .dispatch(
            "rgn_candidate_star",
            json!({"project_id": pid, "job_id": job, "candidate_id": cand, "starred": true}),
        )
        .unwrap();
    // `export_file` checks the id like the others.
    let file = lab
        .project_dir
        .join("working")
        .read_dir()
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let r = lab.core.dispatch(
        "export_file",
        json!({"project_id": other_id(), "source": file.to_string_lossy(), "format": "png", "dest": "exports"}),
    );
    assert_eq!(field(r), (ErrorCode::UnknownId, Some("project_id".into())));
    // No open project: `no_project` for every command given an id (`project_get` included).
    lab.close();
    for (name, input) in inputs(pid) {
        assert_eq!(
            code(lab.core.dispatch(name, input)),
            ErrorCode::NoProject,
            "{name}"
        );
    }
    assert_eq!(
        lab.core.dispatch("project_get", json!({})).unwrap(),
        Value::Null
    );
    assert_eq!(
        lab.core.dispatch("project_get", Value::Null).unwrap(),
        Value::Null
    );
}

// ---------------------------------------------------------------- events (FR-PRJ-60, 61)

#[test]
fn fr_prj_60_committed_carries_the_head_revision() {
    let lab = Lab::new();
    lab.run("kitchen");
    let ev = lab.events_named("project:committed");
    let last = ev.last().unwrap();
    let snap = lab.core.dispatch("project_get", json!({})).unwrap();
    assert_eq!(last["head_revision"], snap["head_revision"]);
    assert_eq!(last["seq"], snap["commit_seq"]);
}

#[test]
fn fr_prj_61_folder_and_library_events() {
    let lab = Lab::new();
    let pid = lab.core.dispatch("project_get", json!({})).unwrap()["project_id"].clone();
    let src = lab.dir.path().join("outside").join("rooms.png");
    lab.core
        .dispatch(
            "project_folder_add",
            json!({"folder": "references", "paths": [src.to_string_lossy()]}),
        )
        .unwrap();
    assert_eq!(
        lab.events_named("project:folder-changed"),
        vec![json!({"project_id": pid, "folder": "references"})]
    );
    lab.core
        .dispatch(
            "gen_project_create",
            json!({"section": "tokens", "name": "Ghoul"}),
        )
        .unwrap();
    lab.core
        .dispatch(
            "project_create",
            json!({"section": "items", "paths": [src.to_string_lossy()]}),
        )
        .unwrap();
    assert_eq!(
        lab.events_named("library:changed"),
        vec![json!({"section": "tokens"}), json!({"section": "items"})]
    );
}

// ---------------------------------------------------------------- show request (FR-PRJ-62, FR-MCP-21)

fn show(lab: &Lab, path: &std::path::Path, window: impl FnOnce(&Lab, Value)) -> Value {
    let before = lab.events_named("project:show-requested").len();
    std::thread::scope(|s| {
        let core = &lab.core;
        let p = path.to_string_lossy().into_owned();
        let h = s.spawn(move || core.dispatch("project_show_request", json!({"path": p})));
        let ev = wait_event(lab, "project:show-requested", before + 1);
        window(lab, ev);
        h.join().unwrap().unwrap()
    })
}

#[test]
fn fr_prj_62_show_request_opened_refused_and_timeout() {
    let lab = Lab::new();
    // Already open: no request.
    let out = lab
        .core
        .dispatch(
            "project_show_request",
            json!({"path": lab.project_dir.to_string_lossy()}),
        )
        .unwrap();
    assert_eq!(out["outcome"], json!("opened"));
    assert!(lab.events_named("project:show-requested").is_empty());
    lab.close();
    let out = show(&lab, &lab.project_dir, |lab, ev| {
        assert!(ev["request_id"].is_string());
        // The window opens it through its guards (no lock held meanwhile), then answers.
        lab.open();
        lab.core
            .dispatch(
                "project_show_answer",
                json!({"request_id": ev["request_id"], "outcome": "opened"}),
            )
            .unwrap();
    });
    assert_eq!(out["outcome"], json!("opened"));
    assert_eq!(out["project"]["has_image"], json!(true));
    assert!(out["project"]["project_id"].is_string());
    lab.close();
    let out = show(&lab, &lab.project_dir, |lab, ev| {
        lab.core
            .dispatch(
                "project_show_answer",
                json!({"request_id": ev["request_id"], "outcome": "refused", "reason": "owner_cancelled"}),
            )
            .unwrap();
    });
    assert_eq!(
        out,
        json!({"outcome": "refused", "reason": "owner_cancelled"})
    );
    let out = show(&lab, &lab.project_dir, |lab, _| {
        lab.clock.advance(Duration::from_secs(30));
    });
    assert_eq!(out, json!({"outcome": "refused", "reason": "timeout"}));
    let ev = lab
        .events_named("project:show-requested")
        .last()
        .unwrap()
        .clone();
    let late = lab.core.dispatch(
        "project_show_answer",
        json!({"request_id": ev["request_id"], "outcome": "opened"}),
    );
    assert_eq!(
        field(late),
        (ErrorCode::UnknownId, Some("request_id".into()))
    );
    let missing = lab.dir.path().join("lib").join("Maps").join("Nope");
    let r = lab.core.dispatch(
        "project_show_request",
        json!({"path": missing.to_string_lossy()}),
    );
    assert_eq!(code(r), ErrorCode::NotFound);
}

// ---------------------------------------------------------------- mcp_image_get (FR-MCP-30)

fn image(lab: &Lab, source: Value, max_px: Option<u32>) -> Result<Value, CoreError> {
    let pid = lab.core.dispatch("project_get", json!({})).unwrap()["project_id"].clone();
    let mut input = json!({"project_id": pid, "source": source});
    if let Some(m) = max_px {
        input["max_px"] = json!(m);
    }
    lab.core.dispatch("mcp_image_get", input)
}

fn jpeg_size(out: &Value) -> (u32, u32) {
    let bytes = crate::b64::decode(out["jpeg_b64"].as_str().unwrap()).unwrap();
    assert_eq!(&bytes[..2], &[0xFF, 0xD8], "a JPEG");
    let img = image::load_from_memory(&bytes).unwrap();
    (img.width(), img.height())
}

#[test]
fn fr_mcp_30_image_get_sizes_within_bounds_never_upscaled() {
    let lab = Lab::new();
    let out = image(&lab, json!("working"), None).unwrap();
    assert_eq!(
        (out["width"].clone(), out["height"].clone()),
        (json!(1200), json!(900))
    );
    assert_eq!(jpeg_size(&out), (1024, 768), "default 1024");
    assert!((out["scale"].as_f64().unwrap() - 1024.0 / 1200.0).abs() < 1e-9);
    assert!(out["path"].as_str().unwrap().contains("working"));
    assert_eq!(
        jpeg_size(&image(&lab, json!("working"), Some(256)).unwrap()),
        (256, 192)
    );
    let full = image(&lab, json!("working"), Some(2048)).unwrap();
    assert_eq!(
        (jpeg_size(&full), full["scale"].clone()),
        ((1200, 900), json!(1.0))
    );
    for bad in [255, 2049] {
        let r = image(&lab, json!("working"), Some(bad));
        assert_eq!(field(r), (ErrorCode::InvalidInput, Some("max_px".into())));
    }
    let crop = image(
        &lab,
        json!({"region": {"rect": {"x": 100, "y": 50, "w": 400, "h": 300}}}),
        None,
    )
    .unwrap();
    assert_eq!(
        (jpeg_size(&crop), crop["width"].clone()),
        ((400, 300), json!(400))
    );
    let r = image(
        &lab,
        json!({"region": {"rect": {"x": 1000, "y": 0, "w": 400, "h": 300}}}),
        None,
    );
    assert_eq!(field(r), (ErrorCode::InvalidInput, Some("rect".into())));
}

#[test]
fn fr_mcp_30_image_get_candidates_and_files_inside_the_project_only() {
    let lab = Lab::new();
    let job = lab.run("kitchen");
    let cand = lab.candidates(job)[0].id;
    let out = image(
        &lab,
        json!({"candidate": {"job_id": job, "candidate_id": cand}}),
        None,
    )
    .unwrap();
    assert!(out["path"].as_str().unwrap().contains("results"));
    let blended = image(
        &lab,
        json!({"candidate": {"job_id": job, "candidate_id": cand, "blended": true}}),
        None,
    )
    .unwrap();
    assert!(blended["width"].as_u64().unwrap() > 0);
    let r = image(
        &lab,
        json!({"candidate": {"job_id": job, "candidate_id": other_id()}}),
        None,
    );
    assert_eq!(
        field(r),
        (ErrorCode::UnknownId, Some("candidate_id".into()))
    );
    let r = image(
        &lab,
        json!({"candidate": {"job_id": other_id(), "candidate_id": cand}}),
        None,
    );
    assert_eq!(field(r), (ErrorCode::UnknownId, Some("job_id".into())));
    // A file in a project folder.
    std::fs::write(
        lab.project_dir.join("references").join("ref.png"),
        crate::test_support::png_bytes(300, 200, 9),
    )
    .unwrap();
    let f = image(
        &lab,
        json!({"file": {"folder": "references", "name": "ref.png"}}),
        None,
    )
    .unwrap();
    assert_eq!(
        (jpeg_size(&f), f["width"].clone()),
        ((300, 200), json!(300))
    );
    // Paths outside the project, unknown folders, missing and non-image files.
    for name in ["..", "../project.json", "..\\project.json", "a/b.png"] {
        let r = image(
            &lab,
            json!({"file": {"folder": "references", "name": name}}),
            None,
        );
        assert_eq!(code(r), ErrorCode::InvalidInput, "{name}");
    }
    let r = image(
        &lab,
        json!({"file": {"folder": ".pforge", "name": "x.png"}}),
        None,
    );
    assert_eq!(code(r), ErrorCode::UnknownFolder);
    let r = image(
        &lab,
        json!({"file": {"folder": "references", "name": "gone.png"}}),
        None,
    );
    assert_eq!(code(r), ErrorCode::NotFound);
    std::fs::write(
        lab.project_dir.join("references").join("notes.png"),
        b"not an image",
    )
    .unwrap();
    let r = image(
        &lab,
        json!({"file": {"folder": "references", "name": "notes.png"}}),
        None,
    );
    assert_eq!(code(r), ErrorCode::Corrupt);
}
