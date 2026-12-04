//! The tool-registry adapter (FR-MCP-01, 11, 17): the only place pf-mcp dispatches core commands.

use pf_core::{Core, CoreError};
use serde::Serialize;
use serde_json::{Value, json};

use crate::classify;

/// What tools need from the core. [`Core`] implements it; tests use a recording stub.
pub trait CoreApi: Send + Sync {
    /// `Core::dispatch`: one command by name from JSON (FR-MCP-01).
    fn dispatch(&self, name: &str, input: Value) -> Result<Value, CoreError>;
    /// A core event (`mcp:activity`, `mcp:status`): to the window and the endpoint's sink.
    fn emit(&self, event: &str, payload: Value);
    /// The core clock's now, as the events carry it.
    fn now(&self) -> Value;
}

impl CoreApi for Core {
    fn dispatch(&self, name: &str, input: Value) -> Result<Value, CoreError> {
        Core::dispatch(self, name, input)
    }

    fn emit(&self, event: &str, payload: Value) {
        self.ctx.emit(event, payload);
    }

    fn now(&self) -> Value {
        json!(self.ctx.now())
    }
}

/// The commands whose input takes `origin` (§9 "Amended", FR-MCP-17). Core inputs refuse unknown
/// fields, so the adapter adds it to these only.
pub const ORIGIN_COMMANDS: &[&str] = &[
    "rgn_job_submit",
    "gen_job_submit",
    "gen_candidate_pick",
    "rgn_job_cancel",
];

/// A tool's failure: the core's `{code, message, field?, detail?}`, or one of pf-mcp's own codes
/// (`invalid_input` from the schema check, `project_not_open`, `app_not_running`). Always a tool
/// error result (`isError`), never a protocol error (FR-MCP-11).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ToolError {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub detail: Value,
}

impl ToolError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        ToolError {
            code: code.to_owned(),
            message: message.into(),
            field: None,
            detail: Value::Null,
        }
    }

    pub fn invalid(field: impl Into<String>, message: impl Into<String>) -> Self {
        ToolError {
            field: Some(field.into()),
            ..ToolError::new("invalid_input", message)
        }
    }

    pub fn with_detail(mut self, detail: Value) -> Self {
        self.detail = detail;
        self
    }

    /// FR-MCP-05: the bridge found no reachable app.
    pub fn app_not_running() -> Self {
        ToolError::new(
            "app_not_running",
            "Pocket Forge isn't running. Start it, turn on Agent connections and call again",
        )
    }
}

impl From<CoreError> for ToolError {
    fn from(e: CoreError) -> Self {
        let code = serde_json::to_value(e.code)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_else(|| "internal".into());
        ToolError {
            code,
            message: e.message,
            field: e.field,
            detail: e.detail,
        }
    }
}

/// Dispatches the core commands a tool runs, in the tool's order.
pub struct Adapter<'a> {
    core: &'a dyn CoreApi,
}

impl<'a> Adapter<'a> {
    pub fn new(core: &'a dyn CoreApi) -> Self {
        Adapter { core }
    }

    /// Runs one core command for a tool. Only exposed commands can run (FR-MCP-10); `origin:
    /// "agent"` is added here and nowhere else (FR-MCP-17).
    pub fn call(&self, command: &str, mut input: Value) -> Result<Value, ToolError> {
        if !classify::EXPOSED.contains(&command) {
            return Err(ToolError::new(
                "internal",
                format!("{command} isn't exposed to agents"),
            ));
        }
        if ORIGIN_COMMANDS.contains(&command)
            && let Some(map) = input.as_object_mut()
        {
            map.insert("origin".into(), json!("agent"));
        }
        self.core.dispatch(command, input).map_err(ToolError::from)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Records every dispatch and event; answers each command with `{}`.
    #[derive(Default)]
    pub struct Stub {
        pub calls: Mutex<Vec<(String, Value)>>,
        pub events: Mutex<Vec<(String, Value)>>,
        pub reply: Mutex<Option<Result<Value, CoreError>>>,
    }

    impl CoreApi for Stub {
        fn dispatch(&self, name: &str, input: Value) -> Result<Value, CoreError> {
            self.calls.lock().unwrap().push((name.to_owned(), input));
            self.reply.lock().unwrap().clone().unwrap_or(Ok(json!({})))
        }

        fn emit(&self, event: &str, payload: Value) {
            self.events
                .lock()
                .unwrap()
                .push((event.to_owned(), payload));
        }

        fn now(&self) -> Value {
            json!("2027-01-15T08:00:00Z")
        }
    }

    #[test]
    fn fr_mcp_17_every_submit_pick_and_cancel_reaches_the_core_with_origin_agent() {
        let stub = Stub::default();
        let a = Adapter::new(&stub);
        for cmd in ORIGIN_COMMANDS {
            assert!(classify::EXPOSED.contains(cmd), "{cmd} is a tool command");
            a.call(cmd, json!({"project_id": "p"})).unwrap();
        }
        a.call("project_get", json!({})).unwrap();
        let calls = stub.calls.lock().unwrap();
        for (name, input) in calls.iter() {
            let want = if ORIGIN_COMMANDS.contains(&name.as_str()) {
                json!("agent")
            } else {
                Value::Null
            };
            assert_eq!(input["origin"], want, "{name}");
        }
    }

    #[test]
    fn fr_mcp_17_origin_is_built_only_in_the_adapter() {
        // No tool module builds `origin` itself: every tool goes through `Adapter::call`.
        for (file, src) in crate::tools::SOURCES {
            assert!(!src.contains("\"origin\""), "{file} builds origin");
        }
    }

    #[test]
    fn fr_mcp_10_the_adapter_refuses_never_commands() {
        let stub = Stub::default();
        let e = Adapter::new(&stub)
            .call("provider_credentials_set", json!({}))
            .unwrap_err();
        assert_eq!(e.code, "internal");
        assert!(stub.calls.lock().unwrap().is_empty(), "nothing ran");
    }

    #[test]
    fn fr_mcp_11_core_errors_keep_their_code_field_and_detail() {
        let e = CoreError::invalid("section", "not a section").with_detail(json!({"x": 1}));
        let t = ToolError::from(e);
        assert_eq!(
            serde_json::to_value(&t).unwrap(),
            json!({"code": "invalid_input", "message": "not a section", "field": "section", "detail": {"x": 1}})
        );
    }
}
