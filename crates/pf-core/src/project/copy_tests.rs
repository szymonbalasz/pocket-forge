//! FR-PRJ-71, 72: copies into the open project run without the state lock. Each race holds the
//! copy at a named source file through the filesystem seam, so nothing here depends on timing.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::Scope;
use std::time::Duration;

use serde_json::{Value, json};

use crate::context::{FaultAction, Faults, FsAttributes};
use crate::error::{CoreError, CoreResult, ErrorCode};
use crate::region_edit::job_tests::Lab;
use crate::test_support::{png_bytes, rename_dir, tree};

/// Only a hang gets this far.
const HUNG: Duration = Duration::from_secs(20);

/// Holds a copy when it comes to the source whose path ends with `at`, until released.
struct GateFs {
    at: &'static str,
    arrived: Mutex<Sender<()>>,
    go: Mutex<Receiver<()>>,
}

impl FsAttributes for GateFs {
    fn is_cloud_only(&self, path: &Path) -> bool {
        if path.ends_with(self.at) {
            let _ = self.arrived.lock().unwrap().send(());
            // An error means the gate was released (or the test failed): go on.
            let _ = self.go.lock().unwrap().recv();
        }
        false
    }

    fn hydrate(&self, _: &Path) -> std::io::Result<()> {
        Ok(())
    }
}

/// The test's end of a [`GateFs`]. Dropping it lets the copy go on.
struct Gate {
    arrived: Receiver<()>,
    _go: Sender<()>,
}

impl Gate {
    fn wait(&self) {
        self.arrived
            .recv_timeout(HUNG)
            .expect("the copy never reached the gate");
    }

    fn release(self) {}
}

fn gated_lab(at: &'static str) -> (Lab, Gate) {
    let (arrived_tx, arrived) = channel();
    let (go, go_rx) = channel();
    let lab = Lab::with_context(|ctx| {
        ctx.fs = Box::new(GateFs {
            at,
            arrived: Mutex::new(arrived_tx),
            go: Mutex::new(go_rx),
        });
    });
    (lab, Gate { arrived, _go: go })
}

/// Runs a command while the copy is held. It must answer before the copy goes on.
fn meanwhile<'s>(
    s: &'s Scope<'s, '_>,
    lab: &'s Lab,
    name: &'static str,
    input: Value,
) -> CoreResult<Value> {
    let (tx, rx) = channel();
    s.spawn(move || tx.send(lab.core.dispatch(name, input)));
    rx.recv_timeout(HUNG)
        .unwrap_or_else(|_| panic!("{name} waited for the copy"))
}

fn outside(lab: &Lab, rel: &str, shade: u8) -> PathBuf {
    let p = lab.dir.path().join("outside").join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, png_bytes(16, 12, shade)).unwrap();
    p
}

fn sources(lab: &Lab, names: &[&str]) -> Vec<PathBuf> {
    names
        .iter()
        .zip(1..)
        .map(|(n, shade)| outside(lab, n, shade))
        .collect()
}

fn add(lab: &Lab, paths: &[PathBuf]) -> CoreResult<Value> {
    lab.core.dispatch(
        "project_folder_add",
        json!({"folder": "references", "paths": paths}),
    )
}

fn drop_on_working(lab: &Lab, path: &Path) -> CoreResult<Value> {
    lab.core
        .dispatch("project_base_from_file", json!({"path": path}))
}

fn get(lab: &Lab) -> Value {
    lab.core.dispatch("project_get", json!({})).unwrap()
}

fn names(rows: &Value) -> Vec<&str> {
    let rows = rows.as_array().unwrap();
    rows.iter().map(|f| f["name"].as_str().unwrap()).collect()
}

fn references(dir: &Path) -> Vec<String> {
    tree(&dir.join("references"))
}

fn folder_changed(lab: &Lab) -> Vec<Value> {
    lab.events_named("project:folder-changed")
}

/// Another project in the same section, closed.
fn other_project(lab: &Lab) -> PathBuf {
    let src = outside(lab, "cellar.png", 200);
    let out = lab
        .core
        .dispatch("project_create", json!({"section": "maps", "paths": [src]}))
        .unwrap();
    PathBuf::from(out["items"][0]["path"].as_str().unwrap())
}

fn assert_busy(e: &CoreError) {
    assert_eq!(e.code, ErrorCode::Busy, "{e}");
    assert_eq!(
        e.message,
        "Files are being copied into this project. Try again in a moment."
    );
}

// ---------------------------------------------------------------- FR-PRJ-71 folder copies

