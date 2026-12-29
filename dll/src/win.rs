//! The Win32 declarations this DLL needs.

use std::ffi::{c_char, c_void, CStr, OsStr, OsString};
use std::ops::Range;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::panic::Location;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub type Module = *mut c_void;
pub type Handle = *mut c_void;

pub const DLL_PROCESS_ATTACH: u32 = 1;
pub const SNAP_THREADS: u32 = 0x4;
/// Suspend/resume, get/set context, query.
pub const THREAD_ACCESS: u32 = 0x2 | 0x8 | 0x10 | 0x40;
pub const EXCEPTION_SINGLE_STEP: u32 = 0x8000_0004;
pub const CONTINUE_EXECUTION: i32 = -1;
pub const CONTINUE_SEARCH: i32 = 0;
const PAGE_EXECUTE_READWRITE: u32 = 0x40;
const MEM_COMMIT_AND_RESERVE: u32 = 0x3000;
/// The addresses that VirtualAlloc can place a block at are this far apart.
const ALLOCATION_STEP: usize = 0x1_0000;
const FIBER_FLAG_FLOAT_SWITCH: u32 = 1;
const FIBER_COMMITTED: usize = 0x4_0000;
const MB_ICONERROR: u32 = 0x10;
const MB_ICONINFORMATION: u32 = 0x40;
const MB_SETFOREGROUND: u32 = 0x1_0000;
const MB_TOPMOST: u32 = 0x4_0000;
const HWND_TOPMOST: isize = -1;
const HWND_NOTOPMOST: isize = -2;
const SWP_NOSIZE: u32 = 0x1;
const SWP_NOMOVE: u32 = 0x2;

#[repr(C)]
pub struct ThreadEntry {
    pub size: u32,
    pub usage: u32,
    pub thread_id: u32,
    pub process_id: u32,
    pub base_priority: i32,
    pub delta_priority: i32,
    pub flags: u32,
}

/// The x64 CONTEXT record, accessed by field offset.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct Context(pub [u8; 1232]);

impl Context {
    pub const FLAGS: usize = 0x30;
    pub const DR0: usize = 0x48;
    pub const DR6: usize = 0x68;
    pub const DR7: usize = 0x70;
    pub const RAX: usize = 0x78;
    pub const RSP: usize = 0x98;
    pub const RIP: usize = 0xF8;
    pub const DEBUG_REGISTERS: u32 = 0x0010_0010;

    pub fn get(&self, offset: usize) -> u64 {
        u64::from_le_bytes(self.0[offset..offset + 8].try_into().unwrap())
    }

