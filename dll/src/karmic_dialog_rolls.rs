//! Karmic Dice help the player in every dialog.
//!
//! After bad luck, Karmic Dice force the result that the roll is meant to have. A roll is told whether that is
//! success. For skill and ability checks it is, unless the character rolls against themself, which some
//! dialogs have them do. Karmic Dice then forced failures. Now success is always meant in a dialog.
//!
//! Other checks against oneself are left alone. Counterspell is one, and is meant to fail for the enemy whose
//! spell is countered.

use crate::detour::{absolute_jump, only_match, Detour};
use crate::win;
use std::sync::atomic::AtomicBool;

/// The roll against a DC: loads whether success is meant into r14, saves r15, and passes r14 on in r8.
/// The roll stream, which keeps the luck of one player in dialogs, for example, is in rbx.
const SITE: &str = "44 0F B6 B4 24 28 01 00 00 4C 89 BC 24 B0 00 00 00 45 0F B6 C6 44 8B BC 24 20 01 00 00 41 8B D7";
const LOAD_LENGTH: usize = 17;
const REPLACED_LENGTH: usize = 21;

/// `cmp byte [rbx+0x50],1`: whether it is a dialog's stream.
const TEST_DIALOG: [u8; 4] = [0x80, 0x7B, 0x50, 0x01];
/// `test r14b,r14b`
const TEST_SUCCESS_MEANT: [u8; 3] = [0x45, 0x84, 0xF6];
/// `mov r14b,1`
const MEAN_SUCCESS: [u8; 3] = [0x41, 0xB6, 0x01];
/// `mov byte [r11],1`, with the address of `HAS_CHANGED` in r11. The code after it does not read r11.
const NOTE_CHANGED: [u8; 4] = [0x41, 0xC6, 0x03, 0x01];

/// For the log.
pub static HAS_CHANGED: AtomicBool = AtomicBool::new(false);

pub struct Fix {
    detour: Detour,
}

impl Fix {
    /// None, with nothing patched, unless the code is what we read.
    ///
    /// # Safety
    /// As for `Detour::replace_at`.
    pub unsafe fn install(image: *mut u8, length: usize) -> Option<Self> {
        let load = image.add(only_match(std::slice::from_raw_parts(image, length), SITE)?);
        Some(Self { detour: replace(load)? })
    }

    pub fn address(&self) -> usize {
        self.detour.address()
    }

    pub fn remove(&self) {
        self.detour.remove();
    }
}

unsafe fn replace(load: *mut u8) -> Option<Detour> {
    let original = std::slice::from_raw_parts(load, REPLACED_LENGTH);
    let code = win::executable_copy(&mean_success_in_dialogs(original, load as usize + REPLACED_LENGTH))?;
    Detour::replace_at(load, REPLACED_LENGTH, code as usize)
}

fn mean_success_in_dialogs(original: &[u8], next: usize) -> Vec<u8> {
    let (load, pass_on) = original.split_at(LOAD_LENGTH);

    let mut change = MEAN_SUCCESS.to_vec();
    change.extend([0x49, 0xBB]); // mov r11,HAS_CHANGED
    change.extend((HAS_CHANGED.as_ptr() as u64).to_le_bytes());
    change.extend(NOTE_CHANGED);

    let mut change_unless_meant = TEST_SUCCESS_MEANT.to_vec();
    change_unless_meant.extend([0x75, change.len() as u8]); // jnz
    change_unless_meant.extend(change);

    let mut code = load.to_vec();
    code.extend(TEST_DIALOG);
    code.extend([0x75, change_unless_meant.len() as u8]); // jne
    code.extend(change_unless_meant);
    code.extend(pass_on);
    code.extend(absolute_jump(next));
    code
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_exe::{GameExe, Rva};
    use std::sync::atomic::Ordering;

    const STREAM_TYPE: usize = 0x50;
    const DIALOG: u8 = 1;
    const PLAYER_SPELL: u8 = 2;
    const NPC_SPELL: u8 = 3;

    /// The game's own code that loads whether success is meant, called with a stream and the caller's answer.
    /// Gives r8 in the low byte and r14 in the next.
    unsafe fn load_code() -> (unsafe extern "system" fn(*const u8, u8) -> u32, *mut u8) {
        let mut code = vec![0x53, 0x41, 0x56, 0x41, 0x57]; // push rbx; push r14; push r15
        code.extend([0x48, 0x81, 0xEC, 0, 2, 0, 0]); // sub rsp,0x200
        code.extend([0x48, 0x8B, 0xD9]); // mov rbx,rcx
        code.extend([0x88, 0x94, 0x24, 0x28, 1, 0, 0]); // mov [rsp+0x128],dl
        let start = code.len();
        let load = SITE.split_whitespace().take(REPLACED_LENGTH);
        code.extend(load.map(|byte| u8::from_str_radix(byte, 16).unwrap()));
        code.extend([0x41, 0x8B, 0xC6, 0xC1, 0xE0, 8, 0x44, 0x09, 0xC0]); // mov eax,r14d; shl eax,8; or eax,r8d
        code.extend([0x48, 0x81, 0xC4, 0, 2, 0, 0]); // add rsp,0x200
        code.extend([0x41, 0x5F, 0x41, 0x5E, 0x5B, 0xC3]); // pop r15; pop r14; pop rbx; ret
        let function = win::executable_copy(&code).unwrap();
        (std::mem::transmute(function), function.add(start))
    }

    #[test]
    fn success_is_always_meant_in_a_dialog() {
        const MEANT: u32 = 0x101;
        const NOT_MEANT: u32 = 0;
        unsafe {
            let (load, start) = load_code();
            let is_meant = |stream_type: u8, says_caller: bool| {
                let mut stream = [0u8; 0x78];
                stream[STREAM_TYPE] = stream_type;
                load(stream.as_ptr(), says_caller.into())
            };
            assert_eq!(is_meant(DIALOG, false), NOT_MEANT, "the game: a roll against oneself in a dialog");

            replace(start).unwrap();
            assert_eq!(is_meant(DIALOG, true), MEANT);
            assert!(!HAS_CHANGED.load(Ordering::Relaxed));
            assert_eq!(is_meant(DIALOG, false), MEANT, "a roll against oneself in a dialog");
            assert!(HAS_CHANGED.load(Ordering::Relaxed));
            for spell in [PLAYER_SPELL, NPC_SPELL] {
                assert_eq!(is_meant(spell, false), NOT_MEANT, "Counterspell");
                assert_eq!(is_meant(spell, true), MEANT);
            }
        }
    }

    #[test]
    #[ignore = "needs the installed game; run with BG3_EXE set"]
    fn the_code_in_the_game_exe_is_the_code_we_read() {
        let game = GameExe::open();
        let load = Rva { dx11: 0x105b925, vulkan: 0x105c995 };
        assert_eq!(game.only_match(SITE), game.offset(load));
    }
}
