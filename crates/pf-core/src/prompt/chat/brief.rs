//! The project brief (#77, FR-PRM-52..55): one plain-text brief per asset project, shared by
//! both tabs and every thread, in `.pforge/chat/brief.json`
//! `{schema_version: 1, text, updated_at, previous_text?}`, written temp → rename.
//!
//! - It changes only through Save in the brief section (`prm_brief_put`) and Save to brief on a
//!   brief proposal (`prm_chat_brief_accept`). Each keeps the old text as `previous_text`, so
//!   Undo is a put of that text (one level, R142).
//! - Thread listing, the stray rule and thread conflict detection skip `brief.json` and its
//!   copies (see `thread.rs`). Its own conflict copies are settled here: the later `updated_at`
//!   stays `brief.json`, the other goes to the trash as `conflict_copy`; nothing is merged.
//! - A file that won't parse is renamed `brief.corrupt-<UTC>.json` and read as empty.
//! - A brief proposal is the first non-empty fenced block tagged `brief` in a finished reply
//!   (R143), at most 4000 chars; stored on the turn as a proposal with `kind: "brief"`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::json;
use ulid::Ulid;

use super::thread::{self, Proposal, ProposalKind, Thread, chat_dir};
use super::{lock, open_project};
use crate::context::Context;
use crate::core::{Command, Core, Validate};
use crate::error::{CoreError, CoreResult, ErrorCode};
use crate::fsx;
use crate::manifest::{Extra, PFORGE_DIR};
use crate::naming;
use crate::time::Timestamp;

pub const BRIEF_FILE: &str = "brief.json";
pub const BRIEF_SCHEMA_VERSION: u32 = 1;
/// FR-PRM-52: the brief is 0–4000 characters.
pub const MAX_BRIEF_CHARS: usize = 4000;
/// FR-PRM-52 (§9 events): `{project_id, updated_at}`.
pub const EVENT_BRIEF_CHANGED: &str = "prm:brief-changed";

/// `brief.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Brief {
    pub schema_version: u32,
    pub text: String,
    pub updated_at: Timestamp,
    /// The text before the last change: what Undo puts back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_text: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

pub fn brief_path(project_dir: &Path) -> PathBuf {
    chat_dir(project_dir).join(BRIEF_FILE)
}

/// `brief.json` or a sync client's copy of it (`brief-OTHERPC.json`, `brief (2).json`): never
/// a thread (FR-PRM-52).
pub fn is_brief_file(name: &str) -> bool {
    name.eq_ignore_ascii_case(BRIEF_FILE) || naming::is_conflict_copy(name, BRIEF_FILE)
}

/// What [`load`] found.
#[derive(Debug, Default)]
pub struct Loaded {
    pub brief: Option<Brief>,
    /// A brief that wouldn't parse was set aside as `brief.corrupt-<UTC>.json` (a notice).
    pub corrupt_set_aside: bool,
}

/// The project's brief, if any. A file that won't parse is renamed
/// `brief.corrupt-<UTC>.json` when `writable` and read as empty either way. A file that can't
/// be read (locked past the retry) is an error.
pub fn load(ctx: &Context, project_dir: &Path, writable: bool) -> CoreResult<Loaded> {
    let path = brief_path(project_dir);
    let bytes = match fsx::read_with_retry(ctx, &path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Loaded::default()),
        Err(e) => return Err(CoreError::io("reading the project brief", &e)),
    };
    if let Ok(brief) = serde_json::from_slice::<Brief>(&bytes) {
        return Ok(Loaded {
            brief: Some(brief),
            corrupt_set_aside: false,
        });
    }
    let mut out = Loaded::default();
    if writable {
        let aside =
            chat_dir(project_dir).join(format!("brief.corrupt-{}.json", ctx.now().file_stamp()));
        match std::fs::rename(&path, &aside) {
            Ok(()) => out.corrupt_set_aside = true,
            Err(e) => tracing::warn!(error = %e, "the corrupt brief was not set aside"),
        }
    }
    Ok(out)
}

/// Writes the brief (temp → rename; a locked file is retried ≤ 3 s, then `locked`).
fn save(ctx: &Context, project_dir: &Path, brief: &Brief) -> CoreResult<()> {
    thread::create_chat_dir(project_dir)?;
    fsx::write_json_atomic(ctx, &brief_path(project_dir), brief)
}

