//! Slice 3's New image tools (Appendix A): `models_list`, `model_capabilities`,
//! `prompt_helpers_list`, `references_list`, `generate_estimate`, `generate_submit` (with the
//! window's agent confirm, FR-MCP-40–42) and `candidate_pick` (FR-MCP-27). Tools never write the
//! owner's draft: each estimate and submit carries its own (FR-MCP-13).

use std::path::Path;

use serde_json::{Value, json};

use super::jobs::{candidate_schema, id_schema, object};
use super::{Tool, ToolCx, ToolOutput};
use crate::adapter::ToolError;

pub static TOOLS: &[Tool] = &[
    Tool {
        name: "models_list",
        description: "The provider's models for an operation: `generate` (New image) or \
            `edit_masked` (region edit). Each with model_id, name and operations; stale is true \
            when the list is cached data from while offline.",
        schema: operation_schema,
        commands: &["provider_list_models"],
        run: models_list,
    },
    Tool {
        name: "model_capabilities",
        description: "One model's capabilities for an operation (generate or edit_masked): its \
            controls with types, ranges and defaults, rules, reference slots, seed support, \
            whether a prompt is required, and for generate the output sizes it takes.",
        schema: capabilities_schema,
        commands: &["provider_get_capabilities"],
        run: model_capabilities,
    },
    Tool {
        name: "prompt_helpers_list",
        description: "The owner's prompt helpers (read only), optionally only those for one \
            asset kind (map, token or item): id, label, text and whether each is on by default. \
            Pass helper ids in draft.prompt_helpers; omit it for the defaults.",
        schema: helpers_schema,
        commands: &["prm_helpers_list"],
        run: prompt_helpers_list,
    },
    Tool {
        name: "references_list",
        description: "The reference packs in the library, and the references a model would get \
            for the open project (operation generate or edit_masked): its slots, every item \
            with its key, file, pack, role and whether it is on, notices, and `references`, the \
            selection to pass back as draft.references. Pass a selection to see how it resolves.",
        schema: references_schema,
        commands: &["ref_list_packs", "ref_resolve"],
        run: references_list,
    },
    Tool {
        name: "generate_estimate",
        description: "Estimates a New image job for the open project without running it: \
            estimate_id, cost, candidate count, the final prompt as it would be sent, the size \
            that would be sent with its notices, reference notices, and the spend view (session \
            spend, cap, threshold, needs, over_cap). needs lists what the owner must confirm in \
            the window before generate_submit runs it. Changes nothing.",
        schema: estimate_schema,
        commands: &[
            "project_get",
            "gen_size_fit",
            "gen_controls_evaluate",
            "gen_job_estimate",
        ],
        run: generate_estimate,
    },
    Tool {
        name: "generate_submit",
        description: "Runs a New image job: the same draft as its generate_estimate, and that \
            estimate_id. Within the owner's per-job threshold it runs at once. Otherwise the \
            window asks the owner (up to 120 s): declined → confirm_declined, no answer → \
            confirm_timeout. estimate_stale means estimate again. Returns job_id; follow it \
            with job_wait. While another job runs → job_active.",
        schema: submit_schema,
        commands: &["project_get", "rgn_confirm_request", "gen_job_submit"],
        run: generate_submit,
    },
    Tool {
        name: "candidate_pick",
        description: "Makes a New image candidate the project's base image (a new revision; \
            the window shows it). Over patch layers it returns patches_present{count} unless \
            drop_patches is true (they stay in history, the owner can undo). While the owner \
            is still comparing a job of their own → job_pending.",
        schema: pick_schema,
        commands: &["gen_candidate_pick", "project_get"],
        run: candidate_pick,
    },
];

// ---------------------------------------------------------------- schemas

fn operation_prop() -> Value {
    json!({"type": "string", "enum": ["generate", "edit_masked"], "description": "generate = New image, edit_masked = region edit"})
}

