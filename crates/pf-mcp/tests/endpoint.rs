//! The listener and the bridge on a real `Core` (deterministic context, fake provider), as the
//! test plan's integration row asks (mcp-endpoint §13).
#![allow(clippy::unwrap_used)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use pf_core::Core;
use pf_core::context::{Context, RecordedEvents};
use pf_core::time::Timestamp;
use pf_mcp::bridge::Bridge;
use pf_mcp::endpoint::{self, EndpointFile};
use pf_mcp::{EventHub, Server, Tee};
use serde_json::{Value, json};

struct App {
    core: Arc<Core>,
    hub: Arc<EventHub>,
    events: Arc<RecordedEvents>,
    server: Arc<Server>,
}

fn app_on(dir: &Path) -> App {
    let mut ctx = Context::deterministic(dir.join("data"), Timestamp(1_800_000_000_000));
    ctx.library_override = Some(dir.join("lib"));
    let events = Arc::new(RecordedEvents::default());
    let hub = Arc::new(EventHub::default());
    ctx.events = Arc::new(Tee(vec![events.clone(), hub.clone()]));
    let core = Arc::new(Core::new(ctx).unwrap());
    let server = Server::new(core.clone(), hub.clone());
    server.install();
    // Off by default (FR-MCP-02): the Settings toggle turns it on.
    core.dispatch("mcp_settings_set", json!({"enabled": true}))
        .unwrap();
    App {
        core,
        hub,
        events,
        server,
    }
}

fn app() -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    let a = app_on(dir.path());
    (dir, a)
}

fn file(a: &App) -> EndpointFile {
    endpoint::read(&a.core.ctx.data_dir).expect("endpoint file")
}

/// A raw HTTP/1.1 request, so tests control every header. Returns (status, body).
fn raw(port: u16, head: &str, body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    write!(
        s,
        "{head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let status = out
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let body = out
        .split_once("\r\n\r\n")
        .map(|(_, b)| b.to_owned())
        .unwrap_or_default();
    (status, body)
}

fn post(port: u16, extra: &str, body: &Value) -> (u16, String) {
    raw(
        port,
        &format!("POST /mcp HTTP/1.1\r\nContent-Type: application/json{extra}"),
        &body.to_string(),
    )
}

fn call_msg(tool: &str, args: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": args}})
}

fn activity(a: &App) -> usize {
    a.events
        .names()
        .iter()
        .filter(|n| *n == "mcp:activity")
        .count()
}

#[test]
fn fr_mcp_01_03_tools_list_and_app_status_run_on_the_windows_core() {
    let (_d, a) = app();
    let f = file(&a);
    assert_eq!(f.pid, std::process::id());
    assert_eq!(f.app_version, env!("CARGO_PKG_VERSION"));
    assert_eq!(Some(f.port), a.server.port());
    let auth = format!(
        "\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}",
        f.port, f.token
    );

    let (status, body) = post(
        f.port,
        &auth,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
    );
    assert_eq!(status, 200);
    let list: Value = serde_json::from_str(&body).unwrap();
    assert!(
        list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "app_status")
    );

    let (status, body) = post(f.port, &auth, &call_msg("app_status", json!({})));
    assert_eq!(status, 200);
    let reply: Value = serde_json::from_str(&body).unwrap();
    let out = &reply["result"]["structuredContent"];
    assert_eq!(reply["result"]["isError"], false, "{body}");
    assert_eq!(out["provider"]["mode"], "fake");
    assert_eq!(out["project"], Value::Null);
    assert_eq!(out["spend"]["session"], json!(0.0));
    assert!(
        !body.contains(&f.token),
        "FR-MCP-04: the token is never in a result"
    );
    assert_eq!(activity(&a), 1, "FR-MCP-15");
    a.server.stop();
}

