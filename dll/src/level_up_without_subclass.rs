//! Level up starts with no subclass selected.
//!
//! The game selects the subclass of the origin, or else the first in the list. It does so on the server
//! when level up starts, and on the client when the class changes. An empty subclass already counts as a
//! choice that is still to be made, so the player cannot finish without one.
//!
//! Character creation, respec to level 1, and automatic level ups keep their default.
//!
//! Without a selected subclass, the screen shows the one that the character has. A class from a mod can offer
//! subclasses at more than one level, and that one would then look like the new choice.

use crate::detour::{call_target, only_match, Detour};
use std::cell::Cell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct CallSite {
    pattern: &'static str,
    call: usize,
}

/// Where the server prepares a level up for the player. Automatic level ups do this elsewhere.
const PREPARE_LEVEL_UP: CallSite = CallSite {
    pattern: "4C 8D 4C 24 30 4D 8B 86 D0 00 00 00 48 8D 95 50 02 00 00 48 8D 4D 40 E8 ?? ?? ?? ?? 90 4C 8D 45 40",
    call: 23,
};
/// Where the server lists the subclasses to select one of them, for any character.
const SERVER_LIST: CallSite = CallSite {
    pattern: "49 8B F9 48 8B F1 4C 8B 4C 24 70 48 8D 4C 24 30 E8 ?? ?? ?? ?? 4C 63 54 24 3C 45 85 D2",
    call: 16,
};
/// Where the client asks if the subclass of the origin is available, to select it at level up.
const CLIENT_ORIGIN: CallSite = CallSite {
    pattern: "48 8D 93 80 00 00 00 4D 8B CF 4C 8D 45 E0 49 8B CE E8 ?? ?? ?? ?? 84 C0 74 17 41 0F 10 06 \
        0F 11 83 90 00 00 00",
    call: 17,
};
/// Where the client lists the subclasses to select one of them at level up.
const CLIENT_LIST: CallSite = CallSite {
    pattern: "48 8D 93 80 00 00 00 4D 8B CF 4C 8D 45 F0 48 8D 4D D0 E8 ?? ?? ?? ?? F6 03 01",
    call: 18,
};
/// Where the screen copies the classes of the character, to show the subclass that it has.
const SHOWN_CLASSES: CallSite = CallSite {
    pattern: "48 8D 54 24 20 48 8D 4C 24 30 E8 ?? ?? ?? ?? 90 48 8B 44 24 30 48 85 C0 74 0F 48 63 4C 24 3C \
        48 8D 14 89 4C 8D 04 D0",
    call: 10,
};
/// `mov r8d, r12d`: the number of subclasses that the screen offers.
const PASS_OFFERED_COUNT: [u8; 3] = [0x45, 0x8B, 0xC4];

type Guid = [u64; 2];

/// The class and subclass in the definition of a level up.
#[repr(C)]
struct ClassChoice {
    class: Guid,
    subclass: Guid,
}

/// `ls::DynamicArray<ls::Guid>`. The game frees it by its capacity, so the count can be lowered.
#[repr(C)]
struct GuidArray {
    items: *const Guid,
    capacity: i32,
    count: i32,
}

impl GuidArray {
    unsafe fn contains(&self, guid: &Guid) -> bool {
        self.count > 0 && std::slice::from_raw_parts(self.items, self.count as usize).contains(guid)
    }

    /// The game selects nothing from an empty list. A single subclass is no choice, so it stays.
    fn empty_if_there_is_a_choice(&mut self) {
        if self.count > 1 {
            self.count = 0;
            HAS_LEFT_EMPTY.store(true, Ordering::Relaxed);
        }
    }
}

type PrepareLevelUp = unsafe extern "system" fn(
    level_up: *mut c_void, character: *const c_void, environment: *const c_void, abilities: *const c_void,
) -> *mut c_void;
type ListSubclasses = unsafe extern "system" fn(
    list: *mut GuidArray, class: *const ClassChoice, levels: *const c_void, environment: *const c_void,
) -> *mut GuidArray;

/// The start and end of the classes of a character.
type ClassRange = [usize; 2];
type CopyClasses = unsafe extern "system" fn(copy: *mut c_void, classes: *const ClassRange) -> *mut c_void;

static ORIGINAL_PREPARE: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_LIST: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_COPY: AtomicUsize = AtomicUsize::new(0);
pub static HAS_LEFT_EMPTY: AtomicBool = AtomicBool::new(false);