    pub fn set(&mut self, offset: usize, value: u64) {
        self.0[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
    }

    pub fn set_flags(&mut self, flags: u32) {
        self.0[Self::FLAGS..Self::FLAGS + 4].copy_from_slice(&flags.to_le_bytes());
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ExceptionRecord {
    pub code: u32,
    pub flags: u32,
    pub nested: *const ExceptionRecord,
    pub address: usize,
    pub parameter_count: u32,
    pub parameters: [usize; 15],
}

#[repr(C)]
pub struct ExceptionPointers {
    pub record: *const ExceptionRecord,
    pub context: *mut Context,
}

#[repr(C)]
#[derive(Default)]
pub struct SystemTime {
    pub year: u16,
    pub month: u16,
    pub day_of_week: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub milliseconds: u16,
}

pub type ExceptionHandler = unsafe extern "system" fn(*mut ExceptionPointers) -> i32;

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleFileNameW(module: Module, filename: *mut u16, size: u32) -> u32;
    fn ReadProcessMemory(process: Handle, address: usize, out: *mut c_void, size: usize, read: *mut usize) -> i32;
    fn GetCurrentProcess() -> Handle;
    fn VirtualProtect(address: *mut c_void, size: usize, protect: u32, previous: *mut u32) -> i32;
    fn FlushInstructionCache(process: Handle, address: *const c_void, size: usize) -> i32;
    fn VirtualAlloc(address: *const c_void, size: usize, kind: u32, protect: u32) -> *mut c_void;
    fn IsThreadAFiber() -> i32;
    fn ConvertThreadToFiberEx(parameter: *mut c_void, flags: u32) -> *mut c_void;
    fn ConvertFiberToThread() -> i32;
    fn CreateFiberEx(
        committed: usize,
        reserved: usize,
        flags: u32,
        start: unsafe extern "system" fn(*mut c_void),
        parameter: *mut c_void,
    ) -> *mut c_void;
    fn SwitchToFiber(fiber: *mut c_void);
    fn DeleteFiber(fiber: *mut c_void);
    #[cfg(test)]
    pub fn GetCurrentThreadStackLimits(low: *mut usize, high: *mut usize);
    pub fn GetModuleHandleW(name: *const u16) -> Module;
    fn GlobalAlloc(flags: u32, size: usize) -> Handle;
    fn GlobalLock(memory: Handle) -> *mut c_void;
    fn GlobalUnlock(memory: Handle) -> i32;
    fn GlobalFree(memory: Handle) -> Handle;
    fn LoadLibraryW(name: *const u16) -> Module;
    fn GetProcAddress(module: Module, name: *const c_char) -> usize;
    pub fn GetCurrentProcessId() -> u32;
    pub fn GetCurrentThreadId() -> u32;
    pub fn CreateToolhelp32Snapshot(flags: u32, process_id: u32) -> Handle;
    pub fn Thread32First(snapshot: Handle, entry: *mut ThreadEntry) -> i32;
    pub fn Thread32Next(snapshot: Handle, entry: *mut ThreadEntry) -> i32;
    pub fn OpenThread(access: u32, inherit: i32, thread_id: u32) -> Handle;
    pub fn SuspendThread(thread: Handle) -> u32;
    pub fn ResumeThread(thread: Handle) -> u32;
    pub fn SetThreadContext(thread: Handle, context: *const Context) -> i32;
    pub fn CloseHandle(handle: Handle) -> i32;
    pub fn CreateEventW(security: *const c_void, manual_reset: i32, initial: i32, name: *const u16) -> Handle;
    pub fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
    pub fn AddVectoredExceptionHandler(first: u32, handler: ExceptionHandler) -> *mut c_void;
    pub fn RemoveVectoredExceptionHandler(handle: *mut c_void) -> u32;
    /// Takes and returns the address of an `ExceptionHandler`, or 0 for none.
    pub fn SetUnhandledExceptionFilter(handler: usize) -> usize;
    pub fn RtlCaptureContext(context: *mut Context);
    fn CreateProcessW(
        program: *const u16, command_line: *mut u16, process_security: *const c_void, thread_security: *const c_void,
        inherit_handles: i32, flags: u32, environment: *const c_void, folder: *const u16, startup: *const StartupInfo,
        process: *mut ProcessInformation,
    ) -> i32;
    pub fn SetEvent(event: Handle) -> i32;
    pub fn GetLocalTime(time: *mut SystemTime);
    pub fn GetSystemTime(time: *mut SystemTime);
    fn K32EnumProcessModules(process: Handle, modules: *mut Module, size: u32, needed: *mut u32) -> i32;
    #[cfg(any(test, feature = "dev-tools"))]
    pub fn CreateThread(
        security: *const c_void,
        stack_size: usize,
        start: usize,
        parameter: usize,
        flags: u32,
        thread_id: *mut u32,
    ) -> Handle;
    pub fn RtlLookupFunctionEntry(pc: u64, image_base: *mut u64, history: *mut c_void) -> *const c_void;
    pub fn RtlVirtualUnwind(
        handler_type: u32,
        image_base: u64,
        pc: u64,
        function: *const c_void,
        context: *mut Context,
        handler_data: *mut *mut c_void,
        establisher_frame: *mut u64,
        context_pointers: *mut c_void,
    ) -> *mut c_void;
    pub fn TryAcquireSRWLockShared(lock: *mut usize) -> u8;
    pub fn ReleaseSRWLockShared(lock: *mut usize);
    pub fn FreeLibraryAndExitThread(module: Module, exit_code: u32) -> !;
}

#[repr(C)]
struct WindowsVersion {
    size: u32,
    /// Major, minor, build and platform.
    numbers: [u32; 4],
    service_pack: [u16; 128],
}

#[repr(C)]
struct StartupInfo {
    size: u32,
    unused: [usize; 12],
}

#[repr(C)]
struct ProcessInformation {
    process: Handle,
    thread: Handle,
    process_id: u32,
    thread_id: u32,
}

/// Starts a program with a file to open, and lets it come to the front. False if it does not start.
///
/// Rust's own `Command` would pass on handles of the game, which could keep its files in use.
pub fn open_with(program: &Path, file: &Path) -> bool {
    start_with_file(program, "", file)
}

/// Opens the folder in Explorer, with the file selected.
pub fn show_in_folder(file: &Path) {
    start_explorer("/select,", file);
}

/// Opens a page in the player's browser. Explorer does it, so that nothing more has to work in a crashed game.
pub fn open_page(address: &str) {
    start_explorer("", Path::new(address));
}

fn start_explorer(option: &str, file: &Path) {
    if let Some(windows) = std::env::var_os("SystemRoot") {
        start_with_file(&Path::new(&windows).join("explorer.exe"), option, file);
    }
}

/// `option` goes directly before the quoted path of the file.
fn start_with_file(program: &Path, option: &str, file: &Path) -> bool {
    let mut command_line = OsString::from("\"");
    command_line.extend([program.as_os_str(), OsStr::new("\" "), OsStr::new(option), OsStr::new("\"")]);
    command_line.extend([file.as_os_str(), OsStr::new("\"")]);
    let mut command_line = wide(command_line);
    let startup = StartupInfo { size: size_of::<StartupInfo>() as u32, unused: [0; 12] };
    let mut started = ProcessInformation { process: std::ptr::null_mut(), thread: std::ptr::null_mut(), process_id: 0, thread_id: 0 };
    let nothing = std::ptr::null();
    unsafe {
        let ok = CreateProcessW(
            wide(program).as_ptr(), command_line.as_mut_ptr(), nothing, nothing, 0, 0, nothing,
            std::ptr::null(), &startup, &mut started,
        );
        if ok == 0 {
            return false;
        }
        AllowSetForegroundWindow(started.process_id);
        CloseHandle(started.thread);
        CloseHandle(started.process);
    }
    true
}

#[link(name = "ntdll")]
extern "system" {
    fn RtlGetVersion(version: *mut WindowsVersion) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn AllowSetForegroundWindow(process_id: u32) -> i32;
    pub fn GetAsyncKeyState(key: i32) -> i16;
    fn MessageBoxW(owner: Handle, text: *const u16, title: *const u16, kind: u32) -> i32;
    pub fn SendMessageW(window: Handle, message: u32, wide: usize, long: isize) -> isize;
    fn OpenClipboard(window: Handle) -> i32;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(format: u32, memory: Handle) -> Handle;
    fn CloseClipboard() -> i32;
    fn SetForegroundWindow(window: Handle) -> i32;
    fn SetWindowPos(window: Handle, after: isize, x: i32, y: i32, width: i32, height: i32, flags: u32) -> i32;
}

/// The text as Windows takes it.
pub fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// Loads the DLL if needed.
pub fn find_function(dll: &str, name: &CStr) -> Option<usize> {
    let address = unsafe { GetProcAddress(LoadLibraryW(wide(dll).as_ptr()), name.as_ptr()) };
    (address != 0).then_some(address)
}

/// Puts the text on the clipboard. False if another program is using the clipboard at the moment.
pub fn copy_text(window: Handle, text: &str) -> bool {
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

/// Keeps the window above the others too.
pub fn bring_to_front(window: Handle) {
    unsafe {
        SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE);
        SetForegroundWindow(window);
    }
}

pub fn stop_staying_on_top(window: Handle) {
    unsafe { SetWindowPos(window, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE) };
}

/// Shows a message in front of the game, and waits until the player closes it.
pub fn show_error(title: &str, text: &str) {
    show_message(title, text, MB_ICONERROR);
}

/// As `show_error`, for something that the game survives.
pub fn show_information(title: &str, text: &str) {
    show_message(title, text, MB_ICONINFORMATION);
}

fn show_message(title: &str, text: &str, icon: u32) {
    let kind = icon | MB_SETFOREGROUND | MB_TOPMOST;
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide(title).as_ptr(), kind) };
}

