//! Notices when the game crashes, saves a report and tells the player.
//!
//! The reporter shows the report and can send it. If it is not beside the DLL, we show a plain message.
//! A crash without our code on the call stack is only saved, as it is probably not ours.
//!
//! Windows calls one handler when nothing else has handled an exception. We put ours before the ones of
//! the game and of other mods, and pass every crash on to them. The game does not do so: it replaces our
//! handler as it starts, so `stay_first` must be called regularly.
//!
//! The crashed thread waits while our own thread does the work, because its stack may be full. A panic
//! never reaches the handler, as it closes the game at once, so a panic hook reports it.
//!
//! If another mod's handler is next, it goes before our message, because it may show its own. Script
//! Extender's does for its own crashes, and closes the game. Otherwise it calls the handler that it
//! replaced, which is ours, and then we show the message.

use crate::crash_report::{self, Crash, Environment, Involvement, Panic};
use crate::detour::absolute_jump;
use crate::file_message::{FileMessage, ISSUES_PAGE};
use crate::win::{self, Context, ExceptionPointers};
use std::cell::Cell;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicUsize, Ordering::SeqCst};
use std::thread::JoinHandle;

/// If the crash left a lock behind that the report needs, the game must still be able to close.
const LONGEST_WRITING_MS: u32 = 10_000;
const FOREVER: u32 = u32::MAX;
const MOST_PREVIOUS_HANDLERS: usize = 8;

const POPUP_TITLE: &str = "Game Crash (reported by Binary Bugfix)";
/// Beside the DLL. Players can leave it out.
const REPORTER: &str = "BinaryBugfixReporter.exe";

/// The handlers that ours replaced, oldest first.
static PREVIOUS: [AtomicUsize; MOST_PREVIOUS_HANDLERS] = [const { AtomicUsize::new(0) }; MOST_PREVIOUS_HANDLERS];
static PREVIOUS_COUNT: AtomicUsize = AtomicUsize::new(0);
static GAME_START: AtomicUsize = AtomicUsize::new(0);
static GAME_END: AtomicUsize = AtomicUsize::new(0);

static HAS_CRASHED: AtomicBool = AtomicBool::new(false);
/// The first crash. It is on the stack of its thread, which waits. Null asks our thread to end.
static CRASH: AtomicPtr<Crash> = AtomicPtr::new(std::ptr::null_mut());
static WRITING_THREAD: AtomicU32 = AtomicU32::new(0);

static CRASHED: Event = Event::new();
static REPORT_WRITTEN: Event = Event::new();
static MESSAGE_WANTED: Event = Event::new();
static MESSAGE_CLOSED: Event = Event::new();

thread_local! {
    /// How many of our calls to a previous handler this thread is in.
    static HANDLER_DEPTH: Cell<usize> = const { Cell::new(0) };
}

/// Stays set once it is set.
struct Event(AtomicUsize);

impl Event {
    const fn new() -> Self {
        Self(AtomicUsize::new(0))
    }

