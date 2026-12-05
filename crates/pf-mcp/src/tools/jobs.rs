//! Slice 3's job and candidate tools that New image and region edits share (Appendix A):
//! `job_wait` (FR-MCP-16), `job_cancel` (FR-MCP-28), `image_view` (FR-MCP-30), `candidate_star`
//! and `candidate_discard`. Slice 4 uses them as they are.

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use super::{Image, Tool, ToolCx, ToolOutput};
use crate::adapter::ToolError;

pub static TOOLS: &[Tool] = &[
    Tool {
        name: "job_wait",
        description: "Waits until a job of the open project changes state, or until timeout_s \
            (0–60, default 30) passes, then returns its iteration row: state, progress, cost, \
            and its candidates with ids, sizes, absolute paths and statuses. `changed` says \
            whether the state moved. A job already fetched or finished returns at once. Call it \
            again while the state is still requested, submitted, queued or running.",
        schema: job_wait_schema,
        commands: &["rgn_iterations_list", "project_get"],
        run: job_wait,
    },
    Tool {
        name: "job_cancel",
        description: "Cancels a job this agent submitted (only those: any other job returns \
            not_agent_job and runs on). The result is canceled, or not_cancellable when the \
            provider has already finished it.",
        schema: job_schema,
        commands: &["rgn_job_cancel"],
        run: job_cancel,
    },
    Tool {
        name: "image_view",
        description: "Shows you an image of the open project as one JPEG (long side ≤ max_px, \
            256–2048, default 1024; alpha over mid-grey) plus its source width, height, scale \
            and absolute path. source.kind: `working` (the flattened working image), \
            `candidate` (job_id, candidate_id; blended: true bakes a region edit's candidate \
            into its region), `region` (rect {x, y, w, h} of the working image, source px) or \
            `file` (folder: references, structure, working or exports; name).",
        schema: image_view_schema,
        commands: &["mcp_image_get"],
        run: image_view,
    },
    Tool {
        name: "candidate_star",
        description: "Stars a candidate of a job (starred: false unstars it). Starred \
            candidates survive Discard the rest in the window.",
        schema: star_schema,
        commands: &["rgn_candidate_star"],
        run: candidate_star,
    },
    Tool {
        name: "candidate_discard",
        description: "Discards a candidate of a job: its file goes to the project's trash \
            (the owner can restore it).",
        schema: candidate_schema,
        commands: &["rgn_candidate_discard"],
        run: candidate_discard,
    },
];

// ---------------------------------------------------------------- schemas

/// A project, job or candidate id.
pub(crate) fn id_schema(what: &str) -> Value {
    json!({"type": "string", "minLength": 1, "maxLength": 64, "description": what})
}

/// An object schema with these properties, `required` and no other fields.
pub(crate) fn object(props: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": required,
        "properties": props,
    })
}

fn job_props() -> Map<String, Value> {
    let mut m = Map::new();
    m.insert(
        "project_id".into(),
        id_schema("The open project's id (see app_status)"),
    );
    m.insert("job_id".into(), id_schema("The job's id"));
    m
}

fn job_schema() -> Value {
    object(Value::Object(job_props()), &["project_id", "job_id"])
}

fn job_wait_schema() -> Value {
    let mut p = job_props();
    p.insert(
        "timeout_s".into(),
        json!({"type": "integer", "minimum": 0, "maximum": 60, "description": "Longest wait in seconds (default 30)"}),
    );
    object(Value::Object(p), &["project_id", "job_id"])
}

fn candidate_props() -> Map<String, Value> {
    let mut p = job_props();
    p.insert("candidate_id".into(), id_schema("The candidate's id"));
    p
}

pub(crate) fn candidate_schema() -> Value {
    object(
        Value::Object(candidate_props()),
        &["project_id", "job_id", "candidate_id"],
    )
}

fn star_schema() -> Value {
    let mut p = candidate_props();
    p.insert(
        "starred".into(),
        json!({"type": "boolean", "description": "false unstars (default true)"}),
    );
    object(Value::Object(p), &["project_id", "job_id", "candidate_id"])
}

