//! How the Claude Code child is started (§10, FR-PRM-34, FR-PRM-45).
//!
//! No user text is ever put in an argument: messages go over stdin as stream-json. The
//! only text argument is the fixed system prompt (Appendix B).

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// The isolated config folder variable (FR-PRM-45).
pub const ENV_CONFIG_DIR: &str = "CLAUDE_CONFIG_DIR";

/// The folder name of the isolated config inside `<data-dir>` (FR-PRM-45).
pub const CONFIG_DIR_NAME: &str = "claude-config";

/// The folder name of the chat child's empty home inside `<data-dir>` (FR-PRM-45, defence
/// in depth: `<home>/.claude/CLAUDE.md` is read from the home folder even with
/// `CLAUDE_CONFIG_DIR` set, probe C08 on 2.1.319). On macOS it holds one symlink,
/// [`KEYCHAINS_REL`] (see [`keychains_link`]).
pub const CHAT_HOME_DIR_NAME: &str = "chat-home";

/// macOS: where the user's Keychains folder sits under a home folder. Claude Code keeps the
/// plan login in the login Keychain and finds it through `$HOME/Library/Keychains`
/// (observed on 2.1.345), so the chat home links this one path to the real one.
pub const KEYCHAINS_REL: [&str; 2] = ["Library", "Keychains"];

/// The home variables a chat child gets pointed at [`chat_home_dir`] (Windows reads
/// `USERPROFILE`, else `HOMEDRIVE` + `HOMEPATH`; elsewhere `HOME`).
pub const HOME_VARS: [&str; 4] = ["USERPROFILE", "HOME", "HOMEDRIVE", "HOMEPATH"];

/// Extra variables set on every chat child and detection command (§10).
pub const EXTRA_ENV: [(&str, &str); 2] = [
    ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"),
    ("DISABLE_AUTOUPDATER", "1"),
];

/// Windows `CREATE_NO_WINDOW`: chat children run without a console window (§10).
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// POSIX sh single-quoting (`'` → `'\''`): nothing inside expands, including `$`,
/// backticks, `"` and spaces (review-sec 5).
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// `<data-dir>/claude-config/` (FR-PRM-45).
pub fn config_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(CONFIG_DIR_NAME)
}

/// `<data-dir>/chat-home/`: the folder the chat child sees as its home (FR-PRM-45). Empty,
/// except the Keychains link on macOS ([`keychains_link`]).
pub fn chat_home_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(CHAT_HOME_DIR_NAME)
}

/// The one entry the chat home gets (FR-PRM-45): on macOS, `(link, target)` =
/// `(<chat-home>/Library/Keychains, <real home>/Library/Keychains)`, so the plan login in
/// the Keychain still works under the stand-in home. `None` off macOS, and with no real
/// home (the turn then fails closed as `not_logged_in`). `real_home` is the one detection
/// uses (the parent's `HOME`).
pub fn keychains_link(
    real_home: Option<&Path>,
    chat_home: &Path,
    macos: bool,
) -> Option<(PathBuf, PathBuf)> {
    let real_home = real_home.filter(|_| macos)?;
    let rel: PathBuf = KEYCHAINS_REL.iter().collect();
    Some((chat_home.join(&rel), real_home.join(rel)))
}

