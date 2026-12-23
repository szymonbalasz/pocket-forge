//! The in-app loopback listener (FR-MCP-01–04, 06, 07; ADR 0005).
//!
//! On start it checks the endpoint file (another live instance → don't serve, FR-MCP-06), binds
//! `127.0.0.1:0`, makes a new token and writes the endpoint file (temp → rename). Each connection
//! runs hyper's HTTP/1.1 server on a current-thread runtime of its own thread; tool calls run on
//! blocking threads, never on the reactor. Off closes every connection and removes the file.

use std::convert::Infallible;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::thread::JoinHandle;

use hyper::body::Incoming;
use hyper::{HeaderMap, Method, Request, Response, StatusCode, header};
use hyper_util::rt::TokioIo;
use pf_core::Core;
use pf_core::mcp::{McpReason, McpStatus, McpSwitch};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::endpoint::{self, EndpointFile, Token};
use crate::events::EventHub;
use crate::http::{self, BodyError};
use crate::protocol::{self, Message};
use crate::tools;

/// How the endpoint reaches the window's `Core` (the app hands over its managed core; tests an
/// `Arc<Core>`).
pub trait Host: Send + Sync + 'static {
    fn core(&self) -> &Core;
}

impl Host for Core {
    fn core(&self) -> &Core {
        self
    }
}

/// FR-MCP-02: `PF_MCP=1` turns the endpoint on at start in dev and test builds only.
#[cfg(debug_assertions)]
fn env_on() -> bool {
    std::env::var("PF_MCP").is_ok_and(|v| v.trim() == "1")
}

#[cfg(not(debug_assertions))]
fn env_on() -> bool {
    false
}

/// What `Server::stop` needs to end a running listener.
struct Running {
    token: Token,
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
    shared: Arc<Shared>,
}

/// State the connections share with the server.
struct Shared {
    host: Arc<dyn Host>,
    hub: Arc<EventHub>,
    port: u16,
    token: Token,
    serving: AtomicBool,
    connections: Mutex<u32>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Writes the status into the core and tells the window (`mcp:status`, R119).
fn publish(host: &dyn Host, status: McpStatus) {
    let core = host.core();
    core.ctx.emit(
        "mcp:status",
        json!({"serving": status.serving, "connections": status.connections}),
    );
    core.mcp.set_status(status);
}

impl Shared {
    fn count(&self, delta: i32) {
        if !self.serving.load(Ordering::SeqCst) {
            return;
        }
        let n = {
            let mut c = lock(&self.connections);
            *c = c.saturating_add_signed(delta);
            *c
        };
        publish(
            &*self.host,
            McpStatus {
                serving: true,
                connections: n,
                ..McpStatus::default()
            },
        );
    }
}

/// One TCP connection: counted once it presents the token, uncounted when it goes.
struct Conn {
    shared: Arc<Shared>,
    authed: AtomicBool,
}

impl Drop for Conn {
    fn drop(&mut self) {
        if self.authed.load(Ordering::SeqCst) {
            self.shared.count(-1);
        }
    }
}

/// The MCP endpoint of one app instance.
pub struct Server {
    host: Arc<dyn Host>,
    hub: Arc<EventHub>,
    data_dir: PathBuf,
    running: Mutex<Option<Running>>,
}

/// The switch the core holds (weak, so the core doesn't keep the server alive).
struct Switch(Weak<Server>);

impl McpSwitch for Switch {
    fn set_enabled(&self, on: bool) -> McpStatus {
        match self.0.upgrade() {
            Some(s) => s.set_enabled(on),
            None => McpStatus::default(),
        }
    }
}

impl Server {
    pub fn new(host: Arc<dyn Host>, hub: Arc<EventHub>) -> Arc<Server> {
        let data_dir = host.core().ctx.data_dir.clone();
        Arc::new(Server {
            host,
            hub,
            data_dir,
            running: Mutex::new(None),
        })
    }

    /// At app start: installs the switch into the core and starts serving if Agent connections
    /// are on (`mcp.enabled`, or `PF_MCP=1` in dev and test builds; FR-MCP-02).
    pub fn install(self: &Arc<Self>) -> McpStatus {
        let core = self.host.core();
        let on = core.state().settings.mcp.enabled || env_on();
        core.mcp.install(Arc::new(Switch(Arc::downgrade(self))));
        core.mcp.set_enabled_flag(on);
        let status = if on {
            self.start()
        } else {
            McpStatus::default()
        };
        core.mcp.set_status(status.clone());
        status
    }

    pub fn set_enabled(&self, on: bool) -> McpStatus {
        if on { self.start() } else { self.stop() }
    }

    /// The port while serving.
    pub fn port(&self) -> Option<u16> {
        lock(&self.running).as_ref().map(|r| r.shared.port)
    }

