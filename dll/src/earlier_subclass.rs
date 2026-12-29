//! The level up screen lists what a character gains from each of its subclasses.
//!
//! The game expects one subclass for each class: the one selected at this level, or else the one that the
//! character has. A class from a mod can offer subclasses at more than one level. When the player selects
//! the second, the screen loses the features of the first, and lists its spell choices as if they came from
//! the second. The character does gain everything.
//!
//! At a level that offers a subclass, what the earlier ones give is listed with the class instead.

use crate::detour::{call_target, only_match, Detour};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Where the screen lists the features of the class, right after it has cleared the list.
const CLASS_SITE: &str = "C6 44 24 40 00 45 33 C9 4C 89 7C 24 38 45 33 C0 4C 89 74 24 30 48 8B D7 44 89 64 24 28 \
    48 8B CB 48 89 6C 24 20 E8 ?? ?? ?? ??";
const CLASS_CALL: usize = 37;

/// Where the screen lists the features of one subclass. It ends with the call.
const FILL_SITE: &str = "E8 ?? ?? ?? ?? 48 8B 8F E0 08 00 00 48 8D 45 70 44 88 74 24 40 41 B1 01 48 89 5C 24 38 \
    45 0F B6 C1 48 89 4C 24 30 48 8B D6 44 89 7C 24 28 48 8B CF 48 89 44 24 20 E8 ?? ?? ?? ??";
const FILL_CALL: usize = 54;

/// Where the screen lists a spell choice: `mov r9,[rdi]` (the choice), and so on, up to the call.
const CHOICE_SITE: &str = "4C 8B 0F 4C 8B 87 80 00 00 00 49 8B D5 48 8D 8D 60 01 00 00 E8 ?? ?? ?? ?? 41 0F BA EC 0D";
const CHOICE_CALL: usize = 20;
/// `mov [rsp+38h],rbx; mov rax,[rbp+158h]; mov [rsp+40h],rax`: the listed item and the level up, as two more
/// arguments.
const PASS_ITEM_AND_LEVEL_UP: [u8; 17] =
    [0x48, 0x89, 0x5C, 0x24, 0x38, 0x48, 0x8B, 0x85, 0x58, 0x01, 0x00, 0x00, 0x48, 0x89, 0x44, 0x24, 0x40];

/// Where the screen counts the subclasses to choose from.
const COUNT_SITE: &str = "49 8B 8D A8 0F 00 00 48 83 C1 10 E8 ?? ?? ?? ?? 44 8B E0";
const COUNT_CALL: usize = 11;

/// Code that shows that the offsets below are still right.
const OFFSETS: [&str; 5] = [
    // The descriptions of the subclasses, in the screen.
    "48 8B 8F 40 14 00 00 48 89 6C 24 78 48 8B 11 4C 8B 42 28 48 8B D0 41 FF D0 48 8B E8",
    // The features of the class and of the subclass, in the screen.
    "48 8B 83 50 09 00 00 4C 8B 78 48 49 8B CF E8 ?? ?? ?? ?? 48 8B 8B 50 09 00 00 48 8B 49 68 E8",
    // The classes of the character.
    "48 8B 90 70 02 00 00 48 89 54 24 20 48 85 D2 74 16 48 63 80 7C 02 00 00 48 8D 0C 80 48 8D 04 CA",
    // The level up, in the function that lists the spell choices.
    "49 8B F9 4C 89 8D 58 01 00 00 4D 8B F8 4C 89 85 18 01 00 00 0F B6 DA",
    // The kind of a spell choice, and whether the item is of a subclass.
    "48 8B 07 0F B6 08 80 E9 02 F6 C1 FD 0F 94 C0 38 83 98 00 00 00 74",
];

type Guid = [u64; 2];
const NONE: Guid = [0, 0];

/// The class and subclass of a level up.
#[repr(C)]
struct ClassChoice {
    class: Guid,
    subclass: Guid,
}

