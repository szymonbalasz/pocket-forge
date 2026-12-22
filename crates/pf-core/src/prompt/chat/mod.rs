//! The prompt chat core (PRM slice 5, spec Part B): consent (FR-PRM-20), detection with a 60 s
//! cache (FR-PRM-33), the live context published by the visible tab (FR-PRM-23/43), the thread
//! (FR-PRM-22), send / cancel / insert (FR-PRM-27..29), image limits and re-sending
//! (FR-PRM-25), sessions (FR-PRM-35) and the events. Nothing here calls the provider
//! (FR-PRM-31).
//!
//! **Locks.** Chat state lives in [`ChatRuntime`], beside the core's state lock: `rt` (status
//! cache, published contexts, the running turn), `session` (the backend session; a turn holds it
//! while it runs) and `thread_io` (read-modify-write of the thread file). A turn runs on its own
//! thread and never takes the core's state lock. Nothing waits for `session` while holding `rt`:
//! ending a session cancels the running turn first, so the wait is short.

pub mod brief;
pub mod history;
pub mod message;
pub mod overview;
pub mod project_context;
pub mod replay;
pub mod thread;

#[cfg(test)]
mod project_tests;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use pf_chat::backend::{
    BackendMode, CancelHandle, ChatBackend, ChatSession, SessionOptions, TurnEvent, TurnImage,
    TurnInput, TurnOutcome,
};
use pf_chat::claude_code::{ClaudeCodeBackend, ClaudeCodeConfig};
use pf_chat::error::{ChatError, ChatErrorKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ulid::Ulid;

use crate::context::Context;
use crate::core::{Command, Core, Validate};
use crate::error::{CoreError, CoreResult, ErrorCode};
use crate::prompt::context::{ChatContextSource, ChatHost, ChatImage, limit_images};
use crate::settings::{self, ChatConsent, ChatDock, DOCK_MAX, DOCK_MIN, PromptChatSettings};
use crate::time::Timestamp;
use thread::{
    Proposal, Role, SentImageRecord, Thread, Turn, TurnContext, TurnError, TurnState, TurnUsage,
};

/// Appendix C's version. A higher one asks for consent again (FR-PRM-20). 2 since #77: the
/// notice names the overview, the edit list, the brief and the replay (R146).
pub const NOTICE_VERSION: u32 = 2;
/// FR-PRM-33: detection is cached this long.
pub const STATUS_TTL_MS: i64 = 60_000;
/// `prm_chat_send`'s text limit.
pub const MAX_TEXT_CHARS: usize = 8000;

pub const EVENT_DELTA: &str = "prm:chat-delta";
pub const EVENT_TURN: &str = "prm:chat-turn";
pub const EVENT_STATUS: &str = "prm:chat-status";
pub const EVENT_INSERT: &str = "prm:insert";
/// BL-41: the open project or its attached host changed: `{project_id | null, host | null}`.
/// The chat panel follows it.
pub const EVENT_CONTEXT: &str = "prm:chat-context";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------- backend status

/// `prm_chat_status.backend`: `not_checked`, `ok{…}` or an FR-PRM-37 error.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum BackendStatus {
    NotChecked,
    Ok {
        version: String,
        auth_method: Option<String>,
        plan: Option<String>,
        /// FR-PRM-38: plan usage, not billed per call.
        notional: bool,
    },
    Error {
        #[serde(flatten)]
        error: ChatError,
    },
}

/// A backend error as a core error with the same code (FR-PRM-37); `detail` holds the whole
/// error (message, fix, the scrubbed detail). Never written to a project.
pub fn core_error(e: &ChatError) -> CoreError {
    let code = match e.kind {
        ChatErrorKind::NotInstalled => ErrorCode::NotInstalled,
        ChatErrorKind::VersionUnsupported { .. } => ErrorCode::VersionUnsupported,
        ChatErrorKind::IsolationUnavailable => ErrorCode::IsolationUnavailable,
        ChatErrorKind::NotLoggedIn => ErrorCode::NotLoggedIn,
        ChatErrorKind::UsageLimit => ErrorCode::UsageLimit,
        ChatErrorKind::Offline => ErrorCode::Offline,
        ChatErrorKind::Timeout => ErrorCode::Timeout,
        ChatErrorKind::BackendCrashed { .. } => ErrorCode::BackendCrashed,
        ChatErrorKind::StreamMalformed => ErrorCode::StreamMalformed,
        ChatErrorKind::BackendError => ErrorCode::BackendError,
        ChatErrorKind::ConsoleUnavailable => ErrorCode::ConsoleUnavailable,
    };
    CoreError::new(code, e.message.clone())
        .with_detail(serde_json::to_value(e).unwrap_or(Value::Null))
}

fn turn_error(e: &ChatError) -> TurnError {
    TurnError {
        code: e.code().to_owned(),
        message: e.message.clone(),
        fix: Some(e.fix.clone()),
    }
}

// ---------------------------------------------------------------- runtime

struct Running {
    turn_id: Ulid,
    /// The user turn the reply answers: also `pending` while the turn runs (M2).
    user_turn_id: Ulid,
    project_id: Ulid,
    cancel: CancelHandle,
    /// The turn's project closed while it ran (code review 7): the turn keeps nothing in
    /// memory and a send still building stops before it opens a session.
    project_closed: bool,
}

impl Rt {
    /// The host whose prompt block is attached for `project_id`: the latest published.
    fn current_host(&self, project_id: Ulid) -> Option<ChatHost> {
        self.contexts
            .iter()
            .filter(|((p, _), _)| *p == project_id)
            .max_by_key(|(_, (seq, _))| *seq)
            .map(|((_, h), _)| *h)
    }
}

#[derive(Default)]
struct Rt {
    status: Option<(Timestamp, BackendStatus)>,
    /// `(project, host)` → (publish order, input) (FR-PRM-23).
    contexts: HashMap<(Ulid, ChatHost), (u64, Value)>,
    seq: u64,
    running: Option<Running>,
    /// §7 / R94: a read-only project's thread lives here (nothing is written); so does a
    /// writable project's while its thread file can't be written (locked, §11).
    memory: Option<MemoryThread>,
    /// FR-PRJ-56: the open project's folder is being renamed to this one. A turn stopped by
    /// the rename ends in its thread there, not in the folder it was sent from.
    moving: Option<(Ulid, PathBuf)>,
}

impl Rt {
    /// The project's memory thread and its unsaved turn ids, if any.
    fn memory_of(&self, project_id: Ulid) -> Option<(Thread, Vec<Ulid>)> {
        self.memory
            .as_ref()
            .filter(|m| m.project_id == project_id)
            .map(|m| (m.thread.clone(), m.unsaved.clone()))
    }
}

/// A thread kept in memory: the file's turns (if any) plus the turns sent since, which are
/// shown "not saved". A read-only project's (§7, R94), or a writable project's after its
/// thread file couldn't be written (§11 "locked → the turn still runs, not saved"; the next
/// successful save writes it all and drops it). Dropped when the project closes.
struct MemoryThread {
    project_id: Ulid,
    thread: Thread,
    unsaved: Vec<Ulid>,
}

struct SessionEntry {
    project_id: Ulid,
    first_host: ChatHost,
    session: Box<dyn ChatSession>,
    /// FR-PRM-25: `(image id, content hash)` pairs this session has received.
    received: HashSet<(String, String)>,
}

/// A test-only hook run at a named point of a command (races made deterministic).
#[cfg(test)]
pub(crate) type TestHook = Box<dyn FnOnce(&Core) + Send>;

/// The chat's memory: one per core (see the module docs for the locks).
#[derive(Default)]
pub struct ChatRuntime {
    rt: Arc<Mutex<Rt>>,
    session: Arc<Mutex<Option<SessionEntry>>>,
    thread_io: Arc<Mutex<()>>,
    /// The `[Project]` block's caches: edit log and overview per head revision (#77).
    pub(crate) project_cache: project_context::ProjectCache,
    #[cfg(test)]
    pub(crate) hooks: Mutex<HashMap<&'static str, TestHook>>,
}

/// Runs the test hook set for `point`, if any.
#[cfg(test)]
fn test_hook(core: &Core, point: &'static str) {
    let hook = lock(&core.chat.hooks).remove(point);
    if let Some(h) = hook {
        h(core);
    }
}

#[cfg(not(test))]
#[inline(always)]
fn test_hook(_: &Core, _: &'static str) {}

impl std::fmt::Debug for ChatRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let rt = lock(&self.rt);
        f.debug_struct("ChatRuntime")
            .field("contexts", &rt.contexts.len())
            .field("running", &rt.running.as_ref().map(|r| r.turn_id))
            .finish_non_exhaustive()
    }
}

