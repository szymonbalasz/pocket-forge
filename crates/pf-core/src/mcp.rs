//! The MCP endpoint's runtime state as the core reports it (mcp-endpoint §9, FR-MCP-02, 06, 08).
//!
//! The endpoint itself lives in `pf-mcp`, which pf-core can't see (AGENTS §9). pf-mcp installs an
//! [`McpSwitch`] here and writes [`McpStatus`] as it serves; `mcp_settings_get` / `_set` read the
//! status and flip the switch. Holds its own locks, never the state lock.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use crate::commands::NoInput;
use crate::core::{Command, Core, Validate};
use crate::error::CoreResult;
use crate::settings;

/// Why the endpoint isn't serving although it's on (§7's status line).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum McpReason {
    /// FR-MCP-06: another instance on this data dir serves agents.
    OtherInstance,
    /// The listener or the endpoint file couldn't be set up; `detail` says why.
    StartFailed,
}

/// What the endpoint is doing right now.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct McpStatus {
    pub serving: bool,
    /// Open connections that presented the token (FR-MCP-22, OQ-MCP-27).
    pub connections: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<McpReason>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Turns the endpoint on or off (installed by pf-mcp). Returns the status once it's done.
pub trait McpSwitch: Send + Sync {
    fn set_enabled(&self, on: bool) -> McpStatus;
}

/// The core's view of the endpoint.
#[derive(Default)]
pub struct McpRuntime {
    /// The effective on/off: `mcp.enabled`, or `PF_MCP=1` at start in dev and test builds
    /// (FR-MCP-02). The toggle sets both.
    enabled: AtomicBool,
    status: Mutex<McpStatus>,
    switch: Mutex<Option<Arc<dyn McpSwitch>>>,
}

impl std::fmt::Debug for McpRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpRuntime")
            .field("enabled", &self.enabled())
            .field("status", &self.status())
            .finish_non_exhaustive()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl McpRuntime {
    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::SeqCst)
    }

    pub fn set_enabled_flag(&self, on: bool) {
        self.enabled.store(on, Ordering::SeqCst);
    }

    pub fn status(&self) -> McpStatus {
        lock(&self.status).clone()
    }

    pub fn set_status(&self, status: McpStatus) {
        *lock(&self.status) = status;
    }

    /// pf-mcp installs its switch once, at app start.
    pub fn install(&self, switch: Arc<dyn McpSwitch>) {
        *lock(&self.switch) = Some(switch);
    }

    fn switch(&self) -> Option<Arc<dyn McpSwitch>> {
        lock(&self.switch).clone()
    }
}

/// `mcp_settings_get` / `_set` result.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct McpSettingsOutput {
    pub enabled: bool,
    #[serde(flatten)]
    pub status: McpStatus,
    /// FR-MCP-08: the one-time `claude mcp add` line, from this app's own paths.
    pub setup_command: String,
}

fn quoted_env(data_dir: &Path) -> String {
    let d = data_dir.display().to_string();
    if d.contains(' ') {
        format!("-e \"PF_DATA_DIR={d}\"")
    } else {
        format!("-e PF_DATA_DIR={d}")
    }
}

/// FR-MCP-08, §7. Release: the running exe, plus `PF_DATA_DIR` only when it isn't the default.
/// Dev and test builds: `forge-dev` with this data dir and the bridge copy of the exe
/// ([`bridge_copy_path`], R136), never the build's own exe (a connected bridge locks it, §11).
pub fn setup_command(
    data_dir: &Path,
    default_dir: Option<&Path>,
    exe: &Path,
    release: bool,
) -> String {
    if release {
        let env = if default_dir == Some(data_dir) {
            String::new()
        } else {
            format!("{} ", quoted_env(data_dir))
        };
        format!(
            "claude mcp add forge --scope user {env}-- \"{}\" --mcp-stdio",
            exe.display()
        )
    } else {
        format!(
            "claude mcp add forge-dev --scope user {} -- \"{}\" --mcp-stdio",
            quoted_env(data_dir),
            bridge_copy_path(data_dir, exe).display()
        )
    }
}

/// R136: where a dev or test build's MCP entry runs the bridge from: `mcp-bridge/<exe name>`
/// next to the data dir (`<worktree>/.pf-dev/mcp-bridge/pocket-forge.exe`), the copy
/// `corepack pnpm mcp:call` keeps too.
pub fn bridge_copy_path(data_dir: &Path, exe: &Path) -> PathBuf {
    let name = exe.file_name().unwrap_or("pocket-forge.exe".as_ref());
    data_dir
        .parent()
        .unwrap_or(data_dir)
        .join("mcp-bridge")
        .join(name)
}

/// What [`refresh_bridge_copy`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeCopy {
    Copied,
    UpToDate,
    /// The copy couldn't be replaced (a running bridge locks it); the old one stays.
    Kept,
}

