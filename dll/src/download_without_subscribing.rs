//! Mods are downloaded without a mod.io subscription, unless the player turns this off in the settings.
//!
//! The mod browser has a command that only downloads a mod. The game offers it to players who are not signed
//! in to mod.io, and offers a command that subscribes to those who are. Now the second does what the first
//! does, and its button says so.

use crate::detour::{only_match, Detour};
use std::sync::atomic::{AtomicBool, Ordering};

/// A command that subscribes to a mod, and the one that downloads it. Both take the same arguments.
struct Commands {
    subscribe: &'static str,
    download: &'static str,
}

const MOD_BROWSER: Commands = Commands {
    subscribe: "40 53 48 83 EC 20 BA 02 00 00 00 49 8B D8 E8 ?? ?? ?? ?? 84 C0 74 0D 48 8B D3 48 83 C4 20 5B E9",
    download: "48 89 5C 24 08 57 48 83 EC 20 BA 03 00 00 00 49 8B D8 48 8B F9 E8 ?? ?? ?? ?? 84 C0 74 0B 48 8B D3 \
        48 8B CF E8",
};

/// The window that lists the mods a saved game needs.
const MOD_VERIFICATION: Commands = Commands {
    subscribe: "48 89 5C 24 08 57 48 83 EC 20 49 8B F8 48 8B D9 E8 ?? ?? ?? ?? 80 BB 50 08 00 00 00 74 1E \
        48 8D 8B 40 0A 00 00 4C 8B C7 BA 02 00 00 00 48 8B 5C 24 30",
    download: "48 89 5C 24 08 57 48 83 EC 20 49 8B F8 48 8B D9 E8 ?? ?? ?? ?? 80 BB 50 08 00 00 00 74 1E \
        48 8D 8B 40 0A 00 00 4C 8B C7 BA 03 00 00 00 48 8B 5C 24 30",
};

/// "Subscribe", the text of the button.
const SUBSCRIBE_TEXT: &str = "h143b56a0g1c2eg4522g83abg5e2d25798282";

/// The game's own text for its download button, in each language.
const DOWNLOAD: [(&str, &str); 15] = [
    ("English", "Download"),
    ("BrazilianPortuguese", "Baixar"),
    ("Chinese", "下载"),
    ("ChineseTraditional", "下載"),
    ("French", "Télécharger"),
    ("German", "Herunterladen"),
    ("Italian", "Scarica"),
    ("Japanese", "ダウンロード"),
    ("Korean", "다운로드"),
    ("LatinSpanish", "Descargar"),
    ("Polish", "Pobierz"),
    ("Russian", "Загрузить"),
    ("Spanish", "Descargar"),
    ("Turkish", "İndir"),
    ("Ukrainian", "Завантажити"),
];

static IS_INSTALLED: AtomicBool = AtomicBool::new(false);

/// The handle of the button's text and what it should say, once the button only downloads.
pub fn button_text(language: &str) -> Option<(&'static str, &'static str)> {
    IS_INSTALLED.load(Ordering::Acquire).then(|| (SUBSCRIBE_TEXT, download_in(language)))
}

pub fn set_installed(is_installed: bool) {
    IS_INSTALLED.store(is_installed, Ordering::Release);
}

fn download_in(language: &str) -> &'static str {
    let translation = DOWNLOAD.iter().find(|(name, _)| name.eq_ignore_ascii_case(language));
    translation.unwrap_or(&DOWNLOAD[0]).1
}

pub struct Fix {
    commands: [Detour; 2],
}

impl Fix {
    /// None, with nothing patched, unless all four commands are found.
    ///
    /// # Safety
    /// `image..image+length` must be readable.
    pub unsafe fn install(image: *mut u8, length: usize) -> Option<Self> {
        let code = std::slice::from_raw_parts(image, length);
        let find = |site| only_match(code, site).map(|offset| image.add(offset));
        let [browser, verification] = [MOD_BROWSER, MOD_VERIFICATION]
            .map(|commands| Some((find(commands.subscribe)?, find(commands.download)?)));
        let (browser, verification) = (browser?, verification?);

        let first = go_to(browser.0, browser.1)?;
        let Some(second) = go_to(verification.0, verification.1) else {
            first.remove();
            return None;
        };
        set_installed(true);
        Some(Self { commands: [first, second] })
    }

    pub fn addresses(&self) -> [usize; 2] {
        [self.commands[0].address(), self.commands[1].address()]
    }

    pub fn remove(&self) {
        set_installed(false);
        for command in &self.commands {
            command.remove();
        }
    }
}

/// Makes one function start with a jump to another.
unsafe fn go_to(function: *mut u8, other: *const u8) -> Option<Detour> {
    const JUMP_LENGTH: usize = 5;
    let distance = i32::try_from(other.offset_from(function.add(JUMP_LENGTH))).ok()?;
    let mut jump = [0xE9; JUMP_LENGTH];
    jump[1..].copy_from_slice(&distance.to_le_bytes());
    Detour::overwrite(function, &jump)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_exe::{GameExe, Rva};
    use crate::win;

    /// Two functions like the game's: each gives its request, 2 to subscribe or 3 to download, times ten,
    /// plus the mod it was asked about.
    unsafe fn commands() -> (*mut u8, *mut u8) {
        let command = |request: u8| {
            let mut code = vec![0xBA, request, 0, 0, 0]; // mov edx,request
            code.extend([0x6B, 0xC2, 10]); // imul eax,edx,10
            code.extend([0x44, 0x01, 0xC0, 0xC3]); // add eax,r8d; ret
            code
        };
        let subscribe = command(2);
        let function = win::executable_copy(&[subscribe.clone(), command(3)].concat()).unwrap();
        (function, function.add(subscribe.len()))
    }

    #[test]
    fn subscribe_downloads_the_same_mod() {
        type Command = unsafe extern "system" fn(browser: usize, sender: usize, mod_preview: u32) -> u32;
        const MOD: u32 = 7;
        unsafe {
            let (subscribe, download) = commands();
            let press_subscribe: Command = std::mem::transmute(subscribe);
            assert_eq!(press_subscribe(0, 0, MOD), 27, "the game");

            let fix = go_to(subscribe, download).unwrap();
            assert_eq!(press_subscribe(0, 0, MOD), 37, "downloads");

            fix.remove();
            assert_eq!(press_subscribe(0, 0, MOD), 27, "after removal");
        }
    }

    #[test]
    fn the_button_text_is_in_the_players_language() {
        assert_eq!(download_in("French"), "Télécharger");
        assert_eq!(download_in("french"), "Télécharger");
        assert_eq!(download_in("Czech"), "Download", "a language we do not have");
    }

    #[test]
    #[ignore = "needs the installed game; run with BG3_EXE set"]
    fn the_commands_in_the_game_exe_are_the_ones_we_read() {
        let game = GameExe::open();
        for (site, function) in [
            (MOD_BROWSER.subscribe, Rva { dx11: 0x15ef600, vulkan: 0x15f0670 }),
            (MOD_BROWSER.download, Rva { dx11: 0x15ef780, vulkan: 0x15f07f0 }),
            (MOD_VERIFICATION.subscribe, Rva { dx11: 0x1798630, vulkan: 0x17996a0 }),
            (MOD_VERIFICATION.download, Rva { dx11: 0x17987d0, vulkan: 0x1799840 }),
        ] {
            assert_eq!(game.only_match(site), game.offset(function));
        }
    }
}