impl ChatRuntime {
    /// Ends the backend session (FR-PRM-35): the running turn is canceled first, then the
    /// child closes. The next turn starts a fresh session.
    pub fn end_session(&self) {
        let cancel = lock(&self.rt).running.as_ref().map(|r| r.cancel.clone());
        if let Some(c) = cancel {
            c.cancel();
        }
        let entry = lock(&self.session).take();
        if let Some(mut e) = entry {
            e.session.close();
        }
    }

    /// The asset project closed or another one opened: its contexts go, and its session ends
    /// (FR-PRM-35). A running turn finishes into its own thread file (§11); a send still
    /// building its context is stopped here, under the same lock it commits under, so it
    /// never opens a session or keeps a memory thread for the closed project.
    pub fn on_project_close(&self, project_id: Ulid) {
        self.project_cache.clear();
        self.release_project(project_id, None);
    }

    /// The open project's folder is being renamed or moved (FR-PRJ-56, 57): as a close, its
    /// session ends and a running turn is stopped, since both write to the old folder. The
    /// project is the same one, so what the chat holds for it stays (R111): the published
    /// contexts (the UI publishes them only when they change) and the memory thread, the only
    /// copy of a read-only project's thread. The stopped turn ends in that thread; a writable
    /// project's, which can't be written to the old folder any more, is kept in memory until
    /// the next save.
    /// `to` is the folder's new path (a rename), or `None` (a delete: it goes to the trash).
    pub fn on_project_moving(&self, project_id: Ulid, to: Option<&Path>) {
        self.release_project(project_id, Some(to));
    }

    /// The folder didn't move after all (FR-PRJ-56: the rename failed): the project is where it
    /// was.
    pub fn on_project_not_moved(&self, project_id: Ulid) {
        let mut rt = lock(&self.rt);
        if rt.moving.as_ref().is_some_and(|(p, _)| *p == project_id) {
            rt.moving = None;
        }
    }

    fn release_project(&self, project_id: Ulid, moving: Option<Option<&Path>>) {
        let running = {
            let mut rt = lock(&self.rt);
            rt.moving = moving.flatten().map(|to| (project_id, to.to_path_buf()));
            let moving = moving.is_some();
            if !moving {
                rt.contexts.retain(|(p, _), _| *p != project_id);
                if rt
                    .memory
                    .as_ref()
                    .is_some_and(|m| m.project_id == project_id)
                {
                    rt.memory = None;
                }
            }
            if let Some(r) = rt.running.as_mut().filter(|r| r.project_id == project_id) {
                r.project_closed = !moving;
                r.cancel.cancel();
            }
            rt.running.as_ref().map(|r| r.project_id)
        };
        // Called under the core's state lock: the session ends without waiting for the
        // stopped turn or the child (code review 14). Another project's turn keeps its own.
        if running.is_none_or(|p| p == project_id) {
            self.close_detached(Some(project_id));
        }
    }

    /// FR-PRM-35 without waiting (code review 14: never block the main thread):
    /// the running turn is canceled, and the session ends on its own thread.
    pub fn end_session_in_background(&self) {
        let cancel = lock(&self.rt).running.as_ref().map(|r| r.cancel.clone());
        if let Some(c) = cancel {
            c.cancel();
        }
        self.close_detached(None);
    }

