//! The show request (FR-PRJ-62, FR-MCP-21, OQ-MCP-11): another caller (an agent through the MCP
//! endpoint) asks the window to open a project. The window opens it through its own close guards
//! (pending saves flushed, the unsaved and export questions asked) and answers. The request
//! waits up to 30 s without the state lock (FR-MCP-18). `project_open` and `project_close` are
//! unchanged and never exposed to agents.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use ulid::Ulid;

use crate::commands::{Ok_, check_path};
use crate::core::{Command, Core, Validate};
use crate::error::{CoreError, CoreResult, ErrorCode};
use crate::manifest::{Kind, MANIFEST_FILE};

/// How long the request waits for the window (FR-PRJ-62).
pub const SHOW_TIMEOUT: Duration = Duration::from_secs(30);

/// Event name (PRJ §9).
pub const EVENT_SHOW_REQUESTED: &str = "project:show-requested";

/// Why the window didn't open the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefusedReason {
    /// The owner cancelled a guard question.
    OwnerCancelled,
    /// The open project's changes couldn't be saved.
    Unsaved,
    /// No answer within 30 s.
    Timeout,
}

/// The window's answer (`project_show_answer`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum ShowAnswer {
    Opened,
    Refused { reason: RefusedReason },
}

/// The opened project, compact (FR-MCP-14).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ShowSummary {
    pub project_id: Ulid,
    pub name: String,
    pub kind: Kind,
    pub path: PathBuf,
    pub has_image: bool,
    pub width: u32,
    pub height: u32,
    pub head_revision: Ulid,
}

/// `opened{project}` or `refused{reason}`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum ShowOutcome {
    Opened { project: ShowSummary },
    Refused { reason: RefusedReason },
}

fn canonical(p: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(p)
        .ok()
        .map(crate::library::plain_path)
}

/// The open project's summary if it is the folder `path` (canonical).
fn open_summary(core: &Core, path: &Path) -> Option<ShowSummary> {
    let state = core.state();
    let p = state.project.as_ref()?;
    if canonical(&p.dir).as_deref() != Some(path) {
        return None;
    }
    let s = p.snapshot();
    Some(ShowSummary {
        project_id: s.project_id,
        name: s.name,
        kind: s.kind,
        path: s.project_dir,
        has_image: s.has_image,
        width: s.width,
        height: s.height,
        head_revision: s.head_revision,
    })
}

// ---------------------------------------------------------------- project_show_request

/// `project_show_request` (FR-PRJ-62). Called by the MCP endpoint, never by the window.
pub struct ProjectShowRequest;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShowRequestInput {
    /// The project folder.
    pub path: String,
}

impl Validate for ShowRequestInput {
    fn validate(&self) -> CoreResult<()> {
        check_path("path", &self.path)
    }
}

impl Command for ProjectShowRequest {
    const NAME: &'static str = "project_show_request";
    type Input = ShowRequestInput;
    type Output = ShowOutcome;

    fn run(core: &Core, input: ShowRequestInput) -> CoreResult<ShowOutcome> {
        let ctx = &core.ctx;
        let path = canonical(Path::new(&input.path))
            .filter(|p| p.join(MANIFEST_FILE).is_file())
            .ok_or_else(|| {
                CoreError::new(ErrorCode::NotFound, "no asset project at that path")
                    .with_field("path")
            })?;
        // Already open: nothing to ask.
        if let Some(project) = open_summary(core, &path) {
            return Ok(ShowOutcome::Opened { project });
        }
        let (request_id, deadline) = {
            let _state = core.state();
            let request_id = ctx.new_id();
            // Before the event: the 30 s count from the request, and whoever hears the event may
            // move the clock at once (BL-60).
            let deadline = ctx.now().plus(SHOW_TIMEOUT);
            core.show_waits.register(request_id);
            ctx.emit(
                EVENT_SHOW_REQUESTED,
                json!({ "request_id": request_id, "path": path }),
            );
            (request_id, deadline)
        };
        // Without the state lock: the window's own commands (close, open) run meanwhile.
        match core.show_waits.wait(request_id, deadline, || ctx.now()) {
            Some(ShowAnswer::Opened) => Ok(match open_summary(core, &path) {
                Some(project) => ShowOutcome::Opened { project },
                // The window answered "opened" but another project is open.
                None => ShowOutcome::Refused {
                    reason: RefusedReason::OwnerCancelled,
                },
            }),
            Some(ShowAnswer::Refused { reason }) => Ok(ShowOutcome::Refused { reason }),
            None => Ok(ShowOutcome::Refused {
                reason: RefusedReason::Timeout,
            }),
        }
    }
}

