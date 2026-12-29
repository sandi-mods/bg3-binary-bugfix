//! BinaryBugfixReporter: shows a crash report that BinaryBugfix.dll has saved, and sends it if asked.
//!
//! The DLL starts it with the path of the report. Nothing is sent before the player presses Send report,
//! and View report shows exactly what that would send.
#![windows_subsystem = "windows"]

mod report;
mod send;
mod win;
mod window;

use std::path::PathBuf;

const TITLE: &str = "Game Crash (reported by Binary Bugfix)";

fn main() {
    let Some(path) = std::env::args_os().nth(1).map(PathBuf::from) else {
        win::show_message(TITLE, "Binary Bugfix opens this program when the game crashes. It does nothing on its own.");
        return;
    };
    let contents = std::fs::read(&path).unwrap_or_default();
    match report::Report::parse(&String::from_utf8_lossy(&contents)) {
        Some(report) => window::show(report, std::path::absolute(&path).unwrap_or(path)),
        None => {
            let file_name = path.file_name().unwrap_or_default().display();
            win::show_message(TITLE, &format!("The game has crashed, but the report {file_name} could not be read."));
        }
    }
}
