//! The spellbook lists the spells of every subclass with their class.
//!
//! The spellbook has a tab for each class, and looks for the one that a spell comes from. The tab knows one
//! subclass, but a class from a mod can offer subclasses at more than one level. What the others grant was
//! listed with the common actions. Now the tab also accepts any subclass of its class.

use crate::detour::{absolute_jump, call_target, only_match, Detour};
use crate::win;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Where the game compares a source with the class of a tab, and then with its subclass. Only the second
/// comparison is replaced. Both go to the same place if they match.
struct Comparison {
    pattern: &'static str,
    /// Code that puts the class of the tab in rcx, and the address of the source in rdx.
    set_arguments: &'static [u8],
}
const REPLACED_FROM: usize = 26;
const REPLACED: usize = 26;

/// For spells: the class of the tab is in rcx, and the source at [rsi+20h].
const SPELLS: Comparison = Comparison {
    pattern: "48 3B 91 60 02 00 00 75 11 48 8B 46 28 48 3B 81 68 02 00 00 0F 84 ?? ?? ?? ?? \
        48 3B 91 70 02 00 00 75 11 48 8B 46 28 48 3B 81 78 02 00 00 0F 84 ?? ?? ?? ??",
    set_arguments: &[0x48, 0x8D, 0x56, 0x20], // lea rdx,[rsi+20h]
};
/// For passives: the class of the tab is in rax, and the source at [rsi+18h].
const PASSIVES: Comparison = Comparison {
    pattern: "4C 39 80 60 02 00 00 75 11 48 8B 88 68 02 00 00 48 3B 4E 20 0F 84 ?? ?? ?? ?? \
        4C 39 80 70 02 00 00 75 11 48 8B 88 78 02 00 00 48 3B 4E 20 0F 84 ?? ?? ?? ??",
    set_arguments: &[0x48, 0x8B, 0xC8, 0x48, 0x8D, 0x56, 0x18], // mov rcx,rax; lea rdx,[rsi+18h]
};

/// Where the game gets the class descriptions, before it makes the tabs.
const DESCRIPTIONS_SITE: &str = "48 8B 89 78 02 00 00 E8 ?? ?? ?? ?? 48 89 45 80 48 81 C3 88 02 00 00";
const DESCRIPTIONS_CALL: usize = 7;

type Guid = [u64; 2];

/// Offsets in the class of a tab.
const TAB_CLASS: usize = 0x260;
const TAB_SUBCLASS: usize = 0x270;
/// Offset in a class description. For a subclass, this is its class.
const PARENT: usize = 0x18;

type GetDescriptions = unsafe extern "system" fn(resources: *const c_void) -> *const u8;
type Describe = unsafe extern "system" fn(descriptions: *const u8, class: *const Guid) -> *const u8;

static ORIGINAL_GET_DESCRIPTIONS: AtomicUsize = AtomicUsize::new(0);
static DESCRIPTIONS: AtomicUsize = AtomicUsize::new(0);
pub static HAS_LISTED_WITH_CLASS: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn get_descriptions(resources: *const c_void) -> *const u8 {
    let original: GetDescriptions = std::mem::transmute(ORIGINAL_GET_DESCRIPTIONS.load(Ordering::Acquire));
    let descriptions = original(resources);
    DESCRIPTIONS.store(descriptions as usize, Ordering::Release);
    descriptions
}

/// Whether `source` is a subclass of the class that the tab is for.
unsafe extern "system" fn is_subclass_of(tab: *const u8, source: *const Guid) -> bool {
    if tab.add(TAB_SUBCLASS).cast::<Guid>().read() == source.read() {
        return true;
    }
    let descriptions = DESCRIPTIONS.load(Ordering::Acquire) as *const u8;
    if descriptions.is_null() {
        return false;
    }
    let functions = descriptions.cast::<*const Describe>().read();
    let description = functions.add(5).read()(descriptions, source);
    let class = tab.add(TAB_CLASS).cast::<Guid>().read();
    let is_subclass = !description.is_null() && description.add(PARENT).cast::<Guid>().read() == class;
    if is_subclass {
        HAS_LISTED_WITH_CLASS.store(true, Ordering::Relaxed);
    }
    is_subclass
}

