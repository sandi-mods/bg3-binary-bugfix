//! The report that the DLL saved, and the text that would be sent.
//!
//! A line that starts with `[` starts a section. Where we do not choose the text, such as in `[mods]` and
//! `[comment]`, a line that would start with `[` has a space in front.

const FORMAT_NAME: &str = "BinaryBugfixCrashReport ";
/// The server refuses longer ones.
pub const LONGEST_REPORT: usize = 65_536;

pub struct Report {
    first_line: String,
    sections: Vec<Section>,
}

#[derive(Clone)]
struct Section {
    name: String,
    lines: Vec<String>,
}

/// What the player has chosen to send.
pub struct Choices {
    pub dlls: bool,
    pub log: bool,
    pub mods: bool,
    pub comment: String,
    /// How the player can be contacted. Only sent, never saved.
    pub contact: String,
}

impl Report {
    pub fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let first_line = lines.next().filter(|line| line.starts_with(FORMAT_NAME))?.to_owned();
        let mut sections: Vec<Section> = Vec::new();
        for line in lines {
            if let Some(name) = line.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
                sections.push(Section { name: name.to_owned(), lines: Vec::new() });
            } else {
                sections.last_mut()?.lines.push(line.to_owned());
            }
        }
        sections.iter().any(|section| section.name == "crash").then_some(Self { first_line, sections })
    }

    /// What happened, for the player.
    pub fn headline(&self) -> &'static str {
        let crash = self.sections.iter().find(|section| section.name == "crash");
        let value = |field: &str| crash.and_then(|crash| crash.lines.iter().find_map(|line| line.strip_prefix(field)));
        match value("involvement: ") {
            Some("cause") if value("error_code: ") == Some("panic") => {
                "The game has crashed because of an error in Binary Bugfix."
            }
            Some("cause") => {
                "The game has crashed while running code from Binary Bugfix. This is probably an error in Binary Bugfix."
            }
            Some("possible") => "The game crashed in a way that might have been caused by Binary Bugfix.",
            _ => "The game has crashed. The cause may be the game or a mod.",
        }
    }

    /// The text to send, with only what the player has chosen. Shortened if the server would refuse it.
    pub fn text(&self, choices: &Choices) -> String {
        let is_chosen = |section: &&Section| match section.name.as_str() {
            "dlls" => choices.dlls,
            "log" => choices.log,
            "mods" | "modsettings" | "overrides" => choices.mods,
            _ => true,
        };
        let mut sections: Vec<_> = self.sections.iter().filter(is_chosen).cloned().collect();
        let mut add = |name: &str, lines: Vec<String>| {
            if !lines.is_empty() {
                sections.push(Section { name: name.to_owned(), lines });
            }
        };
        add("comment", free_text(&choices.comment));
        add("contact", free_text(&choices.contact));

        let excess = self.size(&sections).saturating_sub(LONGEST_REPORT);
        let excess = remove_lines(&mut sections, "log", End::First, excess);
        let excess = remove_lines(&mut sections, "mods", End::Last, excess);
        let excess = remove_lines(&mut sections, "modsettings", End::Last, excess);
        let excess = remove_lines(&mut sections, "overrides", End::Last, excess);
        remove_lines(&mut sections, "dlls", End::Last, excess);

        let mut text = format!("{}\n", self.first_line);
        for section in &sections {
            text += &format!("[{}]\n", section.name);
            for line in &section.lines {
                text += line;
                text.push('\n');
            }
        }
        text
    }

    fn size(&self, sections: &[Section]) -> usize {
        let size_of_section = |section: &Section| section.name.len() + 3 + section.lines.iter().map(|line| line.len() + 1).sum::<usize>();
        self.first_line.len() + 1 + sections.iter().map(size_of_section).sum::<usize>()
    }
}

fn free_text(text: &str) -> Vec<String> {
    let space = |line: &str| if line.starts_with('[') { " " } else { "" };
    text.trim().lines().map(|line| format!("{}{line}", space(line))).collect()
}

enum End {
    First,
    Last,
}