#[test]
fn fr_prj_71_other_commands_answer_while_files_are_copied() {
    let (lab, gate) = gated_lab("b.png");
    let files = sources(&lab, &["a.png", "b.png"]);
    std::thread::scope(|s| {
        let copy = s.spawn(|| add(&lab, &files));
        gate.wait();
        let snap = meanwhile(s, &lab, "project_get", json!({})).unwrap();
        assert_eq!(snap["name"], "rooms");
        let draft = json!({"draft": {"final_prompt": "moss"}});
        meanwhile(s, &lab, "project_put_draft", draft).unwrap();
        gate.release();
        let out = copy.join().unwrap().unwrap();
        assert_eq!(names(&out), ["a.png", "b.png"]);
    });
    assert_eq!(folder_changed(&lab).len(), 1, "once per call");
}

#[test]
fn fr_prj_71_rename_during_a_copy_is_refused_as_busy() {
    let (lab, gate) = gated_lab("a.png");
    let files = sources(&lab, &["a.png"]);
    let rename = json!({"path": lab.project_dir, "name": "Vault"});
    std::thread::scope(|s| {
        let copy = s.spawn(|| add(&lab, &files));
        gate.wait();
        let e = meanwhile(s, &lab, "project_rename", rename.clone()).unwrap_err();
        assert_busy(&e);
        gate.release();
        copy.join().unwrap().unwrap();
    });
    assert_eq!(references(&lab.project_dir), ["a.png"]);
    lab.core.dispatch("project_rename", rename).unwrap();
}

#[test]
fn fr_prj_71_delete_during_a_copy_is_refused_as_busy() {
    let (lab, gate) = gated_lab("a.png");
    let files = sources(&lab, &["a.png"]);
    let delete = json!({"path": lab.project_dir});
    std::thread::scope(|s| {
        let copy = s.spawn(|| add(&lab, &files));
        gate.wait();
        let e = meanwhile(s, &lab, "project_delete", delete.clone()).unwrap_err();
        assert_busy(&e);
        gate.release();
        copy.join().unwrap().unwrap();
    });
    assert_eq!(references(&lab.project_dir), ["a.png"]);
    lab.core.dispatch("project_delete", delete).unwrap();
}

#[test]
fn fr_prj_71_close_during_a_copy_finishes_the_current_file_and_stops() {
    let (lab, gate) = gated_lab("b.png");
    let files = sources(&lab, &["a.png", "b.png", "c.png"]);
    let id = get(&lab)["project_id"].clone();
    std::thread::scope(|s| {
        let copy = s.spawn(|| add(&lab, &files));
        gate.wait();
        meanwhile(s, &lab, "project_close", json!({})).unwrap();
        // Closed, but a file is still on its way into the folder.
        let rename = json!({"path": lab.project_dir, "name": "Vault"});
        assert_busy(&meanwhile(s, &lab, "project_rename", rename).unwrap_err());
        let delete = json!({"path": lab.project_dir});
        assert_busy(&meanwhile(s, &lab, "project_delete", delete).unwrap_err());
        gate.release();
        let e = copy.join().unwrap().unwrap_err();
        assert_eq!(e.code, ErrorCode::Canceled);
        assert_eq!(names(&e.detail["items"]), ["a.png", "b.png"]);
    });
    assert_eq!(references(&lab.project_dir), ["a.png", "b.png"]);
    assert_eq!(
        folder_changed(&lab),
        [json!({"project_id": id, "folder": "references"})]
    );
}

#[test]
fn fr_prj_71_opening_another_project_during_a_copy_stops_it_and_copies_nothing_there() {
    let (lab, gate) = gated_lab("a.png");
    let other = other_project(&lab);
    let files = sources(&lab, &["a.png", "b.png"]);
    std::thread::scope(|s| {
        let copy = s.spawn(|| add(&lab, &files));
        gate.wait();
        meanwhile(s, &lab, "project_open", json!({"path": other})).unwrap();
        gate.release();
        assert_eq!(copy.join().unwrap().unwrap_err().code, ErrorCode::Canceled);
    });
    assert_eq!(references(&lab.project_dir), ["a.png"]);
    assert!(references(&other).is_empty());
}

/// A copy waiting for its turn belongs to the project it was asked for, not to the one that is
/// open once its turn comes.
#[test]
fn fr_prj_71_a_second_copy_waits_and_a_switch_stops_it_too() {
    let (lab, gate) = gated_lab("a.png");
    let other = other_project(&lab);
    let (first, second) = (sources(&lab, &["a.png"]), sources(&lab, &["b.png"]));
    std::thread::scope(|s| {
        let one = s.spawn(|| add(&lab, &first));
        gate.wait();
        let two = s.spawn(|| add(&lab, &second));
        while lab.core.copies.count() < 2 {
            assert!(!two.is_finished(), "the second copy didn't wait");
            std::thread::yield_now();
        }
        assert!(references(&lab.project_dir).is_empty());
        meanwhile(s, &lab, "project_open", json!({"path": other})).unwrap();
        gate.release();
        let e = one.join().unwrap().unwrap_err();
        assert_eq!(names(&e.detail["items"]), ["a.png"]);
        let e = two.join().unwrap().unwrap_err();
        assert_eq!(e.code, ErrorCode::Canceled);
        assert_eq!(e.detail["items"], json!([]));
    });
    assert_eq!(references(&lab.project_dir), ["a.png"]);
    assert!(references(&other).is_empty());
    assert_eq!(folder_changed(&lab).len(), 1);
}

