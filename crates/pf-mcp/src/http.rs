//! The loopback HTTP/1.1 leg's client side and shared helpers (hyper, #67, R120). Bodies are
//! read frame by frame (no `http-body-util`); requests and responses carry `String` bodies.

use std::net::{Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::time::Duration;

use hyper::body::{Body, Bytes, Frame, Incoming};
use hyper::client::conn::http1::SendRequest;
use hyper::{Request, header};
use hyper_util::rt::TokioIo;

/// The largest body either side reads (an `image_view` result is ≤ ~1.5 MB, §12).
pub const MAX_BODY: usize = 16 << 20;

/// How long the listener reads a refused request's body, in all ([`discard_body`]).
pub const DISCARD_TIME: Duration = Duration::from_secs(2);

#[derive(Debug)]
pub enum BodyError {
    TooLarge,
    Read(hyper::Error),
}

/// The next part of a body; `None` at its end.
async fn next_frame(body: &mut Incoming) -> Option<Result<Frame<Bytes>, hyper::Error>> {
    std::future::poll_fn(|cx| Pin::new(&mut *body).poll_frame(cx)).await
}

/// Reads a whole body, up to `limit` bytes.
pub async fn read_body(body: &mut Incoming, limit: usize) -> Result<Vec<u8>, BodyError> {
    let mut out = Vec::new();
    while let Some(frame) = next_frame(body).await {
        let frame = frame.map_err(BodyError::Read)?;
        if let Ok(data) = frame.into_data() {
            if out.len() + data.len() > limit {
                return Err(BodyError::TooLarge);
            }
            out.extend_from_slice(&data);
        }
    }
    Ok(out)
}

/// Reads the rest of a refused request's body and drops it, so the answer isn't lost: closing a
/// connection with unread data resets it, and the client then sees the reset instead of the
/// answer. Nothing is kept, and it ends after `limit` bytes or `time` in all, because the client
/// may have no token (FR-MCP-04). True when the whole body was read; if not, a reset may remain.
pub async fn discard_body(body: &mut Incoming, limit: usize, time: Duration) -> bool {
    let read = async {
        let mut left = limit;
        while let Some(frame) = next_frame(body).await {
            let Ok(frame) = frame else { return false };
            match left.checked_sub(frame.data_ref().map_or(0, Bytes::len)) {
                Some(n) => left = n,
                None => return false,
            }
        }
        true
    };
    tokio::time::timeout(time, read).await.unwrap_or(false)
}

/// Why a request to the app failed.
#[derive(Debug)]
pub enum ClientError {
    Connect(std::io::Error),
    Http(hyper::Error),
    Body(BodyError),
    Timeout,
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClientError::Connect(e) => write!(f, "connect: {e}"),
            ClientError::Http(e) => write!(f, "http: {e}"),
            ClientError::Body(e) => write!(f, "body: {e:?}"),
            ClientError::Timeout => f.write_str("timed out"),
        }
    }
}

/// One keep-alive connection to the app's listener. A bridge keeps it while the endpoint file
/// names the same port and token, so the app counts one connection per bridge (FR-MCP-22).
pub struct Client {
    pub port: u16,
    sender: SendRequest<String>,
}

impl Client {
    /// Connects to `127.0.0.1:<port>`. Must run inside a tokio runtime.
    pub async fn connect(port: u16, timeout: Duration) -> Result<Client, ClientError> {
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let stream = tokio::time::timeout(timeout, tokio::net::TcpStream::connect(addr))
            .await
            .map_err(|_| ClientError::Timeout)?
            .map_err(ClientError::Connect)?;
        let _ = stream.set_nodelay(true);
        let (sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
            .await
            .map_err(ClientError::Http)?;
        tokio::spawn(async move {
            if let Err(e) = conn.await {
                tracing::debug!(error = %e, "MCP client connection ended");
            }
        });
        Ok(Client { port, sender })
    }

    /// False once the app closed the connection (or it failed).
    pub fn is_open(&self) -> bool {
        !self.sender.is_closed()
    }

    /// POSTs one JSON-RPC message to `/mcp` with the token. Returns the status and body.
    /// hyper's connection-level client adds no `Host`; the listener needs it (FR-MCP-07).
    pub async fn post(
        &mut self,
        token: &str,
        body: String,
        timeout: Duration,
    ) -> Result<(u16, Vec<u8>), ClientError> {
        let req = Request::post("/mcp")
            .header(header::HOST, format!("127.0.0.1:{}", self.port))
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json")
            .body(body)
            .map_err(|_| ClientError::Timeout)?;
        let send = async {
            self.sender.ready().await.map_err(ClientError::Http)?;
            let res = self
                .sender
                .send_request(req)
                .await
                .map_err(ClientError::Http)?;
            let status = res.status().as_u16();
            let bytes = read_body(&mut res.into_body(), MAX_BODY)
                .await
                .map_err(ClientError::Body)?;
            Ok((status, bytes))
        };
        tokio::time::timeout(timeout, send)
            .await
            .map_err(|_| ClientError::Timeout)?
    }
}

/// A current-thread runtime with IO and timers.
pub fn runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
}

/// FR-MCP-03, 06: is a live Pocket Forge behind this port and token? A refused connect, or any
/// answer to a `ping` other than 200/202, means no (no pid check). Runs on its own thread, so it
/// is safe to call from inside another runtime.
pub fn probe(port: u16, token: &str) -> bool {
    let token = token.to_owned();
    let run = move || -> bool {
        let Ok(rt) = runtime() else { return false };
        rt.block_on(async {
            let Ok(mut c) = Client::connect(port, Duration::from_secs(1)).await else {
                return false;
            };
            let ping = r#"{"jsonrpc":"2.0","id":"probe","method":"ping"}"#.to_owned();
            matches!(
                c.post(&token, ping, Duration::from_secs(2)).await,
                Ok((200 | 202, _))
            )
        })
    };
    std::thread::spawn(run).join().unwrap_or(false)
}
