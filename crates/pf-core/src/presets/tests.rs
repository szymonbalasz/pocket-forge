//! PRE tests (`fr_pre_NN_*`): the model, the settings section and the commands over a real data
//! dir, and the resolve on the fake generate models. Generated images only (KQ-22).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use pf_provider::{Capabilities, ControlRole, OutputSize};
use serde_json::{Value, json};

use super::resolve::{resolve_background, resolve_packs, resolve_shape};
use super::*;
use crate::context::{Context, FaultAction, Faults, FsAttributes, RecordedEvents};
use crate::core::{Core, State};
use crate::settings::{load_or_init, settings_path};
use crate::test_support::png_bytes;
use crate::time::Timestamp;

const WH: &str = "fake-gen-wh";
const ASPECT: &str = "fake-gen-aspect";
const U1: &str = "01HZZZZZZZZZZZZZZZZZZZZZZ1";
const U2: &str = "01HZZZZZZZZZZZZZZZZZZZZZZ2";

struct Env {
    dir: tempfile::TempDir,
    core: Core,
    events: Arc<RecordedEvents>,
}

/// A core whose `settings.json` holds these sections before it starts.
fn env_with(sections: Value, tweak: impl FnOnce(&mut Context)) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let mut ctx = Context::deterministic(data.clone(), Timestamp(1_800_000_000_000));
    ctx.library_override = Some(dir.path().join("lib"));
    let events = Arc::new(RecordedEvents::default());
    ctx.events = Arc::new(events.clone());
    let mut file = json!({"schema_version": 1, "install_id": ctx.new_id()});
    for (k, v) in sections.as_object().unwrap() {
        file[k] = v.clone();
    }
    std::fs::write(settings_path(&data), file.to_string()).unwrap();
    tweak(&mut ctx);
    let core = Core::new(ctx).unwrap();
    Env { dir, core, events }
}

fn env() -> Env {
    env_with(json!({}), |_| {})
}

impl Env {
    fn run(&self, name: &str, input: Value) -> CoreResult<Value> {
        self.core.dispatch(name, input)
    }

    fn ok(&self, name: &str, input: Value) -> Value {
        self.run(name, input).unwrap()
    }

    fn bytes(&self) -> Vec<u8> {
        std::fs::read(settings_path(&self.dir.path().join("data"))).unwrap()
    }

    fn file(&self) -> Value {
        serde_json::from_slice(&self.bytes()).unwrap()
    }

    /// The names `pre_list` gives, in order.
    fn names(&self, input: Value) -> Vec<String> {
        let list = self.ok("pre_list", input);
        let rows = list["presets"].as_array().unwrap();
        rows.iter()
            .map(|p| p["name"].as_str().unwrap().to_owned())
            .collect()
    }

    fn last(&self) -> Value {
        self.ok("pre_list", json!({}))["last"].clone()
    }

    fn save(&self, kind: &str, name: &str, values: Value) -> CoreResult<Value> {
        self.run(
            "pre_save",
            json!({"kind": kind, "name": name, "values": values}),
        )
    }

    /// Saves a preset and resolves it for `model`.
    fn resolved(&self, kind: &str, values: Value, model: &str) -> Value {
        let p = self.save(kind, "Mine", values).unwrap();
        self.resolve(&p["id"], model)
    }

    fn resolve(&self, id: &Value, model: &str) -> Value {
        self.ok("pre_resolve", json!({"preset_id": id, "model_id": model}))
    }

    /// A reference pack with one image; returns its id.
    fn pack(&self, name: &str) -> String {
        let src = self.dir.path().join(format!("{name}.png"));
        std::fs::write(&src, png_bytes(16, 16, 9)).unwrap();
        let out = self.ok("ref_pack_create", json!({"name": name, "paths": [src]}));
        out["pack"]["pack_id"].as_str().unwrap().to_owned()
    }
}

