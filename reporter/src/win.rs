//! The Win32 declarations the reporter needs.

use std::ffi::c_void;
use std::ptr::null_mut;

pub type Handle = *mut c_void;
pub type WindowProcedure = unsafe extern "system" fn(window: Handle, message: u32, wide: usize, long: isize) -> isize;

pub const WINHTTP_AUTOMATIC_PROXY: u32 = 4;
pub const WINHTTP_FLAG_SECURE: u32 = 0x80_0000;
pub const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
pub const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

pub const WM_DESTROY: u32 = 0x02;
pub const WM_SIZE: u32 = 0x05;
pub const WM_CLOSE: u32 = 0x10;
pub const WM_SETFONT: u32 = 0x30;
pub const WM_COMMAND: u32 = 0x111;
pub const WM_APP: u32 = 0x8000;
pub const BM_GETCHECK: u32 = 0xF0;
pub const BM_SETCHECK: u32 = 0xF1;
pub const EM_SETLIMITTEXT: u32 = 0xC5;
const EM_SETCUEBANNER: u32 = 0x1501;

pub const WS_OVERLAPPED_WINDOW: u32 = 0xCF_0000;
/// A title with close and minimize buttons, and a fixed size.
pub const FIXED_WINDOW: u32 = 0xCA_0000 | WS_CLIPCHILDREN;
/// Does not erase the controls when the window is redrawn, so they do not flicker.
const WS_CLIPCHILDREN: u32 = 0x200_0000;
pub const WS_CHILD: u32 = 0x4000_0000;
pub const WS_VISIBLE: u32 = 0x1000_0000;
pub const WS_TABSTOP: u32 = 0x1_0000;
pub const WS_VSCROLL: u32 = 0x20_0000;
pub const WS_HSCROLL: u32 = 0x10_0000;
pub const WS_EX_CLIENTEDGE: u32 = 0x200;
pub const WS_EX_CONTROLPARENT: u32 = 0x1_0000;
pub const BS_DEFPUSHBUTTON: u32 = 1;
pub const BS_AUTOCHECKBOX: u32 = 3;
pub const ES_MULTILINE: u32 = 0x4;
pub const ES_AUTOVSCROLL: u32 = 0x40;
pub const ES_AUTOHSCROLL: u32 = 0x80;
pub const ES_READONLY: u32 = 0x800;
pub const ES_WANTRETURN: u32 = 0x1000;
pub const SS_NOPREFIX: u32 = 0x80;

pub const BN_CLICKED: usize = 0;
pub const EN_CHANGE: usize = 0x300;
/// Escape sends this command.
pub const IDCANCEL: usize = 2;

const SW_HIDE: i32 = 0;
const SW_SHOWNORMAL: i32 = 1;
const GWLP_USERDATA: i32 = -21;
const SPI_GETNONCLIENTMETRICS: u32 = 0x29;
const DT_WORDBREAK: u32 = 0x10;
const DT_CALCRECT: u32 = 0x400;
const DT_NOPREFIX: u32 = 0x800;
const MB_ICONWARNING: u32 = 0x30;
const MB_SETFOREGROUND: u32 = 0x1_0000;
const DIALOG_BACKGROUND: usize = 16; // COLOR_BTNFACE + 1
const ARROW: usize = 32512;

#[repr(C)]
#[derive(Default)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
struct WindowClass {
    style: u32,
    procedure: WindowProcedure,
    extra: [i32; 2],
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    background: usize,
    menu: *const u16,
    name: *const u16,
}

