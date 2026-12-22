//! The log file (FR-UPD-27) and its panic hook (FR-UPD-28).
//!
//! [`LogFile`] is a plain `io::Write`; the Tauri layer hands it to `tracing_subscriber`. It holds
//! no open file and no counter: each record opens, appends and closes, and the size on disk
//! decides when to rotate. So two app instances on one data folder can share the log. A record
//! is one append, and only the holder of `pocket-forge.lock` renames files.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::redact::{cut, redact};
use crate::context::{Clock, SystemClock};

/// `<data-dir>/logs`.
pub const LOG_DIR: &str = "logs";
/// A record that would take the file past this starts a new one.
pub const MAX_BYTES: u64 = 2 * 1024 * 1024;
/// The current file and four older ones.
pub const FILES: usize = 5;
const LOCK_FILE: &str = "pocket-forge.lock";
/// How long a rotation waits for another instance's.
const LOCK_WAIT: Duration = Duration::from_millis(50);

const PANIC_MESSAGE_CHARS: usize = 1_000;
const BACKTRACE_CHARS: usize = 16_000;

/// The app's log on disk. Cheap to clone; creating one touches nothing.
#[derive(Debug, Clone)]
pub struct LogFile {
    dir: PathBuf,
    max: u64,
}

impl LogFile {
    pub fn new(data_dir: &Path) -> Self {
        Self::with_max(data_dir, MAX_BYTES)
    }

    fn with_max(data_dir: &Path, max: u64) -> Self {
        LogFile {
            dir: data_dir.join(LOG_DIR),
            max,
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// File `n`: 0 is `pocket-forge.log`, 1 the newest older one (`pocket-forge.1.log`).
    fn file(&self, n: usize) -> PathBuf {
        self.dir.join(match n {
            0 => "pocket-forge.log".to_owned(),
            n => format!("pocket-forge.{n}.log"),
        })
    }

    /// Appends one record. A failure is dropped (FR-UPD-27): the log never gets in the app's way.
    /// The text goes in as it is: callers pass it through [`redact`] first.
    pub(crate) fn append(&self, record: &str) {
        let _ = self.try_append(record.as_bytes());
    }

    fn try_append(&self, record: &[u8]) -> io::Result<()> {
        if self.is_full(record.len()) {
            let _ = self.rotate(record.len());
        }
        let path = self.file(0);
        // Nothing could be renamed (held open on Windows, a slow second instance): the file may
        // grow to twice its size, no further.
        if size(&path) + record.len() as u64 > 2 * self.max {
            return Ok(());
        }
        let open = || OpenOptions::new().create(true).append(true).open(&path);
        let mut file = match open() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                fs::create_dir_all(&self.dir)?;
                open()?
            }
            other => other?,
        };
        file.write_all(record)
    }

    fn is_full(&self, more: usize) -> bool {
        let len = size(&self.file(0));
        len > 0 && len + more as u64 > self.max
    }

    fn rotate(&self, more: usize) -> io::Result<()> {
        let lock = File::create(self.dir.join(LOCK_FILE))?;
        let started = Instant::now();
        loop {
            match lock.try_lock() {
                Ok(()) => break,
                Err(TryLockError::WouldBlock) if started.elapsed() < LOCK_WAIT => {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(TryLockError::WouldBlock) => return Err(io::ErrorKind::WouldBlock.into()),
                // A filesystem without locks: rotate anyway, or the log would stop for good.
                Err(TryLockError::Error(_)) => break,
            }
        }
        // The other instance may have rotated while this one waited.
        if !self.is_full(more) {
            return Ok(());
        }
        // Oldest first, and stop at the first failure, so no file is written over by a newer one
        // that couldn't move on.
        for n in (0..FILES - 1).rev() {
            match fs::rename(self.file(n), self.file(n + 1)) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        Ok(())
    }

    /// The last `n` lines, oldest first, from the newest two files.
    pub fn last_lines(&self, n: usize) -> io::Result<Vec<String>> {
        let current = read_lossy(&self.file(0));
        let mut lines: Vec<String> = match &current {
            Ok(text) => tail(text, n),
            Err(_) => Vec::new(),
        };
        if lines.len() < n
            && let Ok(older) = read_lossy(&self.file(1))
        {
            let mut all = tail(&older, n - lines.len());
            all.append(&mut lines);
            return Ok(all);
        }
        current.map(|_| lines)
    }
}

/// What `tracing_subscriber` writes to: one `write` per event. Never fails, or the subscriber
/// would print its own error for every event.
impl Write for LogFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.append(&redact(&String::from_utf8_lossy(buf)));
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn size(path: &Path) -> u64 {
    fs::metadata(path).map_or(0, |m| m.len())
}

fn read_lossy(path: &Path) -> io::Result<String> {
    fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned())
}

fn tail(text: &str, n: usize) -> Vec<String> {
    let mut lines: Vec<String> = text.lines().rev().take(n).map(str::to_owned).collect();
    lines.reverse();
    lines
}

/// FR-UPD-28: every panic goes to the log, then to the hook that was there before. Writes to the
/// file directly: the panic may have come from inside `tracing`.
pub fn install_panic_hook(log: LogFile) {
    let earlier = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log.append(&panic_record(info));
        earlier(info);
    }));
}