/// The error's code and field.
#[track_caller]
fn fails(r: CoreResult<Value>, code: ErrorCode, field: Option<&str>) {
    let e = r.unwrap_err();
    assert_eq!((e.code, e.field.as_deref()), (code, field), "{e:?}");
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

fn builtin(id: &str) -> Preset {
    BUILTINS.iter().find(|b| b.id == id).unwrap().preset()
}

fn caps(model: &str) -> Capabilities {
    crate::generate::commands::capabilities(&env().core, model).unwrap()
}

// ---------------------------------------------------------------- FR-PRE-01, 02

#[test]
fn fr_pre_01_save_checks_the_name_kind_and_id() {
    let e = env();
    let bad = ErrorCode::InvalidInput;
    fails(e.save("token", "  ", json!({})), bad, Some("name"));
    fails(
        e.save("token", &"é".repeat(41), json!({})),
        bad,
        Some("name"),
    );
    fails(e.save("map", "Mine", json!({})), bad, Some("kind"));
    let p = e
        .save("token", &format!(" {} ", "é".repeat(40)), json!({}))
        .unwrap();
    assert_eq!(p["name"], "é".repeat(40), "trimmed");
    assert_eq!(p["builtin"], false);
    assert!(Ulid::from_string(p["id"].as_str().unwrap()).is_ok());

    let with_id = |id: &str, kind: &str| {
        let input = json!({"id": id, "kind": kind, "name": "Other", "values": {}});
        e.run("pre_save", input)
    };
    fails(with_id("builtin:token-top-down", "token"), bad, Some("id"));
    fails(with_id(U1, "token"), ErrorCode::NotFound, Some("id"));
    fails(
        with_id(p["id"].as_str().unwrap(), "item"),
        bad,
        Some("kind"),
    );
}

#[test]
fn fr_pre_01_names_are_unique_per_kind_ignoring_case() {
    let e = env();
    let a = e.save("token", "Ink", json!({})).unwrap();
    let taken = ErrorCode::NameTaken;
    fails(e.save("token", "iNK ", json!({})), taken, Some("name"));
    fails(
        e.save("token", "token, TOP-DOWN", json!({})),
        taken,
        Some("name"),
    );
    // Another kind has names of its own, the built-ins' included.
    e.save("item", "Ink", json!({})).unwrap();
    e.save("item", "Token, top-down", json!({})).unwrap();
    // Its own name isn't taken, whatever the case; another one's is.
    let rename = |name: &str| {
        let input = json!({"id": a["id"], "kind": "token", "name": name, "values": {}});
        e.run("pre_save", input)
    };
    assert_eq!(rename("INK").unwrap()["name"], "INK");
    e.save("token", "Wash", json!({})).unwrap();
    fails(rename("wash"), taken, Some("name"));
}

#[test]
fn fr_pre_01_at_most_40_presets_of_your_own() {
    let e = env();
    for i in 0..MAX_PRESETS {
        let kind = if i % 2 == 0 { "token" } else { "item" };
        e.save(kind, &format!("Mine {i}"), json!({})).unwrap();
    }
    let before = e.bytes();
    fails(
        e.save("token", "One more", json!({})),
        ErrorCode::TooMany,
        None,
    );
    assert_eq!(e.bytes(), before);
    // A full list can still be changed.
    let id = e.ok("pre_list", json!({}))["presets"][4]["id"].clone();
    let kind = e.ok("pre_list", json!({}))["presets"][4]["kind"].clone();
    e.ok(
        "pre_save",
        json!({"id": id, "kind": kind, "name": "Renamed", "values": {}}),
    );
}

#[test]
fn fr_pre_01_the_list_has_the_built_ins_then_yours_by_name() {
    let e = env();
    for (kind, name) in [("token", "wash"), ("item", "Loot"), ("token", "Ink")] {
        e.save(kind, name, json!({})).unwrap();
    }
    let built_in: Vec<&str> = BUILTINS.iter().map(|b| b.name).collect();
    let all = e.names(json!({}));
    assert_eq!(all[..4], built_in);
    assert_eq!(all[4..], ["Ink", "Loot", "wash"]);
    let items = e.names(json!({"kind": "item"}));
    assert_eq!(items, ["Item, icon", "Item, illustration", "Loot"]);
    assert!(e.names(json!({"kind": "map"})).is_empty());
}

#[test]
fn fr_pre_02_every_group_is_checked_at_the_boundary() {
    let e = env();
    let helper = |id: &str, label: &str| json!({"id": id, "label": label});
    let export =
        |target: Value| json!({"export": {"target_px_per_square": target, "format": "png"}});
    let pack = json!({"pack_id": U1, "pack_name": "Ink"});
    for (values, field) in [
        (
            json!({"helpers": [helper("", "A")]}),
            "values.helpers[0].id",
        ),
        (
            json!({"helpers": [helper(U1, " ")]}),
            "values.helpers[0].label",
        ),
        (
            json!({"helpers": [helper(U1, "A"), helper(U1, "B")]}),
            "values.helpers[1].id",
        ),
        (
            json!({"helpers": vec![helper(U1, "A"); MAX_TICKS + 1]}),
            "values.helpers",
        ),
        (
            json!({"shape": {"aspect": "wide", "long_side": 1024}}),
            "values.shape",
        ),
        (
            json!({"shape": {"aspect": "1:1", "long_side": 0}}),
            "values.shape",
        ),
        (json!({"packs": [pack, pack]}), "values.packs[1].pack_id"),
        (
            json!({"packs": [{"pack_id": U1, "pack_name": ""}]}),
            "values.packs[0].pack_name",
        ),
        (json!({"model_id": "a/b"}), "values.model_id"),
        (export(json!(7)), "values.export.target_px_per_square"),
        (export(json!(1025)), "values.export.target_px_per_square"),
        // What a preset never holds, and typing errors.
        (json!({"prompt": "an ogre"}), "values.prompt"),
        (
            json!({"export": {"format": "png", "creature_size": 2}}),
            "values.export.creature_size",
        ),
        (
            json!({"shape": {"aspect": "1:1", "long_side": 9, "w": 1}}),
            "values.shape.w",
        ),
        // The wrong JSON type never reaches the preset rules.
        (json!({"background": "blue"}), "input"),
        (
            json!({"packs": [{"pack_id": "x", "pack_name": "Ink"}]}),
            "input",
        ),
    ] {
        fails(
            e.save("token", "Mine", values),
            ErrorCode::InvalidInput,
            Some(field),
        );
    }
    // Only tokens have a target.
    let r = e.save("item", "Mine", export(json!(140)));
    fails(
        r,
        ErrorCode::InvalidInput,
        Some("values.export.target_px_per_square"),
    );
    assert!(e.file().get("presets").is_none(), "nothing was written");
    assert!(e.events.names().is_empty());

    let values = json!({
        "helpers": [helper("builtin:no-text", "No text")],
        "shape": {"aspect": "4:5", "long_side": 1024},
        "background": "opaque",
        "packs": [pack],
        "model_id": WH,
        "export": {"target_px_per_square": 1024, "format": "webp"},
    });
    let p = e.save("token", "Mine", values.clone()).unwrap();
    assert_eq!(p["values"], values);
    let empty = e.save("token", "Nothing", json!({})).unwrap();
    assert_eq!(empty["values"], json!({}), "absent groups stay absent");
}

// ---------------------------------------------------------------- FR-PRE-03

#[test]
fn fr_pre_03_the_built_ins_are_appendix_a_and_valid() {
    let e = env();
    for b in &BUILTINS {
        let p = b.preset();
        check_kind("kind", p.kind).unwrap();
        check_name("name", &p.name).unwrap();
        check_values(p.kind, &p.values).unwrap();
        for h in p.values.helpers.iter().flatten() {
            let starter = helpers::starter(&h.id).unwrap();
            assert!(starter.kinds.contains(&p.kind), "{} in {}", h.id, p.id);
            assert_eq!(h.label, starter.label);
        }
        fails(
            e.run("pre_delete", json!({"id": b.id})),
            ErrorCode::InvalidInput,
            Some("id"),
        );
    }
    let list = e.ok("pre_list", json!({}));
    assert_eq!(
        list["presets"][0],
        json!({
            "id": "builtin:token-top-down",
            "kind": "token",
            "name": "Token, top-down",
            "values": {
                "helpers": [
                    {"id": "builtin:token-single", "label": "Single creature"},
                    {"id": "builtin:no-text", "label": "No text"},
                ],
                "shape": {"aspect": "1:1", "long_side": 1024},
                "background": "transparent",
                "export": {"target_px_per_square": 140, "format": "png"},
            },
            "builtin": true,
        })
    );
    assert_eq!(
        list["presets"][3]["values"],
        json!({
            "helpers": [
                {"id": "builtin:item-single", "label": "Single item"},
                {"id": "builtin:item-plain-bg", "label": "Plain background"},
                {"id": "builtin:no-text", "label": "No text"},
            ],
            "shape": {"aspect": "4:5", "long_side": 1024},
            "background": "opaque",
            "export": {"format": "png"},
        })
    );
    assert_eq!(list["last"], json!({}));
}

// ---------------------------------------------------------------- FR-PRE-04

#[test]
fn fr_pre_04_an_absent_section_means_built_ins_only_and_is_not_written() {
    let e = env();
    assert_eq!(e.names(json!({})).len(), 4);
    assert!(e.core.state().settings_warnings.is_empty());
    assert!(e.file().get("presets").is_none());
}

#[test]
fn fr_pre_04_presets_survive_a_restart_and_hold_ids_not_text() {
    let e = env();
    let values = json!({"helpers": [{"id": U1, "label": "Moody"}]});
    let p = e.save("token", "Ink", values.clone()).unwrap();
    assert_eq!(
        e.file()["presets"],
        json!({"items": [{"id": p["id"], "kind": "token", "name": "Ink", "values": values}], "last": {}})
    );
    let (again, warnings) = load_or_init(&e.core.ctx).unwrap();
    assert!(warnings.is_empty());
    assert_eq!(effective(&again).presets()[4].name, "Ink");
}

/// An invalid section: built-ins only with a warning, and nothing else in the file is touched.
/// The next write keeps it beside the new one, also when that place is taken.
#[test]
fn fr_pre_04_an_unreadable_section_is_set_aside_by_the_next_write() {
    let broken = json!({"items": [{"id": U1, "kind": "token", "name": ""}], "x": 1});
    let older = json!({"items": "gone wrong before"});
    let e = env_with(
        json!({"presets": broken, "presets_unreadable": older, "spend": {"cap": 3.0}, "future": {"y": 2}}),
        |_| {},
    );
    let before = e.bytes();
    assert_eq!(e.names(json!({})).len(), 4);
    let warnings = e.core.state().settings_warnings.clone();
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].code, WARNING_INVALID);
    // A command that fails doesn't count as the next write.
    fails(
        e.run("pre_delete", json!({"id": U1})),
        ErrorCode::NotFound,
        Some("id"),
    );
    assert_eq!(e.bytes(), before);

    e.save("token", "Ink", json!({})).unwrap();
    let file = e.file();
    assert_eq!(file["presets"]["items"][0]["name"], "Ink");
    assert_eq!(file["presets_unreadable"], older);
    assert_eq!(file["presets_unreadable_2"], broken);
    assert_eq!(file["spend"]["cap"], 3.0);
    assert_eq!(file["future"], json!({"y": 2}));
    assert!(e.core.state().settings_warnings.is_empty());
    // It is set aside once.
    e.save("token", "Wash", json!({})).unwrap();
    assert!(e.file().get("presets_unreadable_3").is_none());
}

