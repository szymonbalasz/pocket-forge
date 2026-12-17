//! #77 slice 8: the project brief (FR-PRM-52..55) on RGN's lab project, fake chat backend (and
//! the Claude Code adapter over a replay spawner for the recording and a canceled reply).

use std::sync::Arc;
use std::time::Duration;

use pf_chat::backend::BackendMode;
use pf_chat::replay::{ReplaySpawner, Script, Step};
use serde_json::{Value, json};

use super::super::brief::{self, BRIEF_FILE, EVENT_BRIEF_CHANGED, MAX_BRIEF_CHARS};
use super::super::thread;
use super::{CC_EXE, consent, events, lab, logged_in, pid, publish, send, thread_view, wait_for};
use crate::error::{CoreError, ErrorCode};
use crate::manifest::TrashKind;
use crate::region_edit::job_tests::Lab;

const BRIEF_PROPOSAL: &str =
    include_str!("../../../../../../fixtures/chat/claude-code/brief-proposal.jsonl");

fn get(lab: &Lab) -> Value {
    lab.core
        .dispatch("prm_brief_get", json!({"project_id": pid(lab)}))
        .unwrap()
}

fn put(lab: &Lab, text: &str) -> Result<Value, CoreError> {
    lab.core.dispatch(
        "prm_brief_put",
        json!({"project_id": pid(lab), "text": text}),
    )
}

fn accept(lab: &Lab, proposal_id: &Value) -> Result<Value, CoreError> {
    lab.core.dispatch(
        "prm_chat_brief_accept",
        json!({"project_id": pid(lab), "proposal_id": proposal_id}),
    )
}

fn set_case(lab: &Lab, case: &str) {
    lab.core
        .dispatch("prm_chat_fake_set_case", json!({"case": case}))
        .unwrap();
}

fn brief_file(lab: &Lab) -> std::path::PathBuf {
    brief::brief_path(&lab.project_dir)
}

fn chat_names(lab: &Lab) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(thread::chat_dir(&lab.project_dir))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn read_only(lab: &Lab) {
    lab.core.state().project.as_mut().unwrap().read_only =
        Some(crate::project::ReadOnlyReason::NewerVersion);
}

