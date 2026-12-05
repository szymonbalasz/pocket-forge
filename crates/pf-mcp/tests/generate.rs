//! MCP slice 3 integration (mcp-endpoint §13): the Generate tools on a real `Core` with the
//! **fake provider**, a manual clock, the endpoint's event hub teed with recorded events, and a
//! "window" thread that answers confirm requests through the core command. Generated images only
//! (KQ-22); no real provider, no spend (§3.7).
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use pf_core::Core;
use pf_core::context::{Clock, Context, ManualClock, RecordedEvents, UlidGen};
use pf_core::time::Timestamp;
use pf_mcp::adapter::ToolError;
use pf_mcp::tools::{self, ToolOutput};
use pf_mcp::{EventHub, Tee};
use serde_json::{Value, json};

const T0: i64 = 1_800_000_000_000;

struct SharedClock(Arc<ManualClock>);

impl Clock for SharedClock {
    fn now(&self) -> Timestamp {
        self.0.now()
    }
}

struct H {
    _dir: tempfile::TempDir,
    root: PathBuf,
    core: Core,
    hub: Arc<EventHub>,
    events: Arc<RecordedEvents>,
    clock: Arc<ManualClock>,
    /// The open project's id.
    id: Value,
}

impl H {
    fn core_only() -> H {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let clock = Arc::new(ManualClock::new(Timestamp(T0)));
        let events = Arc::new(RecordedEvents::default());
        let hub = Arc::new(EventHub::default());
        let mut ctx = Context::deterministic(root.join("data"), Timestamp(T0));
        ctx.library_override = Some(root.join("lib"));
        ctx.clock = Box::new(SharedClock(clock.clone()));
        ctx.ids = Box::new(UlidGen);
        ctx.events = Arc::new(Tee(vec![events.clone(), hub.clone()]));
        let core = Core::new(ctx).unwrap();
        core.dispatch("rgn_spend_set", json!({"cap": 100, "threshold": 50}))
            .unwrap();
        H {
            _dir: dir,
            root,
            core,
            hub,
            events,
            clock,
            id: Value::Null,
        }
    }

    /// An empty New image Maps project "Crypt", open (FR-GEN-03).
    fn new() -> H {
        let mut h = H::core_only();
        let out = h
            .core
            .dispatch(
                "gen_project_create",
                json!({"section": "maps", "name": "Crypt"}),
            )
            .unwrap();
        h.open(out["path"].as_str().unwrap());
        h
    }

    /// A Maps project made from a generated 512 × 512 image, open.
    fn with_image() -> H {
        let mut h = H::core_only();
        let src = h.root.join("outside").join("rooms.png");
        std::fs::create_dir_all(src.parent().unwrap()).unwrap();
        image::RgbImage::from_fn(512, 512, |x, y| {
            image::Rgb([
                (x % 251) as u8,
                (y % 241) as u8,
                ((x * 7 + y * 13) % 256) as u8,
            ])
        })
        .save(&src)
        .unwrap();
        let settings = h.core.state().settings.clone();
        let items = pf_core::create::create_projects(
            &h.core.ctx,
            &settings,
            pf_core::manifest::Kind::Map,
            &[src],
            &AtomicBool::new(false),
            None,
        )
        .unwrap();
        let path = match &items[0] {
            pf_core::create::CreateItem::Created { path, .. } => path.clone(),
            other => panic!("{other:?}"),
        };
        h.open(&path.to_string_lossy());
        h
    }

    fn open(&mut self, path: &str) {
        self.core
            .dispatch("project_open", json!({ "path": path }))
            .unwrap();
        self.id = self.core.dispatch("project_get", json!({})).unwrap()["project_id"].clone();
    }

    fn call(&self, tool: &str, args: Value) -> Result<ToolOutput, ToolError> {
        tools::call(&self.core, &self.hub, tools::find(tool).unwrap(), &args)
    }

