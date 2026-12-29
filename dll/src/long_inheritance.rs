//! A stats entry that many mods extend no longer crashes the game while it loads.
//!
//! A mod extends an entry by defining it again with `using` and the entry's own name. The game reads such
//! a definition by first reading the one before it, inside the same function, which takes 133 KB of stack
//! each time. Its stack is 1 MB, which 7 definitions use up. We give the game a larger stack for that
//! step, and a popup tells the player, since others can only use the same mods with a fix like this one.
//!
//! The approach is that of BG3 Stats Fix by Alyciazsa (MIT), <https://github.com/Alyciazsa/BG3-Stats-Fix>.
//! Like it, we only redirect the call, so Script Extender can still hook the function. If that mod has
//! already redirected it, we leave everything to it.

use crate::detour::{call_target, only_match, Detour};
use crate::game_string::GameString;
use crate::mod_path::stats_mod_folder;
use crate::win;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

/// The end of loading stats: reading all definitions, another step, and the check of the stack cookie.
const READ_DEFINITIONS_SITE: &str =
    "48 8B CF E8 ?? ?? ?? ?? 48 8B CF E8 ?? ?? ?? ?? 48 8B 8D D8 00 00 00 48 33 CC";
const READ_DEFINITIONS_CALL: usize = 3;

/// Opening a stats file and collecting its definitions. The file's path is at rsi.
const COLLECT_FILE_SITE: &str = "45 8B CD 45 8B C7 48 8B D6 48 8D 4D B0 E8 ?? ?? ?? ?? 90 80 7D B0 00 \
    0F 84 ?? ?? ?? ?? 4C 8D 45 B0 48 8B CF E8";
const COLLECT_FILE_CALL: usize = 36;
/// `mov rdx,rsi`, an argument that the function does not have.
const PASS_PATH: [u8; 3] = [0x48, 0x8B, 0xD6];

/// How the function that reads the definitions gets their list. It has to match `LIST` and `LIST_LENGTH`.
const USE_LIST: &str = "48 8B F1 48 8B 99 D8 03 00 00 48 85 DB 0F 84 ?? ?? 00 00 48 63 81 E4 03 00 00";
const USE_LIST_WITHIN: usize = 0x40;
const LIST: usize = 0x3D8;
const LIST_LENGTH: usize = 0x3E4;

/// With this many definitions, the first one included, the game crashes.
const DANGEROUS_LENGTH: usize = 7;
/// More than the 135,952 bytes that the game uses.
const STACK_PER_DEFINITION: usize = 0x2_8000;
/// More than the whole stack that the game reads the other entries with.
const STACK_FOR_THE_REST: usize = 0x20_0000;

const POPUP_TITLE: &str = "Stats Inheritance Limit Exceeded (reported by Binary Bugfix)";
const ENTRIES_IN_POPUP: usize = 3;

type ReadDefinitions = unsafe extern "system" fn(stats: usize) -> bool;
type CollectFile = unsafe extern "system" fn(stats: usize, unused: usize, file: usize) -> i32;

static READ_DEFINITIONS: AtomicUsize = AtomicUsize::new(0);
static COLLECT_FILE: AtomicUsize = AtomicUsize::new(0);
static SOURCES: Mutex<Option<Sources>> = Mutex::new(None);
static LAST_POPUP: Mutex<String> = Mutex::new(String::new());
/// The player's setting. The log says the same either way.
pub static SHOW_WARNING: AtomicBool = AtomicBool::new(true);
/// Lines for the log, written by the DLL's own thread.
pub static EVENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The text of one `new entry`, as the game collects it before it reads any.
#[repr(C)]
struct Definition {
    text: *const u8,
    text_length: i32,
    _unread: [u32; 7],
    /// The definition of the same entry that this one replaces.
    previous: *const Definition,
}

