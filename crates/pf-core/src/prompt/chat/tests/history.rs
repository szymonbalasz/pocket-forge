//! #77 slice 9: the chat history list (FR-PRM-57), the read-only view (58), Continue (59) and
//! the replay of earlier turns in a fresh session (60).

use std::time::Duration;

use pf_chat::replay::Script;
use serde_json::{Value, json};
use ulid::Ulid;

use super::super::history::copy_turns;
use super::super::message;
use super::super::thread::{self, Proposal, Thread, TurnState};
use super::{
    SUCCESS_IMAGE, TWO_PROPOSALS, chat_files, claude_lab, code, consent, events, lab, pid, publish,
    send, shown, streaming_turn, thread_new, thread_view,
};
use crate::error::{CoreError, ErrorCode};
use crate::region_edit::job_tests::Lab;
use crate::time::Timestamp;

fn list(lab: &Lab) -> Vec<Value> {
    lab.core
        .dispatch("prm_chat_threads_list", json!({"project_id": pid(lab)}))
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

fn read(lab: &Lab, id: impl serde::Serialize) -> Result<Value, CoreError> {
    lab.core.dispatch(
        "prm_chat_thread_read",
        json!({"project_id": pid(lab), "thread_id": id}),
    )
}

fn continue_(lab: &Lab, id: impl serde::Serialize) -> Result<Value, CoreError> {
    lab.core.dispatch(
        "prm_chat_thread_continue",
        json!({"project_id": pid(lab), "thread_id": id}),
    )
}

fn later(lab: &Lab) {
    lab.clock.advance(Duration::from_secs(60));
}

fn file_of(lab: &Lab, id: Ulid) -> Vec<u8> {
    std::fs::read(thread::thread_path(&lab.project_dir, id)).unwrap()
}

fn no_conflict_copies(lab: &Lab) -> bool {
    let state = lab.core.state();
    let p = state.project.as_ref().unwrap();
    !p.manifest
        .trash
        .iter()
        .any(|t| t.kind == crate::manifest::TrashKind::ConflictCopy)
}

#[test]
fn fr_prm_57_the_list_is_newest_first_with_its_fields() {
    let lab = lab();
    publish(&lab, "rgn", lab.draft("a kitchen"));
    send(&lab, "  a first\n chat ").unwrap();
    let a = shown(&lab);
    later(&lab);
    thread_new(&lab).unwrap();
    later(&lab);
    let long = format!("{}\nend", "w".repeat(100));
    send(&lab, &long).unwrap();
    let b = shown(&lab);
    // Not threads: a corrupt file, the brief (FR-PRM-52), a conflict copy.
    let dir = thread::chat_dir(&lab.project_dir);
    let corrupt = Ulid::from(77u128);
    std::fs::write(dir.join(format!("{corrupt}.json")), "{ not json").unwrap();
    std::fs::write(
        dir.join("brief.json"),
        r#"{"schema_version":1,"text":"x","updated_at":"2030-01-01T00:00:00Z"}"#,
    )
    .unwrap();
    std::fs::copy(
        thread::thread_path(&lab.project_dir, a.id),
        dir.join(format!("{}-OTHERPC.json", a.id)),
    )
    .unwrap();
    let files_before = chat_files(&lab);

    let rows = list(&lab);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(rows[0]["thread_id"], json!(b.id));
    assert_eq!(rows[0]["shown"], true);
    assert_eq!(rows[0]["turns"], 2);
    assert_eq!(rows[0]["created_at"], json!(b.created_at));
    assert_eq!(rows[0]["updated_at"], json!(b.updated_at));
    let title = rows[0]["title"].as_str().unwrap();
    assert_eq!(title.chars().count(), 80);
    assert_eq!(title, format!("{}…", "w".repeat(79)));
    assert!(rows[0].get("continued_from").is_none());
    assert!(rows[0].get("started_after").is_none());
    assert_eq!(rows[1]["thread_id"], json!(a.id));
    assert_eq!(rows[1]["shown"], false);
    assert_eq!(rows[1]["title"], "a first chat", "one line, trimmed");
    assert_eq!(
        chat_files(&lab),
        files_before,
        "listing writes nothing (the corrupt file isn't set aside here)"
    );

    // A fresh New chat is listed first, as "Empty chat", and is the current one.
    later(&lab);
    thread_new(&lab).unwrap();
    let rows = list(&lab);
    assert_eq!(rows.len(), 3);
    assert_eq!(
        (rows[0]["title"].clone(), rows[0]["turns"].clone()),
        (json!("Empty chat"), json!(0))
    );
    assert_eq!(rows[0]["shown"], true);
    assert_eq!(rows.iter().filter(|r| r["shown"] == true).count(), 1);
    // An auto thread carries its reason (the divider).
    super::super::start_after_commit(
        &lab.core,
        pid(&lab),
        thread::StartReason::Accepted,
        Ulid::from(5u128),
        12,
    );
    assert_eq!(
        list(&lab).len(),
        3,
        "the empty shown thread is kept as it is"
    );

    assert_eq!(
        lab.core
            .dispatch(
                "prm_chat_threads_list",
                json!({"project_id": Ulid::from(1u128)})
            )
            .unwrap_err()
            .code,
        ErrorCode::NoProject
    );
}

/// R94 / R97: a thread kept in memory (read-only project, an unwritable file) is listed, and
/// is the current one.
#[test]
fn fr_prm_57_an_in_memory_thread_is_listed() {
    let lab = lab();
    publish(&lab, "rgn", lab.draft("a kitchen"));
    send(&lab, "saved one").unwrap();
    let a = shown(&lab);
    lab.core.state().project.as_mut().unwrap().read_only =
        Some(crate::project::ReadOnlyReason::NewerVersion);
    later(&lab);
    thread_new(&lab).unwrap();
    send(&lab, "kept in memory").unwrap();
    let m = shown(&lab);
    assert_ne!(m.id, a.id);
    let rows = list(&lab);
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (rows[0]["thread_id"].clone(), rows[0]["shown"].clone()),
        (json!(m.id), json!(true))
    );
    assert_eq!(rows[0]["title"], "kept in memory");
    assert_eq!(rows[1]["thread_id"], json!(a.id));
    assert_eq!(rows[1]["shown"], false);
    // The read-only view reads the memory thread too.
    assert_eq!(
        read(&lab, m.id).unwrap()["turns"].as_array().unwrap().len(),
        2
    );
}

