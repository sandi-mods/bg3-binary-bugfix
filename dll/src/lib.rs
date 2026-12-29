//! BinaryBugfix: fixes for engine bugs that game data cannot reach.
//!
//! Reactions that change an attack roll keep crit immunity and forced crits, and the new die hits or
//! misses on a natural 20 or 1 as a first roll does. Reactions that change a save run the rest of the
//! effect's condition again instead of reversing it. Items and scrolls cast with the highest class
//! stat. The combat log names the ability a spell save DC was rolled with.
//! Reaction attacks do not strike with the off-hand. Attacks without line of sight have disadvantage,
//! or advantage if the target is the one that cannot see, with texts in every language of the game.
//! Ignoring one kind of cloud does not let a character see through fog. An ignored surface has no
//! effect on a character who is also in another surface.
//! Disguised and Starry Form characters are shown in dialogs.
//! Thrown Finesse weapons roll to hit with Dexterity when it is higher than Strength.
//! Sneaking and invisible party members join a fight nearby, and stay hidden.
//! An action resource left over from a removed mod does not hide a character's other resources.
//! Hide Failed Perception Rolls also hides combat log lines of rolls with advantage or disadvantage.
//! It also hides failed passive Perception and Insight rolls in dialogs, in both logs and the popup.
//! The dice screen of a dialog roll shows every bonus, also after a slow frame.
//! Take All closes the window of a body that still has equipment which cannot be looted.
//! Undiscovered objects stay hidden while the game unloads.
//! A popup names the mod and line when a comment in a localization file is about to crash the game.
//! Another does the same for a syntax error in a script.
//! Any number of mods can extend the same stats entry. A popup tells when that would crash the game.
//! In character creation and level up, tooltips say when a spell recharges.
//! The UI can also tell there which spells to choose are rituals.
//! Level up starts with no subclass selected, so the player always chooses one.
//! When the game crashes, a report is saved. If we may be involved, the reporter opens to show it.
//!
//! The `dev-tools` feature adds hotkeys and investigation tools. build.ps1 builds without it.
#![allow(non_snake_case)] // the crate is named after the DLL it produces

mod active_mods;
mod added_texts;
mod attack_sight;
mod automatic_subscriptions;
mod bad_localization;
mod bad_script;
mod call_stack;
mod card_sequence;
#[cfg(feature = "dev-tools")]
mod card_sequence_trace;
mod cloud_sight;
mod crash_handler;
#[cfg(any(test, feature = "dev-tools"))]
mod crash_kinds;
mod crash_report;
mod crit_rules;
mod damage_dealt_back;
mod detour;
mod download_without_subscribing;
#[cfg(feature = "dev-tools")]
mod dev_tools;
mod earlier_subclass;
mod effect_conditions;
mod failed_dialog_rolls;
mod failed_roll_log;
mod file_message;
mod finesse_throws;
#[cfg(test)]
mod game_exe;
mod game_start;
mod game_string;
mod game_version;
mod hidden_join;
mod hidden_on_unload;
mod ignored_surfaces;
mod karmic_dialog_rolls;
mod level_up_without_subclass;
mod loaded_mods;
mod long_inheritance;
mod mod_path;
mod overrides;
mod package_file;
mod packages;
mod pattern;
#[cfg(feature = "dev-tools")]
mod polymorph_check;
mod polymorph_in_dialogs;
mod reaction_off_hand;
mod recharge_in_spell_picker;
mod ritual_in_spell_picker;
mod save_dc_log;
mod settings;
mod spell_ability;
mod spellbook_subclass;
mod startup_timing;
mod surface_on_surface;
#[cfg(feature = "dev-tools")]
mod status_prototype;
#[cfg(any(test, feature = "dev-tools"))]
#[cfg_attr(not(feature = "dev-tools"), allow(dead_code))]
mod symbols;
mod take_all;
mod task_dialog;
mod undefined_resources;
#[cfg(feature = "dev-tools")]
mod watch;
#[cfg_attr(not(feature = "dev-tools"), allow(dead_code))]
mod win;

use std::collections::VecDeque;
use std::ffi::c_void;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