/// Replaces the brief with `text`, keeping the old text (empty when there was none) as
/// `previous_text`. Saving the text the brief already has writes nothing, so it never spends
/// the one Undo level. Returns the brief and whether it changed.
pub(crate) fn put(
    ctx: &Context,
    project_dir: &Path,
    text: &str,
    now: Timestamp,
) -> CoreResult<(Brief, bool)> {
    let old = load(ctx, project_dir, true)?.brief;
    if let Some(b) = old.as_ref().filter(|b| b.text == text) {
        return Ok((b.clone(), false));
    }
    let (previous, extra) =
        old.map_or_else(|| (String::new(), Extra::new()), |b| (b.text, b.extra));
    let brief = Brief {
        schema_version: BRIEF_SCHEMA_VERSION,
        text: text.to_owned(),
        updated_at: now,
        previous_text: Some(previous),
        extra,
    };
    save(ctx, project_dir, &brief)?;
    Ok((brief, true))
}

// ---------------------------------------------------------------- conflict copies

/// The brief's conflict copies in the chat folder (no temp or set-aside corrupt files).
fn copy_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.contains(fsx::TEMP_MARKER) && naming::is_conflict_copy(n, BRIEF_FILE))
        .collect();
    names.sort();
    names
}

fn read_brief(path: &Path) -> Option<Brief> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// PRJ (FR-PRM-52, FR-PRJ-34): if a conflict copy holds a later brief than `brief.json`, it
/// becomes `brief.json` and the copy then holds the loser, so the trash keeps it. Returns true
/// if anything was settled.
pub(crate) fn settle_copies(ctx: &Context, project_dir: &Path) -> bool {
    let dir = chat_dir(project_dir);
    let Some((name, theirs)) = copy_names(&dir)
        .into_iter()
        .filter_map(|n| read_brief(&dir.join(&n)).map(|b| (n, b)))
        .max_by_key(|(_, b)| b.updated_at)
    else {
        return false;
    };
    let canonical = dir.join(BRIEF_FILE);
    if read_brief(&canonical).is_some_and(|ours| ours.updated_at >= theirs.updated_at) {
        return false;
    }
    let loser = std::fs::read(&canonical).ok();
    let swapped = fsx::write_json_atomic(ctx, &canonical, &theirs).and_then(|()| match &loser {
        Some(bytes) => fsx::write_atomic(ctx, &dir.join(&name), bytes),
        None => std::fs::remove_file(dir.join(&name))
            .map_err(|e| CoreError::io("removing a settled brief copy", &e)),
    });
    match swapped {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!(error = %e, "brief copy not settled; retried later");
            false
        }
    }
}

/// PRJ: the brief's conflict copies, as project paths, for the trash (kind `conflict_copy`).
pub(crate) fn stray_files(project_dir: &Path) -> Vec<String> {
    copy_names(&chat_dir(project_dir))
        .into_iter()
        .map(|n| format!("{PFORGE_DIR}/{}/{n}", thread::CHAT_DIR))
        .collect()
}

// ---------------------------------------------------------------- brief proposals

/// FR-PRM-55 (R143): the first non-empty fenced block tagged `brief` in a finished reply,
/// trimmed. A block over [`MAX_BRIEF_CHARS`] is no card (it stays text), and later `brief`
/// blocks never are.
pub fn proposal(reply: &str) -> Option<String> {
    let body = super::message::fenced_blocks(reply)
        .into_iter()
        .find(|(tag, body)| tag.eq_ignore_ascii_case("brief") && !body.is_empty())
        .map(|(_, body)| body)?;
    (body.chars().count() <= MAX_BRIEF_CHARS).then_some(body)
}

/// The brief proposal card stored on a reply (`kind: "brief"`).
pub(crate) fn proposal_card(ctx: &Context, reply: &str) -> Option<Proposal> {
    proposal(reply).map(|text| Proposal {
        id: ctx.new_id(),
        text,
        kind: ProposalKind::Brief,
        inserted_at: None,
        saved_at: None,
    })
}

// ---------------------------------------------------------------- commands

