//! Slice 6's tools on a real `Core` (deterministic context, fake provider, the endpoint's event
//! sink teed next to a recording "window"), as mcp-endpoint §13's integration row asks.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use pf_core::Core;
use pf_core::context::{Clock, Context, ManualClock, RecordedEvents};
use pf_core::time::Timestamp;
use pf_mcp::adapter::ToolError;
use pf_mcp::{EventHub, Tee, tools};
use serde_json::{Value, json};

struct SharedClock(Arc<ManualClock>);

impl Clock for SharedClock {
    fn now(&self) -> Timestamp {
        self.0.now()
    }
}

struct App {
    dir: tempfile::TempDir,
    core: Arc<Core>,
    hub: Arc<EventHub>,
    window: Arc<RecordedEvents>,
    clock: Arc<ManualClock>,
}

/// A generated fixture image (KQ-22), 512 × 640.
fn fixture_image() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/images/grid-map-512x640.png")
}

fn app() -> App {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(Timestamp(1_800_000_000_000)));
    let mut ctx = Context::deterministic(dir.path().join("data"), clock.now());
    ctx.clock = Box::new(SharedClock(clock.clone()));
    ctx.library_override = Some(dir.path().join("lib"));
    let window = Arc::new(RecordedEvents::default());
    let hub = Arc::new(EventHub::default());
    ctx.events = Arc::new(Tee(vec![window.clone(), hub.clone()]));
    let core = Arc::new(Core::new(ctx).unwrap());
    App {
        dir,
        core,
        hub,
        window,
        clock,
    }
}

impl App {
    fn call(&self, tool: &str, args: Value) -> Result<Value, ToolError> {
        let t = tools::find(tool).unwrap_or_else(|| panic!("no tool {tool}"));
        tools::call(&*self.core, &self.hub, t, &args).map(|o| {
            assert!(o.image.is_none(), "FR-MCP-14: no image bytes from {tool}");
            o.structured
        })
    }

    fn ok(&self, tool: &str, args: Value) -> Value {
        self.call(tool, args)
            .unwrap_or_else(|e| panic!("{tool}: {e:?}"))
    }

    fn events(&self, name: &str) -> Vec<Value> {
        let events = self.window.0.lock().unwrap();
        events
            .iter()
            .filter(|(n, _)| n == name)
            .map(|(_, p)| p.clone())
            .collect()
    }

    /// A source image outside the library.
    fn source_image(&self) -> PathBuf {
        let src = self.dir.path().join("src").join("grid.png");
        std::fs::create_dir_all(src.parent().unwrap()).unwrap();
        std::fs::copy(fixture_image(), &src).unwrap();
        src
    }

    /// The window opens a project itself (not a tool: `project_open` is never exposed).
    fn open(&self, path: &Value) -> Value {
        self.core
            .dispatch("project_open", json!({"path": path}))
            .unwrap();
        self.core.dispatch("project_get", json!({})).unwrap()["project_id"].clone()
    }

    /// A Maps project made from the fixture image, open in the window; returns (id, folder).
    fn image_project(&self) -> (Value, PathBuf) {
        let src = self.source_image();
        let out = self.ok(
            "project_create_from_images",
            json!({"section": "maps", "paths": [src]}),
        );
        let path = out["items"][0]["path"].clone();
        let id = self.open(&path);
        (id, PathBuf::from(path.as_str().unwrap()))
    }
}

