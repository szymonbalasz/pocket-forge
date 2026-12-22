//! Diagnostics (app-updates FR-UPD-27–32, #78): the log file, the panic hook, the UI's error
//! reports, and the two commands behind Settings → App. The Tauri layer hands [`LogFile`] to
//! `tracing_subscriber`; everything else lives here.

mod log;
mod redact;

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use pf_provider::ProviderMode;
use serde::{Deserialize, Serialize};

pub use log::{FILES, LOG_DIR, LogFile, MAX_BYTES, install_panic_hook};
pub use redact::{hide_home, redact};

use crate::commands::{NoInput, Ok_};
use crate::core::{Command, Core, Validate};
use crate::error::{CoreError, CoreResult};
use crate::mcp::{McpReason, McpRuntime};

/// FR-UPD-30: how many log lines Copy diagnostics takes.
const REPORT_LINES: usize = 200;
/// FR-UPD-29: the limits on what the UI reports.
const UI_MESSAGE_CHARS: usize = 1_000;
const UI_STACK_CHARS: usize = 4_000;
const UI_ERRORS_PER_SESSION: u32 = 50;

/// The diagnostics' memory of this app session.
#[derive(Debug, Default)]
pub struct DiagRuntime {
    ui_errors: AtomicU32,
}

/// `0.1.42 (abc1234)`, or `0.1.0 (local build)` without a commit (as Settings shows it).
pub fn version_label() -> String {
    format!(
        "{} ({})",
        crate::build_info::VERSION,
        crate::build_info::COMMIT.unwrap_or("local build")
    )
}