    fn ok(&self, tool: &str, args: Value) -> Value {
        self.call(tool, args)
            .unwrap_or_else(|e| panic!("{tool}: {e:?}"))
            .structured
    }

    fn err(&self, tool: &str, args: Value) -> ToolError {
        match self.call(tool, args) {
            Ok(out) => panic!("{tool} succeeded: {}", out.structured),
            Err(e) => e,
        }
    }

    fn spend(&self, cap: Value, threshold: Value) {
        self.core
            .dispatch("rgn_spend_set", json!({"cap": cap, "threshold": threshold}))
            .unwrap();
    }

    fn drive(&self) {
        let left = pf_core::region_edit::runner::drive(&self.core, 50);
        assert!(left < 50, "the runner never finished");
    }

    fn named(&self, name: &str) -> Vec<Value> {
        self.events
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|(n, _)| n == name)
            .map(|(_, p)| p.clone())
            .collect()
    }

    /// Waits (real time, ≤ 5 s) for the `n`th `name` event.
    fn wait_event(&self, name: &str, n: usize) -> Value {
        let start = Instant::now();
        loop {
            if let Some(p) = self.named(name).get(n - 1) {
                return p.clone();
            }
            assert!(start.elapsed() < Duration::from_secs(5), "no {name} event");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn estimate(&self, prompt: &str) -> (Value, Value) {
        let draft = gen_draft(prompt);
        let est = self.ok(
            "generate_estimate",
            json!({"project_id": self.id, "draft": draft}),
        );
        (draft, est)
    }

    fn submit(&self, draft: &Value, est: &Value) -> Result<ToolOutput, ToolError> {
        self.call(
            "generate_submit",
            json!({"project_id": self.id, "draft": draft, "estimate_id": est["estimate_id"]}),
        )
    }

    /// `generate_submit` on its own thread while the "window" answers the confirm dialog.
    fn submit_answered(
        &self,
        draft: &Value,
        est: &Value,
        window: impl FnOnce(&H, Value),
    ) -> Result<ToolOutput, ToolError> {
        let before = self.named("rgn:confirm-requested").len();
        std::thread::scope(|s| {
            let t = s.spawn(|| self.submit(draft, est));
            let ev = self.wait_event("rgn:confirm-requested", before + 1);
            window(self, ev);
            t.join().unwrap()
        })
    }

    fn answer(&self, ev: &Value, outcome: &str) {
        self.core
            .dispatch(
                "rgn_confirm_answer",
                json!({"request_id": ev["request_id"], "outcome": outcome}),
            )
            .unwrap();
    }

    /// An agent New image job, submitted and driven to `fetched`; its job id.
    fn agent_job(&self, prompt: &str) -> Value {
        self.clock.advance(Duration::from_secs(60));
        let (draft, est) = self.estimate(prompt);
        let job = self.submit(&draft, &est).unwrap().structured["job_id"].clone();
        self.drive();
        job
    }

    fn row(&self, job: &Value) -> Value {
        self.ok(
            "job_wait",
            json!({"project_id": self.id, "job_id": job, "timeout_s": 0}),
        )
    }

    /// The owner's job, submitted through the core as the window does (no `origin`).
    fn owner_gen_job(&self, prompt: &str) -> Value {
        self.clock.advance(Duration::from_secs(60));
        let mut draft = gen_draft(prompt);
        draft["typed_prompt"] = draft.as_object_mut().unwrap().remove("prompt").unwrap();
        let est = self
            .core
            .dispatch("gen_job_estimate", json!({ "draft": draft }))
            .unwrap();
        self.core
            .dispatch(
                "gen_job_submit",
                json!({"draft": draft, "estimate_id": est["estimate_id"], "confirmations": est["needs"]}),
            )
            .unwrap()["job_id"]
            .clone()
    }
}

fn gen_draft(prompt: &str) -> Value {
    json!({
        "model_id": "fake-gen-wh",
        "prompt": prompt,
        "size": {"mode": "grid", "cols": 30, "rows": 40, "pps": 70},
    })
}

fn ids(v: &Value) -> Vec<Value> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|c| c["candidate_id"].clone())
        .collect()
}

