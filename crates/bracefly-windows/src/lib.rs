//! The Windows layer of Bracefly.
//!
//! It owns everything that calls Windows: the Win32 window and its message
//! loop, keyboard and text input, Direct3D 11 with the glyph atlas that
//! DirectWrite fills, the system's dialogs and context menus, and the file
//! services such as the replace of a saved file. The crate is empty on other
//! systems.

#![cfg(target_os = "windows")]
// Messages go through `bracefly_core::report!`, which never ends the editor.
#![warn(clippy::print_stderr)]

use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::OnceLock;

use crate::win32::{HANDLE, PCWSTR};

mod access;
mod appearance;
mod caret;
mod checks;
mod clipboard;
mod clock;
mod console;
mod debugging;
mod device;
mod dialog;
mod facts;
mod file;
mod guard;
#[cfg(test)]
mod hidden;
mod icon;
mod ime;
mod ipc;
mod keyboard;
mod memory;
mod menu;
mod mouse;
mod pictures;
mod platform;
mod process;
mod register;
mod render;
mod shape;
mod shell;
mod shells;
mod text;
mod title_bar;
mod update;
mod watch;
mod web;
mod win32;
mod window;

pub use dialog::show_last_message;
pub use guard::stand_apart;
pub use ipc::{Channel, claim, hand_over};
pub use memory::free_memory;
pub use platform::system_language;
pub use update::install;
pub use window::run;

/// The handle that `owned` closes, for a call of the system.
fn handle_of(owned: &OwnedHandle) -> HANDLE {
    HANDLE(owned.as_raw_handle())
}

/// The size of `T` as Windows wants it, above all in a structure that says its own.
#[expect(clippy::cast_possible_truncation, reason = "checked before")]
const fn size<T>() -> u32 {
    const { assert!(size_of::<T>() <= u32::MAX as usize) };
    size_of::<T>() as u32
}

/// `text` as Windows takes it: in UTF-16 with a zero at its end.
fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// Registers this program for Open with and the command line, or with `on`
/// false takes that back; returns whether it is done.
///
/// # Errors
///
/// If Windows refuses a change of the user's registry.
pub fn register(on: bool) -> Result<bool, bracefly_core::system_error::SystemError> {
    register::set_registered(on).map(|()| true)
}

/// Ends the process at once, after an error of the editor itself: no library
/// cleans up, which could wait for ever for a thread that is gone.
pub fn end_at_once() -> ! {
    use crate::win32::{GetCurrentProcess, TerminateProcess};
    // SAFETY: the handle names this process, and nothing runs after the call.
    unsafe {
        let _ = TerminateProcess(GetCurrentProcess(), FAILED);
    }
    std::process::abort()
}

/// The exit code of a program of Rust after an error of its own.
const FAILED: u32 = 101;

/// What [`start_editor`] says to the editor that it starts, which has no terminal although
/// the program that started it does. Without it that one would start another one, and so on.
pub const APART: &str = "--apart";

/// Starts this program as the editor in a process of its own.
///
/// # Errors
///
/// If the program's path is unknown or Windows cannot start it.
pub fn start_editor() -> std::io::Result<()> {
    start_alone(&std::env::current_exe()?, &[APART])
}

/// Starts `program` with `arguments`, words without a blank, in a process of its
/// own: without a console and without any handle of this process, so that a caller
/// that reads this program's output does not wait for it, and in the program's
/// folder, so that it holds no folder of the user.
fn start_alone(program: &Path, arguments: &[&str]) -> std::io::Result<()> {
    use crate::win32::{
        CREATE_NEW_PROCESS_GROUP, CloseHandle, CreateProcessW, DETACHED_PROCESS, PCWSTR,
        PROCESS_INFORMATION, PWSTR, STARTUPINFOW,
    };
    let application = wide(program);
    // A path on Windows holds no quotation mark.
    let mut line = OsString::from("\"");
    line.push(program);
    line.push("\"");
    for argument in arguments {
        line.push(" ");
        line.push(argument);
    }
    let mut line = wide(line);
    let folder = program.parent().map(wide);
    let startup = STARTUPINFOW {
        cb: size::<STARTUPINFOW>(),
        ..Default::default()
    };
    let mut information = PROCESS_INFORMATION::default();
    // SAFETY: the strings end in zeros and outlive the call; no handle is
    // inherited; the handles of the new process are closed below.
    unsafe {
        CreateProcessW(
            PCWSTR(application.as_ptr()),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            false,
            DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP,
            None,
            folder
                .as_ref()
                .map_or(PCWSTR::null(), |folder| PCWSTR(folder.as_ptr())),
            &raw const startup,
            &raw mut information,
        )?;
        let _ = CloseHandle(information.hThread);
        let _ = CloseHandle(information.hProcess);
    }
    Ok(())
}