static OUR_MODULE: OnceLock<usize> = OnceLock::new();

#[no_mangle]
pub extern "system" fn DllMain(module: win::Module, reason: u32, _reserved: *mut c_void) -> i32 {
    if reason == win::DLL_PROCESS_ATTACH {
        startup_timing::dll_loaded();
        // Work happens off the loader lock. A Module is a plain address, so it crosses threads.
        let module = module as usize;
        let _ = OUR_MODULE.set(module);
        std::thread::spawn(move || run(module as win::Module));
    }
    1
}

/// Native Mod Loader calls this before the game's own code starts.
///
/// With a loader that does not call it, the fixes that the game needs early have to win a race.
#[no_mangle]
pub extern "C" fn Init() {
    unsafe { game_start::wait_for_the_fixes(win::GetModuleHandleW(std::ptr::null()) as usize, warn_of_missing_fixes) };
}

fn warn_of_missing_fixes() {
    let Some(&module) = OUR_MODULE.get() else { return };
    let module = module as win::Module;
    log(module, "the fixes took too long to apply, so the game starts without waiting for the rest");
    let Some(log_file) = win::module_path(module).map(|dll| dll.with_extension("log")) else { return };
    let log_name = log_file.file_name().unwrap_or_default().to_string_lossy();
    let page = file_message::ISSUES_PAGE;
    let text = format!(
        "Binary Bugfix has not completed initialization within {} seconds. The game can continue and Binary Bugfix \
        will try to finish loading, but it may not load correctly.\n\n\
        A log is in the NativeMods folder:\n{log_name}\n\n\
        You can report this issue at:\n{page}\n\n\
        Baldur's Gate 3 will continue when this message is dismissed.",
        game_start::LONGEST_WAIT.as_secs()
    );
    let title = "Slow Binary Bugfix startup";
    if !(file_message::FileMessage { title, text: &text, file: &log_file, page }.show_error()) {
        win::show_error(title, &text);
    }
}

