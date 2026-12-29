//! The text of a crash report, and the file it is saved in.
//!
//! The report has named sections, each with one item on a line. The number in its first line is raised
//! when a change would mislead a program that reads it.

use crate::win::{self, Context, ExceptionRecord, WrittenCode};
use crate::overrides::InstalledMods;
use crate::{active_mods, call_stack, game_version, image_size};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

const FORMAT_LINE: &str = "BinaryBugfixCrashReport 1";
/// In the NativeMods folder.
pub const FOLDER: &str = "BinaryBugfixReports";
const FILE_PREFIX: &str = "BinaryBugfix-crash-";
const FILES_KEPT: usize = 10;
const FRAMES_LISTED: usize = 60; // after these, only ours
const MOST_STACK_LINES: usize = 100;
const FRAMES_CHECKED: usize = 2000;
const LONGEST_ERROR: usize = 500;

const ACCESS_VIOLATION: u32 = 0xC000_0005;
const REGISTERS: [&str; 17] = [
    "rax", "rcx", "rdx", "rbx", "rsp", "rbp", "rsi", "rdi", "r8", "r9", "r10", "r11", "r12", "r13", "r14", "r15",
    "rip",
];

pub struct Crash {
    /// Null for a panic.
    pub record: *const ExceptionRecord,
    pub context: *const Context,
    pub panic: Option<Panic>,
}

