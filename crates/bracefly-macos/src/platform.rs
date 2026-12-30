//! The services of macOS that the core asks for: replacing a file in one step,
//! the open panel, the save panel and the alerts that the system draws, and the
//! general pasteboard. In a check, where nobody answers an alert, what it would
//! say goes to standard error, and a panel for files is cancelled unless
//! [`ANSWER`] names a path.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::file::{MacReplace, file_url, io_error, rename_alone};
use block2::RcBlock;
use bracefly_core::file::{ReplaceFile, WriteOut};
use bracefly_core::pictures::Decoder;
use bracefly_core::programs::Environment;
use bracefly_core::system_error::SystemError;
use bracefly_core::terminal::{Launch, Shell};
use bracefly_core::ui::{
    self, App, Command, Event, Facts, Language, MenuEntry, Placement, Platform, SaveChoice,
    SaveQuestion, Starter, Task,
};
use bracefly_core::updates::Verifier;
use bracefly_core::watch::Watch;
use bracefly_core::web::Asker;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSAlertStyle,
    NSEventModifierFlags, NSModalResponseOK, NSOpenPanel, NSPasteboard, NSPasteboardTypeString,
    NSSavePanel,
};
use objc2_core_foundation::{CFString, CFUserNotification, kCFUserNotificationStopAlertLevel};
use objc2_foundation::{
    NSDate, NSFileManager, NSLocale, NSProcessInfo, NSRunLoop, NSString, NSTimeZone, NSURL,
};
use std::sync::Arc;
use std::time::Duration;

/// Shows `message` after an error of the editor itself, before that ends. The
/// error can have come up in the middle of a call of AppKit, so this box is
/// one that the system shows in a process of its own.
pub fn show_last_message(message: &str) {
    if in_a_check(message) {
        return;
    }
    let [name, message] = ["Bracefly", message].map(CFString::from_str);
    let (header, message) = (Some(&*name), Some(&*message));
    let level = kCFUserNotificationStopAlertLevel;
    let mut pressed = 0;
    // SAFETY: the texts live for the call, which writes the button pressed.
    unsafe {
        CFUserNotification::display_alert(
            0.0,
            level,
            None,
            None,
            None,
            header,
            message,
            None,
            None,
            None,
            &mut pressed,
        );
    }
}

/// Ends the process at once, after an error of the editor itself: no library
/// cleans up, which could wait for ever.
pub fn end_at_once() -> ! {
    unsafe extern "C" {
        safe fn _exit(status: i32) -> !;
    }
    // The exit code of a program of Rust after an error of its own.
    _exit(101)
}

/// The language of the interface: the one with the tag `chosen`, or that of
/// macOS, German when the first preferred language is German; German with the
/// Swiss spelling when the region is Switzerland or Liechtenstein.
#[must_use]
pub fn system_language(chosen: Option<&str>) -> Language {
    let first = || {
        let preferred = NSLocale::preferredLanguages().firstObject();
        preferred.map(|tag| tag.to_string()).unwrap_or_default()
    };
    let tag = chosen.map_or_else(first, str::to_owned);
    let region = NSLocale::currentLocale()
        .regionCode()
        .map(|code| code.to_string())
        .unwrap_or_default();
    Language::from_system(&tag, &region)
}

/// The services of macOS for the app of one window.
pub(crate) struct MacPlatform {
    pub(crate) mtm: MainThreadMarker,
    /// The number of the window whose app calls, for what comes back later.
    pub(crate) window: u64,
    /// The pasteboard of a service that takes or gives text, in the place of
    /// the clipboard.
    pub(crate) service: Option<Retained<NSPasteboard>>,
}

impl MacPlatform {
    /// The pasteboard for Copy and Paste.
    fn pasteboard(&self) -> Retained<NSPasteboard> {
        self.service
            .clone()
            .unwrap_or_else(NSPasteboard::generalPasteboard)
    }
}

impl ReplaceFile for MacPlatform {
    fn replace_file(&self, path: &Path, contents: &dyn WriteOut) -> io::Result<()> {
        MacReplace.replace_file(path, contents)
    }
}