struct FiberCall<'a> {
    run: &'a mut dyn FnMut(),
    caller: *mut c_void,
}

unsafe extern "system" fn run_on_fiber(call: *mut c_void) {
    let call = &mut *call.cast::<FiberCall>();
    (call.run)();
    SwitchToFiber(call.caller);
}

/// Runs `run` on this thread, but with a new stack of `stack_size` bytes. Returns false, without having
/// run it, if Windows does not provide the stack.
pub fn run_with_stack(stack_size: usize, run: &mut dyn FnMut()) -> bool {
    unsafe {
        let was_fiber = IsThreadAFiber() != 0;
        let caller = if was_fiber {
            current_fiber()
        } else {
            ConvertThreadToFiberEx(std::ptr::null_mut(), FIBER_FLAG_FLOAT_SWITCH)
        };
        if caller.is_null() {
            return false;
        }
        let mut call = FiberCall { run, caller };
        let parameter = (&raw mut call).cast();
        let fiber = CreateFiberEx(FIBER_COMMITTED, stack_size, FIBER_FLAG_FLOAT_SWITCH, run_on_fiber, parameter);
        if !fiber.is_null() {
            SwitchToFiber(fiber);
            DeleteFiber(fiber);
        }
        if !was_fiber {
            ConvertFiberToThread();
        }
        !fiber.is_null()
    }
}

