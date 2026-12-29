//! The reporter's window, and a second one that shows the report as it would be sent.

use crate::report::{Choices, Report};
use crate::send::{self, Outcome};
use crate::win::{self, Handle};
use std::cell::{Cell, OnceCell};
use std::path::PathBuf;
use std::ptr::null_mut;

const WINDOW_CLASS: &str = "BinaryBugfixReporter";
const VIEWER_CLASS: &str = "BinaryBugfixReportViewer";
const RELEASES_PAGE: &str = "https://github.com/sandi-mods/bg3-binary-bugfix/releases/latest";

/// Where the DLL saves reports, in the game's `bin` folder.
const REPORTS_FOLDER: &str = "NativeMods/BinaryBugfixReports";

/// `long` points to a boxed Outcome.
const SENDING_ENDED: u32 = win::WM_APP;

const COMMENT: usize = 100;
const DLLS: usize = 101;
const LOG: usize = 102;
const MODS: usize = 103;
const VIEW: usize = 104;
const SEND: usize = 105;
const DOWNLOAD: usize = 106;
const CONTACT: usize = 107;
const COPY_PATH: usize = 108;
const SHOW_IN_FOLDER: usize = 109;
const COPY_NUMBER: usize = 110;

const WIDTH: i32 = 540;
const MARGIN: i32 = 16;
const GAP: i32 = 8;
const BUTTON_WIDTH: i32 = 120;
const ICON_BUTTON_SIZE: i32 = 26;
const COPY_ICON: &str = "\u{E8C8}";
const TICK_ICON: &str = "\u{E73E}";
const FOLDER_ICON: &str = "\u{ED25}";
const LONGEST_COMMENT: usize = 2000;
const LONGEST_CONTACT: usize = 200;

const CHOICE: &str =
    "You can send a report to Binary Bugfix to help fix the issue, or close this window to do nothing.";
const ALWAYS_SENT: [&str; 2] = ["Crash details", "Versions of Windows, Baldur's Gate 3, and Binary Bugfix"];

struct ReportWindow {
    report: Report,
    path: PathBuf,
    file_name: String,
    window: Handle,
    copy_path: Handle,
    comment: Handle,
    contact: Handle,
    dlls: Handle,
    log: Handle,
    mods: Handle,
    status: Handle,
    send: Handle,
    download: Handle,
    close: Handle,
    viewer: Handle,
    viewer_text: Handle,
    font: Handle,
    /// Where the status is in the window.
    status_y: i32,
    is_sending: Cell<bool>,
    /// Known once the report has been sent.
    number: OnceCell<ReportNumber>,
}

struct ReportNumber {
    number: String,
    copy: Handle,
}

/// Returns when the player has closed the window.
pub fn show(report: Report, path: PathBuf) {
    win::register_class(WINDOW_CLASS, on_message);
    win::register_class(VIEWER_CLASS, on_viewer_message);
    let window = ReportWindow::create(report, path);
    win::set_data(window.window, &window);
    win::set_visible(window.window, true);
    unsafe {
        win::SetForegroundWindow(window.window);
        win::SetFocus(window.comment);
    }
    win::run_message_loop();
}

/// Adds controls below each other.
struct Layout {
    parent: Handle,
    font: Handle,
    y: i32,
}

impl Layout {
    fn text(&mut self, text: &str, font: Handle) -> Handle {
        let height = win::text_height(text, font, inner_width());
        self.add("STATIC", text, win::SS_NOPREFIX, 0, height, 0, font)
    }

    /// Returns the buttons, which are right after the text. The text has to fit on one line.
    fn text_with_icon_buttons<const N: usize>(&mut self, text: &str, icons_and_ids: [(&str, usize); N]) -> [Handle; N] {
        let size = win::scaled(ICON_BUTTON_SIZE);
        let left = win::scaled(MARGIN);
        let (text_width, text_height) = win::text_size(text, self.font, inner_width());
        let text_area = [left, self.y + (size - text_height) / 2, text_width, text_height];
        win::create_control(self.parent, "STATIC", text, win::SS_NOPREFIX, 0, text_area, 0, self.font);

        let icon_font = win::message_font(false, Some("Segoe MDL2 Assets"));
        let mut button_left = left + text_width + win::scaled(GAP);
        let buttons = icons_and_ids.map(|(icon, id)| {
            let area = [button_left, self.y, size, size];
            button_left += size + win::scaled(4);
            win::create_control(self.parent, "BUTTON", icon, win::WS_TABSTOP, 0, area, id, icon_font)
        });
        self.y += size + win::scaled(GAP);
        buttons
    }

