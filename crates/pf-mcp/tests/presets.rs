//! The presets' tools on a real `Core` with the **fake provider** (token-item-presets §13,
//! FR-PRE-25). Generated images only (KQ-22); no real provider, no spend (§3.7).
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use pf_core::Core;
use pf_core::context::{Context, RecordedEvents, UlidGen};
use pf_core::time::Timestamp;
use pf_mcp::adapter::ToolError;
use pf_mcp::tools;
use pf_mcp::{EventHub, Tee};
use serde_json::{Value, json};

const TOP_DOWN: &str = "builtin:token-top-down";

struct H {
    dir: tempfile::TempDir,
    core: Core,
    hub: Arc<EventHub>,
    events: Arc<RecordedEvents>,
    /// The open project's id and folder.
    id: Value,
    project: PathBuf,
}

impl H {
    /// An empty New image project in `section`, open in the window.
    fn new(section: &str) -> H {
        let dir = tempfile::tempdir().unwrap();
        let events = Arc::new(RecordedEvents::default());
        let hub = Arc::new(EventHub::default());
        let mut ctx = Context::deterministic(dir.path().join("data"), Timestamp(1_800_000_000_000));
        ctx.library_override = Some(dir.path().join("lib"));
        ctx.ids = Box::new(UlidGen);
        ctx.events = Arc::new(Tee(vec![events.clone(), hub.clone()]));
        let core = Core::new(ctx).unwrap();
        let mut h = H {
            dir,
            core,
            hub,
            events,
            id: Value::Null,
            project: PathBuf::new(),
        };
        h.run("rgn_spend_set", json!({"cap": 100, "threshold": 50}));
        let made = h.run(
            "gen_project_create",
            json!({"section": section, "name": "Ogre"}),
        );
        h.run("project_open", json!({"path": made["path"]}));
        h.id = h.run("project_get", json!({}))["project_id"].clone();
        h.project = PathBuf::from(made["path"].as_str().unwrap());
        h
    }

    /// A core command, as the window runs it.
    fn run(&self, command: &str, input: Value) -> Value {
        self.core
            .dispatch(command, input)
            .unwrap_or_else(|e| panic!("{command}: {e:?}"))
    }

    fn call(&self, tool: &str, args: Value) -> Result<Value, ToolError> {
        tools::call(&self.core, &self.hub, tools::find(tool).unwrap(), &args).map(|o| o.structured)
    }

    fn ok(&self, tool: &str, args: Value) -> Value {
        self.call(tool, args)
            .unwrap_or_else(|e| panic!("{tool}: {e:?}"))
    }

    fn resolve(&self, preset: &Value, model: &str) -> Value {
        self.ok(
            "preset_resolve",
            json!({"project_id": self.id, "preset_id": preset, "model_id": model}),
        )
    }

    fn save_preset(&self, kind: &str, name: &str, values: Value) -> Value {
        self.run(
            "pre_save",
            json!({"kind": kind, "name": name, "values": values}),
        )["id"]
            .clone()
    }

    fn files(&self) -> [Vec<u8>; 2] {
        [
            self.project.join("project.json"),
            self.dir.path().join("data").join("settings.json"),
        ]
        .map(|f| std::fs::read(f).unwrap())
    }

    /// Estimate, submit, wait, pick: the resolved values and a prompt, nothing else.
    fn generate(&self, resolved: &Value) -> Value {
        let draft = draft_of(resolved, "an ogre with a club");
        let est = self.ok(
            "generate_estimate",
            json!({"project_id": self.id, "draft": draft}),
        );
        let out = self.ok(
            "generate_submit",
            json!({"project_id": self.id, "draft": draft, "estimate_id": est["estimate_id"]}),
        );
        assert!(pf_core::region_edit::runner::drive(&self.core, 50) < 50);
        let row = self.ok(
            "job_wait",
            json!({"project_id": self.id, "job_id": out["job_id"], "timeout_s": 10}),
        );
        assert_eq!(row["state"], "fetched", "{row}");
        self.ok(
            "candidate_pick",
            json!({
                "project_id": self.id,
                "job_id": out["job_id"],
                "candidate_id": row["candidates"][0]["candidate_id"],
            }),
        );
        est
    }
}

/// The tool's descriptions, followed to the letter: every value goes where they say, as it is.
fn draft_of(resolved: &Value, prompt: &str) -> Value {
    let values = &resolved["values"];
    let mut draft = json!({"model_id": resolved["model_id"], "prompt": prompt});
    for k in ["prompt_helpers", "size", "controls"] {
        if let Some(v) = values.get(k) {
            draft[k] = v.clone();
        }
    }
    if let Some(packs) = values.get("packs") {
        draft["references"] = json!({ "packs": packs });
    }
    draft
}

