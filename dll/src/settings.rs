//! The player's settings, from BinaryBugfix.ini beside the DLL. They are read once, when the game starts.
//!
//! Each line is a name and a value: 1, true, on or yes, and 0, false, off or no, in upper or lower case.
//! A line that starts with `;` or `#` is a comment.
//! Without the file, or without a line for a setting, the default applies. All of them are on by default.

use std::io::{ErrorKind, Write};
use std::path::Path;

/// Every setting is commented out, so that the file only holds what the player chose.
const NEW_FILE: &str = "\
; Settings for Binary Bugfix. They are read on game start.
; To change a setting, remove the ';' in front of it.

; No subclass is selected by default when levelling up. Default: on
; NoDefaultSubclass = on

; Stop the game from automatically subscribing to installed mods found on mod.io. Default: on
; NoAutoSubscriptions = on

; Don't subscribe to mods when downloading them from the in-game mod browser. Default: on
; DownloadWithoutSubscribing = on

; Show a message when mods extend a stats entry more times than the game supports. Default: on
; ShowLongInheritanceWarning = on
";

#[derive(Debug, PartialEq)]
pub struct Settings {
    pub no_default_subclass: bool,
    pub no_auto_subscriptions: bool,
    pub download_without_subscribing: bool,
    pub show_long_inheritance_warning: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            no_default_subclass: true,
            no_auto_subscriptions: true,
            download_without_subscribing: true,
            show_long_inheritance_warning: true,
        }
    }
}

impl Settings {
    /// Also gives lines for the log.
    pub fn read(file: &Path) -> (Self, Vec<String>) {
        match std::fs::read_to_string(file) {
            Ok(contents) => Self::parse(&contents),
            Err(error) if error.kind() == ErrorKind::NotFound => (Self::default(), Vec::new()),
            Err(error) => (Self::default(), vec![format!("settings could not be read, defaults apply: {error}")]),
        }
    }

    fn parse(contents: &str) -> (Self, Vec<String>) {
        let mut settings = Self::default();
        let mut messages = Vec::new();
        let without_byte_order_mark = contents.trim_start_matches('\u{feff}');
        for line in without_byte_order_mark.lines().map(str::trim) {
            if line.is_empty() || line.starts_with([';', '#', '[']) {
                continue;
            }
            messages.push(match settings.apply(line) {
                Ok(()) => format!("setting: {line}"),
                Err(problem) => format!("setting ignored, {problem}: {line}"),
            });
        }
        (settings, messages)
    }

    fn apply(&mut self, line: &str) -> Result<(), &'static str> {
        let (name, value) = line.split_once('=').ok_or("no \"=\"")?;
        let setting = match name.trim().to_ascii_lowercase().as_str() {
            "nodefaultsubclass" => &mut self.no_default_subclass,
            "noautosubscriptions" => &mut self.no_auto_subscriptions,
            "downloadwithoutsubscribing" => &mut self.download_without_subscribing,
            "showlonginheritancewarning" => &mut self.show_long_inheritance_warning,
            _ => return Err("unknown name"),
        };
        *setting = match value.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "on" | "yes" => true,
            "0" | "false" | "off" | "no" => false,
            _ => return Err("the value is not on or off"),
        };
        Ok(())
    }
}

/// Writes a file that lists the settings, unless there is a file already. Gives a line for the log if it did.
pub fn create_file(file: &Path) -> Option<String> {
    let written = std::fs::File::create_new(file)
        .and_then(|mut new_file| new_file.write_all(NEW_FILE.replace('\n', "\r\n").as_bytes()));
    match written {
        Ok(()) => Some("created the settings file".to_owned()),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => None,
        Err(error) => Some(format!("the settings file could not be created: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_ON: Settings = Settings {
        no_default_subclass: true,
        no_auto_subscriptions: true,
        download_without_subscribing: true,
        show_long_inheritance_warning: true,
    };

    fn is_on(contents: &str) -> bool {
        Settings::parse(contents).0.no_default_subclass
    }

    #[test]
    fn a_setting_can_be_turned_off_and_on() {
        assert!(!is_on("NoDefaultSubclass = 0"));
        assert!(!is_on("\u{feff}; comment\r\n[Settings]\r\n\r\nnodefaultsubclass=false\r\n"));
        for value in ["0", "false", "False", "off", "Off", "no", "No"] {
            assert!(!is_on(&format!("NoDefaultSubclass = {value}")), "{value}");
        }
        for value in ["1", "true", "True", "on", "On", "yes", "Yes"] {
            assert!(is_on(&format!("NoDefaultSubclass = 0\nNoDefaultSubclass = {value}")), "{value}");
        }
    }

    #[test]
    fn each_setting_has_its_own_name() {
        let off = |name: &str| Settings::parse(&format!("{name} = off")).0;
        assert_eq!(off("NoDefaultSubclass"), Settings { no_default_subclass: false, ..ALL_ON });
        assert_eq!(off("NoAutoSubscriptions"), Settings { no_auto_subscriptions: false, ..ALL_ON });
        assert_eq!(off("DownloadWithoutSubscribing"), Settings { download_without_subscribing: false, ..ALL_ON });
        assert_eq!(off("ShowLongInheritanceWarning"), Settings { show_long_inheritance_warning: false, ..ALL_ON });
    }

    #[test]
    fn a_line_with_a_mistake_is_logged_and_changes_nothing() {
        for (line, problem) in [
            ("NoDefaultSubclas = 0", "unknown name"),
            ("NoDefaultSubclass = 2", "the value is not on or off"),
            ("NoDefaultSubclass 0", "no \"=\""),
        ] {
            let expected = format!("setting ignored, {problem}: {line}");
            assert_eq!(Settings::parse(line), (Settings::default(), vec![expected]));
        }
    }

    #[test]
    fn everything_is_on_without_the_file() {
        assert_eq!(Settings::read(Path::new("there is no such file.ini")), (ALL_ON, Vec::new()));
    }

    #[test]
    fn the_new_file_shows_the_defaults_and_changes_nothing() {
        assert_eq!(Settings::parse(NEW_FILE), (Settings::default(), Vec::new()));
        let setting_lines: Vec<_> = NEW_FILE.lines().filter(|line| line.contains('=')).collect();
        assert_eq!(setting_lines.len(), 4);
        for line in setting_lines {
            let without_semicolon = line.trim_start_matches("; ");
            let expected = vec![format!("setting: {without_semicolon}")];
            assert_eq!(Settings::parse(without_semicolon), (Settings::default(), expected));
        }
    }

    #[test]
    fn a_file_is_created_only_if_there_is_none() {
        let file = std::env::temp_dir().join(format!("binary-bugfix-settings-{}.ini", std::process::id()));
        let first_message = create_file(&file);
        let created = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, "NoDefaultSubclass = no").unwrap();
        let second_message = create_file(&file);
        let kept = std::fs::read_to_string(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(first_message.as_deref(), Some("created the settings file"));
        assert_eq!(created.replace("\r\n", "\n"), NEW_FILE);
        assert_eq!((second_message, kept.as_str()), (None, "NoDefaultSubclass = no"));
    }
}
