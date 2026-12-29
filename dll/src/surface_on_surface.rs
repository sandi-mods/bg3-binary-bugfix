//! A surface made under a character acts at once, even if they were already standing in another one.
//!
//! The game marks the character's record for a surface that was made under them. Before it uses the mark,
//! it notices that the surface is not the one they were last in, and clears the record as if they had
//! walked there. They then had to move before the new surface did anything. Now a marked record is kept.

use crate::detour::{absolute_jump, only_match, Detour};
use crate::win;

/// `esv::StatusInSurface`: leaves the record alone if the surface is the same, or else clears it. The
/// record is at [rsi+rbx*4].
const SITE: &str = "66 44 3B F0 74 30 F2 41 0F 10 45 00 33 C9 41 8B 45 08 F2 0F 11 44 9E 14 89 44 9E 1C \
    C6 04 9E 00 48 89 4C 9E 08 66 89 4C 9E 11 88 4C 9E 13 88 4C 9E 10 89 4C 9E 04 0F B6 44 9E 13 32 C9";
const CLEAR: usize = 6;
const CLEAR_LENGTH: usize = 0x30;

/// `test byte [rsi+rbx*4],1`: whether the surface was made under the character.
const TEST_MADE_UNDER: [u8; 4] = [0xF6, 0x04, 0x9E, 0x01];
/// `mov byte [r11],1`, with the address of `HAS_KEPT` in r11. The code after it does not read r11.
const NOTE_KEPT: [u8; 4] = [0x41, 0xC6, 0x03, 0x01];

/// For the log.
pub static HAS_KEPT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub struct Fix {
    detour: Detour,
}

impl Fix {
    /// None, with nothing patched, unless the code is what we read.
    ///
    /// # Safety
    /// As for `Detour::replace_at`.
    pub unsafe fn install(image: *mut u8, length: usize) -> Option<Self> {
        let clear = image.add(only_match(std::slice::from_raw_parts(image, length), SITE)? + CLEAR);
        Some(Self { detour: replace(clear)? })
    }

    pub fn address(&self) -> usize {
        self.detour.address()
    }

    pub fn remove(&self) {
        self.detour.remove();
    }
}

unsafe fn replace(clear: *mut u8) -> Option<Detour> {
    let original = std::slice::from_raw_parts(clear, CLEAR_LENGTH);
    let code = win::executable_copy(&clear_unless_made_under(original, clear as usize + CLEAR_LENGTH))?;
    Detour::replace_at(clear, CLEAR_LENGTH, code as usize)
}

fn clear_unless_made_under(clear: &[u8], next: usize) -> Vec<u8> {
    let mut clear_and_go_on = clear.to_vec();
    clear_and_go_on.extend(absolute_jump(next));

    let mut code = TEST_MADE_UNDER.to_vec();
    code.extend([0x75, clear_and_go_on.len() as u8]); // jnz keep
    code.extend(clear_and_go_on);
    code.extend([0x49, 0xBB]); // keep: mov r11,HAS_KEPT
    code.extend((HAS_KEPT.as_ptr() as u64).to_le_bytes());
    code.extend(NOTE_KEPT);
    code.extend(absolute_jump(next));
    code
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_exe::{GameExe, Rva};

    const MADE_UNDER: u8 = 1;
    const ENTERED: u8 = 2;
    const HAS_FULLY_ENTERED: usize = 0x12;
    const RECORD: usize = 0x24;

    /// The game's own code that clears the second record, called with the records and a position.
    unsafe fn clear_code() -> (*mut u8, *mut u8) {
        // push rsi; push rbx; push r13; mov rsi,rcx; mov r13,rdx; mov ebx,9
        let mut code = vec![0x56, 0x53, 0x41, 0x55, 0x48, 0x8B, 0xF1, 0x4C, 0x8B, 0xEA, 0xBB, 9, 0, 0, 0];
        let start = code.len();
        let clear = SITE.split_whitespace().skip(CLEAR).take(CLEAR_LENGTH);
        code.extend(clear.map(|byte| u8::from_str_radix(byte, 16).unwrap()));
        code.extend([0x41, 0x5D, 0x5B, 0x5E, 0xC3]); // pop r13; pop rbx; pop rsi; ret
        let function = win::executable_copy(&code).unwrap();
        (function, function.add(start))
    }

    #[test]
    fn only_a_surface_made_under_a_character_keeps_its_record() {
        unsafe {
            let (function, clear) = clear_code();
            let run: unsafe extern "system" fn(*mut u8, *const f32) = std::mem::transmute(function);
            let after = |marks: u8| {
                let mut records = [0xAAu8; 2 * RECORD];
                records[RECORD] = marks;
                records[RECORD + HAS_FULLY_ENTERED] = 1;
                run(records.as_mut_ptr(), [1.0f32, 2.0, 3.0].as_ptr());
                assert_eq!(records[..RECORD], [0xAA; RECORD], "the record of the other layer");
                (records[RECORD], records[RECORD + HAS_FULLY_ENTERED])
            };
            assert_eq!(after(MADE_UNDER | ENTERED), (0, 0), "the game: made under the character");

            replace(clear).unwrap();
            assert_eq!(after(MADE_UNDER | ENTERED), (MADE_UNDER | ENTERED, 1), "made under the character");
            assert!(HAS_KEPT.load(std::sync::atomic::Ordering::Relaxed));
            assert_eq!(after(ENTERED), (0, 0), "walked into");
            assert_eq!(after(0), (0, 0), "no marks");
        }
    }

    #[test]
    #[ignore = "needs the installed game; run with BG3_EXE set"]
    fn the_code_in_the_game_exe_is_the_code_we_read() {
        let game = GameExe::open();
        let clear = Rva { dx11: 0x37178a4, vulkan: 0x37177d4 };
        assert_eq!(game.only_match(SITE) + CLEAR, game.offset(clear));
    }
}
