//! Slice 1's read-only tools (Appendix A): `app_status`, `projects_list`, `project_get`.

use std::path::Path;

use serde_json::{Value, json};

use super::{Tool, ToolCx, ToolOutput, project_not_open};
use crate::adapter::ToolError;

pub static TOOLS: &[Tool] = &[
    Tool {
        name: "app_status",
        description: "Pocket Forge's state: app version, provider mode and connectivity, balance, \
            session spend with the spend cap and per-job threshold, and the project open in the \
            window (or null). Call it first.",
        schema: no_args,
        commands: &[
            "app_info",
            "provider_status",
            "provider_balance",
            "rgn_spend_get",
            "project_get",
        ],
        run: app_status,
    },
    Tool {
        name: "projects_list",
        description: "The asset projects in one library section (maps, tokens or items): id, \
            name, absolute folder path, kind, thumbnail path, iteration count and last edit.",
        schema: section_schema,
        commands: &["library_list_projects"],
        run: projects_list,
    },
    Tool {
        name: "project_get",
        description: "The project open in the window, read only: size, layers, head revision, \
            the active job (or null) and a summary of the owner's draft. `project_id` must be the \
            open project's id (see app_status), else the result is project_not_open.",
        schema: project_schema,
        commands: &["project_get", "rgn_iterations_list"],
        run: project_get,
    },
];

fn no_args() -> Value {
    json!({"type": "object", "properties": {}, "additionalProperties": false})
}

fn section_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["section"],
        "properties": {
            "section": {"type": "string", "enum": ["maps", "tokens", "items"], "description": "Library section"}
        }
    })
}

fn project_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["project_id"],
        "properties": {
            "project_id": {"type": "string", "minLength": 1, "maxLength": 64, "description": "The open project's id"}
        }
    })
}

fn is_code(e: &ToolError, code: &str) -> bool {
    e.code == code
}

fn app_status(cx: &ToolCx<'_>, _: &Value) -> Result<ToolOutput, ToolError> {
    let info = cx.core.call("app_info", json!({}))?;
    // The balance first: it reaches the provider, so the connectivity read after it is current.
    let balance = cx.core.call("provider_balance", json!({}))?;
    let provider = cx.core.call("provider_status", json!({}))?;
    let spend = cx.core.call("rgn_spend_get", json!({}))?;
    let project = match cx.core.call("project_get", json!({})) {
        Ok(p) if p.is_null() => Value::Null,
        Ok(p) => {
            json!({"project_id": p["project_id"], "name": p["name"], "kind": p["kind"], "project_dir": p["project_dir"]})
        }
        Err(e) if is_code(&e, "no_project") => Value::Null,
        Err(e) => return Err(e),
    };
    Ok(ToolOutput::json(json!({
        "app_version": info["version"],
        "provider": {
            "mode": provider["mode"],
            "configured": provider["configured"],
            "connectivity": provider["connectivity"],
            "balance": balance,
        },
        "spend": {"session": spend["spend"], "cap": spend["cap"], "threshold": spend["threshold"]},
        "project": project,
    })))
}

fn projects_list(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let cards = cx
        .core
        .call("library_list_projects", json!({"section": args["section"]}))?;
    let cards = cards
        .as_array()
        .ok_or_else(|| ToolError::new("internal", "library_list_projects returned no list"))?;
    let projects: Vec<Value> = cards
        .iter()
        .map(|c| {
            let thumb = c["path"]
                .as_str()
                .map(|p| Path::new(p).join(".pforge").join("thumb.jpg"))
                .filter(|t| t.is_file());
            json!({
                "project_id": c["id"],
                "name": c["name"],
                "path": c["path"],
                "kind": c["kind"],
                "thumbnail_path": thumb,
                "iterations": c["iterations"],
                "last_edited": c["last_edited"],
            })
        })
        .collect();
    Ok(ToolOutput::json(json!({"projects": projects})))
}

/// Job states that mean a job is still under way (not fetched, not terminal).
const ACTIVE: &[&str] = &[
    "requested",
    "submitted",
    "queued",
    "running",
    "succeeded",
    "unknown",
];

fn project_get(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    // `project_get` returns the open project's snapshot (null = none open); the tool compares
    // its id with the requested one.
    let snap = match cx.core.call("project_get", json!({})) {
        Ok(s) if s.is_null() => return Err(project_not_open(None)),
        Ok(s) => s,
        Err(e) if is_code(&e, "no_project") => return Err(project_not_open(None)),
        Err(e) => return Err(e),
    };
    if snap["project_id"] != args["project_id"] {
        return Err(project_not_open(Some((&snap["project_id"], &snap["name"]))));
    }
    let rows = cx.core.call("rgn_iterations_list", json!({}))?;
    let active_job = rows
        .as_array()
        .into_iter()
        .flatten()
        .find(|r| r["state"].as_str().is_some_and(|s| ACTIVE.contains(&s)))
        .map(|r| json!({"job_id": r["job_id"], "state": r["state"], "operation": r["operation"]}));
    let dir = snap["project_dir"].as_str().map(Path::new);
    let layers: Vec<Value> = snap["layers"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|l| {
            let path = match (dir, l["file"].as_str()) {
                (Some(d), Some(f)) => json!(d.join(f)),
                _ => Value::Null,
            };
            json!({
                "id": l["id"],
                "kind": l["kind"],
                "visible": l["visible"],
                "opacity": l["opacity"],
                "job_id": l.get("job_id"),
                "candidate_id": l.get("candidate_id"),
                "path": path,
            })
        })
        .collect();
    let d = &snap["draft"];
    let draft = if d.is_null() {
        Value::Null
    } else {
        let prompt = d["final_prompt"].as_str().unwrap_or_default();
        json!({
            "final_prompt": prompt.chars().take(300).collect::<String>(),
            "final_prompt_chars": prompt.chars().count(),
            "model_id": d["model_id"],
            "seed": d["seed"],
            "has_region": !d["region"].is_null(),
            "has_mask": !d["mask_id"].is_null(),
            "has_new_image_draft": !d["generate"].is_null(),
        })
    };
    Ok(ToolOutput::json(json!({
        "project_id": snap["project_id"],
        "name": snap["name"],
        "kind": snap["kind"],
        "project_dir": snap["project_dir"],
        "image_path": snap["image_path"],
        "has_image": snap["has_image"],
        "width": snap["width"],
        "height": snap["height"],
        "format": snap["format"],
        "read_only": snap["read_only"],
        "head_revision": snap["head_revision"],
        "revisions": snap["revisions"].as_array().map_or(0, Vec::len),
        "candidates": snap["candidates"].as_array().map_or(0, Vec::len),
        "layers": layers,
        "active_job": active_job,
        "draft": draft,
    })))
}