fn run(module: win::Module) {
    log(module, concat!("version ", env!("CARGO_PKG_VERSION"), " loaded"));
    let game_exe = unsafe { win::GetModuleHandleW(std::ptr::null()) };
    let base = game_exe as usize;
    let crash_handler = win::module_path(module)
        .and_then(|dll| Some(dll.parent()?.to_owned()))
        .and_then(|folder| crash_handler::Handler::install(crash_report::Environment::new(module, game_exe, folder)));
    log(module, if crash_handler.is_some() { "crash reports are on" } else { "crash reports could not be set up" });
    let settings_file = win::module_path(module).map(|dll| dll.with_extension("ini"));
    let (settings, messages) =
        settings_file.as_ref().map(|file| settings::Settings::read(file)).unwrap_or_default();
    for message in messages {
        log(module, &message);
    }
    startup_timing::wait_if_asked(win::module_path(module).as_deref());
    startup_timing::first("we start on the fixes");
    // First, because the game registers what the UI can see once, soon after it starts.
    let ritual_hooks = unsafe { ritual_in_spell_picker::Hooks::install(base as *mut u8, image_size(base) as usize) };
    startup_timing::first("the ritual hooks are in place");
    match &ritual_hooks {
        Some(hooks) => {
            let [choice, granted] = hooks.addresses().map(|address| address - base);
            log(module, &format!("spell picker ritual hooks at rva 0x{choice:x}, 0x{granted:x}"));
        }
        None => log(module, "spell picker ritual hooks: a function was not found, nothing patched"),
    }
    // Before the text hook, which gives the button its new text.
    let download_fix = settings.download_without_subscribing.then(|| unsafe {
        download_without_subscribing::Fix::install(base as *mut u8, image_size(base) as usize)
    });
    let download_fix = match download_fix {
        None => {
            log(module, "download without subscribing: turned off in the settings");
            None
        }
        Some(None) => {
            log(module, "download without subscribing: the code was not found, nothing patched");
            None
        }
        Some(Some(fix)) => {
            let [browser, verification] = fix.addresses().map(|address| address - base);
            log(module, &format!("download without subscribing at rva 0x{browser:x} and 0x{verification:x}"));
            Some(fix)
        }
    };
    // Early, because the game loads its texts early.
    let text_hook = unsafe { added_texts::Hook::install(base as *mut u8, image_size(base) as usize) };
    startup_timing::first("the text hook is in place");
    match &text_hook {
        Some(hook) => log(module, &format!("text hook at rva 0x{:x}", hook.address() - base)),
        None => log(module, "text hook: a function was not found, nothing patched"),
    }
    long_inheritance::SHOW_WARNING.store(settings.show_long_inheritance_warning, Ordering::Relaxed);
    if let Some(file) = &settings_file {
        let _ = long_inheritance::SETTINGS_FILE.set(file.clone());
    }
    let inheritance_hooks =
        unsafe { long_inheritance::Hooks::install(base as *mut u8, image_size(base) as usize) };
    startup_timing::first("the long inheritance hooks are in place");
    match &inheritance_hooks {
        Ok(hooks) => {
            let [file, definitions] = hooks.addresses().map(|address| address - base);
            log(module, &format!("long inheritance hooks at rva 0x{file:x}, 0x{definitions:x}"));
        }
        Err(reason) => log(module, &format!("long inheritance hooks: {reason}, nothing patched")),
    }
    match unsafe { packages::find_manager(base as *const u8, image_size(base) as usize) } {
        Some(manager) => log(module, &format!("package manager at rva 0x{:x}", manager - base)),
        None => log(module, "package manager: not found, messages do not name packages"),
    }
    match unsafe { loaded_mods::find_client(base as *const u8, image_size(base) as usize) } {
        Some(client) => log(module, &format!("game client at rva 0x{:x}", client - base)),
        None => log(module, "game client: not found, crash reports list the mods in modsettings.lsx"),
    }
    let bad_localization_hooks =
        unsafe { bad_localization::Hooks::install(base as *mut u8, image_size(base) as usize) };
    startup_timing::first("the bad localization hooks are in place");
    match &bad_localization_hooks {
        Some(hooks) => {
            let [file, element] = hooks.addresses().map(|address| address - base);
            log(module, &format!("bad localization hooks at rva 0x{file:x}, 0x{element:x}"));
        }
        None => log(module, "bad localization hooks: a site was not found, nothing patched"),
    }
    let bad_script_hooks = unsafe { bad_script::Hooks::install(base as *mut u8, image_size(base) as usize) };
    startup_timing::first("the bad script hooks are in place");
    match &bad_script_hooks {
        Some(hooks) => {
            let [compile, check] = hooks.addresses().map(|address| address - base);
            log(module, &format!("bad script hooks at rva 0x{compile:x}, 0x{check:x}"));
        }
        None => log(module, "bad script hooks: a site was not found, nothing patched"),
    }
    let game = unsafe { std::slice::from_raw_parts(base as *const u8, image_size(base) as usize) };
    log(module, &game_version::describe(game));
    let crit_hooks = unsafe { crit_rules::Hooks::install(base as *mut u8, image_size(base) as usize) };
    match &crit_hooks {
        Some(hooks) => {
            let [first, record, adjust] = hooks.addresses().map(|address| address - base);
            log(module, &format!("crit hooks at rva 0x{first:x}, 0x{record:x}, 0x{adjust:x}"));
        }
        None => log(module, "crit hooks: a function was not found, nothing patched"),
    }
    let effect_hooks = unsafe { effect_conditions::Hooks::install(base as *mut u8, image_size(base) as usize) };
    match &effect_hooks {
        Some(hooks) => {
            let [adjust, roll, read] = hooks.addresses().map(|address| address - base);
            log(module, &format!("effect condition hooks at rva 0x{adjust:x}, 0x{roll:x}, 0x{read:x}"));
        }
        None => log(module, "effect condition hooks: a function was not found, nothing patched"),
    }
    let spell_hook = unsafe { spell_ability::Hook::install(base as *mut u8, image_size(base) as usize) };
    match &spell_hook {
        Some(hook) => log(module, &format!("spellcasting stat hook at rva 0x{:x}", hook.address() - base)),
        None => log(module, "spellcasting stat hook: the function was not found, nothing patched"),
    }
    let save_dc_hooks = unsafe { save_dc_log::Hooks::install(base as *mut u8, image_size(base) as usize) };
    match &save_dc_hooks {
        Some(hooks) => {
            let [calculate, log_line] = hooks.addresses().map(|address| address - base);
            log(module, &format!("save DC log hooks at rva 0x{calculate:x}, 0x{log_line:x}"));
        }
        None => log(module, "save DC log hooks: a function was not found, nothing patched"),
    }
    let off_hand_hooks = unsafe { reaction_off_hand::Hooks::install(base as *mut u8, image_size(base) as usize) };
    match &off_hand_hooks {
        Some(hooks) => {
            let addresses: Vec<String> = hooks.addresses().map(|address| format!("0x{:x}", address - base)).collect();
            log(module, &format!("reaction off-hand hooks at rva {}", addresses.join(", ")));
        }
        None => log(module, "reaction off-hand hooks: a function was not found, nothing patched"),
    }
    let sight_hooks = unsafe { attack_sight::Hooks::install(base as *mut u8, image_size(base) as usize) };
    match &sight_hooks {
        Some(hooks) => log(module, &format!("attack sight hooks at rva 0x{:x}", hooks.address() - base)),
        None => log(module, "attack sight hooks: a function was not found, nothing patched"),
    }
    let cloud_hook = unsafe { cloud_sight::Hook::install(base as *mut u8, image_size(base) as usize) };
    match &cloud_hook {
        Some(hook) => log(module, &format!("cloud sight hook at rva 0x{:x}", hook.address() - base)),
        None => log(module, "cloud sight hook: the function was not found, nothing patched"),
    }
    let surface_hook = unsafe { ignored_surfaces::Hook::install(base as *mut u8, image_size(base) as usize) };
    match &surface_hook {
        Some(hook) => log(module, &format!("ignored surface hook at rva 0x{:x}", hook.address() - base)),
        None => log(module, "ignored surface hook: a function was not found, nothing patched"),
    }
    let new_surface_fix = unsafe { surface_on_surface::Fix::install(base as *mut u8, image_size(base) as usize) };
    match &new_surface_fix {
        Some(fix) => log(module, &format!("new surface fix at rva 0x{:x}", fix.address() - base)),
        None => log(module, "new surface fix: the code was not found, nothing patched"),
    }
    let damage_back_hook = unsafe { damage_dealt_back::Hook::install(base as *mut u8, image_size(base) as usize) };
    match &damage_back_hook {
        Some(hook) => log(module, &format!("damage dealt back hook at rva 0x{:x}", hook.address() - base)),
        None => log(module, "damage dealt back hook: the code was not found, nothing patched"),
    }
    let karmic_dice_fix = unsafe { karmic_dialog_rolls::Fix::install(base as *mut u8, image_size(base) as usize) };
    match &karmic_dice_fix {
        Some(fix) => log(module, &format!("karmic dice dialog fix at rva 0x{:x}", fix.address() - base)),
        None => log(module, "karmic dice dialog fix: the code was not found, nothing patched"),
    }
    let dialog_hook = unsafe { polymorph_in_dialogs::Hook::install(base as *mut u8, image_size(base) as usize) };
    match &dialog_hook {
        Some(hook) => log(module, &format!("polymorph dialog hook at rva 0x{:x}", hook.address() - base)),
        None => log(module, "polymorph dialog hook: the test was not found, nothing patched"),
    }
    let throw_hooks = unsafe { finesse_throws::Hooks::install(base as *mut u8, image_size(base) as usize) };
    match &throw_hooks {
        Some(hooks) => {
            let [roll, ability] = hooks.addresses().map(|address| address - base);
            log(module, &format!("finesse throw hooks at rva 0x{roll:x}, 0x{ability:x}"));
        }
        None => log(module, "finesse throw hooks: a function was not found, nothing patched"),
    }
    let join_hooks = unsafe { hidden_join::Hooks::install(base as *mut u8, image_size(base) as usize) };
    match &join_hooks {
        Some(hooks) => {
            let [position, verdict, search] = hooks.addresses().map(|address| address - base);
            log(module, &format!("hidden join hooks at rva 0x{position:x}, 0x{verdict:x}, 0x{search:x}"));
        }
        None => log(module, "hidden join hooks: a site was not found, nothing patched"),
    }
    let resource_fix = unsafe { undefined_resources::Fix::install(base as *mut u8, image_size(base) as usize) };
    match &resource_fix {
        Some(fix) => log(module, &format!("undefined resource fix at rva 0x{:x}", fix.address() - base)),
        None => log(module, "undefined resource fix: the lookup was not found, nothing patched"),
    }
    let roll_log_fix = unsafe { failed_roll_log::Fix::install(base as *mut u8, image_size(base) as usize) };
    match &roll_log_fix {
        Some(fix) => log(module, &format!("failed roll log fix at rva 0x{:x}", fix.address() - base)),
        None => log(module, "failed roll log fix: the check was not found, nothing patched"),
    }
    let dialog_popup_hook =
        unsafe { failed_dialog_rolls::PopupHook::install(base as *mut u8, image_size(base) as usize) };
    match &dialog_popup_hook {
        Some(hook) => log(module, &format!("failed dialog roll popup hook at rva 0x{:x}", hook.address() - base)),
        None => log(module, "failed dialog roll popup hook: the game's code was not found, nothing patched"),
    }
    let dialog_log_fix = unsafe { failed_dialog_rolls::LogFix::install(base as *mut u8, image_size(base) as usize) };
    match &dialog_log_fix {
        Some(fix) => log(module, &format!("failed dialog roll log fix at rva 0x{:x}", fix.address() - base)),
        None => log(module, "failed dialog roll log fix: the check was not found, nothing patched"),
    }
    let unload_hook = unsafe { hidden_on_unload::Hook::install(base as *mut u8, image_size(base) as usize) };
    match &unload_hook {
        Some(hook) => log(module, &format!("hidden on unload hook at rva 0x{:x}", hook.address() - base)),
        None => log(module, "hidden on unload hook: a site was not found, nothing patched"),
    }
    let card_hooks = unsafe { card_sequence::Hooks::install(base as *mut u8, image_size(base) as usize) };
    match &card_hooks {
        Some(hooks) => {
            let [play, changed] = hooks.addresses().map(|address| address - base);
            log(module, &format!("roll bonus card hooks at rva 0x{play:x}, 0x{changed:x}"));
        }
        None => log(module, "roll bonus card hooks: a function was not found, nothing patched"),
    }
    let take_all_fix = unsafe { take_all::Fix::install(base as *mut u8, image_size(base) as usize) };
    match &take_all_fix {
        Some(fix) => log(module, &format!("take all fix at rva 0x{:x}", fix.address() - base)),
        None => log(module, "take all fix: the loop was not found, nothing patched"),
    }
    let recharge_hook = unsafe { recharge_in_spell_picker::Hook::install(base as *mut u8, image_size(base) as usize) };
    match &recharge_hook {
        Some(hook) => {
            let [choice, feature] = hook.addresses().map(|address| address - base);
            log(module, &format!("spell picker recharge hooks at rva 0x{choice:x} and 0x{feature:x}"));
        }
        None => log(module, "spell picker recharge hooks: a call was not found, nothing patched"),
    }
    let subclass_hooks = settings.no_default_subclass.then(|| unsafe {
        level_up_without_subclass::Hooks::install(base as *mut u8, image_size(base) as usize)
    });
    let subclass_hooks = match subclass_hooks {
        None => {
            log(module, "level up subclass hooks: turned off in the settings");
            None
        }
        Some(None) => {
            log(module, "level up subclass hooks: a call was not found, nothing patched");
            None
        }
        Some(Some(hooks)) => {
            let addresses: Vec<String> = hooks.addresses().map(|address| format!("0x{:x}", address - base)).collect();
            log(module, &format!("level up subclass hooks at rva {}", addresses.join(", ")));
            Some(hooks)
        }
    };
    let earlier_subclass_hooks =
        unsafe { earlier_subclass::Hooks::install(base as *mut u8, image_size(base) as usize) };
    match &earlier_subclass_hooks {
        Some(hooks) => {
            let addresses: Vec<String> = hooks.addresses().map(|address| format!("0x{:x}", address - base)).collect();
            log(module, &format!("earlier subclass hooks at rva {}", addresses.join(", ")));
        }
        None => log(module, "earlier subclass hooks: the code was not found, nothing patched"),
    }
    let spellbook_hooks =
        unsafe { spellbook_subclass::Hooks::install(base as *mut u8, image_size(base) as usize) };
    match &spellbook_hooks {
        Some(hooks) => {
            let addresses: Vec<String> = hooks.addresses().map(|address| format!("0x{:x}", address - base)).collect();
            log(module, &format!("spellbook subclass hooks at rva {}", addresses.join(", ")));
        }
        None => log(module, "spellbook subclass hooks: the code was not found, nothing patched"),
    }
    let subscription_fix = settings.no_auto_subscriptions.then(|| unsafe {
        automatic_subscriptions::Fix::install(base as *mut u8, image_size(base) as usize)
    });
    let subscription_fix = match subscription_fix {
        None => {
            log(module, "automatic subscription fix: turned off in the settings");
            None
        }
        Some(None) => {
            log(module, "automatic subscription fix: the code was not found, nothing patched");
            None
        }
        Some(Some(fix)) => {
            let [first, second] = fix.addresses().map(|address| address - base);
            log(module, &format!("automatic subscription fix at rva 0x{first:x} and 0x{second:x}"));
            Some(fix)
        }
    };
    startup_timing::first("every fix is in place");
    game_start::fixes_are_in_place();
    if !game_start::game_waits() {
        log(module, "the game did not wait for the fixes");
    }
    // After the fixes, which have to be in place before the game needs them.
    if let Some(message) = settings_file.as_deref().and_then(settings::create_file) {
        log(module, &message);
    }
    #[cfg(feature = "dev-tools")]
    let mut dev_tools = dev_tools::DevTools::start(module, base);

    let unload_request = named_event("Local\\BinaryBugfixUnload");
    let mut rolls_seen = (0, 0, 0);
    let mut left_out_seen = 0;
    let mut blocked_logged = false;
    let mut left_out_surface_logged = false;
    let mut recharge_logged = false;
    let mut subclass_logged = false;
    let mut earlier_subclass_logged = false;
    let mut spellbook_logged = false;
    let mut new_surface_logged = false;
    let mut damage_back_logged = false;
    let mut karmic_dice_logged = false;
    let mut visibility_seen = (0, 0);
    let mut popups_seen = (0, 0);
    let mut texts_added_seen = 0;
    let mut started_over_seen = 0;
    let mut ignored_items_seen = 0;
    loop {
        std::thread::sleep(Duration::from_millis(50));
        if let Some(crash_handler) = &crash_handler {
            crash_handler.stay_first();
        }

        let queues = [
            &bad_localization::EVENTS,
            &bad_script::EVENTS,
            &crit_rules::EVENTS,
            &effect_conditions::EVENTS,
            &long_inheritance::EVENTS,
            &ritual_in_spell_picker::EVENTS,
            &spell_ability::EVENTS,
            &startup_timing::EVENTS,
        ];
        for queue in queues {
            let events = queue.lock().map(|mut events| std::mem::take(&mut *events));
            for event in events.unwrap_or_default() {
                log(module, &event);
            }
        }

        let rolls = (
            crit_rules::FILED.load(Ordering::Relaxed),
            crit_rules::ADJUSTED.load(Ordering::Relaxed),
            crit_rules::CORRECTED.load(Ordering::Relaxed),
        );
        if rolls != rolls_seen {
            let (filed, adjusted, corrected) = rolls;
            log(module, &format!("{filed} attacks with a crit rule, {adjusted} rolls adjusted, {corrected} corrected"));
            rolls_seen = rolls;
        }

        let texts_added = added_texts::TIMES_ADDED.load(Ordering::Relaxed);
        if texts_added != texts_added_seen {
            log(module, &format!("our texts offered to the game {texts_added} times"));
            texts_added_seen = texts_added;
        }

        let left_out = reaction_off_hand::LEFT_OUT.load(Ordering::Relaxed);
        if left_out != left_out_seen {
            log(module, &format!("dual wield toggle ignored for a reaction, {left_out} checks so far"));
            left_out_seen = left_out;
        }

        if !blocked_logged && attack_sight::HAS_BLOCKED.load(Ordering::Relaxed) {
            log(module, "first attack or preview without line of sight");
            blocked_logged = true;
        }

        if !left_out_surface_logged && ignored_surfaces::HAS_LEFT_OUT.load(Ordering::Relaxed) {
            log(module, "first ignored surface left out beside another surface");
            left_out_surface_logged = true;
        }

        if !new_surface_logged && surface_on_surface::HAS_KEPT.load(Ordering::Relaxed) {
            log(module, "first new surface acted at once on a character in another surface");
            new_surface_logged = true;
        }

        if !damage_back_logged && damage_dealt_back::HAS_CHANGED.load(Ordering::Relaxed) {
            log(module, "first damage dealt back to an attacker without their attack or critical hit");
            damage_back_logged = true;
        }

        if !karmic_dice_logged && karmic_dialog_rolls::HAS_CHANGED.load(Ordering::Relaxed) {
            log(module, "first dialog roll against oneself that karmic dice treat as one to succeed");
            karmic_dice_logged = true;
        }

        if !recharge_logged && recharge_in_spell_picker::HAS_FILLED_IN.load(Ordering::Relaxed) {
            log(module, "first recharge added to the tooltip of a spell at level up");
            recharge_logged = true;
        }

        if !subclass_logged && level_up_without_subclass::HAS_LEFT_EMPTY.load(Ordering::Relaxed) {
            log(module, "first level up without a selected subclass");
            subclass_logged = true;
        }

        if !earlier_subclass_logged && earlier_subclass::HAS_LISTED_EARLIER.load(Ordering::Relaxed) {
            log(module, "first earlier subclass listed with its class at level up");
            earlier_subclass_logged = true;
        }

        if !spellbook_logged && spellbook_subclass::HAS_LISTED_WITH_CLASS.load(Ordering::Relaxed) {
            log(module, "first grant of another subclass listed with its class in the spellbook");
            spellbook_logged = true;
        }

        let visibility = (
            hidden_on_unload::KEPT_HIDDEN.load(Ordering::Relaxed),
            hidden_on_unload::SHOWN_IN_STATES.load(Ordering::Relaxed),
        );
        if visibility != visibility_seen {
            let (kept_hidden, shown_in) = visibility;
            log(module, &format!("{kept_hidden} kept hidden in unloads, others shown in game states {shown_in:#x}"));
            visibility_seen = visibility;
        }

        let popups = (
            failed_dialog_rolls::HIDDEN_POPUPS.load(Ordering::Relaxed),
            failed_dialog_rolls::OTHER_POPUPS.load(Ordering::Relaxed),
        );
        if popups != popups_seen {
            let (hidden, others) = popups;
            let skill = failed_dialog_rolls::LAST_SKILL.load(Ordering::Relaxed);
            log(module, &format!("dialog roll popups: {hidden} hidden, {others} others, last skill {skill}"));
            popups_seen = popups;
        }

        let started_over = card_sequence::STARTED_OVER.load(Ordering::Relaxed);
        if started_over != started_over_seen {
            log(module, &format!("bonus cards that were missed are shown, {started_over} times so far"));
            started_over_seen = started_over;
        }

        let ignored_items = take_all::IGNORED.load(Ordering::Relaxed);
        if ignored_items != ignored_items_seen {
            log(module, &format!("take all ignored items that the window does not show, {ignored_items} so far"));
            ignored_items_seen = ignored_items;
        }

        #[cfg(feature = "dev-tools")]
        if dev_tools.poll() {
            break;
        }
        if unsafe { win::WaitForSingleObject(unload_request, 0) } == 0 {
            break;
        }
    }
    unsafe { win::CloseHandle(unload_request) };
    if let Some(hook) = &text_hook {
        hook.remove();
    }
    if let Ok(hooks) = &inheritance_hooks {
        hooks.remove();
    }
    if let Some(hooks) = &bad_localization_hooks {
        hooks.remove();
    }
    if let Some(hooks) = &bad_script_hooks {
        hooks.remove();
    }
    if let Some(hooks) = &crit_hooks {
        hooks.remove();
    }
    if let Some(hooks) = &effect_hooks {
        hooks.remove();
    }
    if let Some(hook) = &spell_hook {
        hook.remove();
    }
    if let Some(hooks) = &save_dc_hooks {
        hooks.remove();
    }
    if let Some(hooks) = &off_hand_hooks {
        hooks.remove();
    }
    if let Some(hooks) = &sight_hooks {
        hooks.remove();
    }
    if let Some(hook) = &cloud_hook {
        hook.remove();
    }
    if let Some(hook) = &surface_hook {
        hook.remove();
    }
    if let Some(hook) = &dialog_hook {
        hook.remove();
    }
    if let Some(hooks) = &throw_hooks {
        hooks.remove();
    }
    if let Some(hooks) = &join_hooks {
        hooks.remove();
    }
    if let Some(fix) = &resource_fix {
        fix.remove();
    }
    if let Some(fix) = &roll_log_fix {
        fix.remove();
    }
    if let Some(fix) = &dialog_log_fix {
        fix.remove();
    }
    if let Some(hook) = &dialog_popup_hook {
        hook.remove();
    }
    if let Some(hook) = &unload_hook {
        hook.remove();
    }
    if let Some(hooks) = &card_hooks {
        hooks.remove();
    }
    if let Some(fix) = &take_all_fix {
        fix.remove();
    }
    if let Some(hooks) = &ritual_hooks {
        hooks.remove();
    }
    if let Some(hook) = &recharge_hook {
        hook.remove();
    }
    if let Some(hooks) = &subclass_hooks {
        hooks.remove();
    }
    if let Some(hooks) = &earlier_subclass_hooks {
        hooks.remove();
    }
    if let Some(hooks) = &spellbook_hooks {
        hooks.remove();
    }
    if let Some(fix) = &subscription_fix {
        fix.remove();
    }
    if let Some(fix) = &download_fix {
        fix.remove();
    }
    if let Some(fix) = &new_surface_fix {
        fix.remove();
    }
    if let Some(hook) = &damage_back_hook {
        hook.remove();
    }
    if let Some(fix) = &karmic_dice_fix {
        fix.remove();
    }
    #[cfg(feature = "dev-tools")]
    dev_tools.stop();
    std::thread::sleep(Duration::from_millis(200)); // let a hook already running finish
    if let Some(crash_handler) = crash_handler {
        crash_handler.remove();
    }
    long_inheritance::wait_until_popups_are_closed();
    log(module, "unloading");
    unsafe { win::FreeLibraryAndExitThread(module, 0) }
}