#[repr(C)]
struct Message {
    window: Handle,
    message: u32,
    wide: usize,
    long: isize,
    time: u32,
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FontDescription {
    height: i32,
    width_and_angles: [i32; 3],
    weight: i32,
    styles: [u8; 8],
    name: [u16; 32],
}

#[repr(C)]
struct NonClientMetrics {
    size: u32,
    before_message_font: [u8; 404],
    message_font: FontDescription,
    padded_border: i32,
}

#[link(name = "winhttp")]
extern "system" {
    pub fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> Handle;
    pub fn WinHttpSetTimeouts(session: Handle, resolve: i32, connect: i32, send: i32, receive: i32) -> i32;
    pub fn WinHttpConnect(session: Handle, host: *const u16, port: u16, reserved: u32) -> Handle;
    pub fn WinHttpOpenRequest(
        connection: Handle, verb: *const u16, path: *const u16, version: *const u16, referrer: *const u16,
        accepted: *const *const u16, flags: u32,
    ) -> Handle;
    pub fn WinHttpSendRequest(
        request: Handle, headers: *const u16, headers_length: u32, body: *const c_void, length: u32,
        total_length: u32, context: usize,
    ) -> i32;
    pub fn WinHttpReceiveResponse(request: Handle, reserved: *const c_void) -> i32;
    pub fn WinHttpQueryHeaders(
        request: Handle, query: u32, name: *const u16, buffer: *mut c_void, size: *mut u32, index: *const u32,
    ) -> i32;
    pub fn WinHttpReadData(request: Handle, buffer: *mut c_void, size: u32, read: *mut u32) -> i32;
    pub fn WinHttpCloseHandle(handle: Handle) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    pub fn GetLastError() -> u32;
    fn GetModuleHandleW(name: *const u16) -> Handle;
    fn GlobalAlloc(flags: u32, size: usize) -> Handle;
    fn GlobalLock(memory: Handle) -> *mut c_void;
    fn GlobalUnlock(memory: Handle) -> i32;
    fn GlobalFree(memory: Handle) -> Handle;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateFontIndirectW(description: *const FontDescription) -> Handle;
    fn SelectObject(context: Handle, object: Handle) -> Handle;
}

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(
        window: Handle, verb: *const u16, file: *const u16, parameters: *const u16, folder: *const u16, show: i32,
    ) -> Handle;
}

#[link(name = "user32")]
extern "system" {
    pub fn DefWindowProcW(window: Handle, message: u32, wide: usize, long: isize) -> isize;
    pub fn SendMessageW(window: Handle, message: u32, wide: usize, long: isize) -> isize;
    pub fn PostMessageW(window: Handle, message: u32, wide: usize, long: isize) -> i32;
    pub fn PostQuitMessage(exit_code: i32);
    pub fn EnableWindow(window: Handle, enable: i32) -> i32;
    pub fn SetFocus(window: Handle) -> Handle;
    pub fn SetForegroundWindow(window: Handle) -> i32;
    pub fn MoveWindow(window: Handle, x: i32, y: i32, width: i32, height: i32, repaint: i32) -> i32;
    pub fn IsWindowVisible(window: Handle) -> i32;
    fn CreateWindowExW(
        extended_style: u32, class: *const u16, text: *const u16, style: u32, x: i32, y: i32, width: i32, height: i32,
        parent: Handle, id: usize, instance: Handle, parameter: Handle,
    ) -> Handle;
    fn RegisterClassW(class: *const WindowClass) -> u16;
    fn LoadCursorW(instance: Handle, name: usize) -> Handle;
    fn GetMessageW(message: *mut Message, window: Handle, first: u32, last: u32) -> i32;
    fn TranslateMessage(message: *const Message) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
    fn IsDialogMessageW(window: Handle, message: *const Message) -> i32;
    fn GetAncestor(window: Handle, which: u32) -> Handle;
    fn ShowWindow(window: Handle, how: i32) -> i32;
    fn SetWindowTextW(window: Handle, text: *const u16) -> i32;
    fn GetWindowTextLengthW(window: Handle) -> i32;
    fn GetWindowTextW(window: Handle, text: *mut u16, size: i32) -> i32;
    fn SetWindowLongPtrW(window: Handle, index: i32, value: isize) -> isize;
    fn GetWindowLongPtrW(window: Handle, index: i32) -> isize;
    fn GetWindowRect(window: Handle, rect: *mut Rect) -> i32;
    fn AdjustWindowRect(rect: *mut Rect, style: u32, has_menu: i32) -> i32;
    fn GetDpiForSystem() -> u32;
    fn GetSystemMetrics(index: i32) -> i32;
    fn SystemParametersInfoW(action: u32, size: u32, data: *mut c_void, flags: u32) -> i32;
    fn GetDC(window: Handle) -> Handle;
    fn ReleaseDC(window: Handle, context: Handle) -> i32;
    fn DrawTextW(context: Handle, text: *const u16, length: i32, rect: *mut Rect, format: u32) -> i32;
    fn MessageBoxW(window: Handle, text: *const u16, title: *const u16, kind: u32) -> i32;
    fn OpenClipboard(window: Handle) -> i32;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(format: u32, memory: Handle) -> Handle;
    fn CloseClipboard() -> i32;
}

