//! The curated tool table (Appendix A, OQ-MCP-06). **Append-only, one module per build slice**:
//! slice 1 is [`read`]; slices 3, 4 and 6 and the presets add their own modules and one line each
//! to [`all`] and [`SOURCES`]. A tool maps its input, runs core commands through the [`Adapter`] in a fixed
//! order and shapes the output (FR-MCP-01); rules that decide outcomes stay in the core.

pub mod generate;
pub mod jobs;
pub mod library;
pub mod presets;
pub mod read;
pub mod region;

use std::time::Instant;

use serde_json::{Value, json};

use crate::adapter::{Adapter, CoreApi, ToolError};
use crate::events::EventHub;
use crate::schema;

/// One image content in a tool result (only `image_view` returns one, FR-MCP-14, 30).
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub data_b64: String,
    pub mime_type: &'static str,
}

/// A tool's result: compact JSON (an object), and at most one image.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolOutput {
    pub structured: Value,
    pub image: Option<Image>,
}

impl ToolOutput {
    pub fn json(structured: Value) -> Self {
        ToolOutput {
            structured,
            image: None,
        }
    }
}

/// What a tool's `run` gets.
pub struct ToolCx<'a> {
    pub core: Adapter<'a>,
    /// Core events, for tools that wait on them (`job_wait`, `export_run`; OQ-MCP-23).
    pub events: &'a EventHub,
}

pub type RunFn = fn(&ToolCx<'_>, &Value) -> Result<ToolOutput, ToolError>;

/// A row of the tool table.
pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    /// Hand-written JSON Schema of the arguments (OQ-MCP-07 A).
    pub schema: fn() -> Value,
    /// The core commands it may run (FR-MCP-10 checks them against [`crate::classify`]).
    pub commands: &'static [&'static str],
    pub run: RunFn,
}

/// Every tool, in table order.
pub fn all() -> impl Iterator<Item = &'static Tool> {
    [
        read::TOOLS,
        library::TOOLS,
        region::TOOLS,
        generate::TOOLS,
        jobs::TOOLS,
        presets::TOOLS,
    ]
    .into_iter()
    .flatten()
}

pub fn find(name: &str) -> Option<&'static Tool> {
    all().find(|t| t.name == name)
}

/// The tool modules' sources, for the test that only the adapter adds the origin field (FR-MCP-17).
pub const SOURCES: &[(&str, &str)] = &[
    ("tools/mod.rs", include_str!("mod.rs")),
    ("tools/read.rs", include_str!("read.rs")),
    ("tools/library.rs", include_str!("library.rs")),
    ("tools/region.rs", include_str!("region.rs")),
    ("tools/generate.rs", include_str!("generate.rs")),
    ("tools/jobs.rs", include_str!("jobs.rs")),
    ("tools/presets.rs", include_str!("presets.rs")),
];

/// `tools/list` entries.
pub fn list() -> Value {
    Value::Array(
        all()
            .map(|t| json!({"name": t.name, "description": t.description, "inputSchema": (t.schema)()}))
            .collect(),
    )
}

/// Runs a tool: the schema check, then the tool (FR-MCP-11). Emits `mcp:activity{tool, ok, at}`
/// and logs tool, outcome and duration (FR-MCP-15); never arguments or the token.
pub fn call(
    core: &dyn CoreApi,
    events: &EventHub,
    tool: &Tool,
    args: &Value,
) -> Result<ToolOutput, ToolError> {
    let t0 = Instant::now();
    let result = schema::check(&(tool.schema)(), args).and_then(|()| {
        let cx = ToolCx {
            core: Adapter::new(core),
            events,
        };
        (tool.run)(&cx, args)
    });
    let result = result
        .map(|mut out| {
            os_paths(&mut out.structured, std::path::MAIN_SEPARATOR);
            out
        })
        .map_err(|mut e| {
            os_paths(&mut e.detail, std::path::MAIN_SEPARATOR);
            e
        });
    let ok = result.is_ok();
    let code = result.as_ref().err().map(|e| e.code.as_str());
    tracing::info!(
        tool = tool.name,
        ok,
        code,
        ms = t0.elapsed().as_millis() as u64,
        "MCP tool call"
    );
    core.emit(
        "mcp:activity",
        json!({"tool": tool.name, "ok": ok, "at": core.now()}),
    );
    result
}