/// A class that a character has, with its subclasses in the order in which it chose them.
#[repr(C)]
struct CharacterClass {
    class: Guid,
    subclasses: *const Guid,
    capacity: i32,
    subclass_count: i32,
    level: u64,
}

/// What the screen shows: a new character, or a character that levels up.
#[repr(C)]
struct Definition {
    _unknown: [usize; 2],
    character: *const u8,
    _unknown_2: usize,
    new_character: *const u8,
    _unknown_3: [usize; 6],
    level_up: *const u8,
}
const LEVEL_UP_CLASS: usize = 0x80;
const CHARACTER_CLASSES: usize = 0x270;
const CHARACTER_CLASS_COUNT: usize = 0x27C;

impl Definition {
    unsafe fn choice(&self) -> Option<&ClassChoice> {
        (self.new_character.is_null() && !self.level_up.is_null())
            .then(|| &*self.level_up.add(LEVEL_UP_CLASS).cast())
    }

    /// The subclasses of `class` that the character chose at earlier levels.
    unsafe fn earlier_subclasses(&self, class: &Guid) -> &[Guid] {
        if self.character.is_null() {
            return &[];
        }
        let classes = self.character.add(CHARACTER_CLASSES).cast::<*const CharacterClass>().read();
        let count = self.character.add(CHARACTER_CLASS_COUNT).cast::<i32>().read();
        match slice(classes, count).iter().find(|known| known.class == *class) {
            Some(known) => slice(known.subclasses, known.subclass_count),
            None => &[],
        }
    }
}

unsafe fn slice<'a, T>(items: *const T, count: i32) -> &'a [T] {
    if items.is_null() || count <= 0 { &[] } else { std::slice::from_raw_parts(items, count as usize) }
}

/// The level up screen, `gui::VMCharacterCreation` or similar.
#[derive(Clone, Copy)]
#[repr(transparent)]
struct Screen(*const u8);

impl Screen {
    unsafe fn pointer(self, offset: usize) -> *mut u8 {
        self.0.add(offset).cast::<*mut u8>().read()
    }

    unsafe fn offers_a_subclass(self) -> bool {
        let count: unsafe extern "system" fn(*const u8) -> i32 =
            std::mem::transmute(ORIGINAL_COUNT.load(Ordering::Acquire));
        count(self.pointer(0xFA8).add(0x10)) > 0
    }

    unsafe fn class_features(self) -> *mut u8 {
        self.pointer(0x950).add(0x48).cast::<*mut u8>().read()
    }

    /// The progression table of a subclass.
    unsafe fn table_of(self, subclass: &Guid) -> Option<*const Guid> {
        type Describe = unsafe extern "system" fn(*const u8, *const Guid) -> *const u8;
        let descriptions = self.pointer(0x1440);
        let functions = descriptions.cast::<*const Describe>().read();
        let description = functions.add(5).read()(descriptions, subclass);
        (!description.is_null()).then(|| description.add(0x70).cast())
    }
}

/// Lists the features of one progression table. Gives whether there are any.
type Fill = unsafe extern "system" fn(
    screen: Screen, definition: *const Definition, kind: u8, is_subclass: bool, table: *const Guid, level: i32,
    details: *mut c_void, features: *mut u8, only_this_level: bool,
) -> bool;

/// A choice that a level gives, and the race, subrace, class, or subclass that gives it.
#[repr(C)]
struct Choice {
    kind: u8,
    source: Guid,
}
const CHOICE_OF_SUBCLASS: u8 = 4;
const ITEM_IS_OF_SUBCLASS: usize = 0x98;

type ListSpells = unsafe extern "system" fn(
    list: *mut c_void, known: *const c_void, spells: *const c_void, choice: *const Choice, a5: usize, a6: usize,
) -> *mut c_void;

static ORIGINAL_COUNT: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_FILL: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_LIST_SPELLS: AtomicUsize = AtomicUsize::new(0);
/// The screen lists the features before the spell choices.
static OFFERS_A_SUBCLASS: AtomicBool = AtomicBool::new(false);
/// The class features without those of earlier subclasses yet. The screen can list the subclass again alone.
static NEW_CLASS_FEATURES: AtomicUsize = AtomicUsize::new(0);
pub static HAS_LISTED_EARLIER: AtomicBool = AtomicBool::new(false);

