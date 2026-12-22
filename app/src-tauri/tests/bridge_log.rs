//! FR-UPD-27: the MCP bridge (`--mcp-stdio`) logs to stderr only, so it never rotates the app's
//! log. Runs the built binary with its input closed.
#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::process::{Command, Stdio};

#[test]
fn fr_upd_27_the_bridge_writes_no_log_file() {
    let data =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("bridge-log-{}", std::process::id()));
    std::fs::create_dir_all(&data).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_pocket-forge"))
        .arg("--mcp-stdio")
        .env("PF_DATA_DIR", &data)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("MCP bridge"), "{stderr}");
    assert!(!data.join("logs").exists());
    std::fs::remove_dir_all(&data).unwrap();
}