#[test]
fn fr_prm_58_read_returns_a_thread_without_writing() {
    let lab = lab();
    publish(&lab, "rgn", lab.draft("a kitchen"));
    send(&lab, "first").unwrap();
    let a = shown(&lab);
    thread_new(&lab).unwrap();
    let before = file_of(&lab, a.id);
    let t: Thread = serde_json::from_value(read(&lab, a.id).unwrap()).unwrap();
    assert_eq!(t.id, a.id);
    assert_eq!(t.turns, a.turns);
    assert_eq!(file_of(&lab, a.id), before);
    assert_eq!(code(read(&lab, Ulid::from(99u128))), ErrorCode::NotFound);
    // A corrupt file reads as not found and is left where it is.
    let corrupt = Ulid::from(77u128);
    let path = thread::thread_path(&lab.project_dir, corrupt);
    std::fs::write(&path, "{ not json").unwrap();
    assert_eq!(code(read(&lab, corrupt)), ErrorCode::NotFound);
    assert!(path.exists());
    assert_eq!(code(read(&lab, "nope")), ErrorCode::InvalidInput);
}

/// FR-PRM-58: History during a turn: the running reply reads as running (not interrupted), so
/// the shown thread keeps streaming.
#[test]
fn fr_prm_58_a_running_turn_stays_pending_in_the_view() {
    let (lab, out) = streaming_turn();
    let rows = list(&lab);
    assert_eq!(rows.len(), 1);
    let t = read(&lab, &rows[0]["thread_id"]).unwrap();
    assert_eq!(t["turns"][1]["id"], out["turn_id"]);
    assert_eq!(t["turns"][1]["state"], "pending");
    lab.core
        .dispatch("prm_chat_cancel", json!({"turn_id": out["turn_id"]}))
        .unwrap();
}

