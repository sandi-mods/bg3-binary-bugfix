//! Tooltips say when a spell recharges, also in character creation and level up.
//!
//! A class can grant a spell with a cooldown of its own. If it does not, the spell's cooldown applies.
//! The spellbook does this, but the tooltips of these screens only look at what the class grants.

use crate::detour::{call_target, only_match, Detour};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Where the tooltip of a spell to choose is constructed: `lea rcx,[rsp+90h]; mov [rsp+40h],rcx`
/// (the data of the spell), `mov [rsp+38h],r15` (its prototype), and so on, up to the call.
const CHOICE_SITE: &str = "48 8D 8C 24 90 00 00 00 48 89 4C 24 40 4C 89 7C 24 38 4C 89 64 24 30 4C 89 6C 24 28 \
    48 8B 8C 24 80 00 00 00 48 89 4C 24 20 4C 8B 4C 24 70 4C 8B C6 49 8B D6 48 8B C8 E8 ?? ?? ?? ??";
const CHOICE_CALL: usize = 55;

/// The same for a spell that comes with the class: `lea rcx,[rbp-70h]; mov [rsp+40h],rcx`,
/// `mov [rsp+38h],r14`, and so on.
const FEATURE_SITE: &str = "48 8D 4D 90 48 89 4C 24 40 4C 89 74 24 38 4C 89 7C 24 30 4C 89 64 24 28 4C 89 6C 24 20 \
    4C 8B 4C 24 70 4C 8B C6 48 8B D3 48 8B C8 E8 ?? ?? ?? ??";
const FEATURE_CALL: usize = 43;

/// Offsets of the kind of cooldown, 0 for none, in the data of a spell and in its prototype.
const DATA_COOLDOWN: usize = 0x50;
const PROTOTYPE_COOLDOWN: usize = 0x55;
const NO_COOLDOWN: u8 = 0;

/// The constructor of the UI's `VMCharacterAction`. Only the arguments with a name are used here.
type Construct = unsafe extern "system" fn(
    usize, usize, usize, usize, usize, usize, usize,
    prototype: *const u8, data: *mut u8,
    usize, usize, usize, usize, usize,
) -> usize;

static ORIGINAL_CONSTRUCT: AtomicUsize = AtomicUsize::new(0);
pub static HAS_FILLED_IN: AtomicBool = AtomicBool::new(false);

#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn construct_with_cooldown(
    a1: usize, a2: usize, a3: usize, a4: usize, a5: usize, a6: usize, a7: usize,
    prototype: *const u8, data: *mut u8,
    a10: usize, a11: usize, a12: usize, a13: usize, a14: usize,
) -> usize {
    let cooldown = data.add(DATA_COOLDOWN);
    let of_the_spell = prototype.add(PROTOTYPE_COOLDOWN).read();
    if cooldown.read() == NO_COOLDOWN && of_the_spell != NO_COOLDOWN {
        cooldown.write(of_the_spell);
        HAS_FILLED_IN.store(true, Ordering::Relaxed);
    }
    let original: Construct = std::mem::transmute(ORIGINAL_CONSTRUCT.load(Ordering::Acquire));
    original(a1, a2, a3, a4, a5, a6, a7, prototype, data, a10, a11, a12, a13, a14)
}

pub struct Hook {
    choice: Detour,
    feature: Detour,
}

impl Hook {
    /// None, with nothing patched, unless both calls are found and patched.
    ///
    /// # Safety
    /// `image..image+length` must be readable, and no thread may be in the patched calls.
    pub unsafe fn install(image: *mut u8, length: usize) -> Option<Self> {
        let code = std::slice::from_raw_parts(image, length);
        let choice = image.add(only_match(code, CHOICE_SITE)? + CHOICE_CALL);
        let feature = image.add(only_match(code, FEATURE_SITE)? + FEATURE_CALL);
        let original = call_target(choice)?;
        if call_target(feature)? != original {
            return None;
        }
        ORIGINAL_CONSTRUCT.store(original, Ordering::Release);

        let replacement = construct_with_cooldown as *const () as usize;
        let choice = Detour::redirect_call(choice, &[], replacement)?;
        let Some(feature) = Detour::redirect_call(feature, &[], replacement) else {
            choice.remove();
            return None;
        };
        Some(Self { choice, feature })
    }

    /// Of the calls for a spell to choose and for a spell that comes with the class.
    pub fn addresses(&self) -> [usize; 2] {
        [self.choice.address(), self.feature.address()]
    }

