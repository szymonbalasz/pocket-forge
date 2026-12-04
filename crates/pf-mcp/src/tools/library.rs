//! Slice 6's tools (Appendix A): library, project, revision, iteration and export tools.
//! `project_show`, `project_create_empty`, `project_create_from_images`, `project_folder_list`,
//! `project_folder_add`, `revisions_list`, `iterations_list`, `export_plan`, `export_run`,
//! `export_file`. Slice 3 owns `references_list`.
//!
//! Path inputs must be absolute: the app process's working directory means nothing to an agent
//! in another repo. Results carry absolute paths of library files (FR-MCP-14).

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Map, Value, json};

use super::{Tool, ToolCx, ToolOutput};
use crate::adapter::ToolError;

/// `export_run` and `export_file` wait this long for the export's end (FR-MCP-16, OQ-MCP-23).
pub const EXPORT_WAIT: Duration = Duration::from_secs(120);

/// The project folders tools may list and add to (Appendix A; `parts` is not exposed).
const FOLDERS: &[&str] = &["references", "structure"];

/// Most paths one call may copy in.
const MAX_PATHS: u64 = 1000;

pub static TOOLS: &[Tool] = &[
    Tool {
        name: "project_show",
        description: "Asks the window to open the asset project at `path` (an absolute project \
            folder from projects_list). The window opens it through its own close guards: \
            pending saves are flushed and the owner answers any unsaved or export question. \
            Waits up to 30 s. Result: outcome `opened` with the project summary, or `refused` \
            with reason owner_cancelled, unsaved or timeout.",
        schema: show_schema,
        commands: &["project_show_request"],
        run: project_show,
    },
    Tool {
        name: "project_create_empty",
        description: "Creates a project with no image yet in a library section (a New image \
            project). `name` defaults to the section's usual name; a taken name gets a \
            ` (2)` suffix. Home shows it at once. Result: project_id, name and absolute path. \
            Open it in the window with project_show.",
        schema: create_empty_schema,
        commands: &[
            "gen_project_suggest_name",
            "gen_project_create",
            "library_list_projects",
        ],
        run: project_create_empty,
    },
    Tool {
        name: "project_create_from_images",
        description: "Creates one project per image in a library section, copying each image \
            in (the originals are never changed). `paths` are absolute image files or folders \
            (searched recursively). Result: one item per source with status created, \
            already_in_library (that project's path) or skipped (with a reason).",
        schema: create_from_images_schema,
        commands: &["project_create", "library_list_projects"],
        run: project_create_from_images,
    },
    Tool {
        name: "project_folder_list",
        description: "The files in the open project's `references` or `structure` folder: \
            name, absolute path, bytes, modified time, whether it is an image, and a state \
            (cloud_only, corrupt) when not plain.",
        schema: folder_list_schema,
        commands: &["project_folder_list"],
        run: project_folder_list,
    },
    Tool {
        name: "project_folder_add",
        description: "Copies files into the open project's `references` or `structure` folder \
            under free names; the sources are never changed, and nothing there is overwritten. \
            `paths` are absolute. Result: the folder's new listing.",
        schema: folder_add_schema,
        commands: &["project_folder_add"],
        run: project_folder_add,
    },
    Tool {
        name: "revisions_list",
        description: "The open project's revisions (History), oldest first: id, seq, time, \
            reason and label, plus the head revision. Read only: only the owner restores a \
            revision, in the window.",
        schema: project_only_schema,
        commands: &["project_get", "project_list_revisions"],
        run: revisions_list,
    },
    Tool {
        name: "iterations_list",
        description: "The open project's iterations (jobs), as the window's tracker shows \
            them: job_id, state, operation, candidate counts, cost, whether a layer from it is \
            on the canvas, who submitted it and what an agent sent, and the absolute results \
            folder.",
        schema: project_only_schema,
        commands: &["project_get", "rgn_iterations_list"],
        run: iterations_list,
    },
    Tool {
        name: "export_plan",
        description: "What export_run would write with these settings: output size, scale, \
            the absolute file path in the project's `exports/` folder, whether that file \
            exists, the formats available at that size, estimated memory and warnings. \
            Writes nothing.",
        schema: export_settings_schema,
        commands: &["project_get", "export_plan"],
        run: export_plan,
    },
    Tool {
        name: "export_run",
        description: "Exports the open project's working image (layers flattened) into its \
            `exports/` folder with these settings, once: the project's saved export settings \
            don't change. Waits up to 120 s. Result: state `done` with the absolute path, \
            size, bytes and format, or state `running` with the export_id if it takes longer. \
            An existing file is reported as `exists`; copy the file elsewhere yourself.",
        schema: export_settings_schema,
        commands: &["export_start"],
        run: export_run,
    },
    Tool {
        name: "export_file",
        description: "Exports one image file of the open project (absolute `source`, e.g. \
            from project_folder_list or a candidate path) into its `exports/` folder in \
            `format`, at its own size. Waits up to 120 s, like export_run.",
        schema: export_file_schema,
        commands: &["project_get", "export_file"],
        run: export_file,
    },
];