    fn checkbox(&mut self, text: &str, id: usize, is_ticked: bool) -> Handle {
        let style = win::BS_AUTOCHECKBOX | win::WS_TABSTOP;
        let height = win::text_height(text, self.font, inner_width()) + win::scaled(4);
        let checkbox = self.add("BUTTON", text, style, 0, height, id, self.font);
        self.y -= win::scaled(4); // the boxes belong together
        unsafe { win::SendMessageW(checkbox, win::BM_SETCHECK, is_ticked.into(), 0) };
        checkbox
    }

    fn add(&mut self, class: &str, text: &str, style: u32, extended_style: u32, height: i32, id: usize, font: Handle) -> Handle {
        let area = [win::scaled(MARGIN), self.y, inner_width(), height];
        self.y += height + win::scaled(GAP);
        win::create_control(self.parent, class, text, style, extended_style, area, id, font)
    }
}

fn inner_width() -> i32 {
    win::scaled(WIDTH - 2 * MARGIN)
}

impl ReportWindow {
    fn create(report: Report, path: PathBuf) -> Self {
        let font = win::message_font(false, None);
        // The height is set at the end, when it is known.
        let parent = win::create_window(WINDOW_CLASS, crate::TITLE, win::FIXED_WINDOW, null_mut(), win::scaled(WIDTH), 0);
        let mut layout = Layout { parent, font, y: win::scaled(MARGIN) };

        layout.text(report.headline(), win::message_font(true, None));
        layout.y += win::scaled(GAP);
        let file_name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        layout.text("A crash report has been written to:", font);
        layout.y -= win::scaled(GAP); // the path belongs to it
        let shown_path = format!(".../{REPORTS_FOLDER}/{file_name}");
        let path_buttons = [(COPY_ICON, COPY_PATH), (FOLDER_ICON, SHOW_IN_FOLDER)];
        let [copy_path, _] = layout.text_with_icon_buttons(&shown_path, path_buttons);
        layout.y += win::scaled(2 * GAP);
        layout.text(CHOICE, win::message_font(true, None));
        layout.y += win::scaled(GAP);

        layout.text("(Optional) - What led up to the crash?", font);
        let comment_style =
            win::ES_MULTILINE | win::ES_AUTOVSCROLL | win::ES_WANTRETURN | win::WS_VSCROLL | win::WS_TABSTOP;
        let comment = layout.add("EDIT", "", comment_style, win::WS_EX_CLIENTEDGE, win::scaled(72), COMMENT, font);
        unsafe { win::SendMessageW(comment, win::EM_SETLIMITTEXT, LONGEST_COMMENT, 0) };
        layout.y += win::scaled(GAP);

        layout.text("(Optional) - Can I contact you about the crash?", font);
        let contact_style = win::ES_AUTOHSCROLL | win::WS_TABSTOP;
        let contact = layout.add("EDIT", "", contact_style, win::WS_EX_CLIENTEDGE, win::scaled(24), CONTACT, font);
        unsafe { win::SendMessageW(contact, win::EM_SETLIMITTEXT, LONGEST_CONTACT, 0) };
        win::set_hint(contact, "A Nexus or Discord username, email address, etc.");
        layout.y += win::scaled(GAP);

        layout.text("Include in the report:", font);
        for text in ALWAYS_SENT {
            let checkbox = layout.checkbox(text, 0, true);
            unsafe { win::EnableWindow(checkbox, 0) };
        }
        let dlls = layout.checkbox("The DLLs that were loaded, including native mods", DLLS, true);
        let mods = layout.checkbox("A list of your active mods and override mods", MODS, false);
        let log = layout.checkbox("Recent lines of the Binary Bugfix log", LOG, true);
        layout.y += win::scaled(GAP);

        let status_y = layout.y;
        let status_height = 3 * win::text_height("X", font, inner_width());
        let status = layout.add("STATIC", "", win::SS_NOPREFIX, 0, status_height, 0, font);

        let button = |text: &str, id: usize, style: u32, x: i32| {
            let area = [win::scaled(x), layout.y, win::scaled(BUTTON_WIDTH), win::scaled(28)];
            win::create_control(parent, "BUTTON", text, style | win::WS_TABSTOP, 0, area, id, font)
        };
        // Actions are on the right, leaving is on the left.
        let last = WIDTH - MARGIN - BUTTON_WIDTH;
        let close = button("Close", win::IDCANCEL, 0, MARGIN);
        button("View report", VIEW, 0, last - GAP - BUTTON_WIDTH);
        let send = button("Send report", SEND, win::BS_DEFPUSHBUTTON, last);
        let download = button("Get new version", DOWNLOAD, 0, last);
        win::set_visible(download, false);
        win::set_inner_height(parent, layout.y + win::scaled(28 + MARGIN));

        let (viewer, viewer_text) = create_viewer(parent);
        Self {
            report, path, file_name, window: parent, copy_path, comment, contact, dlls, log, mods, status, send, download,
            close, viewer, viewer_text, font, status_y, is_sending: Cell::new(false), number: OnceCell::new(),
        }
    }

