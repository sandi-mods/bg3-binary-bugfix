//! Lets the UI show which spells are rituals in character creation and level up.
//!
//! The UI only sees the properties that the game registers for a type, and none of them tells. We
//! register one more, `IsRitual`, a bool that never changes for a spell in the list. The type is
//! `ls.VMCharacterCreationSpell` for a spell to choose, and `ls.VMFeatureSpell` for a granted one.

use crate::detour::{absolute_jump, call_target, loaded_address, only_match, Detour};
use crate::pattern;
use crate::win;
use std::ffi::c_char;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// The start of the function that registers the properties of a spell to choose. Several types have one
/// like it.
const REGISTER_CHOICE_SITE: &str =
    "48 89 5C 24 18 48 89 74 24 20 55 57 41 56 48 8B EC 48 83 EC 40 48 8B F1 48 8D 05";
/// Where it loads the getter of `IsEmpty`, which only this type has, and that getter.
const CHOICE_IS_EMPTY: usize = 0x2ee;
const IS_EMPTY_SITE: &str = "83 B9 00 01 00 00 FF 0F 94 C0 C3";
/// What is special to a bool property in it.
const CHOICE_BOOL: BoolMarks = BoolMarks { type_call: 0x353, vtable: 0x365 };

/// The same for a granted spell, which has the getter of `ActionType` to tell it by.
const REGISTER_GRANTED_SITE: &str =
    "48 89 5C 24 18 48 89 74 24 20 55 57 41 56 48 8B EC 48 83 EC 40 48 8B F1 48 8B 19";
const GRANTED_ACTION_TYPE: usize = 0x59;
const ACTION_TYPE_GETTER: &str = "0F B7 41 70 C3";

/// The length of the first instructions of both functions.
const REGISTER_STOLEN: usize = 14;

/// The game's function that registers one read-only property. There is a copy for each type of value.
const ADD_PROPERTY_SITE: &str =
    "48 89 5C 24 18 48 89 6C 24 20 56 57 41 56 48 83 EC 40 49 8B D9 49 8B E8 48 8B F2 4C 8B F1 E8";
const ADD_PROPERTY_BOOL: BoolMarks = BoolMarks { type_call: 0x88, vtable: 0x9a };

/// Where a spell to choose looks up its prototype: load the prototype manager, then call the lookup.
const LOOK_UP_CHOICE_SITE: &str = "48 8B 0D ?? ?? ?? ?? 48 83 C1 08 48 8D 95 00 01 00 00 E8 ?? ?? ?? ?? \
    4C 8B F8 48 85 C0 0F 84 ?? ?? ?? ?? 44 0F B6 8D 39 01 00 00";
/// The same for a granted spell.
const LOOK_UP_GRANTED_SITE: &str = "48 8B 0D ?? ?? ?? ?? 48 83 C1 08 48 8D 97 F8 00 00 00 E8 ?? ?? ?? ?? \
    4C 8B F0 48 85 C0 0F 84";
const LOOK_UP_CALL: usize = 18;

/// Offset of the prototypes in their manager.
const PROTOTYPES: usize = 8;
/// Offsets of the spell's name in the two types, as in the lookups, and the value for no spell.
const CHOICE_NAME: usize = 0x100;
const GRANTED_NAME: usize = 0xF8;
const NO_NAME: u32 = u32::MAX;
/// Offset of the number of ritual costs in a spell prototype. The game tests the same for a ritual.
const RITUAL_COST_COUNT: usize = 0x13c;

const PROPERTY_NAME: &std::ffi::CStr = c"IsRitual";
/// `xor eax,eax; ret`
const RETURN_FALSE: [u8; 3] = [0x31, 0xC0, 0xC3];

/// Offsets of the call that gets the UI's bool type, and of the load of a bool property's vtable.
struct BoolMarks {
    type_call: usize,
    vtable: usize,
}

/// A pointer to a member function, as the game passes it.
#[repr(C, align(16))]
struct Getter {
    function: usize,
    this_adjustment: u32,
}

type Register = unsafe extern "system" fn(type_creator: usize);
type AddProperty = unsafe extern "system" fn(
    type_creator: usize, added: *mut usize, name: *const c_char, getter: *const Getter,
) -> *mut usize;
type LookUp = unsafe extern "system" fn(prototypes: usize, name: *const u32) -> *const u8;