pub struct Panic {
    pub text: String,
    /// Such as `src\crit_rules.rs:120`.
    pub location: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Involvement {
    /// Our code, or a Windows function that it called.
    Cause,
    /// Our code had called the game's.
    Possible,
    /// Our code was not running on that thread. It may have done damage earlier.
    NotSeen,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Owner {
    Ours,
    Windows,
    /// The game or another mod.
    Other,
}

/// What stays the same while the game runs, found before anything goes wrong.
pub struct Environment {
    pub our_module: usize,
    pub game_module: usize,
    pub folder: PathBuf,
    versions: String,
}

impl Environment {
    pub fn new(our_module: win::Module, game_module: win::Module, folder: PathBuf) -> Self {
        let game_exe = unsafe { win::GetModuleHandleW(std::ptr::null()) };
        let (major, minor, build) = win::windows_version();
        let versions = format!(
            "dll_version: {}{}\ndll_build: {:08x}\nexe: {}\ngame_version: {}\nwindows_version: {major}.{minor}.{build}\n",
            env!("CARGO_PKG_VERSION"),
            if cfg!(feature = "dev-tools") { "-dev" } else { "" },
            build_time(our_module as usize),
            file_name(game_exe),
            version(game_exe),
        );
        Self { our_module: our_module as usize, game_module: game_module as usize, folder, versions }
    }
}

/// The report, how we are involved, and the error in one line.
///
/// # Safety
/// The crashed thread must be waiting.
pub unsafe fn describe(crash: &Crash, environment: &Environment, log_lines: &[String]) -> (String, Involvement, String) {
    let modules = win::loaded_modules();
    let (owners, stack) = describe_stack(crash.context, environment.our_module, &modules);
    let involvement = if crash.panic.is_some() { Involvement::Cause } else { involvement(&owners) };
    let (error_code, error, panic_location) = match &crash.panic {
        Some(panic) => {
            ("panic".to_owned(), one_line(&panic.text), format!("panic_location: {}\n", panic.location))
        }
        None => (format!("{:08x}", (*crash.record).code), describe_exception(&*crash.record), String::new()),
    };
    let report = format!(
        "{FORMAT_LINE}\n[crash]\ntime: {}\n{}involvement: {}\nerror_code: {error_code}\nerror: {error}\n\
        {panic_location}[stack]\n{stack}[registers]\n{}[hooks]\n{}[dlls]\n{}[log]\n{}",
        now(win::GetSystemTime).join("-", " ", ":"),
        environment.versions,
        match involvement {
            Involvement::Cause => "cause",
            Involvement::Possible => "possible",
            Involvement::NotSeen => "not_seen",
        },
        describe_registers(&*crash.context),
        describe_hooks(environment.game_module),
        describe_modules(&modules),
        describe_log(log_lines),
    );
    (without_user_folder(&report), involvement, without_user_folder(&error))
}

/// Saves the report in a new file, deletes the oldest ones, and returns the path of the new one.
pub fn save(report: &str, native_mods: &Path) -> std::io::Result<PathBuf> {
    let folder = native_mods.join(FOLDER);
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(format!("{FILE_PREFIX}{}.log", now(win::GetLocalTime).join("-", "-", "")));
    std::fs::write(&path, report)?;
    let mut reports: Vec<_> = std::fs::read_dir(&folder)?
        .flatten()
        .filter(|file| file.file_name().to_string_lossy().starts_with(FILE_PREFIX))
        .map(|file| file.path())
        .collect();
    reports.sort(); // their names start with the time
    for old in reports.iter().rev().skip(FILES_KEPT) {
        let _ = std::fs::remove_file(old);
    }
    Ok(path)
}

/// The game's `Data` folder, from `bin\NativeMods`.
fn game_data(native_mods: &Path) -> PathBuf {
    native_mods.ancestors().nth(2).unwrap_or(Path::new("")).join("Data")
}

/// Adds the active mods, and the files of mods that replace others, to a saved report, before the log.
pub fn add_mods(report: &Path, native_mods: &Path) -> std::io::Result<()> {
    let installed = InstalledMods::find(game_data(native_mods));
    let [base_game, mods] = active_mods::describe(&installed);
    let sections: String = [base_game, mods, ("overrides", installed.overrides())]
        .iter()
        .filter(|(_, lines)| !lines.is_empty())
        .map(|(name, lines)| format!("[{name}]\n{}", free_text(lines.iter().map(String::as_str))))
        .collect();
    let saved = std::fs::read_to_string(report)?;
    std::fs::write(report, saved.replacen("\n[log]\n", &format!("\n{sections}[log]\n"), 1))
}

/// `owners` holds whose code each function on the call stack is, starting where the crash happened.
fn involvement(owners: &[Owner]) -> Involvement {
    match owners.iter().find(|&&owner| owner != Owner::Windows) {
        Some(Owner::Ours) => Involvement::Cause,
        _ if owners.contains(&Owner::Ours) => Involvement::Possible,
        _ => Involvement::NotSeen,
    }
}

unsafe fn describe_stack(context: *const Context, our_module: usize, modules: &[win::Module]) -> (Vec<Owner>, String) {
    let mut owners = Vec::new();
    let mut lines = String::new();
    let mut line_count = 0;
    call_stack::walk(*context, |address| {
        let (owner, place) = describe_address(address as usize, our_module, modules);
        if owners.len() < FRAMES_LISTED || (owner == Owner::Ours && line_count < MOST_STACK_LINES) {
            line_count += 1;
            let mark = if owner == Owner::Windows { " (Windows)" } else { "" };
            let _ = writeln!(lines, "{place}{mark}");
        }
        owners.push(owner);
        owners.len() < FRAMES_CHECKED
    });
    (owners, lines)
}

fn describe_address(address: usize, our_module: usize, modules: &[win::Module]) -> (Owner, String) {
    if let Some((source, distance)) = win::find_executable_copy(address) {
        return (Owner::Ours, format!("generated:{source}+0x{distance:x}"));
    }
    let Some(module) = module_at(address, modules) else {
        return (Owner::Other, format!("0x{address:x}"));
    };
    let owner = if module as usize == our_module {
        Owner::Ours
    } else if is_part_of_windows(module) {
        Owner::Windows
    } else {
        Owner::Other
    };
    (owner, format!("{}+0x{:x}", file_name(module), address - module as usize))
}

fn module_at(address: usize, modules: &[win::Module]) -> Option<win::Module> {
    modules.iter().copied().find(|&module| {
        let start = module as usize;
        (start..start + image_size(start) as usize).contains(&address)
    })
}

fn is_part_of_windows(module: win::Module) -> bool {
    let windows_folder = std::env::var_os("SystemRoot");
    win::module_path(module).zip(windows_folder).is_some_and(|(path, folder)| {
        let lowercase = |path: &Path| PathBuf::from(path.as_os_str().to_ascii_lowercase());
        lowercase(&path).starts_with(lowercase(Path::new(&folder)))
    })
}

fn describe_exception(record: &ExceptionRecord) -> String {
    let name = match record.code {
        ACCESS_VIOLATION => "access violation",
        0x8000_0003 => "breakpoint",
        0xC000_001D => "illegal instruction",
        0xC000_0094 => "integer division by zero",
        0xC000_00FD => "stack overflow",
        0xE06D_7363 => "C++ exception",
        _ => "exception",
    };
    if record.code != ACCESS_VIOLATION {
        return name.to_owned();
    }
    let [kind, address, ..] = record.parameters;
    let action = match kind {
        0 => "reading",
        1 => "writing",
        _ => "executing",
    };
    format!("{name}, {action} 0x{address:x}")
}

fn describe_registers(context: &Context) -> String {
    let line = |(index, name): (usize, &&str)| format!("{name} {:016x}\n", context.get(Context::RAX + 8 * index));
    REGISTERS.iter().enumerate().map(line).collect()
}

/// Every place where we changed the game's code, and whether it still holds what we wrote.
fn describe_hooks(game_module: usize) -> String {
    let game = game_module..game_module + image_size(game_module) as usize;
    let line = |code: &WrittenCode| {
        format!("{} 0x{:x} {}\n", code.source, code.address - game_module, describe_state(code))
    };
    win::written_code().iter().filter(|code| game.contains(&code.address)).map(line).collect()
}

fn describe_state(code: &WrittenCode) -> String {
    let now: Vec<u8> = (0..code.bytes.len()).filter_map(|offset| win::read(code.address + offset)).collect();
    if now == code.bytes {
        return "intact".to_owned();
    }
    let now: Vec<_> = now.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("changed {}", now.join(" "))
}

/// The loaded files that are not part of Windows, each with its version and size in memory. This includes
/// the DLLs of mods, whatever loaded them.
fn describe_modules(modules: &[win::Module]) -> String {
    let game_exe = win::module_path(unsafe { win::GetModuleHandleW(std::ptr::null()) });
    let game_folder = game_exe.as_deref().and_then(Path::parent).and_then(Path::parent); // above `bin`
    let others = modules.iter().filter(|&&module| !is_part_of_windows(module));
    let lines: Vec<_> = others
        .map(|&module| {
            let path = win::module_path(module).unwrap_or_default();
            format!("{} {} {}", place_in_game(&path, game_folder), version(module), image_size(module as usize))
        })
        .collect();
    free_text(lines.iter().map(String::as_str))
}

/// `bin\NativeMods\Some Mod.dll` for a file in the game's folder, and only the name of any other file.
fn place_in_game(path: &Path, game_folder: Option<&Path>) -> String {
    let file_name = path.file_name().map(Path::new).unwrap_or(Path::new("unknown"));
    let inside = game_folder.and_then(|folder| {
        let start = folder.as_os_str().len();
        let text = path.to_str()?;
        let is_inside = text.get(..start)?.eq_ignore_ascii_case(folder.to_str()?);
        text.get(start..).filter(|_| is_inside)?.strip_prefix('\\')
    });
    inside.unwrap_or(&file_name.to_string_lossy()).to_owned()
}

fn describe_log(lines: &[String]) -> String {
    free_text(lines.iter().map(String::as_str))
}

/// Text that we do not choose. A space before `[` keeps a line from starting a section.
fn free_text<'a>(texts: impl Iterator<Item = &'a str>) -> String {
    let space = |line: &str| if line.starts_with('[') { " " } else { "" };
    texts.flat_map(str::lines).map(|line| format!("{}{line}\n", space(line))).collect()
}

fn one_line(text: &str) -> String {
    text.lines().collect::<Vec<_>>().join(" ").chars().take(LONGEST_ERROR).collect()
}

/// Without its folder, which can contain the player's name.
fn file_name(module: win::Module) -> String {
    let name = win::module_path(module).and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned()));
    name.unwrap_or_else(|| "unknown".to_owned())
}