impl Platform for MacPlatform {
    fn choose_file_to_open(&mut self) -> Option<PathBuf> {
        if in_a_check("dialog: open a file") {
            return answer();
        }
        let panel = NSOpenPanel::openPanel(self.mtm);
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(false);
        panel.setAllowsMultipleSelection(false);
        if panel.runModal() != NSModalResponseOK {
            return None;
        }
        let url = panel.URLs().firstObject()?;
        url_path(&url)
    }

    /// Open on macOS chooses a folder or a file in one panel.
    fn choose_to_open(&mut self) -> Option<PathBuf> {
        if in_a_check("dialog: open a file or a folder") {
            return answer();
        }
        let panel = NSOpenPanel::openPanel(self.mtm);
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(true);
        panel.setAllowsMultipleSelection(false);
        if panel.runModal() != NSModalResponseOK {
            return None;
        }
        let url = panel.URLs().firstObject()?;
        url_path(&url)
    }

    // The panel has no field for the type.
    fn choose_file_to_save(&mut self, suggested: &Path, _every_file: &str) -> Option<PathBuf> {
        if in_a_check(&format!("dialog: save {}", suggested.display())) {
            return answer();
        }
        let panel = NSSavePanel::savePanel(self.mtm);
        let name = suggested.file_name()?.to_string_lossy();
        panel.setNameFieldStringValue(&NSString::from_str(&name));
        // Without one that is there, the panel starts where it was last.
        if let Some(folder) = suggested.parent().filter(|folder| folder.is_dir()) {
            panel.setDirectoryURL(Some(&file_url(folder)));
        }
        if panel.runModal() != NSModalResponseOK {
            return None;
        }
        let url = panel.URL()?;
        url_path(&url)
    }

    fn system(&self) -> String {
        let version = NSProcessInfo::processInfo().operatingSystemVersion();
        let (major, minor) = (version.majorVersion, version.minorVersion);
        match version.patchVersion {
            0 => format!("macOS {major}.{minor}"),
            patch => format!("macOS {major}.{minor}.{patch}"),
        }
    }

    fn facts(&self) -> Facts {
        crate::facts::of(crate::window::with(self.window).as_deref())
    }

    fn show_folder(&mut self, folder: &Path) -> Result<(), SystemError> {
        crate::facts::show_folder(folder)
    }

    fn open_address(&mut self, address: &str) -> Result<(), SystemError> {
        crate::facts::open_address(address)
    }

    fn picture_decoder(&self) -> Option<Decoder> {
        Some(crate::pictures::decode)
    }

    fn ahead_of_greenwich(&self, at: i64) -> i64 {
        #[expect(clippy::cast_precision_loss, reason = "seconds, far below 2^52")]
        let at = NSDate::dateWithTimeIntervalSince1970(at as f64);
        let ahead = NSTimeZone::localTimeZone().secondsFromGMTForDate(&at);
        i64::try_from(ahead).unwrap_or(0)
    }

    fn ask_to_save(&mut self, question: &SaveQuestion) -> SaveChoice {
        if in_a_check(&question.text) {
            return SaveChoice::Cancel;
        }
        let alert = NSAlert::new(self.mtm);
        alert.setMessageText(&NSString::from_str(&question.text));
        alert.setInformativeText(&NSString::from_str(&question.warning));
        alert.addButtonWithTitle(&NSString::from_str(&question.save));
        // An alert gives ⌘ D and Escape by itself only to buttons with the
        // English names.
        let discard = alert.addButtonWithTitle(&NSString::from_str(&question.discard));
        discard.setKeyEquivalent(&NSString::from_str("d"));
        discard.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
        let cancel = alert.addButtonWithTitle(&NSString::from_str(&question.cancel));
        cancel.setKeyEquivalent(&NSString::from_str("\u{1B}"));
        match alert.runModal() {
            response if response == NSAlertFirstButtonReturn => SaveChoice::Save,
            response if response == NSAlertSecondButtonReturn => SaveChoice::Discard,
            _ => SaveChoice::Cancel,
        }
    }

    fn confirm(&mut self, question: &str, action: &str, cancel: &str) -> bool {
        confirm(self.mtm, question, (action, cancel), false)
    }

    fn confirm_with_care(&mut self, question: &str, action: &str, cancel: &str) -> bool {
        confirm(self.mtm, question, (action, cancel), true)
    }