thread_local! {
    static PREPARING_LEVEL_UP: Cell<bool> = const { Cell::new(false) };
}

unsafe extern "system" fn prepare_level_up(
    level_up: *mut c_void, character: *const c_void, environment: *const c_void, abilities: *const c_void,
) -> *mut c_void {
    let original: PrepareLevelUp = std::mem::transmute(ORIGINAL_PREPARE.load(Ordering::Acquire));
    PREPARING_LEVEL_UP.set(true);
    let result = original(level_up, character, environment, abilities);
    PREPARING_LEVEL_UP.set(false);
    result
}

unsafe fn original_list() -> ListSubclasses {
    std::mem::transmute(ORIGINAL_LIST.load(Ordering::Acquire))
}

/// The class is the first member of `ClassChoice`, but only the client's is known to have a subclass set.
unsafe extern "system" fn list_on_server(
    list: *mut GuidArray, class: *const ClassChoice, levels: *const c_void, environment: *const c_void,
) -> *mut GuidArray {
    let list = original_list()(list, class, levels, environment);
    if PREPARING_LEVEL_UP.get() {
        (*list).empty_if_there_is_a_choice();
    }
    list
}

unsafe extern "system" fn list_on_client(
    list: *mut GuidArray, class: *const ClassChoice, levels: *const c_void, environment: *const c_void,
) -> *mut GuidArray {
    let list = original_list()(list, class, levels, environment);
    let is_chosen = (*list).contains(&(*class).subclass);
    if !is_chosen {
        (*list).empty_if_there_is_a_choice();
    }
    list
}

unsafe extern "system" fn origin_subclass_is_not_available() -> bool {
    false
}

/// Without a choice at this level, the screen still shows the subclass that the character has.
unsafe extern "system" fn copy_shown_classes(
    copy: *mut c_void, classes: *const ClassRange, offered_count: i32,
) -> *mut c_void {
    const NO_CLASSES: ClassRange = [0, 0];
    let original: CopyClasses = std::mem::transmute(ORIGINAL_COPY.load(Ordering::Acquire));
    original(copy, if offered_count > 0 { &NO_CLASSES } else { classes })
}

pub struct Hooks {
    calls: Vec<Detour>,
}

impl Hooks {
    /// None, with nothing patched, unless all calls are found and patched.
    ///
    /// # Safety
    /// `image..image+length` must be readable, and no thread may be in the patched calls.
    pub unsafe fn install(image: *mut u8, length: usize) -> Option<Self> {
        let code = std::slice::from_raw_parts(image, length);
        let find = |site: &CallSite| Some(image.add(only_match(code, site.pattern)? + site.call));
        let prepare = find(&PREPARE_LEVEL_UP)?;
        let server_list = find(&SERVER_LIST)?;
        let client_origin = find(&CLIENT_ORIGIN)?;
        let client_list = find(&CLIENT_LIST)?;
        let shown_classes = find(&SHOWN_CLASSES)?;

        let list = call_target(server_list)?;
        if call_target(client_list)? != list {
            return None;
        }
        ORIGINAL_PREPARE.store(call_target(prepare)?, Ordering::Release);
        ORIGINAL_LIST.store(list, Ordering::Release);
        ORIGINAL_COPY.store(call_target(shown_classes)?, Ordering::Release);

        let mut hooks = Self { calls: Vec::new() };
        for (call, before_jump, replacement) in [
            (prepare, &[][..], prepare_level_up as *const () as usize),
            (server_list, &[], list_on_server as *const () as usize),
            (client_origin, &[], origin_subclass_is_not_available as *const () as usize),
            (client_list, &[], list_on_client as *const () as usize),
            (shown_classes, &PASS_OFFERED_COUNT, copy_shown_classes as *const () as usize),
        ] {
            let Some(detour) = Detour::redirect_call(call, before_jump, replacement) else {
                hooks.remove();
                return None;
            };
            hooks.calls.push(detour);
        }
        Some(hooks)
    }

