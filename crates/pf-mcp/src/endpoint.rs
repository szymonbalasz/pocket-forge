//! The endpoint file `<data-dir>/mcp-endpoint.json` and the per-launch token (FR-MCP-03, 04).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const FILE: &str = "mcp-endpoint.json";

pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE)
}

/// FR-MCP-04: 256 bits from the OS random source, new at each start. Never logged: no `Debug`
/// that shows it, and it never goes into a tool result.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(…)")
    }
}

impl Token {
    pub fn generate() -> Result<Token, String> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|e| format!("no OS randomness: {e}"))?;
        Ok(Token(bytes.iter().map(|b| format!("{b:02x}")).collect()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Compares a presented `Authorization` value without an early exit.
    pub fn accepts(&self, authorization: Option<&str>) -> bool {
        let Some(presented) = authorization.and_then(|a| a.strip_prefix("Bearer ")) else {
            return false;
        };
        let (a, b) = (presented.as_bytes(), self.0.as_bytes());
        a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
    }
}

/// The file's content (FR-MCP-03). Its `Debug` leaves the token out.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndpointFile {
    pub port: u16,
    pub token: String,
    pub pid: u32,
    pub app_version: String,
}

impl std::fmt::Debug for EndpointFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EndpointFile")
            .field("port", &self.port)
            .field("pid", &self.pid)
            .field("app_version", &self.app_version)
            .finish_non_exhaustive()
    }
}

/// Reads the file; `None` if it's missing or unreadable (both mean "not running").
pub fn read(data_dir: &Path) -> Option<EndpointFile> {
    let text = std::fs::read_to_string(path(data_dir)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Removes the file only while it still names this instance (pid and token), so a stop never
/// takes another instance's file (FR-MCP-03, 06).
pub fn remove_if_ours(data_dir: &Path, pid: u32, token: &Token) -> bool {
    match read(data_dir) {
        Some(f) if f.pid == pid && f.token == token.as_str() => {
            std::fs::remove_file(path(data_dir)).is_ok()
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fr_mcp_04_tokens_are_256_bits_new_each_time_and_never_shown() {
        let a = Token::generate().unwrap();
        let b = Token::generate().unwrap();
        assert_eq!(a.as_str().len(), 64, "32 bytes, hex");
        assert!(a.as_str().bytes().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
        assert_eq!(format!("{a:?}"), "Token(…)");
        let f = EndpointFile {
            port: 1,
            token: a.as_str().into(),
            pid: 2,
            app_version: "0.1.0".into(),
        };
        assert!(!format!("{f:?}").contains(a.as_str()));
    }

    #[test]
    fn fr_mcp_04_only_the_exact_bearer_token_is_accepted() {
        let t = Token::generate().unwrap();
        assert!(t.accepts(Some(&format!("Bearer {}", t.as_str()))));
        assert!(!t.accepts(None));
        assert!(!t.accepts(Some(t.as_str())));
        assert!(!t.accepts(Some(&format!("Bearer {}x", t.as_str()))));
        assert!(!t.accepts(Some("Bearer ")));
    }

    #[test]
    fn fr_mcp_03_the_file_is_removed_only_while_it_names_this_instance() {
        let dir = tempfile::tempdir().unwrap();
        let mine = Token::generate().unwrap();
        let theirs = Token::generate().unwrap();
        let write = |token: &Token, pid: u32| {
            let f = EndpointFile {
                port: 9,
                token: token.as_str().into(),
                pid,
                app_version: "x".into(),
            };
            std::fs::write(path(dir.path()), serde_json::to_string(&f).unwrap()).unwrap();
        };
        write(&theirs, 7);
        assert!(!remove_if_ours(dir.path(), 7, &mine), "another token");
        assert!(!remove_if_ours(dir.path(), 8, &theirs), "another pid");
        assert!(path(dir.path()).exists());
        assert!(remove_if_ours(dir.path(), 7, &theirs));
        assert!(!path(dir.path()).exists());
        std::fs::write(path(dir.path()), "{not json").unwrap();
        assert_eq!(read(dir.path()), None);
    }
}
