//! The presets' tools (token-item-presets FR-PRE-25, Appendix A): `presets_list` and
//! `preset_resolve`. Both only read. The agent puts the values into its own estimate, submit and
//! export inputs; the owner's draft, export settings and presets stay as they are (FR-MCP-13).

use serde_json::{Value, json};

use super::generate::{model_prop, project_prop};
use super::jobs::object;
use super::{Tool, ToolCx, ToolOutput};
use crate::adapter::ToolError;

pub static TOOLS: &[Tool] = &[
    Tool {
        name: "presets_list",
        description: "The owner's presets for tokens or items (read only; maps have none), the \
            built-in ones first: id, name, and in `values` what each one holds. A preset is a \
            named set of prompt helpers, shape, background, reference packs, sometimes a model, \
            and export settings. `last` is what the owner chose for their last new project of \
            this kind: a preset id, `none` (no preset), or null when there is no such choice; \
            the window then starts with the first preset listed. Start there unless you were \
            asked for something else. `values` here is only for choosing: get the values to send \
            from preset_resolve.",
        schema: list_schema,
        commands: &["pre_list"],
        run: presets_list,
    },
    Tool {
        name: "preset_resolve",
        description: "A preset's values for one model and the open project, ready for your own \
            inputs. Changes nothing: not the owner's draft, export settings or presets. Copy \
            each value as it is. Into the `draft` of generate_estimate and generate_submit: \
            `model_id` (the preset's own model when it holds one, so it can differ from yours), \
            `values.prompt_helpers`, `values.size` and `values.controls` (only the background; \
            add your other controls to it); `values.packs` goes into `draft.references.packs`. \
            Into the `settings` of export_plan and export_run: every field of `values.export`, \
            plus `grid`, which is required there and never part of a preset. `{\"mode\": \"px\"}` \
            is enough in two cases. One: `values.export` has no target_px_per_square (items, and \
            tokens at full resolution), so no source px per square is needed. Two: a creature \
            size gives the source: the `creature_size` in `values.export`, or, when that is left \
            out, the project's own. Otherwise there is a target and only a grid, and the \
            project's saved grid can't be read here: send your own `grid` with its numbers. A \
            value that is absent \
            is one the preset leaves to you. `notices` say what came out differently than the \
            preset asks (code, message, name): a missing helper, pack or model, another ratio, \
            no transparent background. Tell the user about them.",
        schema: resolve_schema,
        commands: &["pre_resolve"],
        run: preset_resolve,
    },
];

fn list_schema() -> Value {
    object(
        json!({"kind": {"type": "string", "enum": ["token", "item"], "description": "The asset kind: token (section tokens) or item (section items)"}}),
        &["kind"],
    )
}

fn resolve_schema() -> Value {
    object(
        json!({
            "project_id": project_prop(),
            "preset_id": {"type": "string", "minLength": 1, "maxLength": 100, "description": "A preset id from presets_list, of the open project's kind"},
            "model_id": model_prop(),
        }),
        &["project_id", "preset_id", "model_id"],
    )
}

fn presets_list(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let kind = args["kind"].as_str().unwrap_or_default();
    let list = cx.core.call("pre_list", json!({"kind": kind}))?;
    Ok(ToolOutput::json(
        json!({"presets": list["presets"], "last": list["last"][kind]}),
    ))
}

fn preset_resolve(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let out = cx.project_call(
        "pre_resolve",
        &args["project_id"],
        json!({"preset_id": args["preset_id"], "model_id": args["model_id"]}),
    )?;
    Ok(ToolOutput::json(out))
}