// ---------------------------------------------------------------- schemas

fn project_id_prop() -> Value {
    json!({"type": "string", "minLength": 1, "maxLength": 64, "description": "The open project's id (see app_status)"})
}

fn section_prop() -> Value {
    json!({"type": "string", "enum": ["maps", "tokens", "items"], "description": "Library section"})
}

fn path_prop(what: &str) -> Value {
    json!({"type": "string", "minLength": 1, "maxLength": 4096, "description": what})
}

fn paths_prop(what: &str) -> Value {
    json!({"type": "array", "maxItems": MAX_PATHS, "items": path_prop(what), "description": "At least one absolute path"})
}

fn folder_prop() -> Value {
    json!({"type": "string", "enum": FOLDERS, "description": "Project folder"})
}

fn object(required: &[&str], properties: Value) -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": required,
        "properties": properties,
    })
}

fn show_schema() -> Value {
    object(
        &["path"],
        json!({"path": path_prop("Absolute project folder (projects_list `path`)")}),
    )
}

fn create_empty_schema() -> Value {
    object(
        &["section"],
        json!({
            "section": section_prop(),
            "name": {"type": "string", "minLength": 1, "maxLength": 200, "description": "Project name (default: the section's usual name)"},
        }),
    )
}

fn create_from_images_schema() -> Value {
    object(
        &["section", "paths"],
        json!({"section": section_prop(), "paths": paths_prop("Absolute image file or folder")}),
    )
}

fn project_only_schema() -> Value {
    object(&["project_id"], json!({"project_id": project_id_prop()}))
}

fn folder_list_schema() -> Value {
    object(
        &["project_id", "folder"],
        json!({"project_id": project_id_prop(), "folder": folder_prop()}),
    )
}

fn folder_add_schema() -> Value {
    object(
        &["project_id", "folder", "paths"],
        json!({
            "project_id": project_id_prop(),
            "folder": folder_prop(),
            "paths": paths_prop("Absolute file to copy in"),
        }),
    )
}

/// EXP's `ExportSettings` (FR-EXP-06, 10), field for field: the core refuses unknown fields.
fn settings_prop() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["grid", "format"],
        "description": "Export settings: the map's grid, the output px per square (null = full resolution) and the format",
        "properties": {
            "grid": {
                "type": "object",
                "additionalProperties": false,
                "required": ["mode"],
                "description": "px: source_px_per_square; cells: cols and rows of the whole image",
                "properties": {
                    "mode": {"type": "string", "enum": ["px", "cells"]},
                    "source_px_per_square": {"type": "number", "description": "Source px per grid square (mode px)"},
                    "cols": {"type": "integer", "description": "Grid columns (mode cells)"},
                    "rows": {"type": "integer", "description": "Grid rows (mode cells)"},
                },
            },
            "target_px_per_square": {"type": ["integer", "null"], "description": "Output px per square; null keeps full resolution"},
            "format": {"type": "string", "enum": ["png", "jpeg", "webp"]},
        },
    })
}

fn export_settings_schema() -> Value {
    object(
        &["project_id", "settings"],
        json!({"project_id": project_id_prop(), "settings": settings_prop()}),
    )
}

fn export_file_schema() -> Value {
    object(
        &["project_id", "source", "format"],
        json!({
            "project_id": project_id_prop(),
            "source": path_prop("Absolute path of an image file in the open project"),
            "format": {"type": "string", "enum": ["png", "jpeg", "webp"]},
        }),
    )
}