/// Removes lines until `excess` bytes are gone. Returns how many are still too many.
fn remove_lines(sections: &mut [Section], name: &str, end: End, mut excess: usize) -> usize {
    let Some(section) = sections.iter_mut().find(|section| section.name == name) else { return excess };
    while excess > 0 && !section.lines.is_empty() {
        let line = match end {
            End::First => section.lines.remove(0),
            End::Last => section.lines.pop().unwrap_or_default(),
        };
        excess = excess.saturating_sub(line.len() + 1);
    }
    excess
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAVED: &str = "BinaryBugfixCrashReport 1\n[crash]\ninvolvement: possible\n[stack]\nx.dll+0x1\n\
        [dlls]\n [odd] name.dll - 5\n[log]\nfirst\nlast\n[from_a_newer_dll]\nkept\n";

    fn choices(dlls: bool, log: bool) -> Choices {
        Choices { dlls, log, mods: true, comment: String::new(), contact: String::new() }
    }

    #[test]
    fn everything_chosen_sends_the_saved_report_unchanged() {
        assert_eq!(Report::parse(SAVED).unwrap().text(&choices(true, true)), SAVED);
    }

    #[test]
    fn what_is_not_chosen_is_left_out() {
        let text = Report::parse(SAVED).unwrap().text(&choices(false, false));
        assert!(!text.contains("dlls") && !text.contains("name.dll"), "{text}");
        assert!(!text.contains("[log]") && !text.contains("first"), "{text}");
        assert!(text.contains("x.dll+0x1") && text.contains("[from_a_newer_dll]\nkept\n"), "{text}");
    }

    #[test]
    fn what_the_player_writes_is_added_and_cannot_start_a_section() {
        let comment = "\r\n[crash]\r\n\r\ntalking to Gale \r\n".to_owned();
        let contact = " [gale] on Discord ".to_owned();
        let text = Report::parse(SAVED).unwrap().text(&Choices { comment, contact, ..choices(true, true) });
        let added = "kept\n[comment]\n [crash]\n\ntalking to Gale\n[contact]\n [gale] on Discord\n";
        assert!(text.ends_with(added), "{text}");
    }

    #[test]
    fn mods_are_only_sent_if_chosen() {
        let with_mods = format!("{SAVED}[mods]\nSome Mod 1.0.0.0\n[overrides]\n [a].pak: Public/Shared 1\n");
        let report = Report::parse(&with_mods).unwrap();
        assert_eq!(report.text(&choices(true, true)), with_mods);
        assert_eq!(report.text(&Choices { mods: false, ..choices(true, true) }), SAVED);

        let from_settings = Report::parse(&with_mods.replace("[mods]", "[modsettings]")).unwrap();
        assert_eq!(from_settings.text(&Choices { mods: false, ..choices(true, true) }), SAVED);
    }

    #[test]
    fn a_long_report_loses_its_oldest_log_lines_first() {
        let log: String = (0..5000).map(|number| format!("line {number} of the log\n")).collect();
        let report = Report::parse(&SAVED.replace("first\n", &log)).unwrap();
        let text = report.text(&choices(true, true));
        assert!(text.len() <= LONGEST_REPORT && text.len() > LONGEST_REPORT - 100, "{}", text.len());
        assert!(!text.contains("\nline 0 of") && text.contains("\nline 4999 of") && text.contains("name.dll"));
    }

    #[test]
    fn a_long_list_of_mods_is_shortened_too() {
        let names = |what: &str, count: usize| (0..count).map(|number| format!("Some long name of {what} {number} \n")).collect::<String>();
        let text_with = |active: usize, overrides: usize| {
            let saved = format!("{SAVED}[mods]\n{}[overrides]\n{}", names("a mod", active), names("a package", overrides));
            Report::parse(&saved).unwrap().text(&choices(true, true))
        };
        let text = text_with(3000, 100);
        assert!(text.len() <= LONGEST_REPORT && text.contains("of a mod 0 ") && text.contains("of a package 99 "));
        let text = text_with(3000, 3000);
        assert!(text.len() <= LONGEST_REPORT && text.contains("of a package 0 ") && text.contains("name.dll"));
    }

    #[test]
    fn the_headline_says_how_sure_we_are() {
        let headline = |involvement: &str| Report::parse(&SAVED.replace("possible", involvement)).unwrap().headline();
        assert!(headline("cause").contains("probably an error in Binary Bugfix"));
        assert!(headline("cause\nerror_code: panic").contains("because of an error in Binary Bugfix"));
        assert!(headline("possible").contains("might have been caused by Binary Bugfix"));
        assert!(!headline("not_seen").contains("Binary Bugfix"));
    }

    #[test]
    fn other_files_are_not_reports() {
        for text in ["", "some log\n[crash]\n", "BinaryBugfixCrashReport 1\n", "BinaryBugfixCrashReport 1\nstray\n[crash]\n"] {
            assert!(Report::parse(text).is_none(), "{text}");
        }
    }
}