fn image_view_schema() -> Value {
    let rect = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["x", "y", "w", "h"],
        "properties": {
            "x": {"type": "integer", "minimum": 0},
            "y": {"type": "integer", "minimum": 0},
            "w": {"type": "integer", "minimum": 1},
            "h": {"type": "integer", "minimum": 1}
        }
    });
    object(
        json!({
            "project_id": id_schema("The open project's id (see app_status)"),
            "source": {
                "type": "object",
                "additionalProperties": false,
                "required": ["kind"],
                "description": "What to look at; the fields each kind needs are listed in the tool description",
                "properties": {
                    "kind": {"type": "string", "enum": ["working", "candidate", "region", "file"]},
                    "job_id": id_schema("candidate: the job"),
                    "candidate_id": id_schema("candidate: the candidate"),
                    "blended": {"type": "boolean", "description": "candidate of a region edit: baked into its region"},
                    "rect": rect,
                    "folder": {"type": "string", "enum": ["references", "structure", "working", "exports"]},
                    "name": {"type": "string", "minLength": 1, "maxLength": 255}
                }
            },
            "max_px": {"type": "integer", "minimum": 256, "maximum": 2048, "description": "Long side of the JPEG (default 1024)"}
        }),
        &["project_id", "source"],
    )
}

// ---------------------------------------------------------------- the iteration row

/// Job states after which nothing changes by itself (`fetched` waits for the owner or a pick).
const SETTLED: &[&str] = &["fetched", "closed", "failed", "canceled", "lost"];

/// Iteration-row fields only the window's tracker uses.
const TRACKER_ONLY: &[&str] = &["dir", "discardable", "reference_files", "handle_kept"];

/// A job's iteration row (FR-MCP-16): `rgn_iterations_list`'s row, without the tracker-only
/// fields, plus the job's candidates from the project snapshot with absolute paths.
/// `not_found(job_id)` when the project lists no such job.
pub(crate) fn job_row(
    cx: &ToolCx<'_>,
    project_id: &Value,
    job_id: &Value,
) -> Result<Value, ToolError> {
    let rows = cx.project_call("rgn_iterations_list", project_id, json!({}))?;
    let mut row = rows
        .as_array()
        .into_iter()
        .flatten()
        .find(|r| r["job_id"] == *job_id)
        .cloned()
        .ok_or_else(|| ToolError {
            field: Some("job_id".into()),
            ..ToolError::new("not_found", "no such job in that project")
        })?;
    let snap = cx.project_call("project_get", project_id, json!({}))?;
    let dir = snap["project_dir"].as_str().map(Path::new);
    let candidates: Vec<Value> = snap["candidates"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["job_id"] == *job_id)
        .map(|c| {
            let path = match (dir, c["file"].as_str()) {
                (Some(d), Some(f)) => json!(d.join(f)),
                _ => Value::Null,
            };
            json!({
                "candidate_id": c["id"],
                "index": c["index"],
                "width": c["width"],
                "height": c["height"],
                "format": c["format"],
                "status": c["status"],
                "starred": c["starred"],
                "in_trash": !c["trash_id"].is_null(),
                "path": path,
            })
        })
        .collect();
    if let Some(m) = row.as_object_mut() {
        for k in TRACKER_ONLY {
            m.remove(*k);
        }
        m.insert("candidates".into(), Value::Array(candidates));
    }
    Ok(row)
}

fn with(mut row: Value, changed: bool, progress: &Value) -> Value {
    if let Some(m) = row.as_object_mut() {
        m.insert("changed".into(), json!(changed));
        m.insert("progress".into(), progress.clone());
    }
    row
}

/// How often a waiting `job_wait` re-reads the row: it notices a project switch (§11) and any
/// change it has no event for.
const REREAD: Duration = Duration::from_secs(1);

fn job_wait(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let (project_id, job_id) = (&args["project_id"], &args["job_id"]);
    let timeout = Duration::from_secs(args["timeout_s"].as_u64().unwrap_or(30));
    // The event cursor first, then the row: no state change falls between them.
    let after = cx.events.seq();
    let first = job_row(cx, project_id, job_id)?;
    let state0 = first["state"].clone();
    let mut progress = Value::Null;
    if state0.as_str().is_some_and(|s| SETTLED.contains(&s)) || timeout.is_zero() {
        return Ok(ToolOutput::json(with(first, false, &progress)));
    }
    let until = Instant::now() + timeout;
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        // Waits on the endpoint's event sink, never the core lock (FR-MCP-18).
        let moved = cx.events.wait_for(after, left.min(REREAD), |name, p| {
            if name != pf_core::region_edit::runner::EVENT_JOB_STATE || p["job_id"] != *job_id {
                return None;
            }
            progress = p["progress"].clone();
            (p["state"] != state0).then_some(())
        });
        let row = job_row(cx, project_id, job_id)?;
        if moved.is_some() || row["state"] != state0 {
            return Ok(ToolOutput::json(with(row, true, &progress)));
        }
    }
    let row = job_row(cx, project_id, job_id)?;
    let changed = row["state"] != state0;
    Ok(ToolOutput::json(with(row, changed, &progress)))
}

