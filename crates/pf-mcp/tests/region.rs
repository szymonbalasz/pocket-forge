//! Slice 4's region-edit tools on a real `Core` (deterministic context, **fake provider**), with
//! a project made from the committed generated map (`fixtures/images`, KQ-22). No real provider,
//! no spend (§3.7). The "window" is a thread that answers confirm requests.
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use pf_core::Core;
use pf_core::context::{Context, RecordedEvents};
use pf_core::time::Timestamp;
use pf_mcp::EventHub;
use pf_mcp::adapter::ToolError;
use pf_mcp::tools;
use serde_json::{Value, json};

const MODEL: &str = "fake-white-edit";
/// The region the tests edit, inside the 512×640 map.
const INNER: (u32, u32, u32, u32) = (100, 150, 300, 200);

struct Env {
    _dir: tempfile::TempDir,
    core: Arc<Core>,
    events: Arc<RecordedEvents>,
    hub: EventHub,
    id: Value,
}

fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let mut ctx = Context::deterministic(dir.path().join("data"), Timestamp(1_800_000_000_000));
    ctx.library_override = Some(dir.path().join("lib"));
    let events = Arc::new(RecordedEvents::default());
    ctx.events = events.clone();
    let core = Arc::new(Core::new(ctx).unwrap());
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/images/grid-map-512x640.png");
    let out = core
        .dispatch(
            "project_create",
            json!({"section": "maps", "paths": [src.to_string_lossy()]}),
        )
        .unwrap();
    let path = out["items"][0]["path"].as_str().unwrap().to_owned();
    core.dispatch("project_open", json!({"path": path}))
        .unwrap();
    // Threshold above the fake job's cost: no dialog unless a test lowers it.
    core.dispatch("rgn_spend_set", json!({"cap": 100, "threshold": 50}))
        .unwrap();
    let id = core.dispatch("project_get", json!({})).unwrap()["project_id"].clone();
    Env {
        _dir: dir,
        core,
        events,
        hub: EventHub::default(),
        id,
    }
}

impl Env {
    fn call(&self, tool: &str, args: Value) -> Result<Value, ToolError> {
        tools::call(&*self.core, &self.hub, tools::find(tool).unwrap(), &args).map(|o| o.structured)
    }

    fn snap(&self) -> Value {
        self.core.dispatch("project_get", json!({})).unwrap()
    }

    /// The owner paints a disc mask over the inner rect (EDT's `edt_mask_submit`).
    fn paint(&self) -> Value {
        let (x, y, w, h) = INNER;
        let (cx, cy, r) = (f64::from(w) / 2.0, f64::from(h) / 2.0, f64::from(h) / 3.0);
        let bytes: Vec<u8> = (0..h)
            .flat_map(|j| (0..w).map(move |i| (i, j)))
            .map(|(i, j)| {
                let d = ((f64::from(i) - cx).powi(2) + (f64::from(j) - cy).powi(2)).sqrt();
                if d < r { 255 } else { 0 }
            })
            .collect();
        self.core
            .dispatch(
                "edt_mask_submit",
                json!({"project_id": self.id, "rect": {"x": x, "y": y, "w": w, "h": h},
                       "data_b64": base64(&bytes)}),
            )
            .unwrap();
        self.snap()["draft"]["mask_id"].clone()
    }