#[test]
fn fr_pre_04_set_aside_never_replaces_and_never_doubles() {
    let mut extra = Extra::new();
    for v in [json!(1), json!(2), json!(1), json!(3), json!(2)] {
        set_aside(&mut extra, v);
    }
    let want =
        json!({"presets_unreadable": 1, "presets_unreadable_2": 2, "presets_unreadable_3": 3});
    assert_eq!(serde_json::to_value(&extra).unwrap(), want);
}

#[test]
fn fr_pre_04_what_makes_a_section_invalid_and_what_does_not() {
    let item =
        |id: &str, name: &str| json!({"id": id, "kind": "token", "name": name, "values": {}});
    for bad in [
        json!([]),
        json!({"items": [item("x", "Ink")]}),
        json!({"items": [item(U1, "Ink"), item(U1, "Wash")]}),
        json!({"items": [item(U1, "Ink"), item(U2, "INK")]}),
        json!({"items": [{"id": U1, "kind": "map", "name": "Ink", "values": {}}]}),
        json!({"items": [{"id": U1, "kind": "token", "name": "Ink", "values": {"background": 1}}]}),
    ] {
        assert!(parse_section(&bad).is_err(), "{bad}");
    }
    // A newer version can bring a built-in with a name you use, or another limit; and an id may
    // point at nothing. None of that costs you your presets (as R171).
    let many: Vec<Value> = (0..=MAX_PRESETS)
        .map(|i| {
            item(
                &Ulid::from_parts(1, i as u128).to_string(),
                &format!("Mine {i}"),
            )
        })
        .collect();
    for good in [
        json!({}),
        json!({"items": [item(U1, "Token, top-down")]}),
        json!({"items": many}),
        json!({"items": [], "last": {"token": U2, "item": "builtin:later"}}),
    ] {
        assert!(parse_section(&good).is_ok(), "{good}");
    }
}