#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn fill_class(
    screen: Screen, definition: *const Definition, kind: u8, is_subclass: bool, table: *const Guid, level: i32,
    details: *mut c_void, features: *mut u8, only_this_level: bool,
) -> bool {
    let original: Fill = std::mem::transmute(ORIGINAL_FILL.load(Ordering::Acquire));
    NEW_CLASS_FEATURES.store(features as usize, Ordering::Relaxed);
    original(screen, definition, kind, is_subclass, table, level, details, features, only_this_level)
}

#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn fill_all_subclasses(
    screen: Screen, definition: *const Definition, kind: u8, is_subclass: bool, table: *const Guid, level: i32,
    details: *mut c_void, features: *mut u8, only_this_level: bool,
) -> bool {
    let original: Fill = std::mem::transmute(ORIGINAL_FILL.load(Ordering::Acquire));
    let list = |table: *const Guid, is_subclass: bool, features: *mut u8| {
        original(screen, definition, kind, is_subclass, table, level, details, features, only_this_level)
    };
    let offers_a_subclass = screen.offers_a_subclass();
    OFFERS_A_SUBCLASS.store(offers_a_subclass, Ordering::Relaxed);
    let Some(choice) = (*definition).choice() else {
        return list(table, is_subclass, features);
    };
    let earlier = (*definition).earlier_subclasses(&choice.class);

    if !offers_a_subclass {
        let mut has_any = list(table, is_subclass, features);
        for other in earlier.iter().filter_map(|subclass| screen.table_of(subclass)) {
            if *other != *table {
                has_any |= list(other, is_subclass, features);
            }
        }
        return has_any;
    }

    let has_any = choice.subclass != NONE && list(table, is_subclass, features);
    let class_features = screen.class_features();
    if NEW_CLASS_FEATURES.swap(0, Ordering::Relaxed) == class_features as usize {
        for subclass in earlier.iter().filter(|subclass| **subclass != choice.subclass) {
            if let Some(table) = screen.table_of(subclass) {
                list(table, false, class_features);
                HAS_LISTED_EARLIER.store(true, Ordering::Relaxed);
            }
        }
    }
    has_any
}

#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn list_spells_of_source(
    list: *mut c_void, known: *const c_void, spells: *const c_void, choice: *const Choice, a5: usize, a6: usize,
    item: *mut u8, definition: *const Definition,
) -> *mut c_void {
    if (*choice).kind == CHOICE_OF_SUBCLASS && OFFERS_A_SUBCLASS.load(Ordering::Relaxed) {
        if let Some(level_up) = (*definition).choice() {
            let source = &(*choice).source;
            if *source != level_up.subclass && (*definition).earlier_subclasses(&level_up.class).contains(source) {
                item.add(ITEM_IS_OF_SUBCLASS).write(0);
            }
        }
    }
    let original: ListSpells = std::mem::transmute(ORIGINAL_LIST_SPELLS.load(Ordering::Acquire));
    original(list, known, spells, choice, a5, a6)
}

pub struct Hooks {
    calls: Vec<Detour>,
}