    fn clipboard_text(&mut self) -> Option<String> {
        // SAFETY: the type is a constant of AppKit.
        let kind = unsafe { NSPasteboardTypeString };
        let text = self.pasteboard().stringForType(kind)?;
        Some(crate::plain(&text))
    }

    fn set_clipboard_text(&mut self, text: &str) -> bool {
        let pasteboard = self.pasteboard();
        pasteboard.clearContents();
        // Text on macOS ends its lines in line feeds, as the core hands it.
        // SAFETY: the type is a constant of AppKit.
        let kind = unsafe { NSPasteboardTypeString };
        pasteboard.setString_forType(&NSString::from_str(text), kind)
    }

    fn shortcut_label(&self, command: Command, language: Language) -> Option<String> {
        let label = crate::menu_bar::shortcut_label(self.mtm, command)?;
        Some(crate::menu::in_language(label, language))
    }

    fn wake_after(&mut self, delay: Duration) {
        crate::window::wake_after(self.window, delay);
    }

    fn fonts_of_one_width(&self) -> fn() -> Vec<String> {
        crate::text::fonts_of_one_width
    }

    fn run_in_background(&mut self, task: Task) {
        let window = self.window;
        std::thread::spawn(move || {
            if let Some(event) = task() {
                crate::window::post(window, event);
            }
        });
    }

    fn sender(&self) -> Arc<dyn Fn(Event) + Send + Sync> {
        let window = self.window;
        Arc::new(move |event| crate::window::post(window, event))
    }

    fn shells(&self) -> Vec<Shell> {
        crate::pty::shells()
    }

    fn starter(&self) -> Starter {
        Arc::new(|launch: &Launch<'_>| crate::process::start(launch).map_err(SystemError::from))
    }

    fn asker(&self) -> Asker {
        Arc::new(crate::web::ask)
    }

    fn verifier(&self) -> Verifier {
        crate::update::verify
    }

    fn can_be_updated(&self) -> bool {
        crate::update::can_be_updated()
    }

    fn environment(&self) -> Arc<dyn Fn() -> Environment + Send + Sync> {
        Arc::new(crate::process::surroundings)
    }

    fn watch(&mut self, watches: &[Watch]) {
        crate::watch::set(self.window, watches);
    }

    fn open_window(&mut self, app: Box<dyn App>, placement: Option<Placement>) {
        crate::window::open_window(self.mtm, app, placement);
    }

    fn raise_window(&mut self, id: u64) {
        crate::window::raise(id);
    }

    fn post_to_window(&mut self, id: u64, event: Event) {
        crate::window::post(id, event);
    }

    fn release_wait(&mut self, wait: u64) {
        crate::ipc::release(wait);
    }

    /// The command line tool in /usr/local/bin; Open with comes from the bundle
    /// and does not change.
    fn register(&mut self, on: bool) -> Result<Option<bool>, SystemError> {
        crate::register::set_registered(on).map(|outcome| match outcome {
            crate::register::Outcome::Done => Some(false),
            crate::register::Outcome::Cancelled => None,
        })
    }

    fn show_info(&mut self, message: &str) {
        if in_a_check(message) {
            return;
        }
        alert(self.mtm, message, NSAlertStyle::Informational).runModal();
    }

    fn placement(&self) -> Option<Placement> {
        crate::window::placement_of(self.window)
    }

    /// Asks every window, after the running call, and closes them all when none
    /// was cancelled.
    fn quit(&mut self) {
        dispatch2::DispatchQueue::main().exec_async(crate::window::quit_all);
    }

    fn file_writer(&self) -> Arc<dyn ReplaceFile + Send + Sync> {
        Arc::new(MacReplace)
    }

    /// Closes the window of this app, as its close button does, after the
    /// running call: the app is asked whether it may.
    fn close_window(&mut self) {
        let window = self.window;
        dispatch2::DispatchQueue::main().exec_async(move || crate::window::close(window));
    }

    fn language(&self, chosen: Option<&str>) -> Language {
        system_language(chosen)
    }

    fn show_error(&mut self, message: &str) {
        if in_a_check(message) {
            return;
        }
        if crate::window::has_launched() {
            return warn(self.mtm, message);
        }
        // The window that a start opens shows first.
        let message = message.to_owned();
        dispatch2::DispatchQueue::main().exec_async(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                warn(mtm, &message);
            }
        });
    }

    fn show_context_menu(&mut self, entries: &[MenuEntry], at: (f32, f32)) {
        // Nobody would close it in a check.
        if in_a_check(&format!("menu: {}", MenuEntry::in_a_line(entries))) {
            return;
        }
        let (window, entries) = (self.window, entries.to_vec());
        let shows = RcBlock::new(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                crate::window::pop_up_menu(mtm, window, &entries, at);
            }
        });
        // Not through the main queue: that hands out nothing else until the call returns,
        // and the window goes on below the menu.
        // SAFETY: the block holds nothing of this thread.
        unsafe { NSRunLoop::mainRunLoop().performBlock(&shows) };
    }

    /// Gives an entry another name, unless one has it already: the editor looks
    /// for that before, but another program can make one in the same moment.
    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), SystemError> {
        // In other letters it is that of the entry itself on most drives.
        let lower = |path: &Path| crate::composed(&path.to_string_lossy()).to_lowercase();
        let done = if lower(from) == lower(to) {
            fs::rename(from, to)
        } else {
            rename_alone(from, to)
        };
        done.map_err(SystemError::from)
    }

    /// Moves the entry to the trash through the file manager, as Finder's Move
    /// to Trash does.
    fn move_to_trash(&mut self, path: &Path) -> Result<bool, SystemError> {
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&file_url(path), None)
            .map_err(|error| io_error(&error).into())
            .map(|()| true)
    }

    fn has_keys_of_macos(&self) -> bool {
        true
    }
}