/// Goes on at `if_subclass` or `if_not`, with the registers that the game still uses unchanged.
fn compare(set_arguments: &[u8], if_subclass: usize, if_not: usize) -> Vec<u8> {
    let mut code = vec![0x51, 0x52, 0x41, 0x50, 0x41, 0x51, 0x41, 0x52, 0x41, 0x53]; // push rcx,rdx,r8-r11
    code.extend([0x48, 0x83, 0xEC, 0x20]); // sub rsp,20h
    code.extend(set_arguments);
    code.extend([0x48, 0xB8]); // mov rax,is_subclass_of
    code.extend((is_subclass_of as *const () as u64).to_le_bytes());
    code.extend([0xFF, 0xD0]); // call rax
    code.extend([0x48, 0x83, 0xC4, 0x20]); // add rsp,20h
    code.extend([0x41, 0x5B, 0x41, 0x5A, 0x41, 0x59, 0x41, 0x58, 0x5A, 0x59]); // pop r11-r8,rdx,rcx
    let to_subclass = absolute_jump(if_subclass);
    code.extend([0x84, 0xC0, 0x74, to_subclass.len() as u8]); // test al,al; jz if_not
    code.extend(to_subclass);
    code.extend(absolute_jump(if_not));
    code
}

/// The address that a comparison goes to if it matches, from the end of its `je`.
unsafe fn matched_from(end: *const u8) -> usize {
    let distance = end.sub(4).cast::<i32>().read_unaligned();
    (end as usize).wrapping_add_signed(distance as isize)
}

impl Comparison {
    /// The second comparison, and where it goes if it matches.
    unsafe fn find(&self, image: *mut u8, length: usize) -> Option<(*mut u8, usize)> {
        let replaced = image.add(only_match(std::slice::from_raw_parts(image, length), self.pattern)? + REPLACED_FROM);
        let matched = matched_from(replaced.add(REPLACED));
        (matched_from(replaced) == matched).then_some((replaced, matched))
    }

    unsafe fn replace(&self, replaced: *mut u8, matched: usize) -> Option<Detour> {
        let code = compare(self.set_arguments, matched, replaced as usize + REPLACED);
        Detour::replace_at(replaced, REPLACED, win::executable_copy(&code)? as usize)
    }
}

pub struct Hooks {
    detours: Vec<Detour>,
}

impl Hooks {
    /// None, with nothing patched, unless all code is found.
    ///
    /// # Safety
    /// As for `Detour::replace_at` and `Detour::redirect_call`.
    pub unsafe fn install(image: *mut u8, length: usize) -> Option<Self> {
        let code = std::slice::from_raw_parts(image, length);
        let get = image.add(only_match(code, DESCRIPTIONS_SITE)? + DESCRIPTIONS_CALL);
        let (spells, spell_matched) = SPELLS.find(image, length)?;
        let (passives, passive_matched) = PASSIVES.find(image, length)?;
        ORIGINAL_GET_DESCRIPTIONS.store(call_target(get)?, Ordering::Release);

        let detours = [
            Detour::redirect_call(get, &[], get_descriptions as *const () as usize),
            SPELLS.replace(spells, spell_matched),
            PASSIVES.replace(passives, passive_matched),
        ];
        let is_complete = detours.iter().all(Option::is_some);
        let hooks = Self { detours: detours.into_iter().flatten().collect() };
        if !is_complete {
            hooks.remove();
            return None;
        }
        Some(hooks)
    }