impl Definition {
    unsafe fn text(&self) -> String {
        if self.text.is_null() {
            return String::new();
        }
        String::from_utf8_lossy(std::slice::from_raw_parts(self.text, self.text_length as usize)).into_owned()
    }
}

/// The definitions that the game has collected: the last one of each entry.
unsafe fn definitions(stats: usize) -> &'static [*const Definition] {
    let list = *((stats + LIST) as *const *const *const Definition);
    let length = *((stats + LIST_LENGTH) as *const i32);
    if list.is_null() { &[] } else { std::slice::from_raw_parts(list, length as usize) }
}

/// Which mod each definition comes from.
#[derive(Default)]
struct Sources {
    mods: Vec<String>,
    mod_of_definition: HashMap<usize, usize>,
    /// The list as it was after the previous file.
    seen: Vec<usize>,
}

impl Sources {
    /// Notes the definitions that were not there before the file at `path`.
    unsafe fn note_file(&mut self, path: &str, definitions: &[*const Definition]) {
        let mod_name = stats_mod_folder(path).unwrap_or(path);
        if self.mods.last().map(String::as_str) != Some(mod_name) {
            self.mods.push(mod_name.to_owned());
        }
        let this_mod = self.mods.len() - 1;
        self.seen.resize(definitions.len(), 0);
        for (seen, &newest) in self.seen.iter_mut().zip(definitions) {
            if *seen == newest as usize {
                continue;
            }
            *seen = newest as usize;
            let mut definition = newest;
            while !definition.is_null() && !self.mod_of_definition.contains_key(&(definition as usize)) {
                self.mod_of_definition.insert(definition as usize, this_mod);
                definition = (*definition).previous;
            }
        }
    }

    fn mod_of(&self, definition: *const Definition) -> &str {
        let index = self.mod_of_definition.get(&(definition as usize));
        index.map_or("(unknown)", |&index| &self.mods[index])
    }
}

/// Definitions of one entry that the game has to read inside one another.
#[derive(Debug, PartialEq)]
struct Chain {
    entry: String,
    /// In load order, one for each definition.
    mods: Vec<String>,
}

impl Chain {
    unsafe fn ending_with(newest: *const Definition, sources: &Sources) -> Self {
        let text = (*newest).text();
        let entry = argument(&text, "new entry").unwrap_or("(unknown)").to_owned();
        let mut mods = vec![sources.mod_of(newest).to_owned()];
        let mut definition = newest;
        while !(*definition).previous.is_null() && argument(&(*definition).text(), "using") == Some(&entry) {
            definition = (*definition).previous;
            mods.push(sources.mod_of(definition).to_owned());
        }
        mods.reverse();
        Self { entry, mods }
    }

    fn length(&self) -> usize {
        self.mods.len()
    }

    /// The mods in load order. One that defines the entry several times in a row is named once.
    fn mod_list(&self) -> String {
        let mut mods = self.mods.clone();
        mods.dedup();
        mods.join(", ")
    }
}

/// The name in a line such as `using "WPN_Longsword"`.
fn argument<'a>(text: &'a str, keyword: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let argument = line.trim().strip_prefix(keyword)?.trim();
        let quoted = argument.strip_prefix('"').and_then(|rest| rest.split('"').next());
        Some(quoted.unwrap_or(argument))
    })
}

/// Every entry with more than one definition, the longest chain first.
unsafe fn find_chains(definitions: &[*const Definition], sources: &Sources) -> Vec<Chain> {
    let is_extended = |definition: &&*const Definition| !definition.is_null() && !(***definition).previous.is_null();
    let mut chains: Vec<_> =
        definitions.iter().filter(is_extended).map(|&newest| Chain::ending_with(newest, sources)).collect();
    chains.sort_by_key(|chain| std::cmp::Reverse(chain.length()));
    chains
}