impl Hooks {
    /// None, with nothing patched, unless all code is found.
    ///
    /// # Safety
    /// `image..image+length` must be readable, and no thread may be in the patched calls.
    pub unsafe fn install(image: *mut u8, length: usize) -> Option<Self> {
        let code = std::slice::from_raw_parts(image, length);
        let class = image.add(only_match(code, CLASS_SITE)? + CLASS_CALL);
        let fill = image.add(only_match(code, FILL_SITE)? + FILL_CALL);
        let choice = image.add(only_match(code, CHOICE_SITE)? + CHOICE_CALL);
        let count = image.add(only_match(code, COUNT_SITE)? + COUNT_CALL);
        for offsets in OFFSETS {
            only_match(code, offsets)?;
        }
        let original_fill = call_target(fill)?;
        if call_target(class)? != original_fill {
            return None;
        }
        ORIGINAL_FILL.store(original_fill, Ordering::Release);
        ORIGINAL_LIST_SPELLS.store(call_target(choice)?, Ordering::Release);
        ORIGINAL_COUNT.store(call_target(count)?, Ordering::Release);

        let mut hooks = Self { calls: Vec::new() };
        for (call, before_jump, replacement) in [
            (class, &[][..], fill_class as *const () as usize),
            (fill, &[], fill_all_subclasses as *const () as usize),
            (choice, &PASS_ITEM_AND_LEVEL_UP, list_spells_of_source as *const () as usize),
        ] {
            let Some(detour) = Detour::redirect_call(call, before_jump, replacement) else {
                hooks.remove();
                return None;
            };
            hooks.calls.push(detour);
        }
        Some(hooks)
    }

    /// Of the calls for the features of the class, of the subclass, and for the spell choices.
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
    use crate::win;
    use std::cell::RefCell;
    use std::mem::offset_of;
    use std::ptr::{null, null_mut};

    const WARLOCK: Guid = [1, 0];
    const ARCHFEY: Guid = [2, 0];
    const BLADE: Guid = [3, 0];
    const CLASS_FEATURES: usize = 0xC1A55;
    const SUBCLASS_FEATURES: usize = 0x5BC1A55;

    thread_local! {
        /// The subclass, whether it was listed as one, and where its features went.
        static FILLED: RefCell<Vec<(Guid, bool, usize)>> = const { RefCell::new(Vec::new()) };
    }

    #[allow(clippy::too_many_arguments)]
    unsafe extern "system" fn fill(
        _: Screen, _: *const Definition, kind: u8, is_subclass: bool, table: *const Guid, level: i32,
        _: *mut c_void, features: *mut u8, _: bool,
    ) -> bool {
        if kind == 0 {
            return true; // the class itself
        }
        assert_eq!((kind, level), (1, 3));
        FILLED.with_borrow_mut(|filled| filled.push((*table, is_subclass, features as usize)));
        true
    }

    /// The test puts the number of subclasses where the game has its list.
    unsafe extern "system" fn count(list: *const u8) -> i32 {
        list.cast::<i32>().read()
    }

    /// A description that has the subclass itself for its table.
    unsafe extern "system" fn describe(_: *const u8, subclass: *const Guid) -> *const u8 {
        let mut description = vec![0u8; 0x80];
        description.as_mut_ptr().add(0x70).cast::<Guid>().write_unaligned(*subclass);
        description.leak().as_ptr()
    }

    unsafe extern "system" fn list_spells(
        list: *mut c_void, _: *const c_void, _: *const c_void, _: *const Choice, _: usize, _: usize,
    ) -> *mut c_void {
        list
    }

    struct LevelUp {
        definition: Definition,
        screen: Vec<usize>,
        // The rest is what the two above point to.
        _owned: Vec<Box<[usize]>>,
    }

    fn level_up(earlier: &[Guid], selected: Guid, offered: usize) -> LevelUp {
        let mut owned: Vec<Box<[usize]>> = Vec::new();
        let mut own = |values: Vec<usize>| -> usize {
            owned.push(values.into_boxed_slice());
            owned.last().unwrap().as_ptr() as usize
        };
        let words = |guid: Guid| guid.map(|half| half as usize);

        let subclasses = own(earlier.iter().flat_map(|guid| words(*guid)).chain([0]).collect());
        let classes = own([&words(WARLOCK)[..], &[subclasses, earlier.len() << 32, 2]].concat());
        let mut character = vec![0; 0x60];
        character[CHARACTER_CLASSES / 8] = classes;
        character[CHARACTER_CLASS_COUNT / 8] = 1 << 32;
        let mut new_level = vec![0; LEVEL_UP_CLASS / 8];
        new_level.extend([words(WARLOCK), words(selected)].concat());

        let functions = own(vec![describe as *const () as usize; 6]);
        let mut screen = vec![0; 0x300];
        screen[0x1440 / 8] = own(vec![functions]);
        let mut features = vec![0; 0x10];
        features[0x48 / 8] = CLASS_FEATURES;
        screen[0x950 / 8] = own(features);
        screen[0xFA8 / 8] = own(vec![0, 0, offered]);

        let definition = Definition {
            _unknown: [0; 2],
            character: own(character) as *const u8,
            _unknown_2: 0,
            new_character: null(),
            _unknown_3: [0; 6],
            level_up: own(new_level) as *const u8,
        };
        LevelUp { definition, screen, _owned: owned }
    }