// ---------------------------------------------------------------- the New image loop

#[test]
fn fr_mcp_40_estimate_then_submit_below_the_threshold_runs_without_a_dialog() {
    let h = H::new();
    let (draft, est) = h.estimate("a flooded crypt");
    assert_eq!(est["needs"], json!([]));
    assert_eq!(
        est["final_prompt"].as_str().unwrap().lines().next(),
        Some("a flooded crypt")
    );
    assert!(est["estimate_id"].is_string());
    assert!(est["size_notices"].is_array());
    assert_eq!(est["spend"]["threshold"], json!(50.0));
    let out = h.submit(&draft, &est).unwrap().structured;
    assert_eq!(out["confirmed_in_window"], json!(false));
    assert!(h.named("rgn:confirm-requested").is_empty(), "no dialog");
    let job = out["job_id"].clone();
    // FR-MCP-23: the job is the agent's.
    let row = h.row(&job);
    assert_eq!(row["origin"], json!("agent"));
    assert_eq!(row["operation"], json!("generate"));
    assert_eq!(row["request"]["model_id"], json!("fake-gen-wh"));
    // FR-MCP-13: the owner's draft is untouched (a new project has none).
    let snap = h.core.dispatch("project_get", json!({})).unwrap();
    assert!(snap["draft"].is_null() || snap["draft"]["generate"].is_null());
}

#[test]
fn fr_mcp_40_estimate_counts_the_draft_prompt_as_given_like_the_panel() {
    let h = H::new();
    let (_, est) = h.estimate("a flooded crypt");
    let missing = est["controls"]["required_missing"].as_array().unwrap();
    assert!(
        !missing.iter().any(|m| m == "prompt"),
        "prompt given, still missing: {missing:?}"
    );
    let mut draft = gen_draft("");
    draft.as_object_mut().unwrap().remove("prompt");
    let est = h.ok(
        "generate_estimate",
        json!({"project_id": h.id, "draft": draft}),
    );
    assert_eq!(est["controls"]["required_missing"], json!(["prompt"]));
}