/// The last reply's proposals.
fn reply_proposals(lab: &Lab) -> Vec<Value> {
    let view = thread_view(lab);
    let turns = view["thread"]["turns"].as_array().unwrap();
    turns.last().unwrap()["proposals"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

#[test]
fn fr_prm_52_brief_storage_keeps_the_previous_text() {
    let lab = lab();
    let empty = get(&lab);
    assert_eq!(
        empty,
        json!({"text": "", "updated_at": null, "previous_text": null, "read_only": false,
               "corrupt_set_aside": false})
    );
    assert!(!brief_file(&lab).exists(), "a get writes nothing");

    let a = put(&lab, "A crypt under a chapel.").unwrap();
    assert_eq!(a["text"], "A crypt under a chapel.");
    assert_eq!(a["previous_text"], "");
    let b = put(&lab, "A crypt. Next: the ossuary.").unwrap();
    assert_eq!(b["previous_text"], "A crypt under a chapel.");
    assert_eq!(get(&lab), b);

    // On disk: §8's shape, temp → rename (no temp file left).
    let file: Value = serde_json::from_slice(&std::fs::read(brief_file(&lab)).unwrap()).unwrap();
    assert_eq!(file["schema_version"], 1);
    assert_eq!(file["text"], "A crypt. Next: the ossuary.");
    assert_eq!(file["previous_text"], "A crypt under a chapel.");
    assert_eq!(chat_names(&lab), [BRIEF_FILE]);

    // Each change announces itself; saving the same text again changes nothing, so it keeps the
    // one Undo level.
    assert_eq!(events(&lab, EVENT_BRIEF_CHANGED).len(), 2);
    assert_eq!(
        events(&lab, EVENT_BRIEF_CHANGED)[1],
        json!({"project_id": pid(&lab), "updated_at": b["updated_at"]})
    );
    assert_eq!(put(&lab, "A crypt. Next: the ossuary.").unwrap(), b);
    assert_eq!(events(&lab, EVENT_BRIEF_CHANGED).len(), 2);

    // Undo = a put of `previous_text`.
    let undone = put(&lab, b["previous_text"].as_str().unwrap()).unwrap();
    assert_eq!(undone["text"], "A crypt under a chapel.");
    assert_eq!(undone["previous_text"], "A crypt. Next: the ossuary.");
    // Clearing the brief is a save too.
    assert_eq!(put(&lab, "").unwrap()["text"], "");
}

#[test]
fn fr_prm_52_the_brief_is_at_most_4000_chars() {
    let lab = lab();
    let max = "é".repeat(MAX_BRIEF_CHARS);
    assert_eq!(put(&lab, &max).unwrap()["text"], max.as_str());
    let e = put(&lab, &format!("{max}x")).unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidInput);
    assert_eq!(e.field.as_deref(), Some("text"));
    assert_eq!(
        get(&lab)["text"],
        max.as_str(),
        "a refused put changes nothing"
    );
}

#[test]
fn fr_prm_52_a_read_only_project_shows_the_brief_but_never_writes_it() {
    let lab = lab();
    set_case(&lab, "brief_proposal");
    publish(&lab, "rgn", lab.draft("a kitchen"));
    send(&lab, "keep the plan").unwrap();
    put(&lab, "Mine.").unwrap();
    let before = std::fs::read(brief_file(&lab)).unwrap();
    read_only(&lab);

    let view = get(&lab);
    assert_eq!(
        (view["text"].clone(), view["read_only"].clone()),
        (json!("Mine."), json!(true))
    );
    assert_eq!(put(&lab, "Theirs.").unwrap_err().code, ErrorCode::ReadOnly);
    let card = reply_proposals(&lab)
        .into_iter()
        .find(|p| p["kind"] == "brief")
        .unwrap();
    assert_eq!(
        accept(&lab, &card["id"]).unwrap_err().code,
        ErrorCode::ReadOnly
    );
    assert_eq!(std::fs::read(brief_file(&lab)).unwrap(), before);
}

#[test]
fn fr_prm_52_a_locked_brief_file_is_refused_and_unchanged() {
    let lab = Lab::with_context(|ctx| {
        ctx.faults = crate::context::Faults::parse(
            &format!("after_temp:{BRIEF_FILE}"),
            crate::context::FaultAction::Locked,
        )
        .unwrap();
    });
    consent(&lab);
    let e = put(&lab, "A plan.").unwrap_err();
    assert_eq!(e.code, ErrorCode::Locked);
    assert!(!brief_file(&lab).exists());
    assert!(events(&lab, EVENT_BRIEF_CHANGED).is_empty());
    assert_eq!(
        chat_names(&lab),
        Vec::<String>::new(),
        "no temp file is left"
    );
}

#[test]
fn fr_prm_52_a_corrupt_brief_is_set_aside_and_read_as_empty() {
    let lab = lab();
    std::fs::create_dir_all(thread::chat_dir(&lab.project_dir)).unwrap();
    std::fs::write(brief_file(&lab), b"{ not json").unwrap();

    // Read-only: shown as empty, nothing renamed.
    read_only(&lab);
    let view = get(&lab);
    assert_eq!(
        (view["text"].clone(), view["corrupt_set_aside"].clone()),
        (json!(""), json!(false))
    );
    assert!(brief_file(&lab).exists());
    lab.core.state().project.as_mut().unwrap().read_only = None;

    let view = get(&lab);
    assert_eq!(view["text"], "");
    assert_eq!(view["corrupt_set_aside"], true);
    let names = chat_names(&lab);
    assert_eq!(names.len(), 1);
    assert!(
        names[0].starts_with("brief.corrupt-") && names[0].ends_with(".json"),
        "{names:?}"
    );
    // The next save starts from empty.
    assert_eq!(put(&lab, "Fresh.").unwrap()["previous_text"], "");
}

/// FR-PRM-52 / FR-PRJ-34: a brief conflict copy: the later `updated_at` stays `brief.json`,
/// the other goes to the trash as `conflict_copy`, with a notice; nothing is merged.
#[test]
fn fr_prm_52_a_brief_conflict_copy_goes_to_the_trash() {
    let lab = lab();
    put(&lab, "mine").unwrap();
    let mut theirs: brief::Brief =
        serde_json::from_slice(&std::fs::read(brief_file(&lab)).unwrap()).unwrap();
    theirs.text = "theirs".into();
    theirs.updated_at = theirs.updated_at.plus(Duration::from_secs(60));
    let copy = thread::chat_dir(&lab.project_dir).join("brief-OTHERPC.json");
    std::fs::write(&copy, serde_json::to_vec(&theirs).unwrap()).unwrap();

    lab.open(); // the open sweep settles copies and commits the trash move
    assert_eq!(
        get(&lab)["text"],
        "theirs",
        "the later updated_at stays the brief"
    );
    let state = lab.core.state();
    let p = state.project.as_ref().unwrap();
    let rel = ".pforge/chat/brief-OTHERPC.json";
    let item = p
        .manifest
        .trash
        .iter()
        .find(|t| t.kind == TrashKind::ConflictCopy && t.files.iter().any(|f| f == rel))
        .expect("a conflict_copy trash item");
    let trashed: brief::Brief =
        serde_json::from_slice(&std::fs::read(p.path(&item.trashed_path(rel))).unwrap()).unwrap();
    assert_eq!(trashed.text, "mine", "the trash keeps the other version");
    assert!(p.warnings.iter().any(|w| w.code == "brief_conflict_copy"));
    assert!(!p.warnings.iter().any(|w| w.code == "chat_conflict_copy"));
    assert!(!copy.exists());
}

#[test]
fn fr_prm_52_an_older_brief_copy_is_trashed_and_the_brief_kept() {
    let lab = lab();
    put(&lab, "mine").unwrap();
    let mut older: brief::Brief =
        serde_json::from_slice(&std::fs::read(brief_file(&lab)).unwrap()).unwrap();
    older.text = "older".into();
    older.updated_at = crate::time::Timestamp(older.updated_at.0 - 60_000);
    let copy = thread::chat_dir(&lab.project_dir).join("brief (2).json");
    std::fs::write(&copy, serde_json::to_vec(&older).unwrap()).unwrap();
    lab.open();
    assert_eq!(get(&lab)["text"], "mine");
    assert!(!copy.exists(), "the copy went to the trash");
}

/// FR-PRM-52: `brief.json` is never a thread: not shown, not a stray of the thread rule (so
/// the open sweep never trashes it), and no thread conflict notice.
#[test]
fn fr_prm_52_brief_json_is_never_treated_as_a_thread() {
    let lab = lab();
    put(&lab, "The plan.").unwrap();
    assert!(
        thread::load(&lab.core.ctx, &lab.project_dir, true, &[])
            .thread
            .is_none()
    );
    publish(&lab, "rgn", lab.draft("a kitchen"));
    send(&lab, "hello").unwrap();
    // A brief copy is no thread copy either.
    std::fs::copy(
        brief_file(&lab),
        thread::chat_dir(&lab.project_dir).join("brief-OTHERPC.json"),
    )
    .unwrap();
    let shown = thread_view(&lab)["thread"]["id"].clone();
    assert!(!shown.is_null());
    assert_eq!(
        thread::stray_files(&lab.project_dir),
        Vec::<String>::new(),
        "the thread rule ignores the brief and its copies"
    );

    lab.open();
    assert_eq!(get(&lab)["text"], "The plan.");
    assert_eq!(thread_view(&lab)["thread"]["id"], shown);
    let state = lab.core.state();
    let p = state.project.as_ref().unwrap();
    assert!(!p.warnings.iter().any(|w| w.code == "chat_conflict_copy"));
    let trashed: Vec<&String> = p
        .manifest
        .trash
        .iter()
        .flat_map(|t| t.files.iter())
        .collect();
    assert!(
        !trashed.iter().any(|f| f.ends_with("/brief.json")),
        "{trashed:?}"
    );
}

/// FR-PRM-55: a reply's first `brief` block is a brief proposal, stored with `kind: "brief"`
/// beside the prompt proposals (not counted toward their three); Save to brief replaces the
/// brief, keeps the old text and marks the card; Undo puts the old text back.
#[test]
fn fr_prm_55_save_to_brief_and_undo() {
    let lab = lab();
    put(&lab, "Old plan.").unwrap();
    set_case(&lab, "brief_proposal");
    publish(&lab, "rgn", lab.draft("a kitchen"));
    send(&lab, "a dwarven mine").unwrap();

    let proposals = reply_proposals(&lab);
    assert_eq!(proposals.len(), 2, "{proposals:?}");
    let (prompt, card) = (&proposals[0], &proposals[1]);
    assert!(prompt.get("kind").is_none(), "absent kind = prompt");
    assert_eq!(card["kind"], "brief");
    assert_eq!(
        card["text"],
        "Plan: a dwarven mine\nDone: nothing yet.\nNext: follow the plan."
    );
    let turn_event = events(&lab, super::super::EVENT_TURN)
        .last()
        .unwrap()
        .clone();
    assert_eq!(turn_event["proposals"][1]["kind"], "brief");
    // Nothing changes the brief without the click.
    assert_eq!(get(&lab)["text"], "Old plan.");

    // Replace never takes a brief, and Save to brief never takes a prompt.
    let insert = lab.core.dispatch(
        "prm_chat_insert",
        json!({"project_id": pid(&lab), "proposal_id": card["id"]}),
    );
    assert_eq!(insert.unwrap_err().code, ErrorCode::InvalidInput);
    assert_eq!(
        accept(&lab, &prompt["id"]).unwrap_err().code,
        ErrorCode::InvalidInput
    );
    assert_eq!(
        accept(&lab, &json!(ulid::Ulid::from(7u128)))
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );

    let before = events(&lab, EVENT_BRIEF_CHANGED).len();
    let saved = accept(&lab, &card["id"]).unwrap();
    assert_eq!(saved["text"], card["text"]);
    assert_eq!(saved["previous_text"], "Old plan.");
    assert_eq!(events(&lab, EVENT_BRIEF_CHANGED).len(), before + 1);
    let marked = reply_proposals(&lab);
    assert_eq!(marked[1]["saved_at"], saved["updated_at"]);
    assert!(marked[0].get("saved_at").is_none());

    // Undo (the toast) restores `previous_text`.
    let undone = put(&lab, saved["previous_text"].as_str().unwrap()).unwrap();
    assert_eq!(undone["text"], "Old plan.");
    assert_eq!(get(&lab)["text"], "Old plan.");
}

/// A replay lab running the Claude Code adapter (the recording, a stopped reply).
fn replay_lab(inline: bool) -> (Lab, Arc<ReplaySpawner>) {
    replay_lab_with(inline, |_| {})
}

/// [`replay_lab`] with more context set up (faults).
fn replay_lab_with(
    inline: bool,
    more: impl FnOnce(&mut crate::context::Context),
) -> (Lab, Arc<ReplaySpawner>) {
    let mut spawner = None;
    let lab = Lab::with_context(|ctx| {
        more(ctx);
        let clock: Arc<dyn pf_chat::clock::Clock> = Arc::new(pf_chat::clock::SystemClock::new());
        let sp = Arc::new(
            ReplaySpawner::new(clock.clone())
                .with_file(CC_EXE)
                .on_run(&["--version"], Some(0), "2.1.319")
                .on_run(
                    &["auth", "status", "--json"],
                    Some(0),
                    &logged_in(&ctx.data_dir),
                ),
        );
        ctx.chat.mode = BackendMode::ClaudeCode;
        ctx.chat.spawner = sp.clone();
        ctx.chat.clock = clock;
        ctx.inline_background = inline;
        spawner = Some(sp);
    });
    lab.core
        .dispatch("prm_chat_settings_put", json!({ "claude_path": CC_EXE }))
        .unwrap();
    consent(&lab);
    publish(&lab, "rgn", lab.draft("a kitchen"));
    (lab, spawner.unwrap())
}

/// FR-PRM-55/56: the recording's reply gives one prompt card and one brief card.
#[test]
fn fr_prm_56_the_recordings_brief_becomes_a_card() {
    let (lab, sp) = replay_lab(true);
    sp.push_script(Script::recordings(&[BRIEF_PROPOSAL]));
    send(&lab, "note the plan").unwrap();
    let proposals = reply_proposals(&lab);
    let kinds: Vec<Value> = proposals.iter().map(|p| p["kind"].clone()).collect();
    assert_eq!(kinds, [Value::Null, json!("brief")]);
    assert!(
        proposals[1]["text"]
            .as_str()
            .unwrap()
            .starts_with("A dwarven mine battlemap for a one-shot.")
    );
}

/// FR-PRM-55: a stopped reply has no card, even with a whole `brief` block in its text.
#[test]
fn fr_prm_55_a_canceled_reply_has_no_brief_card() {
    let (lab, sp) = replay_lab(false);
    let assistant = |t: &str| {
        Step::Line(
            json!({"type":"assistant","message":{"content":[{"type":"text","text":t}]}})
                .to_string(),
        )
    };
    sp.push_script(Script {
        turns: vec![vec![
            assistant("Plan noted.\n```brief\nA plan.\n```\n"),
            Step::Delay(Duration::from_secs(20)),
            assistant("never"),
        ]],
        stderr: String::new(),
    });
    let out = send(&lab, "go").unwrap();
    wait_for(&lab, super::super::EVENT_DELTA);
    lab.core
        .dispatch("prm_chat_cancel", json!({"turn_id": out["turn_id"]}))
        .unwrap();
    wait_for(&lab, super::super::EVENT_TURN);
    let end = events(&lab, super::super::EVENT_TURN)[0].clone();
    assert_eq!(end["state"], "canceled");
    assert!(end.get("proposals").is_none());
    let view = thread_view(&lab);
    let reply = view["thread"]["turns"].as_array().unwrap()[1].clone();
    assert!(reply["text"].as_str().unwrap().contains("```brief"));
    assert!(reply.get("proposals").is_none());
}

/// FR-PRM-53: the brief section's collapsed or expanded state is remembered per machine with
/// the dock (`prompt_chat.dock.brief_open`), without touching the dock's other fields.
#[test]
fn fr_prm_53_brief_open_is_remembered_with_the_dock() {
    let lab = lab();
    let dock = |v: Value| {
        lab.core
            .dispatch("prm_chat_settings_put", json!({ "dock": v }))
            .unwrap()["dock"]
            .clone()
    };
    let before = dock(json!({"open": true, "width": 500}));
    assert!(before.get("brief_open").is_none(), "absent = collapsed");
    let after = dock(json!({"brief_open": true}));
    assert_eq!(
        after,
        json!({"open": true, "width": 500, "brief_open": true})
    );
    let saved: Value = serde_json::from_slice(
        &std::fs::read(lab.core.ctx.data_dir.join("settings.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(saved["prompt_chat"]["dock"]["brief_open"], true);
    assert_eq!(dock(json!({"open": false}))["brief_open"], true);
}

/// The text of the user message the adapter wrote to the child's stdin for turn `n`.
fn sent_text(sp: &ReplaySpawner, n: usize) -> String {
    let line: Value = serde_json::from_str(&sp.log().stdin(0)[n]).unwrap();
    let content = line["message"]["content"].as_array().unwrap();
    content.last().unwrap()["text"].as_str().unwrap().to_owned()
}

fn user_contexts(lab: &Lab) -> Vec<Value> {
    thread_view(lab)["thread"]["turns"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["role"] == "user")
        .map(|t| t["context"].clone())
        .collect()
}

/// FR-PRM-54: every turn sends the brief as saved at send time in the `[Project]` block
/// (FR-PRM-48: `Brief:` on its own line, then the text) and records its `updated_at`; with no
/// brief the line reads `(none yet)` and nothing is recorded.
#[test]
fn fr_prm_54_each_turn_sends_the_saved_brief_and_records_it() {
    let (lab, sp) = replay_lab(true);
    sp.push_script(Script::recordings(&[
        BRIEF_PROPOSAL,
        BRIEF_PROPOSAL,
        BRIEF_PROPOSAL,
    ]));
    send(&lab, "first").unwrap();
    let first = sent_text(&sp, 0);
    assert!(first.contains("[Project]\nBrief: (none yet)\n"), "{first}");
    assert!(user_contexts(&lab)[0].get("brief_updated_at").is_none());

    let saved = put(&lab, "A dwarven mine.\nNext: the forge.").unwrap();
    send(&lab, "second").unwrap();
    let second = sent_text(&sp, 1);
    assert!(
        second.contains("[Project]\nBrief:\nA dwarven mine.\nNext: the forge.\nMap: "),
        "{second}"
    );
    assert!(second.find("[Project]") < second.find("[Context]"));
    assert_eq!(
        user_contexts(&lab)[1]["brief_updated_at"],
        saved["updated_at"]
    );

    // A brief saved between turns reaches the next turn (§11).
    let again = put(&lab, "Changed plan.").unwrap();
    send(&lab, "third").unwrap();
    assert!(sent_text(&sp, 2).contains("Brief:\nChanged plan.\n"));
    assert_eq!(
        user_contexts(&lab)[2]["brief_updated_at"],
        again["updated_at"]
    );
}

/// FR-PRM-48/54: a brief that can't be read leaves its line out with a note; the turn runs.
#[test]
fn fr_prm_54_an_unreadable_brief_leaves_the_line_out_with_a_note() {
    let (lab, sp) = replay_lab_with(true, |ctx| {
        ctx.faults = crate::context::Faults::parse(
            &format!("on_read:{BRIEF_FILE}"),
            crate::context::FaultAction::Error,
        )
        .unwrap();
    });
    std::fs::create_dir_all(thread::chat_dir(&lab.project_dir)).unwrap();
    std::fs::write(
        brief_file(&lab),
        serde_json::to_vec(&json!({"schema_version": 1, "text": "Secret plan.",
                                   "updated_at": 5}))
        .unwrap(),
    )
    .unwrap();
    sp.push_script(Script::recordings(&[BRIEF_PROPOSAL]));
    send(&lab, "go").unwrap();
    let text = sent_text(&sp, 0);
    assert!(!text.contains("Brief:"), "{text}");
    assert!(
        text.contains("Note: the brief couldn't be read\n[/Project]"),
        "{text}"
    );
    assert!(user_contexts(&lab)[0].get("brief_updated_at").is_none());
    assert_eq!(thread_view(&lab)["thread"]["turns"][1]["state"], "done");
}
