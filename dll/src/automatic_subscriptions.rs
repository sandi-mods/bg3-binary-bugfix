//! The game no longer subscribes to installed mods on mod.io.
//!
//! It compares the installed mods with the subscriptions, and lists each installed mod that has a mod.io ID
//! and is not subscribed to. It then subscribes to the mods in the list. It downloads subscribed mods that
//! are not installed, so a mod came back after its file was deleted. Now nothing is added to the list.

use crate::detour::{only_match, Detour};

/// `ecl::mod::SubscriptionSyncSystem::ProcessMissingSubscriptions`: gets the mod.io ID of an installed mod,
/// and skips the mod if it has none. The first is for when the subscriptions change.
const WHEN_SUBSCRIPTIONS_CHANGE: &str =
    "49 8B 86 68 01 00 00 4A 8B B4 20 E0 00 00 00 48 85 F6 74 70 4D 63 4D 6C 49 8B 55 60";
/// The same, for when the installed mods are checked again.
const WHEN_CHECKED_AGAIN: &str =
    "48 8B 86 68 01 00 00 4D 8B B4 04 E0 00 00 00 4D 85 F6 74 70 4D 63 4D 6C 49 8B 55 60";
/// `je` past the code that adds the mod to the list.
const SKIP: usize = 18;
const ALWAYS_JUMP: u8 = 0xEB;

pub struct Fix {
    skips: [Detour; 2],
}

impl Fix {
    /// None, with nothing patched, unless both places are what we read.
    ///
    /// # Safety
    /// `image..image+length` must be readable.
    pub unsafe fn install(image: *mut u8, length: usize) -> Option<Self> {
        let code = std::slice::from_raw_parts(image, length);
        let first = image.add(only_match(code, WHEN_SUBSCRIPTIONS_CHANGE)? + SKIP);
        let second = image.add(only_match(code, WHEN_CHECKED_AGAIN)? + SKIP);
        let first = always_skip(first)?;
        let Some(second) = always_skip(second) else {
            first.remove();
            return None;
        };
        Some(Self { skips: [first, second] })
    }

    pub fn addresses(&self) -> [usize; 2] {
        [self.skips[0].address(), self.skips[1].address()]
    }

    pub fn remove(&self) {
        for skip in &self.skips {
            skip.remove();
        }
    }
}

unsafe fn always_skip(jump: *mut u8) -> Option<Detour> {
    Detour::overwrite(jump, &[ALWAYS_JUMP])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_exe::{GameExe, Rva};
    use crate::win;

    /// The game's own test and jump, in a function that says whether a mod with this ID would be listed.
    unsafe fn listing_code() -> (unsafe extern "system" fn(u64) -> u32, *mut u8) {
        const TEST_AND_JUMP: std::ops::Range<usize> = 15..20;
        let mut code = vec![0x56, 0x48, 0x8B, 0xF1]; // push rsi; mov rsi,rcx
        let site = WHEN_SUBSCRIPTIONS_CHANGE.split_whitespace().take(TEST_AND_JUMP.end).skip(TEST_AND_JUMP.start);
        code.extend(site.map(|byte| u8::from_str_radix(byte, 16).unwrap()));
        let jump = code.len() - 2;
        let mut lists_it = vec![0xB8, 1, 0, 0, 0, 0x5E, 0xC3]; // mov eax,1; pop rsi; ret
        lists_it.resize(code[jump + 1] as usize, 0xCC);
        code.extend(lists_it);
        code.extend([0x33, 0xC0, 0x5E, 0xC3]); // xor eax,eax; pop rsi; ret
        let function = win::executable_copy(&code).unwrap();
        (std::mem::transmute(function), function.add(jump))
    }

    #[test]
    fn an_installed_mod_is_not_listed_for_subscribing() {
        const MOD_IO_ID: u64 = 4_321_000;
        unsafe {
            let (would_list, jump) = listing_code();
            assert_eq!((would_list(MOD_IO_ID), would_list(0)), (1, 0), "the game");

            let fix = always_skip(jump).unwrap();
            assert_eq!((would_list(MOD_IO_ID), would_list(0)), (0, 0), "with the fix");

            fix.remove();
            assert_eq!(would_list(MOD_IO_ID), 1, "after removal");
        }
    }

    #[test]
    #[ignore = "needs the installed game; run with BG3_EXE set"]
    fn the_code_in_the_game_exe_is_the_code_we_read() {
        let game = GameExe::open();
        for (site, jump) in [
            (WHEN_SUBSCRIPTIONS_CHANGE, Rva { dx11: 0x1b0c446, vulkan: 0x1b0d826 }),
            (WHEN_CHECKED_AGAIN, Rva { dx11: 0x1b0c8e9, vulkan: 0x1b0dcc9 }),
        ] {
            assert_eq!(game.only_match(site) + SKIP, game.offset(jump));
        }
    }
}
