//! Chat history (#77, FR-PRM-57–59): the list of the project's threads, one read-only, and
//! **Continue**, which copies an old thread's turns into a new thread (`continued_from`, R144).
//! The chosen file is never changed, so the #61 chain and the stray rule in [`thread`] stay as
//! they are. Listing and reading never write: a corrupt file is skipped here and left to
//! [`thread::load`] to set aside.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::json;
use ulid::Ulid;

use super::thread::{self, StartedAfter, Thread, TurnState};
use super::{EVENT_THREAD, MemoryThread, ProjectInput, backend_name, lock, open_project};
use crate::core::{Command, Core, Validate};
use crate::error::{CoreError, CoreResult, ErrorCode};
use crate::time::Timestamp;

/// FR-PRM-57: a list title is the first user message cut to this many chars.
pub const TITLE_CHARS: usize = 80;
/// FR-PRM-57: the title of a thread without a user message.
pub const EMPTY_TITLE: &str = "Empty chat";

/// One row of `prm_chat_threads_list` (FR-PRM-57).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ThreadEntry {
    pub thread_id: Ulid,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    /// The number of turns (user messages and replies).
    pub turns: usize,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_after: Option<StartedAfter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub continued_from: Option<Ulid>,
    /// The thread the panel shows ("Current").
    pub shown: bool,
}

/// FR-PRM-57: the first user message on one line, cut to [`TITLE_CHARS`] chars (the last one
/// an ellipsis when cut), or [`EMPTY_TITLE`].
pub fn title(t: &Thread) -> String {
    let Some(first) = t
        .turns
        .iter()
        .find(|t| t.role == thread::Role::User && !t.text.trim().is_empty())
    else {
        return EMPTY_TITLE.into();
    };
    let line = first.text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= TITLE_CHARS {
        return line;
    }
    let mut cut: String = line.chars().take(TITLE_CHARS - 1).collect();
    cut.push('…');
    cut
}

/// Every thread file under its own name (`<id>.json` holding thread `id`), oldest name first.
/// Conflict copies, set-aside corrupt files, temp files, files that won't parse and other JSON
/// in the folder (the brief, FR-PRM-52) are skipped. Never writes.
fn disk_threads(project_dir: &Path) -> Vec<Thread> {
    let dir = thread::chat_dir(project_dir);
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
        .into_iter()
        .filter_map(|n| {
            let id = thread::canonical_id(&n)?;
            thread::read_thread(&dir.join(&n)).filter(|t| t.id == id)
        })
        .collect()
}

/// The project's threads as the panel sees them: the files, with the memory thread (R94/R97)
/// in place of its file (or added), and the id of the shown one, picked as [`thread::load`]
/// picks it (the memory thread, else the newest thread no newer thread replaced).
fn project_threads(project_dir: &Path, memory: Option<Thread>) -> (Vec<Thread>, Option<Ulid>) {
    let mut threads = disk_threads(project_dir);
    let shown = match &memory {
        Some(m) => Some(m.id),
        None => {
            let retired = thread::retired_ids(&threads);
            threads
                .iter()
                .filter(|t| !retired.contains(&t.id))
                .max_by_key(|t| t.updated_at)
                .map(|t| t.id)
        }
    };
    if let Some(m) = memory {
        threads.retain(|t| t.id != m.id);
        threads.push(m);
    }
    (threads, shown)
}

/// FR-PRM-57: the list, newest `updated_at` first. R147: a retired thread without turns (an
/// empty New chat that Continue replaced) is left out; the shown one is always listed.
pub fn list(project_dir: &Path, memory: Option<Thread>) -> Vec<ThreadEntry> {
    let (threads, shown) = project_threads(project_dir, memory);
    let retired = thread::retired_ids(&threads);
    let mut out: Vec<ThreadEntry> = threads
        .iter()
        .filter(|t| Some(t.id) == shown || !(t.turns.is_empty() && retired.contains(&t.id)))
        .map(|t| ThreadEntry {
            thread_id: t.id,
            created_at: t.created_at,
            updated_at: t.updated_at,
            turns: t.turns.len(),
            title: title(t),
            started_after: t.started_after,
            continued_from: t.continued_from,
            shown: Some(t.id) == shown,
        })
        .collect();
    out.sort_by_key(|e| std::cmp::Reverse((e.updated_at, e.thread_id)));
    out
}

/// FR-PRM-59: the turns of `from` for a new thread: same text, host, context records and
/// proposals; `inserted_at` and `saved_at` cleared (the card is new in this thread, #77
/// FR-PRM-55); a `pending` turn is
/// `interrupted`; `usage` is left out, so the footer counts only what this thread spends.
pub fn copy_turns(from: &Thread) -> Vec<thread::Turn> {
    from.turns
        .iter()
        .cloned()
        .map(|mut t| {
            if t.state == TurnState::Pending {
                t.state = TurnState::Interrupted;
            }
            for p in &mut t.proposals {
                p.inserted_at = None;
                p.saved_at = None;
            }
            t.usage = None;
            t
        })
        .collect()
}

// ---------------------------------------------------------------- commands

/// `prm_chat_threads_list` (FR-PRM-57).
pub struct PrmChatThreadsList;