    /// R109: the app quits. The running turn is canceled and given up to `within` to finish
    /// into its thread ("Stopped.", R103), then the session closes here, before the process
    /// ends. Never call it on the main thread: it
    /// waits for the turn and the child.
    pub fn shutdown(&self, within: Duration) {
        let deadline = Instant::now() + within;
        let cancel = lock(&self.rt).running.as_ref().map(|r| r.cancel.clone());
        if let Some(c) = cancel {
            c.cancel();
        }
        while lock(&self.rt).running.is_some() {
            if Instant::now() >= deadline {
                tracing::warn!("the chat turn didn't stop before the quit");
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let entry = loop {
            match self.session.try_lock() {
                Ok(mut slot) => break slot.take(),
                Err(TryLockError::Poisoned(e)) => break e.into_inner().take(),
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(TryLockError::WouldBlock) => {
                    tracing::warn!("the chat session wasn't closed before the quit");
                    return;
                }
            }
        };
        if let Some(mut e) = entry {
            e.session.close();
        }
    }

    /// Takes the session (`only`: just that project's) out of its slot and closes it on its
    /// own thread. A free slot is emptied now; a slot a stopping turn still holds is emptied
    /// as soon as the turn lets go.
    fn close_detached(&self, only: Option<Ulid>) {
        let matches = move |e: &SessionEntry| only.is_none_or(|p| e.project_id == p);
        let mut slot = match self.session.try_lock() {
            Ok(slot) => slot,
            Err(TryLockError::Poisoned(e)) => e.into_inner(),
            Err(TryLockError::WouldBlock) => {
                let session = self.session.clone();
                let waited = std::thread::Builder::new()
                    .name("pf-chat-close".into())
                    .spawn(move || {
                        let entry = {
                            let mut slot = lock(&session);
                            slot.take_if(|e| matches(e))
                        };
                        if let Some(mut e) = entry {
                            e.session.close();
                        }
                    });
                if let Err(e) = waited {
                    tracing::warn!(error = %e, "the chat session isn't closed until the next turn");
                }
                return;
            }
        };
        let entry = slot.take_if(|e| matches(e));
        drop(slot);
        if let Some(mut e) = entry {
            let closing = std::thread::Builder::new()
                .name("pf-chat-close".into())
                .spawn(move || e.session.close());
            if let Err(e) = closing {
                tracing::warn!(error = %e, "the chat session wasn't closed cleanly");
            }
        }
    }

    /// BL-41: tells the chat panel which project is open (`None`: none) and its host.
    pub fn notify_project(&self, ctx: &Context, project_id: Option<Ulid>) {
        let host = project_id.and_then(|p| lock(&self.rt).current_host(p));
        emit_context(ctx, project_id, host);
    }

    fn clear_status(&self) {
        lock(&self.rt).status = None;
    }

    /// True while a session is open (tests, the panel's "New session" note).
    pub fn has_session(&self) -> bool {
        self.session.try_lock().map(|s| s.is_some()).unwrap_or(true)
    }

    /// The running turn, if any.
    pub fn running_turn(&self) -> Option<Ulid> {
        lock(&self.rt).running.as_ref().map(|r| r.turn_id)
    }

    /// The turns the runtime owns now (the running reply and its user turn): a reload keeps
    /// them `pending` instead of `interrupted` (§11, M2).
    fn live_turns(&self) -> Vec<Ulid> {
        lock(&self.rt)
            .running
            .as_ref()
            .map(|r| vec![r.turn_id, r.user_turn_id])
            .unwrap_or_default()
    }
}

/// `prm:chat-status` with the whole status after a settings, consent, login or case change, so
/// Settings and the chat panel follow it without a refocus (L2, L6).
fn emit_status(core: &Core, st: &ChatStatus) {
    core.ctx.emit(
        EVENT_STATUS,
        serde_json::to_value(st).unwrap_or(Value::Null),
    );
}

fn emit_context(ctx: &Context, project_id: Option<Ulid>, host: Option<ChatHost>) {
    ctx.emit(
        EVENT_CONTEXT,
        json!({ "project_id": project_id, "host": host }),
    );
}

/// At startup (§11): turn image folders and Claude Code's `projects/` are emptied.
pub fn sweep_startup(ctx: &Context) {
    let chat = ctx.data_dir.join("chat");
    for e in std::fs::read_dir(&chat).into_iter().flatten().flatten() {
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
    let _ = pf_chat::invocation::sweep_projects(&ctx.data_dir);
}

fn consented(c: &PromptChatSettings) -> bool {
    c.consent
        .as_ref()
        .is_some_and(|c| c.notice_version >= NOTICE_VERSION)
}

/// The backend for this use: the shared fake, or a Claude Code adapter with the current
/// `claude_path` (FR-PRM-32).
fn backend(core: &Core, chat: &PromptChatSettings) -> Arc<dyn ChatBackend> {
    let seams = &core.ctx.chat;
    match seams.mode {
        BackendMode::Fake => seams.fake.clone(),
        BackendMode::ClaudeCode => Arc::new(
            ClaudeCodeBackend::new(
                ClaudeCodeConfig {
                    data_dir: core.ctx.data_dir.clone(),
                    claude_path: usable_claude_path(chat),
                    parent_env: seams.parent_env.clone(),
                    windows: cfg!(windows),
                    macos: cfg!(target_os = "macos"),
                },
                seams.spawner.clone(),
                seams.clock.clone(),
            )
            .with_budget(seams.budget),
        ),
    }
}

/// The saved `claude_path` when it passes R96's rule. A path saved before that rule (or edited
/// into settings.json by hand) is checked on every use too, and ignored when it fails.
fn usable_claude_path(chat: &PromptChatSettings) -> Option<PathBuf> {
    let p = chat.claude_path.as_deref()?;
    check_claude_path(p).ok()?;
    Some(PathBuf::from(p.trim()))
}

/// Why the saved `claude_path` is ignored, for Settings (R96): `None` when it is unset or valid.
fn claude_path_issue(chat: &PromptChatSettings) -> Option<String> {
    let e = check_claude_path(chat.claude_path.as_deref()?).err()?;
    Some(format!(
        "The saved Claude Code path is ignored ({}); looking for claude on PATH instead. Clear or fix it below.",
        e.message
    ))
}

fn backend_name(mode: BackendMode) -> &'static str {
    match mode {
        BackendMode::Fake => "fake",
        BackendMode::ClaudeCode => "claude-code",
    }
}

/// FR-PRM-33: the cached detection, or a fresh one (only called after consent).
fn detection(core: &Core, chat: &PromptChatSettings, refresh: bool) -> BackendStatus {
    let now = core.ctx.now();
    if !refresh
        && let Some((at, st)) = &lock(&core.chat.rt).status
        && now.millis() - at.millis() < STATUS_TTL_MS
    {
        return st.clone();
    }
    let st = match backend(core, chat).detect() {
        Ok(ok) => BackendStatus::Ok {
            notional: ok.notional(),
            version: ok.version,
            auth_method: ok.auth_method,
            plan: ok.plan,
        },
        Err(error) => BackendStatus::Error { error },
    };
    let old = lock(&core.chat.rt).status.replace((now, st.clone()));
    if old.map(|(_, o)| o) != Some(st.clone()) {
        core.ctx.emit(EVENT_STATUS, json!({ "backend": &st }));
    }
    st
}

/// `prm_chat_status`'s output.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChatStatus {
    pub enabled: bool,
    /// The current notice is accepted (FR-PRM-20).
    pub consent: bool,
    pub notice_version: u32,
    pub mode: BackendMode,
    pub backend: BackendStatus,
    /// The fake backend's case (fake mode only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fake_case: Option<String>,
    /// The login command shown for copying in Settings (FR-PRM-45); after consent only, and
    /// `null` in fake mode or when Claude Code isn't found.
    pub login_command: Option<String>,
    /// The Claude Code path override (Settings).
    pub claude_path: Option<String>,
    /// Why the saved `claude_path` is ignored (R96), or `null` when it is unset or valid.
    pub claude_path_issue: Option<String>,
    /// The chat dock: open or closed and its width (FR-PRM-21, #61).
    pub dock: ChatDock,
}

/// FR-PRM-20/33: no process before consent or while off, not even detection.
pub fn status(core: &Core, refresh: bool) -> ChatStatus {
    let chat = core.state().settings.prompt_chat.clone();
    let mode = core.ctx.chat.mode;
    let backend = if consented(&chat) && chat.enabled {
        detection(core, &chat, refresh)
    } else {
        BackendStatus::NotChecked
    };
    ChatStatus {
        enabled: chat.enabled,
        consent: consented(&chat),
        notice_version: NOTICE_VERSION,
        mode,
        backend,
        fake_case: (mode == BackendMode::Fake).then(|| core.ctx.chat.fake.case().to_string()),
        login_command: if consented(&chat) {
            login_copy_text(core).ok().flatten()
        } else {
            None
        },
        claude_path: chat.claude_path.clone(),
        claude_path_issue: claude_path_issue(&chat),
        dock: chat.dock.unwrap_or_default(),
    }
}

/// [`status`] without starting anything: the cached detection (or `not_checked`) and no login
/// command.
fn status_without_process(core: &Core) -> ChatStatus {
    let chat = core.state().settings.prompt_chat.clone();
    let mode = core.ctx.chat.mode;
    let backend = match &lock(&core.chat.rt).status {
        Some((_, st)) if consented(&chat) && chat.enabled => st.clone(),
        _ => BackendStatus::NotChecked,
    };
    ChatStatus {
        enabled: chat.enabled,
        consent: consented(&chat),
        notice_version: NOTICE_VERSION,
        mode,
        backend,
        fake_case: (mode == BackendMode::Fake).then(|| core.ctx.chat.fake.case().to_string()),
        login_command: None,
        claude_path: chat.claude_path.clone(),
        claude_path_issue: claude_path_issue(&chat),
        dock: chat.dock.unwrap_or_default(),
    }
}

/// What a send needs from detection.
struct Ready {
    notional: bool,
}

fn require_ready(core: &Core) -> CoreResult<(PromptChatSettings, Ready)> {
    let chat = core.state().settings.prompt_chat.clone();
    if !consented(&chat) {
        return Err(CoreError::new(
            ErrorCode::ConsentRequired,
            "accept the prompt chat's privacy notice first",
        ));
    }
    if !chat.enabled {
        return Err(CoreError::new(
            ErrorCode::ChatDisabled,
            "the prompt chat is off in Settings",
        ));
    }
    match detection(core, &chat, false) {
        BackendStatus::Ok { notional, .. } => Ok((chat, Ready { notional })),
        BackendStatus::Error { error } => Err(core_error(&error)),
        BackendStatus::NotChecked => Err(CoreError::new(
            ErrorCode::ChatDisabled,
            "the prompt chat is off in Settings",
        )),
    }
}

/// The Tauri layer's `prm_chat_login` (FR-PRM-40/45): opens the login console.
pub fn open_login_console(core: &Core) -> CoreResult<()> {
    let chat = core.state().settings.prompt_chat.clone();
    if !consented(&chat) {
        return Err(CoreError::new(
            ErrorCode::ConsentRequired,
            "accept the prompt chat's privacy notice first",
        ));
    }
    core.chat.clear_status();
    backend(core, &chat)
        .open_login_console()
        .map_err(|e| core_error(&e))
}

/// The login command shown for copying (FR-PRM-45); `None` in fake mode.
pub fn login_copy_text(core: &Core) -> CoreResult<Option<String>> {
    let chat = core.state().settings.prompt_chat.clone();
    backend(core, &chat)
        .login_command()
        .map(|c| c.map(|c| c.copy_text))
        .map_err(|e| core_error(&e))
}

fn source(host: ChatHost) -> &'static dyn ChatContextSource {
    match host {
        ChatHost::Rgn => &crate::region_edit::chat::RgnChatContext,
        ChatHost::Gen => &crate::generate::chat::GenContextSource,
    }
}

/// The open project's folder and read-only flag, or `no_project`.
fn open_project(core: &Core, project_id: Ulid) -> CoreResult<(PathBuf, bool)> {
    let state = core.state();
    let p = state
        .project
        .as_ref()
        .filter(|p| p.manifest.project_id == project_id)
        .ok_or_else(|| CoreError::new(ErrorCode::NoProject, "that asset project is not open"))?;
    Ok((p.dir.clone(), p.read_only.is_some()))
}

fn no_prompt_block(host: Option<ChatHost>) -> CoreError {
    let message = match host {
        None => "open the Generate panel to chat about this project".to_owned(),
        Some(h) => format!("switch to the {} tab to insert", message::host_label(h)),
    };
    CoreError::new(ErrorCode::NoPromptBlock, message)
}

// ---------------------------------------------------------------- commands

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusInput {
    /// Re-detect now (panel open, window focus, Recheck), ignoring the 60 s cache.
    #[serde(default)]
    pub refresh: bool,
    /// Start nothing: the cached detection (or `not_checked`). The dock's state at startup
    /// (#61) is read this way.
    #[serde(default)]
    pub cached: bool,
}

impl Validate for StatusInput {}

/// `prm_chat_status` (FR-PRM-20/33).
pub struct PrmChatStatus;

impl Command for PrmChatStatus {
    const NAME: &'static str = "prm_chat_status";
    type Input = StatusInput;
    type Output = ChatStatus;

    fn run(core: &Core, input: StatusInput) -> CoreResult<ChatStatus> {
        if input.cached && !input.refresh {
            return Ok(status_without_process(core));
        }
        Ok(status(core, input.refresh))
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConsentInput {
    pub accept: bool,
}

impl Validate for ConsentInput {}

/// `prm_chat_consent` (FR-PRM-20): accepting stores the consent and turns the chat on; "Not
/// now" changes nothing and starts nothing.
pub struct PrmChatConsent;

impl Command for PrmChatConsent {
    const NAME: &'static str = "prm_chat_consent";
    type Input = ConsentInput;
    type Output = ChatStatus;

    fn run(core: &Core, input: ConsentInput) -> CoreResult<ChatStatus> {
        if input.accept {
            let mut state = core.state();
            let mut next = state.settings.clone();
            next.prompt_chat.consent = Some(ChatConsent {
                accepted_at: core.ctx.now(),
                notice_version: NOTICE_VERSION,
            });
            next.prompt_chat.enabled = true;
            settings::save(&core.ctx, &next)?;
            state.settings = next;
            drop(state);
            let st = status(core, false);
            emit_status(core, &st);
            return Ok(st);
        }
        Ok(status(core, false))
    }
}

/// `Some(None)` clears a nullable field; absent leaves it.
fn nullable<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatSettingsInput {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default, deserialize_with = "nullable")]
    pub claude_path: Option<Option<String>>,
    #[serde(default)]
    pub dock: Option<DockInput>,
}