// ---------------------------------------------------------------- helpers

/// An absolute path argument, or `invalid_input(field)`.
fn absolute<'v>(field: &str, v: &'v Value) -> Result<&'v str, ToolError> {
    let s = v.as_str().unwrap_or_default();
    if Path::new(s).is_absolute() {
        Ok(s)
    } else {
        Err(ToolError::invalid(field, "give an absolute path"))
    }
}

fn absolute_paths(field: &str, v: &Value) -> Result<(), ToolError> {
    let paths = v.as_array().map(Vec::as_slice).unwrap_or_default();
    if paths.is_empty() {
        return Err(ToolError::invalid(field, "give at least one path"));
    }
    for (i, p) in paths.iter().enumerate() {
        absolute(&format!("{field}[{i}]"), p)?;
    }
    Ok(())
}

/// The open project's folder; checks `project_id` (FR-MCP-12).
fn project_dir(cx: &ToolCx<'_>, project_id: &Value) -> Result<PathBuf, ToolError> {
    let snap = cx.project_call("project_get", project_id, json!({}))?;
    snap["project_dir"]
        .as_str()
        .map(PathBuf::from)
        .ok_or_else(|| ToolError::new("internal", "project_get returned no project_dir"))
}

/// A project-relative path with `/` separators (`results/003 crypt`, `exports/…`) under `dir`.
fn rel_path(dir: &Path, rel: &str) -> PathBuf {
    rel.split('/')
        .filter(|c| !c.is_empty())
        .fold(dir.to_path_buf(), |p, c| p.join(c))
}

/// `library_list_projects` as `path → project_id`, for results that name new projects.
fn project_ids(cx: &ToolCx<'_>, section: &Value) -> Map<String, Value> {
    cx.core
        .call("library_list_projects", json!({"section": section}))
        .ok()
        .and_then(|v| v.as_array().cloned())
        .into_iter()
        .flatten()
        .filter_map(|c| Some((c["path"].as_str()?.to_owned(), c["id"].clone())))
        .collect()
}

/// A folder listing without the window-only `thumb_url`.
fn files(listing: Value) -> Value {
    let rows = listing
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| {
            let mut f = f.clone();
            if let Some(m) = f.as_object_mut() {
                m.remove("thumb_url");
            }
            f
        })
        .collect();
    Value::Array(rows)
}

/// Waits on the event sink for the end of export `export_id` (FR-MCP-16, 18): events after
/// `after`, which the caller read before it started the export (tests run exports inline).
fn export_wait(
    cx: &ToolCx<'_>,
    after: u64,
    started: &Value,
    timeout: Duration,
) -> Result<ToolOutput, ToolError> {
    let id = &started["export_id"];
    let end = cx.events.wait_for(after, timeout, |name, p| {
        let end = matches!(name, "export:done" | "export:failed" | "export:canceled");
        (end && &p["export_id"] == id).then(|| (name.to_owned(), p.clone()))
    });
    match end {
        Some((name, p)) if name == "export:done" => Ok(ToolOutput::json(json!({
            "export_id": id,
            "state": "done",
            "path": p["path"],
            "width": p["width"],
            "height": p["height"],
            "bytes": p["bytes"],
            "format": p["format"],
            "fallback": p["fallback"],
        }))),
        Some((name, p)) if name == "export:failed" => {
            let code = p["code"].as_str().unwrap_or("internal");
            let message = p["detail"]["message"]
                .as_str()
                .unwrap_or("the export failed");
            let mut detail = p["detail"].clone();
            if let Some(m) = detail.as_object_mut() {
                m.remove("message");
                m.insert("export_id".into(), id.clone());
            }
            Err(ToolError::new(code, message).with_detail(detail))
        }
        Some(_) => Err(
            ToolError::new("canceled", "the export was canceled in the window")
                .with_detail(json!({"export_id": id})),
        ),
        None => Ok(ToolOutput::json(
            json!({"export_id": id, "state": "running"}),
        )),
    }
}

// ---------------------------------------------------------------- tools

fn project_show(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let path = absolute("path", &args["path"])?;
    let out = cx
        .core
        .call("project_show_request", json!({"path": path}))?;
    Ok(ToolOutput::json(out))
}

