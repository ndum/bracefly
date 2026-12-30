//! The macOS layer of Bracefly.
//!
//! It owns everything that calls macOS: the AppKit window and the menu bar,
//! keyboard and text input through the system's text input client, Metal with
//! the glyph atlas that Core Text fills, the system's dialogs and context
//! menus, and the file services such as the replace of a saved file.
//!
//! The code can be checked on Windows with `cargo check --target
//! aarch64-apple-darwin` and runs only on a Mac with macOS 27.
//!
//! Only the translation of the input, the list of the menu bar, the frames
//! that are owed and the places in a text as macOS counts them are free of
//! system calls; they are built on every system, so that their tests run on
//! Windows too.

// Messages go through `bracefly_core::report!`, which never ends the editor.
#![warn(clippy::print_stderr)]

#[cfg(target_os = "macos")]
mod access;
#[cfg(target_os = "macos")]
mod facts;
#[cfg(target_os = "macos")]
mod file;
#[cfg_attr(
    all(not(target_os = "macos"), not(test)),
    expect(dead_code, reason = "used by the window, which exists on macOS only")
)]
mod input;
#[cfg(target_os = "macos")]
mod ipc;
#[cfg(target_os = "macos")]
mod memory;
#[cfg_attr(
    all(not(target_os = "macos"), not(test)),
    expect(dead_code, reason = "used by the menu bar, which exists on macOS only")
)]
mod menu;
#[cfg(target_os = "macos")]
mod menu_bar;
#[cfg_attr(
    all(not(target_os = "macos"), not(test)),
    expect(dead_code, reason = "used by the window, which exists on macOS only")
)]
mod owed;
#[cfg(target_os = "macos")]
mod pictures;
#[cfg(target_os = "macos")]
mod platform;
#[cfg(target_os = "macos")]
mod process;
#[cfg(target_os = "macos")]
mod pty;
#[cfg(target_os = "macos")]
mod register;
#[cfg(target_os = "macos")]
mod render;
#[cfg(target_os = "macos")]
mod shape;
#[cfg(target_os = "macos")]
mod text;
#[cfg_attr(
    all(not(target_os = "macos"), not(test)),
    expect(dead_code, reason = "used by the elements, which exist on macOS only")
)]
mod units;
#[cfg(target_os = "macos")]
mod update;
#[cfg(target_os = "macos")]
mod watch;
#[cfg(target_os = "macos")]
mod web;
#[cfg(target_os = "macos")]
mod window;

#[cfg(target_os = "macos")]
pub use ipc::{Channel, claim, hand_over, start_editor, started_from_terminal};
#[cfg(target_os = "macos")]
pub use memory::free_memory;
#[cfg(target_os = "macos")]
pub use platform::{end_at_once, show_last_message, system_language};
#[cfg(target_os = "macos")]
pub use update::install;
#[cfg(target_os = "macos")]
pub use window::run;

/// The text of `string`. One from another program can hold half of a sign that takes two
/// units, for which there is no UTF-8: it becomes the sign for what is unknown.
#[cfg(target_os = "macos")]
fn plain(string: &objc2_foundation::NSString) -> String {
    use objc2_core_foundation::CFString;
    let string = std::ptr::from_ref(string).cast::<CFString>();
    // SAFETY: both are the same object to macOS, and this one lives as long as the call.
    unsafe { &*string }.to_string()
}

/// `name` with its letters and their accents in one piece, for the names of files that
/// other programs wrote with the accents apart ([`bracefly_core::spelling`]).
#[cfg(target_os = "macos")]
#[must_use]
pub fn composed(name: &str) -> String {
    let name = objc2_foundation::NSString::from_str(name);
    plain(&name.precomposedStringWithCanonicalMapping())
}

/// Puts the command into the folder for commands, or with `on` false takes it
/// away; returns whether it is done, and not when the user cancelled the
/// question of macOS for a password.
///
/// # Errors
///
/// If macOS refuses it, or another program has the name.
#[cfg(target_os = "macos")]
pub fn register(on: bool) -> Result<bool, bracefly_core::system_error::SystemError> {
    register::set_registered(on).map(|outcome| matches!(outcome, register::Outcome::Done))
}

/// The folder of macOS for the user's application data, Application Support,
/// where the session lives; `None` when macOS does not name one.
#[cfg(target_os = "macos")]
#[must_use]
pub fn local_data_folder() -> Option<std::path::PathBuf> {
    use objc2_foundation::{NSFileManager, NSSearchPathDirectory, NSSearchPathDomainMask};
    let url = NSFileManager::defaultManager()
        .URLsForDirectory_inDomains(
            NSSearchPathDirectory::ApplicationSupportDirectory,
            NSSearchPathDomainMask::UserDomainMask,
        )
        .firstObject()?;
    url.path()
        .map(|path| std::path::PathBuf::from(path.to_string()))
}

/// The folder of macOS for the settings, which is Application Support as well:
/// only the system writes the files in its folder Preferences.
#[cfg(target_os = "macos")]
#[must_use]
pub fn settings_folder() -> Option<std::path::PathBuf> {
    local_data_folder()
}

/// An error of the macOS layer, as a sentence that says what failed.
#[cfg(target_os = "macos")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(String);

#[cfg(target_os = "macos")]
impl Error {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

#[cfg(target_os = "macos")]
impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[cfg(target_os = "macos")]
impl std::error::Error for Error {}
