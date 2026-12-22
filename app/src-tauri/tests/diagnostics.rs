//! FR-UPD-32: the marker test, over the app's real logging. A generate job and a chat turn, good
//! and failing, plus the paths that quote what they failed on, with marker strings in the key,
//! the prompt and the message. None of them reaches the log or the copied diagnostics.
//!
//! Its own test binary with one test: the subscriber and the panic hook are global. It logs at
//! TRACE, more than the app does (INFO).
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pf_core::context::{Context, UlidGen};
use pf_core::diag::LogFile;
use pf_core::provider::replay::{Exchange, RecordedRequest, RecordedResponse, ReplayTransport};
use pf_core::provider::scenario::DEFAULT_BASE_URL;
use pf_core::provider::transport::{Method, RecordingSleeper};
use pf_core::provider::{AnyProvider, Credentials, MemoryStore, ScenarioConfig, ScenarioProvider};
use pf_core::time::Timestamp;
use pf_core::{Core, CoreError};
use serde_json::{Value, json};
use tracing_subscriber::filter::LevelFilter;

const KEY: &str = "marker-key-Zq7";
const SECRET: &str = "marker-secret-Zq7";
const PROMPT: &str = "marker prompt Zq7, a mossy flagstone floor";
const MESSAGE: &str = "marker message Zq7, make it darker";
/// Part of every marker, so a marker that was cut or split is found too.
const ANY: &str = "Zq7";

fn context(root: &Path) -> Context {
    let mut ctx = Context::deterministic(root.join("data"), Timestamp(1_800_000_000_000));
    ctx.library_override = Some(root.join("lib"));
    ctx.ids = Box::new(UlidGen);
    ctx
}

fn ok(core: &Core, name: &str, input: Value) -> Value {
    core.dispatch(name, input)
        .unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn draft() -> Value {
    json!({
        "model_id": "fake-gen-wh",
        "controls": {},
        "seed": null,
        "size": {"mode": "grid", "cols": 30, "rows": 40, "pps": 70},
        "structure": null,
        "references": null,
        "typed_prompt": PROMPT,
        "final_prompt": PROMPT,
    })
}

fn submit(core: &Core) -> Result<Value, CoreError> {
    let est = ok(core, "gen_job_estimate", json!({"draft": draft()}));
    core.dispatch(
        "gen_job_submit",
        json!({"draft": draft(), "estimate_id": est["estimate_id"], "confirmations": est["needs"]}),
    )
}

fn stored_credentials() -> Arc<MemoryStore> {
    Arc::new(MemoryStore::with(&Credentials::new(KEY, SECRET)))
}

/// A Scenario provider whose every answer (to `GET path`) is an error that repeats the prompt.
fn echoing_provider(path: &str, query: &[(&str, &str)]) -> AnyProvider {
    let exchange = || Exchange {
        request: RecordedRequest {
            method: Method::Get,
            path: path.into(),
            query: query
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            body: None,
        },
        response: RecordedResponse {
            status: 500,
            headers: Default::default(),
            body: json!({"reason": format!("refused: {PROMPT}")}),
        },
    };
    AnyProvider::Scenario(ScenarioProvider::new(ScenarioConfig {
        base_url: DEFAULT_BASE_URL.into(),
        transport: Arc::new(ReplayTransport::from_exchanges(
            DEFAULT_BASE_URL,
            (0..4).map(|_| exchange()).collect(),
        )),
        sleeper: Arc::new(RecordingSleeper::default()),
        credentials: stored_credentials(),
        cache_dir: None,
    }))
}

fn job_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(job_files(&p));
        } else if p.file_name().is_some_and(|n| n == "job.json") {
            out.push(p);
        }
    }
    out
}

