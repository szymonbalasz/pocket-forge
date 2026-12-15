//! FR-UPD-22: the `upd-walk` build, for the app-updates walkthrough (OQ-UPD-10). Compiled only
//! with `--features upd-walk`, which CI never enables. It:
//!
//! - swaps the credential store for an in-memory one, so the owner's Keychain item is never read;
//! - runs check → install at startup through the same functions the two commands call, and logs
//!   each state to `<data-dir>/upd-walk.log`;
//! - embeds [`MARKER`], which the release job refuses to publish (FR-UPD-18).
//!
//! It also refuses to start unless `PF_DATA_DIR` and `PF_LIBRARY_DIR` are set and the provider
//! is the fake: the default data dir is the owner's (it doesn't depend on the bundle identifier).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use pf_core::provider::{AnyProvider, MemoryStore};
use pf_core::{Context, Core};
use tauri::{AppHandle, Manager};

use crate::update::{AppHost, CheckOutput, Host, Updates};

/// FR-UPD-18: the release job fails if the built binary contains this.
#[used]
pub static MARKER: [u8; 26] = *b"PF-UPD-WALK-BUILD-7c2e91d4";

/// How long after setup the walk's check starts (the window loads first).
const START_AFTER: Duration = Duration::from_secs(3);

fn var(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.trim().is_empty())
}

/// Top of `run()`: exits unless the run is isolated (its own data and library, the fake).
pub fn guard() {
    if var("PF_DATA_DIR").is_none()
        || var("PF_LIBRARY_DIR").is_none()
        || var("PF_PROVIDER").as_deref() != Some("fake")
    {
        eprintln!(
            "upd-walk: set PF_DATA_DIR, PF_LIBRARY_DIR and PF_PROVIDER=fake; exiting before any data or Keychain access"
        );
        std::process::exit(2);
    }
}

/// Right after `Context::from_env()`: an in-memory credential store, also for the provider
/// (it was built with the Keychain store).
pub fn isolate(ctx: &mut Context) {
    let store = Arc::new(MemoryStore::default());
    ctx.credentials = store.clone();
    ctx.provider = AnyProvider::for_mode(
        ctx.provider.mode(),
        store,
        Some(ctx.data_dir.join("cache").join("provider")),
    );
}

fn append(path: &Path, msg: &str) {
    let t = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let line = format!("{t} pid={} {msg}\n", std::process::id());
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = f.write_all(line.as_bytes());
    }
}

/// The app host, logging the swap and the restart.
struct WalkHost {
    inner: AppHost,
    log: PathBuf,
}

impl Host for WalkHost {
    fn progress(&self, downloaded: u64, total: Option<u64>) {
        self.inner.progress(downloaded, total);
    }

    fn begin_swap(&self) -> bool {
        let ok = self.inner.begin_swap();
        append(&self.log, &format!("install: swap (allowed={ok})"));
        ok
    }

    fn swap_failed(&self) {
        self.inner.swap_failed();
    }

    fn teardown(&self) {
        self.inner.teardown();
    }

    fn restart(&self) {
        append(&self.log, "install: restarting");
        self.inner.restart();
    }
}

/// In `setup`: check → install once, a moment after the window starts.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("pf-upd-walk".into())
        .spawn(move || {
            std::thread::sleep(START_AFTER);
            let log = app.state::<Core>().ctx.data_dir.join("upd-walk.log");
            append(
                &log,
                &format!(
                    "start bundle={} app_info={} commit={:?} updates={} exe={:?} PF_DATA_DIR={:?} marker={}",
                    app.package_info().version,
                    pf_core::build_info::VERSION,
                    pf_core::build_info::COMMIT,
                    pf_core::build_info::UPDATES,
                    std::env::current_exe().ok(),
                    var("PF_DATA_DIR"),
                    String::from_utf8_lossy(&MARKER),
                ),
            );
            let updates = app.state::<Arc<Updates>>().inner().clone();
            match tauri::async_runtime::block_on(updates.check()) {
                Ok(CheckOutput::UpToDate { current }) => {
                    append(&log, &format!("check: up_to_date current={current}"));
                }
                Ok(CheckOutput::Available {
                    current, version, ..
                }) => {
                    append(&log, &format!("check: available {current} -> {version}"));
                    let host = Arc::new(WalkHost {
                        inner: AppHost(app.clone()),
                        log: log.clone(),
                    });
                    match tauri::async_runtime::block_on(updates.install(host)) {
                        Ok(()) => append(&log, "install: done"),
                        Err(e) => append(
                            &log,
                            &format!("install: error {} {}", e.code(), e.message()),
                        ),
                    }
                }
                Err(e) => append(
                    &log,
                    &format!("check: error {} {}", e.code(), e.message()),
                ),
            }
        });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "upd-walk not started");
    }
}