/// A preset whose name a newer version took for a built-in can still be updated.
#[test]
fn fr_pre_04_a_preset_named_like_a_later_built_in_can_be_updated() {
    let item = json!({"id": U1, "kind": "token", "name": "Token, top-down", "values": {}});
    let e = env_with(json!({"presets": {"items": [item]}}), |_| {});
    let values = json!({"background": "opaque"});
    let input = json!({"id": U1, "kind": "token", "name": "Token, top-down", "values": values});
    assert_eq!(e.ok("pre_save", input)["values"], values);
}

/// Fields of a newer version stay in the file through an update, at every level, and don't show
/// up in the commands' results.
#[test]
fn fr_pre_04_unknown_fields_are_kept() {
    let stored = json!({
        "items": [{
            "id": U1, "kind": "token", "name": "Ink", "colour": "blue",
            "values": {
                "helpers": [{"id": U2, "label": "Moody", "a": 1}],
                "shape": {"aspect": "1:1", "long_side": 1024, "b": 2},
                "packs": [{"pack_id": U2, "pack_name": "Swords", "c": 3}],
                "export": {"format": "png", "d": 4},
                "frame": {"e": 5},
            },
        }],
        "last": {"token": U1, "map": "f"},
        "order": ["g"],
    });
    let e = env_with(json!({"presets": stored}), |_| {});
    assert!(e.core.state().settings_warnings.is_empty());
    let mut row = e.ok("pre_list", json!({}))["presets"][4].clone();
    assert!(row["values"].get("frame").is_none());
    assert!(row["values"]["shape"].get("b").is_none());
    assert_eq!(e.last(), json!({"token": U1}));

    row.as_object_mut().unwrap().remove("builtin");
    row["name"] = json!("Ink 2");
    e.ok("pre_save", row);
    let mut want = stored;
    want["items"][0]["name"] = json!("Ink 2");
    assert_eq!(e.file()["presets"], want);
}

// ---------------------------------------------------------------- delete, last, event

#[test]
fn fr_pre_18_delete_and_the_changed_event() {
    let e = env();
    let p = e.save("item", "Loot", json!({})).unwrap();
    let id = p["id"].clone();
    e.ok("pre_set_last", json!({"kind": "item", "preset_id": id}));
    e.ok("pre_delete", json!({"id": id}));
    assert_eq!(e.names(json!({})).len(), 4);
    assert_eq!(e.file()["presets"], json!({"items": [], "last": {}}));
    fails(
        e.run("pre_delete", json!({"id": id})),
        ErrorCode::NotFound,
        Some("id"),
    );
    // One event per save and delete, none for the last choice or a failure.
    assert_eq!(e.events.names(), [EVENT_CHANGED, EVENT_CHANGED]);
    let sent = e.events.0.lock().unwrap();
    assert_eq!(sent[0].1["presets"][4]["name"], "Loot");
    assert_eq!(sent[1].1, e.ok("pre_list", json!({})));
}

