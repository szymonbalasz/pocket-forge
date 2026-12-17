//! #77 slice 7 (FR-PRM-48–51, notice v2) on RGN's lab project (1200 × 900, a stored mask):
//! the `[Project]` block in the turn, the overview image and its cache, the current region and
//! the edit log. Fake chat backend, or the Claude Code adapter over a replay spawner to read the
//! stdin message. No test starts a process or calls the provider.

use std::sync::Arc;
use std::time::{Duration, Instant};

use pf_chat::backend::BackendMode;
use pf_chat::replay::{ReplaySpawner, Script};
use serde_json::{Value, json};
use ulid::Ulid;

use super::overview::{self, OVERVIEW_ID, STILL_LOADING};
use super::project_context::{self, BaseEntry, PxRect, RegionLine};
use crate::error::ErrorCode;
use crate::prompt::context::ChatHost;
use crate::region_edit::job_tests::Lab;

const SUCCESS_IMAGE: &str =
    include_str!("../../../../../fixtures/chat/claude-code/success-image.jsonl");

const CC_EXE: &str = if cfg!(windows) {
    r"C:\cc\claude.exe"
} else {
    "/cc/claude.exe"
};

fn pid(lab: &Lab) -> Ulid {
    lab.core
        .state()
        .project
        .as_ref()
        .unwrap()
        .manifest
        .project_id
}

fn consent(lab: &Lab) {
    lab.core
        .dispatch("prm_chat_consent", json!({"accept": true}))
        .unwrap();
}

fn publish(lab: &Lab, host: &str, input: Value) {
    lab.core
        .dispatch(
            "prm_context_publish",
            json!({"project_id": pid(lab), "host": host, "input": input}),
        )
        .unwrap();
}

fn send(lab: &Lab, text: &str) -> Value {
    lab.core
        .dispatch(
            "prm_chat_send",
            json!({"project_id": pid(lab), "text": text}),
        )
        .unwrap()
}

/// The ids and hashes of the images each user turn of the shown thread sent.
fn sent_images(lab: &Lab) -> Vec<Vec<(String, String)>> {
    let view = lab
        .core
        .dispatch("prm_chat_thread_get", json!({"project_id": pid(lab)}))
        .unwrap();
    view["thread"]["turns"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["role"] == "user")
        .map(|t| {
            t["context"]["images"]
                .as_array()
                .unwrap()
                .iter()
                .map(|i| {
                    (
                        i["id"].as_str().unwrap().to_owned(),
                        i["hash"].as_str().unwrap().to_owned(),
                    )
                })
                .collect()
        })
        .collect()
}

fn decoded_started(lab: &Lab) -> bool {
    lab.core
        .state()
        .project
        .as_ref()
        .unwrap()
        .decoded
        .is_started()
}

fn head(lab: &Lab) -> Value {
    lab.core.dispatch("project_get", json!({})).unwrap()["head_revision"].clone()
}

fn restore(lab: &Lab, rev: &Value) {
    lab.core
        .dispatch("project_restore_revision", json!({"rev_id": rev}))
        .unwrap();
}

/// Runs a fake region edit job and accepts its first candidate.
fn accept_one(lab: &Lab, prompt: &str) -> Ulid {
    let job = lab.run(prompt);
    let cand = lab.candidates(job)[0].id;
    lab.core
        .dispatch(
            "rgn_candidate_accept",
            json!({"job_id": job, "candidate_id": cand,
                   "blend": {"feather_px": 48, "colour_match": true}}),
        )
        .unwrap();
    job
}

fn no_region_draft(lab: &Lab) -> Value {
    let mut d = lab.draft("a kitchen");
    d["region"] = Value::Null;
    d["mask_id"] = Value::Null;
    d
}