    fn text_to_send(&self) -> String {
        self.report.text(&Choices {
            dlls: win::is_checked(self.dlls),
            log: win::is_checked(self.log),
            mods: win::is_checked(self.mods),
            comment: win::text(self.comment),
            contact: win::text(self.contact),
        })
    }

    fn on_command(&self, id: usize, event: usize) {
        match (id, event) {
            (COMMENT | CONTACT, win::EN_CHANGE) | (DLLS | LOG | MODS, win::BN_CLICKED) => self.update_viewer(),
            (COPY_PATH, win::BN_CLICKED) => self.copy(&self.path.to_string_lossy(), self.copy_path),
            (COPY_NUMBER, win::BN_CLICKED) => {
                if let Some(ReportNumber { number, copy }) = self.number.get() {
                    self.copy(number, *copy);
                }
            }
            (SHOW_IN_FOLDER, win::BN_CLICKED) => win::show_in_folder(&self.path),
            (VIEW, win::BN_CLICKED) => {
                win::set_visible(self.viewer, true);
                self.update_viewer();
            }
            (SEND, win::BN_CLICKED) => self.start_sending(),
            (DOWNLOAD, win::BN_CLICKED) => win::open_page(RELEASES_PAGE),
            (win::IDCANCEL, _) => unsafe { win::PostQuitMessage(0) },
            _ => {}
        }
    }

    /// Shows a tick on the button afterwards.
    fn copy(&self, text: &str, button: Handle) {
        if win::copy_to_clipboard(self.window, text) {
            win::set_text(button, TICK_ICON);
        }
    }

    fn update_viewer(&self) {
        if unsafe { win::IsWindowVisible(self.viewer) } != 0 {
            win::set_text(self.viewer_text, &self.text_to_send().replace('\n', "\r\n"));
        }
    }

    fn start_sending(&self) {
        if self.is_sending.replace(true) {
            return;
        }
        self.allow_changes(false);
        win::set_text(self.status, "Sending...");
        let text = self.text_to_send();
        let window = self.window as usize;
        std::thread::spawn(move || {
            let outcome = Box::into_raw(Box::new(send::send(&text)));
            unsafe { win::PostMessageW(window as Handle, SENDING_ENDED, 0, outcome as isize) };
        });
    }

    fn on_sending_ended(&self, outcome: &Outcome) {
        self.is_sending.set(false);
        let status = status_text(outcome, &self.file_name);
        win::set_text(self.status, &status);
        if let Outcome::Stored { number, fixed_in } = outcome {
            if let Some(number) = number {
                self.show_number(&status, number);
            }
            win::set_visible(self.send, false);
            win::set_visible(self.download, fixed_in.is_some());
            unsafe { win::SetFocus(if fixed_in.is_some() { self.download } else { self.close }) };
        } else {
            self.allow_changes(true);
        }
    }