static REGISTER_CHOICE: AtomicUsize = AtomicUsize::new(0);
static REGISTER_GRANTED: AtomicUsize = AtomicUsize::new(0);
static ADD_PROPERTY: AtomicUsize = AtomicUsize::new(0);
static LOOK_UP: AtomicUsize = AtomicUsize::new(0);
/// The address of the game's pointer to the prototype manager.
static MANAGER: AtomicUsize = AtomicUsize::new(0);
static KEPT_CHOICE_GETTER: AtomicUsize = AtomicUsize::new(0);
static KEPT_GRANTED_GETTER: AtomicUsize = AtomicUsize::new(0);
static KEPT_NAME: AtomicUsize = AtomicUsize::new(0);
/// For the main loop to log; the hook must not do file I/O.
pub static EVENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

unsafe extern "system" fn register_choice(type_creator: usize) {
    register_with_is_ritual(type_creator, &REGISTER_CHOICE, &KEPT_CHOICE_GETTER);
    log_later("the UI can tell which spells to choose are rituals");
}

unsafe extern "system" fn register_granted(type_creator: usize) {
    register_with_is_ritual(type_creator, &REGISTER_GRANTED, &KEPT_GRANTED_GETTER);
    log_later("the UI can tell which granted spells are rituals");
}

unsafe fn register_with_is_ritual(type_creator: usize, original: &AtomicUsize, getter: &AtomicUsize) {
    crate::startup_timing::first("the game registers the spells of the UI");
    let original: Register = std::mem::transmute(original.load(Ordering::Acquire));
    original(type_creator);

    let add_property: AddProperty = std::mem::transmute(ADD_PROPERTY.load(Ordering::Acquire));
    let getter = Getter { function: getter.load(Ordering::Acquire), this_adjustment: 0 };
    let name = KEPT_NAME.load(Ordering::Acquire) as *const c_char;
    let mut added = 0;
    add_property(type_creator, &mut added, name, &getter);
}

fn log_later(event: &str) {
    if let Ok(mut events) = EVENTS.lock() {
        events.push(event.to_owned());
    }
}

unsafe extern "system" fn is_choice_ritual(spell: *const u8) -> bool {
    is_ritual(spell.add(CHOICE_NAME).cast())
}

unsafe extern "system" fn is_granted_ritual(spell: *const u8) -> bool {
    is_ritual(spell.add(GRANTED_NAME).cast())
}

unsafe fn is_ritual(name: *const u32) -> bool {
    let manager = (MANAGER.load(Ordering::Acquire) as *const usize).read();
    if name.read() == NO_NAME || manager == 0 {
        return false;
    }
    let look_up: LookUp = std::mem::transmute(LOOK_UP.load(Ordering::Acquire));
    let prototype = look_up(manager + PROTOTYPES, name);
    !prototype.is_null() && prototype.add(RITUAL_COST_COUNT).cast::<u32>().read() != 0
}

pub struct Hooks {
    choice: Detour,
    granted: Detour,
    kept_getters: [*mut u8; 2],
}

impl Hooks {
    /// None, with nothing patched, unless the code is what we read.
    ///
    /// # Safety
    /// As for `Detour::install`.
    pub unsafe fn install(image: *mut u8, length: usize) -> Option<Self> {
        let sites = find(std::slice::from_raw_parts(image, length))?;
        // The game keeps the getters and the name, so they must outlive this DLL.
        let mut kept = absolute_jump(is_choice_ritual as *const () as usize).to_vec();
        let granted_getter = kept.len();
        kept.extend(absolute_jump(is_granted_ritual as *const () as usize));
        let name = kept.len();
        kept.extend(PROPERTY_NAME.to_bytes_with_nul());
        let kept = win::executable_copy(&kept)?;
        let kept_getters = [kept, kept.add(granted_getter)];

        KEPT_CHOICE_GETTER.store(kept_getters[0] as usize, Ordering::Release);
        KEPT_GRANTED_GETTER.store(kept_getters[1] as usize, Ordering::Release);
        KEPT_NAME.store(kept as usize + name, Ordering::Release);
        ADD_PROPERTY.store(image as usize + sites.add_property, Ordering::Release);
        LOOK_UP.store(call_target(image.add(sites.look_up + LOOK_UP_CALL))?, Ordering::Release);
        MANAGER.store(loaded_address(image.add(sites.look_up)), Ordering::Release);

        let redirect = |function, replacement: unsafe extern "system" fn(usize), original| {
            Detour::install_at(image.add(function), REGISTER_STOLEN, replacement as *const () as usize, original)
        };
        let choice = redirect(sites.register_choice, register_choice, &REGISTER_CHOICE)?;
        let Some(granted) = redirect(sites.register_granted, register_granted, &REGISTER_GRANTED) else {
            choice.remove();
            return None;
        };
        Some(Self { choice, granted, kept_getters })
    }