/// R136, the one rule (`scripts/mcp-call.mjs` uses it too): copy `exe` to `copy` when the copy
/// is missing, differs in size, or is older than the exe. A copy that can't be replaced (a
/// running bridge locks it) stays as it is; only a missing copy that can't be made is an error.
pub fn refresh_bridge_copy(exe: &Path, copy: &Path) -> std::io::Result<BridgeCopy> {
    let src = std::fs::metadata(exe)?;
    let stale = match std::fs::metadata(copy) {
        Ok(dst) => {
            dst.len() != src.len()
                || matches!((dst.modified(), src.modified()), (Ok(d), Ok(s)) if d < s)
        }
        Err(_) => true,
    };
    if !stale {
        return Ok(BridgeCopy::UpToDate);
    }
    let made = copy
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::copy(exe, copy));
    match made {
        Ok(_) => Ok(BridgeCopy::Copied),
        Err(_) if copy.is_file() => Ok(BridgeCopy::Kept),
        Err(e) => Err(e),
    }
}

/// Dev and test builds (R136): keeps the bridge copy the setup line names, so the line is
/// paste-ready. Never fails: a locked or unwritable copy is logged and left.
pub fn ensure_dev_bridge_copy(data_dir: &Path) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let copy = bridge_copy_path(data_dir, &exe);
    match refresh_bridge_copy(&exe, &copy) {
        Ok(BridgeCopy::Kept) => {
            tracing::info!(copy = %copy.display(), "MCP bridge copy in use; kept the old one");
        }
        Ok(_) => {}
        Err(error) => {
            tracing::warn!(%error, copy = %copy.display(), "couldn't make the MCP bridge copy");
        }
    }
}

fn output(core: &Core) -> McpSettingsOutput {
    let default_dir = crate::context::default_data_dir().ok();
    let exe = std::env::current_exe().unwrap_or_else(|_| "pocket-forge.exe".into());
    McpSettingsOutput {
        enabled: core.mcp.enabled(),
        status: core.mcp.status(),
        setup_command: setup_command(
            &core.ctx.data_dir,
            default_dir.as_deref(),
            &exe,
            !cfg!(debug_assertions),
        ),
    }
}

/// `mcp_settings_get`: the toggle, the endpoint's status and the setup command (FR-MCP-08).
pub struct McpSettingsGet;

impl Command for McpSettingsGet {
    const NAME: &'static str = "mcp_settings_get";
    type Input = NoInput;
    type Output = McpSettingsOutput;

    fn run(core: &Core, _: NoInput) -> CoreResult<McpSettingsOutput> {
        Ok(output(core))
    }
}

/// `mcp_settings_set{enabled}` (FR-MCP-02): stores `mcp.enabled` (temp → rename), then turns the
/// endpoint on or off. The switch runs after the state lock is released.
pub struct McpSettingsSet;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpSettingsSetInput {
    pub enabled: bool,
}

impl Validate for McpSettingsSetInput {}

impl Command for McpSettingsSet {
    const NAME: &'static str = "mcp_settings_set";
    type Input = McpSettingsSetInput;
    type Output = McpSettingsOutput;