#[test]
fn fr_mcp_16_30_27_wait_view_star_discard_and_pick() {
    let h = H::new();
    let mut draft = gen_draft("a flooded crypt");
    draft["controls"] = json!({"num_samples": 3});
    let est = h.ok(
        "generate_estimate",
        json!({"project_id": h.id, "draft": draft}),
    );
    assert_eq!(est["candidate_count"], json!(3));
    let job = h.submit(&draft, &est).unwrap().structured["job_id"].clone();
    // job_wait returns on the state change the runner makes, without holding the lock.
    let waited = std::thread::scope(|s| {
        let t = s.spawn(|| {
            h.ok(
                "job_wait",
                json!({"project_id": h.id, "job_id": job, "timeout_s": 30}),
            )
        });
        std::thread::sleep(Duration::from_millis(100));
        h.drive();
        t.join().unwrap()
    });
    assert_eq!(waited["changed"], json!(true));
    assert_ne!(waited["state"], json!("submitted"));
    let row = h.row(&job);
    assert_eq!(row["state"], json!("fetched"));
    assert_eq!(
        row["changed"],
        json!(false),
        "a fetched job returns at once"
    );
    let cands = row["candidates"].as_array().unwrap();
    assert!(!cands.is_empty());
    for c in cands {
        assert!(Path::new(c["path"].as_str().unwrap()).is_file());
        one_separator(&c["path"]);
        assert!(c["width"].as_u64().unwrap() > 0);
        assert_eq!(c["status"], json!("new"));
    }
    for k in ["reference_files", "discardable", "handle_kept"] {
        assert!(row.get(k).is_none(), "{k} is tracker-only");
    }
    let c = ids(&row["candidates"]);

    // image_view: one JPEG, no bytes in the structured result (FR-MCP-14, 30).
    let v = h
        .call(
            "image_view",
            json!({"project_id": h.id, "source": {"kind": "candidate", "job_id": job, "candidate_id": c[1]}, "max_px": 256}),
        )
        .unwrap();
    let img = v.image.unwrap();
    assert_eq!(img.mime_type, "image/jpeg");
    let jpeg = b64_decode(&img.data_b64);
    let decoded = image::load_from_memory(&jpeg).unwrap();
    assert!(decoded.width().max(decoded.height()) <= 256);
    assert!(v.structured.get("jpeg_b64").is_none());
    assert_eq!(v.structured["path"], cands[1]["path"]);
    one_separator(&v.structured["path"]);
    // FR-MCP-30: the real encoded length, not an estimate from the base64 length.
    assert_eq!(v.structured["jpeg_bytes"], json!(jpeg.len()));
    let e = h.err(
        "image_view",
        json!({"project_id": h.id, "source": {"kind": "candidate", "job_id": job}}),
    );
    assert_eq!(e.field.as_deref(), Some("source.candidate_id"));

    // Star, unstar, discard.
    let arg = |cand: &Value| json!({"project_id": h.id, "job_id": job, "candidate_id": cand});
    h.ok("candidate_star", arg(&c[0]));
    assert_eq!(h.row(&job)["candidates"][0]["starred"], json!(true));
    let mut unstar = arg(&c[0]);
    unstar["starred"] = json!(false);
    h.ok("candidate_star", unstar);
    assert_eq!(h.row(&job)["candidates"][0]["starred"], json!(false));
    h.ok("candidate_discard", arg(&c[2]));
    let after = h.row(&job);
    assert_eq!(after["candidates"][2]["status"], json!("discarded"));
    assert_eq!(after["candidates"][2]["in_trash"], json!(true));

    // Pick: the candidate becomes the base image.
    let picked = h.ok("candidate_pick", arg(&c[1]));
    assert!(Path::new(picked["path"].as_str().unwrap()).is_file());
    one_separator(&picked["path"]);
    assert_eq!(picked["patches_dropped"], json!(0));
    let snap = h.core.dispatch("project_get", json!({})).unwrap();
    assert_eq!(snap["has_image"], json!(true));
    assert_eq!(snap["head_revision"], picked["revision_id"]);
    let working = h
        .call(
            "image_view",
            json!({"project_id": h.id, "source": {"kind": "working"}}),
        )
        .unwrap();
    assert_eq!(working.structured["width"], snap["width"]);
}

// ---------------------------------------------------------------- spend (FR-MCP-40–42)

#[test]
fn fr_mcp_41_over_the_threshold_waits_for_the_window_approval() {
    let h = H::new();
    h.spend(json!(100), json!(0.5));
    let (draft, est) = h.estimate("crypt");
    assert_eq!(est["needs"], json!(["threshold"]));
    let out = h
        .submit_answered(&draft, &est, |h, ev| {
            assert_eq!(ev["kind"], json!("gen"));
            assert_eq!(ev["estimate"]["estimate_id"], est["estimate_id"]);
            // Nothing is submitted while the dialog is open.
            assert!(h.row_count() == 0);
            h.answer(&ev, "approved");
        })
        .unwrap()
        .structured;
    assert_eq!(out["confirmed_in_window"], json!(true));
    assert_eq!(h.row(&out["job_id"])["state"], json!("submitted"));
    // The approval was used once: the same estimate again asks again (and times out here).
    h.drive();
    let e = h
        .submit_answered(&draft, &est, |h, _| {
            h.clock.advance(Duration::from_secs(120))
        })
        .unwrap_err();
    assert_eq!(e.code, "confirm_timeout");
}

