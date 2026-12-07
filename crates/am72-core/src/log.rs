//! Minimal log sink. Phase 1 deliberately does not pull a logging framework:
//! the interface here is what the rest of the product uses, and Phase 2 swaps
//! the implementation for `tracing` behind the same calls without touching
//! call sites.
//!
//! Rules enforced by construction: only `Code`, `&str` and integers can be
//! logged. There is no formatting macro that accepts arbitrary types, so a
//! secret cannot reach the log by accident.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use crate::error::Code;

struct Sink {
    path: PathBuf,
    file: Option<File>,
}

static SINK: OnceLock<Mutex<Sink>> = OnceLock::new();

/// Start logging to `path`. Idempotent: later calls are ignored.
pub fn init(path: impl AsRef<Path>) -> std::io::Result<()> {
    let path = path.as_ref().to_path_buf();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = OpenOptions::new().create(true).append(true).open(&path)?;
    let sink = Sink { path, file: Some(file) };
    let _ = SINK.set(Mutex::new(sink));
    Ok(())
}

fn write_line(level: &str, code: Option<Code>, message: &str) {
    let Some(lock) = SINK.get() else { return };
    let Ok(mut sink) = lock.lock() else { return };
    let line = match code {
        Some(c) => format!("{level}\t{}\t{message}\n", c.log_token()),
        None => format!("{level}\t-\t{message}\n"),
    };
    if let Some(file) = sink.file.as_mut() {
        let _ = file.write_all(line.as_bytes());
    }
}

pub fn info(message: &str) {
    write_line("INFO", None, message);
}

pub fn warn(message: &str) {
    write_line("WARN", None, message);
}

/// Log a failure by its stable code. The user-facing text is never logged.
pub fn failure(code: Code, detail: &str) {
    write_line("ERROR", Some(code), detail);
}

/// Where the sink is writing, for the diagnostics panel.
pub fn path() -> Option<PathBuf> {
    SINK.get().and_then(|l| l.lock().ok()).map(|s| s.path.clone())
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    // The workspace lints deny `unwrap`/`expect` even in tests, so the test
    // reports failures through `?` instead of panicking with a message.
    #[test]
    fn writes_and_reads_back() -> Result<(), Box<dyn Error>> {
        let dir = std::env::temp_dir().join("am72-log-test");
        let path = dir.join("t.log");
        let _ = std::fs::remove_file(&path);
        super::init(&path)?;
        super::info("hello");
        super::failure(super::Code::TokenSignature, "sig mismatch");
        let body = std::fs::read_to_string(&path)?;
        assert!(body.contains("INFO\t-\thello"));
        assert!(body.contains("E_TOKEN_SIG\tsig mismatch"));
        Ok(())
    }
}