#[test]
fn fr_mcp_04_a_missing_or_wrong_token_runs_nothing_and_closes() {
    let (_d, a) = app();
    let f = file(&a);
    let host = format!("\r\nHost: 127.0.0.1:{}", f.port);
    let msg = call_msg("app_status", json!({}));
    assert_eq!(post(f.port, &host, &msg).0, 401);
    let wrong = format!("{host}\r\nAuthorization: Bearer {}", "a".repeat(64));
    assert_eq!(post(f.port, &wrong, &msg).0, 401);
    assert_eq!(activity(&a), 0, "nothing ran");
    assert_eq!(a.core.mcp.status().connections, 0, "not counted");

    // The connection closes after the 401, even though the client asked to keep it.
    let mut s = TcpStream::connect(("127.0.0.1", f.port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(
        s,
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Length: 2\r\n\r\n{{}}",
        f.port
    )
    .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    assert!(out.starts_with("HTTP/1.1 401"), "{out}");
    a.server.stop();
}

#[test]
fn fr_mcp_07_origin_and_foreign_host_are_refused_and_get_is_405() {
    let (_d, a) = app();
    let f = file(&a);
    let auth = format!("\r\nAuthorization: Bearer {}", f.token);
    let msg = call_msg("app_status", json!({}));
    let origin = format!(
        "\r\nHost: 127.0.0.1:{}{auth}\r\nOrigin: http://evil.example",
        f.port
    );
    assert_eq!(post(f.port, &origin, &msg).0, 403);
    let rebind = format!("\r\nHost: evil.example:{}{auth}", f.port);
    assert_eq!(post(f.port, &rebind, &msg).0, 403);
    let other_port = format!("\r\nHost: 127.0.0.1:1{auth}");
    assert_eq!(post(f.port, &other_port, &msg).0, 403);
    let localhost = format!("\r\nHost: localhost:{}{auth}", f.port);
    assert_eq!(post(f.port, &localhost, &msg).0, 200);
    let get = raw(
        f.port,
        &format!("GET /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}{auth}", f.port),
        "",
    );
    assert_eq!(get.0, 405, "no SSE");
    assert_eq!(activity(&a), 1, "only the localhost call ran");
    // FR-MCP-07: bound to loopback only.
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], f.port));
    assert!(TcpStream::connect(addr).is_ok());
    a.server.stop();
}