fn project_create_empty(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let section = &args["section"];
    let mut suggest = json!({"section": section});
    if let Some(name) = args.get("name") {
        suggest["name"] = name.clone();
    }
    let name = cx.core.call("gen_project_suggest_name", suggest)?["name"].clone();
    let created = cx.core.call(
        "gen_project_create",
        json!({"section": section, "name": name}),
    )?;
    let path = created["path"].clone();
    let id = path
        .as_str()
        .and_then(|p| project_ids(cx, section).remove(p))
        .unwrap_or(Value::Null);
    Ok(ToolOutput::json(json!({
        "project_id": id,
        "name": name,
        "path": path,
        "section": section,
    })))
}

fn project_create_from_images(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    absolute_paths("paths", &args["paths"])?;
    let section = &args["section"];
    let out = cx.core.call(
        "project_create",
        json!({"section": section, "paths": args["paths"]}),
    )?;
    let ids = project_ids(cx, section);
    let items: Vec<Value> = out["items"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| {
            let mut item = item.clone();
            let id = item["path"].as_str().and_then(|p| ids.get(p)).cloned();
            if let (Some(m), Some(id)) = (item.as_object_mut(), id) {
                m.insert("project_id".into(), id);
            }
            item
        })
        .collect();
    Ok(ToolOutput::json(json!({"items": items})))
}

fn project_folder_list(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let out = cx.project_call(
        "project_folder_list",
        &args["project_id"],
        json!({"folder": args["folder"]}),
    )?;
    Ok(ToolOutput::json(
        json!({"folder": args["folder"], "files": files(out)}),
    ))
}

fn project_folder_add(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    absolute_paths("paths", &args["paths"])?;
    let out = cx.project_call(
        "project_folder_add",
        &args["project_id"],
        json!({"folder": args["folder"], "paths": args["paths"]}),
    )?;
    Ok(ToolOutput::json(
        json!({"folder": args["folder"], "files": files(out)}),
    ))
}

fn revisions_list(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let id = &args["project_id"];
    let snap = cx.project_call("project_get", id, json!({}))?;
    let revisions = cx.project_call("project_list_revisions", id, json!({}))?;
    Ok(ToolOutput::json(json!({
        "head_revision": snap["head_revision"],
        "revisions": revisions,
    })))
}

fn iterations_list(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let id = &args["project_id"];
    let dir = project_dir(cx, id)?;
    let rows = cx.project_call("rgn_iterations_list", id, json!({}))?;
    // The core's rows as they are (who submitted, what an agent sent), plus the absolute
    // results folder.
    let rows: Vec<Value> = rows
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            let mut r = r.clone();
            let path = r["dir"].as_str().map(|d| json!(rel_path(&dir, d)));
            if let Some(m) = r.as_object_mut() {
                m.insert("path".into(), path.unwrap_or(Value::Null));
            }
            r
        })
        .collect();
    Ok(ToolOutput::json(json!({"iterations": rows})))
}

fn export_plan(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let id = &args["project_id"];
    let dir = project_dir(cx, id)?;
    let mut plan = cx.project_call("export_plan", id, json!({"settings": args["settings"]}))?;
    if let Some(rel) = plan["path"].as_str().map(str::to_owned) {
        plan["path"] = json!(rel_path(&dir, &rel));
    }
    Ok(ToolOutput::json(plan))
}

fn export_run(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let settings = &args["settings"];
    let after = cx.events.seq();
    // FR-MCP-13: `format_override` keeps the project's export settings as they are (FR-EXP-30);
    // no `dest`, so the file goes to `exports/` (OQ-MCP-28).
    let started = cx.project_call(
        "export_start",
        &args["project_id"],
        json!({"settings": settings, "format_override": settings["format"]}),
    )?;
    export_wait(cx, after, &started, EXPORT_WAIT)
}