unsafe extern "system" fn collect_file(stats: usize, path: *const GameString, file: usize) -> i32 {
    crate::startup_timing::first("the game reads a stats file");
    let original: CollectFile = std::mem::transmute(COLLECT_FILE.load(Ordering::Acquire));
    let result = original(stats, 0, file);
    let path = path.as_ref().and_then(|path| path.as_str()).unwrap_or("(unknown file)");
    if let Ok(mut sources) = SOURCES.lock() {
        sources.get_or_insert_default().note_file(path, definitions(stats));
    }
    result
}

unsafe extern "system" fn read_definitions(stats: usize) -> bool {
    let original: ReadDefinitions = std::mem::transmute(READ_DEFINITIONS.load(Ordering::Acquire));
    let sources = SOURCES.lock().ok().and_then(|mut sources| sources.take()).unwrap_or_default();
    let mut chains = find_chains(definitions(stats), &sources);
    let longest = chains.first().map_or(0, Chain::length);
    if let Some(chain) = chains.first() {
        add_event(format!("longest stats inheritance: \"{}\", {longest} definitions", chain.entry));
    }
    if longest < DANGEROUS_LENGTH {
        return original(stats);
    }

    chains.retain(|chain| chain.length() >= DANGEROUS_LENGTH);
    for chain in &chains {
        let Chain { entry, .. } = chain;
        add_event(format!("too long for the game: \"{entry}\", {} definitions: {}", chain.length(), chain.mod_list()));
    }
    let stack_size = STACK_FOR_THE_REST + longest * STACK_PER_DEFINITION;
    let mut result = false;
    if !win::run_with_stack(stack_size, &mut || result = original(stats)) {
        add_event(format!("no stack of {stack_size:#x} bytes, reading the stats without it"));
        return original(stats);
    }
    add_event(format!("stats read with a stack of {stack_size:#x} bytes"));
    if SHOW_WARNING.load(Ordering::Relaxed) {
        show_popup(&explanation(&chains));
    }
    result
}

fn add_event(event: String) {
    if let Ok(mut events) = EVENTS.lock() {
        events.push(event);
    }
}

/// The game can load the same stats again, which is no news to the player.
fn show_popup(text: &str) {
    let is_new = LAST_POPUP.lock().is_ok_and(|mut last| std::mem::replace(&mut *last, text.to_owned()) != text);
    if is_new && !cfg!(test) {
        win::show_warning(POPUP_TITLE, text);
    }
}

fn explanation(chains: &[Chain]) -> String {
    let describe =
        |chain: &Chain| format!("Entry: {}\nDefined {} times by: {}\n", chain.entry, chain.length(), chain.mod_list());
    let entries: Vec<_> = chains.iter().take(ENTRIES_IN_POPUP).map(describe).collect();
    let more = match chains.len().saturating_sub(ENTRIES_IN_POPUP) {
        0 => String::new(),
        count => format!("\nEntries not shown: {count}. BinaryBugfix.log lists all of them.\n"),
    };
    format!(
        "The active mods extend the same stats entry more times than the game supports. This normally \
        crashes the game while loading. Binary Bugfix has prevented the crash, and the entry works as \
        intended.\n\n\
        {}{more}\n\
        Other players who use these mods together, for example in multiplayer or from a shared mod list, \
        also need Binary Bugfix or BG3 Stats Fix.",
        entries.join("\n")
    )
}

pub struct Hooks {
    collect_file: Detour,
    read_definitions: Detour,
}

impl Hooks {
    /// Patches nothing, and returns the reason, unless both places are what we read.
    ///
    /// # Safety
    /// As for `Detour::redirect_call`.
    pub unsafe fn install(image: *mut u8, length: usize) -> Result<Self, &'static str> {
        const NOT_FOUND: &str = "the game's code was not found";
        const NOT_PATCHED: &str = "a call could not be redirected";
        let code = std::slice::from_raw_parts(image, length);
        let site = |pattern| only_match(code, pattern).ok_or(NOT_FOUND);
        let read_call = image.add(site(READ_DEFINITIONS_SITE)? + READ_DEFINITIONS_CALL);
        let collect_call = image.add(site(COLLECT_FILE_SITE)? + COLLECT_FILE_CALL);
        let read_target = call_target(read_call).ok_or(NOT_FOUND)?;
        let collect_target = call_target(collect_call).ok_or(NOT_FOUND)?;