/// `prm_chat_settings_put.dock` (#61): what changed; the rest is kept.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DockInput {
    #[serde(default)]
    pub open: Option<bool>,
    #[serde(default)]
    pub width: Option<u32>,
    /// #77 (FR-PRM-53): the brief section is expanded.
    #[serde(default)]
    pub brief_open: Option<bool>,
}

/// R96: the file names `prompt_chat.claude_path` may end in (any case).
pub const CLAUDE_FILE_NAMES: [&str; 3] = ["claude", "claude.exe", "claude.cmd"];

/// R96: a set `claude_path` is absolute (a relative one would resolve against the app's
/// working folder) and names the Claude Code executable itself, so no other program or script
/// can be put in its place. Blank clears the setting.
pub(crate) fn check_claude_path(p: &str) -> CoreResult<()> {
    let p = p.trim();
    if p.is_empty() {
        return Ok(());
    }
    if p.chars().count() > 1024 {
        return Err(CoreError::invalid("claude_path", "the path is too long"));
    }
    let path = Path::new(p);
    let named = path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| CLAUDE_FILE_NAMES.iter().any(|c| n.eq_ignore_ascii_case(c)));
    if !named {
        return Err(CoreError::invalid(
            "claude_path",
            if cfg!(target_os = "macos") {
                "the path must end in claude"
            } else {
                "the path must end in claude.exe, claude.cmd or claude"
            },
        ));
    }
    if !path.is_absolute() {
        return Err(CoreError::invalid(
            "claude_path",
            "use the full path to it, not a relative one",
        ));
    }
    Ok(())
}

impl Validate for ChatSettingsInput {
    fn validate(&self) -> CoreResult<()> {
        if let Some(Some(p)) = &self.claude_path {
            check_claude_path(p)?;
        }
        if let Some(w) = self.dock.and_then(|d| d.width)
            && !(DOCK_MIN..=DOCK_MAX).contains(&w)
        {
            return Err(CoreError::invalid(
                "dock",
                format!("the chat dock is {DOCK_MIN}–{DOCK_MAX} px wide (FR-PRM-21)"),
            ));
        }
        Ok(())
    }
}

/// `prm_chat_settings_put`: Settings → Prompt chat (on/off, the Claude Code path) and the
/// dock's remembered state (#61). Consent is never set here. Turning the chat off ends any running
/// process and keeps the thread (FR-PRM-20).
pub struct PrmChatSettingsPut;

impl Command for PrmChatSettingsPut {
    const NAME: &'static str = "prm_chat_settings_put";
    type Input = ChatSettingsInput;
    type Output = ChatStatus;