    /// Starts serving (FR-MCP-03, 06). Returns the new status (also written to the core).
    pub fn start(&self) -> McpStatus {
        let mut running = lock(&self.running);
        if let Some(r) = running.as_ref() {
            return McpStatus {
                serving: true,
                connections: *lock(&r.shared.connections),
                ..McpStatus::default()
            };
        }
        let status = match self.spawn() {
            Ok(r) => {
                *running = Some(r);
                McpStatus {
                    serving: true,
                    ..McpStatus::default()
                }
            }
            Err(status) => status,
        };
        drop(running);
        publish(&*self.host, status.clone());
        status
    }

    fn spawn(&self) -> Result<Running, McpStatus> {
        let failed = |detail: String| {
            tracing::warn!(%detail, "MCP endpoint not started");
            McpStatus {
                reason: Some(McpReason::StartFailed),
                detail: Some(detail),
                ..McpStatus::default()
            }
        };
        if let Some(other) = endpoint::read(&self.data_dir)
            && http::probe(other.port, &other.token)
        {
            tracing::info!(
                pid = other.pid,
                "another Pocket Forge serves agents on this data dir"
            );
            return Err(McpStatus {
                reason: Some(McpReason::OtherInstance),
                ..McpStatus::default()
            });
        }
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
            .map_err(|e| failed(format!("can't listen on 127.0.0.1: {e}")))?;
        let port = listener
            .local_addr()
            .map_err(|e| failed(e.to_string()))?
            .port();
        listener
            .set_nonblocking(true)
            .map_err(|e| failed(e.to_string()))?;
        let token = Token::generate().map_err(failed)?;
        let file = EndpointFile {
            port,
            token: token.as_str().to_owned(),
            pid: std::process::id(),
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
        };
        let core = self.host.core();
        pf_core::fsx::write_json_atomic(&core.ctx, &endpoint::path(&self.data_dir), &file)
            .map_err(|e| failed(format!("can't write the endpoint file: {}", e.message)))?;
        let shared = Arc::new(Shared {
            host: self.host.clone(),
            hub: self.hub.clone(),
            port,
            token: token.clone(),
            serving: AtomicBool::new(true),
            connections: Mutex::new(0),
        });
        let (stop_tx, stop_rx) = oneshot::channel();
        let thread_shared = shared.clone();
        let thread = std::thread::Builder::new()
            .name("pf-mcp".into())
            .spawn(move || serve(listener, thread_shared, stop_rx))
            .map_err(|e| failed(e.to_string()));
        let thread = match thread {
            Ok(t) => t,
            Err(status) => {
                endpoint::remove_if_ours(&self.data_dir, std::process::id(), &token);
                return Err(status);
            }
        };
        tracing::info!(port, "MCP endpoint on 127.0.0.1");
        Ok(Running {
            token,
            stop: Some(stop_tx),
            thread: Some(thread),
            shared,
        })
    }

    /// Stops serving: removes the endpoint file (if it's still ours), then closes the listener
    /// and every connection (FR-MCP-02: within 1 s). A command already running completes.
    pub fn stop(&self) -> McpStatus {
        let taken = lock(&self.running).take();
        if let Some(mut r) = taken {
            endpoint::remove_if_ours(&self.data_dir, std::process::id(), &r.token);
            r.shared.serving.store(false, Ordering::SeqCst);
            if let Some(tx) = r.stop.take() {
                let _ = tx.send(());
            }
            if let Some(t) = r.thread.take() {
                let _ = t.join();
            }
            tracing::info!("MCP endpoint stopped");
        }
        let status = McpStatus::default();
        publish(&*self.host, status.clone());
        status
    }
}

/// The listener thread: accepts until told to stop, then drops every connection.
fn serve(listener: TcpListener, shared: Arc<Shared>, stop: oneshot::Receiver<()>) {
    let rt = match http::runtime() {
        Ok(rt) => rt,
        Err(e) => {
            tracing::warn!(error = %e, "MCP endpoint: no runtime");
            return;
        }
    };
    rt.block_on(async move {
        let listener = match tokio::net::TcpListener::from_std(listener) {
            Ok(l) => l,
            Err(e) => {
                tracing::warn!(error = %e, "MCP endpoint: listener");
                return;
            }
        };
        let accept = tokio::spawn(async move {
            // Dropping the set (when this task is aborted) aborts every connection.
            let mut conns = tokio::task::JoinSet::new();
            loop {
                let stream = match listener.accept().await {
                    Ok((s, _)) => s,
                    Err(e) => {
                        tracing::debug!(error = %e, "MCP accept failed");
                        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                        continue;
                    }
                };
                let _ = stream.set_nodelay(true);
                let conn = Arc::new(Conn {
                    shared: shared.clone(),
                    authed: AtomicBool::new(false),
                });
                conns.spawn(async move {
                    let service = hyper::service::service_fn(move |req| {
                        let conn = conn.clone();
                        async move { Ok::<_, Infallible>(handle(req, &conn).await) }
                    });
                    let served = hyper::server::conn::http1::Builder::new()
                        .keep_alive(true)
                        // A bridge keeps its connection between calls (FR-MCP-22): no idle cut.
                        .header_read_timeout(None)
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                    if let Err(e) = served {
                        tracing::debug!(error = %e, "MCP connection ended");
                    }
                });
                while conns.try_join_next().is_some() {}
            }
        });
        let _ = stop.await;
        accept.abort();
        let _ = accept.await;
    });
    // A tool call still running on a blocking thread completes there (§11); don't wait for it.
    rt.shutdown_background();
}

fn reply(status: StatusCode, body: String, close: bool) -> Response<String> {
    let mut b = Response::builder().status(status);
    if !body.is_empty() {
        b = b.header(header::CONTENT_TYPE, "application/json");
    }
    if close {
        b = b.header(header::CONNECTION, "close");
    }
    b.body(body)
        .unwrap_or_else(|_| Response::new(String::new()))
}

/// FR-MCP-07: a `Host` of `127.0.0.1:<port>` or `localhost:<port>` only.
fn host_ok(headers: &HeaderMap, port: u16) -> bool {
    headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|h| h == format!("127.0.0.1:{port}") || h == format!("localhost:{port}"))
}

