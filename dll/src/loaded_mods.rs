//! The mods that the game has loaded, from its memory.
//!
//! It is read after a crash, so any address may be bad. A list with a damaged module is not used at all.

use crate::active_mods::ActiveMod;
use crate::detour::{loaded_address, only_match};
use crate::win::{self, read};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Where the client gets the list of loaded modules: `[[client] + 0x140] + 0x158`.
const MODULE_LIST_SITE: &str = "48 8B 05 ?? ?? ?? ?? 48 8B 80 40 01 00 00 48 05 58 01 00 00 48 89 45 CF 44 8B 60 0C \
    4D 85 E4 0F 84 ?? ?? ?? ?? 4C 8B FF";
/// In `ecl::EoCClient`.
const MOD_MANAGER: usize = 0x140;
/// In `ls::ModManager`: a pointer to the modules, the capacity, and the count.
const MODULES: usize = 0x158;
const MODULE_COUNT: usize = MODULES + 0xC;

/// In `ls::Module`.
const MODULE_SIZE: usize = 0x118;
const UUID: usize = 0x10;
const NAME: usize = 0x20;
const VERSION: usize = 0x50;
const FOLDER: usize = 0x78;

const MOST_MODULES: u32 = 4096;
const LONGEST_TEXT: u32 = 1024;

/// The address of the game's pointer to its client.
static CLIENT: AtomicUsize = AtomicUsize::new(0);

/// Finds the game's pointer to its client. Nothing is patched.
///
/// # Safety
/// `image..image+length` must be readable.
pub unsafe fn find_client(image: *const u8, length: usize) -> Option<usize> {
    let code = std::slice::from_raw_parts(image, length);
    let client = loaded_address(image.add(only_match(code, MODULE_LIST_SITE)?));
    CLIENT.store(client, Ordering::Release);
    Some(client)
}

/// In load order, with the game's own modules. Empty if the list cannot be read.
pub fn read_all() -> Vec<ActiveMod> {
    modules().unwrap_or_default()
}

fn modules() -> Option<Vec<ActiveMod>> {
    let client: usize = read(CLIENT.load(Ordering::Acquire))?;
    let mod_manager: usize = read(client.checked_add(MOD_MANAGER)?)?;
    let first: usize = read(mod_manager.checked_add(MODULES)?)?;
    let count = read::<u32>(mod_manager + MODULE_COUNT).filter(|&count| count <= MOST_MODULES)?;
    let last = first.checked_add(count as usize * MODULE_SIZE)?;
    (first..last).step_by(MODULE_SIZE).map(module_at).collect()
}

/// None without a folder, which every module has.
fn module_at(module: usize) -> Option<ActiveMod> {
    let folder = text_at(module + FOLDER).filter(|folder| !folder.is_empty())?;
    Some(ActiveMod {
        name: text_at(module + NAME),
        version: read(module + VERSION),
        uuid: uuid_at(module + UUID),
        folder: Some(folder),
    })
}

/// An `ls::STDString`, laid out as in `GameString`.
fn text_at(string: usize) -> Option<String> {
    let length = read::<u32>(string + 0x10).filter(|&length| length <= LONGEST_TEXT)?;
    let capacity: u32 = read(string + 0x14)?;
    let start = if capacity < 16 { string } else { read(string)? };
    let bytes = win::read_bytes(start, length as usize)?;
    Some(String::from_utf8_lossy(&bytes).replace(['\r', '\n'], " "))
}

/// The second half of an `ls::Guid` is four numbers, not eight bytes.
fn uuid_at(uuid: usize) -> Option<String> {
    let first: u32 = read(uuid)?;
    let [second, third, a, b, c, d]: [u16; 6] = read(uuid + 4)?;
    Some(format!("{first:08x}-{second:04x}-{third:04x}-{a:04x}-{b:04x}{c:04x}{d:04x}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_exe::{GameExe, Rva};
    use crate::game_string::GameString;

    fn put<T>(memory: &mut [u8], offset: usize, value: T) {
        assert!(offset + std::mem::size_of::<T>() <= memory.len());
        unsafe { memory.as_mut_ptr().add(offset).cast::<T>().write_unaligned(value) };
    }

    fn module(name: &str, folder: &str) -> Vec<u8> {
        let mut module = vec![0; MODULE_SIZE];
        // GustavX, as it is in the game's memory.
        put(&mut module, UUID, [0xcb555efe_u32.to_le(), 0x131f_2d9e]);
        put(&mut module, UUID + 8, [0x8195_u16, 0xa893, 0x29d2, 0x18ea]);
        put(&mut module, NAME, GameString::new(name));
        put(&mut module, VERSION, 145241946983300916_u64);
        put(&mut module, FOLDER, GameString::new(folder));
        module
    }

    fn use_modules(modules: Vec<Vec<u8>>, count: u32) {
        let mut mod_manager = vec![0; MODULE_COUNT + 4];
        put(&mut mod_manager, MODULES, modules.concat().leak().as_ptr());
        put(&mut mod_manager, MODULE_COUNT, count);
        let mut client = vec![0; MOD_MANAGER + 8];
        put(&mut client, MOD_MANAGER, mod_manager.leak().as_ptr());
        let pointer = Box::leak(Box::new(client.leak().as_ptr()));
        CLIENT.store(pointer as *const _ as usize, Ordering::Release);
    }

    // One test, because the client is process wide.
    #[test]
    fn the_modules_are_read_from_memory() {
        assert!(read_all().is_empty(), "before the client is found");

        use_modules(vec![module("Mod", "Folder"), module("A mod with a longer name", "A folder with a longer name")], 2);
        let modules = read_all();
        assert_eq!(modules.len(), 2);
        assert_eq!(modules[0].name.as_deref(), Some("Mod"));
        assert_eq!(modules[0].folder.as_deref(), Some("Folder"));
        assert_eq!(modules[0].uuid.as_deref(), Some("cb555efe-2d9e-131f-8195-a89329d218ea"));
        assert_eq!(modules[0].version, Some(145241946983300916));
        assert_eq!(modules[1].name.as_deref(), Some("A mod with a longer name"));
        assert_eq!(modules[1].folder.as_deref(), Some("A folder with a longer name"));

        let mut damaged = module("Mod", "Folder");
        put(&mut damaged, FOLDER + 0x10, u32::MAX);
        use_modules(vec![module("Mod", "Folder"), damaged], 2);
        assert!(read_all().is_empty(), "a damaged module");
        use_modules(vec![module("Mod", "Folder")], MOST_MODULES + 1);
        assert!(read_all().is_empty(), "a damaged count");
        CLIENT.store(0x10, Ordering::Release);
        assert!(read_all().is_empty(), "a bad address");
        CLIENT.store(0, Ordering::Release);
    }

    #[test]
    #[ignore = "needs the installed game; run with BG3_EXE set"]
    fn the_client_in_the_game_exe_is_the_one_we_read() {
        let game = GameExe::open();
        let image = game.image();
        let site = only_match(&image, MODULE_LIST_SITE).unwrap();
        assert_eq!(site, game.rva(Rva { dx11: 0x18b7bd8, vulkan: 0x18b9008 }) as usize);
        let client = unsafe { loaded_address(image.as_ptr().add(site)) } - image.as_ptr() as usize;
        assert_eq!(client, game.rva(Rva { dx11: 0x5fdb270, vulkan: 0x6264c10 }) as usize);
    }
}