/// The OS, its version where a file tells it (macOS), and the CPU: `macos 27.2 aarch64`.
pub fn os_label() -> String {
    let version = if cfg!(target_os = "macos") {
        std::fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist")
            .ok()
            .and_then(|plist| product_version(&plist))
    } else {
        None
    };
    [
        Some(std::env::consts::OS.to_owned()),
        version,
        Some(std::env::consts::ARCH.to_owned()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ")
}

fn product_version(plist: &str) -> Option<String> {
    let (_, after) = plist.split_once("<key>ProductVersion</key>")?;
    let (_, value) = after.split_once("<string>")?;
    let (version, _) = value.split_once("</string>")?;
    Some(version.trim().to_owned())
}

// ---------------------------------------------------------------- UI errors

/// How the UI met the error (FR-UPD-29).
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiErrorKind {
    /// `window`'s `error` event.
    Error,
    UnhandledRejection,
    /// React: caught by an error boundary, or by none.
    React,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiagUiErrorInput {
    pub kind: UiErrorKind,
    pub message: String,
    #[serde(default)]
    pub stack: Option<String>,
    #[serde(default)]
    pub component_stack: Option<String>,
}

/// Long text is cut, not refused: an error must not get lost because it is long.
impl Validate for DiagUiErrorInput {}

#[derive(Debug, Serialize)]
pub struct DiagUiErrorOutput {
    /// False once the session's cap is reached: the UI stops reporting.
    pub logged: bool,
}

pub struct DiagUiError;

impl Command for DiagUiError {
    const NAME: &'static str = "diag_ui_error";
    type Input = DiagUiErrorInput;
    type Output = DiagUiErrorOutput;

    fn run(core: &Core, input: DiagUiErrorInput) -> CoreResult<DiagUiErrorOutput> {
        let earlier = core
            .diag
            .ui_errors
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .unwrap_or(u32::MAX);
        if earlier >= UI_ERRORS_PER_SESSION {
            if earlier == UI_ERRORS_PER_SESSION {
                tracing::warn!("too many UI errors: later ones in this session are not logged");
            }
            return Ok(DiagUiErrorOutput { logged: false });
        }
        let kind = match input.kind {
            UiErrorKind::Error => "error",
            UiErrorKind::UnhandledRejection => "unhandled rejection",
            UiErrorKind::React => "React",
        };
        let mut text = ui_text(&input.message, UI_MESSAGE_CHARS);
        for (name, stack) in [
            ("stack", &input.stack),
            ("components", &input.component_stack),
        ] {
            if let Some(stack) = stack.as_deref().filter(|s| !s.trim().is_empty()) {
                let _ = write!(text, "\n  {name}: {}", ui_text(stack, UI_STACK_CHARS));
            }
        }
        tracing::error!("UI {kind}: {text}");
        Ok(DiagUiErrorOutput { logged: true })
    }
}

/// UI text for the log: cut, quoted data hidden, and every further line indented, so it can't
/// pass for a log line of its own.
fn ui_text(text: &str, max: usize) -> String {
    redact(&redact::cut(text.trim(), max))
        .lines()
        .map(|l| l.trim().replace(|c: char| c.is_control(), " "))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n    ")
}

// ---------------------------------------------------------------- Copy diagnostics

#[derive(Debug, Serialize)]
pub struct DiagReportOutput {
    pub text: String,
}

pub struct DiagReport;

impl Command for DiagReport {
    const NAME: &'static str = "diag_report";
    type Input = NoInput;
    type Output = DiagReportOutput;

    /// FR-UPD-30. Never fails: an unreadable log is said in the text.
    fn run(core: &Core, _: NoInput) -> CoreResult<DiagReportOutput> {
        let log = match LogFile::new(&core.ctx.data_dir).last_lines(REPORT_LINES) {
            Ok(lines) => format!("Log (last {} lines):\n{}", lines.len(), lines.join("\n")),
            Err(e) => format!("Log: can't be read ({e})"),
        };
        let mut text = format!(
            "Pocket Forge diagnostics\nVersion: {}\nOS: {}\nProvider: {}\nMCP: {}\n{log}\n",
            version_label(),
            os_label(),
            match core.ctx.provider.mode() {
                ProviderMode::Fake => "fake",
                ProviderMode::Scenario => "scenario",
            },
            mcp_state(&core.mcp),
        );
        for home in homes() {
            text = hide_home(&text, &home);
        }
        Ok(DiagReportOutput { text })
    }
}

fn mcp_state(mcp: &McpRuntime) -> String {
    if !mcp.enabled() {
        return "off".into();
    }
    let status = mcp.status();
    if status.serving {
        return format!("on, serving, connections: {}", status.connections);
    }
    let why = [
        status.reason.map(|r| match r {
            McpReason::OtherInstance => "other_instance".to_owned(),
            McpReason::StartFailed => "start_failed".to_owned(),
        }),
        status.detail.map(|d| redact(&d)),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(": ");
    if why.is_empty() {
        "on, not serving".into()
    } else {
        format!("on, not serving ({why})")
    }
}

/// The home folder as the environment names it, and with its links resolved.
fn homes() -> Vec<PathBuf> {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let Some(home) = std::env::var_os(var).map(PathBuf::from) else {
        return Vec::new();
    };
    let real = std::fs::canonicalize(&home).ok();
    std::iter::once(home).chain(real).collect()
}

// ---------------------------------------------------------------- Open log folder

pub struct DiagOpenLogs;

impl Command for DiagOpenLogs {
    const NAME: &'static str = "diag_open_logs";
    type Input = NoInput;
    type Output = Ok_;

    /// FR-UPD-31: no input, so nothing but the log folder can be opened.
    fn run(core: &Core, _: NoInput) -> CoreResult<Ok_> {
        let log = LogFile::new(&core.ctx.data_dir);
        std::fs::create_dir_all(log.dir()).map_err(|e| CoreError::io("the log folder", &e))?;
        core.ctx
            .shell
            .reveal(log.dir(), false)
            .map_err(|e| CoreError::io("opening the log folder", &e))?;
        Ok(Ok_ {})
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use serde_json::{Value, json};

    use super::*;
    use crate::context::{Context, RecordingShell};
    use crate::error::ErrorCode;
    use crate::mcp::McpStatus;
    use crate::time::Timestamp;

    struct T {
        dir: tempfile::TempDir,
        core: Core,
        shell: Arc<RecordingShell>,
    }

    fn setup() -> T {
        let dir = tempfile::tempdir().unwrap();
        let mut ctx = Context::deterministic(dir.path().join("data"), Timestamp(1_800_000_000_000));
        ctx.library_override = Some(dir.path().join("lib"));
        let shell = Arc::new(RecordingShell::default());
        ctx.shell = shell.clone();
        let core = Core::new(ctx).unwrap();
        T { dir, core, shell }
    }

    fn run(t: &T, name: &str, input: Value) -> Value {
        t.core.dispatch(name, input).unwrap()
    }

    fn report(t: &T) -> String {
        run(t, "diag_report", json!({}))["text"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    #[test]
    fn fr_upd_30_the_report_has_the_facts_and_the_last_200_lines_without_the_home_folder() {
        let t = setup();
        let text = report(&t);
        assert!(
            text.contains(&format!("Version: {}\n", version_label())),
            "{text}"
        );
        assert!(text.contains(&format!("OS: {}\n", os_label())), "{text}");
        assert!(text.contains("Provider: fake\nMCP: off\n"), "{text}");
        assert!(text.contains("Log: can't be read"), "{text}");

        let log = LogFile::new(&t.core.ctx.data_dir);
        for i in 0..250 {
            log.append(&format!("line {i}\n"));
        }
        let home = homes().first().cloned().expect("a home folder");
        log.append(&format!("dir={}\n", home.join("Maps").display()));
        let text = report(&t);
        assert!(text.contains("Log (last 200 lines):\nline 51\n"), "{text}");
        assert!(!text.contains("line 50\n"), "{text}");
        let sep = std::path::MAIN_SEPARATOR;
        assert!(text.ends_with(&format!("\ndir=~{sep}Maps\n")), "{text}");
        assert!(!text.contains(&*home.to_string_lossy()), "{text}");
    }

    #[test]
    fn fr_upd_30_the_mcp_state_says_why_it_isnt_serving() {
        let mcp = McpRuntime::default();
        assert_eq!(mcp_state(&mcp), "off");
        mcp.set_enabled_flag(true);
        assert_eq!(mcp_state(&mcp), "on, not serving");
        mcp.set_status(McpStatus {
            reason: Some(McpReason::StartFailed),
            detail: Some("no port".into()),
            ..Default::default()
        });
        assert_eq!(mcp_state(&mcp), "on, not serving (start_failed: no port)");
        mcp.set_status(McpStatus {
            serving: true,
            connections: 2,
            ..Default::default()
        });
        assert_eq!(mcp_state(&mcp), "on, serving, connections: 2");
    }

    #[test]
    fn fr_upd_31_only_the_log_folder_opens() {
        let t = setup();
        run(&t, "diag_open_logs", json!({}));
        let logs = t.dir.path().join("data").join(LOG_DIR);
        assert!(logs.is_dir(), "made when it is missing");
        assert_eq!(t.shell.calls(), vec![vec![logs.display().to_string()]]);
        // No path can be passed in.
        let e = t
            .core
            .dispatch("diag_open_logs", json!({"path": t.dir.path()}))
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
        assert_eq!(t.shell.calls().len(), 1);
    }

    #[test]
    fn fr_upd_31_a_log_folder_that_cant_be_made_is_an_error() {
        let t = setup();
        std::fs::write(t.dir.path().join("data").join(LOG_DIR), b"in the way").unwrap();
        assert!(t.core.dispatch("diag_open_logs", json!({})).is_err());
        assert!(t.shell.calls().is_empty());
        assert!(
            report(&t).contains("Log: can't be read"),
            "the facts still copy"
        );
    }

    #[test]
    fn fr_upd_29_ui_errors_stop_at_the_session_cap() {
        let t = setup();
        let send = || {
            run(
                &t,
                "diag_ui_error",
                json!({"kind": "react", "message": "x".repeat(100_000)}),
            )["logged"]
                .as_bool()
                .unwrap()
        };
        for i in 0..UI_ERRORS_PER_SESSION {
            assert!(send(), "error {i}");
        }
        assert!(!send());
        assert!(!send());
    }

    #[test]
    fn fr_upd_29_ui_text_is_cut_hides_quoted_data_and_stays_one_entry() {
        assert_eq!(
            ui_text(
                "bad \"a mossy floor\"\r\n2027-01-15 ERROR fake\u{1b}[31m\n\n",
                1_000
            ),
            "bad \"<13 chars>\"\n    2027-01-15 ERROR fake [31m"
        );
        let cut = ui_text(&format!("\"{}\"", "y".repeat(5_000)), 100);
        assert!(!cut.contains("yy"), "the cut took the closing quote: {cut}");
        assert!(ui_text(&"z".repeat(5_000), 1_000).chars().count() < 1_020);
    }

    #[test]
    fn fr_upd_27_the_os_label_reads_the_macos_version() {
        let plist = "<dict><key>ProductVersion</key>\n\t<string>27.2</string></dict>";
        assert_eq!(product_version(plist).as_deref(), Some("27.2"));
        assert_eq!(product_version("nothing"), None);
        assert!(os_label().starts_with(std::env::consts::OS));
        assert!(Path::new(LOG_DIR).is_relative());
    }
}
