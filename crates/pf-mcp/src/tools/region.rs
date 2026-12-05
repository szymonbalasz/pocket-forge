//! Slice 4's region-edit tools (Appendix A): `region_fit`, `region_edit_estimate`,
//! `region_edit_submit`, `candidate_accept`.
//!
//! The tools never write the owner's draft (FR-MCP-13): every estimate and submit carries its
//! full inputs. `draft.mask` is `{painted: true}` (the mask the owner painted, read from the
//! project's draft and never changed) or `{shapes, invert?}`, which the core rasterises and
//! records with the job (FR-MCP-31, FR-RGN-51). The spend path is the owner's (FR-MCP-40, 41):
//! the core decides whether the window must confirm, and only its approval counts.

use serde_json::{Map, Value, json};

use super::{Tool, ToolCx, ToolOutput};
use crate::adapter::ToolError;

pub static TOOLS: &[Tool] = &[
    Tool {
        name: "region_fit",
        description: "Fits a region (inner rect in image px) to a model: the snapped inner rect, \
            the outer rect with its context margin, and the size that would be sent with the \
            scale. Read only. Pass model_id to fit to that model's input sizes.",
        schema: fit_schema,
        commands: &["rgn_region_fit"],
        run: region_fit,
    },
    Tool {
        name: "region_edit_estimate",
        description: "Estimates a region edit of the open project without running it: estimate \
            id, cost, candidate count, the fit, the final prompt as it would be sent, and the \
            spend view (session spend, cap, threshold, needs: threshold / unknown_cost / \
            set_cap mean the owner confirms in the window). The mask is {painted: true} (the \
            owner's painted mask) or {shapes: [{rect: {x, y, w, h}} | {ellipse: {cx, cy, rx, \
            ry}} | {polygon: {points: [[x, y], ...]}}], invert?} in image px; white = editable. \
            Nothing is written.",
        schema: estimate_schema,
        commands: &["rgn_job_estimate", "rgn_controls_evaluate", "project_get"],
        run: region_edit_estimate,
    },
    Tool {
        name: "region_edit_submit",
        description: "Submits a region edit with the same draft as its estimate and that \
            estimate_id. If the job needs the owner's confirmation, the window asks (up to 120 \
            s): a decline is confirm_declined, no answer confirm_timeout. Returns the job id; \
            follow it with job_wait. The owner's draft, prompt and painted mask are never \
            changed.",
        schema: submit_schema,
        commands: &["project_get", "rgn_confirm_request", "rgn_job_submit"],
        run: region_edit_submit,
    },
    Tool {
        name: "candidate_accept",
        description: "Accepts a region edit candidate as a patch layer on the canvas, with an \
            optional blend (feather_px, colour_match), in one History revision. Returns the new \
            layer and revision ids. A candidate the owner already handled gets the core's \
            refusal.",
        schema: accept_schema,
        commands: &["rgn_candidate_accept"],
        run: candidate_accept,
    },
];

// ---------------------------------------------------------------- schemas

fn project_id() -> Value {
    json!({"type": "string", "minLength": 1, "maxLength": 64, "description": "The open project's id"})
}

fn rect() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["x", "y", "w", "h"],
        "description": "Image px",
        "properties": {
            "x": {"type": "number"}, "y": {"type": "number"},
            "w": {"type": "number"}, "h": {"type": "number"}
        }
    })
}

fn margin() -> Value {
    json!({"type": "integer", "minimum": 0, "maximum": 512, "description": "Context margin in px around the inner rect (default 128)"})
}

fn model_id() -> Value {
    json!({"type": "string", "minLength": 1, "maxLength": 200, "description": "A model id from models_list{operation: edit_masked}"})
}

fn fit_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["project_id", "inner"],
        "properties": {
            "project_id": project_id(),
            "inner": rect(),
            "margin": margin(),
            "model_id": model_id()
        }
    })
}

fn mask_schema() -> Value {
    let num = json!({"type": "number"});
    json!({
        "type": "object",
        "additionalProperties": false,
        "description": "Exactly one of painted: true (the owner's painted mask) or shapes (image px, filled white = editable, clipped to the inner rect)",
        "properties": {
            "painted": {"type": "boolean", "enum": [true]},
            "shapes": {
                "type": "array",
                "maxItems": 64,
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "description": "One key: rect, ellipse or polygon",
                    "properties": {
                        "rect": rect(),
                        "ellipse": {
                            "type": "object",
                            "additionalProperties": false,
                            "required": ["cx", "cy", "rx", "ry"],
                            "properties": {"cx": num, "cy": num, "rx": num, "ry": num}
                        },
                        "polygon": {
                            "type": "object",
                            "additionalProperties": false,
                            "required": ["points"],
                            "properties": {
                                "points": {
                                    "type": "array",
                                    "maxItems": 1000,
                                    "description": "3 or more [x, y] points",
                                    "items": {"type": "array", "maxItems": 2, "items": num}
                                }
                            }
                        }
                    }
                }
            },
            "invert": {"type": "boolean", "description": "Edit everything in the region except the shapes"}
        }
    })
}

