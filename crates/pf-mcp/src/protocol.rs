//! Hand-written MCP over JSON-RPC 2.0 (#67): `initialize`, `ping`, `tools/list`, `tools/call`.
//! Tools only (§4: no resources, prompts or sampling). Both the bridge and the in-app listener use
//! it; the bridge answers everything but `tools/call` itself (FR-MCP-05).

use serde_json::{Value, json};

use crate::adapter::ToolError;
use crate::tools::{self, ToolOutput};

/// Protocol versions we speak, newest first; an unknown request gets the newest.
pub const PROTOCOLS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;

pub fn ok(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

pub fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

const INSTRUCTIONS: &str = "Pocket Forge is the owner's desktop asset studio. Tools act on the \
    project open in its window, and the owner watches and can step in. Start with app_status.";

/// What a message is, once parsed.
pub enum Message<'a> {
    /// A notification (no `id`): never answered.
    Notification,
    /// Answered without the app: `initialize`, `ping`, `tools/list`, protocol errors.
    Local(Value),
    /// `tools/call`: the tool and its arguments.
    Call {
        id: &'a Value,
        tool: &'static tools::Tool,
        args: Value,
    },
}

/// Sorts one JSON-RPC message.
pub fn classify(msg: &Value) -> Message<'_> {
    let Some(obj) = msg.as_object() else {
        return Message::Local(error(
            &Value::Null,
            INVALID_REQUEST,
            "expected a JSON-RPC object",
        ));
    };
    let Some(id) = obj.get("id") else {
        return Message::Notification;
    };
    let method = obj.get("method").and_then(Value::as_str).unwrap_or("");
    Message::Local(match method {
        "initialize" => {
            let asked = msg
                .pointer("/params/protocolVersion")
                .and_then(Value::as_str);
            let version = asked
                .filter(|v| PROTOCOLS.contains(v))
                .unwrap_or(PROTOCOLS[0]);
            ok(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {"name": "pocket-forge", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": INSTRUCTIONS,
                }),
            )
        }
        "ping" => ok(id, json!({})),
        "tools/list" => ok(id, json!({"tools": tools::list()})),
        "tools/call" => {
            let name = msg
                .pointer("/params/name")
                .and_then(Value::as_str)
                .unwrap_or("");
            let Some(tool) = tools::find(name) else {
                return Message::Local(error(id, INVALID_PARAMS, &format!("unknown tool: {name}")));
            };
            let args = msg
                .pointer("/params/arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            return Message::Call { id, tool, args };
        }
        other => error(id, METHOD_NOT_FOUND, &format!("method not found: {other}")),
    })
}

/// A `tools/call` result: compact JSON as text plus `structuredContent`, and the image if any.
/// A failure is a tool error result (`isError`), never a protocol error (FR-MCP-11).
pub fn tool_result(result: Result<ToolOutput, ToolError>) -> Value {
    match result {
        Ok(out) => {
            let mut content = vec![json!({"type": "text", "text": out.structured.to_string()})];
            if let Some(img) = out.image {
                content.push(
                    json!({"type": "image", "data": img.data_b64, "mimeType": img.mime_type}),
                );
            }
            json!({"content": content, "structuredContent": out.structured, "isError": false})
        }
        Err(e) => {
            let text = serde_json::to_string(&e).unwrap_or_else(|_| e.message.clone());
            json!({"content": [{"type": "text", "text": text}], "isError": true})
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(msg: Value) -> Value {
        match classify(&msg) {
            Message::Local(v) => v,
            _ => panic!("not local: {msg}"),
        }
    }

    #[test]
    fn fr_mcp_05_initialize_ping_and_tools_list_need_no_app() {
        let init = local(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t"}}}));
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        assert!(init["result"]["capabilities"]["tools"].is_object());
        let newer = local(
            json!({"jsonrpc": "2.0", "id": 2, "method": "initialize", "params": {"protocolVersion": "2099-01-01"}}),
        );
        assert_eq!(newer["result"]["protocolVersion"], PROTOCOLS[0]);
        assert_eq!(
            local(json!({"jsonrpc": "2.0", "id": "p", "method": "ping"}))["result"],
            json!({})
        );
        let list = local(json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"}));
        assert!(
            list["result"]["tools"]
                .as_array()
                .is_some_and(|t| !t.is_empty())
        );
        assert!(matches!(
            classify(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"})),
            Message::Notification
        ));
    }

    #[test]
    fn fr_mcp_11_unknown_tools_and_methods_are_protocol_errors_but_tool_failures_are_results() {
        let e = local(
            json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "project_delete"}}),
        );
        assert_eq!(e["error"]["code"], INVALID_PARAMS);
        let e = local(json!({"jsonrpc": "2.0", "id": 5, "method": "resources/list"}));
        assert_eq!(e["error"]["code"], METHOD_NOT_FOUND);
        let r = tool_result(Err(ToolError::invalid("section", "must be one of …")));
        assert_eq!(r["isError"], true);
        let body: Value = serde_json::from_str(r["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(body["code"], "invalid_input");
        assert_eq!(body["field"], "section");
        let r = tool_result(Ok(ToolOutput::json(json!({"a": 1}))));
        assert_eq!(
            (r["isError"].clone(), r["structuredContent"].clone()),
            (json!(false), json!({"a": 1}))
        );
    }
}