    fn create(&self) -> bool {
        let handle = unsafe { win::CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        self.0.store(handle as usize, SeqCst);
        !handle.is_null()
    }

    fn set(&self) {
        unsafe { win::SetEvent(self.0.load(SeqCst) as win::Handle) };
    }

    /// False if it was not set in time.
    fn wait(&self, milliseconds: u32) -> bool {
        unsafe { win::WaitForSingleObject(self.0.load(SeqCst) as win::Handle, milliseconds) == 0 }
    }
}

unsafe extern "system" fn on_unhandled_exception(pointers: *mut ExceptionPointers) -> i32 {
    if win::GetCurrentThreadId() == WRITING_THREAD.load(SeqCst) {
        return pass_on(pointers);
    }
    let crash = Crash { record: (*pointers).record, context: (*pointers).context, panic: None };
    let is_written = write_report(&crash);
    let other_mod_is_next = next_handler().is_some_and(|handler| !belongs_to_game(handler));
    if is_written && !other_mod_is_next {
        show_message();
    }
    let result = pass_on(pointers);
    if is_written {
        show_message();
    }
    result
}

fn on_panic(panic: &std::panic::PanicHookInfo) {
    let mut context = Context([0; 1232]);
    unsafe { win::RtlCaptureContext(&mut context) };
    if unsafe { win::GetCurrentThreadId() } == WRITING_THREAD.load(SeqCst) {
        return;
    }
    let text = panic.payload_as_str().unwrap_or("no text").to_owned();
    let location = panic.location().map(|place| format!("{}:{}", place.file(), place.line())).unwrap_or_default();
    let crash = Crash { record: std::ptr::null(), context: &context, panic: Some(Panic { text, location }) };
    if write_report(&crash) {
        show_message();
    }
}

/// Only the first crash is reported. False if the report takes too long.
fn write_report(crash: &Crash) -> bool {
    if !HAS_CRASHED.swap(true, SeqCst) {
        CRASH.store((&raw const *crash).cast_mut(), SeqCst);
        CRASHED.set();
    }
    REPORT_WRITTEN.wait(LONGEST_WRITING_MS)
}

/// Returns when the player has closed the message, now or earlier.
fn show_message() {
    MESSAGE_WANTED.set();
    MESSAGE_CLOSED.wait(FOREVER);
}

/// The handler that ours replaced. That one may have replaced ours earlier and call it, in which case the
/// one before that is next.
fn next_handler() -> Option<usize> {
    let position = PREVIOUS_COUNT.load(SeqCst).checked_sub(HANDLER_DEPTH.get() + 1)?;
    let handler = PREVIOUS[position].load(SeqCst);
    win::read::<u8>(handler).map(|_| handler) // its DLL may be gone
}

fn belongs_to_game(handler: usize) -> bool {
    (GAME_START.load(SeqCst)..GAME_END.load(SeqCst)).contains(&handler)
}

unsafe fn pass_on(pointers: *mut ExceptionPointers) -> i32 {
    let Some(handler) = next_handler() else { return win::CONTINUE_SEARCH };
    let handler: win::ExceptionHandler = std::mem::transmute(handler);
    HANDLER_DEPTH.set(HANDLER_DEPTH.get() + 1);
    let result = handler(pointers);
    HANDLER_DEPTH.set(HANDLER_DEPTH.get() - 1);
    result
}

pub struct Handler {
    /// Jumps to our handler. It stays when the DLL unloads, for handlers that pass crashes on to it.
    relay: *mut u8,
    thread: JoinHandle<()>,
}

const RELAY_TARGET: usize = 6;
const RELAY_WITHOUT_TARGET: usize = 14;
const RETURN_CONTINUE_SEARCH: [u8; 3] = [0x31, 0xC0, 0xC3]; // xor eax, eax; ret

impl Handler {
    pub fn install(environment: Environment) -> Option<Self> {
        let mut relay = absolute_jump(on_unhandled_exception as *const () as usize).to_vec();
        relay.extend(RETURN_CONTINUE_SEARCH);
        let relay = win::executable_copy(&relay)?;
        if ![&CRASHED, &REPORT_WRITTEN, &MESSAGE_WANTED, &MESSAGE_CLOSED].into_iter().all(Event::create) {
            return None;
        }
        let game = environment.game_module;
        GAME_START.store(game, SeqCst);
        GAME_END.store(game + crate::image_size(game) as usize, SeqCst);
        let thread = std::thread::spawn(move || report_first_crash(&environment));

        let handler = Self { relay, thread };
        handler.stay_first();
        std::panic::set_hook(Box::new(on_panic));
        Some(handler)
    }