fn draft_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["region", "mask", "model_id"],
        "properties": {
            "region": {
                "type": "object",
                "additionalProperties": false,
                "required": ["inner"],
                "properties": {"inner": rect(), "margin": margin()}
            },
            "mask": mask_schema(),
            "model_id": model_id(),
            "prompt": {"type": "string", "maxLength": 20000, "description": "The prompt as typed; prompt helpers and the blend instruction are added as the owner's settings say"},
            "controls": {"type": "object", "description": "Control name → value (model_capabilities lists them)"},
            "seed": {"type": ["integer", "null"], "minimum": 0, "description": "Pinned seed, or null for a random one"},
            "references": {"type": ["object", "null"], "description": "Reference selection {packs, items} as references_list shows; null = the project's defaults"},
            "blend_instruction": {"type": "boolean", "description": "Append the blend instruction (default true)"},
            "prompt_helpers": {"type": ["array", "null"], "items": {"type": "string"}, "description": "Ticked helper ids; null = the defaults"}
        }
    })
}

fn estimate_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["project_id", "draft"],
        "properties": {"project_id": project_id(), "draft": draft_schema()}
    })
}

fn submit_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["project_id", "draft", "estimate_id"],
        "properties": {
            "project_id": project_id(),
            "draft": draft_schema(),
            "estimate_id": {"type": "string", "minLength": 1, "maxLength": 200}
        }
    })
}

fn accept_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["project_id", "job_id", "candidate_id"],
        "properties": {
            "project_id": project_id(),
            "job_id": {"type": "string", "minLength": 1, "maxLength": 64},
            "candidate_id": {"type": "string", "minLength": 1, "maxLength": 64},
            "blend": {
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "feather_px": {"type": "integer", "minimum": 0, "description": "Feather width in px"},
                    "colour_match": {"type": "boolean"}
                }
            }
        }
    })
}

// ---------------------------------------------------------------- mapping

/// FR-MCP-31: `{painted: true}` without a painted mask.
fn mask_missing() -> ToolError {
    ToolError::new(
        "mask_missing",
        "the owner hasn't painted a mask in this project; pass mask shapes instead",
    )
}

/// The tool's draft → `rgn_job_estimate` / `rgn_job_submit`'s `JobDraft`. `{painted: true}`
/// reads the owner's `mask_id` from the project (FR-MCP-31) and the draft is never written
/// (FR-MCP-13). Also checks the project is the open one (FR-MCP-12) before anything else runs.
fn core_draft(cx: &ToolCx<'_>, project_id: &Value, draft: &Value) -> Result<Value, ToolError> {
    let snap = cx.project_call("project_get", project_id, json!({}))?;
    let mut out = Map::new();
    for key in [
        "region",
        "model_id",
        "controls",
        "seed",
        "references",
        "blend_instruction",
        "prompt_helpers",
    ] {
        if let Some(v) = draft.get(key) {
            out.insert(key.into(), v.clone());
        }
    }
    if let Some(p) = draft.get("prompt") {
        out.insert("final_prompt".into(), p.clone());
    }
    let mask = &draft["mask"];
    match (mask.get("painted"), mask.get("shapes")) {
        (Some(_), None) => {
            if mask.get("invert").is_some() {
                return Err(ToolError::invalid(
                    "draft.mask.invert",
                    "invert goes with shapes, not with the painted mask",
                ));
            }
            let id = &snap["draft"]["mask_id"];
            if id.is_null() {
                return Err(mask_missing());
            }
            out.insert("mask_id".into(), id.clone());
        }
        (None, Some(shapes)) => {
            let mut m = json!({ "shapes": shapes });
            if let Some(inv) = mask.get("invert") {
                m["invert"] = inv.clone();
            }
            out.insert("mask".into(), m);
        }
        _ => {
            return Err(ToolError::invalid(
                "draft.mask",
                "give exactly one of painted: true and shapes",
            ));
        }
    }
    Ok(Value::Object(out))
}

// ---------------------------------------------------------------- tools