#[test]
fn fr_mcp_41_decline_and_timeout_come_back_as_their_own_codes() {
    let h = H::new();
    h.spend(json!(100), json!(0.5));
    let (draft, est) = h.estimate("crypt");
    let e = h
        .submit_answered(&draft, &est, |h, ev| h.answer(&ev, "declined"))
        .unwrap_err();
    assert_eq!(e.code, "confirm_declined");
    assert!(e.detail["request_id"].is_string());
    let e = h
        .submit_answered(&draft, &est, |h, _| {
            h.clock.advance(Duration::from_secs(120))
        })
        .unwrap_err();
    assert_eq!(e.code, "confirm_timeout");
    assert_eq!(h.row_count(), 0, "nothing was submitted");
}

#[test]
fn fr_mcp_41_set_cap_is_collected_by_the_window_dialog_first() {
    let h = H::new();
    h.spend(Value::Null, Value::Null);
    let (draft, est) = h.estimate("crypt");
    assert_eq!(est["needs"], json!(["set_cap"]));
    let out = h
        .submit_answered(&draft, &est, |h, ev| {
            h.spend(json!(50), json!(10));
            h.answer(&ev, "approved");
        })
        .unwrap()
        .structured;
    assert!(out["job_id"].is_string());
}

#[test]
fn fr_mcp_42_over_the_spend_cap_goes_back_without_a_dialog() {
    let h = H::new();
    h.spend(json!(0.5), json!(0.1));
    let (draft, est) = h.estimate("crypt");
    assert_eq!(est["over_cap"], json!(true));
    let e = h.submit(&draft, &est).unwrap_err();
    assert_eq!(e.code, "over_spend_cap");
    assert_eq!(e.detail["cap"], json!(0.5));
    assert!(h.named("rgn:confirm-requested").is_empty());
}

#[test]
fn fr_mcp_12_a_wrong_project_never_raises_a_dialog() {
    let h = H::new();
    h.spend(json!(100), json!(0.5));
    let (draft, est) = h.estimate("crypt");
    let e = h
        .call(
            "generate_submit",
            json!({"project_id": "01J0000000000000000000000Z", "draft": draft, "estimate_id": est["estimate_id"]}),
        )
        .unwrap_err();
    assert_eq!(e.code, "project_not_open");
    assert_eq!(e.detail["open"]["name"], json!("Crypt"));
    assert!(h.named("rgn:confirm-requested").is_empty());
}

// ---------------------------------------------------------------- the owner's work (FR-MCP-25, 27, 28)

#[test]
fn fr_mcp_25_a_submit_while_a_job_runs_is_job_active() {
    let h = H::new();
    let owner = h.owner_gen_job("owner's crypt");
    let (draft, est) = h.estimate("crypt");
    let e = h.submit(&draft, &est).unwrap_err();
    assert_eq!(e.code, "job_active");
    assert_eq!(e.detail["job_id"], owner);
}

#[test]
fn fr_mcp_27_job_pending_while_the_owner_compares_then_the_owner_still_picks() {
    let h = H::new();
    let mine = h.agent_job("agent crypt");
    let mine_c = ids(&h.row(&mine)["candidates"]);
    let owner = h.owner_gen_job("owner's crypt");
    h.drive();
    assert_eq!(h.row(&owner)["state"], json!("fetched"));
    let (draft, est) = h.estimate("crypt");
    let e = h.submit(&draft, &est).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.detail["job_id"]),
        ("job_pending", &owner)
    );
    let e = h.err(
        "candidate_pick",
        json!({"project_id": h.id, "job_id": mine, "candidate_id": mine_c[0]}),
    );
    assert_eq!(e.code, "job_pending");
    // The owner's own pick still works.
    let oc = ids(&h.row(&owner)["candidates"]);
    h.core
        .dispatch(
            "gen_candidate_pick",
            json!({"job_id": owner, "candidate_id": oc[0]}),
        )
        .unwrap();
}