#[test]
fn fr_pre_15_the_last_choice_per_kind() {
    let e = env();
    assert_eq!(e.last(), json!({}), "never chosen");
    e.ok("pre_set_last", json!({"kind": "token", "preset_id": null}));
    let icon = "builtin:item-icon";
    e.ok("pre_set_last", json!({"kind": "item", "preset_id": icon}));
    assert_eq!(e.last(), json!({"token": "none", "item": icon}));
    let set = |kind: &str, id: &str| e.run("pre_set_last", json!({"kind": kind, "preset_id": id}));
    fails(set("token", icon), ErrorCode::NotFound, Some("preset_id"));
    fails(set("token", U1), ErrorCode::NotFound, Some("preset_id"));
    fails(set("token", "none"), ErrorCode::NotFound, Some("preset_id"));
    fails(set("map", icon), ErrorCode::InvalidInput, Some("kind"));
    assert_eq!(e.last(), json!({"token": "none", "item": icon}));

    // An id that points at nothing, or at the other kind, reads as never chosen.
    let last = json!({"token": icon, "item": U1});
    let e = env_with(json!({"presets": {"last": last}}), |_| {});
    assert_eq!(e.last(), json!({}));
}

// ---------------------------------------------------------------- FR-PRE-06 to 11: resolve

#[test]
fn fr_pre_06_the_built_ins_on_both_fake_models() {
    let e = env();
    let before = e.bytes();
    let r = e.resolve(&json!("builtin:token-top-down"), WH);
    assert_eq!(
        r,
        json!({
            "model_id": WH,
            "values": {
                "prompt_helpers": ["builtin:token-single", "builtin:no-text"],
                "size": {"mode": "ratio", "aspect": "1:1", "long_side": 1024},
                "controls": {"background": "transparent"},
                "export": {"target_px_per_square": 140, "format": "png"},
            },
            "notices": [],
        })
    );
    // Walkthrough step 9: no 4:5, then no transparent background.
    let r = e.resolve(&json!("builtin:item-illustration"), ASPECT);
    let size = json!({"mode": "ratio", "aspect": "3:4", "long_side": 1024});
    assert_eq!(r["values"]["size"], size);
    assert_eq!(codes(&r), ["ratio_changed"]);
    assert_eq!(r["notices"][0]["name"], "4:5");
    assert!(r["values"].get("controls").is_none(), "opaque: no notice");
    assert_eq!(r["values"]["export"], json!({"format": "png"}), "no target");
    let r = e.resolve(&json!("builtin:item-icon"), ASPECT);
    assert_eq!(codes(&r), ["background_unavailable"]);
    assert_eq!(r["values"]["size"]["aspect"], "1:1");

    assert_eq!(e.bytes(), before, "resolving writes nothing");
    assert!(!e.events.names().iter().any(|n| n == EVENT_CHANGED));
}

#[test]
fn fr_pre_06_absent_groups_stay_absent_and_errors() {
    let e = env();
    let r = e.resolved("token", json!({}), WH);
    assert_eq!(r, json!({"model_id": WH, "values": {}, "notices": []}));
    let run =
        |id: &str, model: &str| e.run("pre_resolve", json!({"preset_id": id, "model_id": model}));
    let id = "builtin:token-top-down";
    fails(run(U1, WH), ErrorCode::NotFound, Some("preset_id"));
    fails(run(id, "nope"), ErrorCode::UnknownModel, Some("model_id"));
    fails(run(id, " "), ErrorCode::InvalidInput, Some("model_id"));
    // An edit model makes no new image.
    fails(
        run(id, "fake-edit"),
        ErrorCode::UnknownModel,
        Some("model_id"),
    );
}

#[test]
fn fr_pre_06_a_project_id_must_be_the_open_project_of_the_same_kind() {
    let e = env();
    let run = |preset: &str, project: &Value| {
        let input = json!({"preset_id": preset, "model_id": WH, "project_id": project});
        e.run("pre_resolve", input)
    };
    let token = "builtin:token-top-down";
    fails(run(token, &json!(U1)), ErrorCode::NoProject, None);
    let new = json!({"section": "tokens", "name": "Ogre"});
    let path = e.ok("gen_project_create", new)["path"].clone();
    let id = e.ok("project_open", json!({"path": path}))["project_id"].clone();
    run(token, &id).unwrap();
    fails(
        run(token, &json!(U1)),
        ErrorCode::UnknownId,
        Some("project_id"),
    );
    let r = run("builtin:item-icon", &id);
    fails(r, ErrorCode::InvalidInput, Some("preset_id"));
}

/// Moody is yours and on by default, Gone is hidden, and Grid is for maps.
fn with_helpers() -> Env {
    let mine = |id: &str, label: &str, kind: &str| json!({"id": id, "label": label, "text": "x", "kinds": [kind]});
    let mut moody = mine(U1, "Moody", "token");
    moody["default_on"] = json!(true);
    let list = json!([
        {"id": "builtin:no-text"},
        moody,
        {"id": "builtin:token-plain-bg", "label": "Plain", "hidden": true},
        mine(U2, "Grid", "map"),
        {"id": "builtin:token-single"},
    ]);
    env_with(json!({"prompt_helpers": {"helpers": list}}), |_| {})
}