    /// The draft and the owner's painted mask file (FR-MCP-13: never changed by a tool).
    fn owner_state(&self) -> (Value, Option<Vec<u8>>) {
        let s = self.snap();
        let dir = PathBuf::from(s["project_dir"].as_str().unwrap());
        let file = std::fs::read(dir.join(pf_core::manifest::MANIFEST_FILE))
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|m| {
                let id = m["draft"]["mask_id"].clone();
                m["masks"]
                    .as_array()?
                    .iter()
                    .find(|k| k["id"] == id)
                    .and_then(|k| k["file"].as_str().map(str::to_owned))
            })
            .and_then(|f| std::fs::read(dir.join(f)).ok());
        (s["draft"].clone(), file)
    }

    fn drive(&self) {
        let left = pf_core::region_edit::runner::drive(&self.core, 50);
        assert!(left < 50, "the runner never finished");
    }

    /// Waits (real time, ≤ 5 s) for the `n`th `name` event.
    fn wait_event(&self, name: &str, n: usize) -> Value {
        let start = Instant::now();
        loop {
            let seen: Vec<Value> = self
                .events
                .0
                .lock()
                .unwrap()
                .iter()
                .filter(|(e, _)| e == name)
                .map(|(_, v)| v.clone())
                .collect();
            if seen.len() >= n {
                return seen[n - 1].clone();
            }
            assert!(start.elapsed() < Duration::from_secs(5), "no {name} event");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn draft(mask: Value) -> Value {
    let (x, y, w, h) = INNER;
    json!({
        "region": {"inner": {"x": x, "y": y, "w": w, "h": h}, "margin": 64},
        "mask": mask,
        "model_id": MODEL,
        "prompt": "a cracked stone altar",
    })
}

fn rect_mask() -> Value {
    json!({"shapes": [{"rect": {"x": 180, "y": 200, "w": 120, "h": 80}}]})
}

#[test]
fn fr_mcp_31_fr_mcp_13_rect_mask_submit_then_accept_leaves_the_owner_alone() {
    let e = env();
    let painted = e.paint();
    let before = e.owner_state();
    assert!(before.1.is_some(), "the painted mask file is read");

    let (x, y, w, h) = INNER;
    let fit = e
        .call(
            "region_fit",
            json!({"project_id": e.id, "inner": {"x": x, "y": y, "w": w, "h": h}, "model_id": MODEL}),
        )
        .unwrap();
    assert_eq!(fit["inner"], json!({"x": x, "y": y, "w": w, "h": h}));
    assert!(fit["sent_w"].as_u64().unwrap() > 0);

    let d = draft(rect_mask());
    let est = e
        .call(
            "region_edit_estimate",
            json!({"project_id": e.id, "draft": d}),
        )
        .unwrap();
    assert!(est["estimate_id"].is_string());
    assert_eq!(est["needs"], json!([]));
    assert!(
        est["final_prompt"]
            .as_str()
            .unwrap()
            .starts_with("a cracked stone altar"),
        "the prompt as sent (R127): {}",
        est["final_prompt"]
    );
    let sub = e
        .call(
            "region_edit_submit",
            json!({"project_id": e.id, "draft": d, "estimate_id": est["estimate_id"]}),
        )
        .unwrap();
    assert_eq!(
        sub["confirmed_in_window"], false,
        "under the threshold: no dialog"
    );
    let job_id = sub["job_id"].clone();
    let rows = e.core.dispatch("rgn_iterations_list", json!({})).unwrap();
    let row = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["job_id"] == job_id)
        .unwrap();
    assert_eq!(
        row["origin"], "agent",
        "the adapter's origin reached the core (FR-MCP-17)"
    );
    e.drive();

    let snap = e.snap();
    let cand = snap["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["job_id"] == job_id)
        .expect("the fake job returned candidates")["id"]
        .clone();
    let layers = snap["layers"].as_array().unwrap().len();
    let revisions = snap["revisions"].as_array().unwrap().len();
    let acc = e
        .call(
            "candidate_accept",
            json!({"project_id": e.id, "job_id": job_id, "candidate_id": cand,
                   "blend": {"feather_px": 4, "colour_match": false}}),
        )
        .unwrap();
    assert!(acc["layer_id"].is_string() && acc["revision_id"].is_string());
    let after = e.snap();
    assert_eq!(
        after["layers"].as_array().unwrap().len(),
        layers + 1,
        "a patch layer"
    );
    assert_eq!(
        after["revisions"].as_array().unwrap().len(),
        revisions + 1,
        "a History row"
    );
    let patch = after["layers"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(patch["id"], acc["layer_id"]);
    assert!(patch["mask_id"].is_string(), "{patch}");
    assert_ne!(
        patch["mask_id"], painted,
        "baked with the agent's own shape mask"
    );
    // FR-MCP-13: the owner's draft (prompt, region, mask id) and painted mask are untouched.
    assert_eq!(e.owner_state(), before);
    assert_eq!(after["draft"]["mask_id"], painted);
    // A second accept of the same candidate gets the core's refusal.
    assert!(
        e.call(
            "candidate_accept",
            json!({"project_id": e.id, "job_id": job_id, "candidate_id": cand}),
        )
        .is_err()
    );
}

#[test]
fn fr_mcp_31_painted_uses_the_owners_mask_and_mask_missing_without_one() {
    let e = env();
    let d = draft(json!({"painted": true}));
    let err = e
        .call(
            "region_edit_estimate",
            json!({"project_id": e.id, "draft": d}),
        )
        .unwrap_err();
    assert_eq!(err.code, "mask_missing");
    let painted = e.paint();
    let before = e.owner_state();
    let est = e
        .call(
            "region_edit_estimate",
            json!({"project_id": e.id, "draft": d}),
        )
        .unwrap();
    let sub = e
        .call(
            "region_edit_submit",
            json!({"project_id": e.id, "draft": d, "estimate_id": est["estimate_id"]}),
        )
        .unwrap();
    let dir = PathBuf::from(e.snap()["project_dir"].as_str().unwrap());
    let job: Value = serde_json::from_slice(
        &std::fs::read(
            dir.join(pf_core::manifest::JOBS_DIR)
                .join(sub["job_id"].as_str().unwrap())
                .join(pf_core::job::JOB_FILE),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(job["mask_id"], painted, "the owner's painted mask, by id");
    assert_eq!(e.owner_state(), before, "and never changed (FR-MCP-13)");
}

#[test]
fn fr_mcp_41_over_the_threshold_the_window_confirms_or_declines() {
    let e = env();
    e.core
        .dispatch("rgn_spend_set", json!({"cap": 100, "threshold": 1}))
        .unwrap();
    let d = draft(rect_mask());
    let submit = |n: usize, outcome: &'static str| {
        let est = e
            .call(
                "region_edit_estimate",
                json!({"project_id": e.id, "draft": d}),
            )
            .unwrap();
        assert_eq!(est["needs"], json!(["threshold"]));
        std::thread::scope(|s| {
            let ev = &e;
            let window = s.spawn(move || {
                let req = ev.wait_event("rgn:confirm-requested", n);
                ev.core
                    .dispatch(
                        "rgn_confirm_answer",
                        json!({"request_id": req["request_id"], "outcome": outcome}),
                    )
                    .unwrap();
            });
            let r = e.call(
                "region_edit_submit",
                json!({"project_id": e.id, "draft": d, "estimate_id": est["estimate_id"]}),
            );
            window.join().unwrap();
            r
        })
    };
    let declined = submit(1, "declined").unwrap_err();
    assert_eq!(declined.code, "confirm_declined");
    let rows = e.core.dispatch("rgn_iterations_list", json!({})).unwrap();
    assert_eq!(rows, json!([]), "a declined job is never recorded");
    let ok = submit(2, "approved").unwrap();
    assert_eq!(ok["confirmed_in_window"], true);
    assert!(ok["job_id"].is_string());
}

#[test]
fn fr_mcp_12_region_tools_refuse_a_project_that_isnt_open() {
    let e = env();
    let other = json!("01J0000000000000000000000Z");
    let (x, y, w, h) = INNER;
    let calls = [
        (
            "region_fit",
            json!({"project_id": other, "inner": {"x": x, "y": y, "w": w, "h": h}}),
        ),
        (
            "region_edit_estimate",
            json!({"project_id": other, "draft": draft(rect_mask())}),
        ),
        (
            "region_edit_submit",
            json!({"project_id": other, "draft": draft(rect_mask()), "estimate_id": "x"}),
        ),
        (
            "candidate_accept",
            json!({"project_id": other, "job_id": "01J00000000000000000000001",
                   "candidate_id": "01J00000000000000000000002"}),
        ),
    ];
    for (tool, args) in calls {
        let err = e.call(tool, args).unwrap_err();
        assert_eq!(err.code, "project_not_open", "{tool}");
        assert_eq!(err.detail["open"]["project_id"], e.id, "{tool}");
    }
    // No confirm dialog was opened for the wrong project.
    assert!(
        e.events
            .0
            .lock()
            .unwrap()
            .iter()
            .all(|(n, _)| n != "rgn:confirm-requested")
    );
}

#[test]
fn fr_mcp_31_fr_mcp_11_bad_masks_and_stale_estimates() {
    let e = env();
    e.paint();
    let est = |mask: Value| {
        e.call(
            "region_edit_estimate",
            json!({"project_id": e.id, "draft": draft(mask)}),
        )
        .unwrap_err()
    };
    let both =
        est(json!({"painted": true, "shapes": [{"rect": {"x": 0, "y": 0, "w": 1, "h": 1}}]}));
    assert_eq!(
        (both.code.as_str(), both.field.as_deref()),
        ("invalid_input", Some("draft.mask"))
    );
    let neither = est(json!({}));
    assert_eq!(
        (neither.code.as_str(), neither.field.as_deref()),
        ("invalid_input", Some("draft.mask"))
    );
    // The schema refuses a wrong type; the core refuses a malformed shape under draft.mask.
    let schema = est(json!({"shapes": [{"rect": {"x": "0", "y": 0, "w": 1, "h": 1}}]}));
    assert_eq!(schema.code, "invalid_input");
    let core = est(json!({"shapes": [{"polygon": {"points": [[0, 0], [1, 1]]}}]}));
    assert_eq!(
        (core.code.as_str(), core.field.as_deref()),
        ("invalid_input", Some("draft.mask"))
    );
    let empty = est(json!({"shapes": [{"rect": {"x": 0, "y": 0, "w": 20, "h": 20}}]}));
    assert_eq!(empty.code, "mask_empty");
    // An estimate id the session doesn't hold: estimate again.
    let stale = e
        .call(
            "region_edit_submit",
            json!({"project_id": e.id, "draft": draft(rect_mask()), "estimate_id": "nope"}),
        )
        .unwrap_err();
    assert_eq!(stale.code, "estimate_stale");
}

#[test]
fn fr_mcp_25_job_active_while_the_owners_job_runs_and_accept_after_the_owner() {
    let e = env();
    let painted = e.paint();
    // The owner's own job (no origin), running.
    let (x, y, w, h) = INNER;
    let owner = json!({"region": {"inner": {"x": x, "y": y, "w": w, "h": h}, "margin": 64},
                       "mask_id": painted, "model_id": MODEL, "final_prompt": "owner"});
    let est = e
        .core
        .dispatch("rgn_job_estimate", json!({"draft": owner}))
        .unwrap();
    let owner_job = e
        .core
        .dispatch(
            "rgn_job_submit",
            json!({"draft": owner, "estimate_id": est["estimate_id"], "confirmations": []}),
        )
        .unwrap()["job_id"]
        .clone();
    let d = draft(rect_mask());
    let est = e
        .call(
            "region_edit_estimate",
            json!({"project_id": e.id, "draft": d}),
        )
        .unwrap();
    let err = e
        .call(
            "region_edit_submit",
            json!({"project_id": e.id, "draft": d, "estimate_id": est["estimate_id"]}),
        )
        .unwrap_err();
    assert_eq!(err.code, "job_active");
    assert_eq!(err.detail["job_id"], owner_job);

    // The owner accepts candidate 1; the agent then tries another candidate of the same job.
    e.drive();
    let cands: Vec<Value> = e.snap()["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["job_id"] == owner_job)
        .map(|c| c["id"].clone())
        .collect();
    assert!(cands.len() >= 2, "the fake returns several candidates");
    e.core
        .dispatch(
            "rgn_candidate_accept",
            json!({"job_id": owner_job, "candidate_id": cands[0]}),
        )
        .unwrap();
    let layers = e.snap()["layers"].as_array().unwrap().len();
    let err = e
        .call(
            "candidate_accept",
            json!({"project_id": e.id, "job_id": owner_job, "candidate_id": cands[1]}),
        )
        .unwrap_err();
    // The core's own refusal comes back unchanged (FR-MCP-25), and nothing is added.
    let direct = e
        .core
        .dispatch(
            "rgn_candidate_accept",
            json!({"job_id": owner_job, "candidate_id": cands[1]}),
        )
        .unwrap_err();
    let direct = ToolError::from(direct);
    assert_eq!(
        (err.code.as_str(), err.field.clone()),
        (direct.code.as_str(), direct.field)
    );
    assert_eq!(e.snap()["layers"].as_array().unwrap().len(), layers);
}

#[test]
fn fr_mcp_42_over_the_cap_goes_back_without_a_dialog() {
    let e = env();
    e.core
        .dispatch("rgn_spend_set", json!({"cap": 1, "threshold": null}))
        .unwrap();
    let d = draft(rect_mask());
    let est = e
        .call(
            "region_edit_estimate",
            json!({"project_id": e.id, "draft": d}),
        )
        .unwrap();
    assert_eq!(est["over_cap"], true);
    let err = e
        .call(
            "region_edit_submit",
            json!({"project_id": e.id, "draft": d, "estimate_id": est["estimate_id"]}),
        )
        .unwrap_err();
    assert_eq!(err.code, "over_spend_cap");
    assert!(
        e.events
            .0
            .lock()
            .unwrap()
            .iter()
            .all(|(n, _)| n != "rgn:confirm-requested")
    );
}

#[test]
fn fr_mcp_40_tool_inputs_have_no_confirmations_field() {
    let e = env();
    let err = e
        .call(
            "region_edit_submit",
            json!({"project_id": e.id, "draft": draft(rect_mask()), "estimate_id": "x",
                   "confirmations": ["threshold"]}),
        )
        .unwrap_err();
    assert_eq!(
        (err.code.as_str(), err.field.as_deref()),
        ("invalid_input", Some("confirmations"))
    );
}
