//! The example-input round trip (mcp-endpoint §13, FR-MCP-11): each `fixtures/mcp/<tool>.json`
//! passes its tool's schema and maps onto the core commands' `Input` on a real core.
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::Arc;

use pf_core::Core;
use pf_core::context::Context;
use pf_core::time::Timestamp;
use pf_mcp::EventHub;
use pf_mcp::tools;
use serde_json::{Value, json};

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/mcp")
}

/// A core with an empty New image project open (FR-GEN-02); returns its id.
fn core_with_project() -> (tempfile::TempDir, Arc<Core>, Value) {
    let dir = tempfile::tempdir().unwrap();
    let mut ctx = Context::deterministic(dir.path().join("data"), Timestamp(1_800_000_000_000));
    ctx.library_override = Some(dir.path().join("lib"));
    let core = Arc::new(Core::new(ctx).unwrap());
    let out = core
        .dispatch(
            "gen_project_create",
            json!({"section": "maps", "name": "Crypt"}),
        )
        .unwrap();
    core.dispatch("project_open", json!({"path": out["path"]}))
        .unwrap();
    let id = core.dispatch("project_get", json!({})).unwrap()["project_id"].clone();
    (dir, core, id)
}

fn example(name: &str, open_id: &Value) -> Value {
    let path = fixtures_dir().join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{name}: no example input at {}: {e}", path.display()));
    let text = text.replace("\"$open_project_id\"", &open_id.to_string());
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"))
}

#[test]
fn fr_mcp_11_every_tool_has_an_example_input_and_every_example_a_tool() {
    let names: Vec<String> = std::fs::read_dir(fixtures_dir())
        .unwrap()
        .filter_map(|e| {
            let name = e.unwrap().file_name().to_string_lossy().into_owned();
            name.strip_suffix(".json").map(str::to_owned)
        })
        .collect();
    for n in &names {
        assert!(
            tools::find(n).is_some(),
            "fixtures/mcp/{n}.json names no tool"
        );
    }
    for t in tools::all() {
        assert!(
            names.iter().any(|n| n == t.name),
            "{} has no fixtures/mcp example",
            t.name
        );
    }
}

#[test]
fn fr_mcp_11_each_example_input_maps_onto_the_core_input() {
    let (_d, core, id) = core_with_project();
    let hub = EventHub::default();
    for tool in tools::all() {
        let args = example(tool.name, &id);
        pf_mcp::schema::check(&(tool.schema)(), &args)
            .unwrap_or_else(|e| panic!("{}: the example fails the schema: {e:?}", tool.name));
        // `dispatch_json` reports a core `Input` that won't deserialise as invalid_input(input).
        if let Err(e) = tools::call(&*core, &hub, tool, &args) {
            assert!(
                !(e.code == "invalid_input" && e.field.as_deref() == Some("input")),
                "{}: the mapped input doesn't fit the core command: {}",
                tool.name,
                e.message
            );
        }
    }
}

#[test]
fn slice_1_tools_succeed_on_an_open_project() {
    let (_d, core, id) = core_with_project();
    let hub = EventHub::default();
    let run = |name: &str| {
        tools::call(
            &*core,
            &hub,
            tools::find(name).unwrap(),
            &example(name, &id),
        )
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
        .structured
    };
    let status = run("app_status");
    assert_eq!(status["project"]["project_id"], id);
    assert_eq!(status["project"]["name"], "Crypt");
    let list = run("projects_list");
    assert_eq!(list["projects"][0]["name"], "Crypt");
    assert_eq!(list["projects"][0]["project_id"], id);
    let project = run("project_get");
    assert_eq!(project["project_id"], id);
    assert_eq!(project["has_image"], false);
    assert_eq!(project["layers"], json!([]));
    assert_eq!(project["active_job"], Value::Null, "R121: no job yet");

    // FR-MCP-12: another id → project_not_open naming the open project.
    let e = tools::call(
        &*core,
        &hub,
        tools::find("project_get").unwrap(),
        &json!({"project_id": "01J0000000000000000000000Z"}),
    )
    .unwrap_err();
    assert_eq!(e.code, "project_not_open");
    assert_eq!(e.detail["open"]["project_id"], id);
    assert_eq!(e.detail["open"]["name"], "Crypt");
    // An id that can't be a project id gets the same answer, not invalid_input.
    let e = tools::call(
        &*core,
        &hub,
        tools::find("project_get").unwrap(),
        &json!({"project_id": "nope"}),
    )
    .unwrap_err();
    assert_eq!(
        (e.code.as_str(), e.detail["open"]["name"].clone()),
        ("project_not_open", json!("Crypt"))
    );
}
