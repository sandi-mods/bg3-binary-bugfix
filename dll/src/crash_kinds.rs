//! Ways to crash on purpose, to test the reports. Only in tests and `dev-tools` builds.
#![cfg_attr(not(feature = "dev-tools"), allow(dead_code))]

use crate::win;

/// An address that is never readable.
const NOWHERE: usize = 0x10;

pub fn read_from_nowhere() {
    unsafe { std::hint::black_box(NOWHERE as *const u64).read_volatile() };
}

pub fn fill_the_stack() {
    fill_from(0);
}

fn fill_from(depth: usize) -> usize {
    let used = std::hint::black_box([depth; 100]);
    if depth == usize::MAX {
        return 0;
    }
    fill_from(depth + 1) + used[depth % 100]
}

/// Crashes in the game's code, called by ours.
pub fn call_game_with_bad_address(game_image: &[u8]) {
    let Some(function) = reading_function(game_image) else { return };
    let function: unsafe extern "system" fn(usize) -> usize = unsafe { std::mem::transmute(function) };
    std::hint::black_box(unsafe { function(NOWHERE) });
}

/// Crashes in the game's code, on a thread without ours.
pub fn start_game_code_with_bad_address(game_image: &[u8]) {
    let Some(function) = reading_function(game_image) else { return };
    unsafe { win::CreateThread(std::ptr::null(), 0, function, NOWHERE, 0, std::ptr::null_mut()) };
}

/// A function that only returns the value at the address it is given.
fn reading_function(game_image: &[u8]) -> Option<usize> {
    const MOV_RAX_FROM_RCX_RET_INT3: [u8; 6] = [0x48, 0x8B, 0x01, 0xC3, 0xCC, 0xCC];
    let position = game_image.windows(6).position(|bytes| bytes == MOV_RAX_FROM_RCX_RET_INT3)?;
    Some(game_image.as_ptr() as usize + position)
}