    /// Puts our handler back in front if another one has replaced it.
    pub fn stay_first(&self) {
        let replaced = unsafe { win::SetUnhandledExceptionFilter(self.relay as usize) };
        if replaced == self.relay as usize {
            return;
        }
        let count = PREVIOUS_COUNT.load(SeqCst);
        // A handler that is back has left out the ones after it.
        let known = PREVIOUS[..count].iter().position(|handler| handler.load(SeqCst) == replaced);
        let position = known.unwrap_or(count).min(MOST_PREVIOUS_HANDLERS - 1);
        PREVIOUS[position].store(replaced, SeqCst);
        PREVIOUS_COUNT.store(if replaced == 0 { 0 } else { position + 1 }, SeqCst);
    }

    /// The newest previous handler comes first again. If it calls ours, it gets the one before it.
    pub fn remove(self) {
        self.stay_first();
        let count = PREVIOUS_COUNT.load(SeqCst);
        let from_newest = |distance| count.checked_sub(distance).map(|position| PREVIOUS[position].load(SeqCst));
        let relay_target = from_newest(2).unwrap_or(self.relay as usize + RELAY_WITHOUT_TARGET);
        unsafe {
            win::write_code(self.relay.add(RELAY_TARGET), &relay_target.to_le_bytes());
            win::SetUnhandledExceptionFilter(from_newest(1).unwrap_or(0));
        }
        drop(std::panic::take_hook());
        CRASHED.set();
        let _ = self.thread.join();
    }
}

fn report_first_crash(environment: &Environment) {
    WRITING_THREAD.store(unsafe { win::GetCurrentThreadId() }, SeqCst);
    CRASHED.wait(FOREVER);
    let Some(crash) = (unsafe { CRASH.load(SeqCst).as_ref() }) else { return };
    let is_panic = crash.panic.is_some();
    let log_lines = crate::session_log();
    let (report, involvement, error) = unsafe { crash_report::describe(crash, environment, &log_lines) };
    let saved = crash_report::save(&report, &environment.folder).ok();
    // Later than the rest, which is then already safe if this fails.
    if let Some(path) = &saved {
        let _ = crash_report::add_mods(path, &environment.folder);
    }
    crate::log(environment.our_module as win::Module, &format!("the game crashed: {error}"));
    REPORT_WRITTEN.set();

    MESSAGE_WANTED.wait(FOREVER);
    let reporter = environment.folder.join(REPORTER);
    let open_reporter = || saved.as_ref().is_some_and(|path| win::open_with(&reporter, path));
    if involvement == Involvement::NotSeen || open_reporter() {
        MESSAGE_CLOSED.set();
        return;
    }
    let file_name = saved.as_ref().and_then(|path| path.file_name()).map(|name| name.to_string_lossy());
    let text = message(involvement, is_panic, file_name.as_deref(), reporter.exists(), &error);
    if cfg!(test) {
        println!("message: {text}");
    } else {
        show(&text, saved.as_deref());
    }
    MESSAGE_CLOSED.set();
}

fn show(text: &str, saved: Option<&Path>) {
    let show_with_links = |file| FileMessage { title: POPUP_TITLE, text, file, page: ISSUES_PAGE }.show_error();
    if !saved.is_some_and(show_with_links) {
        win::show_error(POPUP_TITLE, text);
    }
}

fn message(
    involvement: Involvement, is_panic: bool, file_name: Option<&str>, reporter_is_installed: bool, error: &str,
) -> String {
    let cause = match involvement {
        Involvement::Cause if is_panic => "The game has crashed because of an error in Binary Bugfix.",
        Involvement::Cause => {
            "The game has crashed while running code from Binary Bugfix. This is probably an error in Binary Bugfix."
        }
        _ => "The game crashed in a way that might have been caused by Binary Bugfix.",
    };
    let report = match file_name {
        Some(name) => format!(
            "A report has been saved in the NativeMods/{} folder:\n{name}\n\n\
            As {REPORTER} {}, please attach the report to an issue to help correct the problem:",
            crash_report::FOLDER,
            if reporter_is_installed { "could not be opened" } else { "is not installed" }
        ),
        None => format!("The error is: {error}\n\nThe report could not be saved. Issues can be reported at:"),
    };
    let advice = "You can remove BinaryBugfix.dll from the Baldurs Gate 3/bin/NativeMods folder to remove Binary Bugfix \
        from the game.";
    format!(
        "{cause} Baldur's Gate 3 will close when this message is dismissed.\n\n{report}\n{ISSUES_PAGE}\n\n{advice}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::process::Command;

    const CRASH_KIND: &str = "CRASH_TEST_KIND";
    const REPORT_FOLDER: &str = "CRASH_TEST_FOLDER";
    const CLOSED_BY_GAME_HANDLER: i32 = 77;
    const CLOSED_BY_OTHER_MOD: i32 = 78;

    struct Outcome {
        exit_code: i32,
        reports: Vec<String>,
        messages: usize,
    }

    #[test]
    fn the_message_says_how_sure_we_are_and_where_the_report_is() {
        let ours = message(Involvement::Cause, false, Some("report.log"), false, "access violation");
        assert!(ours.contains("probably an error in Binary Bugfix"));
        assert!(ours.contains("report.log") && ours.contains(ISSUES_PAGE));
        let panic = message(Involvement::Cause, true, Some(""), false, "");
        assert!(panic.contains("because of an error in Binary Bugfix"));
        let possible = message(Involvement::Possible, false, Some(""), false, "");
        assert!(possible.contains("might have been caused by Binary Bugfix"));
        assert!(message(Involvement::Cause, false, None, false, "access violation").contains("access violation"));
    }

    #[test]
    fn the_message_says_why_the_reporter_is_not_used() {
        let missing = message(Involvement::Cause, false, Some("report.log"), false, "");
        assert!(missing.contains("BinaryBugfixReporter.exe is not installed"), "{missing}");
        let broken = message(Involvement::Cause, false, Some("report.log"), true, "");
        assert!(broken.contains("BinaryBugfixReporter.exe could not be opened"), "{broken}");
    }

    /// Needs a manifest beside the test exe that asks for version 6 of the common controls.
    #[test]
    #[ignore = "opens a window; does nothing without the path of a report in SHOW_MESSAGE_ABOUT"]
    fn show_the_message() {
        let Some(report) = std::env::var_os("SHOW_MESSAGE_ABOUT").map(PathBuf::from) else { return };
        let name = report.file_name().unwrap().to_string_lossy();
        show(&message(Involvement::Cause, false, Some(&name), false, ""), Some(&report));
    }

    #[test]
    fn a_bad_read_is_reported_and_passed_on_to_the_game() {
        let outcome = crash_in_another_process("read");
        assert_eq!(outcome.exit_code, CLOSED_BY_GAME_HANDLER);
        assert_eq!((outcome.reports.len(), outcome.messages), (1, 1));
        let report = &outcome.reports[0];
        for expected in ["BinaryBugfixCrashReport 1\n[crash]\n", "\ninvolvement: cause\n", "\nerror_code: c0000005\n"] {
            assert!(report.contains(expected), "no {expected:?} in {report}");
        }
        assert!(report.contains("\nerror: access violation, reading 0x10\n"), "{report}");
        for section in ["stack", "registers", "hooks", "dlls", "log"] {
            assert!(report.contains(&format!("\n[{section}]\n")), "no {section} in {report}");
        }
        assert!(!report.contains(r":\"), "a path in {report}");
        let stack: Vec<_> =
            report.lines().skip_while(|&line| line != "[stack]").skip(1).take_while(|line| !line.starts_with('[')).collect();
        assert!(stack[0].starts_with("BinaryBugfix") && !stack[0].contains(' '), "{stack:?}");
        assert!(stack.last().unwrap().to_lowercase().starts_with("ntdll.dll+0x"), "{stack:?}");
        assert!(stack.last().unwrap().ends_with(" (Windows)"), "{stack:?}");
    }

    #[test]
    fn the_mods_come_before_the_log() {
        const SETTINGS: &str = r"Larian Studios\Baldur's Gate 3\PlayerProfiles\Public\modsettings.lsx";
        const PACKAGE: &str = r"Larian Studios\Baldur's Gate 3\Mods\broken.pak";
        let settings = br#"<node id="ModuleShortDesc"><attribute id="Name" type="LSString" value="Some Mod"/></node>"#;
        let outcome = crash_beside("read", &[(SETTINGS, settings), (PACKAGE, b"")]);
        let report = &outcome.reports[0];
        let mods = "\n[modsettings]\nSome Mod | - | - | - | -\n[overrides]\nbroken.pak: could not be read\n[log]\n";
        assert!(report.contains(mods), "{report}");
        assert!(report.find("\n[dlls]\n") < report.find(mods), "{report}");
    }

    #[test]
    fn a_crash_without_our_code_is_only_saved() {
        let outcome = crash_in_another_process("read, outside our code");
        assert_eq!(outcome.exit_code, CLOSED_BY_GAME_HANDLER);
        assert!(outcome.reports[0].contains("\ninvolvement: not_seen\n"), "{}", outcome.reports[0]);
        assert_eq!(outcome.messages, 0);
    }

    #[test]
    fn a_full_stack_is_reported() {
        let outcome = crash_in_another_process("stack overflow");
        assert_eq!(outcome.exit_code, CLOSED_BY_GAME_HANDLER);
        let report = &outcome.reports[0];
        assert!(report.contains("\nerror: stack overflow\n"), "{report}");
        let stack_lines = report.lines().skip_while(|&line| line != "[stack]").skip(1).take_while(|line| !line.starts_with('['));
        assert_eq!(stack_lines.count(), 100);
    }

    #[test]
    fn a_panic_is_reported_with_its_text() {
        let outcome = crash_in_another_process("panic");
        let report = &outcome.reports[0];
        assert!(report.contains("\nerror_code: panic\nerror: on purpose\npanic_location: src"), "{report}");
        assert_eq!(outcome.messages, 1);
    }

    #[test]
    fn another_mod_that_passes_the_crash_on_leaves_one_report_and_one_message() {
        let outcome = crash_in_another_process("read, passed on by another mod");
        assert_eq!(outcome.exit_code, CLOSED_BY_GAME_HANDLER);
        assert_eq!((outcome.reports.len(), outcome.messages), (1, 1));
    }

    #[test]
    fn another_mod_that_reports_the_crash_itself_replaces_our_message() {
        let outcome = crash_in_another_process("read, reported by another mod");
        assert_eq!(outcome.exit_code, CLOSED_BY_OTHER_MOD);
        assert_eq!((outcome.reports.len(), outcome.messages), (1, 0));
    }

    #[test]
    fn the_reporter_replaces_our_message() {
        let windows_folder = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let some_program = std::fs::read(windows_folder.join(r"System32\where.exe")).unwrap();
        let outcome = crash_beside("read", &[(REPORTER, &some_program)]);
        assert_eq!(outcome.exit_code, CLOSED_BY_GAME_HANDLER);
        assert_eq!(outcome.messages, 0);
    }

    #[test]
    fn a_reporter_that_does_not_start_leaves_our_message() {
        let outcome = crash_beside("read", &[(REPORTER, b"not a program")]);
        assert_eq!(outcome.exit_code, CLOSED_BY_GAME_HANDLER);
        assert_eq!(outcome.messages, 1);
    }

    #[test]
    fn a_crash_after_unloading_goes_to_the_other_handlers_only() {
        let outcome = crash_in_another_process("read, after unloading");
        assert_eq!(outcome.exit_code, CLOSED_BY_GAME_HANDLER);
        assert_eq!((outcome.reports.len(), outcome.messages), (0, 0));
    }

    fn crash_in_another_process(kind: &str) -> Outcome {
        crash_beside(kind, &[])
    }

    /// `files` are put in the folder of the reports first, which also stands in for the player's settings folder.
    fn crash_beside(kind: &str, files: &[(&str, &[u8])]) -> Outcome {
        static FOLDER_NUMBER: AtomicUsize = AtomicUsize::new(0);
        let number = FOLDER_NUMBER.fetch_add(1, SeqCst);
        let folder = std::env::temp_dir().join(format!("binary-bugfix-{}-{number}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for (name, contents) in files {
            let path = folder.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        }
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["crash_handler::tests::crash_on_purpose", "--exact", "--ignored", "--nocapture"])
            .env(CRASH_KIND, kind)
            .env(REPORT_FOLDER, &folder)
            .env("LOCALAPPDATA", &folder)
            .output()
            .unwrap();
        let reports = match std::fs::read_dir(folder.join("BinaryBugfixReports")) {
            Ok(files) => files.map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap()).collect(),
            Err(_) => Vec::new(),
        };
        // The stand-in for the reporter can still be running.
        let is_removed = (0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            std::fs::remove_dir_all(&folder).is_ok()
        });
        assert!(is_removed, "could not remove {}", folder.display());
        let messages = String::from_utf8_lossy(&output.stdout).matches("message: ").count();
        Outcome { exit_code: output.status.code().unwrap(), reports, messages }
    }

    /// Like the game's, it does not call the handler that it replaced.
    unsafe extern "system" fn game_handler(_: *mut ExceptionPointers) -> i32 {
        std::process::exit(CLOSED_BY_GAME_HANDLER)
    }

    static REPLACED_BY_OTHER_MOD: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "system" fn passing_handler(pointers: *mut ExceptionPointers) -> i32 {
        let previous: win::ExceptionHandler = std::mem::transmute(REPLACED_BY_OTHER_MOD.load(SeqCst));
        previous(pointers)
    }

    unsafe extern "system" fn reporting_handler(_: *mut ExceptionPointers) -> i32 {
        std::process::exit(CLOSED_BY_OTHER_MOD)
    }

    #[test]
    #[ignore = "crashes; the other tests run it in a process of its own"]
    fn crash_on_purpose() {
        let Ok(kind) = std::env::var(CRASH_KIND) else { return };
        let folder = PathBuf::from(std::env::var_os(REPORT_FOLDER).unwrap());
        let this_exe = unsafe { win::GetModuleHandleW(std::ptr::null()) };
        let our_module = if kind == "read, outside our code" { std::ptr::null_mut() } else { this_exe };
        let handler = Handler::install(Environment::new(our_module, this_exe, folder)).unwrap();
        unsafe { win::SetUnhandledExceptionFilter(game_handler as *const () as usize) };
        handler.stay_first();
        let other_mod = match kind.as_str() {
            "read, passed on by another mod" | "read, after unloading" => Some(passing_handler as *const () as usize),
            "read, reported by another mod" => Some(reporting_handler as *const () as usize),
            _ => None,
        };
        if let Some(other_mod) = other_mod {
            let ours = unsafe { win::SetUnhandledExceptionFilter(other_mod) };
            REPLACED_BY_OTHER_MOD.store(ours, SeqCst);
            handler.stay_first();
            // The stand-in for the other mod is in this exe too.
            GAME_START.store(game_handler as *const () as usize, SeqCst);
            GAME_END.store(game_handler as *const () as usize + 1, SeqCst);
        }
        match kind.as_str() {
            "stack overflow" => crate::crash_kinds::fill_the_stack(),
            "panic" => panic!("on purpose"),
            "read, after unloading" => {
                handler.remove();
                crate::crash_kinds::read_from_nowhere();
            }
            _ => crate::crash_kinds::read_from_nowhere(),
        }
    }
}
