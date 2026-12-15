//! App updates (app-updates spec, ADR 0006): `app_update_check` and `app_update_install`, the two
//! app-level commands next to `app_exit` (FR-UPD-12). The updater is a Tauri plugin and pf-core
//! has no Tauri dependency, so this lives in the Tauri layer. MCP exposes neither command.
//!
//! The commands run through a seam (FR-UPD-21): [`Source`] finds a [`Release`], which downloads,
//! verifies and installs. The app wires the real plugin ([`PluginSource`]); tests use fakes, so
//! no test reaches GitHub. [`Host`] is what install does to the app around the swap (the quit
//! state, the chat teardown, the restart).

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, State};

/// FR-UPD-04: a check answers or fails within this.
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
/// FR-UPD-07: the download fails after this, separate from the check's timeout.
pub const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// §9: at most one progress event this often.
pub const PROGRESS_EVERY: Duration = Duration::from_millis(100);
/// §9: `app:update-progress{downloaded, total?}`.
pub const EVENT_PROGRESS: &str = "app:update-progress";

/// `app_update_check`'s answer (FR-UPD-04): `{status: "up_to_date" | "available", …}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckOutput {
    UpToDate {
        current: String,
    },
    Available {
        current: String,
        version: String,
        notes: Option<String>,
    },
}

impl CheckOutput {
    pub fn to_json(&self) -> Value {
        match self {
            CheckOutput::UpToDate { current } => {
                json!({"status": "up_to_date", "current": current})
            }
            CheckOutput::Available {
                current,
                version,
                notes,
            } => {
                json!({"status": "available", "current": current, "version": version, "notes": notes})
            }
        }
    }
}

/// FR-UPD-06 errors. Sent like a core error (`{code, message}`), so `api/` reads them the same
/// way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    /// FR-UPD-02: this build doesn't check for updates.
    Disabled,
    /// A transport error, a timeout, or a download cut short.
    Offline(String),
    /// The endpoint answered with an error status, or has no entry for this Mac (OQ-UPD-05).
    NoRelease,
    /// `latest.json` isn't JSON or doesn't match the manifest shape.
    BadRelease(String),
    /// The minisign check failed, or the signed version is missing or different.
    BadSignature(String),
    /// Install was pressed with no update found in this session.
    NotAvailable,
    /// FR-UPD-11: the previous app is in place (untouched or restored), or the message says
    /// where it is.
    InstallFailed(String),
}

impl UpdateError {
    pub fn code(&self) -> &'static str {
        match self {
            UpdateError::Disabled => "disabled",
            UpdateError::Offline(_) => "offline",
            UpdateError::NoRelease => "no_release",
            UpdateError::BadRelease(_) => "bad_release",
            UpdateError::BadSignature(_) => "bad_signature",
            UpdateError::NotAvailable => "not_available",
            UpdateError::InstallFailed(_) => "install_failed",
        }
    }

    pub fn message(&self) -> String {
        match self {
            UpdateError::Disabled => "updates are off in this build".into(),
            UpdateError::Offline(m) => format!("can't reach the update server ({m})"),
            UpdateError::NoRelease => {
                "No update found on GitHub right now. Try again later.".into()
            }
            UpdateError::BadRelease(m) => format!("the update information isn't valid ({m})"),
            UpdateError::BadSignature(m) => {
                format!("the update's signature doesn't match; nothing was installed ({m})")
            }
            UpdateError::NotAvailable => "no update was found yet; check for updates first".into(),
            UpdateError::InstallFailed(m) => m.clone(),
        }
    }
}

impl UpdateError {
    pub fn to_json(&self) -> Value {
        json!({"code": self.code(), "message": self.message()})
    }
}

/// A boxed future: the seam's methods are object-safe without an extra crate.
pub type BoxFut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
/// Called per downloaded chunk with its size and the total, if the server sent one.
pub type OnChunk = Box<dyn FnMut(usize, Option<u64>) + Send>;