// ---------------------------------------------------------------- project_show_answer

/// `project_show_answer` (FR-PRJ-62): the window's outcome. Never exposed to agents.
pub struct ProjectShowAnswer;

/// `{request_id, outcome: "opened"}` or `{request_id, outcome: "refused", reason}`.
#[derive(Debug, Deserialize)]
pub struct ShowAnswerInput {
    pub request_id: Ulid,
    #[serde(flatten)]
    pub answer: ShowAnswer,
}

impl Validate for ShowAnswerInput {}

impl Command for ProjectShowAnswer {
    const NAME: &'static str = "project_show_answer";
    type Input = ShowAnswerInput;
    type Output = Ok_;

    fn run(core: &Core, input: ShowAnswerInput) -> CoreResult<Ok_> {
        if !core.show_waits.answer(input.request_id, input.answer) {
            return Err(CoreError::new(
                ErrorCode::UnknownId,
                "that show request is closed (answered or timed out)",
            )
            .with_field("request_id"));
        }
        Ok(Ok_ {})
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, mpsc};

    use serde_json::Value;

    use super::*;
    use crate::context::{Clock, Context, EventSink, ManualClock};
    use crate::test_support::T0;
    use crate::time::Timestamp;

    /// A manual clock the event sink shares with the context.
    struct SharedClock(Arc<ManualClock>);

    impl Clock for SharedClock {
        fn now(&self) -> Timestamp {
            self.0.now()
        }
    }

    /// The whole timeout passes while the show event is being emitted.
    struct SlowEmit {
        clock: Arc<ManualClock>,
        requests: Arc<AtomicUsize>,
    }

    impl EventSink for SlowEmit {
        fn emit(&self, event: &str, _payload: Value) {
            if event == EVENT_SHOW_REQUESTED {
                self.requests.fetch_add(1, Ordering::SeqCst);
                self.clock.advance(SHOW_TIMEOUT);
            }
        }
    }

    /// BL-60: the 30 s count from the request, not from after the event. With the clock read
    /// after the event, the deadline lies past a clock that never moves again.
    #[test]
    fn fr_prj_62_the_timeout_counts_from_before_the_event() {
        let dir = tempfile::tempdir().unwrap();
        let clock = Arc::new(ManualClock::new(Timestamp(T0)));
        let requests = Arc::new(AtomicUsize::new(0));
        let mut ctx = Context::deterministic(dir.path().join("data"), Timestamp(T0));
        ctx.library_override = Some(dir.path().join("lib"));
        ctx.clock = Box::new(SharedClock(clock.clone()));
        ctx.events = Arc::new(SlowEmit {
            clock,
            requests: requests.clone(),
        });
        let core = Core::new(ctx).unwrap();
        let project = core
            .dispatch(
                "gen_project_create",
                json!({"section": "maps", "name": "Crypt"}),
            )
            .unwrap();

        // Not a scoped thread: a scope would join a stuck request, and the test would hang.
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let out = core.dispatch("project_show_request", json!({"path": project["path"]}));
            let _ = tx.send(out);
        });
        let out = rx
            .recv_timeout(Duration::from_secs(10))
            .expect("the show request never timed out");
        assert_eq!(
            out.unwrap(),
            json!({"outcome": "refused", "reason": "timeout"})
        );
        assert_eq!(requests.load(Ordering::SeqCst), 1);
    }
}