/// UTF-16 with the zero that Windows expects at the end.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub fn show_message(title: &str, text: &str) {
    let kind = MB_ICONWARNING | MB_SETFOREGROUND;
    unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide(title).as_ptr(), kind) };
}

/// Opens a page in the player's browser.
pub fn open_page(address: &str) {
    let none = std::ptr::null();
    unsafe { ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(address).as_ptr(), none, none, SW_SHOWNORMAL) };
}

/// Opens the folder in Explorer, with the file selected.
pub fn show_in_folder(file: &std::path::Path) {
    use std::os::windows::process::CommandExt;
    let explorer = std::env::var_os("SystemRoot").map(|windows| std::path::Path::new(&windows).join("explorer.exe"));
    // Explorer needs the quotes around the path only, which `arg` would not do.
    let _ = std::process::Command::new(explorer.unwrap_or("explorer.exe".into()))
        .raw_arg(format!("/select,\"{}\"", file.display()))
        .spawn();
}

/// The number of pixels for a length at 100% display scaling.
pub fn scaled(length: i32) -> i32 {
    length * unsafe { GetDpiForSystem() } as i32 / 96
}

/// The font of Windows' own message boxes, or a bold or another one in the same size.
pub fn message_font(is_bold: bool, name: Option<&str>) -> Handle {
    unsafe {
        let mut metrics: NonClientMetrics = std::mem::zeroed();
        metrics.size = size_of::<NonClientMetrics>() as u32;
        SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, metrics.size, (&raw mut metrics).cast(), 0);
        let mut font = metrics.message_font;
        if is_bold {
            font.weight = 600;
        }
        if let Some(name) = name {
            font.name = [0; 32];
            font.name.iter_mut().zip(name.encode_utf16()).for_each(|(to, from)| *to = from);
        }
        CreateFontIndirectW(&font)
    }
}

pub fn text_height(text: &str, font: Handle, width: i32) -> i32 {
    text_size(text, font, width).1
}

/// Width and height, with line breaks where the text is wider than allowed.
pub fn text_size(text: &str, font: Handle, longest_width: i32) -> (i32, i32) {
    let mut rect = Rect { right: longest_width, ..Rect::default() };
    unsafe {
        let context = GetDC(null_mut());
        let previous = SelectObject(context, font);
        DrawTextW(context, wide(text).as_ptr(), -1, &mut rect, DT_WORDBREAK | DT_CALCRECT | DT_NOPREFIX);
        SelectObject(context, previous);
        ReleaseDC(null_mut(), context);
    }
    (rect.right, rect.bottom)
}

pub fn register_class(name: &str, procedure: WindowProcedure) {
    unsafe {
        let name = wide(name);
        let class = WindowClass {
            style: 0,
            procedure,
            extra: [0; 2],
            instance: GetModuleHandleW(std::ptr::null()),
            icon: null_mut(),
            cursor: LoadCursorW(null_mut(), ARROW),
            background: DIALOG_BACKGROUND,
            menu: std::ptr::null(),
            name: name.as_ptr(),
        };
        RegisterClassW(&class);
    }
}

/// A hidden window in the middle of the screen, with this much space inside.
pub fn create_window(class: &str, title: &str, style: u32, owner: Handle, width: i32, height: i32) -> Handle {
    unsafe {
        let mut rect = Rect { right: width, bottom: height, ..Rect::default() };
        AdjustWindowRect(&mut rect, style, 0);
        let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
        let (x, y) = ((GetSystemMetrics(0) - width) / 2, (GetSystemMetrics(1) - height) / 2);
        let (class, title) = (wide(class), wide(title));
        let instance = GetModuleHandleW(std::ptr::null());
        CreateWindowExW(
            WS_EX_CONTROLPARENT, class.as_ptr(), title.as_ptr(), style, x, y.max(0), width, height, owner, 0, instance, null_mut(),
        )
    }
}