    pub fn addresses(&self) -> [usize; 2] {
        [self.choice.address(), self.granted.address()]
    }

    /// The properties stay registered, and are false for every spell from then on.
    pub fn remove(&self) {
        self.choice.remove();
        self.granted.remove();
        for getter in self.kept_getters {
            unsafe { win::write_code(getter, &RETURN_FALSE) };
        }
    }
}

/// Offsets in the game.
#[derive(Debug, PartialEq)]
struct Sites {
    register_choice: usize,
    register_granted: usize,
    add_property: usize,
    look_up: usize,
}

fn find(code: &[u8]) -> Option<Sites> {
    let is_empty = only_match(code, IS_EMPTY_SITE)?;
    let register_choice = only(pattern::offsets(code, REGISTER_CHOICE_SITE), |&register| {
        rip_target(code, register + CHOICE_IS_EMPTY + 3) == Some(is_empty)
    })?;
    let register_granted = only(pattern::offsets(code, REGISTER_GRANTED_SITE), |&register| {
        let getter = rip_target(code, register + GRANTED_ACTION_TYPE + 3);
        getter.is_some_and(|getter| starts_with(code, getter, ACTION_TYPE_GETTER))
    })?;
    let bool_targets = CHOICE_BOOL.targets(code, register_choice)?;
    let add_property = only(pattern::offsets(code, ADD_PROPERTY_SITE), |&function| {
        ADD_PROPERTY_BOOL.targets(code, function) == Some(bool_targets)
    })?;

    let look_up = only_match(code, LOOK_UP_CHOICE_SITE)?;
    let look_up_granted = only_match(code, LOOK_UP_GRANTED_SITE)?;
    let called = |look_up| rip_target(code, look_up + LOOK_UP_CALL + 1);
    if called(look_up) != called(look_up_granted) {
        return None;
    }
    Some(Sites { register_choice, register_granted, add_property, look_up })
}

impl BoolMarks {
    /// Where the call and the load go, in a function at this offset.
    fn targets(&self, code: &[u8], function: usize) -> Option<(usize, usize)> {
        let type_call = function + self.type_call;
        if *code.get(type_call)? != 0xE8 {
            return None;
        }
        Some((rip_target(code, type_call + 1)?, rip_target(code, function + self.vtable + 3)?))
    }
}

/// The one offset that passes the test.
fn only(offsets: Vec<usize>, test: impl Fn(&usize) -> bool) -> Option<usize> {
    let mut passing = offsets.into_iter().filter(test);
    passing.next().filter(|_| passing.next().is_none())
}

fn starts_with(code: &[u8], offset: usize, site: &str) -> bool {
    let length = site.split_whitespace().count();
    code.get(offset..offset + length).is_some_and(|start| only_match(start, site) == Some(0))
}

