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

use windows::Win32::Foundation::HANDLE;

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
    use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
    // SAFETY: the handle names this process, and nothing runs after the call.
    unsafe {
        let _ = TerminateProcess(GetCurrentProcess(), FAILED);
    }
    std::process::abort()
}

/// The exit code of a program of Rust after an error of its own.
const FAILED: u32 = 101;

/// Starts this program as the editor in a process of its own.
///
/// # Errors
///
/// If the program's path is unknown or Windows cannot start it.
pub fn start_editor() -> std::io::Result<()> {
    start_alone(&std::env::current_exe()?, &[])
}

/// Starts `program` with `arguments`, words without a blank, in a process of its
/// own: without a console and without any handle of this process, so that a caller
/// that reads this program's output does not wait for it, and in the program's
/// folder, so that it holds no folder of the user.
fn start_alone(program: &Path, arguments: &[&str]) -> std::io::Result<()> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        CREATE_NEW_PROCESS_GROUP, CreateProcessW, DETACHED_PROCESS, PROCESS_INFORMATION,
        STARTUPINFOW,
    };
    use windows::core::{PCWSTR, PWSTR};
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

/// Whether this program runs in a console that others share, such as a
/// terminal's. The program is a console program that asks for no console of its
/// own (its manifest's console allocation policy), so that a start from
/// Explorer or Open with shows none; an older Windows gives it one anyway,
/// which is let go here.
#[must_use]
pub fn started_from_terminal() -> bool {
    use windows::Win32::System::Console::{FreeConsole, GetConsoleProcessList};
    let mut processes = [0_u32; 4];
    // SAFETY: a query of the processes of this process's console.
    let count = unsafe { GetConsoleProcessList(&mut processes) };
    if count == 1 {
        // SAFETY: the console holds this process only.
        unsafe {
            let _ = FreeConsole();
        }
    }
    count > 1
}

/// Windows with its number, such as "Windows 11 (10.0.26300)". Windows 11
/// counts itself as 10.0, too; its builds begin with 22000.
fn system_version() -> String {
    use windows::Wdk::System::SystemServices::RtlGetVersion;
    use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: size::<OSVERSIONINFOW>(),
        ..Default::default()
    };
    // SAFETY: the structure outlives the call and says its size.
    let _ = unsafe { RtlGetVersion(&raw mut version) };
    let build = version.dwBuildNumber;
    let name = if build < 22_000 { 10 } else { 11 };
    let (major, minor) = (version.dwMajorVersion, version.dwMinorVersion);
    format!("Windows {name} ({major}.{minor}.{build})")
}

/// The folder of Windows for the user's local application data, where the
/// session lives; `None` when Windows does not name one.
#[must_use]
pub fn local_data_folder() -> Option<std::path::PathBuf> {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_LocalAppData)
}

/// The folder of Windows for the user's application data that goes along to
/// other machines, where the settings live; `None` when Windows does not name
/// one.
#[must_use]
pub fn settings_folder() -> Option<std::path::PathBuf> {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_RoamingAppData)
}

/// The path of the folder that Windows knows as `id`.
fn known_folder(id: &windows::core::GUID) -> Option<std::path::PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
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
    use super::system_version;

    #[test]
    fn windows_tells_its_name_and_its_number() {
        let version = system_version();
        let build = version
            .strip_prefix("Windows 11 (10.0.")
            .and_then(|rest| rest.strip_suffix(')'))
            .and_then(|build| build.parse::<u32>().ok());
        assert!(build.is_some_and(|build| build >= 22_000), "{version}");
    }
}