#[test]
fn fr_prj_71_quitting_waits_for_the_file_being_copied() {
    let (lab, gate) = gated_lab("b.png");
    let files = sources(&lab, &["a.png", "b.png", "c.png"]);
    std::thread::scope(|s| {
        let copy = s.spawn(|| add(&lab, &files));
        gate.wait();
        let quit = s.spawn(|| (lab.core.finish_copies(HUNG), references(&lab.project_dir)));
        // The quit has stopped the copy; only then does the held file go on.
        while !lab.core.copies.stopping() {
            std::thread::yield_now();
        }
        gate.release();
        let (in_time, left) = quit.join().unwrap();
        assert!(in_time);
        assert_eq!(left, ["a.png", "b.png"], "whole files, no temp file");
        assert_eq!(copy.join().unwrap().unwrap_err().code, ErrorCode::Canceled);
    });
    assert!(
        lab.core.finish_copies(Duration::ZERO),
        "nothing to wait for"
    );
}

#[test]
fn fr_prj_71_quitting_gives_up_on_a_file_that_takes_too_long() {
    let (lab, gate) = gated_lab("a.png");
    let files = sources(&lab, &["a.png"]);
    std::thread::scope(|s| {
        let copy = s.spawn(|| add(&lab, &files));
        gate.wait();
        // A command that holds the state lock doesn't hold up the quit either.
        let state = lab.core.state();
        assert!(!lab.core.finish_copies(Duration::from_millis(20)));
        drop(state);
        assert!(!copy.is_finished(), "the file is still being copied");
        gate.release();
        copy.join().unwrap().unwrap_err();
    });
}

/// BL-54: the files that landed before the failure are announced.
#[test]
fn fr_prj_71_a_copy_that_fails_halfway_announces_the_files_that_landed() {
    let lab = Lab::new();
    let mut files = sources(&lab, &["a.png", "c.png"]);
    let missing = lab.dir.path().join("outside/gone.png");
    files.insert(1, missing.clone());
    assert_eq!(add(&lab, &files).unwrap_err().code, ErrorCode::NotFound);
    assert_eq!(references(&lab.project_dir), ["a.png"]);
    assert_eq!(folder_changed(&lab).len(), 1);
    // Nothing landed: nothing to announce.
    assert_eq!(add(&lab, &[missing]).unwrap_err().code, ErrorCode::NotFound);
    assert_eq!(folder_changed(&lab).len(), 1);
}

#[test]
fn fr_prj_71_a_folder_moved_during_a_copy_is_never_recreated() {
    let (lab, gate) = gated_lab("a.png");
    let files = sources(&lab, &["a.png"]);
    std::thread::scope(|s| {
        let copy = s.spawn(|| add(&lab, &files));
        gate.wait();
        rename_dir(&lab.project_dir, &lab.project_dir.with_file_name("moved"));
        gate.release();
        let e = copy.join().unwrap().unwrap_err();
        assert!(crate::project::is_folder_moved(&e), "{e}");
    });
    let e = add(&lab, &files).unwrap_err();
    assert!(crate::project::is_folder_moved(&e), "{e}");
    assert!(!lab.project_dir.exists(), "no ghost folder");
}

// ---------------------------------------------------------------- FR-PRJ-72 the base image

#[test]
fn fr_prj_72_a_base_image_refused_after_its_copy_deletes_that_copy() {
    let (lab, gate) = gated_lab("cave.png");
    let src = outside(&lab, "cave.png", 9);
    let working = tree(&lab.project_dir.join("working"));
    let head = get(&lab)["head_revision"].clone();
    std::thread::scope(|s| {
        let copy = s.spawn(|| drop_on_working(&lab, &src));
        gate.wait();
        let (tx, rx) = channel();
        let lab = &lab;
        s.spawn(move || tx.send(lab.submit("a mossy well")));
        let job = rx.recv_timeout(HUNG).expect("the submit waited");
        gate.release();
        let e = copy.join().unwrap().unwrap_err();
        assert_eq!(e.code, ErrorCode::JobActive);
        assert_eq!(e.detail["job_id"], json!(job));
    });
    assert_eq!(tree(&lab.project_dir.join("working")), working);
    assert_eq!(get(&lab)["head_revision"], head);
}