#[test]
fn fr_mcp_27_known_limit_the_agents_next_submit_closes_its_own_fetched_job() {
    let h = H::new();
    let first = h.agent_job("first");
    assert_eq!(h.row(&first)["state"], json!("fetched"));
    let second = h.agent_job("second");
    assert_eq!(h.row(&first)["state"], json!("closed"));
    assert_eq!(h.row(&second)["state"], json!("fetched"));
}

#[test]
fn fr_mcp_27_patches_present_then_drop_patches() {
    let h = H::with_image();
    // The owner accepts a region edit: one patch layer on the canvas.
    let rect = pf_core::manifest::Rect {
        x: 128,
        y: 128,
        w: 128,
        h: 128,
    };
    let mask_id = {
        let mut state = h.core.state();
        let install = state.settings.install_id;
        let p = state.project.as_mut().unwrap();
        pf_core::project::store::put_mask(&h.core.ctx, install, p, rect, vec![255; 128 * 128])
            .unwrap()
            .id
    };
    let rdraft = json!({
        "region": {"inner": {"x": 128, "y": 128, "w": 128, "h": 128}, "margin": 64},
        "mask_id": mask_id,
        "model_id": "fake-white-edit",
        "final_prompt": "an altar",
        "controls": {},
        "seed": null,
    });
    let est = h
        .core
        .dispatch("rgn_job_estimate", json!({ "draft": rdraft }))
        .unwrap();
    let owner = h
        .core
        .dispatch(
            "rgn_job_submit",
            json!({"draft": rdraft, "estimate_id": est["estimate_id"], "confirmations": est["needs"]}),
        )
        .unwrap()["job_id"]
        .clone();
    h.drive();
    let oc = ids(&h.row(&owner)["candidates"]);
    h.core
        .dispatch(
            "rgn_candidate_accept",
            json!({"job_id": owner, "candidate_id": oc[0]}),
        )
        .unwrap();
    // The agent's New image job, then a pick over the patch.
    let mine = h.agent_job("a new crypt");
    let c = ids(&h.row(&mine)["candidates"]);
    let arg = json!({"project_id": h.id, "job_id": mine, "candidate_id": c[0]});
    let e = h.err("candidate_pick", arg.clone());
    assert_eq!(
        (e.code.as_str(), &e.detail["count"]),
        ("patches_present", &json!(1))
    );
    let mut drop = arg;
    drop["drop_patches"] = json!(true);
    let out = h.ok("candidate_pick", drop);
    assert_eq!(out["patches_dropped"], json!(1));
    let layers = h.core.dispatch("project_get", json!({})).unwrap()["layers"].clone();
    assert_eq!(layers.as_array().unwrap().len(), 1, "the base image only");
}

#[test]
fn fr_mcp_28_job_cancel_only_cancels_the_agents_own_jobs() {
    let h = H::new();
    let owner = h.owner_gen_job("owner's crypt");
    let e = h.err("job_cancel", json!({"project_id": h.id, "job_id": owner}));
    assert_eq!(
        (e.code.as_str(), &e.detail["job_id"]),
        ("not_agent_job", &owner)
    );
    assert_eq!(
        h.row(&owner)["state"],
        json!("submitted"),
        "the owner's job runs on"
    );
    h.core
        .dispatch("rgn_job_cancel", json!({ "job_id": owner }))
        .unwrap();
    h.clock.advance(Duration::from_secs(60));
    let (draft, est) = h.estimate("crypt");
    let mine = h.submit(&draft, &est).unwrap().structured["job_id"].clone();
    let out = h.ok("job_cancel", json!({"project_id": h.id, "job_id": mine}));
    assert_eq!(out["result"], json!("canceled"));
    assert_eq!(h.row(&mine)["state"], json!("canceled"));
}

// ---------------------------------------------------------------- job_wait (FR-MCP-16, §11)