/// A lab whose chat runs the Claude Code adapter over a replay spawner (the stdin is logged).
fn claude_lab() -> (Lab, Arc<ReplaySpawner>) {
    let clock = pf_chat::clock::FakeClock::new();
    let mut spawner: Option<Arc<ReplaySpawner>> = None;
    let lab = Lab::with_context(|ctx| {
        let status = json!({
            "loggedIn": true, "authMethod": "claude.ai", "subscriptionType": "max",
            "configDirectory": ctx.data_dir.join("claude-config").to_string_lossy(),
        })
        .to_string();
        let sp = Arc::new(
            ReplaySpawner::new(Arc::new(clock.clone()))
                .with_file(CC_EXE)
                .on_run(&["--version"], Some(0), "2.1.319 (Claude Code)")
                .on_run(&["auth", "status", "--json"], Some(0), &status),
        );
        ctx.chat.mode = BackendMode::ClaudeCode;
        ctx.chat.spawner = sp.clone();
        ctx.chat.clock = Arc::new(clock.clone());
        spawner = Some(sp);
    });
    lab.core
        .dispatch("prm_chat_settings_put", json!({ "claude_path": CC_EXE }))
        .unwrap();
    consent(&lab);
    (lab, spawner.unwrap())
}

fn stdin_text(line: &str) -> String {
    let v: Value = serde_json::from_str(line).unwrap();
    v["message"]["content"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["type"] == "text")
        .map(|c| c["text"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn fr_prm_48_every_turn_carries_the_project_block() {
    let (lab, sp) = claude_lab();
    sp.push_script(Script::recordings(&[SUCCESS_IMAGE, SUCCESS_IMAGE]));
    publish(&lab, "rgn", lab.draft("a kitchen"));
    send(&lab, "make this a kitchen");
    send(&lab, "now with a stove");
    let lines = sp.log().stdin(0);
    let first = stdin_text(&lines[0]);
    assert!(
        first.starts_with(
            "[Project]\n\
             Brief: (none yet)\n\
             Map: 1200×900 px\n\
             Overview: image 2\n\
             Current region: x 400, y 300, 300×200 px (of 1200×900), centre\n\
             Edits on the map now, oldest first:\n\
             Base: rooms.png\n\
             [/Project]\n\n[Context]\n"
        ),
        "{first}"
    );
    assert!(first.contains("2. Whole map (overview) ("));
    assert!(first.ends_with("make this a kitchen"));
    // The second turn: the overview is unchanged, so it isn't attached again.
    let second = stdin_text(&lines[1]);
    assert!(second.contains("Overview: unchanged since an earlier message\n"));
    let content: Value = serde_json::from_str(&lines[1]).unwrap();
    assert_eq!(content["message"]["content"].as_array().unwrap().len(), 1);
}

#[test]
fn fr_prm_49_the_overview_is_resent_only_when_the_map_changes_or_in_a_fresh_session() {
    let lab = Lab::new();
    consent(&lab);
    let before = head(&lab);
    accept_one(&lab, "kitchen");
    publish(&lab, "rgn", lab.draft("a kitchen"));
    send(&lab, "one");
    send(&lab, "two");
    // Undo the accept: the map changes, the session goes on (no new thread, FR-PRM-47).
    restore(&lab, &before);
    let out = send(&lab, "three");
    assert_eq!(out["fresh_session"], false);
    // A fresh session re-sends it (FR-PRM-35).
    lab.core
        .dispatch("prm_chat_session_end", json!({}))
        .unwrap();
    send(&lab, "four");
    let turns = sent_images(&lab);
    let ids = |t: &Vec<(String, String)>| t.iter().map(|i| i.0.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&turns[0]), ["rgn:overlay", OVERVIEW_ID]);
    assert!(turns[1].is_empty(), "nothing changed");
    // The overlay is the same crop (the region's pixels under the patch are the original's
    // again), the overview is not.
    assert!(turns[2].iter().any(|i| i.0 == OVERVIEW_ID));
    let ov = |t: &Vec<(String, String)>| t.iter().find(|i| i.0 == OVERVIEW_ID).cloned();
    assert_ne!(ov(&turns[0]), ov(&turns[2]), "the map changed: a new hash");
    assert_eq!(ids(&turns[3]), ["rgn:overlay", OVERVIEW_ID]);
    assert_eq!(
        ov(&turns[2]),
        ov(&turns[3]),
        "cached per head: the same hash (R138)"
    );
}

#[test]
fn fr_prm_49_never_a_full_decode_on_the_send_path() {
    let lab = Lab::new();
    consent(&lab);
    assert!(!decoded_started(&lab), "nothing decoded the original yet");
    // No region: the overlay needs no pixels, so only the overview could decode.
    publish(&lab, "rgn", no_region_draft(&lab));
    assert_eq!(
        overview::overview(&lab.core, pid(&lab)).unwrap_err(),
        STILL_LOADING
    );
    let out = send(&lab, "where is the door?");
    assert_eq!(
        out["context_summary"].as_str().unwrap().split(" · ").next(),
        Some("no image")
    );
    assert!(sent_images(&lab)[0].is_empty());
    assert!(!decoded_started(&lab), "the send decoded nothing");
    // Once the original is in memory (in the app, the background decode the overview starts;
    // here, the prefetch), a later turn attaches it.
    lab.core
        .dispatch("project_prefetch_original", json!({}))
        .unwrap();
    assert!(
        lab.core
            .state()
            .project
            .as_ref()
            .unwrap()
            .decoded
            .is_ready()
    );
    send(&lab, "and now?");
    let turns = sent_images(&lab);
    assert_eq!(turns[1].len(), 1);
    assert_eq!(turns[1][0].0, OVERVIEW_ID);
}

/// Opens the base image's tile pyramid (as the canvas does) and waits until it is built.
fn build_pyramid(lab: &Lab) {
    let (p, image_id) = {
        let s = lab.core.state();
        let m = &s.project.as_ref().unwrap().manifest;
        (m.project_id, m.original_image_id().unwrap())
    };
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        let out = lab
            .core
            .dispatch(
                "edt_tiles_open",
                json!({"project_id": p, "image_id": image_id}),
            )
            .unwrap();
        if out["levels"]
            .as_array()
            .unwrap()
            .iter()
            .all(|l| l["complete"] == true)
        {
            return;
        }
        assert!(Instant::now() < until, "the pyramid never finished");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn fr_prm_49_built_from_the_tile_pyramid() {
    // 3200 × 1600: level 1 (1600 × 800) reaches the overview's 1568 px.
    let lab = Lab::with_original(image::RgbImage::from_fn(3200, 1600, |x, y| {
        image::Rgb([(x % 251) as u8, (y % 241) as u8, ((x + y) % 256) as u8])
    }));
    build_pyramid(&lab);
    let p = pid(&lab);
    let img = overview::overview(&lab.core, p).unwrap();
    assert_eq!((img.w, img.h), (1568, 784));
    assert!(!decoded_started(&lab), "no decode of the original");
    // Cached per head: the same bytes again.
    assert_eq!(overview::overview(&lab.core, p).unwrap(), img);
}

#[test]
fn fr_prm_49_a_pyramid_smaller_than_the_overview_is_not_used() {
    // 1200 × 900: every level but the full-size one is smaller than the overview (1200 px),
    // so it waits for the decoded original rather than sticking at 600 px.
    let lab = Lab::new();
    build_pyramid(&lab);
    let p = pid(&lab);
    assert_eq!(overview::overview(&lab.core, p).unwrap_err(), STILL_LOADING);
    assert!(!decoded_started(&lab));
    lab.core
        .dispatch("project_prefetch_original", json!({}))
        .unwrap();
    let img = overview::overview(&lab.core, p).unwrap();
    assert_eq!((img.w, img.h), (1200, 900));
}

#[test]
fn fr_prm_50_current_region_from_the_published_draft() {
    let lab = Lab::new();
    let p = pid(&lab);
    let mut d = lab.draft("a kitchen");
    let pc = project_context::build(&lab.core, p, ChatHost::Rgn, &d);
    assert_eq!(
        pc.region,
        RegionLine::At(PxRect {
            x: 400,
            y: 300,
            w: 300,
            h: 200
        })
    );
    // Snapped as RGN snaps it (FR-RGN-01): rounded, clamped to the image.
    d["region"]["inner"] = json!({"x": 1000.4, "y": 800.6, "w": 400.0, "h": 300.0});
    let pc = project_context::build(&lab.core, p, ChatHost::Rgn, &d);
    assert_eq!(
        pc.region,
        RegionLine::At(PxRect {
            x: 1000,
            y: 801,
            w: 200,
            h: 99
        })
    );
    let block = project_context::project_block(&pc, None);
    assert!(
        block.contains("Current region: x 1000, y 801, 200×99 px (of 1200×900), bottom right\n")
    );
    let pc = project_context::build(&lab.core, p, ChatHost::Rgn, &no_region_draft(&lab));
    assert_eq!(pc.region, RegionLine::NoneYet);
    let pc = project_context::build(&lab.core, p, ChatHost::Gen, &d);
    assert_eq!(pc.region, RegionLine::Omitted);
}

#[test]
fn fr_prm_51_the_edit_log_follows_accepts_and_undo() {
    let lab = Lab::new();
    let p = pid(&lab);
    let d = lab.draft("a kitchen");
    let log = |lab: &Lab| {
        project_context::build(&lab.core, p, ChatHost::Rgn, &d)
            .edits
            .unwrap()
    };
    assert_eq!(log(&lab).base, BaseEntry::Original("rooms.png".into()));
    assert!(log(&lab).edits.is_empty());
    let before = head(&lab);
    accept_one(&lab, "a kitchen\nwith a stone floor");
    let after = head(&lab);
    let l = log(&lab);
    assert_eq!(l.edits.len(), 1);
    assert_eq!(
        l.edits[0].details,
        Some((
            PxRect {
                x: 400,
                y: 300,
                w: 300,
                h: 200
            },
            "a kitchen with a stone floor".to_owned()
        ))
    );
    // Undo: the accept is gone from the log (R140).
    restore(&lab, &before);
    assert!(log(&lab).edits.is_empty());
    // Redo, then the job file breaks: details unavailable (after the cache is dropped).
    restore(&lab, &after);
    assert_eq!(log(&lab).edits.len(), 1);
    let job_id = lab.core.state().project.as_ref().unwrap().manifest.layers[1]
        .job_id
        .unwrap();
    let job_file = lab
        .project_dir
        .join(crate::manifest::job_dir(job_id))
        .join(crate::job::JOB_FILE);
    std::fs::write(&job_file, "{ broken").unwrap();
    lab.core.chat.project_cache.clear();
    let l = log(&lab);
    assert_eq!(l.edits[0].n, 1);
    assert_eq!(l.edits[0].details, None);
}

#[test]
fn fr_prm_20_notice_v2_asks_a_v1_consent_again() {
    let lab = Lab::new();
    consent(&lab);
    let status = lab
        .core
        .dispatch("prm_chat_status", json!({"cached": true}))
        .unwrap();
    assert_eq!(status["notice_version"], 2);
    assert_eq!(status["consent"], true);
    lab.core
        .state()
        .settings
        .prompt_chat
        .consent
        .as_mut()
        .unwrap()
        .notice_version = 1;
    let status = lab
        .core
        .dispatch("prm_chat_status", json!({"cached": true}))
        .unwrap();
    assert_eq!(status["consent"], false, "a v1 consent asks again (R146)");
    publish(&lab, "rgn", lab.draft("a kitchen"));
    let e = lab
        .core
        .dispatch(
            "prm_chat_send",
            json!({"project_id": pid(&lab), "text": "hi"}),
        )
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::ConsentRequired);
}