fn version(module: win::Module) -> String {
    let image = unsafe { std::slice::from_raw_parts(module as *const u8, image_size(module as usize) as usize) };
    // Without spaces, because the list of DLLs is read from the right.
    game_version::product_version(image).map_or_else(|| "-".to_owned(), |version| version.trim().replace(' ', "_"))
}

/// The time in the file's header, which tells two builds of the same version apart.
fn build_time(module: usize) -> u32 {
    let pe_header = win::read::<u32>(module + 0x3c).unwrap_or(0) as usize;
    win::read(module + pe_header + 8).unwrap_or(0)
}

/// Replaces the player's own folder in paths, because its name is usually the player's.
fn without_user_folder(text: &str) -> String {
    match std::env::var("USERPROFILE") {
        Ok(folder) if !folder.is_empty() => replace_path(text, &folder, "%USERPROFILE%"),
        _ => text.to_owned(),
    }
}

/// Ignores case and the kind of slash.
fn replace_path(text: &str, path: &str, replacement: &str) -> String {
    let simplify = |text: &str| text.to_ascii_lowercase().replace('/', "\\"); // keeps every position
    let (simple_text, simple_path) = (simplify(text), simplify(path));
    let mut result = String::new();
    let mut copied = 0;
    for (start, _) in simple_text.match_indices(&simple_path) {
        result += &text[copied..start];
        result += replacement;
        copied = start + path.len();
    }
    result + &text[copied..]
}

struct Time(win::SystemTime);

/// `read_clock` is `GetSystemTime` for UTC or `GetLocalTime`.
fn now(read_clock: unsafe extern "system" fn(*mut win::SystemTime)) -> Time {
    let mut time = win::SystemTime::default();
    unsafe { read_clock(&mut time) };
    Time(time)
}