    pub fn remove(&self) {
        self.choice.remove();
        self.feature.remove();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detour::absolute_jump;
    use crate::game_exe::{GameExe, Rva};
    use crate::win;

    const ONCE_PER_TURN: u8 = 1;
    const UNTIL_REST: u8 = 3;
    const LAST_ARGUMENT: usize = 0x123456;

    /// Returns the cooldown it is given, and the last argument above it.
    #[allow(clippy::too_many_arguments)]
    unsafe extern "system" fn construct(
        _: usize, _: usize, _: usize, _: usize, _: usize, _: usize, _: usize,
        _prototype: *const u8, data: *mut u8,
        _: usize, _: usize, _: usize, _: usize, last: usize,
    ) -> usize {
        last << 8 | data.add(DATA_COOLDOWN).read() as usize
    }

    fn bytes(text: &str) -> Vec<u8> {
        text.split_whitespace().map(|byte| u8::from_str_radix(byte, 16).unwrap_or(0)).collect()
    }

    enum Constructors {
        Same,
        Different,
    }

    /// Two functions of a granted cooldown and a prototype, and where they start. The data of the spell
    /// is at rsp+90h, so its cooldown is at rsp+0E0h.
    fn stand_in(constructors: Constructors) -> (Vec<u8>, [usize; 2]) {
        // mov [rsp+0E0h],cl; mov qword [rsp+68h],123456h
        let arguments = "88 8C 24 E0 00 00 00 48 C7 44 24 68 56 34 12 00";
        // push r15; sub rsp,0F0h; mov r15,rdx
        let mut code = bytes("41 57 48 81 EC F0 00 00 00 4C 8B FA");
        code.extend(bytes(arguments));
        let choice_call = code.len() + CHOICE_CALL;
        code.extend(bytes(CHOICE_SITE));
        // add rsp,0F0h; pop r15; ret
        code.extend(bytes("48 81 C4 F0 00 00 00 41 5F C3"));

        let feature = code.len();
        // push rbp; push r14; sub rsp,0F8h; lea rbp,[rsp+100h]; mov r14,rdx
        code.extend(bytes("55 41 56 48 81 EC F8 00 00 00 48 8D AC 24 00 01 00 00 4C 8B F2"));
        code.extend(bytes(arguments));
        let feature_call = code.len() + FEATURE_CALL;
        code.extend(bytes(FEATURE_SITE));
        // add rsp,0F8h; pop r14; pop rbp; ret
        code.extend(bytes("48 81 C4 F8 00 00 00 41 5E 5D C3"));

        let jump = absolute_jump(construct as *const () as usize);
        let first = code.len();
        let second = match constructors {
            Constructors::Same => first,
            Constructors::Different => first + jump.len(),
        };
        for (call, constructor) in [(choice_call, first), (feature_call, second)] {
            let distance = (constructor - (call + 5)) as i32;
            code[call + 1..call + 5].copy_from_slice(&distance.to_le_bytes());
        }
        code.extend(&jump);
        code.extend(&jump);
        (code, [0, feature])
    }

    // One test, because the hook is process wide.
    #[test]
    fn the_spells_own_cooldown_applies_if_the_class_grants_none() {
        let (code, starts) = stand_in(Constructors::Same);
        let image = win::executable_copy(&code).unwrap();
        for (name, start) in ["a spell to choose", "a spell of the class"].into_iter().zip(starts) {
            let tooltip: unsafe extern "system" fn(u8, *const u8) -> usize =
                unsafe { std::mem::transmute(image.add(start)) };
            let cooldown = |granted: u8, of_the_spell: u8| {
                let mut prototype = [0u8; 0x60];
                prototype[PROTOTYPE_COOLDOWN] = of_the_spell;
                let result = unsafe { tooltip(granted, prototype.as_ptr()) };
                assert_eq!(result >> 8, LAST_ARGUMENT, "{name}: the arguments are passed on");
                result as u8
            };
            assert_eq!(cooldown(NO_COOLDOWN, UNTIL_REST), NO_COOLDOWN, "{name}: the game leaves it out");

            let hook = unsafe { Hook::install(image, code.len()) }.expect("hook");
            assert_eq!(cooldown(NO_COOLDOWN, UNTIL_REST), UNTIL_REST, "{name}");
            assert_eq!(cooldown(UNTIL_REST, ONCE_PER_TURN), UNTIL_REST, "{name}: the class decides if it grants one");
            assert_eq!(cooldown(UNTIL_REST, NO_COOLDOWN), UNTIL_REST, "{name}");
            assert_eq!(cooldown(NO_COOLDOWN, NO_COOLDOWN), NO_COOLDOWN, "{name}");

            hook.remove();
            assert_eq!(unsafe { std::slice::from_raw_parts(image, code.len()) }, code);
        }
    }

    #[test]
    fn nothing_is_patched_if_the_calls_go_to_different_functions() {
        let (code, _) = stand_in(Constructors::Different);
        let image = win::executable_copy(&code).unwrap();
        assert!(unsafe { Hook::install(image, code.len()) }.is_none());
        assert_eq!(unsafe { std::slice::from_raw_parts(image, code.len()) }, code);
    }

    #[test]
    #[ignore = "needs the installed game; run with BG3_EXE set"]
    fn the_calls_in_the_game_exe_are_the_ones_we_read() {
        let game = GameExe::open();
        let choice = game.only_match(CHOICE_SITE) + CHOICE_CALL;
        let feature = game.only_match(FEATURE_SITE) + FEATURE_CALL;
        assert_eq!(choice, game.offset(Rva { dx11: 0x1459c94, vulkan: 0x145ace4 }));
        assert_eq!(feature, game.offset(Rva { dx11: 0x14eac41, vulkan: 0x14ebc91 }));
    }
}
