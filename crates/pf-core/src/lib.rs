//! Pocket Forge domain core (AGENTS §9, ADR 0002).
//!
//! Every capability is a core command ([`commands`]); the Tauri layer and the future MCP
//! endpoint (#36) only adapt them. Seams (IDs, clock, randomness, provider, filesystem
//! attributes, faults, events) come from the [`context::Context`]. No Tauri dependency.

mod b64;
pub mod build_info;
pub mod commands;
pub mod context;
mod copies;
mod core;
pub mod create;
pub mod decoded;
pub mod diag;
pub mod error;
pub mod export;
pub mod fsx;
pub mod generate;
pub mod images;
pub mod job;
pub mod library;
pub mod manifest;
pub mod masks;
pub mod mcp;
pub mod mcp_image;
pub mod naming;
pub mod presets;
pub mod project;
pub mod prompt;
mod provider_commands;
pub mod references;
pub mod region_edit;
pub mod settings;
pub mod thumb;
pub mod tiles;
pub mod time;
pub mod waits;

#[cfg(test)]
mod test_support;

pub use crate::core::{Command, Core, State, Validate, dispatch_json};
pub use context::Context;
pub use error::{CoreError, CoreResult, ErrorCode};
pub use pf_provider as provider;