    fn run(core: &Core, input: ChatSettingsInput) -> CoreResult<ChatStatus> {
        // The dock's state alone (a toggle, a resize): nothing to detect or announce.
        let dock_only = input.enabled.is_none() && input.claude_path.is_none();
        let (turned_off, path_changed) = {
            let mut state = core.state();
            let mut next = state.settings.clone();
            let c = &mut next.prompt_chat;
            let was_on = c.enabled;
            let old_path = c.claude_path.clone();
            if let Some(e) = input.enabled {
                c.enabled = e;
            }
            if let Some(p) = input.claude_path {
                c.claude_path = p.map(|p| p.trim().to_owned()).filter(|p| !p.is_empty());
            }
            if let Some(d) = input.dock {
                let mut dock = c.dock.unwrap_or_default();
                if let Some(open) = d.open {
                    dock.open = open;
                }
                if let Some(width) = d.width {
                    dock.width = width;
                }
                if let Some(b) = d.brief_open {
                    dock.brief_open = Some(b);
                }
                c.dock = Some(dock);
            }
            let out = (was_on && !c.enabled, old_path != c.claude_path);
            settings::save(&core.ctx, &next)?;
            state.settings = next;
            out
        };
        if turned_off || path_changed {
            core.chat.clear_status();
            core.chat.end_session();
        }
        if dock_only {
            return Ok(status_without_process(core));
        }
        let st = status(core, false);
        emit_status(core, &st);
        Ok(st)
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Empty {}

impl Validate for Empty {}

/// `prm_chat_logout` (FR-PRM-45): `claude auth logout` for the chat's own folder.
pub struct PrmChatLogout;

impl Command for PrmChatLogout {
    const NAME: &'static str = "prm_chat_logout";
    type Input = Empty;
    type Output = ChatStatus;

    fn run(core: &Core, _: Empty) -> CoreResult<ChatStatus> {
        let chat = core.state().settings.prompt_chat.clone();
        if !consented(&chat) {
            return Err(CoreError::new(
                ErrorCode::ConsentRequired,
                "accept the prompt chat's privacy notice first",
            ));
        }
        core.chat.end_session();
        backend(core, &chat).logout().map_err(|e| core_error(&e))?;
        core.chat.clear_status();
        let st = status(core, true);
        emit_status(core, &st);
        Ok(st)
    }
}

/// `prm_chat_session_end`: ends the backend session (FR-PRM-35); the next turn starts a fresh
/// one. Kept for the MCP endpoint and tests; the chat panel doesn't call it (#61: hiding the
/// panel keeps the session).
pub struct PrmChatSessionEnd;

impl Command for PrmChatSessionEnd {
    const NAME: &'static str = "prm_chat_session_end";
    type Input = Empty;
    type Output = Empty;

    fn run(core: &Core, _: Empty) -> CoreResult<Empty> {
        core.chat.end_session();
        Ok(Empty {})
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublishInput {
    pub project_id: Ulid,
    pub host: ChatHost,
    pub input: Value,
}

/// R96: the largest published input, as JSON bytes. A draft input is a few KiB; the cap keeps
/// a misbehaving window from parking megabytes in memory until the next send.
pub const MAX_PUBLISHED_INPUT_BYTES: usize = 256 * 1024;

/// Counts the bytes written, to size a value's JSON without building it.
struct ByteCount(usize);

impl std::io::Write for ByteCount {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 += buf.len();
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Validate for PublishInput {
    fn validate(&self) -> CoreResult<()> {
        if !self.input.is_object() {
            return Err(CoreError::invalid(
                "input",
                "the published input is an object",
            ));
        }
        let mut n = ByteCount(0);
        if serde_json::to_writer(&mut n, &self.input).is_err() || n.0 > MAX_PUBLISHED_INPUT_BYTES {
            return Err(CoreError::invalid(
                "input",
                format!(
                    "the published input is at most {} KiB",
                    MAX_PUBLISHED_INPUT_BYTES / 1024
                ),
            ));
        }
        Ok(())
    }
}

/// `prm_context_publish` (FR-PRM-23): the visible tab's draft input. Nothing is built or read
/// until a turn is sent.
pub struct PrmContextPublish;

impl Command for PrmContextPublish {
    const NAME: &'static str = "prm_context_publish";
    type Input = PublishInput;
    type Output = Empty;

    fn run(core: &Core, input: PublishInput) -> CoreResult<Empty> {
        let (before, after) = {
            // The project check and the insert under the state lock (code review 12): a close
            // in between would otherwise leave the closed project's context behind. The order
            // state → rt is `on_project_close`'s.
            let state = core.state();
            if !state
                .project
                .as_ref()
                .is_some_and(|p| p.manifest.project_id == input.project_id)
            {
                return Err(CoreError::new(
                    ErrorCode::NoProject,
                    "that asset project is not open",
                ));
            }
            test_hook(core, "publish_checked");
            let mut rt = lock(&core.chat.rt);
            let before = rt.current_host(input.project_id);
            rt.seq += 1;
            let seq = rt.seq;
            rt.contexts
                .insert((input.project_id, input.host), (seq, input.input));
            let out = (before, rt.current_host(input.project_id));
            drop(rt);
            drop(state);
            out
        };
        if before != after {
            emit_context(&core.ctx, Some(input.project_id), after);
        }
        Ok(Empty {})
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClearInput {
    pub project_id: Ulid,
    pub host: ChatHost,
}

impl Validate for ClearInput {}

/// `prm_context_clear` (FR-PRM-23): the tab was hidden or unmounted.
pub struct PrmContextClear;

impl Command for PrmContextClear {
    const NAME: &'static str = "prm_context_clear";
    type Input = ClearInput;
    type Output = Empty;

    fn run(core: &Core, input: ClearInput) -> CoreResult<Empty> {
        let (before, after) = {
            let mut rt = lock(&core.chat.rt);
            let before = rt.current_host(input.project_id);
            rt.contexts.remove(&(input.project_id, input.host));
            (before, rt.current_host(input.project_id))
        };
        if before != after {
            emit_context(&core.ctx, Some(input.project_id), after);
        }
        Ok(Empty {})
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectInput {
    pub project_id: Ulid,
}

impl Validate for ProjectInput {}

/// `prm_chat_thread_get`'s output.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ThreadView {
    /// `null` before the first send.
    pub thread: Option<Thread>,
    pub running_turn_id: Option<Ulid>,
    /// A corrupt thread file was set aside and a new thread starts (§11).
    pub corrupt_set_aside: bool,
    /// The next turn starts a fresh session (FR-PRM-35): "New session: earlier messages
    /// re-sent as text" (FR-PRM-60).
    pub fresh_session_next: bool,
    /// The host whose prompt block is attached for the project (the latest published), or
    /// `null`: the window's header and "Send disabled: no prompt block" (FR-PRM-27/43).
    pub current_host: Option<ChatHost>,
    /// Turns kept in memory only (a read-only project, §7 / R94): shown "not saved".
    pub unsaved_turn_ids: Vec<Ulid>,
}

/// `prm_chat_thread_get` (FR-PRM-22).
pub struct PrmChatThreadGet;

impl Command for PrmChatThreadGet {
    const NAME: &'static str = "prm_chat_thread_get";
    type Input = ProjectInput;
    type Output = ThreadView;

    fn run(core: &Core, input: ProjectInput) -> CoreResult<ThreadView> {
        let (dir, read_only) = open_project(core, input.project_id)?;
        let live = core.chat.live_turns();
        let mut loaded = {
            let _io = lock(&core.chat.thread_io);
            thread::load(&core.ctx, &dir, !read_only, &live)
        };
        // The turns kept in memory: a read-only project's (§7 / R94), or while the thread file
        // can't be written (§11).
        let mut unsaved_turn_ids = Vec::new();
        if let Some((t, unsaved)) = lock(&core.chat.rt).memory_of(input.project_id) {
            loaded.thread = Some(t);
            unsaved_turn_ids = unsaved;
        }
        // Only this project's turn (code review 7): another project's turn doesn't disable Send.
        let running_turn_id = lock(&core.chat.rt)
            .running
            .as_ref()
            .filter(|r| r.project_id == input.project_id)
            .map(|r| r.turn_id);
        let fresh_session_next = running_turn_id.is_none()
            && !core
                .chat
                .session
                .try_lock()
                .map(|s| s.as_ref().is_some_and(|e| e.project_id == input.project_id))
                .unwrap_or(true);
        let current_host = lock(&core.chat.rt).current_host(input.project_id);
        Ok(ThreadView {
            thread: loaded.thread,
            running_turn_id,
            corrupt_set_aside: loaded.corrupt_set_aside,
            fresh_session_next,
            current_host,
            unsaved_turn_ids,
        })
    }
}

/// `prm_chat_thread_new`'s output: the thread now shown, or `null` when nothing changed (the
/// shown thread has no turns yet, or there is none).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ThreadNewOutput {
    pub thread_id: Option<Ulid>,
}

/// `prm_chat_thread_new` (#61, FR-PRM-46): New chat. A fresh thread replaces the shown one;
/// the old file stays in `.pforge/chat/`, hidden and never swept. Refused (`busy`) while a
/// turn runs. A thread without turns is kept as it is.
pub struct PrmChatThreadNew;

impl Command for PrmChatThreadNew {
    const NAME: &'static str = "prm_chat_thread_new";
    type Input = ProjectInput;
    type Output = ThreadNewOutput;

    fn run(core: &Core, input: ProjectInput) -> CoreResult<ThreadNewOutput> {
        let thread_id = new_thread(core, input.project_id, None)?;
        Ok(ThreadNewOutput { thread_id })
    }
}

/// #61 (FR-PRM-47): after a region edit is accepted, a generated image is picked or a dropped
/// image becomes the base image (FR-PRJ-55), the core starts a fresh thread, only when the shown one has turns. Skipped while a turn runs: the
/// reply goes on in the thread it was asked in. Never fails the commit that called it.
pub(crate) fn start_after_commit(
    core: &Core,
    project_id: Ulid,
    reason: thread::StartReason,
    revision_id: Ulid,
    seq: u64,
) {
    let after = thread::StartedAfter {
        reason,
        revision_id,
        seq,
    };
    match new_thread(core, project_id, Some(after)) {
        Ok(_) => {}
        Err(e) if e.code == ErrorCode::Busy => {}
        Err(e) => tracing::warn!(error = %e, "no new chat thread after the commit"),
    }
}

/// `prm:chat-thread` (#61): the project's shown thread changed (New chat, or after an accept
/// or a pick); an open panel reloads it.
pub const EVENT_THREAD: &str = "prm:chat-thread";

/// Starts a fresh thread for the project (#61): the shown thread is retired (kept, hidden),
/// the new one names it and why it started, and the backend session ends so the next turn
/// starts fresh (FR-PRM-35). `Ok(None)`: the shown thread has no turns, nothing changed. A
/// read-only project's new thread lives in memory (R94); a writable one's is written, or kept
/// in memory while the file can't be written (§11).
fn new_thread(
    core: &Core,
    pid: Ulid,
    started_after: Option<thread::StartedAfter>,
) -> CoreResult<Option<Ulid>> {
    let (dir, read_only) = open_project(core, pid)?;
    let _io = lock(&core.chat.thread_io);
    if lock(&core.chat.rt).running.is_some() {
        return Err(CoreError::new(
            ErrorCode::Busy,
            "wait for the reply to finish, or stop it, before starting a new chat",
        ));
    }
    let memory = lock(&core.chat.rt).memory_of(pid).map(|(t, _)| t);
    let Some(mut old) = memory.or_else(|| thread::load(&core.ctx, &dir, !read_only, &[]).thread)
    else {
        return Ok(None);
    };
    if old.turns.is_empty() {
        return Ok(None);
    }
    let now = core.ctx.now();
    let mut next = Thread::new(core.ctx.new_id(), now, backend_name(core.ctx.chat.mode));
    next.previous_thread_id = Some(old.id);
    next.started_after = started_after;
    if read_only {
        lock(&core.chat.rt).memory = Some(MemoryThread {
            project_id: pid,
            thread: next.clone(),
            unsaved: Vec::new(),
        });
    } else {
        // The old file keeps its turns and its `updated_at`; `retired_at` hides it. The new
        // thread's `previous_thread_id` hides it too, should this write fail.
        old.retired_at = Some(now);
        if let Err(e) = thread::save(&core.ctx, &dir, &old) {
            tracing::warn!(error = %e, "the old chat thread wasn't marked retired");
        }
        let saved = thread::save(&core.ctx, &dir, &next).is_ok();
        let mut rt = lock(&core.chat.rt);
        rt.memory = (!saved).then(|| MemoryThread {
            project_id: pid,
            thread: next.clone(),
            unsaved: Vec::new(),
        });
    }
    // The new chat doesn't carry the old conversation: its first turn starts a fresh session.
    core.chat.close_detached(Some(pid));
    core.ctx.emit(
        EVENT_THREAD,
        json!({
            "project_id": pid,
            "thread_id": next.id,
            "started_after": next.started_after,
        }),
    );
    Ok(Some(next.id))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SendInput {
    pub project_id: Ulid,
    pub text: String,
    #[serde(default = "include_on")]
    pub include_images: bool,
}

fn include_on() -> bool {
    true
}

impl Validate for SendInput {
    fn validate(&self) -> CoreResult<()> {
        let n = self.text.trim().chars().count();
        if n == 0 || self.text.chars().count() > MAX_TEXT_CHARS {
            return Err(CoreError::invalid(
                "text",
                format!("a message is 1–{MAX_TEXT_CHARS} characters"),
            ));
        }
        Ok(())
    }
}

/// FR-PRM-25: the images a turn sends (not yet received by the session, then the turn limit),
/// the ones it skips as already received, and the ones the limit drops (the tail).
fn select_images(
    images: &[ChatImage],
    received: &HashSet<(String, String)>,
    include: bool,
) -> (Vec<ChatImage>, Vec<ChatImage>, Vec<ChatImage>) {
    if !include {
        return (Vec::new(), Vec::new(), Vec::new());
    }
    let (mut sent, already): (Vec<ChatImage>, Vec<ChatImage>) = images
        .iter()
        .cloned()
        .partition(|i| !received.contains(&(i.id.clone(), i.content_hash.clone())));
    let dropped = limit_images(&mut sent);
    (sent, already, dropped)
}

/// The long side of a preview thumbnail (BL-42).
pub const PREVIEW_THUMB_PX: u32 = 96;

/// One image of the preview: a small JPEG data URL, never the sent bytes.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PreviewImage {
    pub id: String,
    pub label: String,
    pub w: u32,
    pub h: u32,
    pub thumb: String,
    /// Already received by the current session: not attached again (FR-PRM-25).
    pub already_sent: bool,
}

/// `prm_chat_preview`'s output: what the next turn would send (FR-PRM-26).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PreviewOutput {
    /// `null` when no prompt block is attached.
    pub host: Option<ChatHost>,
    pub summary: String,
    pub images: Vec<PreviewImage>,
    /// Labels of the images the turn limit would drop.
    pub dropped: Vec<String>,
}

fn thumb_url(jpeg: &[u8]) -> String {
    use image::ImageEncoder;
    let small = image::load_from_memory(jpeg)
        .ok()
        .map(|img| img.thumbnail(PREVIEW_THUMB_PX, PREVIEW_THUMB_PX).to_rgb8());
    let mut out = Vec::new();
    let ok = small.is_some_and(|rgb| {
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 70)
            .write_image(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                image::ExtendedColorType::Rgb8,
            )
            .is_ok()
    });
    if ok {
        format!("data:image/jpeg;base64,{}", crate::b64::encode(&out))
    } else {
        String::new()
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewInput {
    pub project_id: Ulid,
    #[serde(default = "include_on")]
    pub include_images: bool,
}

impl Validate for PreviewInput {}

/// `prm_chat_preview` (FR-PRM-26, BL-42): the context strip before a send. Builds the
/// attached host's context as a send would (no provider call, nothing sent or written).
pub struct PrmChatPreview;

impl Command for PrmChatPreview {
    const NAME: &'static str = "prm_chat_preview";
    type Input = PreviewInput;
    type Output = PreviewOutput;

    fn run(core: &Core, input: PreviewInput) -> CoreResult<PreviewOutput> {
        let pid = input.project_id;
        open_project(core, pid)?;
        let published = {
            let rt = lock(&core.chat.rt);
            rt.current_host(pid)
                .and_then(|h| rt.contexts.get(&(pid, h)).map(|(_, v)| (h, v.clone())))
        };
        let Some((host, published)) = published else {
            return Ok(PreviewOutput {
                host: None,
                summary: String::new(),
                images: Vec::new(),
                dropped: Vec::new(),
            });
        };
        let mut ctx = source(host).build(core, pid, &published)?;
        let project = project_context::build(core, pid, host, &published);
        project_context::attach_overview(&project, &mut ctx);
        // A running turn holds the session: then nothing counts as received yet.
        let received = core
            .chat
            .session
            .try_lock()
            .ok()
            .and_then(|s| {
                s.as_ref()
                    .filter(|e| e.project_id == pid && e.session.is_alive())
                    .map(|e| e.received.clone())
            })
            .unwrap_or_default();
        let (sent, already, dropped) = select_images(&ctx.images, &received, input.include_images);
        let images = sent
            .iter()
            .map(|i| (i, false))
            .chain(already.iter().map(|i| (i, true)))
            .map(|(i, already_sent)| PreviewImage {
                id: i.id.clone(),
                label: i.label.clone(),
                w: i.w,
                h: i.h,
                thumb: thumb_url(&i.jpeg),
                already_sent,
            })
            .collect();
        Ok(PreviewOutput {
            host: Some(host),
            summary: message::summary(&ctx, &sent, &dropped, input.include_images),
            images,
            dropped: dropped.iter().map(|i| i.label.clone()).collect(),
        })
    }
}

/// `prm_chat_send`'s output.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SendOutput {
    /// The reply's turn id (events and `prm_chat_cancel` use it).
    pub turn_id: Ulid,
    pub user_turn_id: Ulid,
    pub thread_id: Ulid,
    pub host: ChatHost,
    pub context_summary: String,
    /// Labels of the images the turn limit dropped (FR-PRM-25).
    pub dropped: Vec<String>,
    pub fresh_session: bool,
    /// False when the thread couldn't be written (read-only project, a locked file): the
    /// banner says "not saved" (§11).
    pub saved: bool,
}

/// `prm_chat_send` (FR-PRM-27): records the user message and the host, builds the context,
/// starts the reply on its own thread and returns at once. The reply streams as
/// `prm:chat-delta` and ends with `prm:chat-turn`.
pub struct PrmChatSend;

impl Command for PrmChatSend {
    const NAME: &'static str = "prm_chat_send";
    type Input = SendInput;
    type Output = SendOutput;

    fn run(core: &Core, input: SendInput) -> CoreResult<SendOutput> {
        let pid = input.project_id;
        // FR-PRM-27 / R97: the running slot is claimed before anything is checked or built,
        // so a second send meanwhile is refused. Released again if the send fails.
        let claim = Claim::take(core, pid)?;
        let (turn_id, user_turn_id, cancel) =
            (claim.turn_id, claim.user_turn_id, claim.cancel.clone());
        let (dir, read_only) = open_project(core, pid)?;
        let (chat, ready) = require_ready(core)?;
        let (host, published) = {
            let rt = lock(&core.chat.rt);
            rt.contexts
                .iter()
                .filter(|((p, _), _)| *p == pid)
                .max_by_key(|(_, (seq, _))| *seq)
                .map(|((_, h), (_, v))| (*h, v.clone()))
                .ok_or_else(|| no_prompt_block(None))?
        };
        let mut ctx = source(host).build(core, pid, &published)?;
        let project = project_context::build(core, pid, host, &published);
        project_context::attach_overview(&project, &mut ctx);
        test_hook(core, "send_after_build");
        let backend = backend(core, &chat);
        let now = core.ctx.now();

        // The thread (created at the first send). A memory thread (read-only, §7 / R94, or a
        // thread file that couldn't be written, §11) is continued.
        let (memory_thread, unsaved) = lock(&core.chat.rt).memory_of(pid).unzip();
        let unsaved = unsaved.unwrap_or_default();
        let mut thread = memory_thread
            .or_else(|| {
                let _io = lock(&core.chat.thread_io);
                thread::load(&core.ctx, &dir, !read_only, &[]).thread
            })
            .unwrap_or_else(|| {
                Thread::new(core.ctx.new_id(), now, backend_name(core.ctx.chat.mode))
            });
        let thread_id = thread.id;
        let cwd = core.ctx.data_dir.join("chat").join(thread_id.to_string());

        // The session (FR-PRM-35): reused for the same project while its child lives. Not
        // opened when the project closed (or the session ended) during the build.
        let mut slot = lock(&core.chat.session);
        claim.check_live()?;
        if slot
            .as_ref()
            .is_some_and(|e| e.project_id != pid || !e.session.is_alive())
            && let Some(mut old) = slot.take()
        {
            old.session.close();
        }
        let fresh = slot.is_none();
        if fresh {
            let session = backend
                .open_session(SessionOptions {
                    first_host: message::pf_host(host),
                    cwd: cwd.clone(),
                })
                .map_err(|e| core_error(&e))?;
            *slot = Some(SessionEntry {
                project_id: pid,
                first_host: host,
                session,
                received: HashSet::new(),
            });
        }
        let entry = slot
            .as_mut()
            .ok_or_else(|| CoreError::internal("no chat session"))?;

        let (sent, already, dropped) =
            select_images(&ctx.images, &entry.received, input.include_images);
        for i in &sent {
            entry
                .received
                .insert((i.id.clone(), i.content_hash.clone()));
        }
        let note = (host != entry.first_host)
            .then(|| pf_chat::system_prompt::host_note(message::pf_host(host)));
        drop(slot);
        // FR-PRM-60: a fresh session on a thread with turns gets them again as text.
        let earlier = fresh.then(|| replay::block(&thread.turns)).flatten();

        let block = message::context_block(&ctx, &sent, &dropped, &already);
        let project_block = project_context::project_block(
            &project,
            project_context::overview_state(&project, input.include_images, &sent, &already)
                .as_ref(),
        );
        let summary = message::summary(&ctx, &sent, &dropped, input.include_images);
        let dropped_labels: Vec<String> = dropped.iter().map(|i| i.label.clone()).collect();
        thread.turns.push(Turn {
            id: user_turn_id,
            at: now,
            role: Role::User,
            host,
            text: input.text.trim().to_owned(),
            state: TurnState::Pending,
            error: None,
            context: Some(TurnContext {
                summary: summary.clone(),
                images: sent
                    .iter()
                    .map(|i| SentImageRecord {
                        id: i.id.clone(),
                        role: i.role,
                        w: i.w,
                        h: i.h,
                        hash: i.content_hash.clone(),
                    })
                    .collect(),
                dropped: dropped_labels.clone(),
                final_prompt: ctx.final_prompt.clone(),
                model_id: ctx.model.id.clone(),
                controls: ctx
                    .controls
                    .iter()
                    .map(|c| (c.name.clone(), c.value.clone()))
                    .collect::<BTreeMap<_, _>>(),
                brief_updated_at: project.brief_updated_at,
            }),
            proposals: Vec::new(),
            usage: None,
            fresh_session: fresh,
            extra: Default::default(),
        });
        thread.turns.push(Turn {
            id: turn_id,
            at: now,
            role: Role::Assistant,
            host,
            text: String::new(),
            state: TurnState::Pending,
            error: None,
            context: None,
            proposals: Vec::new(),
            usage: None,
            fresh_session: false,
            extra: Default::default(),
        });
        thread.updated_at = now;
        // The claim is running since the start, so a reload never reads this turn as
        // `interrupted` (M2).
        {
            let mut rt = lock(&core.chat.rt);
            // Checked under `rt`, where a close stops the claim: a closed project's memory
            // thread is never recreated (R94).
            if cancel.is_cancelled() {
                drop(rt);
                return Err(claim
                    .check_live()
                    .err()
                    .unwrap_or_else(|| CoreError::internal("the turn stopped")));
            }
            if read_only {
                rt.memory = Some(MemoryThread {
                    project_id: pid,
                    thread: thread.clone(),
                    unsaved: with_turns(&unsaved, [user_turn_id, turn_id]),
                });
            }
        }
        let saved = !read_only && {
            let _io = lock(&core.chat.thread_io);
            let ok = thread::save(&core.ctx, &dir, &thread).is_ok();
            // §11: the file stayed locked past the retry: the turn still runs, kept in memory
            // and shown "not saved". A save that works writes the memory turns too.
            let mut rt = lock(&core.chat.rt);
            if ok {
                if rt.memory.as_ref().is_some_and(|m| m.project_id == pid) {
                    rt.memory = None;
                }
            } else if !rt.running.as_ref().is_some_and(|r| r.project_closed) {
                rt.memory = Some(MemoryThread {
                    project_id: pid,
                    thread: thread.clone(),
                    unsaved: with_turns(&unsaved, [user_turn_id, turn_id]),
                });
            }
            ok
        };
        write_turn_images(&cwd, &sent);

        let turn_input = TurnInput {
            host: message::pf_host(host),
            message_text: message::compose(
                note,
                earlier.as_deref(),
                &project_block,
                &block,
                &input.text,
            ),
            user_text: input.text.trim().to_owned(),
            model_id: (!ctx.model.id.is_empty()).then(|| ctx.model.id.clone()),
            final_prompt: Some(ctx.final_prompt.clone()),
            images: sent
                .iter()
                .map(|i| TurnImage {
                    id: i.id.clone(),
                    content_hash: i.content_hash.clone(),
                    width: i.w,
                    height: i.h,
                    media_type: "image/jpeg".into(),
                    bytes: i.jpeg.clone(),
                })
                .collect(),
        };
        let job = TurnJob {
            ctx: core.ctx.clone(),
            rt: core.chat.rt.clone(),
            session: core.chat.session.clone(),
            thread_io: core.chat.thread_io.clone(),
            project_dir: dir,
            project_id: pid,
            writable: !read_only,
            thread,
            user_turn_id,
            turn_id,
            input: turn_input,
            cancel,
            notional: ready.notional,
        };
        // The turn's job owns the slot from here: it releases it when it ends.
        claim.hand_over();
        if core.ctx.inline_background {
            job.run();
        } else {
            let spawned = std::thread::Builder::new()
                .name("pf-chat-turn".into())
                .spawn(move || job.run());
            if let Err(e) = spawned {
                lock(&core.chat.rt).running = None;
                return Err(CoreError::internal(format!(
                    "can't start the chat turn: {e}"
                )));
            }
        }
        Ok(SendOutput {
            turn_id,
            user_turn_id,
            thread_id,
            host,
            context_summary: summary,
            dropped: dropped_labels,
            fresh_session: fresh,
            saved,
        })
    }
}

/// `ids` plus `more`, without duplicates.
fn with_turns(ids: &[Ulid], more: [Ulid; 2]) -> Vec<Ulid> {
    let mut out = ids.to_vec();
    out.extend(more.into_iter().filter(|id| !ids.contains(id)));
    out
}

/// A send's hold on the running slot (FR-PRM-27, R97): taken before the context is built;
/// dropped without [`Claim::hand_over`] (the send failed) it frees the slot again.
struct Claim<'a> {
    rt: &'a Mutex<Rt>,
    turn_id: Ulid,
    user_turn_id: Ulid,
    cancel: CancelHandle,
    held: bool,
}

impl<'a> Claim<'a> {
    fn take(core: &'a Core, project_id: Ulid) -> CoreResult<Self> {
        let mut rt = lock(&core.chat.rt);
        if rt.running.is_some() {
            return Err(CoreError::new(
                ErrorCode::TurnActive,
                "wait for the current reply, or stop it",
            ));
        }
        let claim = Claim {
            rt: &core.chat.rt,
            user_turn_id: core.ctx.new_id(),
            turn_id: core.ctx.new_id(),
            cancel: CancelHandle::new(),
            held: true,
        };
        rt.running = Some(Running {
            turn_id: claim.turn_id,
            user_turn_id: claim.user_turn_id,
            project_id,
            cancel: claim.cancel.clone(),
            project_closed: false,
        });
        Ok(claim)
    }

    /// Fails once the turn was stopped before it started: its project closed, the session
    /// ended (window closed, chat off) or Stop.
    fn check_live(&self) -> CoreResult<()> {
        if !self.cancel.is_cancelled() {
            return Ok(());
        }
        let closed = lock(self.rt)
            .running
            .as_ref()
            .is_some_and(|r| r.turn_id == self.turn_id && r.project_closed);
        Err(if closed {
            CoreError::new(ErrorCode::NoProject, "that asset project is not open")
        } else {
            CoreError::new(ErrorCode::Canceled, "the message wasn't sent")
        })
    }

    /// The turn's job owns the slot now.
    fn hand_over(mut self) {
        self.held = false;
    }
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        if self.held {
            let mut rt = lock(self.rt);
            if rt
                .running
                .as_ref()
                .is_some_and(|r| r.turn_id == self.turn_id)
            {
                rt.running = None;
            }
        }
    }
}

/// FR-PRM-34: the child's folder holds only this turn's images (the previous ones go first).
fn write_turn_images(cwd: &Path, sent: &[ChatImage]) {
    let _ = std::fs::create_dir_all(cwd);
    for e in std::fs::read_dir(cwd).into_iter().flatten().flatten() {
        let _ = std::fs::remove_file(e.path());
    }
    for (i, img) in sent.iter().enumerate() {
        let safe: String = img
            .id
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .take(40)
            .collect();
        let _ = std::fs::write(cwd.join(format!("{:02}-{safe}.jpg", i + 1)), &img.jpeg);
    }
}

/// One running turn, off the command thread.
struct TurnJob {
    ctx: Arc<Context>,
    rt: Arc<Mutex<Rt>>,
    session: Arc<Mutex<Option<SessionEntry>>>,
    thread_io: Arc<Mutex<()>>,
    project_dir: PathBuf,
    project_id: Ulid,
    writable: bool,
    /// The thread as written at the send (used if the file can't be read back).
    thread: Thread,
    user_turn_id: Ulid,
    turn_id: Ulid,
    input: TurnInput,
    cancel: CancelHandle,
    notional: bool,
}

impl TurnJob {
    /// The project's folder as of now: where a rename of the open project moved it, once it
    /// is there (FR-PRJ-56, R111), else where the turn was sent from. The stopped turn then
    /// ends in the thread file there and survives a close. The rename's target comes first:
    /// by the time the turn ends another project may have taken the old name, and the thread
    /// must never be written into that one.
    fn project_dir_now(&self) -> PathBuf {
        lock(&self.rt)
            .moving
            .as_ref()
            .filter(|(p, to)| *p == self.project_id && to.is_dir())
            .map_or_else(|| self.project_dir.clone(), |(_, to)| to.clone())
    }

    fn run(self) {
        let ctx = self.ctx.clone();
        let turn_id = self.turn_id;
        let outcome = {
            let mut slot = lock(&self.session);
            match slot.as_mut() {
                None => TurnOutcome::Failed {
                    error: ChatError::new(ChatErrorKind::BackendCrashed { exit_code: None })
                        .with_detail("the session ended before the turn started"),
                    partial: String::new(),
                },
                Some(entry) => {
                    let out = entry.session.run_turn(&self.input, &self.cancel, &mut |e| {
                        let TurnEvent::Delta(text) = e;
                        ctx.emit(EVENT_DELTA, json!({ "turn_id": turn_id, "text": text }));
                    });
                    if !entry.session.is_alive()
                        && let Some(mut e) = slot.take()
                    {
                        e.session.close();
                    }
                    out
                }
            }
        };
        let now = self.ctx.now();
        let (state, text, error, usage, proposals) = match &outcome {
            TurnOutcome::Completed { text, usage } => (
                TurnState::Done,
                text.clone(),
                None,
                usage.map(|u| TurnUsage {
                    input_tokens: u.input_tokens,
                    output_tokens: u.output_tokens,
                    cost_usd: u.cost_usd,
                    notional: self.notional,
                }),
                message::proposals(text)
                    .into_iter()
                    .map(|t| Proposal {
                        id: self.ctx.new_id(),
                        text: t,
                        kind: Default::default(),
                        inserted_at: None,
                        saved_at: None,
                    })
                    .chain(brief::proposal_card(&self.ctx, text))
                    .collect::<Vec<_>>(),
            ),
            TurnOutcome::Failed { error, partial } => (
                TurnState::Failed,
                partial.clone(),
                Some(error.clone()),
                None,
                Vec::new(),
            ),
            TurnOutcome::Canceled { partial } => {
                (TurnState::Canceled, partial.clone(), None, None, Vec::new())
            }
        };
        let saved = {
            let _io = lock(&self.thread_io);
            let live = [self.turn_id, self.user_turn_id];
            let finish = |thread: &mut Thread| {
                if let Some(u) = thread.turn_mut(self.user_turn_id) {
                    u.state = TurnState::Done;
                }
                if let Some(t) = thread.turn_mut(self.turn_id) {
                    t.state = state;
                    t.text = text.clone();
                    t.error = error.as_ref().map(turn_error);
                    t.usage = usage;
                    t.proposals = proposals.clone();
                    t.at = now;
                }
                thread.updated_at = now;
            };
            if self.writable {
                // The memory thread when the file couldn't be written (§11), else the file.
                let memory = lock(&self.rt)
                    .memory_of(self.project_id)
                    .filter(|(t, _)| t.id == self.thread.id);
                let (base, unsaved) = memory.unzip();
                // By id: the turn finishes into the thread it was sent in, shown or not (#61).
                let mut thread = base
                    .or_else(|| thread::load_id(&self.project_dir_now(), self.thread.id, &live))
                    .unwrap_or_else(|| self.thread.clone());
                finish(&mut thread);
                let dir = self.project_dir_now();
                let ok = thread::save(&self.ctx, &dir, &thread).is_ok() || {
                    // The folder was renamed between the look and the write (FR-PRJ-56).
                    let now = self.project_dir_now();
                    now != dir && thread::save(&self.ctx, &now, &thread).is_ok()
                };
                let mut rt = lock(&self.rt);
                let closed = rt
                    .running
                    .as_ref()
                    .is_some_and(|r| r.turn_id == turn_id && r.project_closed);
                if ok {
                    if rt
                        .memory
                        .as_ref()
                        .is_some_and(|m| m.thread.id == self.thread.id)
                    {
                        rt.memory = None;
                    }
                } else if !closed {
                    // Kept until a save works or the project closes; a closed project's memory
                    // isn't recreated (R94).
                    rt.memory = Some(MemoryThread {
                        project_id: self.project_id,
                        thread,
                        unsaved: with_turns(
                            &unsaved.unwrap_or_default(),
                            [self.user_turn_id, self.turn_id],
                        ),
                    });
                }
                ok
            } else {
                // Read-only (§7 / R94): the reply goes to the in-memory thread only.
                let mut rt = lock(&self.rt);
                if let Some(m) = rt.memory.as_mut().filter(|m| m.thread.id == self.thread.id) {
                    finish(&mut m.thread);
                }
                false
            }
        };
        {
            let mut rt = lock(&self.rt);
            if rt.running.as_ref().is_some_and(|r| r.turn_id == turn_id) {
                rt.running = None;
            }
        }
        let mut payload = json!({
            "turn_id": turn_id,
            "state": state,
            "saved": saved,
        });
        if let Some(u) = usage {
            payload["usage"] = json!(u);
        }
        if let Some(e) = &error {
            payload["error"] = json!(e);
        }
        if !proposals.is_empty() {
            payload["proposals"] = json!(proposals);
        }
        self.ctx.emit(EVENT_TURN, payload);
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnIdInput {
    pub turn_id: Ulid,
}

impl Validate for TurnIdInput {}

/// `prm_chat_cancel` (FR-PRM-27): Stop. The partial reply is kept as `canceled`.
pub struct PrmChatCancel;

impl Command for PrmChatCancel {
    const NAME: &'static str = "prm_chat_cancel";
    type Input = TurnIdInput;
    type Output = Empty;

    fn run(core: &Core, input: TurnIdInput) -> CoreResult<Empty> {
        let cancel = lock(&core.chat.rt)
            .running
            .as_ref()
            .filter(|r| r.turn_id == input.turn_id)
            .map(|r| r.cancel.clone())
            .ok_or_else(|| CoreError::new(ErrorCode::NotFound, "that turn isn't running"))?;
        cancel.cancel();
        Ok(Empty {})
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InsertInput {
    pub project_id: Ulid,
    pub proposal_id: Ulid,
}

impl Validate for InsertInput {}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InsertOutput {
    pub proposal_id: Ulid,
    pub host: ChatHost,
    pub inserted_at: Timestamp,
}

/// `prm_chat_insert` (FR-PRM-29): Replace. Emits `prm:insert` for the proposal's host block,
/// which applies it as a normal edit; that block must be attached (FR-PRM-43).
pub struct PrmChatInsert;

impl Command for PrmChatInsert {
    const NAME: &'static str = "prm_chat_insert";
    type Input = InsertInput;
    type Output = InsertOutput;

    fn run(core: &Core, input: InsertInput) -> CoreResult<InsertOutput> {
        let (dir, read_only) = open_project(core, input.project_id)?;
        if read_only {
            return Err(CoreError::new(
                ErrorCode::ReadOnly,
                "this asset project is read-only",
            ));
        }
        let now = core.ctx.now();
        let _io = lock(&core.chat.thread_io);
        let live = core.chat.live_turns();
        // While the thread file can't be written its turns are in memory (§11).
        let memory = lock(&core.chat.rt).memory_of(input.project_id);
        let in_memory = memory.is_some();
        let mut thread = match memory {
            Some((t, _)) => Some(t),
            None => thread::load(&core.ctx, &dir, true, &live).thread,
        }
        .ok_or_else(|| CoreError::new(ErrorCode::NotFound, "no such proposal"))?;
        let (host, text, kind) = thread
            .turns
            .iter()
            .find_map(|t| {
                t.proposals
                    .iter()
                    .find(|p| p.id == input.proposal_id)
                    .map(|p| (t.host, p.text.clone(), p.kind))
            })
            .ok_or_else(|| CoreError::new(ErrorCode::NotFound, "no such proposal"))?;
        // #77: a brief proposal is saved to the brief, never put in the prompt (FR-PRM-55).
        if !kind.is_prompt() {
            return Err(CoreError::invalid(
                "proposal_id",
                "that proposal is a brief",
            ));
        }
        if !lock(&core.chat.rt)
            .contexts
            .contains_key(&(input.project_id, host))
        {
            return Err(no_prompt_block(Some(host)));
        }
        for t in &mut thread.turns {
            for p in &mut t.proposals {
                if p.id == input.proposal_id {
                    p.inserted_at = Some(now);
                }
            }
        }
        thread.updated_at = now;
        if in_memory {
            // Saved with the memory turns once the file can be written again; else kept.
            let ok = thread::save(&core.ctx, &dir, &thread).is_ok();
            let mut rt = lock(&core.chat.rt);
            if ok {
                if rt
                    .memory
                    .as_ref()
                    .is_some_and(|m| m.project_id == input.project_id)
                {
                    rt.memory = None;
                }
            } else if let Some(m) = rt
                .memory
                .as_mut()
                .filter(|m| m.project_id == input.project_id)
            {
                m.thread = thread;
            }
        } else {
            thread::save(&core.ctx, &dir, &thread)?;
        }
        core.ctx.emit(
            EVENT_INSERT,
            json!({
                "project_id": input.project_id,
                "host": host,
                "proposal_id": input.proposal_id,
                "text": text,
            }),
        );
        Ok(InsertOutput {
            proposal_id: input.proposal_id,
            host,
            inserted_at: now,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FakeCaseInput {
    pub case: String,
}

impl Validate for FakeCaseInput {}

/// `prm_chat_fake_set_case` (FR-PRM-39).
pub struct PrmChatFakeSetCase;

impl Command for PrmChatFakeSetCase {
    const NAME: &'static str = "prm_chat_fake_set_case";
    type Input = FakeCaseInput;
    type Output = Empty;

    fn run(core: &Core, input: FakeCaseInput) -> CoreResult<Empty> {
        if core.ctx.chat.mode != BackendMode::Fake {
            return Err(CoreError::new(
                ErrorCode::NotFakeMode,
                "the chat isn't using the fake backend",
            ));
        }
        let case = input
            .case
            .parse()
            .map_err(|e: String| CoreError::invalid("case", e))?;
        core.ctx.chat.fake.set_case(case);
        core.chat.clear_status();
        let st = status(core, false);
        emit_status(core, &st);
        Ok(Empty {})
    }
}