/// Answers a request without running anything. The rest of its body is read first, or the client
/// may never see the answer ([`http::discard_body`]). If that was cut short, the connection closes:
/// there is no next request to find on it. A body over the limit can still end in a reset.
async fn refuse(status: StatusCode, body: &mut Incoming, close: bool) -> Response<String> {
    let whole = http::discard_body(body, http::MAX_BODY, http::DISCARD_TIME).await;
    reply(status, String::new(), close || !whole)
}

async fn handle(req: Request<Incoming>, conn: &Arc<Conn>) -> Response<String> {
    let shared = &conn.shared;
    let (head, mut body) = req.into_parts();
    // FR-MCP-07: browsers (and DNS rebinding) send Origin; nothing legitimate here does.
    if head.headers.contains_key(header::ORIGIN) || !host_ok(&head.headers, shared.port) {
        return refuse(StatusCode::FORBIDDEN, &mut body, true).await;
    }
    let auth = head
        .headers
        .get(header::AUTHORIZATION)
        .and_then(|a| a.to_str().ok());
    if !shared.token.accepts(auth) {
        // FR-MCP-04: nothing runs, and the connection closes.
        return refuse(StatusCode::UNAUTHORIZED, &mut body, true).await;
    }
    if !conn.authed.swap(true, Ordering::SeqCst) {
        shared.count(1);
    }
    if head.uri.path() != "/mcp" {
        return refuse(StatusCode::NOT_FOUND, &mut body, false).await;
    }
    if head.method != Method::POST {
        // No SSE stream and no session to delete.
        return refuse(StatusCode::METHOD_NOT_ALLOWED, &mut body, false).await;
    }
    let body = match http::read_body(&mut body, http::MAX_BODY).await {
        Ok(b) => b,
        Err(BodyError::TooLarge) => {
            return refuse(StatusCode::PAYLOAD_TOO_LARGE, &mut body, true).await;
        }
        Err(BodyError::Read(_)) => return reply(StatusCode::BAD_REQUEST, String::new(), true),
    };
    let Ok(msg) = serde_json::from_slice::<Value>(&body) else {
        let e = protocol::error(&Value::Null, protocol::PARSE_ERROR, "parse error");
        return reply(StatusCode::BAD_REQUEST, e.to_string(), false);
    };
    let answer = match protocol::classify(&msg) {
        Message::Notification => return reply(StatusCode::ACCEPTED, String::new(), false),
        Message::Local(v) => v,
        Message::Call { id, tool, args } => {
            let id = id.clone();
            let host = shared.host.clone();
            let hub = shared.hub.clone();
            let ran =
                tokio::task::spawn_blocking(move || tools::call(host.core(), &hub, tool, &args))
                    .await;
            match ran {
                Ok(result) => protocol::ok(&id, protocol::tool_result(result)),
                Err(_) => protocol::ok(
                    &id,
                    protocol::tool_result(Err(crate::adapter::ToolError::new(
                        "internal",
                        "the tool call stopped",
                    ))),
                ),
            }
        }
    };
    reply(StatusCode::OK, answer.to_string(), false)
}