    impl LevelUp {
        /// What the screen lists when the game lists the class, and then `table` for the subclass.
        fn features(&self, table: Guid) -> (Vec<(Guid, bool, usize)>, bool) {
            unsafe {
                fill_class(
                    Screen(self.screen.as_ptr().cast()), &self.definition, 0, false, &WARLOCK, 3, null_mut(),
                    CLASS_FEATURES as *mut u8, false,
                );
            }
            self.subclass_features(table)
        }

        fn subclass_features(&self, table: Guid) -> (Vec<(Guid, bool, usize)>, bool) {
            FILLED.with_borrow_mut(Vec::clear);
            let has_any = unsafe {
                fill_all_subclasses(
                    Screen(self.screen.as_ptr().cast()), &self.definition, 1, true, &table, 3, null_mut(),
                    SUBCLASS_FEATURES as *mut u8, false,
                )
            };
            (FILLED.with_borrow(Vec::clone), has_any)
        }

        /// Whether a spell choice is listed with the subclass.
        fn is_with_subclass(&self, kind: u8, source: Guid) -> bool {
            let choice = Choice { kind, source };
            let mut item = [0u8; ITEM_IS_OF_SUBCLASS + 1];
            item[ITEM_IS_OF_SUBCLASS] = (kind == CHOICE_OF_SUBCLASS) as u8;
            let list = 0x1157 as *mut c_void;
            let given = unsafe {
                list_spells_of_source(list, null(), null(), &choice, 0, 0, item.as_mut_ptr(), &self.definition)
            };
            assert_eq!(given, list);
            item[ITEM_IS_OF_SUBCLASS] != 0
        }
    }

    fn use_test_functions() {
        ORIGINAL_FILL.store(fill as *const () as usize, Ordering::Release);
        ORIGINAL_COUNT.store(count as *const () as usize, Ordering::Release);
        ORIGINAL_LIST_SPELLS.store(list_spells as *const () as usize, Ordering::Release);
    }

    // One test, because whether a subclass is offered is process wide.
    #[test]
    fn earlier_subclasses_are_listed_with_the_class_at_a_level_that_offers_one() {
        use_test_functions();
        let with_class = |subclass: Guid| (subclass, false, CLASS_FEATURES);
        let with_subclass = |subclass: Guid| (subclass, true, SUBCLASS_FEATURES);

        let undecided = level_up(&[ARCHFEY], NONE, 3);
        assert_eq!(undecided.features(ARCHFEY), (vec![with_class(ARCHFEY)], false), "nothing selected");
        assert!(!undecided.is_with_subclass(CHOICE_OF_SUBCLASS, ARCHFEY), "spells, nothing selected");

        let selected = level_up(&[ARCHFEY], BLADE, 3);
        assert_eq!(selected.features(BLADE), (vec![with_subclass(BLADE), with_class(ARCHFEY)], true), "selected");
        assert!(!selected.is_with_subclass(CHOICE_OF_SUBCLASS, ARCHFEY), "spells of the earlier subclass");
        assert!(selected.is_with_subclass(CHOICE_OF_SUBCLASS, BLADE), "spells of the selected subclass");
        assert!(!selected.is_with_subclass(3, WARLOCK), "spells of the class");
        let again = selected.subclass_features(BLADE);
        assert_eq!(again, (vec![with_subclass(BLADE)], true), "the class still lists the earlier subclass");

        let first = level_up(&[], BLADE, 3);
        assert_eq!(first.features(BLADE), (vec![with_subclass(BLADE)], true), "the first subclass");
        assert!(first.is_with_subclass(CHOICE_OF_SUBCLASS, BLADE), "spells of the first subclass");

        let later = level_up(&[ARCHFEY], NONE, 0);
        assert_eq!(later.features(ARCHFEY), (vec![with_subclass(ARCHFEY)], true), "a level without subclasses");
        assert!(later.is_with_subclass(CHOICE_OF_SUBCLASS, ARCHFEY), "spells at a level without subclasses");

        let both = level_up(&[ARCHFEY, BLADE], NONE, 0);
        let expected = vec![with_subclass(ARCHFEY), with_subclass(BLADE)];
        assert_eq!(both.features(ARCHFEY), (expected, true), "both, at a level without subclasses");

        let mut new_character = level_up(&[ARCHFEY], NONE, 3);
        new_character.definition.new_character = 1 as *const u8;
        assert_eq!(new_character.features(ARCHFEY), (vec![with_subclass(ARCHFEY)], true), "character creation");
    }