fn p(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn settings_70px() -> Value {
    json!({"grid": {"mode": "px", "source_px_per_square": 64}, "target_px_per_square": 70, "format": "png"})
}

/// A token with a transparent left half, open in the window; returns (id, folder).
fn token_project(a: &App) -> (Value, PathBuf) {
    let src = a.source_image().with_file_name("token.png");
    image::RgbaImage::from_fn(64, 64, |x, _| {
        image::Rgba([200, 40, 30, if x < 32 { 0 } else { 255 }])
    })
    .save(&src)
    .unwrap();
    let out = a.ok(
        "project_create_from_images",
        json!({"section": "tokens", "paths": [src]}),
    );
    let path = out["items"][0]["path"].clone();
    (a.open(&path), PathBuf::from(path.as_str().unwrap()))
}

#[test]
fn fr_exp_37_export_run_follows_the_keep_transparency_setting() {
    let a = app();
    let (id, _) = token_project(&a);
    let run = |format: &str, keep: Option<bool>| {
        let mut s = settings_70px();
        s["format"] = json!(format);
        if let Some(k) = keep {
            s["keep_alpha"] = json!(k);
        }
        let out = a.ok("export_run", json!({"project_id": id, "settings": s}));
        assert_eq!(out["state"], "done", "{out}");
        let path = PathBuf::from(out["path"].as_str().unwrap());
        let alpha = image::open(&path).unwrap().color().has_alpha();
        std::fs::remove_file(path).unwrap();
        alpha
    };
    assert!(run("png", None), "on by default");
    assert!(!run("png", Some(false)));
    assert!(run("webp", None), "one run's choice isn't saved");
    let plan = a.ok(
        "export_plan",
        json!({"project_id": id, "settings": settings_70px()}),
    );
    assert_eq!(plan["transparent"], true);
}

#[test]
fn fr_exp_06_r170_creature_size_left_out_null_and_a_value() {
    let a = app();
    let (id, _) = token_project(&a);
    let own = json!({"grid": {"mode": "px"}, "creature_size": 2, "target_px_per_square": 64, "format": "png"});
    a.core
        .dispatch("export_set_settings", json!({"settings": own}))
        .unwrap();
    let saved = a.core.dispatch("export_get_settings", json!({})).unwrap();
    // The agent's grid: 64 px a square, one square for this 64 px image.
    let with = |size: Option<Value>| {
        let mut s = settings_70px();
        s["target_px_per_square"] = json!(64);
        if let Some(v) = size {
            s["creature_size"] = v;
        }
        json!({"project_id": id, "settings": s})
    };
    for (size, width) in [
        (None, 128),
        (Some(Value::Null), 64),
        (Some(json!(0.5)), 32),
        (Some(json!(1)), 64),
        (Some(json!(1.0)), 64),
    ] {
        assert_eq!(a.ok("export_plan", with(size.clone()))["width"], width);
        let out = a.ok("export_run", with(size.clone()));
        assert_eq!(out["width"], width, "{size:?}");
        std::fs::remove_file(out["path"].as_str().unwrap()).unwrap();
    }
    let e = a.call("export_run", with(Some(json!(5)))).unwrap_err();
    assert_eq!(
        (e.code.as_str(), e.field.as_deref()),
        ("invalid_settings", Some("creature_size"))
    );
    assert_eq!(
        a.core.dispatch("export_get_settings", json!({})).unwrap(),
        saved,
        "one run's choice isn't saved"
    );
}

// ---------------------------------------------------------------- create (FR-MCP-20)

#[test]
fn fr_mcp_20_project_create_empty_appears_on_home_via_library_changed() {
    let a = app();
    let out = a.ok(
        "project_create_empty",
        json!({"section": "maps", "name": "Crypt"}),
    );
    assert_eq!(out["name"], "Crypt");
    assert_eq!(out["section"], "maps");
    let path = PathBuf::from(out["path"].as_str().unwrap());
    assert!(path.is_absolute() && path.join("project.json").is_file());
    assert_eq!(
        a.events("library:changed"),
        vec![json!({"section": "maps"})]
    );
    let list = a.ok("projects_list", json!({"section": "maps"}));
    assert_eq!(list["projects"][0]["project_id"], out["project_id"]);
    assert!(out["project_id"].is_string());

    // A taken name gets the dialog's suffix; no name takes the section's usual one.
    let again = a.ok(
        "project_create_empty",
        json!({"section": "maps", "name": "Crypt"}),
    );
    assert_eq!(again["name"], "Crypt (2)");
    let default = a.ok("project_create_empty", json!({"section": "tokens"}));
    assert_eq!(default["name"], "New token");
    assert_eq!(
        a.events("library:changed").last().unwrap(),
        &json!({"section": "tokens"})
    );
    // FR-MCP-13: nothing opens: the window decides (project_show).
    assert_eq!(
        a.core.dispatch("project_get", json!({})).unwrap(),
        Value::Null
    );
}

#[test]
fn fr_mcp_20_project_create_from_images_copies_in_and_leaves_originals_untouched() {
    let a = app();
    let src = a.source_image();
    let before = std::fs::read(&src).unwrap();
    let out = a.ok(
        "project_create_from_images",
        json!({"section": "tokens", "paths": [p(&src)]}),
    );
    let item = &out["items"][0];
    assert_eq!(item["status"], "created", "{out}");
    assert_eq!(item["source"], json!(src));
    assert!(item["project_id"].is_string());
    let dir = PathBuf::from(item["path"].as_str().unwrap());
    assert!(
        dir.starts_with(a.dir.path().join("lib")),
        "copied into the library"
    );
    // #16: the original is still there, byte for byte.
    assert_eq!(std::fs::read(&src).unwrap(), before);
    assert_eq!(
        a.events("library:changed"),
        vec![json!({"section": "tokens"})]
    );

    // The same image again: that project's folder.
    let again = a.ok(
        "project_create_from_images",
        json!({"section": "tokens", "paths": [p(&src)]}),
    );
    assert_eq!(again["items"][0]["status"], "already_in_library");
    assert_eq!(again["items"][0]["path"], item["path"]);

    // Relative paths mean nothing to an agent in another repo.
    let e = a
        .call(
            "project_create_from_images",
            json!({"section": "tokens", "paths": [p(&src), "grid.png"]}),
        )
        .unwrap_err();
    assert_eq!(
        (e.code.as_str(), e.field.as_deref()),
        ("invalid_input", Some("paths[1]"))
    );
    let e = a
        .call(
            "project_create_from_images",
            json!({"section": "tokens", "paths": []}),
        )
        .unwrap_err();
    assert_eq!(e.field.as_deref(), Some("paths"));
}

// ---------------------------------------------------------------- folders (FR-MCP-20)

#[test]
fn fr_mcp_20_folder_add_copies_in_and_emits_folder_changed() {
    let a = app();
    let (id, dir) = a.image_project();
    let src = a.source_image();
    let before = std::fs::read(&src).unwrap();
    let out = a.ok(
        "project_folder_add",
        json!({"project_id": id, "folder": "references", "paths": [p(&src)]}),
    );
    assert_eq!(out["folder"], "references");
    let files = out["files"].as_array().unwrap();
    assert_eq!(files.len(), 1, "{out}");
    let copied = PathBuf::from(files[0]["path"].as_str().unwrap());
    assert!(copied.starts_with(dir.join("references")) && copied.is_file());
    assert_eq!(files[0]["image"], true);
    assert!(files[0].get("thumb_url").is_none(), "window-only field");
    assert_eq!(
        std::fs::read(&src).unwrap(),
        before,
        "the source is untouched"
    );
    assert_eq!(std::fs::read(&copied).unwrap(), before);
    assert_eq!(
        a.events("project:folder-changed"),
        vec![json!({"project_id": id, "folder": "references"})]
    );

    // Added again: a free name, nothing overwritten.
    a.ok(
        "project_folder_add",
        json!({"project_id": id, "folder": "references", "paths": [p(&src)]}),
    );
    let list = a.ok(
        "project_folder_list",
        json!({"project_id": id, "folder": "references"}),
    );
    let names: Vec<&str> = list["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(list["files"][0].get("thumb_url").is_none());
    let structure = a.ok(
        "project_folder_list",
        json!({"project_id": id, "folder": "structure"}),
    );
    assert_eq!(structure["files"], json!([]));

    // `parts` isn't exposed (Appendix A: `references` and `structure` only).
    for tool in ["project_folder_list", "project_folder_add"] {
        let e = a
            .call(
                tool,
                json!({"project_id": id, "folder": "parts", "paths": [p(&src)]}),
            )
            .unwrap_err();
        assert_eq!(
            (e.code.as_str(), e.field.as_deref()),
            ("invalid_input", Some("folder")),
            "{tool}"
        );
    }
    let e = a
        .call(
            "project_folder_add",
            json!({"project_id": id, "folder": "structure", "paths": ["grid.png"]}),
        )
        .unwrap_err();
    assert_eq!(e.field.as_deref(), Some("paths[0]"));
}

// ---------------------------------------------------------------- project_show (FR-MCP-21)

/// Calls `project_show` while a fake window answers the request from another thread.
fn show(a: &App, path: &Path, window: impl FnOnce(&App, Value) + Send) -> Result<Value, ToolError> {
    let after = a.hub.seq();
    std::thread::scope(|s| {
        let h = s.spawn(|| a.call("project_show", json!({"path": p(path)})));
        let ev = a
            .hub
            .wait_for(after, Duration::from_secs(10), |name, p| {
                (name == "project:show-requested").then(|| p.clone())
            })
            .expect("project:show-requested");
        window(a, ev);
        h.join().unwrap()
    })
}

fn answer(a: &App, ev: &Value, outcome: Value) {
    let mut input = outcome;
    input["request_id"] = ev["request_id"].clone();
    a.core.dispatch("project_show_answer", input).unwrap();
}

#[test]
fn fr_mcp_18_21_project_show_opened_refused_and_timeout_without_the_lock() {
    let a = app();
    let crypt = a.ok(
        "project_create_empty",
        json!({"section": "maps", "name": "Crypt"}),
    );
    let tomb = a.ok(
        "project_create_empty",
        json!({"section": "maps", "name": "Tomb"}),
    );
    let crypt_dir = PathBuf::from(crypt["path"].as_str().unwrap());
    let tomb_dir = PathBuf::from(tomb["path"].as_str().unwrap());
    a.open(&crypt["path"]);

    // Already open: nothing to ask.
    let out = a.ok("project_show", json!({"path": p(&crypt_dir)}));
    assert_eq!(out["outcome"], "opened");
    assert_eq!(out["project"]["project_id"], crypt["project_id"]);
    assert!(a.events("project:show-requested").is_empty());

    // Answered: the window opens it through its guards, then answers.
    let out = show(&a, &tomb_dir, |a, ev| {
        // FR-MCP-18: the request waits without the state lock; other tools run meanwhile.
        let list = a.ok("projects_list", json!({"section": "maps"}));
        assert_eq!(list["projects"].as_array().unwrap().len(), 2);
        a.open(&tomb["path"]);
        answer(a, &ev, json!({"outcome": "opened"}));
    })
    .unwrap();
    assert_eq!(out["outcome"], "opened", "{out}");
    assert_eq!(out["project"]["project_id"], tomb["project_id"]);
    assert_eq!(out["project"]["name"], "Tomb");
    assert_eq!(out["project"]["has_image"], false);

    // Declined by the owner.
    let out = show(&a, &crypt_dir, |a, ev| {
        answer(
            a,
            &ev,
            json!({"outcome": "refused", "reason": "owner_cancelled"}),
        );
    })
    .unwrap();
    assert_eq!(
        out,
        json!({"outcome": "refused", "reason": "owner_cancelled"})
    );
    let out = show(&a, &crypt_dir, |a, ev| {
        answer(a, &ev, json!({"outcome": "refused", "reason": "unsaved"}));
    })
    .unwrap();
    assert_eq!(out["reason"], "unsaved");

    // No answer within 30 s.
    let out = show(&a, &crypt_dir, |a, _| {
        a.clock.advance(Duration::from_secs(30))
    })
    .unwrap();
    assert_eq!(out, json!({"outcome": "refused", "reason": "timeout"}));
    // Tomb is still the open project.
    let open = a.core.dispatch("project_get", json!({})).unwrap();
    assert_eq!(open["project_id"], tomb["project_id"]);

    // Not a project; not absolute.
    let e = a
        .call(
            "project_show",
            json!({"path": p(&a.dir.path().join("lib").join("Nope"))}),
        )
        .unwrap_err();
    assert_eq!(e.code, "not_found");
    let e = a
        .call("project_show", json!({"path": "Maps/Crypt"}))
        .unwrap_err();
    assert_eq!(
        (e.code.as_str(), e.field.as_deref()),
        ("invalid_input", Some("path"))
    );
}

// ---------------------------------------------------------------- revisions, iterations

#[test]
fn fr_mcp_26_revisions_list_is_read_only_and_names_the_head() {
    let a = app();
    let (id, _) = a.image_project();
    let out = a.ok("revisions_list", json!({"project_id": id}));
    let revs = out["revisions"].as_array().unwrap();
    assert_eq!(revs.len(), 1, "{out}");
    assert_eq!(revs[0]["reason"], "create");
    assert_eq!(out["head_revision"], revs[0]["id"]);
    // Read only: the manifest is unchanged by the call.
    assert_eq!(a.ok("revisions_list", json!({"project_id": id})), out);
}

#[test]
fn fr_mcp_14_iterations_list_returns_the_trackers_rows() {
    let a = app();
    let crypt = a.ok(
        "project_create_empty",
        json!({"section": "maps", "name": "Crypt"}),
    );
    let id = a.open(&crypt["path"]);
    assert_eq!(
        a.ok("iterations_list", json!({"project_id": id})),
        json!({"iterations": []})
    );
    // The owner's New image job on the fake provider (the window's path, not a tool).
    a.core
        .dispatch("rgn_spend_set", json!({"cap": 100, "threshold": 50}))
        .unwrap();
    let draft = json!({
        "model_id": "fake-gen-wh",
        "size": {"mode": "grid", "cols": 30, "rows": 40, "pps": 70},
        "typed_prompt": "crypt",
    });
    let est = a
        .core
        .dispatch("gen_job_estimate", json!({"draft": draft}))
        .unwrap();
    let job = a
        .core
        .dispatch(
            "gen_job_submit",
            json!({"draft": draft, "estimate_id": est["estimate_id"]}),
        )
        .unwrap();
    let out = a.ok("iterations_list", json!({"project_id": id}));
    let rows = out["iterations"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{out}");
    let row = &rows[0];
    assert_eq!(row["job_id"], job["job_id"]);
    assert_eq!(row["operation"], "generate");
    assert_eq!(
        row["request"],
        Value::Null,
        "an owner job carries no agent request"
    );
    assert_eq!(row["state"], "submitted");
    // No results folder until the candidates are fetched: `path` follows `dir`.
    assert_eq!(
        (row["dir"].clone(), row["path"].clone()),
        (Value::Null, Value::Null)
    );
    assert_eq!(row["cost"]["amount"], json!(1.0));
}

// ---------------------------------------------------------------- export (FR-MCP-13, 16)

#[test]
fn fr_mcp_16_export_run_writes_into_exports_and_leaves_settings_unchanged() {
    let a = app();
    let (id, dir) = a.image_project();
    let settings_before = a.core.dispatch("export_get_settings", json!({})).unwrap();

    let plan = a.ok(
        "export_plan",
        json!({"project_id": id, "settings": settings_70px()}),
    );
    let planned = PathBuf::from(plan["path"].as_str().unwrap());
    assert!(planned.starts_with(dir.join("exports")), "{plan}");
    assert_eq!(plan["exists"], Value::Null);
    // 512 × 640 at 64 px per square → 8 × 10 squares at 70 px.
    assert_eq!(
        (plan["width"].clone(), plan["height"].clone()),
        (json!(560), json!(700))
    );
    assert!(!planned.exists(), "the plan writes nothing");

    let out = a.ok(
        "export_run",
        json!({"project_id": id, "settings": settings_70px()}),
    );
    assert_eq!(out["state"], "done", "{out}");
    assert_eq!(out["format"], "png");
    assert_eq!(
        (out["width"].clone(), out["height"].clone()),
        (json!(560), json!(700))
    );
    let path = PathBuf::from(out["path"].as_str().unwrap());
    assert_eq!(path, planned);
    assert!(path.is_file());
    assert_eq!(out["bytes"], json!(std::fs::metadata(&path).unwrap().len()));
    // FR-MCP-13, FR-EXP-30: the project's export settings are as they were.
    assert_eq!(
        a.core.dispatch("export_get_settings", json!({})).unwrap(),
        settings_before
    );
    // The window's export panel hears it (FR-MCP-20, FR-EXP-34).
    assert_eq!(a.events("export:done").len(), 1);

    // The file exists now: the core's `exists`, with the file's details.
    let e = a
        .call(
            "export_run",
            json!({"project_id": id, "settings": settings_70px()}),
        )
        .unwrap_err();
    assert_eq!(e.code, "exists", "{e:?}");
    let plan = a.ok(
        "export_plan",
        json!({"project_id": id, "settings": settings_70px()}),
    );
    assert!(plan["exists"].is_object());

    // Another format at full size: a second file next to it.
    let mut webp = settings_70px();
    webp["target_px_per_square"] = Value::Null;
    webp["format"] = json!("webp");
    let out = a.ok("export_run", json!({"project_id": id, "settings": webp}));
    assert_eq!(out["format"], "webp");
    assert_eq!(
        (out["width"].clone(), out["height"].clone()),
        (json!(512), json!(640))
    );
    assert_eq!(
        a.core.dispatch("export_get_settings", json!({})).unwrap(),
        settings_before
    );
}

#[test]
fn fr_mcp_16_export_file_writes_one_file_into_exports() {
    let a = app();
    let (id, dir) = a.image_project();
    let image = a.core.dispatch("project_get", json!({})).unwrap()["image_path"].clone();
    let source = PathBuf::from(image.as_str().unwrap());
    let out = a.ok(
        "export_file",
        json!({"project_id": id, "source": p(&source), "format": "jpeg"}),
    );
    assert_eq!(out["state"], "done", "{out}");
    assert_eq!(out["format"], "jpeg");
    let path = PathBuf::from(out["path"].as_str().unwrap());
    assert!(
        path.starts_with(dir.join("exports")) && path.is_file(),
        "{out}"
    );
    assert_eq!(
        (out["width"].clone(), out["height"].clone()),
        (json!(512), json!(640))
    );

    // A relative source; a file outside the library; a file of another project.
    let e = a
        .call(
            "export_file",
            json!({"project_id": id, "source": "original.png", "format": "png"}),
        )
        .unwrap_err();
    assert_eq!(e.field.as_deref(), Some("source"));
    let e = a
        .call(
            "export_file",
            json!({"project_id": id, "source": p(&a.source_image()), "format": "png"}),
        )
        .unwrap_err();
    assert_eq!(e.code, "outside_library");
    let other = a.ok(
        "project_create_from_images",
        json!({"section": "items", "paths": [p(&a.source_image())]}),
    );
    let other_dir = PathBuf::from(other["items"][0]["path"].as_str().unwrap());
    // The core checks whose file it is before it reads the file.
    let other_image = other_dir.join("project.json");
    let e = a
        .call(
            "export_file",
            json!({"project_id": id, "source": p(&other_image), "format": "png"}),
        )
        .unwrap_err();
    assert_eq!(
        (e.code.as_str(), e.field.as_deref()),
        ("invalid_input", Some("source")),
        "{e:?}"
    );
}

#[test]
fn fr_mcp_16_export_on_a_project_with_no_image_is_no_image() {
    let a = app();
    let crypt = a.ok(
        "project_create_empty",
        json!({"section": "maps", "name": "Crypt"}),
    );
    let id = a.open(&crypt["path"]);
    for tool in ["export_plan", "export_run"] {
        let e = a
            .call(tool, json!({"project_id": id, "settings": settings_70px()}))
            .unwrap_err();
        assert_eq!(e.code, "no_image", "{tool}");
    }
}

// ---------------------------------------------------------------- project_id (FR-MCP-12)

#[test]
fn fr_mcp_12_every_project_tool_refuses_another_project() {
    let a = app();
    let (id, dir) = a.image_project();
    let src = a.source_image();
    let other = json!("01J0000000000000000000000Z");
    let cases = [
        ("project_folder_list", json!({"folder": "references"})),
        (
            "project_folder_add",
            json!({"folder": "references", "paths": [p(&src)]}),
        ),
        ("revisions_list", json!({})),
        ("iterations_list", json!({})),
        ("export_plan", json!({"settings": settings_70px()})),
        ("export_run", json!({"settings": settings_70px()})),
        (
            "export_file",
            json!({"source": p(&dir.join("x.png")), "format": "png"}),
        ),
    ];
    for (tool, mut args) in cases {
        args["project_id"] = other.clone();
        let e = a.call(tool, args).unwrap_err();
        assert_eq!(e.code, "project_not_open", "{tool}: {e:?}");
        assert_eq!(e.detail["open"]["project_id"], id, "{tool}");
    }
    assert!(
        !dir.join("references").join("grid.png").exists(),
        "nothing was copied"
    );
    assert!(
        std::fs::read_dir(dir.join("exports")).map_or(true, |mut d| d.next().is_none()),
        "nothing was exported"
    );
}

// ---------------------------------------------------------------- example inputs (FR-MCP-11)

#[test]
fn fr_mcp_11_slice_6_example_inputs_run_on_a_real_core() {
    let a = app();
    let (id, dir) = a.image_project();
    let image = a.core.dispatch("project_get", json!({})).unwrap()["image_path"].clone();
    let src = a.source_image();
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/mcp");
    for tool in tools::library::TOOLS {
        let text = std::fs::read_to_string(fixtures.join(format!("{}.json", tool.name))).unwrap();
        let text = text
            .replace("\"$open_project_id\"", &id.to_string())
            .replace("\"$project_dir\"", &json!(dir).to_string())
            .replace("\"$image_in_project\"", &image.to_string())
            .replace("\"$image\"", &json!(src).to_string());
        let args: Value = serde_json::from_str(&text).unwrap();
        a.call(tool.name, args)
            .unwrap_or_else(|e| panic!("{}: {e:?}", tool.name));
    }
}
