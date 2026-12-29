//! A message in front of the game that can have links and a button with its own text.

use crate::win::{self, Handle};

pub const ERROR_ICON: usize = 0xFFFE;
pub const INFORMATION_ICON: usize = 0xFFFD;

const CLOSE_BUTTON: u32 = 0x20;
const OWN_BUTTON: i32 = 100;
const ALLOW_LINKS: u32 = 0x1;
const ALLOW_ESCAPE: u32 = 0x8;
const FIT_WIDTH_TO_TEXT: u32 = 0x100_0000;

const DIALOG_CREATED: u32 = 0;
const LINK_CLICKED: u32 = 3;
const UPDATE_TEXT: u32 = 0x472;
const MAIN_TEXT: usize = 0;

pub struct TaskDialog<'a> {
    pub title: &'a str,
    pub text: &'a str,
    pub icon: usize,
    /// The text of the button, or nothing for one that Windows names "Close".
    pub button: Option<&'a str>,
    /// Gets the address of the link that was clicked.
    pub on_link: &'a dyn Fn(Handle, &str),
}

type Callback = unsafe extern "system" fn(Handle, u32, usize, *const u16, *const TaskDialog) -> i32;
type TaskDialogIndirect = unsafe extern "system" fn(*const Config, *mut i32, *mut i32, *mut i32) -> i32;

#[repr(C, packed)]
struct Button {
    id: i32,
    text: *const u16,
}

/// `TASKDIALOGCONFIG`
#[repr(C, packed)]
struct Config<'a> {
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
    buttons: *const Button,
    default_button: i32,
    radio_button_count: u32,
    radio_buttons: *const Button,
    default_radio_button: i32,
    /// The texts of the checkbox, and of the part that can be expanded.
    unused_texts: [*const u16; 4],
    footer_icon: usize,
    footer: *const u16,
    callback: Callback,
    callback_data: *const TaskDialog<'a>,
    width: u32,
}

impl TaskDialog<'_> {
    /// Shows the message, and waits until the player closes it. False if Windows cannot show it: the program
    /// has to ask for version 6 of the common controls, which both game exes do.
    pub fn show(&self) -> bool {
        let Some(address) = win::find_function("comctl32.dll", c"TaskDialogIndirect") else { return false };
        let task_dialog: TaskDialogIndirect = unsafe { std::mem::transmute(address) };
        let title = win::wide(self.title);
        let text = win::wide(self.text);
        let button_text = self.button.map(win::wide);
        let button = button_text.as_ref().map(|text| Button { id: OWN_BUTTON, text: text.as_ptr() });
        let config = Config {
            size: size_of::<Config>() as u32,
            parent: std::ptr::null_mut(),
            instance: std::ptr::null_mut(),
            flags: ALLOW_LINKS | ALLOW_ESCAPE | FIT_WIDTH_TO_TEXT,
            common_buttons: if button.is_some() { 0 } else { CLOSE_BUTTON },
            title: title.as_ptr(),
            icon: self.icon,
            heading: std::ptr::null(),
            text: text.as_ptr(),
            button_count: button.is_some().into(),
            buttons: button.as_ref().map_or(std::ptr::null(), std::ptr::from_ref),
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
}

/// Changes the text of a message that is shown.
pub fn change_text(window: Handle, text: &str) {
    let text = win::wide(text);
    unsafe { win::SendMessageW(window, UPDATE_TEXT, MAIN_TEXT, text.as_ptr() as isize) };
}

unsafe extern "system" fn on_dialog_event(
    window: Handle, event: u32, _: usize, link: *const u16, dialog: *const TaskDialog,
) -> i32 {
    match event {
        DIALOG_CREATED => win::bring_to_front(window),
        LINK_CLICKED => {
            let length = (0..).take_while(|&index| *link.add(index) != 0).count();
            let address = String::from_utf16_lossy(std::slice::from_raw_parts(link, length));
            ((*dialog).on_link)(window, &address);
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
        assert_eq!(size_of::<Button>(), 12);
        assert_eq!(size_of::<Config>(), 160);
        assert_eq!(std::mem::offset_of!(Config, callback), 140);
    }
}