/// An event that resets itself once seen, for `unload.ps1` to set.
fn named_event(name: &str) -> win::Handle {
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    unsafe { win::CreateEventW(std::ptr::null(), 0, 0, wide.as_ptr()) }
}

fn image_size(base: usize) -> u64 {
    let pe_header = win::read::<u32>(base + 0x3c).unwrap_or(0) as usize;
    u64::from(win::read::<u32>(base + pe_header + 24 + 56).unwrap_or(0))
}

/// The last lines of the log from this session, for crash reports.
static SESSION_LOG: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
const SESSION_LOG_LINES: usize = 40;

fn session_log() -> Vec<String> {
    SESSION_LOG.try_lock().map(|lines| lines.iter().cloned().collect()).unwrap_or_default()
}

/// Appends a line to BinaryBugfix.log beside the DLL.
fn log(module: win::Module, line: &str) {
    if let Ok(mut lines) = SESSION_LOG.try_lock() {
        if lines.len() == SESSION_LOG_LINES {
            lines.pop_front();
        }
        lines.push_back(line.to_owned());
    }
    // Kept, because asking Windows has to wait while another DLL is being loaded.
    static LOG_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
    let log_path = LOG_PATH.get_or_init(|| Some(win::module_path(module)?.with_extension("log")));
    let Some(log_path) = log_path else { return };
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(log_path) {
        let _ = writeln!(file, "{line}{}", startup_timing::stamp());
    }
}