pub(super) fn project_prop() -> Value {
    id_schema("The open project's id (see app_status)")
}

pub(super) fn model_prop() -> Value {
    json!({"type": "string", "minLength": 1, "maxLength": 200, "description": "A model_id from models_list"})
}

fn operation_schema() -> Value {
    object(json!({"operation": operation_prop()}), &["operation"])
}

fn capabilities_schema() -> Value {
    object(
        json!({"model_id": model_prop(), "operation": operation_prop()}),
        &["model_id", "operation"],
    )
}

fn helpers_schema() -> Value {
    object(
        json!({"kind": {"type": "string", "enum": ["map", "token", "item"], "description": "Only helpers for this asset kind"}}),
        &[],
    )
}

/// A references selection (`draft.references`, as references_list returns it).
fn references_prop() -> Value {
    json!({
        "type": ["object", "null"],
        "description": "packs [{pack_id, name}] and items [{key, on, role?}]; null = the defaults",
        "properties": {
            "packs": {"type": "array", "maxItems": 1000, "items": {"type": "object"}},
            "items": {"type": "array", "maxItems": 10000, "items": {"type": "object"}}
        }
    })
}

fn structure_prop() -> Value {
    json!({"type": ["string", "null"], "minLength": 1, "maxLength": 255, "description": "A sketch file name in the project's structure/ folder; null = none"})
}

fn references_schema() -> Value {
    object(
        json!({
            "project_id": project_prop(),
            "model_id": model_prop(),
            "operation": operation_prop(),
            "references": references_prop(),
            "structure": structure_prop(),
        }),
        &["project_id", "model_id", "operation"],
    )
}

fn draft_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["model_id", "size"],
        "description": "The job's own inputs; the owner's draft in the window is never used or changed",
        "properties": {
            "model_id": model_prop(),
            "prompt": {"type": "string", "description": "The prompt; the ticked helpers are appended to it (final_prompt in the estimate shows the result)"},
            "prompt_helpers": {"type": "array", "maxItems": 200, "items": {"type": "string", "minLength": 1, "maxLength": 200}, "description": "Helper ids from prompt_helpers_list; omit for the defaults"},
            "size": {
                "type": "object",
                "additionalProperties": false,
                "required": ["mode"],
                "description": "grid: cols × rows squares at pps px per square (maps); ratio: aspect like 4:3 and long_side px (tokens, items)",
                "properties": {
                    "mode": {"type": "string", "enum": ["grid", "ratio"]},
                    "cols": {"type": "integer", "minimum": 1, "maximum": 200},
                    "rows": {"type": "integer", "minimum": 1, "maximum": 200},
                    "pps": {"type": "integer", "minimum": 16, "maximum": 512},
                    "aspect": {"type": "string", "minLength": 3, "maxLength": 20},
                    "long_side": {"type": "integer", "minimum": 1, "maximum": 16384}
                }
            },
            "controls": {"type": "object", "description": "Control name → value (see model_capabilities)"},
            "seed": {"type": ["integer", "null"], "minimum": 0, "description": "A pinned seed; null = random"},
            "structure": structure_prop(),
            "references": references_prop(),
        }
    })
}

fn estimate_schema() -> Value {
    object(
        json!({"project_id": project_prop(), "draft": draft_schema()}),
        &["project_id", "draft"],
    )
}

fn submit_schema() -> Value {
    object(
        json!({
            "project_id": project_prop(),
            "draft": draft_schema(),
            "estimate_id": {"type": "string", "minLength": 1, "maxLength": 200, "description": "From generate_estimate for this same draft"},
        }),
        &["project_id", "draft", "estimate_id"],
    )
}

fn pick_schema() -> Value {
    let mut s = candidate_schema();
    s["properties"]["drop_patches"] =
        json!({"type": "boolean", "description": "Replace the image even over patch layers"});
    s
}

// ---------------------------------------------------------------- read-only tools