// ---------------------------------------------------------------- cancel

fn job_cancel(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let out = cx.project_call(
        "rgn_job_cancel",
        &args["project_id"],
        json!({"job_id": args["job_id"]}),
    )?;
    Ok(ToolOutput::json(
        json!({"job_id": args["job_id"], "result": out["result"]}),
    ))
}

// ---------------------------------------------------------------- image_view

/// The flat tool `source` as the core's `ImageSource`; a field its kind needs → `invalid_input`.
fn core_source(s: &Value) -> Result<Value, ToolError> {
    let need = |k: &str| -> Result<Value, ToolError> {
        match &s[k] {
            Value::Null => Err(ToolError::invalid(
                format!("source.{k}"),
                format!("is required for source.kind {}", s["kind"]),
            )),
            v => Ok(v.clone()),
        }
    };
    Ok(match s["kind"].as_str() {
        Some("working") => json!("working"),
        Some("candidate") => json!({"candidate": {
            "job_id": need("job_id")?,
            "candidate_id": need("candidate_id")?,
            "blended": s["blended"].as_bool().unwrap_or(false),
        }}),
        Some("region") => json!({"region": {"rect": need("rect")?}}),
        Some("file") => json!({"file": {"folder": need("folder")?, "name": need("name")?}}),
        _ => return Err(ToolError::invalid("source.kind", "is not a source kind")),
    })
}

fn image_view(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let mut input = json!({"source": core_source(&args["source"])?});
    if let Some(px) = args.get("max_px") {
        input["max_px"] = px.clone();
    }
    let out = cx.project_call("mcp_image_get", &args["project_id"], input)?;
    let data = out["jpeg_b64"]
        .as_str()
        .ok_or_else(|| ToolError::new("internal", "mcp_image_get returned no image"))?;
    Ok(ToolOutput {
        image: Some(Image {
            data_b64: data.to_owned(),
            mime_type: "image/jpeg",
        }),
        // FR-MCP-14: the bytes travel only as the image content.
        structured: json!({
            "width": out["width"],
            "height": out["height"],
            "scale": out["scale"],
            "path": out["path"],
            "jpeg_bytes": decoded_len(data),
        }),
    })
}

/// The byte length of padded standard base64 (the core's `b64::encode`): the JPEG's real size.
fn decoded_len(b64: &str) -> usize {
    let pad = b64.bytes().rev().take_while(|b| *b == b'=').count();
    (b64.len() / 4 * 3).saturating_sub(pad)
}

// ---------------------------------------------------------------- star, discard

fn candidate_star(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    let starred = args["starred"].as_bool().unwrap_or(true);
    cx.project_call(
        "rgn_candidate_star",
        &args["project_id"],
        json!({"job_id": args["job_id"], "candidate_id": args["candidate_id"], "starred": starred}),
    )?;
    Ok(ToolOutput::json(json!({
        "job_id": args["job_id"],
        "candidate_id": args["candidate_id"],
        "starred": starred,
    })))
}

fn candidate_discard(cx: &ToolCx<'_>, args: &Value) -> Result<ToolOutput, ToolError> {
    cx.project_call(
        "rgn_candidate_discard",
        &args["project_id"],
        json!({"job_id": args["job_id"], "candidate_id": args["candidate_id"]}),
    )?;
    Ok(ToolOutput::json(json!({
        "job_id": args["job_id"],
        "candidate_id": args["candidate_id"],
        "status": "discarded",
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fr_mcp_30_image_view_sources_map_onto_the_core_shape() {
        assert_eq!(
            core_source(&json!({"kind": "working"})).unwrap(),
            json!("working")
        );
        assert_eq!(
            core_source(&json!({"kind": "candidate", "job_id": "j", "candidate_id": "c"})).unwrap(),
            json!({"candidate": {"job_id": "j", "candidate_id": "c", "blended": false}})
        );
        assert_eq!(
            core_source(&json!({"kind": "region", "rect": {"x": 0, "y": 0, "w": 8, "h": 8}}))
                .unwrap(),
            json!({"region": {"rect": {"x": 0, "y": 0, "w": 8, "h": 8}}})
        );
        assert_eq!(
            core_source(&json!({"kind": "file", "folder": "references", "name": "a.png"})).unwrap(),
            json!({"file": {"folder": "references", "name": "a.png"}})
        );
        let e = core_source(&json!({"kind": "candidate", "job_id": "j"})).unwrap_err();
        assert_eq!(
            (e.code.as_str(), e.field.as_deref()),
            ("invalid_input", Some("source.candidate_id"))
        );
    }
}