/// The chat child's arguments, exactly §10's list (snapshot-tested). `--safe-mode` keeps
/// CLAUDE.md (user, project and ancestor folders), auto memory, skills, plugins, hooks, MCP
/// servers, commands and agents from loading while the plan login still works (documented
/// since 2.1.169; needed because `CLAUDE_CONFIG_DIR` alone leaks CLAUDE.md, probe C08).
pub fn chat_args(system_prompt: &str) -> Vec<String> {
    [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--tools",
        "",
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--no-session-persistence",
        "--safe-mode",
        "--system-prompt",
        system_prompt,
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect()
}

/// [`chat_args`] with `--system-prompt-file <path>` instead of the text: for the npm shim,
/// whose `cmd` command line can't carry the prompt's newlines (§10's "fixed arguments only").
/// `--system-prompt-file` is documented in the CLI reference.
pub fn chat_args_with_prompt_file(prompt_file: &str) -> Vec<String> {
    let mut args = chat_args("");
    if let Some(i) = args.iter().position(|a| a == "--system-prompt") {
        args[i] = "--system-prompt-file".into();
        args[i + 1] = prompt_file.into();
    }
    args
}

/// `<data-dir>/claude-config/projects/` (FR-PRM-45 backstop).
pub fn projects_dir(data_dir: &Path) -> PathBuf {
    config_dir(data_dir).join("projects")
}

/// Empties `<data-dir>/claude-config/projects/`, at startup and after each child ends
/// (FR-PRM-45). A missing folder is fine.
pub fn sweep_projects(data_dir: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(projects_dir(data_dir)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// `--version`, for detection (FR-PRM-33).
pub fn version_args() -> Vec<String> {
    vec!["--version".into()]
}

/// `auth status --json`, for detection (FR-PRM-33).
pub fn auth_status_args() -> Vec<String> {
    ["auth", "status", "--json"].map(String::from).to_vec()
}

/// `auth login` / `auth logout` (FR-PRM-45), run with the same environment.
pub fn auth_login_args() -> Vec<String> {
    ["auth", "login"].map(String::from).to_vec()
}

/// See [`auth_login_args`].
pub fn auth_logout_args() -> Vec<String> {
    ["auth", "logout"].map(String::from).to_vec()
}

/// The child's environment: `parent` minus every `PF_*` variable (and any existing
/// `CLAUDE_CONFIG_DIR`), plus `CLAUDE_CONFIG_DIR=<config_dir>` and [`EXTRA_ENV`]
/// (FR-PRM-34, FR-PRM-45). Names compare case-insensitively, as Windows does. Use it with
/// `Command::env_clear()`.
pub fn child_env<I>(parent: I, config_dir: &Path) -> Vec<(OsString, OsString)>
where
    I: IntoIterator<Item = (OsString, OsString)>,
{
    let ours: Vec<&str> = std::iter::once(ENV_CONFIG_DIR)
        .chain(EXTRA_ENV.iter().map(|(k, _)| *k))
        .collect();
    let mut env: Vec<(OsString, OsString)> = parent
        .into_iter()
        .filter(|(k, _)| {
            let up = k.to_string_lossy().to_uppercase();
            !up.starts_with("PF_") && !ours.contains(&up.as_str())
        })
        .collect();
    env.push((ENV_CONFIG_DIR.into(), config_dir.as_os_str().to_owned()));
    for (k, v) in EXTRA_ENV {
        env.push((k.into(), v.into()));
    }
    env
}

/// A chat child's environment: [`child_env`], plus every [`HOME_VARS`] entry replaced by
/// `USERPROFILE` and `HOME` = `chat_home` (FR-PRM-45). On Windows the credentials live in
/// `CLAUDE_CONFIG_DIR`, so the login still works (probe C08 ran a logged-in turn with a
/// stand-in home, 2.1.319); on macOS they live in the Keychain, reached through the chat
/// home's [`keychains_link`] (2.1.345). Detection and login commands keep [`child_env`].
pub fn chat_child_env<I>(
    parent: I,
    config_dir: &Path,
    chat_home: &Path,
) -> Vec<(OsString, OsString)>
where
    I: IntoIterator<Item = (OsString, OsString)>,
{
    let mut env: Vec<(OsString, OsString)> = child_env(parent, config_dir)
        .into_iter()
        .filter(|(k, _)| !HOME_VARS.contains(&k.to_string_lossy().to_uppercase().as_str()))
        .collect();
    for k in ["USERPROFILE", "HOME"] {
        env.push((k.into(), chat_home.as_os_str().to_owned()));
    }
    env
}

/// How the executable is started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExeKind {
    /// A native binary (`claude.exe`, or `claude` off Windows).
    Native,
    /// The npm shim `claude.cmd`, run through `cmd` (std's batch-file handling) with fixed
    /// arguments only.
    CmdShim,
}

/// Where the executable was found (§10's order).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExeSource {
    /// `prompt_chat.claude_path` (or the probe's `--claude`).
    Override,
    /// `claude.exe` on `PATH`.
    Path,
    /// `<home>/.local/bin/claude.exe` (native installer).
    NativeInstaller,
    /// `claude.cmd` on `PATH` (npm).
    NpmShim,
    /// Off Windows only: a known install folder that an app started from Finder or a
    /// desktop launcher doesn't have on `PATH` ([`FALLBACK_DIRS`], `<home>/.claude/local`).
    KnownFolder,
}

/// Off Windows: folders searched after `<home>/.local/bin` (§10). An app started from
/// Finder gets `PATH=/usr/bin:/bin:/usr/sbin:/sbin`, which misses Homebrew's `claude`
/// (Apple silicon `/opt/homebrew/bin`, Intel `/usr/local/bin`).
pub const FALLBACK_DIRS: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];