fn settings_of(resolved: &Value, grid: Value) -> Value {
    let mut settings = resolved["values"]["export"].clone();
    settings["grid"] = grid;
    settings
}

fn codes(resolved: &Value) -> Vec<&str> {
    let notices = resolved["notices"].as_array().unwrap();
    for n in notices {
        assert!(!n["message"].as_str().unwrap().is_empty(), "{n}");
    }
    notices
        .iter()
        .map(|n| n["code"].as_str().unwrap())
        .collect()
}

#[test]
fn fr_pre_25_a_new_token_from_the_preset_to_a_transparent_140_px_file() {
    let h = H::new("tokens");
    let list = h.ok("presets_list", json!({"kind": "token"}));
    assert_eq!(list["last"], Value::Null, "nothing chosen yet");
    let first = &list["presets"][0]["id"];
    assert_eq!(first, TOP_DOWN);

    let resolved = h.resolve(first, "fake-gen-wh");
    assert_eq!(resolved["model_id"], "fake-gen-wh");
    assert_eq!(codes(&resolved), ["creature_size_set"]);
    let est = h.generate(&resolved);
    let prompt = est["final_prompt"].as_str().unwrap();
    assert!(prompt.starts_with("an ogre with a club"), "{prompt}");
    assert!(prompt.contains("seen from above"), "{prompt}");
    assert_eq!(est["controls"]["unknown_dropped"], json!([]));

    let settings = settings_of(&resolved, json!({"mode": "px"}));
    let args = json!({"project_id": h.id, "settings": settings});
    let plan = h.ok("export_plan", args.clone());
    assert_eq!(
        (&plan["width"], &plan["height"]),
        (&json!(140), &json!(140))
    );
    let out = h.ok("export_run", args);
    assert_eq!(out["state"], "done", "{out}");
    let path = Path::new(out["path"].as_str().unwrap());
    let img = image::open(path).unwrap();
    assert!(img.color().has_alpha());
    let img = img.to_rgba8();
    assert_eq!(img.dimensions(), (140, 140));
    for (x, y) in [(0, 0), (139, 0), (0, 139), (139, 139)] {
        assert_eq!(img.get_pixel(x, y)[3], 0, "corner {x},{y}");
    }
    assert_eq!(img.get_pixel(70, 70)[3], 255);

    // FR-MCP-13: the owner's side is as before, the export settings included.
    let snap = h.run("project_get", json!({}));
    assert!(snap["draft"].is_null() || snap["draft"]["generate"].is_null());
    assert!(
        h.run("export_get_settings", json!({}))["creature_size"].is_null(),
        "the size went into the agent's export only"
    );
}

#[test]
fn fr_pre_25_the_projects_own_size_counts_and_a_grid_only_project_needs_the_agents_grid() {
    let h = H::new("tokens");
    h.generate(&h.resolve(&json!(TOP_DOWN), "fake-gen-wh"));
    let own = |settings: Value| h.run("export_set_settings", json!({"settings": settings}));
    let plan = |grid: Value| {
        let resolved = h.resolve(&json!(TOP_DOWN), "fake-gen-wh");
        assert_eq!(codes(&resolved), [""; 0]);
        assert!(resolved["values"]["export"].get("creature_size").is_none());
        let settings = settings_of(&resolved, grid);
        h.call(
            "export_plan",
            json!({"project_id": h.id, "settings": settings}),
        )
    };
    own(json!({"grid": {"mode": "px"}, "creature_size": 2, "format": "png"}));
    assert_eq!(plan(json!({"mode": "px"})).unwrap()["width"], 280);

    // Only a grid: the agent's own counts, and one without numbers is refused, not guessed.
    own(json!({
        "grid": {"mode": "px", "source_px_per_square": 512},
        "creature_size": null,
        "format": "png",
    }));
    let e = plan(json!({"mode": "px"})).unwrap_err();
    assert_eq!(e.code, "invalid_settings", "{e:?}");
    let sent = plan(json!({"mode": "px", "source_px_per_square": 256})).unwrap();
    assert_eq!(sent["width"], 560);

    // Without a target no source is needed, whatever the project has: full resolution.
    let id = h.save_preset("token", "Full size", json!({"export": {"format": "png"}}));
    let full = settings_of(&h.resolve(&id, "fake-gen-wh"), json!({"mode": "px"}));
    let full = h.ok("export_plan", json!({"project_id": h.id, "settings": full}));
    assert_eq!(full["width"], 1024);
}