/// `GetCurrentFiber`, which is a macro in the Windows headers.
unsafe fn current_fiber() -> *mut c_void {
    let fiber;
    std::arch::asm!("mov {}, gs:[0x20]", out(reg) fiber, options(nostack, readonly, preserves_flags));
    fiber
}

pub fn module_path(module: Module) -> Option<PathBuf> {
    let mut buffer = [0u16; 1024];
    let length = unsafe { GetModuleFileNameW(module, buffer.as_mut_ptr(), buffer.len() as u32) };
    let length = length as usize;
    if length == 0 || length >= buffer.len() {
        return None;
    }
    Some(PathBuf::from(OsString::from_wide(&buffer[..length])))
}

/// The exe and every DLL in the game.
pub fn loaded_modules() -> Vec<Module> {
    let mut modules = vec![std::ptr::null_mut(); 1024];
    let mut bytes_needed = 0;
    let size = std::mem::size_of_val(&modules[..]) as u32;
    let ok = unsafe { K32EnumProcessModules(GetCurrentProcess(), modules.as_mut_ptr(), size, &mut bytes_needed) };
    let count = if ok == 0 { 0 } else { bytes_needed as usize / std::mem::size_of::<Module>() };
    modules.truncate(count);
    modules
}

/// Major, minor and build.
pub fn windows_version() -> (u32, u32, u32) {
    let mut version = WindowsVersion { size: std::mem::size_of::<WindowsVersion>() as u32, numbers: [0; 4], service_pack: [0; 128] };
    unsafe { RtlGetVersion(&mut version) };
    let [major, minor, build, _platform] = version.numbers;
    (major, minor, build)
}

/// Code that we changed: its place, what we last wrote there, and the source file that did so.
#[derive(Clone)]
pub struct WrittenCode {
    pub address: usize,
    pub bytes: Vec<u8>,
    pub source: &'static str,
}

static WRITTEN_CODE: Mutex<Vec<WrittenCode>> = Mutex::new(Vec::new());

pub fn written_code() -> Vec<WrittenCode> {
    WRITTEN_CODE.try_lock().map(|written| written.clone()).unwrap_or_default() // a crash may have left it locked
}

fn remember_written_code(address: usize, bytes: &[u8], source: &'static str) {
    let Ok(mut written) = WRITTEN_CODE.lock() else { return };
    written.retain(|code| code.address != address);
    written.push(WrittenCode { address, bytes: bytes.to_vec(), source });
}

/// `crit_rules` for a place in `src/crit_rules.rs`.
fn source_name(place: &'static Location<'static>) -> &'static str {
    let file = place.file().rsplit(['/', '\\']).next().unwrap_or_default();
    file.strip_suffix(".rs").unwrap_or(file)
}