#[test]
fn fr_prm_59_continue_copies_the_chosen_thread_into_a_new_one() {
    let lab = lab();
    publish(&lab, "rgn", lab.draft("a kitchen"));
    send(&lab, "make this a kitchen").unwrap();
    let proposal = events(&lab, super::super::EVENT_TURN)[0]["proposals"][0]["id"].clone();
    lab.core
        .dispatch(
            "prm_chat_insert",
            json!({"project_id": pid(&lab), "proposal_id": proposal}),
        )
        .unwrap();
    let a = shown(&lab);
    assert!(a.turns[1].proposals[0].inserted_at.is_some());
    later(&lab);
    thread_new(&lab).unwrap();
    send(&lab, "something else").unwrap();
    let b = shown(&lab);
    later(&lab);
    let a_bytes = file_of(&lab, a.id);
    assert!(lab.core.chat.has_session());

    let out = continue_(&lab, a.id).unwrap();
    let n = shown(&lab);
    assert_eq!(out["thread_id"], json!(n.id));
    assert!(n.id != a.id && n.id != b.id);
    assert_eq!(n.continued_from, Some(a.id));
    assert_eq!(n.previous_thread_id, Some(b.id));
    assert_eq!(n.started_after, None);
    assert_eq!(n.turns.len(), a.turns.len());
    for (copy, orig) in n.turns.iter().zip(&a.turns) {
        assert_eq!(
            (
                &copy.text,
                copy.host,
                copy.role,
                copy.state,
                &copy.context,
                &copy.error
            ),
            (
                &orig.text,
                orig.host,
                orig.role,
                orig.state,
                &orig.context,
                &orig.error
            )
        );
        assert_eq!(
            copy.usage, None,
            "the footer counts this thread's spend only"
        );
    }
    assert_eq!(n.turns[1].proposals[0].text, a.turns[1].proposals[0].text);
    assert_eq!(n.turns[1].proposals[0].inserted_at, None);
    // R144: the chosen file is untouched; the shown one is retired, as New chat does.
    assert_eq!(file_of(&lab, a.id), a_bytes);
    assert!(
        thread::load_id(&lab.project_dir, b.id, &[])
            .unwrap()
            .retired_at
            .is_some()
    );
    let ev = events(&lab, super::super::EVENT_THREAD);
    let ev = ev.last().unwrap();
    assert_eq!(
        (ev["thread_id"].clone(), ev["continued_from"].clone()),
        (json!(n.id), json!(a.id))
    );
    // The session ended: the next turn replays (FR-PRM-60).
    assert!(!lab.core.chat.has_session());
    assert_eq!(thread_view(&lab)["fresh_session_next"], true);
    let rows = list(&lab);
    assert_eq!(rows[0]["thread_id"], json!(n.id));
    assert_eq!(rows[0]["continued_from"], json!(a.id));
    assert_eq!(rows[0]["title"], "make this a kitchen");
    // Replace works on a copied card: the copy is marked, the chosen file isn't (R144).
    lab.core
        .dispatch(
            "prm_chat_insert",
            json!({"project_id": pid(&lab), "proposal_id": n.turns[1].proposals[0].id}),
        )
        .unwrap();
    assert!(shown(&lab).turns[1].proposals[0].inserted_at.is_some());
    assert_eq!(file_of(&lab, a.id), a_bytes);

    // Errors: the shown thread, an unknown id, a running turn.
    assert_eq!(code(continue_(&lab, n.id)), ErrorCode::InvalidInput);
    assert_eq!(
        code(continue_(&lab, Ulid::from(99u128))),
        ErrorCode::NotFound
    );
    super::super::lock(&lab.core.chat.rt).running = Some(super::super::Running {
        turn_id: Ulid::nil(),
        user_turn_id: Ulid::nil(),
        project_id: pid(&lab),
        cancel: Default::default(),
        project_closed: false,
    });
    assert_eq!(code(continue_(&lab, a.id)), ErrorCode::Busy);
    super::super::lock(&lab.core.chat.rt).running = None;
    assert_eq!(shown(&lab).id, n.id, "nothing changed");

    // A thread can be continued twice; each copy names it.
    let again = continue_(&lab, a.id).unwrap();
    assert_eq!(shown(&lab).continued_from, Some(a.id));
    assert_eq!(shown(&lab).previous_thread_id, Some(n.id));
    assert_eq!(file_of(&lab, a.id), a_bytes);

    // #61 chain and stray rule: on reopen nothing is swept and the newest copy is shown.
    let files = chat_files(&lab);
    assert_eq!(files.len(), 4);
    assert!(thread::stray_files(&lab.project_dir).is_empty());
    let opened = lab.open();
    assert!(!opened.to_string().contains("chat_conflict_copy"));
    assert!(no_conflict_copies(&lab));
    assert_eq!(chat_files(&lab), files);
    assert_eq!(json!(shown(&lab).id), again["thread_id"]);
}

