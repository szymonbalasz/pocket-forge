//! The bridge: `pocket-forge --mcp-stdio` (FR-MCP-05, ADR 0005, OQ-MCP-09).
//!
//! MCP over stdio: one JSON-RPC message per line in, one per line out; stdout carries nothing
//! else (logs go to stderr). `initialize`, `ping` and `tools/list` are answered here from the
//! tool table compiled into the exe, so tools are listed while the app is down. Each `tools/call`
//! re-reads the endpoint file and goes to the app over loopback HTTP; with no reachable app it
//! returns `app_not_running`. The bridge never launches the app and writes nothing.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use crate::adapter::ToolError;
use crate::endpoint;
use crate::http::{self, Client};
use crate::protocol::{self, Message};

/// Longer than any tool waits in the app (a confirm or an export: 120 s, FR-MCP-16, 41).
const CALL_TIMEOUT: Duration = Duration::from_secs(300);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);

/// One stdio session.
pub struct Bridge {
    data_dir: PathBuf,
    rt: tokio::runtime::Runtime,
    /// The kept connection and the token it was made for.
    conn: Option<(Client, String)>,
}

impl Bridge {
    pub fn new(data_dir: PathBuf) -> std::io::Result<Bridge> {
        Ok(Bridge {
            data_dir,
            rt: http::runtime()?,
            conn: None,
        })
    }

    /// The reply to one input line, if it gets one.
    pub fn handle_line(&mut self, line: &str) -> Option<Value> {
        let msg: Value = match serde_json::from_str(line) {
            Ok(m) => m,
            Err(_) => {
                return Some(protocol::error(
                    &Value::Null,
                    protocol::PARSE_ERROR,
                    "parse error",
                ));
            }
        };
        match protocol::classify(&msg) {
            Message::Notification => None,
            Message::Local(reply) => Some(reply),
            Message::Call { id, tool, .. } => {
                let id = id.clone();
                let name = tool.name;
                Some(self.forward(&id, name, line))
            }
        }
    }

    fn not_running(id: &Value) -> Value {
        protocol::ok(id, protocol::tool_result(Err(ToolError::app_not_running())))
    }

    /// Sends one `tools/call` to the app named by the endpoint file. A request is never resent
    /// once its bytes went out: a connection that drops mid-call ends it `app_not_running` (§11).
    fn forward(&mut self, id: &Value, tool: &str, line: &str) -> Value {
        let Some(file) = endpoint::read(&self.data_dir) else {
            tracing::info!(tool, "no endpoint file: app not running");
            return Self::not_running(id);
        };
        let reuse = self
            .conn
            .as_ref()
            .is_some_and(|(c, t)| c.port == file.port && *t == file.token && c.is_open());
        if !reuse {
            self.conn = None;
            match self
                .rt
                .block_on(Client::connect(file.port, CONNECT_TIMEOUT))
            {
                Ok(c) => self.conn = Some((c, file.token.clone())),
                Err(e) => {
                    tracing::info!(tool, error = %e, "stale endpoint file: app not running");
                    return Self::not_running(id);
                }
            }
        }
        let Some((client, token)) = self.conn.as_mut() else {
            return Self::not_running(id);
        };
        let sent = self
            .rt
            .block_on(client.post(token, line.to_owned(), CALL_TIMEOUT));
        match sent {
            Ok((200, body)) => match serde_json::from_slice(&body) {
                Ok(v) => v,
                Err(_) => protocol::ok(
                    id,
                    protocol::tool_result(Err(ToolError::new(
                        "internal",
                        "unreadable reply from Pocket Forge",
                    ))),
                ),
            },
            Ok((status, _)) => {
                // Not ours (a reused port, a token from an older run): not running (FR-MCP-03).
                tracing::info!(tool, status, "the endpoint answered other than 200");
                self.conn = None;
                Self::not_running(id)
            }
            Err(e) => {
                tracing::info!(tool, error = %e, "the call to the app failed");
                self.conn = None;
                Self::not_running(id)
            }
        }
    }

    /// Serves `input` until it ends, writing each reply as one line.
    pub fn serve(&mut self, input: impl BufRead, mut out: impl Write) -> std::io::Result<()> {
        for line in input.lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            if let Some(reply) = self.handle_line(&line) {
                writeln!(out, "{reply}")?;
                out.flush()?;
            }
        }
        Ok(())
    }
}

/// The data dir as the app resolves it (FR-MCP-05).
pub fn data_dir() -> Result<PathBuf, String> {
    pf_core::context::data_dir_from_env()
}

/// `--mcp-stdio`: serves stdin/stdout. Returns the process exit code.
pub fn main() -> i32 {
    let dir = match data_dir() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("pocket-forge --mcp-stdio: {e}");
            return 1;
        }
    };
    run(&dir)
}

fn run(dir: &Path) -> i32 {
    tracing::info!(data_dir = %dir.display(), "MCP bridge");
    let mut bridge = match Bridge::new(dir.to_path_buf()) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("pocket-forge --mcp-stdio: {e}");
            return 1;
        }
    };
    let stdin = std::io::stdin();
    match bridge.serve(stdin.lock(), std::io::stdout().lock()) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("pocket-forge --mcp-stdio: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fr_mcp_05_the_data_dir_follows_pf_data_dir_like_the_app() {
        // The same rule `Context::from_env` uses (one function for both).
        assert_eq!(data_dir(), pf_core::context::data_dir_from_env());
    }

    #[test]
    fn fr_mcp_05_with_no_app_tools_are_listed_and_calls_say_it_isnt_running() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = Bridge::new(dir.path().to_path_buf()).unwrap();
        let input = [
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "app_status", "arguments": {}}}),
        ]
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n");
        let mut out = Vec::new();
        b.serve(input.as_bytes(), &mut out).unwrap();
        let replies: Vec<Value> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(replies.len(), 3, "the notification gets no reply");
        assert!(
            replies[1]["result"]["tools"]
                .as_array()
                .is_some_and(|t| !t.is_empty())
        );
        let call = &replies[2]["result"];
        assert_eq!(call["isError"], true);
        let err: Value =
            serde_json::from_str(call["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(err["code"], "app_not_running");
        assert!(err["message"].as_str().unwrap().contains("isn't running"));
        assert!(
            !dir.path().join(endpoint::FILE).exists(),
            "the bridge writes nothing"
        );
    }

    #[test]
    fn fr_mcp_05_a_stale_endpoint_file_reads_as_not_running() {
        let dir = tempfile::tempdir().unwrap();
        // A port nobody listens on any more.
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let f = endpoint::EndpointFile {
            port,
            token: "0".repeat(64),
            pid: 1,
            app_version: "0".into(),
        };
        std::fs::write(
            endpoint::path(dir.path()),
            serde_json::to_string(&f).unwrap(),
        )
        .unwrap();
        let mut b = Bridge::new(dir.path().to_path_buf()).unwrap();
        let reply = b
            .handle_line(&json!({"jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": {"name": "app_status"}}).to_string())
            .unwrap();
        assert_eq!(reply["id"], 9);
        let err: Value =
            serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(err["code"], "app_not_running");
    }

    #[test]
    fn a_bad_line_is_a_parse_error() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = Bridge::new(dir.path().to_path_buf()).unwrap();
        assert_eq!(
            b.handle_line("{nope").unwrap()["error"]["code"],
            protocol::PARSE_ERROR
        );
    }
}
