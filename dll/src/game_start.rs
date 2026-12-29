//! Makes the game wait, as it starts, until the fixes are in place.
//!
//! The game's exe calls `_initterm_e` and then `_initterm` of the C runtime, before any of its other code.
//! Native Mod Loader loads the DLLs just before the first and calls their `Init`. We do not wait there:
//! the game sets up a lock in the first, which every new thread takes, and a thread started before then
//! fails. We wait at the second instead, which runs the constructors of the game's C++ code.

use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

use crate::{startup_timing, win};

const RUN_CONSTRUCTORS: &str = "_initterm";
/// Then the game starts without the fixes that are still missing, rather than never.
pub const LONGEST_WAIT: Duration = Duration::from_secs(20);

type Constructors = *const usize;
type RunConstructors = unsafe extern "C" fn(Constructors, Constructors);

static FIXES_ARE_IN_PLACE: Mutex<bool> = Mutex::new(false);
static FIXES_CAME_INTO_PLACE: Condvar = Condvar::new();
static WARN_OF_MISSING_FIXES: OnceLock<fn()> = OnceLock::new();
static RUN_CONSTRUCTORS_OF_THE_RUNTIME: OnceLock<RunConstructors> = OnceLock::new();

/// Makes the game wait for `fixes_are_in_place`. False if it cannot. If that takes too long, the game calls
/// `warn_of_missing_fixes` and then starts.
///
/// # Safety
/// `game_exe` must be the base address of a loaded exe that has not started its constructors.
pub unsafe fn wait_for_the_fixes(game_exe: usize, warn_of_missing_fixes: fn()) -> bool {
    let _ = WARN_OF_MISSING_FIXES.set(warn_of_missing_fixes);
    let Some(slot) = import_slot(game_exe, RUN_CONSTRUCTORS) else { return false };
    let Some(original) = win::read::<usize>(slot).filter(|&function| function != 0) else { return false };
    let original = std::mem::transmute::<usize, RunConstructors>(original);
    if RUN_CONSTRUCTORS_OF_THE_RUNTIME.set(original).is_err() {
        return false;
    }
    let replacement: RunConstructors = run_constructors_after_the_fixes;
    win::write_code(slot as *mut u8, &(replacement as usize).to_le_bytes())
}

pub fn fixes_are_in_place() {
    if let Ok(mut in_place) = FIXES_ARE_IN_PLACE.lock() {
        *in_place = true;
    }
    FIXES_CAME_INTO_PLACE.notify_all();
}

pub fn game_waits() -> bool {
    RUN_CONSTRUCTORS_OF_THE_RUNTIME.get().is_some()
}

unsafe extern "C" fn run_constructors_after_the_fixes(first: Constructors, end: Constructors) {
    startup_timing::first("the game is ready to start");
    if !wait(LONGEST_WAIT) {
        if let Some(warn) = WARN_OF_MISSING_FIXES.get() {
            warn();
        }
    }
    startup_timing::first("the game starts");
    if let Some(run_constructors) = RUN_CONSTRUCTORS_OF_THE_RUNTIME.get() {
        run_constructors(first, end);
    }
}

/// False if the fixes are not in place after that time.
fn wait(longest: Duration) -> bool {
    let Ok(in_place) = FIXES_ARE_IN_PLACE.lock() else { return false };
    let waited = FIXES_CAME_INTO_PLACE.wait_timeout_while(in_place, longest, |in_place| !*in_place);
    waited.is_ok_and(|(in_place, _)| *in_place)
}

/// The address where a loaded exe keeps the address of a function that it imports by name.
fn import_slot(base: usize, function: &str) -> Option<usize> {
    const IMPORT_DIRECTORY: usize = 24 + 112 + 8;
    const DESCRIPTOR_SIZE: usize = 20;
    const BY_NUMBER: u64 = 1 << 63;
    let rva_at = |address: usize| win::read::<u32>(address).map(|rva| rva as usize);

    let pe_header = base + rva_at(base + 0x3c)?;
    let mut descriptor = base + rva_at(pe_header + IMPORT_DIRECTORY)?;
    loop {
        let (names, slots) = (rva_at(descriptor)?, rva_at(descriptor + 16)?);
        if names == 0 || slots == 0 {
            return None;
        }
        for offset in (0..).step_by(8) {
            let name = win::read::<u64>(base + names + offset)?;
            if name == 0 {
                break;
            }
            let text = base + name as u32 as usize + 2;
            if name & BY_NUMBER == 0 && is_text_at(text, function) {
                return Some(base + slots + offset);
            }
        }
        descriptor += DESCRIPTOR_SIZE;
    }
}

fn is_text_at(address: usize, text: &str) -> bool {
    win::read_bytes(address, text.len() + 1).is_some_and(|bytes| bytes.strip_suffix(&[0]) == Some(text.as_bytes()))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    static CONSTRUCTED: AtomicBool = AtomicBool::new(false);

    unsafe extern "C" fn construct(_first: Constructors, _end: Constructors) {
        CONSTRUCTED.store(true, Ordering::SeqCst);
    }

    #[test]
    fn the_game_cannot_start_before_the_fixes_are_in_place() {
        let _ = RUN_CONSTRUCTORS_OF_THE_RUNTIME.set(construct);
        let game = std::thread::spawn(|| unsafe { run_constructors_after_the_fixes(std::ptr::null(), std::ptr::null()) });
        std::thread::sleep(Duration::from_millis(200));
        assert!(!CONSTRUCTED.load(Ordering::SeqCst));
        assert!(!wait(Duration::from_millis(1)));

        fixes_are_in_place();
        assert!(wait(Duration::from_millis(1)));
        game.join().unwrap();
        assert!(CONSTRUCTED.load(Ordering::SeqCst));
    }

    #[test]
    fn the_address_of_an_imported_function_is_found() {
        let this_exe = unsafe { win::GetModuleHandleW(std::ptr::null()) } as usize;
        let slot = import_slot(this_exe, "GetModuleHandleW").unwrap();
        assert_eq!(win::read::<usize>(slot), win::find_function("kernel32.dll", c"GetModuleHandleW"));
        assert_eq!(import_slot(this_exe, "GetModuleHandle"), None);
    }
}