/// FR-PRM-59 + #61: Continue right after New chat: the empty shown thread is retired too, so
/// the open sweep never trashes it as a conflict copy.
#[test]
fn fr_prm_59_r147_continue_from_an_empty_new_chat_survives_the_sweep_unlisted() {
    let lab = lab();
    publish(&lab, "rgn", lab.draft("a kitchen"));
    send(&lab, "first").unwrap();
    let a = shown(&lab);
    later(&lab);
    thread_new(&lab).unwrap();
    let e = shown(&lab);
    assert!(e.turns.is_empty());
    later(&lab);
    continue_(&lab, a.id).unwrap();
    let n = shown(&lab);
    assert_eq!(n.previous_thread_id, Some(e.id));
    assert_eq!(n.continued_from, Some(a.id));
    assert!(
        thread::load_id(&lab.project_dir, e.id, &[])
            .unwrap()
            .retired_at
            .is_some()
    );
    // R147: the retired empty thread isn't listed (no "Empty chat" row); the file stays.
    let rows = list(&lab);
    let ids: Vec<Value> = rows.iter().map(|r| r["thread_id"].clone()).collect();
    assert_eq!(ids, [json!(n.id), json!(a.id)]);
    assert!(rows.iter().all(|r| r["title"] != "Empty chat"));
    assert!(thread::thread_path(&lab.project_dir, e.id).exists());
    assert!(thread::stray_files(&lab.project_dir).is_empty());
    let files = chat_files(&lab);
    assert_eq!(files.len(), 3);
    lab.open();
    assert!(no_conflict_copies(&lab));
    assert_eq!(chat_files(&lab), files);
    assert_eq!(shown(&lab).id, n.id);
}

/// FR-PRM-59 on a read-only project: the copy lives in memory (R94); nothing is written.
#[test]
fn fr_prm_59_continue_on_a_read_only_project_is_kept_in_memory() {
    let lab = lab();
    publish(&lab, "rgn", lab.draft("a kitchen"));
    send(&lab, "first").unwrap();
    let a = shown(&lab);
    thread_new(&lab).unwrap();
    send(&lab, "second").unwrap();
    let files = chat_files(&lab);
    let bytes: Vec<Vec<u8>> = files
        .iter()
        .map(|f| std::fs::read(thread::chat_dir(&lab.project_dir).join(f)).unwrap())
        .collect();
    lab.core.state().project.as_mut().unwrap().read_only =
        Some(crate::project::ReadOnlyReason::NewerVersion);
    continue_(&lab, a.id).unwrap();
    let n = shown(&lab);
    assert_eq!(n.continued_from, Some(a.id));
    assert_eq!(n.turns.len(), 2);
    assert_eq!(chat_files(&lab), files, "nothing written");
    for (f, b) in files.iter().zip(&bytes) {
        assert_eq!(
            &std::fs::read(thread::chat_dir(&lab.project_dir).join(f)).unwrap(),
            b
        );
    }
}

/// FR-PRM-59: pending turns are copied as `interrupted`.
#[test]
fn fr_prm_59_pending_turns_are_copied_as_interrupted() {
    let mut t = Thread::new(Ulid::from(1u128), Timestamp(0), "fake");
    let mut turn = shown_turn();
    turn.state = TurnState::Pending;
    turn.proposals.push(Proposal {
        id: Ulid::from(3u128),
        text: "p".into(),
        inserted_at: Some(Timestamp(5)),
        kind: Default::default(),
        saved_at: None,
    });
    t.turns.push(turn);
    let copied = copy_turns(&t);
    assert_eq!(copied[0].state, TurnState::Interrupted);
    assert_eq!(copied[0].proposals[0].inserted_at, None);
    assert_eq!(copied[0].text, "x");
}

/// FR-PRM-59 with FR-PRM-55: a saved brief card is copied as not saved (new in this thread);
/// its kind and text stay.
#[test]
fn fr_prm_59_a_copied_brief_card_is_not_marked_saved() {
    let mut t = Thread::new(Ulid::from(1u128), Timestamp(0), "fake");
    let mut turn = shown_turn();
    turn.proposals.push(Proposal {
        id: Ulid::from(3u128),
        text: "Plan: a mine.".into(),
        inserted_at: None,
        kind: thread::ProposalKind::Brief,
        saved_at: Some(Timestamp(7)),
    });
    t.turns.push(turn);
    let copied = copy_turns(&t);
    let p = &copied[0].proposals[0];
    assert_eq!(p.saved_at, None);
    assert_eq!(p.kind, thread::ProposalKind::Brief);
    assert_eq!(p.text, "Plan: a mine.");
}