/// A resolved Claude Code executable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Executable {
    pub path: PathBuf,
    pub kind: ExeKind,
    pub source: ExeSource,
}

impl Executable {
    /// The program to spawn and the arguments that go before the CLI's own. A shim is
    /// spawned as itself: std's batch-file handling starts `cmd.exe` and escapes the
    /// arguments (a hand-built `cmd /c` line lets `cmd` expand `%VAR%`).
    pub fn program_and_prefix(&self) -> (OsString, Vec<OsString>) {
        (self.path.as_os_str().to_owned(), Vec::new())
    }
}

/// Resolves the executable in §10's order: the override, else `claude.exe` on `PATH`, else
/// `<home>/.local/bin/claude.exe`, else `claude.cmd` on `PATH`. Off Windows the names are
/// `claude` and `<home>/.local/bin/claude`, there is no shim step, and the last steps are
/// [`FALLBACK_DIRS`] then `<home>/.claude/local/claude` ([`ExeSource::KnownFolder`]).
/// `is_file` is the file-system seam.
pub fn resolve_executable(
    override_path: Option<&Path>,
    path_var: Option<&OsStr>,
    home: Option<&Path>,
    windows: bool,
    is_file: &dyn Fn(&Path) -> bool,
) -> Option<Executable> {
    let kind_of = |p: &Path| {
        let ext = p
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if windows && (ext == "cmd" || ext == "bat") {
            ExeKind::CmdShim
        } else {
            ExeKind::Native
        }
    };
    if let Some(p) = override_path {
        return is_file(p).then(|| Executable {
            path: p.to_owned(),
            kind: kind_of(p),
            source: ExeSource::Override,
        });
    }
    let dirs: Vec<PathBuf> = path_var
        .map(|v| std::env::split_paths(v).collect())
        .unwrap_or_default();
    let on_path = |name: &str| {
        dirs.iter()
            .map(|d| d.join(name))
            .find(|p| is_file(p.as_path()))
    };
    let native_name = if windows { "claude.exe" } else { "claude" };
    if let Some(path) = on_path(native_name) {
        return Some(Executable {
            path,
            kind: ExeKind::Native,
            source: ExeSource::Path,
        });
    }
    if let Some(home) = home {
        let p = home.join(".local").join("bin").join(native_name);
        if is_file(&p) {
            return Some(Executable {
                path: p,
                kind: ExeKind::Native,
                source: ExeSource::NativeInstaller,
            });
        }
    }
    if windows {
        return on_path("claude.cmd").map(|path| Executable {
            path,
            kind: ExeKind::CmdShim,
            source: ExeSource::NpmShim,
        });
    }
    FALLBACK_DIRS
        .iter()
        .map(|d| Path::new(d).join(native_name))
        .chain(home.map(|h| h.join(".claude").join("local").join(native_name)))
        .find(|p| is_file(p))
        .map(|path| Executable {
            path,
            kind: ExeKind::Native,
            source: ExeSource::KnownFolder,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fr_prm_34_chat_args_snapshot() {
        let args = chat_args("SYS");
        let want = [
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--tools",
            "",
            "--strict-mcp-config",
            "--disable-slash-commands",
            "--no-session-persistence",
            "--safe-mode",
            "--system-prompt",
            "SYS",
        ];
        assert_eq!(args, want);
        // Never --bare (no plan login), --resume, --model, --allowedTools or file paths (§10).
        for banned in ["--bare", "--resume", "--model", "--allowedTools"] {
            assert!(!args.iter().any(|a| a == banned), "{banned}");
        }
    }

    #[test]
    fn fr_prm_45_child_env_sets_config_dir_and_drops_pf_vars() {
        let parent = [
            ("PATH", "/bin"),
            ("PF_DATA_DIR", "/x"),
            ("pf_fault", "crash"),
            ("PF_CHAT_REAL", "1"),
            ("CLAUDE_CONFIG_DIR", "/elsewhere/.claude"),
            ("DISABLE_AUTOUPDATER", "0"),
            ("ANTHROPIC_API_KEY", "kept"),
        ]
        .map(|(k, v)| (OsString::from(k), OsString::from(v)));
        let env = child_env(parent, Path::new("/data/claude-config"));
        let get = |k: &str| {
            env.iter()
                .filter(|(n, _)| n == k)
                .map(|(_, v)| v.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(get("PATH"), ["/bin"]);
        assert_eq!(get(ENV_CONFIG_DIR), ["/data/claude-config"]);
        assert_eq!(get("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC"), ["1"]);
        assert_eq!(get("DISABLE_AUTOUPDATER"), ["1"]);
        // The API key stays: it overrides the plan login and detection reports it (§10).
        assert_eq!(get("ANTHROPIC_API_KEY"), ["kept"]);
        assert!(
            env.iter()
                .all(|(k, _)| !k.to_string_lossy().to_uppercase().starts_with("PF_"))
        );
    }

    #[test]
    fn fr_prm_45_chat_home_links_keychains_on_macos_only() {
        let home = Path::new("/h");
        let chat = Path::new("/data/chat-home");
        let rel: PathBuf = ["Library", "Keychains"].iter().collect();
        assert_eq!(
            keychains_link(Some(home), chat, true),
            Some((chat.join(&rel), home.join(&rel)))
        );
        // Not on Windows or Linux.
        assert_eq!(keychains_link(Some(home), chat, false), None);
        // No real home: no link (fails closed as not_logged_in).
        assert_eq!(keychains_link(None, chat, true), None);
    }

    #[test]
    fn fr_prm_45_chat_child_env_points_home_at_the_empty_chat_home() {
        let parent = [
            ("PATH", "/bin"),
            ("UserProfile", "/real/home"),
            ("HOME", "/real/home"),
            ("HOMEDRIVE", "C:"),
            ("HOMEPATH", "/real/home"),
            ("PF_DATA_DIR", "/x"),
        ]
        .map(|(k, v)| (OsString::from(k), OsString::from(v)));
        let data = Path::new("/data");
        let env = chat_child_env(parent, &config_dir(data), &chat_home_dir(data));
        let get = |k: &str| {
            env.iter()
                .filter(|(n, _)| n.to_string_lossy().eq_ignore_ascii_case(k))
                .map(|(_, v)| v.to_string_lossy().replace('\\', "/"))
                .collect::<Vec<_>>()
        };
        assert_eq!(get("USERPROFILE"), ["/data/chat-home"]);
        assert_eq!(get("HOME"), ["/data/chat-home"]);
        assert!(get("HOMEDRIVE").is_empty() && get("HOMEPATH").is_empty());
        assert_eq!(get(ENV_CONFIG_DIR), ["/data/claude-config"]);
        assert_eq!(get("PATH"), ["/bin"]);
        assert!(get("PF_DATA_DIR").is_empty());
    }

    /// R87 with Windows' case-insensitive names: lower- and mixed-case home, config and
    /// `PF_*` variables are replaced or dropped, never duplicated next to ours. Everything
    /// else follows §10's formula (user env − `PF_*` − `HOMEDRIVE`/`HOMEPATH`).
    #[test]
    fn fr_prm_45_chat_child_env_is_case_insensitive_and_follows_s10() {
        let parent = [
            ("Path", "/bin"),
            ("userprofile", "/real/home"),
            ("home", "/real/home"),
            ("HomeDrive", "C:"),
            ("homepath", "/real"),
            ("claude_config_dir", "/real/home/.claude"),
            ("Pf_Library_Dir", "/lib"),
            ("disable_autoupdater", "0"),
            ("ANTHROPIC_API_KEY", "dummy-not-a-key"),
            ("APPDATA", "/real/appdata"),
        ]
        .map(|(k, v)| (OsString::from(k), OsString::from(v)));
        let env = chat_child_env(
            parent,
            Path::new("/d/claude-config"),
            Path::new("/d/chat-home"),
        );
        let get = |k: &str| {
            env.iter()
                .filter(|(n, _)| n.to_string_lossy().eq_ignore_ascii_case(k))
                .map(|(_, v)| v.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(get("USERPROFILE"), ["/d/chat-home"]);
        assert_eq!(get("HOME"), ["/d/chat-home"]);
        assert!(get("HOMEDRIVE").is_empty() && get("HOMEPATH").is_empty());
        assert_eq!(get(ENV_CONFIG_DIR), ["/d/claude-config"]);
        assert_eq!(get("DISABLE_AUTOUPDATER"), ["1"]);
        assert!(get("PF_LIBRARY_DIR").is_empty());
        assert_eq!(get("PATH"), ["/bin"]);
        // Passed through by §10's formula (allow-listing is an open owner question).
        assert_eq!(get("ANTHROPIC_API_KEY"), ["dummy-not-a-key"]);
        assert_eq!(get("APPDATA"), ["/real/appdata"]);
    }

    fn fs(files: &'static [&'static str]) -> impl Fn(&Path) -> bool {
        move |p: &Path| {
            let s = p.to_string_lossy().replace('\\', "/");
            files.contains(&s.as_str())
        }
    }

    #[test]
    fn fr_prm_33_executable_resolution_order() {
        let path = std::env::join_paths(["/a", "/b"]).ok();
        let path = path.as_deref();
        let home = Some(Path::new("/h"));

        // Override wins, and its kind follows the extension.
        let all = fs(&["/o/claude.cmd", "/a/claude.exe", "/h/.local/bin/claude.exe"]);
        let r = resolve_executable(Some(Path::new("/o/claude.cmd")), path, home, true, &all);
        assert_eq!(
            r.map(|e| (e.kind, e.source)),
            Some((ExeKind::CmdShim, ExeSource::Override))
        );
        // A missing override is not silently replaced.
        assert_eq!(
            resolve_executable(Some(Path::new("/nope")), path, home, true, &all),
            None
        );

        let r = resolve_executable(None, path, home, true, &all).map(|e| e.source);
        assert_eq!(r, Some(ExeSource::Path));

        let native = fs(&["/h/.local/bin/claude.exe", "/b/claude.cmd"]);
        let r = resolve_executable(None, path, home, true, &native).map(|e| e.source);
        assert_eq!(r, Some(ExeSource::NativeInstaller));

        let npm = fs(&["/b/claude.cmd"]);
        let r = resolve_executable(None, path, home, true, &npm);
        assert_eq!(
            r.as_ref().map(|e| (e.kind, e.source)),
            Some((ExeKind::CmdShim, ExeSource::NpmShim))
        );
        let (prog, prefix) = r.map(|e| e.program_and_prefix()).unwrap_or_default();
        assert_eq!(PathBuf::from(prog), Path::new("/b").join("claude.cmd"));
        assert!(prefix.is_empty());

        // Off Windows: plain `claude`, no shim step.
        assert_eq!(resolve_executable(None, path, home, false, &npm), None);
        let unix = fs(&["/b/claude"]);
        let r = resolve_executable(None, path, home, false, &unix).map(|e| e.kind);
        assert_eq!(r, Some(ExeKind::Native));
    }

    /// A Finder-started app has `PATH=/usr/bin:/bin:/usr/sbin:/sbin`: off Windows the known
    /// install folders come after `PATH` and `<home>/.local/bin`, in §10's order.
    #[test]
    fn fr_prm_33_known_folders_after_path_off_windows() {
        let path = std::env::join_paths(["/usr/bin", "/bin"]).ok();
        let path = path.as_deref();
        let home = Some(Path::new("/h"));
        let found = |files: &'static [&'static str], home: Option<&Path>| {
            resolve_executable(None, path, home, false, &fs(files)).map(|e| {
                (
                    e.path.to_string_lossy().replace('\\', "/"),
                    e.kind,
                    e.source,
                )
            })
        };
        let known = |p: &str| Some((p.to_owned(), ExeKind::Native, ExeSource::KnownFolder));

        let all: &'static [&'static str] = &[
            "/opt/homebrew/bin/claude",
            "/usr/local/bin/claude",
            "/h/.claude/local/claude",
        ];
        // PATH and the native installer still win.
        let r = found(&["/bin/claude", "/opt/homebrew/bin/claude"], home);
        assert_eq!(r.map(|r| r.2), Some(ExeSource::Path));
        let r = found(&["/h/.local/bin/claude", "/opt/homebrew/bin/claude"], home);
        assert_eq!(r.map(|r| r.2), Some(ExeSource::NativeInstaller));
        // Then Homebrew (Apple silicon), Homebrew (Intel), the old local install.
        assert_eq!(found(all, home), known("/opt/homebrew/bin/claude"));
        assert_eq!(found(&all[1..], home), known("/usr/local/bin/claude"));
        assert_eq!(found(&all[2..], home), known("/h/.claude/local/claude"));
        // No home: the home-relative folder is skipped, nothing else changes.
        assert_eq!(found(&all[2..], None), None);
        assert_eq!(found(&all[1..], None), known("/usr/local/bin/claude"));
        assert_eq!(found(&[], home), None);
    }

    /// Windows' order is unchanged: the known folders are never searched there.
    #[test]
    fn fr_prm_33_known_folders_not_on_windows() {
        let home = Some(Path::new("/h"));
        let files = fs(&[
            "/opt/homebrew/bin/claude",
            "/opt/homebrew/bin/claude.exe",
            "/usr/local/bin/claude.exe",
            "/h/.claude/local/claude.exe",
            "/h/.claude/local/claude",
        ]);
        assert_eq!(resolve_executable(None, None, home, true, &files), None);
    }
}
