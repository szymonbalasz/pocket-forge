//! FR-UPD-21: the update commands through the fake seam. No test reaches GitHub.

use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use tauri::async_runtime::block_on;
use tauri_plugin_updater::Error as E;

use super::*;

/// A future that stays pending until the gate opens (a check in flight).
#[derive(Clone, Default)]
struct Gate(Arc<Mutex<(bool, Vec<Waker>)>>);

impl Gate {
    fn open(&self) {
        let wakers = {
            let mut g = self.0.lock().unwrap();
            g.0 = true;
            std::mem::take(&mut g.1)
        };
        wakers.into_iter().for_each(Waker::wake);
    }

    fn wait(&self) -> impl Future<Output = ()> + Send + 'static {
        let g = self.clone();
        std::future::poll_fn(move |cx: &mut Context<'_>| {
            let mut s = g.0.lock().unwrap();
            if s.0 {
                Poll::Ready(())
            } else {
                s.1.push(cx.waker().clone());
                Poll::Pending
            }
        })
    }
}

#[derive(Default)]
struct Log(Mutex<Vec<String>>);

impl Log {
    fn push(&self, s: impl Into<String>) {
        self.0.lock().unwrap().push(s.into());
    }

    fn all(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

/// What the fake release does when downloaded and installed.
#[derive(Clone)]
struct Plan {
    chunks: usize,
    download: Result<(), UpdateError>,
    install: Result<(), UpdateError>,
}

impl Default for Plan {
    fn default() -> Self {
        Plan {
            chunks: 3,
            download: Ok(()),
            install: Ok(()),
        }
    }
}

struct FakeRelease {
    log: Arc<Log>,
    plan: Plan,
}

impl Release for FakeRelease {
    fn current(&self) -> String {
        "0.1.1".into()
    }

    fn version(&self) -> String {
        "0.1.2".into()
    }

    fn notes(&self) -> Option<String> {
        Some("abc1234 a change".into())
    }

    fn download(
        &self,
        timeout: Duration,
        mut on_chunk: OnChunk,
    ) -> BoxFut<'_, Result<Vec<u8>, UpdateError>> {
        self.log
            .push(format!("download timeout={}s", timeout.as_secs()));
        for _ in 0..self.plan.chunks {
            on_chunk(10, Some(30));
        }
        let r = self.plan.download.clone().map(|()| vec![1, 2, 3]);
        Box::pin(std::future::ready(r))
    }

    fn install(&self, bytes: &[u8]) -> Result<(), UpdateError> {
        self.log.push(format!("install {} bytes", bytes.len()));
        self.plan.install.clone()
    }
}

/// The fake source: answers each check with `answer`, after `gate` opens.
struct FakeSource {
    log: Arc<Log>,
    calls: AtomicUsize,
    gate: Option<Gate>,
    answer: Mutex<Result<bool, UpdateError>>,
    plan: Plan,
}

impl FakeSource {
    fn new(answer: Result<bool, UpdateError>) -> Arc<Self> {
        Self::with(answer, None, Plan::default())
    }

    fn with(answer: Result<bool, UpdateError>, gate: Option<Gate>, plan: Plan) -> Arc<Self> {
        Arc::new(FakeSource {
            log: Arc::default(),
            calls: AtomicUsize::new(0),
            gate,
            answer: Mutex::new(answer),
            plan,
        })
    }
}

impl Source for FakeSource {
    fn current(&self) -> String {
        "0.1.1".into()
    }

    fn check(
        &self,
        timeout: Duration,
    ) -> BoxFut<'_, Result<Option<Arc<dyn Release>>, UpdateError>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.log
            .push(format!("check timeout={}s", timeout.as_secs()));
        let gate = self.gate.clone();
        Box::pin(async move {
            if let Some(g) = gate {
                g.wait().await;
            }
            let answer = self.answer.lock().unwrap().clone();
            answer.map(|newer| {
                newer.then(|| {
                    Arc::new(FakeRelease {
                        log: self.log.clone(),
                        plan: self.plan.clone(),
                    }) as Arc<dyn Release>
                })
            })
        })
    }
}