fn panic_record(info: &std::panic::PanicHookInfo<'_>) -> String {
    let thread = std::thread::current();
    let at = info
        .location()
        .map_or_else(|| "an unknown place".to_owned(), ToString::to_string);
    let message = redact(&cut(
        info.payload_as_str().unwrap_or("(no message)"),
        PANIC_MESSAGE_CHARS,
    ));
    let trace = std::backtrace::Backtrace::force_capture().to_string();
    format!(
        "{} ERROR panic on thread {} at {at}: {message}\n{}\n",
        SystemClock.now(),
        thread.name().unwrap_or("(unnamed)"),
        cut(trace.trim_end(), BACKTRACE_CHARS),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log(max: u64) -> (tempfile::TempDir, LogFile) {
        let dir = tempfile::tempdir().unwrap();
        let log = LogFile::with_max(dir.path(), max);
        (dir, log)
    }

    fn names(log: &LogFile) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(log.dir())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n != LOCK_FILE)
            .collect();
        names.sort();
        names
    }

    fn every_line(log: &LogFile) -> Vec<String> {
        (0..FILES)
            .rev()
            .filter_map(|n| read_lossy(&log.file(n)).ok())
            .flat_map(|t| t.lines().map(str::to_owned).collect::<Vec<_>>())
            .collect()
    }

    #[test]
    fn fr_upd_27_a_full_file_rotates_and_five_files_are_kept() {
        let (_d, log) = log(100);
        for i in 0..200 {
            log.append(&format!("line {i:03}\n")); // 9 bytes: 11 to a file
        }
        assert_eq!(
            names(&log),
            [
                "pocket-forge.1.log",
                "pocket-forge.2.log",
                "pocket-forge.3.log",
                "pocket-forge.4.log",
                "pocket-forge.log"
            ]
        );
        let total: u64 = (0..FILES).map(|n| size(&log.file(n))).sum();
        assert!(total <= 500, "{total}");
        for n in 0..FILES {
            assert!(size(&log.file(n)) <= 100, "file {n}");
        }
        // The newest lines, in order, with no gap at a rotation.
        let lines = every_line(&log);
        let first = 200 - lines.len();
        let want: Vec<String> = (first..200).map(|i| format!("line {i:03}")).collect();
        assert_eq!(lines, want);
        assert_eq!(MAX_BYTES, 2 * 1024 * 1024);
    }

    #[test]
    fn fr_upd_27_two_instances_on_one_folder_lose_no_line() {
        let (d, first) = log(4_000);
        // Two instances, two threads each: every handle and every lock is its own.
        let threads: Vec<_> = (0..4)
            .map(|t| {
                let log = LogFile::with_max(d.path(), 4_000);
                std::thread::spawn(move || {
                    for i in 0..150 {
                        log.append(&format!("writer {t} line {i:04} {}\n", "x".repeat(8)));
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        // 600 lines of 28 bytes: 16.8 kB, so it rotated and still fits the five files.
        assert!(names(&first).len() > 1);
        let mut lines = every_line(&first);
        lines.sort();
        let mut want: Vec<String> = (0..4)
            .flat_map(|t| (0..150).map(move |i| format!("writer {t} line {i:04} xxxxxxxx")))
            .collect();
        want.sort();
        assert_eq!(lines, want);
    }

    #[test]
    fn fr_upd_27_a_held_rotation_lock_neither_blocks_nor_grows_the_log_without_end() {
        let (_d, log) = log(100);
        log.append(&"a".repeat(90));
        let lock = File::create(log.dir().join(LOCK_FILE)).unwrap();
        lock.lock().unwrap();
        let started = Instant::now();
        for _ in 0..5 {
            log.append(&"b".repeat(50));
        }
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(names(&log), ["pocket-forge.log"], "no rotation");
        assert_eq!(
            size(&log.file(0)),
            190,
            "up to twice the size, then dropped"
        );
        drop(lock);
        log.append("after\n");
        assert_eq!(read_lossy(&log.file(0)).unwrap(), "after\n");
    }

    #[test]
    fn fr_upd_27_a_folder_that_cant_be_written_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        // `logs` is a file, so no log can be made (on every OS, and also as root).
        fs::write(dir.path().join(LOG_DIR), b"in the way").unwrap();
        let mut log = LogFile::new(dir.path());
        assert_eq!(
            log.write(b"a line\n").unwrap(),
            7,
            "the caller sees no error"
        );
        assert!(log.last_lines(5).is_err());
        assert_eq!(fs::read(dir.path().join(LOG_DIR)).unwrap(), b"in the way");
    }

    #[test]
    fn fr_upd_30_the_last_lines_continue_into_the_older_file() {
        let (_d, log) = log(30);
        for i in 0..7 {
            log.append(&format!("line {i:03}\n")); // 3 to a file
        }
        assert_eq!(
            log.last_lines(3).unwrap(),
            ["line 004", "line 005", "line 006"]
        );
        assert_eq!(log.last_lines(1).unwrap(), ["line 006"]);
        // The newest two files at most.
        assert_eq!(log.last_lines(200).unwrap().len(), 4);
    }

    #[test]
    fn fr_upd_32_what_the_subscriber_writes_is_redacted() {
        let (_d, mut log) = log(1_000);
        log.write_all(
            b"INFO failed command=\"x_y\" message=invalid type: string \"a mossy floor\"\n",
        )
        .unwrap();
        assert_eq!(
            log.last_lines(1).unwrap(),
            ["INFO failed command=\"x_y\" message=invalid type: string \"<13 chars>\""]
        );
    }
}