#[test]
fn fr_prj_72_a_refused_base_image_never_deletes_a_file_that_was_there() {
    let (lab, gate) = gated_lab("two/cave.png");
    let first = outside(&lab, "one/cave.png", 9);
    let again = outside(&lab, "two/cave.png", 9);
    let file = drop_on_working(&lab, &first).unwrap()["file"].clone();
    std::thread::scope(|s| {
        let copy = s.spawn(|| drop_on_working(&lab, &again));
        gate.wait();
        meanwhile(s, &lab, "project_close", json!({})).unwrap();
        gate.release();
        assert_eq!(copy.join().unwrap().unwrap_err().code, ErrorCode::Canceled);
    });
    assert!(lab.project_dir.join(file.as_str().unwrap()).is_file());
}

#[test]
fn fr_prj_72_rename_and_delete_wait_out_a_base_image_and_a_switch_cancels_it() {
    let (lab, gate) = gated_lab("cave.png");
    let other = other_project(&lab);
    let src = outside(&lab, "cave.png", 9);
    let before = [&lab.project_dir, &other].map(|d| tree(&d.join("working")));
    std::thread::scope(|s| {
        let copy = s.spawn(|| drop_on_working(&lab, &src));
        gate.wait();
        let rename = json!({"path": lab.project_dir, "name": "Vault"});
        assert_busy(&meanwhile(s, &lab, "project_rename", rename).unwrap_err());
        let delete = json!({"path": lab.project_dir});
        assert_busy(&meanwhile(s, &lab, "project_delete", delete).unwrap_err());
        meanwhile(s, &lab, "project_open", json!({"path": other})).unwrap();
        gate.release();
        assert_eq!(copy.join().unwrap().unwrap_err().code, ErrorCode::Canceled);
    });
    let after = [&lab.project_dir, &other].map(|d| tree(&d.join("working")));
    assert_eq!(after, before, "nothing left behind, nothing in the other");
}

#[test]
fn fr_prj_72_a_failed_commit_deletes_the_copy_unless_project_json_names_it() {
    for (fault, kept) in [
        ("after_temp:project.json", false),
        // The rename that commits happened: the file is the base image on disk.
        ("after_rename:project.json", true),
    ] {
        let mut lab = Lab::new();
        let src = outside(&lab, "cave.png", 9);
        Arc::get_mut(&mut lab.core.ctx).unwrap().faults =
            Faults::parse(fault, FaultAction::Error).unwrap();
        drop_on_working(&lab, &src).unwrap_err();
        let copy = lab.project_dir.join("working/cave.png");
        assert_eq!(copy.is_file(), kept, "{fault}");
    }
}

/// Undo of the drop goes back to what was there when it was committed, also when something else
/// was committed during the copy.
#[test]
fn fr_prj_72_the_base_image_names_the_revision_it_replaced() {
    let (lab, gate) = gated_lab("cave.png");
    let src = outside(&lab, "cave.png", 9);
    std::thread::scope(|s| {
        let copy = s.spawn(|| drop_on_working(&lab, &src));
        gate.wait();
        meanwhile(s, &lab, "project_save_revision", json!({})).unwrap();
        let saved = get(&lab)["head_revision"].clone();
        gate.release();
        let out = copy.join().unwrap().unwrap();
        assert_eq!(out["parent_revision"], saved);
        assert_eq!(get(&lab)["head_revision"], out["revision_id"]);
    });
}

// ---------------------------------------------------------------- timing

/// The numbers behind FR-PRJ-71: `project_get` while 10 × 64 MB are copied. Prints, never fails:
/// `cargo test -p pf-core copy_lock_timing -- --ignored --nocapture`.
#[test]
#[ignore = "timing, run by hand"]
fn copy_lock_timing() {
    let lab = Lab::new();
    let bytes = vec![7u8; 64 << 20];
    let files: Vec<PathBuf> = (0..10)
        .map(|i| {
            let p = lab.dir.path().join(format!("outside/big-{i}.bin"));
            std::fs::write(&p, &bytes).unwrap();
            p
        })
        .collect();
    std::thread::scope(|s| {
        let start = std::time::Instant::now();
        let copy = s.spawn(|| add(&lab, &files).unwrap());
        while references(&lab.project_dir).len() < 2 {
            std::hint::spin_loop();
        }
        let (mut calls, mut worst) = (0u32, Duration::ZERO);
        while !copy.is_finished() {
            let t = std::time::Instant::now();
            get(&lab);
            worst = worst.max(t.elapsed());
            calls += 1;
        }
        println!(
            "copy {:?}; project_get: {calls} calls, slowest {worst:?}",
            start.elapsed()
        );
    });
}