#[test]
fn fr_pre_07_your_own_preset_ticks_exactly_its_helpers_and_a_built_in_keeps_your_defaults() {
    let e = with_helpers();
    // Helpers-row order, not the preset's.
    let r = e.resolve(&json!("builtin:token-top-down"), WH);
    assert_eq!(
        r["values"]["prompt_helpers"],
        json!(["builtin:no-text", U1, "builtin:token-single"])
    );
    let own = json!({"helpers": [
        {"id": "builtin:token-single", "label": "Single creature"},
        {"id": "builtin:no-text", "label": "No text"},
    ]});
    let r = e.resolved("token", own, WH);
    assert_eq!(
        r["values"]["prompt_helpers"],
        json!(["builtin:no-text", "builtin:token-single"])
    );
    assert!(codes(&r).is_empty());
    let none = e.save("token", "Bare", json!({"helpers": []})).unwrap();
    let r = e.resolve(&none["id"], WH);
    assert_eq!(r["values"]["prompt_helpers"], json!([]), "all off");
}

#[test]
fn fr_pre_07_a_deleted_hidden_or_wrong_kind_helper_is_skipped_by_name() {
    let e = with_helpers();
    let own = json!({"helpers": [
        {"id": "01HZZZZZZZZZZZZZZZZZZZZZZ9", "label": "Deleted one"},
        {"id": "builtin:token-plain-bg", "label": "Old label"},
        {"id": U2, "label": "Grid"},
        {"id": U1, "label": "Moody"},
    ]});
    let r = e.resolved("token", own, WH);
    assert_eq!(r["values"]["prompt_helpers"], json!([U1]));
    assert_eq!(codes(&r), ["helper_missing"; 3]);
    // The label it has now; the saved one once it is deleted.
    let names: Vec<&Value> = r["notices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| &n["name"])
        .collect();
    assert_eq!(names, ["Deleted one", "Plain", "Grid"]);
}

#[test]
fn fr_pre_08_shape_on_width_height_and_ratio_models() {
    let e = env();
    let shape = |aspect: &str| json!({"shape": {"aspect": aspect, "long_side": 9000}});
    // What the preset asks for, not what fits.
    let r = e.resolved("item", shape("4:5"), WH);
    let size = json!({"mode": "ratio", "aspect": "4:5", "long_side": 9000});
    assert_eq!(r["values"]["size"], size);
    assert!(codes(&r).is_empty());

    let on = |aspect: &str, output: OutputSize| {
        let mut preset = builtin("builtin:item-illustration");
        preset.values.shape.as_mut().unwrap().aspect = aspect.into();
        let mut c = caps(WH);
        c.output_size = Some(output);
        let mut notices = vec![];
        let size = resolve_shape(&preset, &c, &mut notices).unwrap().unwrap();
        let codes: Vec<_> = notices.iter().map(|n| n.code).collect();
        (serde_json::to_value(size).unwrap()["aspect"].clone(), codes)
    };
    let ratios = |r: &[&str]| OutputSize::Aspect {
        allowed: r.iter().map(|s| (*s).to_owned()).collect(),
    };
    let some = ratios(&["1:1", "3:4", "2:3"]);
    assert_eq!(on("3:4", some.clone()), (json!("3:4"), vec![]));
    assert_eq!(
        on("9:16", some.clone()),
        (json!("2:3"), vec!["ratio_changed"])
    );
    assert_eq!(
        on("6:8", some),
        (json!("3:4"), vec![]),
        "the model's spelling"
    );
    // `gen_size_fit`'s own notices come through.
    let seedream = OutputSize::Wh {
        min: 1024,
        max: 6240,
        step: 16,
        min_pixels: Some(3_981_312),
    };
    assert_eq!(on("4:5", seedream), (json!("4:5"), vec!["model_minimum"]));
}

#[test]
fn fr_pre_09_background_sets_the_control_by_role() {
    let e = env();
    let r = e.resolve(&json!("builtin:item-illustration"), WH);
    assert_eq!(r["values"]["controls"], json!({"background": "opaque"}));

    // The control's name is the model's.
    let on = |wanted: Background, change: fn(&mut Capabilities)| {
        let mut preset = builtin("builtin:token-top-down");
        preset.values.background = Some(wanted);
        let mut c = caps(WH);
        change(&mut c);
        let mut notices = vec![];
        let controls = resolve_background(&preset, &c, &mut notices);
        let codes: Vec<_> = notices.iter().map(|n| n.code).collect();
        (serde_json::to_value(controls).unwrap(), codes)
    };
    use Background::{Opaque, Transparent};
    fn rename(c: &mut Capabilities) {
        for x in &mut c.controls {
            if x.role == ControlRole::Background {
                x.name = "bg_mode".into();
            }
        }
    }
    fn only_auto(c: &mut Capabilities) {
        for x in &mut c.controls {
            if x.role == ControlRole::Background {
                x.allowed = vec![json!("auto")];
            }
        }
    }
    fn none(c: &mut Capabilities) {
        c.controls.retain(|x| x.role != ControlRole::Background);
    }
    let gone = vec!["background_unavailable"];
    assert_eq!(
        on(Transparent, rename),
        (json!({"bg_mode": "transparent"}), vec![])
    );
    assert_eq!(on(Transparent, only_auto), (Value::Null, gone.clone()));
    assert_eq!(on(Transparent, none), (Value::Null, gone));
    assert_eq!(on(Opaque, only_auto), (Value::Null, vec![]));
    assert_eq!(on(Opaque, none), (Value::Null, vec![]));
}

#[test]
fn fr_pre_10_packs_are_found_by_id_under_their_current_name() {
    let e = env();
    let (ink, wash) = (e.pack("Ink"), e.pack("Wash"));
    let packs = json!({"packs": [
        {"pack_id": wash, "pack_name": "Wash"},
        {"pack_id": U1, "pack_name": "Ink"},
        {"pack_id": ink, "pack_name": "Ink"},
    ]});
    let p = e.save("token", "Mine", packs).unwrap();
    e.ok(
        "ref_pack_rename",
        json!({"pack_id": wash, "name": "Washes"}),
    );
    let r = e.resolve(&p["id"], WH);
    let found = json!([{"pack_id": wash, "name": "Washes"}, {"pack_id": ink, "name": "Ink"}]);
    assert_eq!(r["values"]["packs"], found, "the preset's order");
    // Another pack with the same name isn't the preset's pack.
    assert_eq!(codes(&r), ["pack_missing"]);
    assert_eq!(r["notices"][0]["name"], "Ink");

    e.ok("ref_pack_delete", json!({"pack_id": ink}));
    e.ok("ref_pack_delete", json!({"pack_id": wash}));
    let r = e.resolve(&p["id"], WH);
    assert_eq!(r["values"]["packs"], json!([]));
    assert_eq!(codes(&r), ["pack_missing"; 3]);
}

#[test]
fn fr_pre_10_a_model_without_references_keeps_the_packs_picked() {
    let e = env();
    let id: Ulid = e.pack("Ink").parse().unwrap();
    let mut preset = builtin("builtin:token-top-down");
    preset.values.packs = Some(vec![PresetPack {
        pack_id: id,
        pack_name: "Ink".into(),
        extra: Extra::new(),
    }]);
    let mut c = caps(WH);
    c.slots.clear();
    let settings = e.core.state().settings.clone();
    let check = |id: Ulid| {
        let draft = crate::references::resolve::DraftPack {
            pack_id: id,
            name: "Ink".into(),
            extra: Extra::new(),
        };
        let picked = crate::references::resolve::find_picked(&e.core.ctx, &settings, &[draft]);
        let mut notices = vec![];
        let packs = resolve_packs(&preset, picked, &c, &mut notices).unwrap();
        let codes: Vec<_> = notices.iter().map(|n| n.code).collect();
        (packs.len(), codes)
    };
    assert_eq!(check(id), (1, vec!["references_unavailable"]));
    // With no pack left there is nothing the model could have been sent.
    assert_eq!(check(U1.parse().unwrap()), (0, vec!["pack_missing"]));
}

#[test]
fn fr_pre_11_a_model_in_the_preset_is_used_when_it_is_offered() {
    let e = env();
    let shape = json!({"aspect": "4:5", "long_side": 1024});
    let values = json!({"model_id": ASPECT, "shape": shape, "background": "transparent"});
    let r = e.resolved("item", values, WH);
    assert_eq!(r["model_id"], ASPECT);
    assert_eq!(codes(&r), ["ratio_changed", "background_unavailable"]);

    let gone = json!({"model_id": "model_gone", "background": "transparent"});
    let p = e.save("item", "Gone", gone).unwrap();
    let r = e.resolve(&p["id"], WH);
    assert_eq!(r["model_id"], WH);
    assert_eq!(codes(&r), ["model_missing"]);
    assert_eq!(r["notices"][0]["name"], "model_gone");
    let transparent = json!({"background": "transparent"});
    assert_eq!(
        r["values"]["controls"], transparent,
        "resolved for the current model"
    );
}

#[test]
fn fr_pre_17_the_target_is_a_number_or_null_on_tokens_and_absent_on_items() {
    let e = env();
    let format = json!({"export": {"format": "webp"}});
    let r = e.resolved("token", format.clone(), WH);
    let full = json!({"target_px_per_square": null, "format": "webp"});
    assert_eq!(r["values"]["export"], full, "null = full resolution");
    let r = e.resolved("item", format, WH);
    assert_eq!(r["values"]["export"], json!({"format": "webp"}));
}

/// Size 1 only with a target and neither a creature size nor a grid, and only for a project.
#[test]
fn fr_pre_22_a_target_without_a_source_sets_creature_size_1() {
    let e = env();
    let new = json!({"section": "tokens", "name": "Ogre"});
    let path = e.ok("gen_project_create", new)["path"].clone();
    let id = e.ok("project_open", json!({"path": path}))["project_id"].clone();
    let top_down = json!("builtin:token-top-down");
    let resolve = |preset: &Value| {
        let input = json!({"preset_id": preset, "model_id": WH, "project_id": id});
        let r = e.ok("pre_resolve", input);
        let codes: Vec<String> = codes(&r).into_iter().map(String::from).collect();
        (r["values"]["export"].clone(), codes)
    };
    let kept = json!({"target_px_per_square": 140, "format": "png"});
    let mut sized = kept.clone();
    sized["creature_size"] = json!(1.0);
    let set = vec!["creature_size_set".to_owned()];
    assert_eq!(resolve(&top_down), (sized.clone(), set.clone()));
    // Without a project there is nothing to look at.
    assert_eq!(e.resolve(&top_down, WH)["values"]["export"], kept);
    // No target, no need for a source.
    let full = json!({"export": {"format": "png"}});
    let full = e.save("token", "Full", full).unwrap()["id"].clone();
    assert!(resolve(&full).1.is_empty());

    // What it gives can be saved as it is, before the first image, and is then kept.
    let settings = |size: Value, px: Value| {
        let grid = json!({"mode": "px", "source_px_per_square": px});
        let mut s = json!({"grid": grid, "target_px_per_square": null, "format": "png"});
        s["creature_size"] = size;
        e.ok("export_set_settings", json!({"settings": s}));
    };
    let mut both = sized;
    both["grid"] = json!({"mode": "px"});
    e.ok("export_set_settings", json!({"settings": both}));
    assert_eq!(resolve(&top_down), (kept.clone(), vec![]));
    settings(json!(3), Value::Null);
    assert_eq!(
        resolve(&top_down),
        (kept.clone(), vec![]),
        "an existing size"
    );
    settings(Value::Null, json!(70));
    assert_eq!(resolve(&top_down), (kept, vec![]), "an existing grid");
    settings(Value::Null, Value::Null);
    assert_eq!(resolve(&top_down).1, set);
}

// ---------------------------------------------------------------- the state lock

/// Says whether the core's state was locked while pack files were looked at.
#[derive(Default)]
struct LockProbe {
    state: OnceLock<Arc<Mutex<State>>>,
    looked: AtomicUsize,
    locked: AtomicUsize,
}

impl FsAttributes for LockProbe {
    fn is_cloud_only(&self, path: &Path) -> bool {
        if path.ends_with(crate::references::PACK_FILE)
            && let Some(state) = self.state.get()
        {
            self.looked.fetch_add(1, Ordering::Relaxed);
            if state.try_lock().is_err() {
                self.locked.fetch_add(1, Ordering::Relaxed);
            }
        }
        false
    }

    fn hydrate(&self, _: &Path) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn fr_pre_10_pack_folders_are_read_without_the_state_lock() {
    let probe = Arc::new(LockProbe::default());
    let e = env_with(json!({}), |ctx| ctx.fs = Box::new(probe.clone()));
    let id = e.pack("Ink");
    let packs = json!({"packs": [{"pack_id": id, "pack_name": "Ink"}]});
    let p = e.save("token", "Mine", packs).unwrap();
    let _ = probe.state.set(e.core.state_handle());
    e.resolve(&p["id"], WH);
    assert!(probe.looked.load(Ordering::Relaxed) > 0);
    assert_eq!(probe.locked.load(Ordering::Relaxed), 0);
}

// ---------------------------------------------------------------- FR-PRE-24

#[test]
fn fr_pre_24_a_failed_settings_write_changes_nothing() {
    let stored = json!({"items": [{"id": U1, "kind": "token", "name": "Ink", "values": {}}]});
    let e = env_with(json!({"presets": stored}), |ctx| {
        ctx.faults = Faults::parse("after_temp:settings.json", FaultAction::Error).unwrap();
    });
    let before = (e.bytes(), e.ok("pre_list", json!({})));
    let update = json!({"id": U1, "kind": "token", "name": "Wash", "values": {}});
    for (command, input) in [
        (
            "pre_save",
            json!({"kind": "token", "name": "New", "values": {}}),
        ),
        ("pre_save", update),
        ("pre_delete", json!({"id": U1})),
        ("pre_set_last", json!({"kind": "token", "preset_id": U1})),
    ] {
        fails(e.run(command, input), ErrorCode::Io, None);
        assert_eq!(
            (e.bytes(), e.ok("pre_list", json!({}))),
            before,
            "{command}"
        );
    }
    assert!(e.events.names().is_empty());
    let files: Vec<PathBuf> = std::fs::read_dir(e.dir.path().join("data"))
        .unwrap()
        .map(|f| f.unwrap().path())
        .collect();
    let temp = files
        .iter()
        .any(|f| f.to_string_lossy().contains(crate::fsx::TEMP_MARKER));
    assert!(!temp, "{files:?}");
}

#[test]
fn fr_pre_24_an_id_that_cannot_be_one_is_refused() {
    let e = env();
    for id in [String::new(), "x".repeat(101)] {
        for (command, field, input) in [
            (
                "pre_save",
                "id",
                json!({"id": id, "kind": "token", "name": "A", "values": {}}),
            ),
            ("pre_delete", "id", json!({"id": id})),
            (
                "pre_set_last",
                "preset_id",
                json!({"kind": "token", "preset_id": id}),
            ),
            (
                "pre_resolve",
                "preset_id",
                json!({"preset_id": id, "model_id": WH}),
            ),
        ] {
            fails(e.run(command, input), ErrorCode::InvalidInput, Some(field));
        }
    }
}