/// Shows `message` in a box until the user closes it.
fn warn(mtm: MainThreadMarker, message: &str) {
    alert(mtm, message, NSAlertStyle::Warning).runModal();
}

/// An alert of `style` with `message`, whose first paragraph stands out.
fn alert(mtm: MainThreadMarker, message: &str, style: NSAlertStyle) -> Retained<NSAlert> {
    let (headline, more) = ui::headline(message);
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(style);
    alert.setMessageText(&NSString::from_str(headline));
    alert.setInformativeText(&NSString::from_str(more));
    alert
}

/// Asks `question`, to which the button `yes` agrees; whether the user did. `with_care`
/// Return presses no button: that one takes a click, or the space bar where the system
/// lets the keys go to buttons.
fn confirm(
    mtm: MainThreadMarker,
    question: &str,
    (yes, no): (&str, &str),
    with_care: bool,
) -> bool {
    if in_a_check(question) {
        return true;
    }
    let style = if with_care {
        NSAlertStyle::Warning
    } else {
        NSAlertStyle::Informational
    };
    let alert = alert(mtm, question, style);
    let agree = alert.addButtonWithTitle(&NSString::from_str(yes));
    if with_care {
        agree.setKeyEquivalent(&NSString::from_str(""));
    }
    // An alert gives Escape by itself only to a button named Cancel.
    alert
        .addButtonWithTitle(&NSString::from_str(no))
        .setKeyEquivalent(&NSString::from_str("\u{1B}"));
    alert.runModal() == NSAlertFirstButtonReturn
}

/// Whether a check runs, where nobody answers an alert or closes a menu;
/// `message` then goes to standard error.
fn in_a_check(message: &str) -> bool {
    let quiet = crate::window::quiet();
    if quiet {
        bracefly_core::report!("{message}");
    }
    quiet
}

/// The variable with the path that a panel for files answers in a check.
const ANSWER: &str = "BRACEFLY_CHOOSE";

/// What a panel for files answers in a check.
fn answer() -> Option<PathBuf> {
    std::env::var_os(ANSWER).map(PathBuf::from)
}

/// The path of a file URL.
fn url_path(url: &NSURL) -> Option<PathBuf> {
    Some(PathBuf::from(url.path()?.to_string()))
}

#[cfg(test)]
mod tests {
    use super::system_language;
    use bracefly_core::ui::Language;

    #[test]
    fn a_chosen_language_counts_before_that_of_the_system() {
        assert_eq!(system_language(Some("en")), Language::English);
        let german = system_language(Some("de"));
        assert!(matches!(german, Language::German | Language::SwissGerman));
    }
}