/// Whether this program was started in a terminal, whose console it then has.
///
/// It is a console program that asks for no console of its own (its manifest's console
/// allocation policy), so that a start from Explorer or Open with shows none. Windows
/// before 11 24H2 does not know that and opens one, which would be seen for a moment. So
/// the installer puts another copy in place there, the same program marked as one with a
/// window. That one never has a console by itself and goes into that of the program that
/// started it.
#[must_use]
pub fn started_from_terminal() -> bool {
    use crate::win32::{FreeConsole, GetConsoleProcessList};
    if std::env::args_os().nth(1).is_some_and(|own| own == APART) {
        return false;
    }
    let mut processes = [0_u32; 4];
    // SAFETY: a query of the processes of this process's console.
    match unsafe { GetConsoleProcessList(&mut processes) } {
        0 => is_window_program() && join_console(),
        1 => {
            // SAFETY: the console holds this process only.
            unsafe {
                let _ = FreeConsole();
            }
            false
        }
        _ => true,
    }
}

/// Whether this copy of the program is marked as one with a window, in the head of its file,
/// which Windows has put into the memory as it is.
fn is_window_program() -> bool {
    use crate::win32::GetModuleHandleW;
    // SAFETY: the program is there as long as it runs. Its head begins at the number that
    // stands at 0x3C, and `make-installer.ps1` changes the number that is read here.
    unsafe {
        let Ok(program) = GetModuleHandleW(PCWSTR::null()) else {
            return false;
        };
        let start = program.0.cast_const().cast::<u8>();
        let head = start.add(0x3C).cast::<u32>().read_unaligned();
        start
            .add(head as usize + 0x5C)
            .cast::<u16>()
            .read_unaligned()
            == 2
    }
}

/// Goes into the console of the program that started this one, if that has one, and
/// returns whether it did.
fn join_console() -> bool {
    use crate::win32::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
        SetStdHandle,
    };
    // SAFETY: calls about the console and the handles of this process. Whoever started it
    // has made the handles, and they are open as long as it runs.
    unsafe {
        let outputs = [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE];
        let led = outputs.map(|output| (output, GetStdHandle(output)));
        let is_there = AttachConsole(ATTACH_PARENT_PROCESS).is_ok();
        // The console takes the place of a file or a pipe as well, which stays.
        for (output, handle) in led {
            if let Ok(handle) = handle
                && !handle.0.is_null()
            {
                let _ = SetStdHandle(output, handle);
            }
        }
        is_there
    }
}

/// The version of Windows: its major and its minor number, and that of its build.
fn version() -> (u32, u32, u32) {
    use crate::win32::{OSVERSIONINFOW, RtlGetVersion};
    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: size::<OSVERSIONINFOW>(),
        ..Default::default()
    };
    // SAFETY: the structure outlives the call and says its size.
    let _ = unsafe { RtlGetVersion(&raw mut version) };
    let (major, minor) = (version.dwMajorVersion, version.dwMinorVersion);
    (major, minor, version.dwBuildNumber)
}

/// The number of the build, by which what depends on the version of Windows goes.
fn build_number() -> u32 {
    static BUILD: OnceLock<u32> = OnceLock::new();
    *BUILD.get_or_init(|| version().2)
}

/// Windows with its number, such as "Windows 11 (10.0.26300)".
fn system_version() -> String {
    let (major, minor, build) = version();
    name_of_version(major, minor, build)
}

/// The name of a version of Windows. Windows 11 counts itself as 10.0, too; its builds
/// begin with 22000.
fn name_of_version(major: u32, minor: u32, build: u32) -> String {
    let name = if build < 22_000 { 10 } else { 11 };
    format!("Windows {name} ({major}.{minor}.{build})")
}

/// The folder of Windows for the user's local application data, where the
/// session lives; `None` when Windows does not name one.
#[must_use]
pub fn local_data_folder() -> Option<std::path::PathBuf> {
    known_folder(&crate::win32::FOLDERID_LocalAppData)
}

/// The folder of Windows for the user's application data that goes along to
/// other machines, where the settings live; `None` when Windows does not name
/// one.
#[must_use]
pub fn settings_folder() -> Option<std::path::PathBuf> {
    known_folder(&crate::win32::FOLDERID_RoamingAppData)
}

/// The path of the folder that Windows knows as `id`.
fn known_folder(id: &crate::win32::GUID) -> Option<std::path::PathBuf> {
    use crate::win32::{CoTaskMemFree, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    // SAFETY: the known folder's path comes as a string of the shell, which
    // is copied and then freed with the shell's allocator.
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let text = path.to_string();
        CoTaskMemFree(Some(path.0.cast_const().cast()));
        text.ok().map(std::path::PathBuf::from)
    }
}

#[cfg(test)]
mod tests {
    use super::{name_of_version, system_version};

    #[test]
    fn windows_tells_its_name_and_its_number() {
        let version = system_version();
        let build = { version.split("(10.0.").nth(1) }
            .and_then(|rest| rest.strip_suffix(')'))
            .and_then(|build| build.parse::<u32>().ok());
        // The oldest one is Windows 10 22H2, or a server that is as old.
        assert!(build.is_some_and(|build| build >= 19_045), "{version}");
        assert_eq!(name_of_version(10, 0, 19_045), "Windows 10 (10.0.19045)");
        assert_eq!(name_of_version(10, 0, 22_000), "Windows 11 (10.0.22000)");
    }
}