/// BL-85: a refusal reaches the client even when its body arrives after the head. Answering and
/// closing with the body unread resets the connection, and the answer is lost with it.
#[test]
fn fr_mcp_04_07_a_refusal_waits_for_the_body_and_reaches_the_client() {
    let (_d, a) = app();
    let f = file(&a);
    let host = format!("Host: 127.0.0.1:{}", f.port);
    let auth = format!("{host}\r\nAuthorization: Bearer {}", f.token);
    let msg = call_msg("app_status", json!({})).to_string();
    // One MiB over the limit, so a good part of it is unread when the limit is reached.
    let huge = " ".repeat(pf_mcp::http::MAX_BODY + (1 << 20));
    for (want, line, headers, body) in [
        (
            403,
            "POST /mcp",
            format!("{auth}\r\nOrigin: http://evil.example"),
            &msg,
        ),
        (401, "POST /mcp", host.clone(), &msg),
        (404, "POST /other", auth.clone(), &msg),
        (405, "PUT /mcp", auth.clone(), &msg),
        (413, "POST /mcp", auth.clone(), &huge),
    ] {
        let mut s = TcpStream::connect(("127.0.0.1", f.port)).unwrap();
        write!(
            s,
            "{line} HTTP/1.1\r\n{headers}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .unwrap();
        // The answer isn't sent (nor the connection closed) before the body is in.
        s.set_read_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        let early = s.peek(&mut [0; 1]);
        assert!(early.is_err(), "{want}: answered before the body came");
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        s.write_all(body.as_bytes()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out)
            .unwrap_or_else(|e| panic!("{want}: the answer was lost: {e}"));
        assert!(out.starts_with(&format!("HTTP/1.1 {want} ")), "{out}");
    }
    assert_eq!(activity(&a), 0, "nothing ran");
    a.server.stop();
}

/// BL-85: reading a refused body is bounded in time and size, whatever the client does.
#[test]
fn fr_mcp_04_a_client_without_the_token_cant_hold_the_connection_with_its_body() {
    let (_d, a) = app();
    let f = file(&a);
    let open = |framing: &str| {
        let mut s = TcpStream::connect(("127.0.0.1", f.port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        write!(
            s,
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n{framing}\r\n\r\n",
            f.port
        )
        .unwrap();
        s
    };
    // A body that never comes: the answer, then the end of the connection.
    let t0 = Instant::now();
    let mut s = open("Content-Length: 100");
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    assert!(out.starts_with("HTTP/1.1 401 "), "{out}");
    assert!(t0.elapsed() < Duration::from_secs(10), "{:?}", t0.elapsed());

    // A body that never ends, a byte at a time (the limit is on the whole, not on each part) and
    // as fast as it goes: a write fails, because the app closed the connection.
    let trickle: (&[u8], u64) = (b"1\r\n \r\n", 50);
    let mut flood = b"10000\r\n".to_vec();
    flood.extend(vec![b' '; 0x10000]);
    flood.extend(b"\r\n");
    for (chunk, pause) in [trickle, (&flood, 0)] {
        let t0 = Instant::now();
        let mut s = open("Transfer-Encoding: chunked");
        s.set_write_timeout(Some(Duration::from_secs(20))).unwrap();
        while s.write_all(chunk).is_ok() {
            assert!(t0.elapsed() < Duration::from_secs(10), "still open");
            std::thread::sleep(Duration::from_millis(pause));
        }
        assert!(t0.elapsed() < Duration::from_secs(10), "{:?}", t0.elapsed());
    }
    a.server.stop();
}

#[test]
fn fr_mcp_11_a_schema_failure_is_a_tool_error_result_with_the_field() {
    let (_d, a) = app();
    let f = file(&a);
    let auth = format!(
        "\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}",
        f.port, f.token
    );
    let (status, body) = post(
        f.port,
        &auth,
        &call_msg("projects_list", json!({"section": "dungeons"})),
    );
    assert_eq!(status, 200);
    let reply: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        reply["result"]["isError"], true,
        "a result, not a protocol error"
    );
    let err: Value =
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        (err["code"].clone(), err["field"].clone()),
        (json!("invalid_input"), json!("section"))
    );
    let (_, body) = post(
        f.port,
        &auth,
        &call_msg(
            "project_get",
            json!({"project_id": "01J0000000000000000000000X"}),
        ),
    );
    let reply: Value = serde_json::from_str(&body).unwrap();
    let err: Value =
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        err["code"], "project_not_open",
        "FR-MCP-12 under its one code"
    );
    assert_eq!(err["detail"]["open"], Value::Null);
    a.server.stop();
}

#[test]
fn fr_mcp_02_switching_off_closes_connections_and_removes_the_file_within_1_s() {
    let (_d, a) = app();
    let data = a.core.ctx.data_dir.clone();
    let mut bridge = Bridge::new(data.clone()).unwrap();
    let msg = call_msg("app_status", json!({})).to_string();
    let reply = bridge.handle_line(&msg).unwrap();
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    // The bridge keeps its connection: one connection, still open after a second call.
    bridge.handle_line(&msg).unwrap();
    assert_eq!(a.core.mcp.status().connections, 1);
    assert!(a.events.names().contains(&"mcp:status".to_owned()), "R119");

    let t0 = Instant::now();
    let out = a
        .core
        .dispatch("mcp_settings_set", json!({"enabled": false}))
        .unwrap();
    assert!(t0.elapsed() < Duration::from_secs(1), "{:?}", t0.elapsed());
    assert_eq!(
        (out["serving"].clone(), out["connections"].clone()),
        (json!(false), json!(0))
    );
    assert!(!endpoint::path(&data).exists());
    let reply = bridge.handle_line(&msg).unwrap();
    let err: Value =
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(err["code"], "app_not_running");

    // On again: a new port and token.
    let out = a
        .core
        .dispatch("mcp_settings_set", json!({"enabled": true}))
        .unwrap();
    assert_eq!(out["serving"], true);
    let reply = bridge.handle_line(&msg).unwrap();
    assert_eq!(
        reply["result"]["isError"], false,
        "the bridge follows the new endpoint file"
    );
    a.server.stop();
}

