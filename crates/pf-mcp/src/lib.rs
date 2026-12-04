//! The MCP endpoint (mcp-endpoint spec, #66, ADR 0005). No Tauri dependency (AGENTS §9).
//!
//! - [`protocol`]: hand-written MCP JSON-RPC (initialize, ping, tools/list, tools/call).
//! - [`tools`]: the curated tool table (Appendix A), one module per build slice (append-only).
//! - [`adapter`]: the one place that dispatches core commands for tools (and adds `origin`).
//! - [`classify`]: every `REGISTRY` command as exposed, never or not in v1 (FR-MCP-10).
//! - [`server`]: the loopback listener in the app, with the endpoint file and token.
//! - [`bridge`]: `pocket-forge --mcp-stdio`, the stdio server that forwards to the app.
//! - [`events`]: the second event sink, so tools can wait on core events (OQ-MCP-23).

pub mod adapter;
pub mod bridge;
pub mod classify;
pub mod endpoint;
pub mod events;
pub mod http;
pub mod protocol;
pub mod schema;
pub mod server;
pub mod tools;

pub use adapter::CoreApi;
pub use events::{EventHub, Tee};
pub use server::{Host, Server};