/// Where an instruction refers to, from the offset of the 4-byte distance that ends it.
fn rip_target(code: &[u8], distance: usize) -> Option<usize> {
    let bytes = code.get(distance..distance + 4)?.try_into().ok()?;
    (distance + 4).checked_add_signed(i32::from_le_bytes(bytes) as isize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_exe::{GameExe, Rva};
    use std::ffi::CStr;

    const RITUAL: u32 = 1;
    const NOT_RITUAL: u32 = 2;
    const UNKNOWN: u32 = 3;
    /// The function for a granted spell reads what its argument points to.
    static CHOICE_CREATOR: usize = 1;
    static GRANTED_CREATOR: usize = 2;

    const PROTOTYPE_SIZE: usize = 0x140;
    static PROTOTYPES_BY_NAME: [[u8; PROTOTYPE_SIZE]; 3] = {
        let mut prototypes = [[0; PROTOTYPE_SIZE]; 3];
        prototypes[RITUAL as usize][RITUAL_COST_COUNT] = 1;
        prototypes
    };
    static ADDED: Mutex<Vec<(usize, String, usize)>> = Mutex::new(Vec::new());

    unsafe extern "system" fn look_up(prototypes: usize, name: *const u32) -> *const u8 {
        assert_eq!(prototypes, 0x5000 + PROTOTYPES);
        PROTOTYPES_BY_NAME.get(*name as usize).map_or(std::ptr::null(), |prototype| prototype.as_ptr())
    }

    unsafe extern "system" fn record(
        type_creator: usize, _added: *mut usize, name: *const c_char, getter: *const Getter,
    ) {
        let name = CStr::from_ptr(name).to_str().unwrap().to_owned();
        ADDED.lock().unwrap().push((type_creator, name, (*getter).function));
    }

    fn bytes(text: &str) -> Vec<u8> {
        text.split_whitespace().map(|byte| u8::from_str_radix(byte, 16).unwrap_or(0)).collect()
    }

    fn write(code: &mut [u8], at: usize, bytes: &[u8]) {
        code[at..at + bytes.len()].copy_from_slice(bytes);
    }

    /// Writes the distance from the end of a 4-byte field to `target`.
    fn aim(code: &mut [u8], distance: usize, target: usize) {
        write(code, distance, &(target as i32 - distance as i32 - 4).to_le_bytes());
    }

    const IS_EMPTY: usize = 0x10;
    const ACTION_TYPE: usize = 0x20;
    const CHOICE: usize = 0x100;
    const OTHER_LIKE_CHOICE: usize = 0x600;
    const GRANTED: usize = 0xa00;
    const OTHER_LIKE_GRANTED: usize = 0xa80;
    const ADD_BOOL: usize = 0xb00;
    const ADD_OTHER: usize = 0xc00;
    const CHOICE_LOOK_UP: usize = 0xd00;
    const GRANTED_LOOK_UP: usize = 0xd80;
    const CALL_RECORD: usize = 0xe00;
    const CALL_LOOK_UP: usize = 0xe20;
    const MANAGER_POINTER: usize = 0xe40;
    const BOOL_TYPE: usize = 0xe50;
    const BOOL_VTABLE: usize = 0xe60;
    const OTHER_VTABLE: usize = 0xe70;

    /// The parts of the game we use, laid out as we read them, with nothing where we do not look.
    fn stand_in() -> Vec<u8> {
        let mut code = vec![0xCC; 0xf00];
        // mov rbx,[rsp+70h]; mov rsi,[rsp+78h]; add rsp,40h; pop r14; pop rdi; pop rbp; ret
        let leave_register = bytes("48 8B 5C 24 70 48 8B 74 24 78 48 83 C4 40 41 5E 5F 5D C3");
        write(&mut code, IS_EMPTY, &bytes(IS_EMPTY_SITE));
        for (register, getter) in [(CHOICE, IS_EMPTY), (OTHER_LIKE_CHOICE, IS_EMPTY + 1)] {
            write(&mut code, register, &bytes(REGISTER_CHOICE_SITE));
            let end = register + bytes(REGISTER_CHOICE_SITE).len() + 4; // after the rest of the lea
            write(&mut code, end, &leave_register);
            aim(&mut code, register + CHOICE_IS_EMPTY + 3, getter);
            code[register + CHOICE_BOOL.type_call] = 0xE8;
            aim(&mut code, register + CHOICE_BOOL.type_call + 1, BOOL_TYPE);
            aim(&mut code, register + CHOICE_BOOL.vtable + 3, BOOL_VTABLE);
        }
        write(&mut code, ACTION_TYPE, &bytes(ACTION_TYPE_GETTER));
        for (register, getter) in [(OTHER_LIKE_GRANTED, IS_EMPTY), (GRANTED, ACTION_TYPE)] {
            write(&mut code, register, &bytes(REGISTER_GRANTED_SITE));
            write(&mut code, register + bytes(REGISTER_GRANTED_SITE).len(), &leave_register);
            aim(&mut code, register + GRANTED_ACTION_TYPE + 3, getter);
        }
        for (function, vtable) in [(ADD_OTHER, OTHER_VTABLE), (ADD_BOOL, BOOL_VTABLE)] {
            write(&mut code, function, &bytes(ADD_PROPERTY_SITE));
            let end = function + bytes(ADD_PROPERTY_SITE).len();
            // mov rbx,[rsp+70h]; mov rbp,[rsp+78h]; add rsp,40h; pop r14; pop rdi; pop rsi; ret
            let leave = bytes("48 8B 5C 24 70 48 8B 6C 24 78 48 83 C4 40 41 5E 5F 5E C3");
            aim(&mut code, end, CALL_RECORD);
            write(&mut code, end + 4, &leave);
            code[function + ADD_PROPERTY_BOOL.type_call] = 0xE8;
            aim(&mut code, function + ADD_PROPERTY_BOOL.type_call + 1, BOOL_TYPE);
            aim(&mut code, function + ADD_PROPERTY_BOOL.vtable + 3, vtable);
        }
        for (look_up, site) in [(CHOICE_LOOK_UP, LOOK_UP_CHOICE_SITE), (GRANTED_LOOK_UP, LOOK_UP_GRANTED_SITE)] {
            write(&mut code, look_up, &bytes(site));
            aim(&mut code, look_up + 3, MANAGER_POINTER);
            aim(&mut code, look_up + LOOK_UP_CALL + 1, CALL_LOOK_UP);
        }
        write(&mut code, CALL_RECORD, &absolute_jump(record as *const () as usize));
        write(&mut code, CALL_LOOK_UP, &absolute_jump(look_up as *const () as usize));
        write(&mut code, MANAGER_POINTER, &0x5000usize.to_le_bytes());
        code
    }

    // One test, because the hooks are process wide.
    #[test]
    fn the_ui_can_ask_whether_a_spell_is_a_ritual() {
        let code = stand_in();
        let image = win::executable_copy(&code).unwrap();
        let hooks = unsafe { Hooks::install(image, code.len()) }.expect("hooks");

        // Where the game's code has the name of the spell in each type.
        let types = [(CHOICE, &raw const CHOICE_CREATOR, 0x100), (GRANTED, &raw const GRANTED_CREATOR, 0xF8)];
        let is_ritual = types.map(|(register, type_creator, name_offset)| {
            let register: Register = unsafe { std::mem::transmute(image.add(register)) };
            unsafe { register(type_creator as usize) };
            let added = std::mem::take(&mut *ADDED.lock().unwrap());
            let [(added_to, name, getter)] = &added[..] else { panic!("{added:?}") };
            assert_eq!((*added_to, name.as_str()), (type_creator as usize, "IsRitual"));

            let getter: unsafe extern "system" fn(*const u8) -> bool = unsafe { std::mem::transmute(*getter) };
            move |name: u32| {
                let mut spell = [NO_NAME; 0x140 / 4];
                spell[name_offset / 4] = name;
                unsafe { getter(spell.as_ptr().cast()) }
            }
        });
        for is_ritual in &is_ritual {
            assert!(is_ritual(RITUAL));
            assert!(!is_ritual(NOT_RITUAL));
            assert!(!is_ritual(UNKNOWN), "a spell without a prototype");
            assert!(!is_ritual(NO_NAME), "an empty entry");
        }

        hooks.remove();
        for is_ritual in &is_ritual {
            assert!(!is_ritual(RITUAL), "the game can still ask after we unload");
        }
        assert_eq!(unsafe { std::slice::from_raw_parts(image, code.len()) }, code);
    }

    #[test]
    fn nothing_is_found_unless_every_part_is_there() {
        let expected =
            Sites { register_choice: CHOICE, register_granted: GRANTED, add_property: ADD_BOOL, look_up: CHOICE_LOOK_UP };
        assert_eq!(find(&stand_in()), Some(expected));

        let changes = [
            ("no function adds a bool", ADD_BOOL + ADD_PROPERTY_BOOL.vtable + 3, OTHER_VTABLE),
            ("no type has the getter of a granted spell", GRANTED + GRANTED_ACTION_TYPE + 3, IS_EMPTY),
            ("the two lookups differ", GRANTED_LOOK_UP + LOOK_UP_CALL + 1, CALL_RECORD),
        ];
        for (change, distance, target) in changes {
            let mut code = stand_in();
            aim(&mut code, distance, target);
            assert_eq!(find(&code), None, "{change}");
        }
    }

    #[test]
    #[ignore = "needs the installed game; run with BG3_EXE set"]
    fn the_functions_in_the_game_exe_are_the_ones_we_read() {
        let game = GameExe::open();
        let rva = |dx11, vulkan| game.rva(Rva { dx11, vulkan }) as usize;
        let expected = Sites {
            register_choice: rva(0x1459370, 0x145a3c0),
            register_granted: rva(0x14eb140, 0x14ec190),
            add_property: rva(0x13d2eb0, 0x13d3f00),
            look_up: rva(0x1459b99, 0x145abe9),
        };
        assert_eq!(find(&game.image()), Some(expected));
    }
}