#[test]
fn fr_mcp_16_job_wait_returns_at_its_timeout_without_a_change() {
    let h = H::new();
    let (draft, est) = h.estimate("crypt");
    let job = h.submit(&draft, &est).unwrap().structured["job_id"].clone();
    let t0 = Instant::now();
    let out = h.ok(
        "job_wait",
        json!({"project_id": h.id, "job_id": job, "timeout_s": 1}),
    );
    assert!(t0.elapsed() >= Duration::from_secs(1));
    assert_eq!(out["changed"], json!(false));
    assert_eq!(out["state"], json!("submitted"));
    let e = h.err(
        "job_wait",
        json!({"project_id": h.id, "job_id": "01J0000000000000000000000A", "timeout_s": 1}),
    );
    assert_eq!(
        (e.code.as_str(), e.field.as_deref()),
        ("not_found", Some("job_id"))
    );
    let e = h.err(
        "job_wait",
        json!({"project_id": h.id, "job_id": job, "timeout_s": 61}),
    );
    assert_eq!(e.field.as_deref(), Some("timeout_s"));
}

#[test]
fn fr_mcp_16_job_wait_ends_project_not_open_when_the_owner_switches() {
    let h = H::new();
    let (draft, est) = h.estimate("crypt");
    let job = h.submit(&draft, &est).unwrap().structured["job_id"].clone();
    let e = std::thread::scope(|s| {
        let t = s.spawn(|| {
            h.call(
                "job_wait",
                json!({"project_id": h.id, "job_id": job, "timeout_s": 20}),
            )
        });
        std::thread::sleep(Duration::from_millis(100));
        h.core.dispatch("project_close", json!({})).unwrap();
        let t0 = Instant::now();
        let r = t.join().unwrap();
        assert!(t0.elapsed() < Duration::from_secs(5));
        r
    })
    .unwrap_err();
    assert_eq!(e.code, "project_not_open");
}

// ---------------------------------------------------------------- read-only tools

#[test]
fn slice_3_read_only_tools_on_the_fake_provider() {
    let h = H::new();
    let models = h.ok("models_list", json!({"operation": "generate"}));
    let names: Vec<&str> = models["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["model_id"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"fake-gen-wh"), "{names:?}");
    let caps = h.ok(
        "model_capabilities",
        json!({"model_id": "fake-gen-wh", "operation": "generate"}),
    );
    assert!(caps["output_size"].is_object());
    // R128: operation is required, so no model's limits come back for the wrong operation.
    let e = h.err("model_capabilities", json!({"model_id": "fake-gen-wh"}));
    assert_eq!(e.field.as_deref(), Some("operation"));
    let helpers = h.ok("prompt_helpers_list", json!({"kind": "map"}));
    assert!(!helpers["helpers"].as_array().unwrap().is_empty());
    let refs = h.ok(
        "references_list",
        json!({"project_id": h.id, "model_id": "fake-gen-refs", "operation": "generate"}),
    );
    assert!(refs["packs"].is_array());
    assert!(refs["resolved"]["references"].is_object());
}

impl H {
    fn row_count(&self) -> usize {
        self.core
            .dispatch("rgn_iterations_list", json!({}))
            .unwrap()
            .as_array()
            .unwrap()
            .len()
    }
}

/// FR-MCP-14: a result path uses the OS's separator throughout (`…\results\001 …\02.png`).
fn one_separator(path: &Value) {
    let p = path.as_str().unwrap();
    let other = if std::path::MAIN_SEPARATOR == '\\' {
        '/'
    } else {
        '\\'
    };
    assert!(!p.contains(other), "mixed separators in {p}");
}

/// Standard base64 (the image content), for the test only.
fn b64_decode(s: &str) -> Vec<u8> {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0);
    for b in s.bytes().filter(|b| *b != b'=') {
        acc = (acc << 6) | A.iter().position(|a| *a == b).unwrap() as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}