fn models_list(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let out = cx.core.call(
        "provider_list_models",
        json!({"operation": args["operation"]}),
    )?;
    let models: Vec<Value> = out["models"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| json!({"model_id": m["id"], "name": m["name"], "operations": m["operations"]}))
        .collect();
    Ok(ToolOutput::json(
        json!({"models": models, "stale": out["stale"]}),
    ))
}

fn model_capabilities(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let caps = cx.core.call(
        "provider_get_capabilities",
        json!({"model_id": args["model_id"], "operation": args["operation"]}),
    )?;
    Ok(ToolOutput::json(caps))
}

fn prompt_helpers_list(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let input = match args.get("kind") {
        Some(k) => json!({"kind": k}),
        None => json!({}),
    };
    let list = cx.core.call("prm_helpers_list", input)?;
    Ok(ToolOutput::json(json!({"helpers": list})))
}

fn references_list(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let mut input = json!({"model_id": args["model_id"], "operation": args["operation"]});
    for k in ["references", "structure"] {
        if let Some(v) = args.get(k).filter(|v| !v.is_null()) {
            input[k] = v.clone();
        }
    }
    let mut resolved = cx.project_call("ref_resolve", &args["project_id"], input)?;
    if let Some(items) = resolved["items"].as_array_mut() {
        for item in items.iter_mut().filter_map(Value::as_object_mut) {
            item.remove("thumb_key");
            item.remove("thumb_url");
        }
    }
    let packs = cx.core.call("ref_list_packs", json!({}))?;
    let packs: Vec<Value> = packs
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            json!({
                "pack_id": p["pack_id"],
                "name": p["name"],
                "path": p["path"],
                "image_count": p["image_count"],
                "notes_first_line": p["notes_first_line"],
                "notices": p["notices"],
            })
        })
        .collect();
    Ok(ToolOutput::json(
        json!({"packs": packs, "resolved": resolved}),
    ))
}

// ---------------------------------------------------------------- estimate, submit

/// The tool draft as GEN's `GenJobDraft`. Never a `final_prompt`: the core composes the prompt
/// it sends (FR-GEN-16), and nothing here reads or writes the owner's draft (FR-MCP-13).
fn core_draft(d: &Value) -> Value {
    let mut out = d.clone();
    if let Some(m) = out.as_object_mut() {
        if let Some(file) = d["structure"].as_str() {
            m.insert("structure".into(), json!({ "file": file }));
        }
        if let Some(prompt) = m.remove("prompt") {
            m.insert("typed_prompt".into(), prompt);
        }
    }
    out
}

/// `gen_controls_evaluate` on the draft's values as GEN's panel sends them (`evaluateInput`):
/// the prompt and a pinned seed go in under the model's prompt and seed controls, so a given
/// prompt never shows up in `required_missing`. The names come from a first evaluation.
fn evaluate_controls(cx: &ToolCx<'_>, d: &Value) -> Result<Value, ToolError> {
    let mut values = d.get("controls").cloned().unwrap_or_else(|| json!({}));
    let first = cx.core.call(
        "gen_controls_evaluate",
        json!({"model_id": d["model_id"], "values": values}),
    )?;
    let named = |role: &str| {
        first["controls"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|c| c["role"] == role)
            .and_then(|c| c["name"].as_str())
            .map(str::to_owned)
    };
    let mut inserted = false;
    for (role, v) in [("prompt", &d["prompt"]), ("seed", &d["seed"])] {
        if let (Some(name), false, Some(m)) = (named(role), v.is_null(), values.as_object_mut()) {
            m.insert(name, v.clone());
            inserted = true;
        }
    }
    if !inserted {
        return Ok(first);
    }
    cx.core.call(
        "gen_controls_evaluate",
        json!({"model_id": d["model_id"], "values": values}),
    )
}