impl Time {
    fn join(&self, in_date: &str, between: &str, in_time: &str) -> String {
        let win::SystemTime { year, month, day, hour, minute, second, .. } = self.0;
        format!("{year}{in_date}{month:02}{in_date}{day:02}{between}{hour:02}{in_time}{minute:02}{in_time}{second:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_code_outside_windows_decides_the_involvement() {
        use Owner::*;
        assert_eq!(involvement(&[Ours, Other]), Involvement::Cause);
        assert_eq!(involvement(&[Windows, Windows, Ours, Other]), Involvement::Cause);
        assert_eq!(involvement(&[Other, Ours, Other]), Involvement::Possible);
        assert_eq!(involvement(&[Windows, Other, Ours]), Involvement::Possible);
        assert_eq!(involvement(&[Other, Windows]), Involvement::NotSeen);
        assert_eq!(involvement(&[]), Involvement::NotSeen);
    }

    #[test]
    fn an_access_violation_names_the_address() {
        let mut record: ExceptionRecord = unsafe { std::mem::zeroed() };
        record.code = ACCESS_VIOLATION;
        record.parameters[..2].copy_from_slice(&[1, 0x30]);
        assert_eq!(describe_exception(&record), "access violation, writing 0x30");
    }

    #[test]
    fn the_players_folder_is_left_out_of_paths() {
        let replace = |text| replace_path(text, r"C:\Users\Some One", "%USERPROFILE%");
        assert_eq!(replace(r"at C:\Users\Some One\a.khn, c:/users/some one/b"), r"at %USERPROFILE%\a.khn, %USERPROFILE%/b");
        assert_eq!(replace("D:/Games/BG3/Data"), "D:/Games/BG3/Data");
    }

    #[test]
    fn code_that_someone_else_changed_is_marked() {
        let code = win::executable_copy(&[0x90; 8]).unwrap();
        unsafe { win::write_code(code, &[0xCC, 0xCC]) };
        let state = || {
            let written = win::written_code().into_iter().find(|written| written.address == code as usize);
            describe_state(&written.unwrap())
        };
        assert_eq!(state(), "intact");
        unsafe { code.add(1).write_volatile(0xC3) };
        assert_eq!(state(), "changed cc c3");
    }

    #[test]
    fn a_dll_is_listed_with_its_folder_only_inside_the_game() {
        let place = |path| place_in_game(Path::new(path), Some(Path::new(r"D:\Games\Baldurs Gate 3")));
        assert_eq!(place(r"d:\games\baldurs gate 3\bin\NativeMods\Some Mod.dll"), r"bin\NativeMods\Some Mod.dll");
        assert_eq!(place(r"C:\Users\Some One\Overlay\overlay.dll"), "overlay.dll");
        assert_eq!(place(r"D:\Games\Baldurs Gate 3 Toolkit\tool.dll"), "tool.dll");
    }

    #[test]
    fn free_text_cannot_start_a_section() {
        assert_eq!(free_text(["[stack]", "two\n[lines]"].into_iter()), " [stack]\ntwo\n [lines]\n");
    }

    #[test]
    fn a_long_error_is_cut_to_one_short_line() {
        let error = one_line(&format!("first\r\nsecond {}", "é".repeat(600)));
        assert!(error.starts_with("first second é"));
        assert_eq!(error.chars().count(), LONGEST_ERROR);
    }

    #[test]
    fn only_the_newest_reports_are_kept() {
        let native_mods = std::env::temp_dir().join(format!("binary-bugfix-reports-{}", std::process::id()));
        let folder = native_mods.join(FOLDER);
        std::fs::create_dir_all(&folder).unwrap();
        for day in 1..=12 {
            std::fs::write(folder.join(format!("{FILE_PREFIX}2020-01-{day:02}-000000.log")), "old").unwrap();
        }
        std::fs::write(folder.join("BinaryBugfix.log"), "another file").unwrap();
        let newest = save("new", &native_mods).unwrap();
        let left: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|file| file.unwrap().path()).collect();
        std::fs::remove_dir_all(&native_mods).unwrap();
        assert_eq!(left.len(), FILES_KEPT + 1, "{left:?}");
        assert!(left.contains(&newest) && left.contains(&folder.join("BinaryBugfix.log")));
        assert!(!left.contains(&folder.join(format!("{FILE_PREFIX}2020-01-03-000000.log"))), "{left:?}");
    }

    #[test]
    fn the_games_data_is_found_from_the_native_mods() {
        assert_eq!(game_data(Path::new(r"D:\Game\bin\NativeMods")), Path::new(r"D:\Game\Data"));
    }
}