/// Records what the install did to the app.
#[derive(Default)]
struct FakeHost {
    log: Log,
    exiting: Mutex<bool>,
}

impl Host for FakeHost {
    fn progress(&self, downloaded: u64, total: Option<u64>) {
        self.log.push(format!("progress {downloaded}/{total:?}"));
    }

    fn begin_swap(&self) -> bool {
        self.log.push("begin_swap");
        let mut e = self.exiting.lock().unwrap();
        !std::mem::replace(&mut *e, true)
    }

    fn swap_failed(&self) {
        self.log.push("swap_failed");
        *self.exiting.lock().unwrap() = false;
    }

    fn teardown(&self) {
        self.log.push("teardown");
    }

    fn restart(&self) {
        self.log.push("restart");
    }
}

fn updates(source: &Arc<FakeSource>) -> Arc<Updates> {
    Updates::new(Some(source.clone() as Arc<dyn Source>))
}

fn available() -> CheckOutput {
    CheckOutput::Available {
        current: "0.1.1".into(),
        version: "0.1.2".into(),
        notes: Some("abc1234 a change".into()),
    }
}

#[test]
fn fr_upd_02_disabled_refuses_both_commands_and_makes_no_call() {
    let u = Updates::new(None);
    assert_eq!(block_on(u.check()), Err(UpdateError::Disabled));
    let host = Arc::new(FakeHost::default());
    assert_eq!(
        block_on(u.install(host.clone())),
        Err(UpdateError::Disabled)
    );
    assert!(host.log.all().is_empty());
}

#[test]
fn fr_upd_04_check_answers_up_to_date_or_available() {
    let src = FakeSource::new(Ok(false));
    let u = updates(&src);
    assert_eq!(
        block_on(u.check()),
        Ok(CheckOutput::UpToDate {
            current: "0.1.1".into()
        })
    );
    *src.answer.lock().unwrap() = Ok(true);
    assert_eq!(block_on(u.check()), Ok(available()));
    assert_eq!(src.log.all()[0], "check timeout=15s");
}

#[test]
fn fr_upd_04_a_check_while_one_runs_gets_that_checks_result() {
    let gate = Gate::default();
    let src = FakeSource::with(Ok(true), Some(gate.clone()), Plan::default());
    let u = updates(&src);
    let first = u.check();
    let second = u.check();
    gate.open();
    assert_eq!(block_on(first), Ok(available()));
    assert_eq!(block_on(second), Ok(available()));
    assert_eq!(src.calls.load(Ordering::SeqCst), 1, "one request for both");
    // Settled: the next check is a new request.
    let _ = block_on(u.check());
    assert_eq!(src.calls.load(Ordering::SeqCst), 2);
}

#[test]
fn fr_upd_06_check_errors_pass_through_and_drop_a_found_update() {
    let src = FakeSource::new(Ok(true));
    let u = updates(&src);
    block_on(u.check()).unwrap();
    *src.answer.lock().unwrap() = Err(UpdateError::NoRelease);
    assert_eq!(block_on(u.check()), Err(UpdateError::NoRelease));
    let host = Arc::new(FakeHost::default());
    assert_eq!(
        block_on(u.install(host)),
        Err(UpdateError::NotAvailable),
        "a failed check leaves nothing to install"
    );
}

#[test]
fn fr_upd_06_not_available_without_a_found_update() {
    let src = FakeSource::new(Ok(false));
    let u = updates(&src);
    let host = Arc::new(FakeHost::default());
    assert_eq!(
        block_on(u.install(host.clone())),
        Err(UpdateError::NotAvailable)
    );
    block_on(u.check()).unwrap();
    assert_eq!(
        block_on(u.install(host.clone())),
        Err(UpdateError::NotAvailable),
        "up to date: still nothing to install"
    );
    assert!(host.log.all().is_empty());
}

