//! Measures how long our early fixes are in place before the game needs them.
//!
//! Does nothing without the `dev-tools` feature.

use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const DELAY_FILE: &str = "BinaryBugfixDelay.txt";

static LOADED_AT: OnceLock<Instant> = OnceLock::new();
static SEEN: Mutex<Vec<&str>> = Mutex::new(Vec::new());
/// Lines for the log, written by the DLL's own thread.
pub static EVENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn dll_loaded() {
    if cfg!(feature = "dev-tools") {
        let _ = LOADED_AT.set(Instant::now());
    }
}

/// The milliseconds since the DLL was loaded, to put after a line of the log. Empty without `dev-tools`.
pub fn stamp() -> String {
    let elapsed = LOADED_AT.get().map(Instant::elapsed);
    elapsed.map(|elapsed| format!("  [{} ms]", elapsed.as_millis())).unwrap_or_default()
}

/// Notes when this happened for the first time.
pub fn first(what: &'static str) {
    if !cfg!(feature = "dev-tools") {
        return;
    }
    let Some(loaded_at) = LOADED_AT.get() else { return };
    let elapsed = loaded_at.elapsed().as_millis();
    let Ok(mut seen) = SEEN.lock() else { return };
    if seen.contains(&what) {
        return;
    }
    seen.push(what);
    if let Ok(mut events) = EVENTS.lock() {
        events.push(format!("timing: {elapsed} ms after loading, {what}"));
    }
}

/// Waits for the number of milliseconds in `BinaryBugfixDelay.txt` beside the DLL, to act as a slow computer.
pub fn wait_if_asked(dll: Option<&Path>) {
    if !cfg!(feature = "dev-tools") {
        return;
    }
    let text = dll.and_then(|dll| std::fs::read_to_string(dll.with_file_name(DELAY_FILE)).ok());
    if let Some(milliseconds) = text.and_then(|text| text.trim().parse().ok()) {
        std::thread::sleep(Duration::from_millis(milliseconds));
        first("the delay we were asked for ended");
    }
}