/// FR-MCP-14: absolute paths in a result use the OS's separator throughout. The core joins its
/// project-relative `/` paths onto native folders (`…\results/001 crypt/02.png`); this evens out
/// every absolute path under a `path`, `paths`, `*_path` or `*_dir` key, at any depth.
fn os_paths(v: &mut Value, sep: char) {
    match v {
        Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                if k == "paths" || k.ends_with("path") || k.ends_with("_dir") {
                    even_paths(x, sep);
                } else {
                    os_paths(x, sep);
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| os_paths(x, sep)),
        _ => {}
    }
}

fn even_paths(v: &mut Value, sep: char) {
    match v {
        Value::String(s) if sep == '\\' && is_windows_absolute(s) => *s = s.replace('/', "\\"),
        Value::Array(a) => a.iter_mut().for_each(|x| even_paths(x, sep)),
        Value::Object(_) => os_paths(v, sep),
        _ => {}
    }
}

/// `C:\…`, `C:/…` or a UNC path: never prompt text or a project-relative path.
fn is_windows_absolute(s: &str) -> bool {
    let b = s.as_bytes();
    let drive = b.len() >= 3
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && (b[2] == b'\\' || b[2] == b'/');
    drive || s.starts_with("\\\\")
}

/// FR-MCP-12: the one code for "that project isn't the one open in the window", with the open
/// project's id and name (or `null`).
pub fn project_not_open(open: Option<(&Value, &Value)>) -> ToolError {
    let detail = match open {
        Some((id, name)) => json!({"open": {"project_id": id, "name": name}}),
        None => json!({"open": null}),
    };
    let message = match open.and_then(|(_, n)| n.as_str()) {
        Some(name) => format!("that project isn't open; the window has {name:?} open"),
        None => "that project isn't open; the window has no project open".into(),
    };
    ToolError::new("project_not_open", message).with_detail(detail)
}

/// A ULID as the core reads one (26 Crockford base32 characters).
fn is_ulid(s: &str) -> bool {
    s.len() == 26
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b.is_ascii_alphabetic() && !b"ILOUilou".contains(&b)))
}