/// `prm_brief_get` / `prm_brief_put` / `prm_chat_brief_accept`'s output (§9).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BriefView {
    pub text: String,
    pub updated_at: Option<Timestamp>,
    pub previous_text: Option<String>,
    /// A read-only project: the brief is shown, not editable.
    pub read_only: bool,
    /// The brief wouldn't parse and was set aside (FR-PRM-52): the section shows a notice.
    pub corrupt_set_aside: bool,
}

impl BriefView {
    fn of(brief: Option<Brief>, read_only: bool, corrupt_set_aside: bool) -> Self {
        let (text, updated_at, previous_text) = match brief {
            Some(b) => (b.text, Some(b.updated_at), b.previous_text),
            None => (String::new(), None, None),
        };
        BriefView {
            text,
            updated_at,
            previous_text,
            read_only,
            corrupt_set_aside,
        }
    }
}

fn read_only_error() -> CoreError {
    CoreError::new(
        ErrorCode::ReadOnly,
        "this asset project is read-only: the brief can't change",
    )
}

fn emit_changed(core: &Core, project_id: Ulid, brief: &Brief) {
    core.ctx.emit(
        EVENT_BRIEF_CHANGED,
        json!({ "project_id": project_id, "updated_at": brief.updated_at }),
    );
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BriefGetInput {
    pub project_id: Ulid,
}

impl Validate for BriefGetInput {}

/// `prm_brief_get` (FR-PRM-52).
pub struct PrmBriefGet;

impl Command for PrmBriefGet {
    const NAME: &'static str = "prm_brief_get";
    type Input = BriefGetInput;
    type Output = BriefView;

    fn run(core: &Core, input: BriefGetInput) -> CoreResult<BriefView> {
        let (dir, read_only) = open_project(core, input.project_id)?;
        let loaded = {
            let _io = lock(&core.chat.thread_io);
            load(&core.ctx, &dir, !read_only)?
        };
        Ok(BriefView::of(
            loaded.brief,
            read_only,
            loaded.corrupt_set_aside,
        ))
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BriefPutInput {
    pub project_id: Ulid,
    pub text: String,
}

impl Validate for BriefPutInput {
    fn validate(&self) -> CoreResult<()> {
        if self.text.chars().count() > MAX_BRIEF_CHARS {
            return Err(CoreError::invalid(
                "text",
                format!("the brief is at most {MAX_BRIEF_CHARS} characters"),
            ));
        }
        Ok(())
    }
}

/// `prm_brief_put` (FR-PRM-52/53): Save in the brief section, and Undo (a put of
/// `previous_text`). Keeps the old text as `previous_text`.
pub struct PrmBriefPut;

impl Command for PrmBriefPut {
    const NAME: &'static str = "prm_brief_put";
    type Input = BriefPutInput;
    type Output = BriefView;

    fn run(core: &Core, input: BriefPutInput) -> CoreResult<BriefView> {
        let (dir, read_only) = open_project(core, input.project_id)?;
        if read_only {
            return Err(read_only_error());
        }
        let (brief, changed) = {
            let _io = lock(&core.chat.thread_io);
            put(&core.ctx, &dir, &input.text, core.ctx.now())?
        };
        if changed {
            emit_changed(core, input.project_id, &brief);
        }
        Ok(BriefView::of(Some(brief), false, false))
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BriefAcceptInput {
    pub project_id: Ulid,
    pub proposal_id: Ulid,
}

impl Validate for BriefAcceptInput {}

/// `prm_chat_brief_accept` (FR-PRM-55): Save to brief. Replaces the brief with the proposal's
/// text (the old one kept as `previous_text`) and marks the card `saved_at`. The brief is
/// written first; marking the card is best effort, so a failure leaves the brief unchanged.
pub struct PrmChatBriefAccept;

impl Command for PrmChatBriefAccept {
    const NAME: &'static str = "prm_chat_brief_accept";
    type Input = BriefAcceptInput;
    type Output = BriefView;

    fn run(core: &Core, input: BriefAcceptInput) -> CoreResult<BriefView> {
        let pid = input.project_id;
        let (dir, read_only) = open_project(core, pid)?;
        if read_only {
            return Err(read_only_error());
        }
        let now = core.ctx.now();
        let _io = lock(&core.chat.thread_io);
        let live = core.chat.live_turns();
        // While the thread file can't be written its turns are in memory (§11).
        let memory = lock(&core.chat.rt).memory_of(pid).map(|(t, _)| t);
        let not_found = || CoreError::new(ErrorCode::NotFound, "no such proposal");
        let mut thread: Thread = memory
            .or_else(|| thread::load(&core.ctx, &dir, true, &live).thread)
            .ok_or_else(not_found)?;
        let proposal = thread
            .turns
            .iter_mut()
            .flat_map(|t| t.proposals.iter_mut())
            .find(|p| p.id == input.proposal_id)
            .ok_or_else(not_found)?;
        if proposal.kind != ProposalKind::Brief {
            return Err(CoreError::invalid(
                "proposal_id",
                "that proposal is a prompt, not a brief",
            ));
        }
        let (brief, changed) = put(&core.ctx, &dir, &proposal.text, now)?;
        proposal.saved_at = Some(now);
        thread.updated_at = now;
        // As Replace: a memory thread is written with its turns once the file can be written
        // again, else kept; a thread file that can't be written only misses the "Saved" mark.
        let saved = thread::save(&core.ctx, &dir, &thread).is_ok();
        {
            let mut rt = lock(&core.chat.rt);
            match rt.memory.as_mut().filter(|m| m.project_id == pid) {
                Some(_) if saved => rt.memory = None,
                Some(m) => m.thread = thread,
                None if !saved => {
                    tracing::warn!("the brief was saved; its card couldn't be marked saved");
                }
                None => {}
            }
        }
        if changed {
            emit_changed(core, pid, &brief);
        }
        Ok(BriefView::of(Some(brief), false, false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fr_prm_55_the_first_brief_block_only() {
        let reply = "Here.\n\n```prompt\na kitchen\n```\n\n```brief\n  A dwarven mine.\nNext: the forge.  \n```\n\n```brief\nsecond\n```";
        assert_eq!(
            proposal(reply).as_deref(),
            Some("A dwarven mine.\nNext: the forge.")
        );
        assert_eq!(proposal("```Brief\nx\n```").as_deref(), Some("x"));
        assert_eq!(proposal("no blocks"), None);
        assert_eq!(proposal("```prompt\nnot a brief\n```"), None);
        // An empty block isn't a card; the next non-empty one is.
        assert_eq!(
            proposal("```brief\n\n```\n```brief\ny\n```").as_deref(),
            Some("y")
        );
        // Over 4000 chars: shown as text, not a card, and no later block stands in.
        let long = "é".repeat(MAX_BRIEF_CHARS + 1);
        assert_eq!(
            proposal(&format!("```brief\n{long}\n```\n```brief\nz\n```")),
            None
        );
        let max = "é".repeat(MAX_BRIEF_CHARS);
        assert_eq!(proposal(&format!("```brief\n{max}\n```")), Some(max));
    }

    /// #78: as the chat's thread save: a brief save never brings a renamed folder back.
    #[test]
    fn fr_prj_56_a_brief_save_never_creates_a_renamed_folder_again() {
        let tmp = tempfile::tempdir().unwrap();
        let ctx = Context::deterministic(tmp.path().join("data"), Timestamp(0));
        let old = tmp.path().join("Crypt");
        let brief = Brief {
            schema_version: BRIEF_SCHEMA_VERSION,
            text: "A dwarven mine.".into(),
            updated_at: Timestamp(0),
            previous_text: None,
            extra: Extra::new(),
        };
        let err = save(&ctx, &old, &brief).unwrap_err();
        assert!(crate::project::is_folder_moved(&err), "{err:?}");
        assert!(!old.exists(), "the old folder isn't created again");
        std::fs::create_dir(&old).unwrap();
        save(&ctx, &old, &brief).unwrap();
        assert!(brief_path(&old).is_file());
    }

    #[test]
    fn fr_prm_52_brief_files_are_recognised() {
        for n in [
            "brief.json",
            "Brief.JSON",
            "brief-OTHERPC.json",
            "brief (2).json",
        ] {
            assert!(is_brief_file(n), "{n}");
        }
        for n in [
            "01J00000000000000000000000.json",
            "brief.corrupt-20261217-120000.json",
            "briefcase.json",
            ".brief.json.pf-tmp-x",
        ] {
            assert!(!is_brief_file(n), "{n}");
        }
    }
}