fn export_file(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let id = &args["project_id"];
    let source = absolute("source", &args["source"])?;
    project_dir(cx, id)?;
    let after = cx.events.seq();
    let input =
        json!({"source": source, "format": args["format"], "dest": "exports", "project_id": id});
    let started = match cx.core.call("export_file", input) {
        Ok(started) => started,
        // A file of another project: the core says "not the open project".
        Err(e) if e.code == "no_project" && !e.detail["reason"].is_null() => {
            return Err(ToolError::invalid(
                "source",
                "that file isn't in the open project",
            ));
        }
        // The project changed since the check above: report it as project_not_open.
        Err(e)
            if e.code == "no_project"
                || (e.code == "unknown_id" && e.field.as_deref() == Some("project_id")) =>
        {
            return Err(project_dir(cx, id).err().unwrap_or(e));
        }
        Err(e) => return Err(e),
    };
    export_wait(cx, after, &started, EXPORT_WAIT)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLICE_6: &[&str] = &[
        "project_show",
        "project_create_empty",
        "project_create_from_images",
        "project_folder_list",
        "project_folder_add",
        "revisions_list",
        "iterations_list",
        "export_plan",
        "export_run",
        "export_file",
    ];

    #[test]
    fn fr_mcp_10_tools_list_holds_exactly_slice_6s_appendix_a_tools() {
        let names: Vec<&str> = TOOLS.iter().map(|t| t.name).collect();
        assert_eq!(names, SLICE_6);
        let listed = super::super::list();
        let listed: Vec<&str> = listed
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        for name in SLICE_6 {
            assert!(listed.contains(name), "tools/list lacks {name}");
        }
        // Every listed tool is an Appendix A tool (slices 3 and 4 append theirs after these).
        let appendix = super::super::tests::APPENDIX_A;
        for name in &listed {
            assert!(appendix.contains(name), "{name} isn't an Appendix A tool");
        }
    }

    #[test]
    fn fr_mcp_26_no_tool_restores_a_revision() {
        for t in super::super::all() {
            assert!(
                !t.commands.contains(&"project_restore_revision"),
                "{}",
                t.name
            );
            assert!(!t.name.contains("restore"), "{}", t.name);
        }
    }

    #[test]
    fn fr_mcp_13_export_run_passes_format_override_and_never_dest() {
        let stub = crate::adapter::tests::Stub::default();
        // A refusal, so the tool doesn't wait for an export:done the stub never sends.
        *stub.reply.lock().unwrap() = Some(Err(pf_core::CoreError::new(
            pf_core::error::ErrorCode::Busy,
            "an export of this project is already running",
        )));
        let args = json!({
            "project_id": "01J0000000000000000000000Z",
            "settings": {"grid": {"mode": "px", "source_px_per_square": 100}, "target_px_per_square": 70, "format": "webp"},
        });
        let tool = super::super::find("export_run").unwrap();
        let e = super::super::call(&stub, &crate::events::EventHub::default(), tool, &args)
            .unwrap_err();
        assert_eq!(e.code, "busy");
        let calls = stub.calls.lock().unwrap();
        let (name, input) = calls.first().unwrap();
        assert_eq!(name, "export_start");
        assert_eq!(input["format_override"], "webp");
        assert_eq!(input["settings"], args["settings"]);
        assert!(input.get("dest").is_none(), "exports/ only (OQ-MCP-28)");
        assert!(input.get("replace").is_none());
        assert_eq!(input["project_id"], args["project_id"]);
    }

    /// Answers each command by name; on `export_start`/`export_file` a thread emits `later` on
    /// the hub after a short delay, as the export thread does in the app.
    struct ByName {
        replies: Vec<(&'static str, Value)>,
        hub: std::sync::Arc<crate::events::EventHub>,
        later: Option<(&'static str, Value)>,
    }

    impl crate::adapter::CoreApi for ByName {
        fn dispatch(&self, name: &str, _input: Value) -> Result<Value, pf_core::CoreError> {
            if name.starts_with("export_")
                && name != "export_plan"
                && let Some((event, payload)) = self.later.clone()
            {
                let hub = self.hub.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(50));
                    pf_core::context::EventSink::emit(&*hub, event, payload);
                });
            }
            let reply = self.replies.iter().find(|(n, _)| *n == name);
            Ok(reply.map_or(json!({}), |(_, v)| v.clone()))
        }

        fn emit(&self, _: &str, _: Value) {}

        fn now(&self) -> Value {
            json!("2027-01-15T08:00:00Z")
        }
    }

    const PID: &str = "01J0000000000000000000000Z";

    fn by_name(later: Option<(&'static str, Value)>) -> ByName {
        ByName {
            replies: vec![
                (
                    "project_get",
                    json!({"project_id": PID, "project_dir": "/lib/Maps/Crypt"}),
                ),
                ("export_start", json!({"export_id": "e1"})),
                ("export_file", json!({"export_id": "e1"})),
                (
                    "rgn_iterations_list",
                    json!([{"job_id": "j", "dir": "results/001 crypt"}, {"job_id": "k", "dir": null}]),
                ),
            ],
            hub: Default::default(),
            later,
        }
    }

    fn run(core: &ByName, tool: &str) -> Result<Value, ToolError> {
        let args = json!({
            "project_id": PID,
            "settings": {"grid": {"mode": "px"}, "format": "png"},
            "source": if cfg!(windows) { r"C:\lib\a.png" } else { "/lib/Maps/Crypt/a.png" },
            "format": "png",
        });
        let t = super::super::find(tool).unwrap();
        let mut args = args;
        let props = (t.schema)()["properties"].clone();
        args.as_object_mut()
            .unwrap()
            .retain(|k, _| props.get(k).is_some());
        super::super::call(core, &core.hub, t, &args).map(|o| o.structured)
    }

    #[test]
    fn fr_mcp_16_export_run_waits_for_a_later_done() {
        let core = by_name(Some((
            "export:done",
            json!({"export_id": "e1", "path": "/x/exports/a.png", "width": 4, "height": 3,
                   "bytes": 99, "format": "png", "fallback": null, "record_saved": true}),
        )));
        for tool in ["export_run", "export_file"] {
            let out = run(&core, tool).unwrap();
            assert_eq!(out["state"], "done", "{tool}");
            assert_eq!(out["export_id"], "e1");
            assert_eq!(out["path"], "/x/exports/a.png");
            assert_eq!(
                (out["width"].clone(), out["bytes"].clone()),
                (json!(4), json!(99))
            );
        }
    }

    #[test]
    fn fr_mcp_16_export_failed_and_canceled_are_tool_errors_naming_the_export() {
        let core = by_name(Some((
            "export:failed",
            json!({"export_id": "e1", "code": "disk_full", "detail": {"message": "the disk is full", "free": 1}}),
        )));
        let e = run(&core, "export_run").unwrap_err();
        assert_eq!(
            (e.code.as_str(), e.message.as_str()),
            ("disk_full", "the disk is full")
        );
        assert_eq!(e.detail, json!({"export_id": "e1", "free": 1}));
        let core = by_name(Some(("export:canceled", json!({"export_id": "e1"}))));
        let e = run(&core, "export_file").unwrap_err();
        assert_eq!(e.code, "canceled");
        assert_eq!(e.detail["export_id"], "e1");
        // Another export's end isn't this one's.
        let core = by_name(Some(("export:canceled", json!({"export_id": "e2"}))));
        let cx = ToolCx {
            core: crate::adapter::Adapter::new(&core),
            events: &core.hub,
        };
        let after = core.hub.seq();
        cx.core.call("export_start", json!({})).unwrap();
        let out = export_wait(
            &cx,
            after,
            &json!({"export_id": "e1"}),
            Duration::from_millis(300),
        )
        .unwrap();
        assert_eq!(
            out.structured,
            json!({"export_id": "e1", "state": "running"})
        );
    }

    #[test]
    fn fr_mcp_16_an_export_past_the_wait_is_still_running_not_an_error() {
        let core = by_name(None);
        let cx = ToolCx {
            core: crate::adapter::Adapter::new(&core),
            events: &core.hub,
        };
        let out = export_wait(
            &cx,
            core.hub.seq(),
            &json!({"export_id": "e1"}),
            Duration::from_millis(60),
        )
        .unwrap();
        assert_eq!(out.structured["state"], "running");
        assert_eq!(EXPORT_WAIT, Duration::from_secs(120), "OQ-MCP-23");
    }

    #[test]
    fn fr_mcp_14_iterations_list_gives_the_absolute_results_folder() {
        let core = by_name(None);
        let out = run(&core, "iterations_list").unwrap();
        let rows = out["iterations"].as_array().unwrap();
        let want = Path::new("/lib/Maps/Crypt")
            .join("results")
            .join("001 crypt");
        assert_eq!(rows[0]["path"], json!(want));
        assert_eq!(
            rows[0]["dir"], "results/001 crypt",
            "the core's row as it is"
        );
        assert_eq!(rows[1]["path"], Value::Null);
    }
}