impl ToolCx<'_> {
    /// Runs a project command with the tool's `project_id` (FR-MCP-12). The core checks it under
    /// its own lock; its `no_project` and `unknown_id(project_id)` come back as `project_not_open`,
    /// naming the project that is open. An id that can't be a project id is reported the same way.
    pub fn project_call(
        &self,
        command: &str,
        project_id: &Value,
        mut input: Value,
    ) -> Result<Value, ToolError> {
        let wrong = || -> ToolError {
            match self.core.call("project_get", json!({})) {
                Ok(open) if !open.is_null() => {
                    project_not_open(Some((&open["project_id"], &open["name"])))
                }
                _ => project_not_open(None),
            }
        };
        if !project_id.as_str().is_some_and(is_ulid) {
            return Err(wrong());
        }
        if let Some(map) = input.as_object_mut() {
            map.insert("project_id".into(), project_id.clone());
        }
        self.core
            .call(command, input)
            .map_err(|e| match e.code.as_str() {
                "no_project" => project_not_open(None),
                "unknown_id" if e.field.as_deref() == Some("project_id") => wrong(),
                _ => e,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::tests::Stub;

    /// Appendix A's tool names: `tools/list` is exactly these (FR-MCP-10).
    pub const APPENDIX_A: &[&str] = &[
        "app_status",
        "projects_list",
        "project_get",
        "project_show",
        "project_create_empty",
        "project_create_from_images",
        "project_folder_list",
        "project_folder_add",
        "revisions_list",
        "iterations_list",
        "models_list",
        "model_capabilities",
        "prompt_helpers_list",
        "presets_list",
        "preset_resolve",
        "references_list",
        "generate_estimate",
        "generate_submit",
        "region_fit",
        "region_edit_estimate",
        "region_edit_submit",
        "job_wait",
        "job_cancel",
        "image_view",
        "candidate_star",
        "candidate_discard",
        "candidate_accept",
        "candidate_pick",
        "export_plan",
        "export_run",
        "export_file",
    ];

    #[test]
    fn fr_mcp_14_result_paths_use_the_os_separator_throughout() {
        let mixed = json!({
            "path": r"C:\lib\Maps\Crypt\results/001 a crypt/02.png",
            "project_dir": r"C:\lib\Maps/Crypt",
            "thumbnail_path": r"\\nas\lib\Maps/Crypt/.pforge/thumb.jpg",
            "paths": [r"C:\a/b.png"],
            "iterations": [{"dir": "results/001 a crypt", "path": r"C:\lib\results/001 a crypt"}],
            "final_prompt": "C:/not a path key",
            "name": "a/b",
        });
        let mut win = mixed.clone();
        os_paths(&mut win, '\\');
        assert_eq!(
            win,
            json!({
                "path": r"C:\lib\Maps\Crypt\results\001 a crypt\02.png",
                "project_dir": r"C:\lib\Maps\Crypt",
                "thumbnail_path": r"\\nas\lib\Maps\Crypt\.pforge\thumb.jpg",
                "paths": [r"C:\a\b.png"],
                // A project-relative `dir` stays as the core writes it.
                "iterations": [{"dir": "results/001 a crypt", "path": r"C:\lib\results\001 a crypt"}],
                "final_prompt": "C:/not a path key",
                "name": "a/b",
            })
        );
        // On `/` systems nothing is touched.
        let mut unix = json!({"path": "/lib/Maps/Crypt/results/001 a crypt/02.png"});
        let before = unix.clone();
        os_paths(&mut unix, '/');
        assert_eq!(unix, before);
    }

    #[test]
    fn fr_mcp_10_tools_list_is_exactly_appendix_a_with_descriptions_and_schemas() {
        let listed = list();
        let names: Vec<&str> = listed
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        let mut unique = names.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), names.len(), "tool names are unique");
        for t in listed.as_array().unwrap() {
            let name = t["name"].as_str().unwrap();
            assert!(
                APPENDIX_A.contains(&name),
                "{name} isn't an Appendix A tool"
            );
            assert!(
                t["description"].as_str().is_some_and(|d| d.len() > 10),
                "{name}"
            );
            assert_eq!(t["inputSchema"]["type"], "object", "{name}");
            assert_eq!(t["inputSchema"]["additionalProperties"], false, "{name}");
        }
        // FR-MCP-10: tools/list is exactly Appendix A, no more and no less.
        let mut want: Vec<&str> = APPENDIX_A.to_vec();
        want.sort_unstable();
        assert_eq!(unique, want, "tools/list is exactly Appendix A");
    }

    #[test]
    fn fr_mcp_15_each_call_emits_activity_with_tool_ok_and_time() {
        let stub = Stub::default();
        let hub = EventHub::default();
        let tool = find("projects_list").unwrap();
        call(&stub, &hub, tool, &json!({"section": "maps"})).unwrap_err();
        // The stub answers `{}` where a list is expected: the tool fails, and says so.
        *stub.reply.lock().unwrap() = Some(Ok(json!([])));
        call(&stub, &hub, tool, &json!({"section": "maps"})).unwrap();
        call(&stub, &hub, tool, &json!({"section": "dungeons"})).unwrap_err();
        let events = stub.events.lock().unwrap();
        let oks: Vec<_> = events
            .iter()
            .map(|(n, p)| (n.as_str(), p["ok"].clone()))
            .collect();
        assert_eq!(
            oks,
            vec![
                ("mcp:activity", json!(false)),
                ("mcp:activity", json!(true)),
                ("mcp:activity", json!(false))
            ]
        );
        assert_eq!(
            events[1].1,
            json!({"tool": "projects_list", "ok": true, "at": "2027-01-15T08:00:00Z"})
        );
        assert_eq!(
            stub.calls.lock().unwrap().len(),
            2,
            "a schema failure runs no command"
        );
    }

    #[test]
    fn fr_mcp_11_core_errors_are_tool_errors() {
        let stub = Stub::default();
        *stub.reply.lock().unwrap() = Some(Err(pf_core::CoreError::new(
            pf_core::error::ErrorCode::LibraryUnavailable,
            "the library is offline",
        )));
        let e = call(
            &stub,
            &EventHub::default(),
            find("projects_list").unwrap(),
            &json!({"section": "maps"}),
        )
        .unwrap_err();
        assert_eq!(
            (e.code.as_str(), e.message.as_str()),
            ("library_unavailable", "the library is offline")
        );
    }
}