/// Makes the space inside a FIXED_WINDOW this high, and centres the window again.
pub fn set_inner_height(window: Handle, height: i32) {
    unsafe {
        let mut outside = Rect::default();
        GetWindowRect(window, &mut outside);
        let mut border = Rect::default();
        AdjustWindowRect(&mut border, FIXED_WINDOW, 0);
        let height = height + border.bottom - border.top;
        let y = (GetSystemMetrics(1) - height) / 2;
        MoveWindow(window, outside.left, y.max(0), outside.right - outside.left, height, 0);
    }
}

/// `area` is left, top, width and height.
pub fn create_control(
    parent: Handle, class: &str, text: &str, style: u32, extended_style: u32, area: [i32; 4], id: usize, font: Handle,
) -> Handle {
    let [x, y, width, height] = area;
    unsafe {
        let (class, text) = (wide(class), wide(text));
        let instance = GetModuleHandleW(std::ptr::null());
        let control = CreateWindowExW(
            extended_style, class.as_ptr(), text.as_ptr(), style | WS_CHILD | WS_VISIBLE, x, y, width, height, parent, id,
            instance, null_mut(),
        );
        SendMessageW(control, WM_SETFONT, font as usize, 0);
        control
    }
}

pub fn set_text(window: Handle, text: &str) {
    unsafe { SetWindowTextW(window, wide(text).as_ptr()) };
}

pub fn text(window: Handle) -> String {
    unsafe {
        let mut text = vec![0; GetWindowTextLengthW(window) as usize + 1];
        let length = GetWindowTextW(window, text.as_mut_ptr(), text.len() as i32);
        String::from_utf16_lossy(&text[..length as usize])
    }
}

/// False if another program is using the clipboard at the moment.
pub fn copy_to_clipboard(window: Handle, text: &str) -> bool {
    const MOVEABLE: u32 = 2;
    const UNICODE_TEXT: u32 = 13;
    let text = wide(text);
    unsafe {
        if OpenClipboard(window) == 0 {
            return false;
        }
        EmptyClipboard();
        let memory = GlobalAlloc(MOVEABLE, size_of_val(text.as_slice()));
        let target = GlobalLock(memory).cast::<u16>();
        let mut is_copied = false;
        if !target.is_null() {
            target.copy_from_nonoverlapping(text.as_ptr(), text.len());
            GlobalUnlock(memory);
            is_copied = !SetClipboardData(UNICODE_TEXT, memory).is_null();
        }
        if !is_copied {
            GlobalFree(memory); // otherwise it belongs to Windows now
        }
        CloseClipboard();
        is_copied
    }
}

/// Shown in grey until something is typed, also while the box has the focus. Only for boxes of one line.
pub fn set_hint(text_box: Handle, hint: &str) {
    unsafe { SendMessageW(text_box, EM_SETCUEBANNER, 1, wide(hint).as_ptr() as isize) };
}

pub fn is_checked(checkbox: Handle) -> bool {
    unsafe { SendMessageW(checkbox, BM_GETCHECK, 0, 0) == 1 }
}

pub fn set_visible(window: Handle, is_visible: bool) {
    unsafe { ShowWindow(window, if is_visible { SW_SHOWNORMAL } else { SW_HIDE }) };
}

/// Keeps a pointer with the window, for its procedure.
pub fn set_data<T>(window: Handle, data: *const T) {
    unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, data as isize) };
}

pub fn data<T>(window: Handle) -> *const T {
    unsafe { GetWindowLongPtrW(window, GWLP_USERDATA) as *const T }
}

/// Handles messages until PostQuitMessage. Tab, Enter and Escape work as in a dialog.
pub fn run_message_loop() {
    const TOP_WINDOW: u32 = 2;
    unsafe {
        let mut message: Message = std::mem::zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            let window = GetAncestor(message.window, TOP_WINDOW);
            if window.is_null() || IsDialogMessageW(window, &message) == 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
}