    /// Of the call for the class descriptions, and of the comparisons for spells and passives.
    pub fn addresses(&self) -> impl Iterator<Item = usize> + '_ {
        self.detours.iter().map(Detour::address)
    }

    pub fn remove(&self) {
        for detour in &self.detours {
            detour.remove();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_exe::{GameExe, Rva};

    const WARLOCK: Guid = [1, 10];
    const GREAT_OLD_ONE: Guid = [2, 20];
    const TOME: Guid = [3, 30];
    const WIZARD: Guid = [4, 40];
    const EVOCATION: Guid = [5, 50];
    const HIGH_ELF: Guid = [6, 60];
    const FEATURE: usize = 0x1157;

    /// The parent class at its offset in the description of a subclass. A race has no class description.
    unsafe extern "system" fn describe(_: *const u8, class: *const Guid) -> *const u8 {
        let parent = match *class {
            GREAT_OLD_ONE | TOME => WARLOCK,
            EVOCATION => WIZARD,
            WARLOCK | WIZARD => [0, 0],
            _ => return std::ptr::null(),
        };
        let mut description = vec![0u64; 0x10];
        description[PARENT / 8..PARENT / 8 + 2].copy_from_slice(&parent);
        description.leak().as_ptr().cast()
    }

    unsafe extern "system" fn descriptions(resources: *const c_void) -> *const u8 {
        resources.cast()
    }

    fn use_test_descriptions() {
        let functions: &'static [usize] = Box::leak(Box::new([describe as *const () as usize; 6]));
        let manager: &'static usize = Box::leak(Box::new(functions.as_ptr() as usize));
        ORIGINAL_GET_DESCRIPTIONS.store(descriptions as *const () as usize, Ordering::Release);
        let manager: *const c_void = (manager as *const usize).cast();
        assert_eq!(unsafe { get_descriptions(manager) }, manager.cast());
    }

    /// The tab of a Great Old One Warlock.
    fn tab() -> Vec<u64> {
        let mut tab = vec![0; 0x50];
        tab[TAB_CLASS / 8..TAB_CLASS / 8 + 2].copy_from_slice(&WARLOCK);
        tab[TAB_SUBCLASS / 8..TAB_SUBCLASS / 8 + 2].copy_from_slice(&GREAT_OLD_ONE);
        tab
    }

    /// Runs the game's own code for the second comparison. Returns FEATURE from r9 if it matches, or else 0.
    unsafe fn test_code(comparison: &Comparison, load_source: &[u8]) -> (*mut u8, *mut u8) {
        // push rsi; sub rsp,20h; mov rsi,rdx; mov r9,r8
        let mut code = vec![0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x8B, 0xF2, 0x4D, 0x8B, 0xC8];
        code.extend(load_source);
        let start = code.len();
        let second = comparison.pattern.split_whitespace().skip(REPLACED_FROM);
        code.extend(second.map(|byte| u8::from_str_radix(byte, 16).unwrap_or(0)));
        let end = code.len();
        code[end - 4] = 4; // je matched
        code.extend([0x33, 0xC0, 0xEB, 0x03]); // xor eax,eax; jmp done
        code.extend([0x49, 0x8B, 0xC1]); // matched: mov rax,r9
        code.extend([0x48, 0x83, 0xC4, 0x20, 0x5E, 0xC3]); // done: add rsp,20h; pop rsi; ret
        let function = win::executable_copy(&code).unwrap();
        (function, function.add(start))
    }

    // One test, because the class descriptions are process wide.
    #[test]
    fn a_tab_lists_what_any_subclass_of_its_class_grants() {
        use_test_descriptions();
        let tab = tab();
        for (comparison, load_source, source_at) in [
            (SPELLS, &[0x48, 0x8B, 0x56, 0x20][..], 4), // mov rdx,[rsi+20h]
            (PASSIVES, &[0x48, 0x8B, 0xC1, 0x4C, 0x8B, 0x46, 0x18], 3), // mov rax,rcx; mov r8,[rsi+18h]
        ] {
            unsafe {
                let (function, replaced) = test_code(&comparison, load_source);
                let is_listed = |source: Guid| {
                    let mut feature = [0u64; 8];
                    feature[source_at..source_at + 2].copy_from_slice(&source);
                    let function: unsafe extern "system" fn(*const u64, *const u64, usize) -> usize =
                        std::mem::transmute(function);
                    function(tab.as_ptr(), feature.as_ptr(), FEATURE)
                };
                assert_eq!(is_listed(GREAT_OLD_ONE), FEATURE, "the game: its one subclass");
                assert_eq!(is_listed(TOME), 0, "the game: a second subclass");

                let matched = matched_from(replaced.add(REPLACED));
                comparison.replace(replaced, matched).unwrap();
                assert_eq!(is_listed(GREAT_OLD_ONE), FEATURE, "the first subclass");
                assert_eq!(is_listed(TOME), FEATURE, "a second subclass");
                assert_eq!(is_listed(EVOCATION), 0, "a subclass of another class");
                assert_eq!(is_listed(WIZARD), 0, "another class");
                assert_eq!(is_listed(HIGH_ELF), 0, "a race");
            }
        }
        DESCRIPTIONS.store(0, Ordering::Release);
        assert!(!unsafe { is_subclass_of(tab.as_ptr().cast(), &TOME) }, "without class descriptions");
    }

    #[test]
    #[ignore = "needs the installed game; run with BG3_EXE set"]
    fn the_code_in_the_game_exe_is_the_code_we_read() {
        let game = GameExe::open();
        for (site, start, rva) in [
            (SPELLS.pattern, REPLACED_FROM, Rva { dx11: 0x1334f1b, vulkan: 0x1335f7b }),
            (PASSIVES.pattern, REPLACED_FROM, Rva { dx11: 0x12cd3f4, vulkan: 0x12ce454 }),
            (DESCRIPTIONS_SITE, DESCRIPTIONS_CALL, Rva { dx11: 0x12fa95d, vulkan: 0x12fb9bd }),
        ] {
            assert_eq!(game.only_match(site) + start, game.offset(rva));
        }
        let mut image = game.image();
        for comparison in [SPELLS, PASSIVES] {
            assert!(unsafe { comparison.find(image.as_mut_ptr(), image.len()) }.is_some());
        }
    }
}