    #[test]
    fn the_spell_choice_hook_gets_the_item_and_the_level_up() {
        unsafe extern "system" fn given(
            _: usize, _: usize, _: usize, _: usize, _: usize, _: usize, item: usize, definition: usize,
        ) -> usize {
            item << 16 | definition
        }
        // push rbp; push rbx; sub rsp,58h; mov rbp,rcx; mov rbx,rdx; call; add rsp,58h; pop rbx; pop rbp; ret
        let code = [
            0x55, 0x53, 0x48, 0x83, 0xEC, 0x58, 0x48, 0x8B, 0xE9, 0x48, 0x8B, 0xDA, 0xE8, 0, 0, 0, 0, 0x48, 0x83,
            0xC4, 0x58, 0x5B, 0x5D, 0xC3,
        ];
        let mut frame = [0usize; 0x2C];
        frame[0x158 / 8] = 0x1234;
        unsafe {
            let caller = win::executable_copy(&code).unwrap();
            let call = caller.add(12);
            Detour::redirect_call(call, &PASS_ITEM_AND_LEVEL_UP, given as *const () as usize).unwrap();
            let caller: unsafe extern "system" fn(*const usize, usize) -> usize = std::mem::transmute(caller);
            assert_eq!(caller(frame.as_ptr(), 0x5678), 0x5678_1234);
        }
    }

    #[test]
    fn the_structs_match_the_offsets_of_the_game() {
        assert_eq!(offset_of!(Definition, character), 0x10);
        assert_eq!(offset_of!(Definition, new_character), 0x20);
        assert_eq!(offset_of!(Definition, level_up), 0x58);
        assert_eq!(size_of::<CharacterClass>(), 0x28);
        assert_eq!(offset_of!(CharacterClass, subclass_count), 0x1C);
        assert_eq!(offset_of!(Choice, source), 8);
    }

    #[test]
    #[ignore = "needs the installed game; run with BG3_EXE set"]
    fn the_code_in_the_game_exe_is_the_code_we_read() {
        let game = GameExe::open();
        for (site, call, rva) in [
            (CLASS_SITE, CLASS_CALL, Rva { dx11: 0x17b1478, vulkan: 0x17b24e8 }),
            (FILL_SITE, FILL_CALL, Rva { dx11: 0x17b15bc, vulkan: 0x17b262c }),
            (CHOICE_SITE, CHOICE_CALL, Rva { dx11: 0x17b8ad2, vulkan: 0x17b9b42 }),
            (COUNT_SITE, COUNT_CALL, Rva { dx11: 0x17af240, vulkan: 0x17b02b0 }),
        ] {
            assert_eq!(game.only_match(site) + call, game.offset(rva));
        }
        for offsets in OFFSETS {
            game.only_match(offsets);
        }
    }
}