#[test]
fn fr_pre_25_a_presets_packs_and_model_go_into_the_agents_draft() {
    let h = H::new("items");
    let swatch = h.dir.path().join("ink.png");
    image::RgbImage::from_fn(64, 64, |x, y| image::Rgb([x as u8, y as u8, 90]))
        .save(&swatch)
        .unwrap();
    let made = h.run(
        "ref_pack_create",
        json!({"name": "Ink style", "paths": [swatch]}),
    );
    let pack = made["pack"]["pack_id"].clone();
    let gone = "01J0000000000000000000000Z";
    let id = h.save_preset(
        "item",
        "Loot card art",
        json!({
            "helpers": [],
            "shape": {"aspect": "1:1", "long_side": 512},
            "packs": [
                {"pack_id": pack, "pack_name": "Ink style"},
                {"pack_id": gone, "pack_name": "Old style"},
            ],
            "model_id": "fake-gen-refs",
            "export": {"format": "webp"},
        }),
    );
    // The agent asks for another model; the preset holds its own (FR-PRE-11).
    let resolved = h.resolve(&id, "fake-gen-wh");
    assert_eq!(resolved["model_id"], "fake-gen-refs");
    assert_eq!(codes(&resolved), ["pack_missing"]);
    assert_eq!(resolved["notices"][0]["name"], "Old style");
    let est = h.generate(&resolved);
    assert_eq!(est["references"], 1, "the pack's image is sent");

    let out = h.ok(
        "export_run",
        json!({"project_id": h.id, "settings": settings_of(&resolved, json!({"mode": "px"}))}),
    );
    assert_eq!(
        (&out["width"], &out["format"]),
        (&json!(512), &json!("webp"))
    );
}

#[test]
fn fr_pre_25_both_tools_write_nothing_and_send_only_activity() {
    let h = H::new("tokens");
    let own = h.save_preset(
        "token",
        "Ink tokens",
        json!({
            "helpers": [{"id": "builtin:no-text", "label": "No text"}],
            "model_id": "fake-gen-aspect",
            "export": {"target_px_per_square": 70, "format": "png"},
        }),
    );
    h.run("pre_set_last", json!({"kind": "token", "preset_id": own}));
    let files = h.files();
    let before = h.events.names().len();

    let list = h.ok("presets_list", json!({"kind": "token"}));
    assert_eq!(list["last"], own, "FR-PRE-25: the owner's last choice");
    let names: Vec<_> = list["presets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Token, top-down", "Token, portrait", "Ink tokens"]);
    // Each would set a size on this project, and one brings a model: nothing is stored.
    for id in [json!(TOP_DOWN), own] {
        let resolved = h.resolve(&id, "fake-gen-wh");
        assert_eq!(resolved["values"]["export"]["creature_size"], 1.0);
    }

    assert_eq!(h.files(), files, "project.json and settings.json");
    // The first resolve is also this app's first contact with the provider: the connection's
    // state goes from unknown to ok, as with every tool that reads a model.
    assert_eq!(
        h.events.names()[before..],
        [
            "mcp:activity",
            "provider:status-changed",
            "mcp:activity",
            "mcp:activity"
        ]
    );
}

#[test]
fn fr_pre_25_maps_another_project_and_a_deleted_preset_are_refused() {
    let h = H::new("tokens");
    let e = h.call("presets_list", json!({"kind": "map"})).unwrap_err();
    assert_eq!(
        (e.code.as_str(), e.field.as_deref()),
        ("invalid_input", Some("kind"))
    );
    assert!(h.call("presets_list", json!({})).is_err(), "kind is needed");

    let args = |project: &Value, preset: &Value| json!({"project_id": project, "preset_id": preset, "model_id": "fake-gen-wh"});
    let other = json!("01J0000000000000000000000Z");
    let e = h
        .call("preset_resolve", args(&other, &json!(TOP_DOWN)))
        .unwrap_err();
    assert_eq!(e.code, "project_not_open");
    assert_eq!(e.detail["open"]["project_id"], h.id);

    let own = h.save_preset("token", "Ink tokens", json!({}));
    h.run("pre_set_last", json!({"kind": "token", "preset_id": own}));
    h.run("pre_delete", json!({"id": own}));
    let e = h.call("preset_resolve", args(&h.id, &own)).unwrap_err();
    assert_eq!(
        (e.code.as_str(), e.field.as_deref()),
        ("not_found", Some("preset_id"))
    );
    let list = h.ok("presets_list", json!({"kind": "token"}));
    assert_eq!(list["last"], Value::Null, "a deleted choice is no choice");
    h.run("pre_set_last", json!({"kind": "token", "preset_id": null}));
    let list = h.ok("presets_list", json!({"kind": "token"}));
    assert_eq!(list["last"], "none");

    // An item's preset on a token.
    let e = h
        .call("preset_resolve", args(&h.id, &json!("builtin:item-icon")))
        .unwrap_err();
    assert_eq!(
        (e.code.as_str(), e.field.as_deref()),
        ("invalid_input", Some("preset_id"))
    );
}