        let offset_in_game = |target: usize| target.checked_sub(image as usize).filter(|&offset| offset < length);
        let (Some(read_offset), Some(_)) = (offset_in_game(read_target), offset_in_game(collect_target)) else {
            return Err("another mod has already redirected the call");
        };
        let start = code.get(read_offset..read_offset + USE_LIST_WITHIN).ok_or(NOT_FOUND)?;
        only_match(start, USE_LIST).ok_or(NOT_FOUND)?;

        READ_DEFINITIONS.store(read_target, Ordering::Release);
        COLLECT_FILE.store(collect_target, Ordering::Release);
        let collect_file =
            Detour::redirect_call(collect_call, &PASS_PATH, collect_file as *const () as usize).ok_or(NOT_PATCHED)?;
        let Some(read_definitions) =
            Detour::redirect_call(read_call, &[], read_definitions as ReadDefinitions as usize)
        else {
            collect_file.remove();
            return Err(NOT_PATCHED);
        };
        Ok(Self { collect_file, read_definitions })
    }

    pub fn addresses(&self) -> [usize; 2] {
        [self.collect_file.address(), self.read_definitions.address()]
    }

    pub fn remove(&self) {
        self.read_definitions.remove();
        self.collect_file.remove();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detour::absolute_jump;
    use crate::game_exe::{GameExe, Rva};

    const GAME_STACK: usize = 0x10_0000;
    const GAME_FRAME: usize = 135_952;
    static WOULD_OVERFLOW: AtomicBool = AtomicBool::new(false);
    static DEEPEST: AtomicUsize = AtomicUsize::new(0);

    /// The part of the game's stats that we use, and the definitions that the next file adds.
    struct Stats {
        memory: Vec<u64>,
        list: Vec<*const Definition>,
        in_next_file: Vec<*const str>,
    }

    impl Stats {
        fn new() -> Self {
            Self { memory: vec![0; 0x100], list: Vec::with_capacity(16), in_next_file: Vec::new() }
        }

        /// Adds the definition as the game does: it replaces the one with the same name, and keeps it.
        fn add(&mut self, text: &str) {
            let name = argument(text, "new entry");
            let same_entry = |&&definition: &&*const Definition| unsafe {
                argument(&(*definition).text(), "new entry") == name
            };
            let position = self.list.iter().position(|definition| same_entry(&definition));
            let previous = position.map_or(std::ptr::null(), |position| self.list[position]);
            let text = text.to_owned().leak();
            let definition = Definition {
                text: text.as_ptr(),
                text_length: text.len() as i32,
                _unread: [0; 7],
                previous,
            };
            let definition: *const Definition = Box::leak(Box::new(definition));
            match position {
                Some(position) => self.list[position] = definition,
                None => self.list.push(definition),
            }
        }
    }

    /// Stands in for the game's collecting: `file` is the test's `Stats`.
    unsafe extern "system" fn collect_stand_in(stats: usize, _unused: usize, file: usize) -> i32 {
        let state = &mut **((file + 8) as *const *mut Stats);
        assert_eq!(stats, state.memory.as_ptr() as usize);
        for text in std::mem::take(&mut state.in_next_file) {
            state.add(&*text);
        }
        state.memory[LIST / 8] = state.list.as_ptr() as u64;
        state.memory[LIST_LENGTH / 8] = (state.list.len() as u64) << 32;
        1
    }

    /// Reads as deep as the game does, but notes that the stack is too small instead of crashing.
    unsafe extern "system" fn read_stand_in(stats: usize) -> bool {
        for &definition in definitions(stats) {
            read_definition(definition, 1);
        }
        true
    }

    #[inline(never)]
    unsafe fn read_definition(definition: *const Definition, depth: usize) {
        let mut frame = std::mem::MaybeUninit::<[u8; GAME_FRAME]>::uninit();
        let frame_start = std::hint::black_box(frame.as_mut_ptr()) as usize;
        DEEPEST.fetch_max(depth, Ordering::Relaxed);
        let Definition { previous, .. } = *definition;
        let text = (*definition).text();
        if previous.is_null() || argument(&text, "using") != argument(&text, "new entry") {
            return;
        }
        let (mut low, mut high) = (0, 0);
        win::GetCurrentThreadStackLimits(&mut low, &mut high);
        if frame_start < low + 2 * GAME_FRAME {
            WOULD_OVERFLOW.store(true, Ordering::Relaxed);
            return;
        }
        read_definition(previous, depth + 1);
        std::hint::black_box(&mut frame);
    }

    fn bytes(text: &str) -> Vec<u8> {
        text.split_whitespace().map(|byte| u8::from_str_radix(byte, 16).unwrap_or(0)).collect()
    }

    fn aim(code: &mut [u8], call: usize, target: usize) {
        let distance = target as i32 - (call + 5) as i32;
        code[call + 1..call + 5].copy_from_slice(&distance.to_le_bytes());
    }

    struct StandIn {
        code: Vec<u8>,
        load_file: usize,
        finish: usize,
        read_call: usize,
    }

    /// `load_file(stats, path, file)` and `finish(stats)`, around the two places that we patch.
    fn stand_in() -> StandIn {
        let mut code = bytes("C3"); // a function that does nothing
        let nothing = 0;

        let collect = code.len();
        code.extend(absolute_jump(collect_stand_in as *const () as usize));
        let read = code.len();
        let use_list = bytes(USE_LIST);
        code.extend([0xEB, use_list.len() as u8]); // jump over it
        code.extend(use_list);
        code.extend(absolute_jump(read_stand_in as *const () as usize));
        code.resize(read + USE_LIST_WITHIN, 0xCC);

        let load_file = code.len();
        code.extend(bytes("55 56 57 48 83 EC 30 48 8B F9 48 8B F2 49 8D 68 50")); // rbp = file + 50h
        let site = code.len();
        code.extend(bytes(COLLECT_FILE_SITE));
        code.extend(bytes("00 00 00 00 48 83 C4 30 5F 5E 5D C3"));
        aim(&mut code, site + 13, nothing);
        aim(&mut code, site + COLLECT_FILE_CALL, collect);

        let finish = code.len();
        code.extend(bytes("55 57 48 83 EC 28 48 8B F9 48 8D AC 24 28 FF FF FF")); // rbp = rsp - 0D8h
        let site = code.len();
        code.extend(bytes(READ_DEFINITIONS_SITE));
        code.extend(bytes("48 83 C4 28 5F 5D C3"));
        let read_call = site + READ_DEFINITIONS_CALL;
        aim(&mut code, read_call, read);
        aim(&mut code, site + 11, nothing);
        StandIn { code, load_file, finish, read_call }
    }

    /// Loads the files and reads the stats. Returns how deep it went and whether the stack was too small.
    unsafe fn load(image: *const u8, stand_in: &StandIn, files: &[(&str, &[&str])]) -> (usize, bool) {
        let load_file: unsafe extern "system" fn(*const u64, *const GameString, *const usize) =
            std::mem::transmute(image.add(stand_in.load_file));
        let finish: unsafe extern "system" fn(*const u64) -> bool = std::mem::transmute(image.add(stand_in.finish));
        let mut stats = Stats::new();
        for (path, texts) in files {
            stats.in_next_file = texts.iter().map(|&text| text as *const str).collect();
            let memory = stats.memory.as_ptr();
            let file = [1, &raw mut stats as usize]; // starts with whether it is open
            load_file(memory, &GameString::new(path), file.as_ptr());
        }
        WOULD_OVERFLOW.store(false, Ordering::Relaxed);
        DEEPEST.store(0, Ordering::Relaxed);
        assert!(finish(stats.memory.as_ptr()));
        (DEEPEST.load(Ordering::Relaxed), WOULD_OVERFLOW.load(Ordering::Relaxed))
    }

    fn events() -> Vec<String> {
        std::mem::take(&mut *EVENTS.lock().unwrap())
    }

    const FIRST: &str = "new entry \"Sword\"\ntype \"Weapon\"\n";
    const EXTENDS: &str = "new entry \"Sword\"\ntype \"Weapon\"\nusing \"Sword\"\ndata \"Damage\" \"1d8\"\n";
    const EXTENDS_OTHER: &str = "new entry \"Axe\"\nusing \"Sword\"\n";

    /// The game's own mod, then `extending` mods named `Mod 1` and on.
    fn load_extended(image: *const u8, stand_in: &StandIn, extending: usize) -> (usize, bool) {
        let paths: Vec<_> =
            (1..=extending).map(|number| format!("Public/Mod {number}/Stats/Generated/Data/Weapon.txt")).collect();
        let mut files: Vec<(&str, &[&str])> =
            vec![("Public/Shared/Stats/Generated/Data/Weapon.txt", &[FIRST, EXTENDS_OTHER])];
        files.extend(paths.iter().map(|path| (path.as_str(), &[EXTENDS] as &[&str])));
        unsafe { load(image, stand_in, &files) }
    }

    fn many_mods_can_extend_the_same_entry() {
        let stand_in = stand_in();
        let image = win::executable_copy(&stand_in.code).unwrap();
        assert!(load_extended(image, &stand_in, 7).1, "the game's own way");

        let hooks = unsafe { Hooks::install(image, stand_in.code.len()) }.unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(load_extended(image, &stand_in, 5), (6, false));
        assert_eq!(events(), ["longest stats inheritance: \"Sword\", 6 definitions"]);

        let last_popup = || LAST_POPUP.lock().unwrap().clone();
        SHOW_WARNING.store(false, Ordering::Relaxed);
        assert_eq!(load_extended(image, &stand_in, 6), (7, false));
        assert_eq!((last_popup().as_str(), events().len()), ("", 3), "the log without the message");

        SHOW_WARNING.store(true, Ordering::Relaxed);
        assert_eq!(load_extended(image, &stand_in, 6), (7, false));
        assert!(last_popup().contains("Entry: Sword\n"));
        let mods = "Shared, Mod 1, Mod 2, Mod 3, Mod 4, Mod 5, Mod 6";
        assert_eq!(
            events(),
            [
                "longest stats inheritance: \"Sword\", 7 definitions".to_owned(),
                format!("too long for the game: \"Sword\", 7 definitions: {mods}"),
                "stats read with a stack of 0x318000 bytes".to_owned(),
            ]
        );
        assert_eq!(load_extended(image, &stand_in, 299), (300, false));
        events();

        hooks.remove();
        assert_eq!(unsafe { std::slice::from_raw_parts(image, stand_in.code.len()) }, stand_in.code);
    }

    // One test, because the hooks are process wide. The thread has as much stack as the game's.
    #[test]
    fn many_mods_can_extend_the_same_entry_with_the_stack_of_the_game() {
        let thread = std::thread::Builder::new().stack_size(GAME_STACK);
        thread.spawn(many_mods_can_extend_the_same_entry).unwrap().join().unwrap();
    }

    #[test]
    fn a_call_that_another_mod_redirected_is_left_alone() {
        let mut stand_in = stand_in();
        let outside = stand_in.code.len() + 0x100;
        aim(&mut stand_in.code, stand_in.read_call, outside);
        let image = win::executable_copy(&stand_in.code).unwrap();
        let error = unsafe { Hooks::install(image, stand_in.code.len()) }.err();
        assert_eq!(error, Some("another mod has already redirected the call"));
        assert_eq!(unsafe { std::slice::from_raw_parts(image, stand_in.code.len()) }, stand_in.code);
    }

    #[test]
    fn only_definitions_that_use_their_own_name_are_read_inside_one_another() {
        let lengths = |texts: &[&str]| {
            let mut stats = Stats::new();
            texts.iter().for_each(|text| stats.add(text));
            let chains = unsafe { find_chains(&stats.list, &Sources::default()) };
            chains.iter().map(|chain| (chain.entry.clone(), chain.length())).collect::<Vec<_>>()
        };
        let sword = |length| vec![("Sword".to_owned(), length)];
        assert_eq!(lengths(&[FIRST, EXTENDS_OTHER]), []);
        assert_eq!(lengths(&[FIRST, EXTENDS, EXTENDS]), sword(3));
        assert_eq!(lengths(&[FIRST, EXTENDS, FIRST]), sword(1));
        assert_eq!(lengths(&[FIRST, EXTENDS, FIRST, EXTENDS]), sword(2));
        assert_eq!(lengths(&[FIRST, EXTENDS, "new entry \"Sword\"\nusing \"Axe\"\n"]), sword(1));
        assert_eq!(lengths(&[EXTENDS, EXTENDS]), sword(2));
    }

    #[test]
    fn the_name_is_the_text_in_quotes() {
        assert_eq!(argument("new entry \"A B\"\nusing \"C\"", "using"), Some("C"));
        assert_eq!(argument("new entry \"A B\"\r\n  using   \"C\" // why", "using"), Some("C"));
        assert_eq!(argument("new entry A", "new entry"), Some("A"));
        assert_eq!(argument("new entry \"A\"\ndata \"using\" \"C\"", "using"), None);
    }

    #[test]
    fn the_popup_names_entries_and_mods() {
        let chain = |entry: &str| Chain {
            entry: entry.to_owned(),
            mods: ["Shared", "A", "A", "B"].map(str::to_owned).to_vec(),
        };
        let text = explanation(&[chain("Sword")]);
        assert!(text.contains("\n\nEntry: Sword\nDefined 4 times by: Shared, A, B\n\nOther players"), "{text}");
        let text = explanation(&["1", "2", "3", "4", "5"].map(chain));
        assert!(text.contains("Entry: 3\n") && !text.contains("Entry: 4\n"), "{text}");
        assert!(text.contains("\n\nEntries not shown: 2. "), "{text}");
    }

    #[test]
    #[ignore = "needs the installed game; run with BG3_EXE set"]
    fn the_calls_in_the_game_exe_are_the_ones_we_read() {
        let game = GameExe::open();
        let mut image = game.image();
        let original = image.clone();
        let base = image.as_mut_ptr() as usize;
        let hooks =
            unsafe { Hooks::install(image.as_mut_ptr(), image.len()) }.unwrap_or_else(|error| panic!("{error}"));
        let rva = |rva| game.rva(rva) as usize;
        let calls = [Rva { dx11: 0xeda224, vulkan: 0xedb294 }, Rva { dx11: 0xedaa11, vulkan: 0xedba81 }].map(rva);
        assert_eq!(hooks.addresses().map(|address| address - base), calls);
        let read = READ_DEFINITIONS.load(Ordering::Relaxed) - base;
        let collect = COLLECT_FILE.load(Ordering::Relaxed) - base;
        assert_eq!(read, rva(Rva { dx11: 0xedd840, vulkan: 0xede8b0 }));
        assert_eq!(collect, rva(Rva { dx11: 0xedd1e0, vulkan: 0xede250 }));
        hooks.remove();
        assert!(image == original);
    }
}
