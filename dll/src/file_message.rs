//! An error message about a file and a web page. Behind the file's name is a link that shows the file in its
//! folder. The page's address is a link, and behind it is one that copies it.

use crate::win::{self, Handle};
use std::ffi::c_void;
use std::path::Path;

pub const ISSUES_PAGE: &str = "https://github.com/sandi-mods/bg3-binary-bugfix/issues";

const CLOSE_BUTTON: u32 = 0x20;
const ALLOW_LINKS: u32 = 0x1;
const ALLOW_ESCAPE: u32 = 0x8;
const FIT_WIDTH_TO_TEXT: u32 = 0x100_0000;
const ERROR_ICON: usize = 0xFFFE;

const DIALOG_CREATED: u32 = 0;
const LINK_CLICKED: u32 = 3;
const UPDATE_TEXT: u32 = 0x472;
const MAIN_TEXT: usize = 0;

const SHOW_IN_FOLDER: &str = "folder";
const OPEN_PAGE: &str = "page";
const COPY_ADDRESS: &str = "copy";

pub struct FileMessage<'a> {
    pub title: &'a str,
    /// Names the file and the page.
    pub text: &'a str,
    pub file: &'a Path,
    pub page: &'a str,
}

type Callback = unsafe extern "system" fn(Handle, u32, usize, *const u16, *const FileMessage) -> i32;
type TaskDialogIndirect =
    unsafe extern "system" fn(*const TaskDialogConfig, *mut i32, *mut i32, *mut i32) -> i32;

#[repr(C, packed)]
struct TaskDialogConfig<'a> {
    size: u32,
    parent: Handle,
    instance: Handle,
    flags: u32,
    common_buttons: u32,
    title: *const u16,
    icon: usize,
    heading: *const u16,
    text: *const u16,
    button_count: u32,
    buttons: *const c_void,
    default_button: i32,
    radio_button_count: u32,
    radio_buttons: *const c_void,
    default_radio_button: i32,
    /// The texts of the checkbox, and of the part that can be expanded.
    unused_texts: [*const u16; 4],
    footer_icon: usize,
    footer: *const u16,
    callback: Callback,
    callback_data: *const FileMessage<'a>,
    width: u32,
}

impl FileMessage<'_> {
    /// Shows the message in front of the game, and waits until the player closes it. False if Windows cannot
    /// show it: the program has to ask for version 6 of the common controls, which both game exes do.
    pub fn show_error(&self) -> bool {
        let Some(address) = win::find_function("comctl32.dll", c"TaskDialogIndirect") else { return false };
        let task_dialog: TaskDialogIndirect = unsafe { std::mem::transmute(address) };
        let title = win::wide(self.title);
        let text = win::wide(self.text_with_links("Copy"));
        let config = TaskDialogConfig {
            size: size_of::<TaskDialogConfig>() as u32,
            parent: std::ptr::null_mut(),
            instance: std::ptr::null_mut(),
            flags: ALLOW_LINKS | ALLOW_ESCAPE | FIT_WIDTH_TO_TEXT,
            common_buttons: CLOSE_BUTTON,
            title: title.as_ptr(),
            icon: ERROR_ICON,
            heading: std::ptr::null(),
            text: text.as_ptr(),
            button_count: 0,
            buttons: std::ptr::null(),
            default_button: 0,
            radio_button_count: 0,
            radio_buttons: std::ptr::null(),
            default_radio_button: 0,
            unused_texts: [std::ptr::null(); 4],
            footer_icon: 0,
            footer: std::ptr::null(),
            callback: on_dialog_event,
            callback_data: self,
            width: 0,
        };
        let unused = std::ptr::null_mut();
        unsafe { task_dialog(&config, unused, unused, unused) == 0 }
    }

    fn text_with_links(&self, copy_label: &str) -> String {
        let link = |action: &str, label: &str| format!("<a href=\"{action}\">{label}</a>");
        let file_name = self.file.file_name().unwrap_or_default().to_string_lossy();
        let file_links = format!("{file_name}   {}", link(SHOW_IN_FOLDER, "Show in folder"));
        let page_links = format!("{}   {}", link(OPEN_PAGE, self.page), link(COPY_ADDRESS, copy_label));
        self.text.replace(&*file_name, &file_links).replace(self.page, &page_links)
    }

    unsafe fn on_link(&self, window: Handle, action: &str) {
        if action == COPY_ADDRESS {
            if win::copy_text(window, self.page) {
                let text = win::wide(self.text_with_links("Copied"));
                win::SendMessageW(window, UPDATE_TEXT, MAIN_TEXT, text.as_ptr() as isize);
            }
            return;
        }
        win::stop_staying_on_top(window); // or it could cover what opens
        if action == SHOW_IN_FOLDER {
            win::show_in_folder(self.file);
        } else {
            win::open_page(self.page);
        }
    }
}

unsafe extern "system" fn on_dialog_event(
    window: Handle, event: u32, _: usize, link: *const u16, message: *const FileMessage,
) -> i32 {
    match event {
        DIALOG_CREATED => win::bring_to_front(window),
        LINK_CLICKED => {
            let length = (0..).take_while(|&index| *link.add(index) != 0).count();
            let action = String::from_utf16_lossy(std::slice::from_raw_parts(link, length));
            (*message).on_link(window, &action);
        }
        _ => {}
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layout_is_the_one_windows_expects() {
        assert_eq!(size_of::<TaskDialogConfig>(), 160);
        assert_eq!(std::mem::offset_of!(TaskDialogConfig, callback), 140);
    }

    #[test]
    fn the_links_are_behind_the_file_and_the_page() {
        let file = Path::new(r"C:\reports\one.log");
        let message = FileMessage { title: "", text: "Send one.log to:\nhttps://a.b", file, page: "https://a.b" };
        let expected = "Send one.log   <a href=\"folder\">Show in folder</a> to:\n\
            <a href=\"page\">https://a.b</a>   <a href=\"copy\">Copy</a>";
        assert_eq!(message.text_with_links("Copy"), expected);
    }
}