impl Command for PrmChatThreadsList {
    const NAME: &'static str = "prm_chat_threads_list";
    type Input = ProjectInput;
    type Output = Vec<ThreadEntry>;

    fn run(core: &Core, input: ProjectInput) -> CoreResult<Vec<ThreadEntry>> {
        let (dir, _) = open_project(core, input.project_id)?;
        let memory = lock(&core.chat.rt)
            .memory_of(input.project_id)
            .map(|(t, _)| t);
        let _io = lock(&core.chat.thread_io);
        Ok(list(&dir, memory))
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThreadIdInput {
    pub project_id: Ulid,
    pub thread_id: Ulid,
}

impl Validate for ThreadIdInput {}

fn not_found() -> CoreError {
    CoreError::new(ErrorCode::NotFound, "that chat isn't in this project")
}

/// `prm_chat_thread_read` (FR-PRM-58): one thread of the project, for the read-only view.
/// A `pending` turn the runtime isn't running reads as `interrupted` (nothing is written).
pub struct PrmChatThreadRead;

impl Command for PrmChatThreadRead {
    const NAME: &'static str = "prm_chat_thread_read";
    type Input = ThreadIdInput;
    type Output = Thread;

    fn run(core: &Core, input: ThreadIdInput) -> CoreResult<Thread> {
        let (dir, _) = open_project(core, input.project_id)?;
        let memory = lock(&core.chat.rt)
            .memory_of(input.project_id)
            .map(|(t, _)| t)
            .filter(|t| t.id == input.thread_id);
        if let Some(t) = memory {
            return Ok(t);
        }
        let live = core.chat.live_turns();
        let _io = lock(&core.chat.thread_io);
        thread::load_id(&dir, input.thread_id, &live).ok_or_else(not_found)
    }
}

/// `prm_chat_thread_continue`'s output: the new, shown thread.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ContinueOutput {
    pub thread_id: Ulid,
}

/// `prm_chat_thread_continue` (FR-PRM-59, R144): a new thread, shown from now on, holding
/// copies of the chosen thread's turns and naming it in `continued_from`. The shown thread is
/// retired and named in `previous_thread_id` as New chat does (FR-PRM-46), also when it has
/// no turns: a file nothing replaced would be swept as a conflict copy. The chosen file is not
/// changed. The backend session ends, so the next turn replays the copies (FR-PRM-60).
/// `busy` while a turn runs, then `not_found` (unknown id), then `invalid_input` (the shown
/// thread).
pub struct PrmChatThreadContinue;

impl Command for PrmChatThreadContinue {
    const NAME: &'static str = "prm_chat_thread_continue";
    type Input = ThreadIdInput;
    type Output = ContinueOutput;

    fn run(core: &Core, input: ThreadIdInput) -> CoreResult<ContinueOutput> {
        let pid = input.project_id;
        let (dir, read_only) = open_project(core, pid)?;
        let _io = lock(&core.chat.thread_io);
        if lock(&core.chat.rt).running.is_some() {
            return Err(CoreError::new(
                ErrorCode::Busy,
                "wait for the reply to finish, or stop it, before continuing an earlier chat",
            ));
        }
        let memory = lock(&core.chat.rt).memory_of(pid).map(|(t, _)| t);
        let (mut threads, shown) = project_threads(&dir, memory);
        let Some(chosen) = threads.iter().find(|t| t.id == input.thread_id).cloned() else {
            return Err(not_found());
        };
        if Some(chosen.id) == shown {
            return Err(CoreError::invalid(
                "thread_id",
                "that chat is the one shown; continue an earlier one",
            ));
        }
        let old = shown.and_then(|id| {
            let at = threads.iter().position(|t| t.id == id)?;
            Some(threads.swap_remove(at))
        });

        let now = core.ctx.now();
        let mut next = Thread::new(core.ctx.new_id(), now, backend_name(core.ctx.chat.mode));
        next.previous_thread_id = old.as_ref().map(|t| t.id);
        next.continued_from = Some(chosen.id);
        next.turns = copy_turns(&chosen);
        if read_only {
            lock(&core.chat.rt).memory = Some(MemoryThread {
                project_id: pid,
                thread: next.clone(),
                unsaved: Vec::new(),
            });
        } else {
            if let Some(mut old) = old {
                // As New chat: the old file keeps its turns and `updated_at`; `retired_at` and
                // the new thread's `previous_thread_id` both hide it.
                old.retired_at = Some(now);
                old.mark_interrupted(&[]);
                if let Err(e) = thread::save(&core.ctx, &dir, &old) {
                    tracing::warn!(error = %e, "the shown chat thread wasn't marked retired");
                }
            }
            let saved = thread::save(&core.ctx, &dir, &next).is_ok();
            lock(&core.chat.rt).memory = (!saved).then(|| MemoryThread {
                project_id: pid,
                thread: next.clone(),
                unsaved: Vec::new(),
            });
        }
        // The copies reach the backend as text in the next turn's fresh session (FR-PRM-60).
        core.chat.close_detached(Some(pid));
        core.ctx.emit(
            EVENT_THREAD,
            json!({
                "project_id": pid,
                "thread_id": next.id,
                "started_after": null,
                "continued_from": chosen.id,
            }),
        );
        Ok(ContinueOutput { thread_id: next.id })
    }
}