    fn run(core: &Core, input: McpSettingsSetInput) -> CoreResult<McpSettingsOutput> {
        {
            let mut state = core.state();
            let mut next = state.settings.clone();
            next.mcp.enabled = input.enabled;
            settings::save(&core.ctx, &next)?;
            state.settings = next;
        }
        core.mcp.set_enabled_flag(input.enabled);
        if let Some(switch) = core.mcp.switch() {
            let status = switch.set_enabled(input.enabled);
            core.mcp.set_status(status);
        }
        Ok(output(core))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;
    use crate::time::Timestamp;
    use serde_json::json;
    use std::path::PathBuf;

    fn core() -> (tempfile::TempDir, Core) {
        let dir = tempfile::tempdir().unwrap();
        let ctx = Context::deterministic(dir.path().join("data"), Timestamp(1_800_000_000_000));
        (dir, Core::new(ctx).unwrap())
    }

    struct Recording(Mutex<Vec<bool>>);

    impl McpSwitch for Recording {
        fn set_enabled(&self, on: bool) -> McpStatus {
            lock(&self.0).push(on);
            McpStatus {
                serving: on,
                ..McpStatus::default()
            }
        }
    }

    #[test]
    fn fr_mcp_02_off_by_default_and_the_toggle_is_stored_and_flips_the_switch() {
        let (_d, core) = core();
        let out = core.dispatch("mcp_settings_get", json!({})).unwrap();
        assert_eq!(
            (out["enabled"].clone(), out["serving"].clone()),
            (json!(false), json!(false))
        );
        let file = std::fs::read_to_string(core.ctx.data_dir.join("settings.json")).unwrap();
        assert!(
            !file.contains("\"mcp\""),
            "the default isn't written: {file}"
        );

        let switch = Arc::new(Recording(Mutex::default()));
        core.mcp.install(switch.clone());
        let out = core
            .dispatch("mcp_settings_set", json!({"enabled": true}))
            .unwrap();
        assert_eq!(
            (out["enabled"].clone(), out["serving"].clone()),
            (json!(true), json!(true))
        );
        let file: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(core.ctx.data_dir.join("settings.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(file["mcp"]["enabled"], json!(true));
        core.dispatch("mcp_settings_set", json!({"enabled": false}))
            .unwrap();
        assert_eq!(*lock(&switch.0), vec![true, false]);
        assert!(!core.state().settings.mcp.enabled);
    }

    #[test]
    fn fr_mcp_02_a_reload_keeps_mcp_enabled_and_bad_input_is_refused() {
        let (_d, core) = core();
        core.dispatch("mcp_settings_set", json!({"enabled": true}))
            .unwrap();
        let (again, _) = settings::load_or_init(&core.ctx).unwrap();
        assert!(again.mcp.enabled);
        let e = core
            .dispatch("mcp_settings_set", json!({"enabled": "yes"}))
            .unwrap_err();
        assert_eq!(e.code, crate::error::ErrorCode::InvalidInput);
    }

    #[test]
    fn fr_mcp_06_the_status_reports_another_instance() {
        let (_d, core) = core();
        core.mcp.set_enabled_flag(true);
        core.mcp.set_status(McpStatus {
            reason: Some(McpReason::OtherInstance),
            ..McpStatus::default()
        });
        let out = core.dispatch("mcp_settings_get", json!({})).unwrap();
        assert_eq!(out["reason"], json!("other_instance"));
        assert_eq!(out["connections"], json!(0));
    }

    #[test]
    fn fr_mcp_08_the_setup_command_is_built_from_the_apps_own_paths() {
        let exe = PathBuf::from("<install-dir>/pocket-forge.exe");
        let default = PathBuf::from("<home>/AppData/Local/pocket-forge");
        assert_eq!(
            setup_command(&default, Some(&default), &exe, true),
            "claude mcp add forge --scope user -- \"<install-dir>/pocket-forge.exe\" --mcp-stdio"
        );
        let other = PathBuf::from("<worktree>/.pf-dev/data");
        assert_eq!(
            setup_command(&other, Some(&default), &exe, true),
            "claude mcp add forge --scope user -e PF_DATA_DIR=<worktree>/.pf-dev/data -- \"<install-dir>/pocket-forge.exe\" --mcp-stdio"
        );
        assert_eq!(
            setup_command(&other, Some(&default), &exe, false),
            format!(
                "claude mcp add forge-dev --scope user -e PF_DATA_DIR=<worktree>/.pf-dev/data -- \"{}\" --mcp-stdio",
                Path::new("<worktree>/.pf-dev")
                    .join("mcp-bridge")
                    .join("pocket-forge.exe")
                    .display()
            ),
            "the bridge copy, never the dev build's own exe (R136)"
        );
        assert!(!setup_command(&other, None, &exe, false).contains("<copy-of-the-exe>"));
        let spaced = PathBuf::from("<home>/My Data");
        assert!(
            setup_command(&spaced, None, &exe, false).contains("-e \"PF_DATA_DIR=<home>/My Data\"")
        );
    }

    #[test]
    fn fr_mcp_08_r136_the_dev_bridge_copy_is_made_refreshed_and_kept_when_locked() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("target").join("pocket-forge.exe");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, b"build 1").unwrap();
        let copy = bridge_copy_path(&dir.path().join(".pf-dev").join("data"), &exe);
        assert_eq!(
            copy,
            dir.path()
                .join(".pf-dev")
                .join("mcp-bridge")
                .join("pocket-forge.exe")
        );
        // Missing → copied; the same build → left alone.
        assert_eq!(
            refresh_bridge_copy(&exe, &copy).unwrap(),
            BridgeCopy::Copied
        );
        assert_eq!(std::fs::read(&copy).unwrap(), b"build 1");
        assert_eq!(
            refresh_bridge_copy(&exe, &copy).unwrap(),
            BridgeCopy::UpToDate
        );
        // A rebuild (another size) → copied again.
        std::fs::write(&exe, b"build two").unwrap();
        assert_eq!(
            refresh_bridge_copy(&exe, &copy).unwrap(),
            BridgeCopy::Copied
        );
        assert_eq!(std::fs::read(&copy).unwrap(), b"build two");
        // A copy that can't be replaced (here a read-only one, as a running bridge locks it) is
        // kept, and that isn't an error.
        std::fs::write(&exe, b"build three!").unwrap();
        let mut ro = std::fs::metadata(&copy).unwrap().permissions();
        ro.set_readonly(true);
        std::fs::set_permissions(&copy, ro.clone()).unwrap();
        assert_eq!(refresh_bridge_copy(&exe, &copy).unwrap(), BridgeCopy::Kept);
        assert_eq!(std::fs::read(&copy).unwrap(), b"build two");
        #[allow(clippy::permissions_set_readonly_false)]
        ro.set_readonly(false);
        std::fs::set_permissions(&copy, ro).unwrap();
        // No exe → an error, never a panic.
        assert!(refresh_bridge_copy(&dir.path().join("gone.exe"), &copy).is_err());
    }
}