#[test]
fn fr_upd_07_check_and_download_timeouts_are_separate() {
    let src = FakeSource::new(Ok(true));
    let u = updates(&src);
    block_on(u.check()).unwrap();
    let host = Arc::new(FakeHost::default());
    block_on(u.install(host)).unwrap();
    let log = src.log.all();
    assert_eq!(log[0], "check timeout=15s");
    assert_eq!(log[1], "download timeout=300s");
    assert_eq!(CHECK_TIMEOUT, Duration::from_secs(15));
    assert_eq!(DOWNLOAD_TIMEOUT, Duration::from_secs(300));
}

#[test]
fn fr_upd_10_teardown_and_restart_run_only_after_a_successful_install() {
    let src = FakeSource::new(Ok(true));
    let u = updates(&src);
    block_on(u.check()).unwrap();
    let host = Arc::new(FakeHost::default());
    assert_eq!(block_on(u.install(host.clone())), Ok(()));
    let log = host.log.all();
    // The first chunk reports at once; later ones within 100 ms are dropped (§9).
    assert_eq!(
        log,
        ["progress 10/Some(30)", "begin_swap", "teardown", "restart"]
    );
    assert_eq!(src.log.all()[2], "install 3 bytes");
}

#[test]
fn fr_upd_10_a_download_or_verify_error_installs_nothing_and_keeps_the_app() {
    for err in [
        UpdateError::Offline("cut short".into()),
        UpdateError::BadSignature("tampered".into()),
    ] {
        let plan = Plan {
            download: Err(err.clone()),
            ..Plan::default()
        };
        let src = FakeSource::with(Ok(true), None, plan);
        let u = updates(&src);
        block_on(u.check()).unwrap();
        let host = Arc::new(FakeHost::default());
        assert_eq!(block_on(u.install(host.clone())), Err(err));
        let log = host.log.all();
        assert!(
            !log.iter()
                .any(|l| l == "begin_swap" || l == "teardown" || l == "restart")
        );
        assert!(!src.log.all().iter().any(|l| l.starts_with("install")));
        assert!(!*host.exiting.lock().unwrap());
    }
}

#[test]
fn fr_upd_09_fr_upd_11_a_failed_swap_unmarks_the_quit_and_never_restarts() {
    let plan = Plan {
        install: Err(UpdateError::InstallFailed("not a gzip archive".into())),
        ..Plan::default()
    };
    let src = FakeSource::with(Ok(true), None, plan);
    let u = updates(&src);
    block_on(u.check()).unwrap();
    let host = Arc::new(FakeHost::default());
    assert_eq!(
        block_on(u.install(host.clone())),
        Err(UpdateError::InstallFailed("not a gzip archive".into()))
    );
    let log = host.log.all();
    assert_eq!(&log[log.len() - 2..], ["begin_swap", "swap_failed"]);
    assert!(
        !*host.exiting.lock().unwrap(),
        "a later quit exits as usual"
    );
    // Retry works.
    assert!(block_on(u.install(host.clone())).is_err());
    assert!(host.log.all().iter().filter(|l| *l == "begin_swap").count() == 2);
}

#[test]
fn fr_upd_09_an_app_already_exiting_installs_nothing() {
    let src = FakeSource::new(Ok(true));
    let u = updates(&src);
    block_on(u.check()).unwrap();
    let host = Arc::new(FakeHost::default());
    *host.exiting.lock().unwrap() = true; // a quit got there first
    assert!(matches!(
        block_on(u.install(host.clone())),
        Err(UpdateError::InstallFailed(_))
    ));
    assert!(!src.log.all().iter().any(|l| l.starts_with("install")));
    assert!(!host.log.all().iter().any(|l| l == "restart"));
}

#[test]
fn fr_upd_07_progress_is_a_running_total_at_most_every_100_ms() {
    let host = Arc::new(FakeHost::default());
    let mut on_chunk = throttled(host.clone());
    for _ in 0..1000 {
        on_chunk(1, None);
    }
    assert_eq!(host.log.all(), ["progress 1/None"]);
    std::thread::sleep(PROGRESS_EVERY + Duration::from_millis(20));
    on_chunk(1, Some(2000));
    assert_eq!(host.log.all()[1], "progress 1001/Some(2000)");
}