/// Changes executable memory, keeping the page's protection.
///
/// # Safety
/// The code must be valid for any thread running it, before, during and after.
#[track_caller]
pub unsafe fn write_code(address: *mut u8, bytes: &[u8]) -> bool {
    let mut previous = 0;
    if VirtualProtect(address.cast(), bytes.len(), PAGE_EXECUTE_READWRITE, &mut previous) == 0 {
        return false;
    }
    for (offset, &byte) in bytes.iter().enumerate() {
        address.add(offset).write_volatile(byte);
    }
    VirtualProtect(address.cast(), bytes.len(), previous, &mut previous);
    FlushInstructionCache(GetCurrentProcess(), address.cast(), bytes.len());
    remember_written_code(address as usize, bytes, source_name(Location::caller()));
    true
}

/// Where the executable copies are, and the source file that made each.
static EXECUTABLE_COPIES: Mutex<Vec<(Range<usize>, &str)>> = Mutex::new(Vec::new());

/// A new executable block holding `code`; it is never freed.
#[track_caller]
pub fn executable_copy(code: &[u8]) -> Option<*mut u8> {
    executable_copy_at(0, code, source_name(Location::caller()))
}

/// As `executable_copy`, but close enough to `address` for a `call` there to reach it.
#[track_caller]
pub fn executable_copy_near(address: usize, code: &[u8]) -> Option<*mut u8> {
    const REACH: usize = 0x7000_0000; // less than 2 GB, to leave room for the block itself
    let source = source_name(Location::caller());
    let start = address & !(ALLOCATION_STEP - 1);
    (ALLOCATION_STEP..REACH).step_by(ALLOCATION_STEP).find_map(|distance| {
        let below = start.checked_sub(distance).filter(|&place| place != 0);
        below
            .and_then(|place| executable_copy_at(place, code, source))
            .or_else(|| executable_copy_at(start + distance, code, source))
    })
}

/// None if there is no room at `place`. Windows chooses the place if it is 0.
fn executable_copy_at(place: usize, code: &[u8], source: &'static str) -> Option<*mut u8> {
    let place = place as *const c_void;
    let block = unsafe { VirtualAlloc(place, code.len(), MEM_COMMIT_AND_RESERVE, PAGE_EXECUTE_READWRITE) };
    let block = block.cast::<u8>();
    if block.is_null() {
        return None;
    }
    unsafe { block.copy_from_nonoverlapping(code.as_ptr(), code.len()) };
    if let Ok(mut blocks) = EXECUTABLE_COPIES.lock() {
        blocks.push((block as usize..block as usize + code.len(), source));
    }
    Some(block)
}

/// The source file that made the executable copy at `address`, and the distance from its start.
pub fn find_executable_copy(address: usize) -> Option<(&'static str, usize)> {
    let blocks = EXECUTABLE_COPIES.try_lock().ok()?; // a crash may have left it locked
    let (block, source) = blocks.iter().find(|(block, _)| block.contains(&address))?;
    Some((source, address - block.start))
}

/// Reads memory that may not be mapped, returning None instead of faulting.
pub fn read<T: Copy + Default>(address: usize) -> Option<T> {
    let mut value = T::default();
    let size = std::mem::size_of::<T>();
    let mut copied = 0;
    let ok = unsafe {
        ReadProcessMemory(GetCurrentProcess(), address, (&mut value as *mut T).cast(), size, &mut copied)
    };
    (ok != 0 && copied == size).then_some(value)
}

/// As `read`, for any number of bytes.
pub fn read_bytes(address: usize, length: usize) -> Option<Vec<u8>> {
    let mut bytes = vec![0u8; length];
    let mut copied = 0;
    let ok = unsafe {
        ReadProcessMemory(GetCurrentProcess(), address, bytes.as_mut_ptr().cast(), length, &mut copied)
    };
    (ok != 0 && copied == length).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_is_remembered_with_the_source_file_that_wrote_it() {
        let block = executable_copy(&[0x90; 8]).unwrap();
        assert_eq!(find_executable_copy(block as usize + 3), Some(("win", 3)));
        for bytes in [[0xCC, 0xCC], [0xC3, 0xC3]] {
            unsafe { write_code(block, &bytes) };
            let written: Vec<_> = written_code().into_iter().filter(|code| code.address == block as usize).collect();
            assert_eq!(written.len(), 1);
            assert_eq!((written[0].source, &written[0].bytes[..]), ("win", &bytes[..]));
        }
    }
}