    pub fn addresses(&self) -> impl Iterator<Item = usize> + '_ {
        self.calls.iter().map(Detour::address)
    }

    pub fn remove(&self) {
        for call in &self.calls {
            call.remove();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_exe::{GameExe, Rva};
    use std::ptr::null;

    const NONE: Guid = [0, 0];
    const ABJURATION: Guid = [1, 1];
    const EVOCATION: Guid = [2, 2];
    const OF_ANOTHER_CLASS: Guid = [3, 3];
    static SUBCLASSES: [Guid; 2] = [ABJURATION, EVOCATION];

    /// Lists as many subclasses as the number it gets for `levels`.
    unsafe extern "system" fn list(
        list: *mut GuidArray, _: *const ClassChoice, levels: *const c_void, _: *const c_void,
    ) -> *mut GuidArray {
        let count = levels as i32;
        list.write(GuidArray { items: SUBCLASSES.as_ptr(), capacity: count, count });
        list
    }

    /// Selects the first subclass like the server, and gives how many it could select from.
    unsafe extern "system" fn prepare(
        _: *mut c_void, _: *const c_void, environment: *const c_void, _: *const c_void,
    ) -> *mut c_void {
        count(list_on_server, NONE, environment as usize) as usize as *mut c_void
    }

    unsafe fn count(function: ListSubclasses, subclass: Guid, available: usize) -> i32 {
        let mut result = GuidArray { items: null(), capacity: 0, count: 0 };
        let choice = ClassChoice { class: [9, 9], subclass };
        function(&mut result, &choice, available as *const c_void, null());
        assert_eq!(result.capacity, available as i32, "the game still frees the list");
        result.count
    }

    // One test, because the original functions are process wide.
    #[test]
    fn nothing_is_selected_for_the_player_until_they_choose() {
        ORIGINAL_LIST.store(list as *const () as usize, Ordering::Release);
        ORIGINAL_PREPARE.store(prepare as *const () as usize, Ordering::Release);
        unsafe {
            let prepared = |available: usize| {
                prepare_level_up(std::ptr::null_mut(), null(), available as *const c_void, null()) as i32
            };
            assert_eq!(prepared(2), 0, "server: the player has to choose");
            assert_eq!(prepared(1), 1, "server: there is only one");
            assert_eq!(prepared(0), 0, "server: a level without subclasses");
            assert_eq!(count(list_on_server, NONE, 2), 2, "server: other characters keep their default");

            assert_eq!(count(list_on_client, NONE, 2), 0, "client: the player has to choose");
            assert_eq!(count(list_on_client, OF_ANOTHER_CLASS, 2), 0, "client: the class has changed");
            assert_eq!(count(list_on_client, EVOCATION, 2), 2, "client: the choice of the player is kept");
            assert_eq!(count(list_on_client, NONE, 1), 1, "client: there is only one");
            assert!(!origin_subclass_is_not_available());
        }
    }

    /// Gives the start of the classes that it should copy.
    unsafe extern "system" fn copy(_: *mut c_void, classes: *const ClassRange) -> *mut c_void {
        (*classes)[0] as *mut c_void
    }

    #[test]
    fn an_earlier_subclass_is_only_shown_if_there_is_no_choice() {
        ORIGINAL_COPY.store(copy as *const () as usize, Ordering::Release);
        let classes: ClassRange = [0x1000, 0x1028];
        let shown = |offered_count: i32| unsafe {
            copy_shown_classes(std::ptr::null_mut(), &classes, offered_count) as usize
        };
        assert_eq!(shown(0), 0x1000, "a level without subclasses");
        assert_eq!(shown(3), 0, "the player has to choose");
    }

    #[test]
    #[ignore = "needs the installed game; run with BG3_EXE set"]
    fn the_calls_in_the_game_exe_are_the_ones_we_read() {
        let game = GameExe::open();
        for (site, rva) in [
            (PREPARE_LEVEL_UP, Rva { dx11: 0x379a16b, vulkan: 0x379a09b }),
            (SERVER_LIST, Rva { dx11: 0x37ee0e4, vulkan: 0x37ee014 }),
            (CLIENT_ORIGIN, Rva { dx11: 0x208317e, vulkan: 0x208448e }),
            (CLIENT_LIST, Rva { dx11: 0x20831db, vulkan: 0x20844eb }),
            (SHOWN_CLASSES, Rva { dx11: 0x17af325, vulkan: 0x17b0395 }),
        ] {
            assert_eq!(game.only_match(site.pattern) + site.call, game.offset(rva));
        }

        // call [count of the offered subclasses]; mov r12d, eax
        let count_offered = game.rva(Rva { dx11: 0x17af240, vulkan: 0x17b02b0 }) as usize;
        let image = game.image();
        assert_eq!(image[count_offered], 0xE8);
        assert_eq!(image[count_offered + 5..count_offered + 8], [0x44, 0x8B, 0xE0]);
    }
}