/// Where updates come from (FR-UPD-21): the plugin in the app, a fake in tests.
pub trait Source: Send + Sync {
    /// The running app's version (`package_info().version`).
    fn current(&self) -> String;
    /// One request to the endpoint. `None`: nothing newer.
    fn check(&self, timeout: Duration)
    -> BoxFut<'_, Result<Option<Arc<dyn Release>>, UpdateError>>;
}

/// A newer version found by a check.
pub trait Release: Send + Sync {
    fn current(&self) -> String;
    fn version(&self) -> String;
    fn notes(&self) -> Option<String>;
    /// Downloads the archive (memory only, never cached) and verifies it against the `pubkey`.
    fn download(
        &self,
        timeout: Duration,
        on_chunk: OnChunk,
    ) -> BoxFut<'_, Result<Vec<u8>, UpdateError>>;
    /// Replaces the app bundle in place.
    fn install(&self, bytes: &[u8]) -> Result<(), UpdateError>;
}

/// What an install does to the app around the swap.
pub trait Host: Send + Sync {
    /// `app:update-progress` (already throttled).
    fn progress(&self, downloaded: u64, total: Option<u64>);
    /// FR-UPD-09: the bundle swap starts: the quit is marked exiting. False if the app is
    /// already exiting (a quit got there first): nothing is installed.
    fn begin_swap(&self) -> bool;
    /// The swap failed: the app stays open, and a later quit exits as usual.
    fn swap_failed(&self);
    /// The teardown `app_exit` runs (the chat, R109).
    fn teardown(&self);
    /// `request_restart()`, never `restart()` (ADR 0006): `RunEvent::Exit` stops MCP.
    fn restart(&self);
}

/// A check's result, shared by every caller that asked while it ran (FR-UPD-04).
#[derive(Default)]
struct Shared {
    result: Option<Result<CheckOutput, UpdateError>>,
    wakers: Vec<Waker>,
}

struct Waiting(Arc<Mutex<Shared>>);

