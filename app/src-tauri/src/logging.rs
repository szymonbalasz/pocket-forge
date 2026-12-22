//! The app's logging (FR-UPD-27, 28): stderr as before, plus the log file in the data folder and
//! the panic hook. The file, its rotation and what it hides are `pf_core::diag`. The MCP bridge
//! (`mcp_stdio`) doesn't come here: it logs to stderr only.

use pf_core::diag::{self, LogFile};
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::fmt;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// Top of `run()`: before the window, so a failed start is in the log too.
pub fn start() {
    // No data folder at all: stderr only, and the start itself reports it.
    let log = pf_core::context::data_dir_from_env()
        .ok()
        .map(|dir| LogFile::new(&dir));
    init(log, LevelFilter::INFO);
}

/// The global subscriber, the panic hook, and the start's line. Two layers, not one tee: only stderr gets colours,
/// and a file that can't be written never shows up as an error on stderr.
pub fn init(log: Option<LogFile>, level: LevelFilter) {
    let file = log.clone().map(|log| {
        fmt::layer()
            .with_writer(move || log.clone())
            .with_target(false)
            .with_ansi(false)
    });
    tracing_subscriber::registry()
        .with(level)
        .with(fmt::layer().with_writer(std::io::stderr).with_target(false))
        .with(file)
        .init();
    if let Some(log) = log {
        diag::install_panic_hook(log);
    }
    tracing::info!(
        version = %diag::version_label(),
        os = %diag::os_label(),
        pid = std::process::id(),
        "Pocket Forge starts"
    );
}