fn region_fit(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let mut input = json!({ "inner": args["inner"] });
    for key in ["margin", "model_id"] {
        if let Some(v) = args.get(key) {
            input[key] = v.clone();
        }
    }
    let fit = cx.project_call("rgn_region_fit", &args["project_id"], input)?;
    Ok(ToolOutput::json(fit))
}

fn region_edit_estimate(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let id = &args["project_id"];
    let draft = core_draft(cx, id, &args["draft"])?;
    let est = cx.project_call("rgn_job_estimate", id, json!({ "draft": draft }))?;
    // Notices only: the estimate has already refused invalid controls (FR-RGN-33).
    let controls = cx.core.call(
        "rgn_controls_evaluate",
        json!({"model_id": draft["model_id"], "values": draft.get("controls").cloned().unwrap_or_else(|| json!({}))}),
    )?;
    Ok(ToolOutput::json(json!({
        "estimate_id": est["estimate_id"],
        "cost": est["cost"],
        "candidate_count": est["candidate_count"],
        "fit": est["fit"],
        "final_prompt": est["final_prompt"],
        "references": est["references"],
        "reference_notices": est["reference_notices"],
        "spend": {"session": est["spend"], "cap": est["cap"], "threshold": est["threshold"]},
        "needs": est["needs"],
        "over_cap": est["over_cap"],
        "controls": {"unknown": controls["unknown"], "warnings": controls["warnings"]},
    })))
}

fn region_edit_submit(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let id = &args["project_id"];
    let draft = core_draft(cx, id, &args["draft"])?;
    let estimate_id = &args["estimate_id"];
    // FR-MCP-41: the window confirms when the core's estimate needs it; no dialog otherwise.
    let confirm = cx
        .core
        .call(
            "rgn_confirm_request",
            json!({"estimate_id": estimate_id, "kind": "rgn"}),
        )
        .map_err(|e| {
            if e.code == "unknown_id" && e.field.as_deref() == Some("estimate_id") {
                // An expired or unknown estimate: estimate again (FR-RGN-13).
                ToolError::new("estimate_stale", "the estimate expired; estimate again")
            } else {
                e
            }
        })?;
    match confirm["outcome"].as_str() {
        Some("approved") => {}
        Some("declined") => {
            return Err(ToolError::new(
                "confirm_declined",
                "the owner declined the job in the window",
            ));
        }
        Some("timeout") => {
            return Err(ToolError::new(
                "confirm_timeout",
                "the owner didn't answer the confirm dialog in time",
            ));
        }
        _ => {
            return Err(ToolError::new(
                "internal",
                "rgn_confirm_request returned no outcome",
            ));
        }
    }
    let out = cx.project_call(
        "rgn_job_submit",
        id,
        json!({"draft": draft, "estimate_id": estimate_id}),
    )?;
    Ok(ToolOutput::json(json!({
        "job_id": out["job_id"],
        "confirmed_in_window": !confirm["request_id"].is_null(),
    })))
}

fn candidate_accept(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let mut input = json!({"job_id": args["job_id"], "candidate_id": args["candidate_id"]});
    if let Some(b) = args.get("blend") {
        input["blend"] = b.clone();
    }
    let out = cx.project_call("rgn_candidate_accept", &args["project_id"], input)?;
    Ok(ToolOutput::json(json!({
        "layer_id": out["layer_id"],
        "revision_id": out["revision_id"],
    })))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::adapter::tests::Stub;
    use crate::events::EventHub;
    use crate::tools::{call, find};

    #[test]
    fn fr_mcp_41_no_answer_is_confirm_timeout_and_nothing_is_submitted() {
        let stub = Stub::default();
        // Every command answers this: project_get passes, the confirm request timed out.
        *stub.reply.lock().unwrap() = Some(Ok(json!({"outcome": "timeout", "request_id": null})));
        let args = json!({
            "project_id": "01J0000000000000000000000Z",
            "estimate_id": "e",
            "draft": {
                "region": {"inner": {"x": 0, "y": 0, "w": 64, "h": 64}},
                "mask": {"shapes": [{"rect": {"x": 0, "y": 0, "w": 8, "h": 8}}]},
                "model_id": "m"
            }
        });
        let e = call(
            &stub,
            &EventHub::default(),
            find("region_edit_submit").unwrap(),
            &args,
        )
        .unwrap_err();
        assert_eq!(e.code, "confirm_timeout");
        let calls: Vec<String> = stub
            .calls
            .lock()
            .unwrap()
            .iter()
            .map(|c| c.0.clone())
            .collect();
        assert_eq!(calls, ["project_get", "rgn_confirm_request"]);
    }
}