impl Future for Waiting {
    type Output = Result<CheckOutput, UpdateError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut s = lock(&self.0);
        match &s.result {
            Some(r) => Poll::Ready(r.clone()),
            None => {
                s.wakers.push(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The app's update state (managed): the source when updates are on, the update found in this
/// session (memory only, §8) and the check under way.
pub struct Updates {
    source: Option<Arc<dyn Source>>,
    found: Mutex<Option<Arc<dyn Release>>>,
    running: Mutex<Option<Arc<Mutex<Shared>>>>,
}

impl Updates {
    /// `source` is `None` when updates are off (FR-UPD-02).
    pub fn new(source: Option<Arc<dyn Source>>) -> Arc<Self> {
        Arc::new(Updates {
            source,
            found: Mutex::new(None),
            running: Mutex::new(None),
        })
    }

    /// FR-UPD-04: one request with a 15 s timeout; a check while one runs gets that one's
    /// result. Keeps a found update for [`Self::install`].
    pub fn check(self: &Arc<Self>) -> BoxFut<'static, Result<CheckOutput, UpdateError>> {
        let Some(source) = self.source.clone() else {
            return Box::pin(std::future::ready(Err(UpdateError::Disabled)));
        };
        let shared = {
            let mut running = lock(&self.running);
            if let Some(s) = running.as_ref() {
                return Box::pin(Waiting(s.clone()));
            }
            let s = Arc::new(Mutex::new(Shared::default()));
            *running = Some(s.clone());
            s
        };
        let this = self.clone();
        let task = shared.clone();
        // Its own task: the check finishes for the callers sharing it even if the first one goes.
        tauri::async_runtime::spawn(async move {
            let result = match source.check(CHECK_TIMEOUT).await {
                Ok(Some(found)) => {
                    let out = CheckOutput::Available {
                        current: found.current(),
                        version: found.version(),
                        notes: found.notes(),
                    };
                    *lock(&this.found) = Some(found);
                    Ok(out)
                }
                Ok(None) => {
                    *lock(&this.found) = None;
                    Ok(CheckOutput::UpToDate {
                        current: source.current(),
                    })
                }
                Err(e) => {
                    *lock(&this.found) = None;
                    Err(e)
                }
            };
            *lock(&this.running) = None;
            let wakers = {
                let mut s = lock(&task);
                s.result = Some(result);
                std::mem::take(&mut s.wakers)
            };
            for w in wakers {
                w.wake();
            }
        });
        Box::pin(Waiting(shared))
    }

    /// FR-UPD-07, 10: downloads (5 min timeout, progress events), verifies, swaps the bundle,
    /// then runs the teardown and restarts. Returns only on an error, with the installed app
    /// unchanged; on success the process restarts.
    pub async fn install(&self, host: Arc<dyn Host>) -> Result<(), UpdateError> {
        if self.source.is_none() {
            return Err(UpdateError::Disabled);
        }
        let found = lock(&self.found).clone().ok_or(UpdateError::NotAvailable)?;
        let bytes = found
            .download(DOWNLOAD_TIMEOUT, throttled(host.clone()))
            .await?;
        if !host.begin_swap() {
            return Err(UpdateError::InstallFailed(
                "the app is quitting; nothing was installed".into(),
            ));
        }
        if let Err(e) = found.install(&bytes) {
            host.swap_failed();
            return Err(e);
        }
        host.teardown();
        host.restart();
        Ok(())
    }
}

/// Progress for `host`: running totals, at most one event per [`PROGRESS_EVERY`].
fn throttled(host: Arc<dyn Host>) -> OnChunk {
    let mut downloaded: u64 = 0;
    let mut last: Option<Instant> = None;
    Box::new(move |n, total| {
        downloaded += n as u64;
        let now = Instant::now();
        if last.is_none_or(|t| now.duration_since(t) >= PROGRESS_EVERY) {
            last = Some(now);
            host.progress(downloaded, total);
        }
    })
}

// ---------------------------------------------------------------- the plugin underneath

/// Where a plugin error happened: the same error means different things in a check and in an
/// install.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Check,
    Download,
    Install,
}

/// FR-UPD-06: each plugin error to its code.
pub fn classify(e: &tauri_plugin_updater::Error, stage: Stage) -> UpdateError {
    use tauri_plugin_updater::Error as E;
    let msg = e.to_string();
    match e {
        E::Reqwest(r) => transport(r.is_decode(), stage, msg),
        // An error status (no release yet, or GitHub refused) or no entry for this Mac.
        E::ReleaseNotFound | E::TargetNotFound(_) | E::TargetsNotFound(_) => UpdateError::NoRelease,
        E::Serialization(_) | E::Semver(_) | E::UrlParse(_) => UpdateError::BadRelease(msg),
        // A download answered with an error status.
        E::Network(_) => UpdateError::Offline(msg),
        E::Minisign(_)
        | E::Base64(_)
        | E::SignatureUtf8(_)
        | E::MissingSignedVersion
        | E::SignedVersionMismatch { .. } => UpdateError::BadSignature(msg),
        E::PreviousAppNotRestored(dir) => UpdateError::InstallFailed(format!(
            "The update failed and the previous app couldn't be put back. It is in {}.",
            dir.display()
        )),
        _ => match stage {
            Stage::Check | Stage::Download => UpdateError::Offline(msg),
            Stage::Install => UpdateError::InstallFailed(msg),
        },
    }
}

/// A `reqwest` error: the body of `latest.json` isn't JSON (decode) → `bad_release`; anything
/// else (connect, timeout, a body cut short) → `offline`.
pub fn transport(decode: bool, stage: Stage, msg: String) -> UpdateError {
    if decode && stage == Stage::Check {
        UpdateError::BadRelease(msg)
    } else {
        UpdateError::Offline(msg)
    }
}

/// The real source: `tauri-plugin-updater` with the build's endpoint (FR-UPD-13).
pub struct PluginSource {
    pub app: AppHandle,
    pub endpoint: tauri::Url,
}

impl Source for PluginSource {
    fn current(&self) -> String {
        self.app.package_info().version.to_string()
    }

    fn check(
        &self,
        timeout: Duration,
    ) -> BoxFut<'_, Result<Option<Arc<dyn Release>>, UpdateError>> {
        use tauri_plugin_updater::UpdaterExt;
        Box::pin(async move {
            let updater = self
                .app
                .updater_builder()
                .endpoints(vec![self.endpoint.clone()])
                .and_then(|b| b.timeout(timeout).build())
                .map_err(|e| classify(&e, Stage::Check))?;
            match updater.check().await {
                Ok(Some(u)) => Ok(Some(Arc::new(PluginRelease(u)) as Arc<dyn Release>)),
                Ok(None) => Ok(None),
                Err(e) => Err(classify(&e, Stage::Check)),
            }
        })
    }
}

struct PluginRelease(tauri_plugin_updater::Update);

impl Release for PluginRelease {
    fn current(&self) -> String {
        self.0.current_version.clone()
    }