#[test]
fn fr_upd_06_each_plugin_error_maps_to_its_code() {
    let json = serde_json::from_str::<serde_json::Value>("{").unwrap_err();
    let cases: Vec<(E, Stage, &str)> = vec![
        (E::ReleaseNotFound, Stage::Check, "no_release"),
        (
            E::TargetsNotFound(vec!["darwin-aarch64".into()]),
            Stage::Check,
            "no_release",
        ),
        (
            E::TargetNotFound("darwin-aarch64".into()),
            Stage::Check,
            "no_release",
        ),
        (E::Serialization(json), Stage::Check, "bad_release"),
        (E::Network("status 404".into()), Stage::Download, "offline"),
        (E::MissingSignedVersion, Stage::Download, "bad_signature"),
        (
            E::SignedVersionMismatch {
                signed: "0.1.1".into(),
                announced: "0.1.2".into(),
            },
            Stage::Download,
            "bad_signature",
        ),
        (
            E::SignatureUtf8("x".into()),
            Stage::Download,
            "bad_signature",
        ),
        (E::InvalidUpdaterFormat, Stage::Install, "install_failed"),
        (
            E::Io(std::io::Error::other("not a gzip archive")),
            Stage::Install,
            "install_failed",
        ),
        (
            E::Io(std::io::Error::other("refused")),
            Stage::Check,
            "offline",
        ),
    ];
    for (e, stage, code) in cases {
        assert_eq!(classify(&e, stage).code(), code, "{e:?} in {stage:?}");
    }
}

/// `reqwest::Error` has no public constructor, so the two branches `classify` takes for it are
/// tested through `transport` (the walkthrough covers the real `offline`).
#[test]
fn fr_upd_06_transport_errors_decode_is_bad_release_else_offline() {
    let m = || "x".to_owned();
    assert_eq!(transport(true, Stage::Check, m()).code(), "bad_release");
    assert_eq!(transport(false, Stage::Check, m()).code(), "offline");
    assert_eq!(transport(false, Stage::Download, m()).code(), "offline");
    assert_eq!(transport(true, Stage::Download, m()).code(), "offline");
}

#[test]
fn fr_upd_11_previous_app_not_restored_names_the_folder() {
    let dir = PathBuf::from("/tmp/tauri_current_app_x");
    let e = classify(&E::PreviousAppNotRestored(dir), Stage::Install);
    assert_eq!(e.code(), "install_failed");
    assert!(
        e.message().contains("/tmp/tauri_current_app_x"),
        "{}",
        e.message()
    );
}

#[test]
fn fr_upd_06_errors_serialise_like_core_errors() {
    let v = UpdateError::NoRelease.to_json();
    assert_eq!(
        v,
        serde_json::json!({
            "code": "no_release",
            "message": "No update found on GitHub right now. Try again later."
        })
    );
    let v = UpdateError::InstallFailed("kept in /x".into()).to_json();
    assert_eq!(v["code"], "install_failed");
    assert_eq!(v["message"], "kept in /x");
    let v = available().to_json();
    assert_eq!(
        v,
        serde_json::json!({"status": "available", "current": "0.1.1", "version": "0.1.2", "notes": "abc1234 a change"})
    );
}

/// FR-UPD-19, 21: the committed sample `latest.json` (the release script's expected output) is a
/// manifest the plugin reads, with an entry for this Mac.
#[test]
fn fr_upd_19_the_sample_latest_json_is_a_plugin_manifest() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/updater/latest.sample.json"
    );
    let text = std::fs::read_to_string(path).unwrap();
    let r: tauri_plugin_updater::RemoteRelease = serde_json::from_str(&text).unwrap();
    assert_eq!(r.version.to_string(), "0.1.7");
    assert!(r.download_url("darwin-aarch64").is_ok());
    assert!(r.signature("darwin-aarch64").is_ok());
    assert!(
        r.download_url("windows-x86_64").is_err(),
        "no Windows releases (ADR 0006)"
    );
}