    /// Puts the number below the status, which has to make room for it.
    fn show_number(&self, status: &str, number: &str) {
        win::set_visible(self.status, false);
        let mut layout = Layout { parent: self.window, font: self.font, y: self.status_y };
        layout.text(status, self.font);
        layout.y -= win::scaled(GAP); // the number belongs to it
        let [copy] = layout.text_with_icon_buttons(&format!("Report number: {number}"), [(COPY_ICON, COPY_NUMBER)]);
        let _ = self.number.set(ReportNumber { number: number.to_owned(), copy });
    }

    fn allow_changes(&self, allow: bool) {
        for control in [self.comment, self.contact, self.dlls, self.log, self.mods, self.send] {
            unsafe { win::EnableWindow(control, allow.into()) };
        }
    }
}

fn status_text(outcome: &Outcome, file_name: &str) -> String {
    match outcome {
        Outcome::Stored { fixed_in, .. } => {
            let fixed = fixed_in.as_ref().map(|version| format!(" This crash is corrected in version {version}."));
            format!("Thank you, the report has been sent.{}", fixed.unwrap_or_default())
        }
        Outcome::TooManyReports => format!(
            "You have sent several reports recently. Please try again in an hour or later. The report remains in the \
            {REPORTS_FOLDER} folder:\n{file_name}"
        ),
        Outcome::Failed(reason) => format!(
            "The report could not be sent: {reason}. You can try again. The report remains in the {REPORTS_FOLDER} \
            folder:\n{file_name}"
        ),
    }
}

unsafe extern "system" fn on_message(window: Handle, message: u32, wide: usize, long: isize) -> isize {
    // There is no data yet while the window is being made.
    if let Some(data) = win::data::<ReportWindow>(window).as_ref() {
        match message {
            win::WM_COMMAND => {
                data.on_command(wide & 0xFFFF, wide >> 16 & 0xFFFF);
                return 0;
            }
            SENDING_ENDED => {
                data.on_sending_ended(&Box::from_raw(long as *mut Outcome));
                return 0;
            }
            win::WM_CLOSE | win::WM_DESTROY => {
                win::PostQuitMessage(0);
                return 0;
            }
            _ => {}
        }
    }
    win::DefWindowProcW(window, message, wide, long)
}

/// Hidden at first. Returns the window and the text field that fills it.
fn create_viewer(owner: Handle) -> (Handle, Handle) {
    let (width, height) = (win::scaled(640), win::scaled(520));
    let title = "Crash report";
    let viewer = win::create_window(VIEWER_CLASS, title, win::WS_OVERLAPPED_WINDOW, owner, width, height);
    let style = win::ES_MULTILINE | win::ES_READONLY | win::ES_AUTOHSCROLL | win::ES_AUTOVSCROLL | win::WS_VSCROLL | win::WS_HSCROLL;
    let font = win::message_font(false, Some("Consolas"));
    let text = win::create_control(viewer, "EDIT", "", style, 0, [0, 0, width, height], 0, font);
    win::set_data(viewer, text.cast_const());
    (viewer, text)
}

unsafe extern "system" fn on_viewer_message(window: Handle, message: u32, wide: usize, long: isize) -> isize {
    match message {
        win::WM_SIZE => {
            let (width, height) = (long & 0xFFFF, long >> 16 & 0xFFFF);
            win::MoveWindow(win::data::<std::ffi::c_void>(window).cast_mut(), 0, 0, width as i32, height as i32, 1);
            0
        }
        win::WM_COMMAND if wide & 0xFFFF == win::IDCANCEL => {
            win::set_visible(window, false);
            0
        }
        win::WM_CLOSE => {
            win::set_visible(window, false);
            0
        }
        _ => win::DefWindowProcW(window, message, wide, long),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_player_learns_the_version_with_the_fix() {
        let stored = Outcome::Stored { number: None, fixed_in: Some("0.1.3".to_owned()) };
        let text = status_text(&stored, "x.log");
        assert!(text.contains("corrected in version 0.1.3"), "{text}");
        let unknown = status_text(&Outcome::Stored { number: None, fixed_in: None }, "x.log");
        assert_eq!(unknown, "Thank you, the report has been sent.");
    }

    #[test]
    fn a_failure_names_the_file() {
        for outcome in [Outcome::TooManyReports, Outcome::Failed("no connection".to_owned())] {
            assert!(status_text(&outcome, "x.log").contains("x.log"));
        }
    }
}