#[test]
fn fr_mcp_02_off_by_default_serves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut ctx = Context::deterministic(dir.path().join("data"), Timestamp(1_800_000_000_000));
    ctx.library_override = Some(dir.path().join("lib"));
    let core = Arc::new(Core::new(ctx).unwrap());
    let server = Server::new(core.clone(), Arc::new(EventHub::default()));
    let status = server.install();
    assert!(!status.serving);
    assert_eq!(server.port(), None);
    assert!(!endpoint::path(&core.ctx.data_dir).exists());
}

#[test]
fn fr_mcp_06_a_second_instance_on_the_same_data_dir_doesnt_serve_or_take_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let first = app_on(dir.path());
    let before = file(&first);
    let second = app_on(dir.path());
    let status = second.core.mcp.status();
    assert!(!status.serving);
    assert_eq!(status.reason, Some(pf_core::mcp::McpReason::OtherInstance));
    assert_eq!(second.server.port(), None);
    assert_eq!(
        file(&first),
        before,
        "the file still names the first instance"
    );
    second.server.stop();
    assert_eq!(
        file(&first),
        before,
        "the second's stop leaves the first's file"
    );
    first.server.stop();
    assert!(endpoint::read(&first.core.ctx.data_dir).is_none());

    // Another data dir never sees it.
    let other = tempfile::tempdir().unwrap();
    let third = app_on(other.path());
    assert!(third.core.mcp.status().serving);
    third.server.stop();
}

#[test]
fn fr_mcp_03_a_stale_endpoint_file_is_replaced_at_start() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let dead = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let stale = EndpointFile {
        port: dead,
        token: "f".repeat(64),
        pid: 4_000_000,
        app_version: "0.0.1".into(),
    };
    std::fs::write(
        endpoint::path(&data),
        serde_json::to_string(&stale).unwrap(),
    )
    .unwrap();
    // Turn it on through settings this time (mcp.enabled in settings.json).
    std::fs::write(
        data.join("settings.json"),
        serde_json::to_string(&json!({"schema_version": 1, "install_id": "01J00000000000000000000000", "mcp": {"enabled": true}})).unwrap(),
    )
    .unwrap();
    let mut ctx = Context::deterministic(data.clone(), Timestamp(1_800_000_000_000));
    ctx.library_override = Some(dir.path().join("lib"));
    let core = Arc::new(Core::new(ctx).unwrap());
    let server = Server::new(core.clone(), Arc::new(EventHub::default()));
    assert!(server.install().serving, "mcp.enabled turns it on at start");
    let f = endpoint::read(&data).unwrap();
    assert_eq!(f.pid, std::process::id());
    assert_ne!(f.token, stale.token);
    assert!(
        !data.read_dir().unwrap().any(|e| e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains(".tmp")),
        "temp → rename"
    );
    server.stop();
}

#[test]
fn fr_mcp_18_a_wait_on_the_event_sink_holds_no_core_lock() {
    let (_d, a) = app();
    let after = a.hub.seq();
    let hub = a.hub.clone();
    let waiter = std::thread::spawn(move || {
        hub.wait_for(after, Duration::from_secs(10), |name, p| {
            (name == "test:done").then(|| p.clone())
        })
    });
    std::thread::sleep(Duration::from_millis(50));
    // An ordinary command and the state lock are free while the tool waits.
    let t0 = Instant::now();
    a.core.dispatch("app_info", json!({})).unwrap();
    a.core.dispatch("mcp_settings_get", json!({})).unwrap();
    drop(a.core.state());
    assert!(t0.elapsed() < Duration::from_secs(2));
    a.core.ctx.emit("test:done", json!({"ok": true}));
    assert_eq!(waiter.join().unwrap(), Some(json!({"ok": true})));
    a.server.stop();
}

#[test]
fn fr_mcp_05_a_live_listener_answers_through_the_bridge() {
    let (_d, a) = app();
    let mut b = Bridge::new(a.core.ctx.data_dir.clone()).unwrap();
    let reply = b
        .handle_line(&call_msg("projects_list", json!({"section": "maps"})).to_string())
        .unwrap();
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    assert_eq!(reply["result"]["structuredContent"]["projects"], json!([]));
    a.server.stop();
}