fn shown_turn() -> thread::Turn {
    thread::Turn {
        id: Ulid::from(2u128),
        at: Timestamp(0),
        role: thread::Role::Assistant,
        host: crate::prompt::context::ChatHost::Rgn,
        text: "x".into(),
        state: TurnState::Done,
        error: None,
        context: None,
        proposals: Vec::new(),
        usage: None,
        fresh_session: false,
        extra: Default::default(),
    }
}

/// The text of a stdin line (a stream-json user message).
fn text_of(line: &str) -> String {
    let v: Value = serde_json::from_str(line).unwrap();
    v["message"]["content"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["type"] == "text")
        .map(|c| c["text"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>()
        .join("")
}

/// FR-PRM-60 / R145: a fresh session's first turn on a thread with turns starts with the
/// replay (after the host note, before the context); later turns of that session carry none;
/// a new thread's first turn has nothing to replay; a continued thread replays its copies.
#[test]
fn fr_prm_60_a_fresh_session_replays_the_earlier_turns_once() {
    let (lab, sp) = claude_lab();
    consent(&lab);
    for _ in 0..4 {
        sp.push_script(Script::recordings(&[SUCCESS_IMAGE, TWO_PROPOSALS]));
    }
    publish(&lab, "rgn", lab.draft("a kitchen"));
    send(&lab, "make this a kitchen").unwrap();
    send(&lab, "and a stove").unwrap();
    let a = shown(&lab);
    let first_reply = a.turns[1].text.trim().to_owned();
    assert!(!first_reply.is_empty());
    let log = sp.log();
    assert!(
        text_of(&log.stdin(0)[0]).starts_with("[Project]\n"),
        "nothing earlier"
    );
    assert!(
        text_of(&log.stdin(0)[1]).starts_with("[Project]\n"),
        "same session"
    );

    // The session ends (a restart, project close…): the next turn replays.
    lab.core
        .dispatch("prm_chat_session_end", json!({}))
        .unwrap();
    assert_eq!(send(&lab, "now a pantry").unwrap()["fresh_session"], true);
    send(&lab, "and shelves").unwrap();
    let log = sp.log();
    let replayed = text_of(&log.stdin(1)[0]);
    let expected = format!(
        "[Earlier in this chat]\nUser: make this a kitchen\nAssistant: {first_reply}\nUser: and a stove\nAssistant: {}\n[/Earlier in this chat]\n\n[Project]\n",
        a.turns[3].text.trim()
    );
    assert!(replayed.starts_with(&expected), "{replayed}");
    assert!(replayed.ends_with("now a pantry"));
    assert!(!replayed.contains("rgn:overlay"), "no images in the replay");
    assert!(
        text_of(&log.stdin(1)[1]).starts_with("[Project]\n"),
        "once per session"
    );

    // A New chat's first turn has nothing to replay.
    thread_new(&lab).unwrap();
    send(&lab, "a cellar").unwrap();
    assert!(text_of(&sp.log().stdin(2)[0]).starts_with("[Project]\n"));

    // Continue: the copies are replayed in the next (fresh) session.
    continue_(&lab, a.id).unwrap();
    send(&lab, "back to the kitchen").unwrap();
    let replayed = text_of(&sp.log().stdin(3)[0]);
    assert!(
        replayed.starts_with("[Earlier in this chat]\nUser: make this a kitchen\n"),
        "{replayed}"
    );
    assert!(replayed.contains("User: and shelves\n"));
    assert!(!replayed.contains("a cellar"));
}

/// FR-PRM-60: the order of the message parts: host note, replay, `[Project]`, `[Context]`.
#[test]
fn fr_prm_60_the_replay_sits_after_the_host_note_and_before_the_project_block() {
    assert_eq!(
        message::compose(
            Some("[Now on: New image]".into()),
            Some("[Earlier in this chat]\nUser: a\n[/Earlier in this chat]"),
            "[Project]\n[/Project]",
            "[Context]\n[/Context]",
            " hi ",
        ),
        "[Now on: New image]\n\n[Earlier in this chat]\nUser: a\n[/Earlier in this chat]\n\n[Project]\n[/Project]\n\n[Context]\n[/Context]\n\nhi"
    );
    assert_eq!(
        message::compose(
            None,
            None,
            "[Project]\n[/Project]",
            "[Context]\n[/Context]",
            "hi"
        ),
        "[Project]\n[/Project]\n\n[Context]\n[/Context]\n\nhi"
    );
}