#[test]
fn fr_upd_28_32_no_key_prompt_or_chat_text_reaches_the_log() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("diag-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let ctx = context(&root);
    let log = LogFile::new(&ctx.data_dir);

    // The hook that was there before the app's.
    static EARLIER: AtomicUsize = AtomicUsize::new(0);
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        EARLIER.fetch_add(1, Ordering::SeqCst);
        default(info);
    }));
    pocket_forge_app::logging::init(Some(log.clone()), LevelFilter::TRACE);

    let core = Core::new(ctx).unwrap();
    ok(&core, "rgn_spend_set", json!({"cap": 100, "threshold": 50}));
    ok(
        &core,
        "provider_credentials_set",
        json!({"key": KEY, "secret": SECRET}),
    );

    // A good generate job, then failing ones.
    let project = ok(
        &core,
        "gen_project_create",
        json!({"section": "maps", "name": "Crypt"}),
    );
    let project = project["path"].as_str().unwrap();
    ok(&core, "project_open", json!({"path": project}));
    let id = ok(&core, "project_get", json!({}))["project_id"].clone();
    submit(&core).unwrap();
    assert!(pf_core::region_edit::runner::drive(&core, 50) < 50);
    for case in ["failure", "submit_failure"] {
        ok(&core, "provider_fake_set_case", json!({"case": case}));
        let _ = submit(&core);
        pf_core::region_edit::runner::drive(&core, 50);
    }
    ok(&core, "provider_fake_set_case", json!({"case": "success"}));

    // Chat turns: a good one, then failing ones.
    ok(&core, "prm_chat_consent", json!({"accept": true}));
    let publish = |input: Value| {
        ok(
            &core,
            "prm_context_publish",
            json!({"project_id": id, "host": "gen", "input": input}),
        )
    };
    let send = || core.dispatch("prm_chat_send", json!({"project_id": id, "text": MESSAGE}));
    publish(draft());
    send().unwrap();
    for case in ["crash", "malformed", "offline"] {
        ok(&core, "prm_chat_fake_set_case", json!({"case": case}));
        let _ = send();
    }
    ok(&core, "prm_chat_fake_set_case", json!({"case": "success"}));

    // The parser quotes what it can't read: a draft with the prompt in the wrong place.
    let mut bad = draft();
    bad["seed"] = json!(PROMPT);
    publish(bad);
    let e = send().unwrap_err();
    assert!(e.message.contains(ANY), "this path quotes the draft: {e}");

    // The same for a job file on disk.
    ok(&core, "project_close", json!({}));
    let files = job_files(Path::new(project));
    assert!(!files.is_empty());
    for f in &files {
        let mut job: Value = serde_json::from_slice(&std::fs::read(f).unwrap()).unwrap();
        job["state"] = json!(PROMPT);
        std::fs::write(f, job.to_string()).unwrap();
    }
    let _ = core.dispatch("project_open", json!({"path": project}));

    // A provider that repeats the prompt in its own words: to a command, then to the job runner's
    // poll and fetch, in an app started again on this library.
    let scenario = |root: &Path, provider: AnyProvider| {
        let mut ctx = context(root);
        ctx.provider = provider;
        ctx.credentials = stored_credentials();
        ctx
    };
    let ctx = scenario(
        &root.join("scenario"),
        echoing_provider("/models", &[("pageSize", "1")]),
    );
    let e = Core::new(ctx)
        .unwrap()
        .dispatch("provider_test_connection", json!({}))
        .unwrap_err();
    assert!(e.message.contains(ANY), "this path repeats the prompt: {e}");

    let (first, others) = files.split_first().unwrap();
    for f in others {
        std::fs::remove_dir_all(f.parent().unwrap()).unwrap();
    }
    for state in ["submitted", "succeeded"] {
        let mut job: Value = serde_json::from_slice(&std::fs::read(first).unwrap()).unwrap();
        job["state"] = json!(state);
        job["provider"]["job_handle"] = json!("job-1");
        std::fs::write(first, job.to_string()).unwrap();
        let again = Core::new(scenario(&root, echoing_provider("/jobs/job-1", &[]))).unwrap();
        ok(&again, "project_open", json!({"path": project}));
        pf_core::region_edit::runner::tick(&again, true);
        ok(&again, "project_close", json!({}));
    }

    // The UI's report of an error that quotes it.
    ok(
        &core,
        "diag_ui_error",
        json!({
            "kind": "error",
            "message": format!("SyntaxError: Unexpected token, \"{PROMPT}\" is not valid JSON"),
            "stack": "render (index.js:1:2)",
        }),
    );

    // A panic on a thread that quotes it (FR-UPD-28).
    let failed: Result<(), &str> = std::hint::black_box(Err(PROMPT));
    std::thread::Builder::new()
        .name("pf-test-panic".into())
        .spawn(move || failed.unwrap())
        .unwrap()
        .join()
        .unwrap_err();
    assert_eq!(EARLIER.load(Ordering::SeqCst), 1, "the earlier hook ran");

    let text = std::fs::read_to_string(log.dir().join("pocket-forge.log")).unwrap();
    let report = ok(&core, "diag_report", json!({}));
    let report = report["text"].as_str().unwrap();
    for (what, text) in [("log", text.as_str()), ("report", report)] {
        for leak in [KEY, SECRET, PROMPT, MESSAGE, ANY] {
            let line = text.lines().find(|l| l.contains(leak));
            assert!(line.is_none(), "{leak:?} in the {what}: {line:?}");
        }
    }

    // And the log did see all of it.
    for seen in [
        &format!(
            "Pocket Forge starts version={} os=",
            pf_core::diag::version_label()
        ),
        "called `Result::unwrap()` on an `Err` value: \"<42 chars>\"",
        "command failed command=\"prm_chat_send\"",
        "not a New image draft",
        "job file unreadable",
        "command=\"provider_test_connection\" code=provider provider_failure",
        "poll failed job=",
        "fetch failed; the job stays succeeded job=",
        "error=\"provider_failure\"",
        "UI error: SyntaxError",
        "render (index.js:1:2)",
        "ERROR panic on thread pf-test-panic at ",
        "diagnostics.rs:",
    ] {
        assert!(text.contains(seen), "{seen:?} is not in the log:\n{text}");
    }
    let panic = text.split("ERROR panic on thread").nth(1).unwrap();
    assert!(panic.lines().count() > 5, "no backtrace: {panic}");
    assert!(report.contains("panic on thread pf-test-panic"));
    let _ = std::fs::remove_dir_all(&root);
}