    fn version(&self) -> String {
        self.0.version.clone()
    }

    fn notes(&self) -> Option<String> {
        self.0.body.clone()
    }

    fn download(
        &self,
        timeout: Duration,
        on_chunk: OnChunk,
    ) -> BoxFut<'_, Result<Vec<u8>, UpdateError>> {
        Box::pin(async move {
            // A check leaves the download without a timeout: it gets its own (FR-UPD-07).
            let mut update = self.0.clone();
            update.timeout = Some(timeout);
            update
                .download(on_chunk, || {})
                .await
                .map_err(|e| classify(&e, Stage::Download))
        })
    }

    fn install(&self, bytes: &[u8]) -> Result<(), UpdateError> {
        self.0
            .install(bytes)
            .map_err(|e| classify(&e, Stage::Install))
    }
}

/// The app around an install: the quit state, the chat teardown, the restart.
pub struct AppHost(pub AppHandle);

impl Host for AppHost {
    fn progress(&self, downloaded: u64, total: Option<u64>) {
        let payload = json!({ "downloaded": downloaded, "total": total });
        if let Err(e) = self.0.emit(EVENT_PROGRESS, payload) {
            tracing::warn!(error = %e, "update progress not delivered");
        }
    }

    fn begin_swap(&self) -> bool {
        crate::quit::QUIT.begin_update()
    }

    fn swap_failed(&self) {
        crate::quit::QUIT.end_update();
    }

    fn teardown(&self) {
        crate::chat::quit_teardown(&self.0);
    }

    fn restart(&self) {
        tracing::info!("update installed: restarting");
        self.0.request_restart();
    }
}

/// The app's update state: the plugin when updates are on (FR-UPD-02), else nothing.
pub fn state_for(app: &AppHandle) -> Arc<Updates> {
    let source = if pf_core::build_info::UPDATES {
        pf_core::build_info::UPDATE_ENDPOINT
            .and_then(|u| match u.parse::<tauri::Url>() {
                Ok(url) => Some(url),
                Err(e) => {
                    tracing::warn!(error = %e, "the update endpoint isn't a URL: updates are off");
                    None
                }
            })
            .map(|endpoint| {
                Arc::new(PluginSource {
                    app: app.clone(),
                    endpoint,
                }) as Arc<dyn Source>
            })
    } else {
        None
    };
    Updates::new(source)
}

/// `app_update_check` (FR-UPD-04): `disabled`, `offline`, `no_release`, `bad_release`.
#[tauri::command]
pub async fn app_update_check(updates: State<'_, Arc<Updates>>) -> Result<Value, Value> {
    let updates = updates.inner().clone();
    updates
        .check()
        .await
        .map(|o| o.to_json())
        .map_err(|e| e.to_json())
}

/// `app_update_install` (FR-UPD-07, 10): the UI calls it only after the close guards passed.
/// Returns only on an error; on success the app restarts.
#[tauri::command]
pub async fn app_update_install(
    app: AppHandle,
    updates: State<'_, Arc<Updates>>,
) -> Result<(), Value> {
    let updates = updates.inner().clone();
    updates
        .install(Arc::new(AppHost(app.clone())))
        .await
        .map_err(|e| e.to_json())
}

#[cfg(test)]
mod tests;