fn generate_estimate(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let id = &args["project_id"];
    let d = &args["draft"];
    // FR-MCP-12 first: a wrong project never reaches the provider.
    cx.project_call("project_get", id, json!({}))?;
    let fit = cx.core.call(
        "gen_size_fit",
        json!({"model_id": d["model_id"], "size": d["size"]}),
    )?;
    let controls = evaluate_controls(cx, d)?;
    let est = cx.project_call("gen_job_estimate", id, json!({"draft": core_draft(d)}))?;
    let prompt = est["final_prompt"].as_str().unwrap_or_default();
    Ok(ToolOutput::json(json!({
        "estimate_id": est["estimate_id"],
        "cost": est["cost"],
        "candidate_count": est["candidate_count"],
        "final_prompt": prompt,
        "final_prompt_chars": prompt.chars().count(),
        "output": est["output"],
        "size_notices": fit["notices"],
        "controls": {
            "required_missing": controls["required_missing"],
            "unknown_dropped": controls["unknown"],
            "warnings": controls["warnings"],
        },
        "references": est["references"],
        "reference_notices": est["reference_notices"],
        "spend": {"session": est["spend"], "cap": est["cap"], "threshold": est["threshold"]},
        "needs": est["needs"],
        "over_cap": est["over_cap"],
    })))
}

fn generate_submit(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let id = &args["project_id"];
    let estimate_id = &args["estimate_id"];
    // FR-MCP-12 before any dialog: a wrong project never asks the owner.
    cx.project_call("project_get", id, json!({}))?;
    // FR-MCP-40/41: the core decides whether the window must confirm; no dialog when nothing
    // needs it, `over_spend_cap` straight back (FR-MCP-42).
    let confirm = cx
        .core
        .call(
            "rgn_confirm_request",
            json!({"estimate_id": estimate_id, "kind": "gen"}),
        )
        .map_err(|e| {
            // An estimate the core no longer holds: estimate again (FR-RGN-13), as slice 4 says.
            if e.code == "unknown_id" && e.field.as_deref() == Some("estimate_id") {
                ToolError::new("estimate_stale", "the estimate expired; estimate again")
            } else {
                e
            }
        })?;
    let detail = json!({"estimate_id": estimate_id, "request_id": confirm["request_id"]});
    match confirm["outcome"].as_str() {
        Some("approved") => {}
        Some("declined") => {
            return Err(ToolError::new(
                "confirm_declined",
                "the owner declined this job in the window",
            )
            .with_detail(detail));
        }
        Some("timeout") => {
            return Err(ToolError::new(
                "confirm_timeout",
                "the owner didn't answer the confirm in the window within 120 s",
            )
            .with_detail(detail));
        }
        _ => {
            return Err(ToolError::new(
                "internal",
                "rgn_confirm_request: no outcome",
            ));
        }
    }
    let out = cx.project_call(
        "gen_job_submit",
        id,
        json!({"draft": core_draft(&args["draft"]), "estimate_id": estimate_id}),
    )?;
    Ok(ToolOutput::json(json!({
        "job_id": out["job_id"],
        "confirmed_in_window": !confirm["request_id"].is_null(),
    })))
}

// ---------------------------------------------------------------- pick

fn candidate_pick(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let id = &args["project_id"];
    let out = cx.project_call(
        "gen_candidate_pick",
        id,
        json!({
            "job_id": args["job_id"],
            "candidate_id": args["candidate_id"],
            "drop_patches": args["drop_patches"].as_bool().unwrap_or(false),
        }),
    )?;
    let snap = cx.project_call("project_get", id, json!({}))?;
    let path = match (snap["project_dir"].as_str(), out["file"].as_str()) {
        (Some(d), Some(f)) => json!(Path::new(d).join(f)),
        _ => Value::Null,
    };
    Ok(ToolOutput::json(json!({
        "revision_id": out["revision_id"],
        "layer_id": out["layer_id"],
        "path": path,
        "width": snap["width"],
        "height": snap["height"],
        "patches_dropped": out["patches_dropped"],
    })))
}
