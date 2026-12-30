//! The services of Windows for the core, made for each call of an app.

use crate::size;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bracefly_core::debug::line::Connector;
use bracefly_core::file::{ReplaceFile, WriteOut};
use bracefly_core::pictures::Decoder;
use bracefly_core::programs::Environment;
use bracefly_core::system_error::SystemError;
use bracefly_core::terminal::{Launch, Shell};
use bracefly_core::ui::{
    App, BarMenu, Command, Event, Facts, Language, MenuEntry, Placement, Platform, SaveChoice,
    SaveQuestion, Starter, Task,
};
use bracefly_core::updates::Verifier;
use bracefly_core::watch::Watch;
use bracefly_core::web::Asker;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Globalization::{GetUserDefaultLocaleName, GetUserDefaultUILanguage};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, IsIconic, PostMessageW, SHOW_WINDOW_CMD, SW_RESTORE, SW_SHOWMAXIMIZED,
    SW_SHOWMINIMIZED, SetForegroundWindow, SetTimer, ShowWindow, WINDOWPLACEMENT, WM_CLOSE,
    WPF_RESTORETOMAXIMIZED,
};

use crate::keyboard;
use crate::window::{
    MENU_BAR_REQUEST, MENU_REQUEST, Menu, Menus, QUIT_REQUEST, WAKE_TIMER, create_window, post_box,
    post_event, quiet, window_of,
};

/// The replace of Windows for threads: a temporary file and ReplaceFileW.
struct WindowsReplace;

impl ReplaceFile for WindowsReplace {
    fn replace_file(&self, path: &Path, contents: &dyn WriteOut) -> std::io::Result<()> {
        crate::file::replace_file(path, contents)
    }
}

/// The services of Windows for the core: replacing a file, the dialogs of
/// the system and the watches of folders, made for each call of the app.
pub(crate) struct WindowsPlatform {
    pub(crate) window: HWND,
}

impl ReplaceFile for WindowsPlatform {
    fn replace_file(&self, path: &Path, contents: &dyn WriteOut) -> std::io::Result<()> {
        crate::file::replace_file(path, contents)
    }
}

impl Platform for WindowsPlatform {
    fn choose_file_to_open(&mut self) -> Option<PathBuf> {
        crate::dialog::choose_file_to_open(self.window)
    }

    fn choose_file_to_save(&mut self, suggested: &Path, every_file: &str) -> Option<PathBuf> {
        crate::dialog::choose_file_to_save(self.window, suggested, every_file)
    }

    fn choose_to_open(&mut self) -> Option<PathBuf> {
        crate::dialog::choose_folder(self.window)
    }

    fn system(&self) -> String {
        crate::system_version()
    }

    fn facts(&self) -> Facts {
        crate::facts::of(self.window)
    }

    fn show_folder(&mut self, folder: &Path) -> Result<(), SystemError> {
        crate::facts::show_folder(self.window, folder)
    }

    fn open_address(&mut self, address: &str) -> Result<(), SystemError> {
        crate::facts::open_address(self.window, address)
    }

    fn picture_decoder(&self) -> Option<Decoder> {
        Some(crate::pictures::decode)
    }

    fn ahead_of_greenwich(&self, at: i64) -> i64 {
        crate::clock::ahead_of_greenwich(at)
    }

    fn ask_to_save(&mut self, question: &SaveQuestion) -> SaveChoice {
        crate::dialog::ask_to_save(self.window, question)
    }

    fn confirm(&mut self, question: &str, action: &str, cancel: &str) -> bool {
        crate::dialog::confirm(self.window, question, (action, cancel), false)
    }

    fn confirm_with_care(&mut self, question: &str, action: &str, cancel: &str) -> bool {
        crate::dialog::confirm(self.window, question, (action, cancel), true)
    }

    fn show_error(&mut self, message: &str) {
        crate::dialog::show_error(self.window, message);
    }

    fn clipboard_text(&mut self) -> Option<String> {
        crate::clipboard::text(self.window)
    }

    fn set_clipboard_text(&mut self, text: &str) -> bool {
        crate::clipboard::set_text(self.window, text)
    }

    fn shortcut_label(&self, command: Command, language: Language) -> Option<String> {
        keyboard::label(command, language)
    }

    fn language(&self, chosen: Option<&str>) -> Language {
        system_language(chosen)
    }

    fn close_window(&mut self) {
        // SAFETY: posting a message to the window of this platform; the
        // window procedure handles it as a click on the close button.
        unsafe {
            let _ = PostMessageW(Some(self.window), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }

    fn wake_after(&mut self, delay: Duration) {
        // Whole milliseconds, and none too few: a timer that fires early
        // wakes the app for nothing.
        let milliseconds = delay.as_nanos().div_ceil(1_000_000).max(1);
        let milliseconds = u32::try_from(milliseconds).unwrap_or(u32::MAX);
        // SAFETY: a timer of this window, which the window procedure stops
        // when it fires; setting it again replaces the earlier one.
        unsafe {
            SetTimer(Some(self.window), WAKE_TIMER, milliseconds, None);
        }
    }

    fn fonts_of_one_width(&self) -> fn() -> Vec<String> {
        crate::text::fonts_of_one_width
    }

    fn run_in_background(&mut self, task: Task) {
        // A window handle is a number that any thread may post to.
        let window = self.window.0 as isize;
        std::thread::spawn(move || {
            if let Some(event) = task() {
                post_event(HWND(window as *mut std::ffi::c_void), event);
            }
        });
    }

    fn sender(&self) -> Arc<dyn Fn(Event) + Send + Sync> {
        // A window handle is a number that any thread may post to.
        let window = self.window.0 as isize;
        Arc::new(move |event| post_event(HWND(window as *mut std::ffi::c_void), event))
    }

    fn shells(&self) -> Vec<Shell> {
        crate::shells::all()
    }

    fn starter(&self) -> Starter {
        Arc::new(|launch: &Launch<'_>| {
            let started = crate::process::start(launch).map_err(std::io::Error::from);
            started.map_err(SystemError::from)
        })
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

    fn connector(&self) -> Connector {
        crate::debugging::connector()
    }

    fn environment(&self) -> Arc<dyn Fn() -> Environment + Send + Sync> {
        Arc::new(crate::process::surroundings)
    }

    fn show_context_menu(&mut self, entries: &[MenuEntry], at: (f32, f32)) {
        // Nobody would close it in a check.
        if quiet() {
            bracefly_core::report!("menu: {}", MenuEntry::in_a_line(entries));
            return;
        }
        post_box::<Menu>(self.window, MENU_REQUEST, (entries.to_vec(), at));
    }

    fn show_menus(&mut self, menus: Vec<BarMenu>, first: usize, by_key: bool) {
        if quiet() {
            for menu in &menus {
                bracefly_core::report!("menu: {}", MenuEntry::in_a_line(&menu.entries));
            }
            return;
        }
        post_box::<Menus>(self.window, MENU_BAR_REQUEST, (menus, first, by_key));
    }

    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), SystemError> {
        let rename = || crate::file::rename(from, to);
        crate::watch::without(from, rename).map_err(SystemError::from)
    }

    fn move_to_trash(&mut self, path: &Path) -> Result<bool, SystemError> {
        crate::watch::without(path, || crate::shell::move_to_trash(self.window, path))
    }

    /// Ctrl+Y does nothing outside the text, and Alt+Down, which opens the list
    /// of a search field, is no menu's key.
    fn has_keys_of_macos(&self) -> bool {
        false
    }

    fn file_writer(&self) -> Arc<dyn ReplaceFile + Send + Sync> {
        Arc::new(WindowsReplace)
    }

    fn watch(&mut self, watches: &[Watch]) {
        crate::watch::set(self.window, watches);
    }

    fn open_window(&mut self, app: Box<dyn App>, placement: Option<Placement>) {
        // SAFETY: a window of this thread, made while a call of another
        // window's app runs; its app starts after that call.
        if let Err(error) = unsafe { create_window(app, placement, None) } {
            bracefly_core::report!("bracefly: a window cannot be opened: {error}");
        }
    }

    fn raise_window(&mut self, id: u64) {
        if let Some(window) = window_of(id) {
            // SAFETY: a window of this thread, brought to the front.
            unsafe {
                if quiet() {
                    return;
                }
                if IsIconic(window).as_bool() {
                    let _ = ShowWindow(window, SW_RESTORE);
                }
                let _ = SetForegroundWindow(window);
            }
        }
    }

    fn placement(&self) -> Option<Placement> {
        let mut place = WINDOWPLACEMENT {
            length: size::<WINDOWPLACEMENT>(),
            ..WINDOWPLACEMENT::default()
        };
        // SAFETY: the window of this platform and a structure of its size.
        unsafe { GetWindowPlacement(self.window, &raw mut place) }.ok()?;
        let rect = place.rcNormalPosition;
        let is = |state: SHOW_WINDOW_CMD| u32::try_from(state.0) == Ok(place.showCmd);
        // A minimized window comes back as it was before.
        let was_maximized = place.flags.contains(WPF_RESTORETOMAXIMIZED);
        Some(Placement {
            x: rect.left,
            y: rect.top,
            width: u32::try_from(rect.right - rect.left).unwrap_or_default(),
            height: u32::try_from(rect.bottom - rect.top).unwrap_or_default(),
            maximized: is(SW_SHOWMAXIMIZED) || is(SW_SHOWMINIMIZED) && was_maximized,
        })
    }

    fn quit(&mut self) {
        // SAFETY: posting to the window of this platform; the window
        // procedure asks every window once the running call has ended.
        unsafe {
            let _ = PostMessageW(Some(self.window), QUIT_REQUEST, WPARAM(0), LPARAM(0));
        }
    }

    fn post_to_window(&mut self, id: u64, event: Event) {
        if let Some(window) = window_of(id) {
            post_event(window, event);
        }
    }

    fn release_wait(&mut self, wait: u64) {
        crate::ipc::release(wait);
    }

    fn register(&mut self, on: bool) -> Result<Option<bool>, SystemError> {
        crate::register::set_registered(on).map(|()| Some(true))
    }

    fn show_info(&mut self, message: &str) {
        crate::dialog::show_info(self.window, message);
    }
}

/// The language of the interface: the one with the tag `chosen`, or that of
/// Windows, German when the user's display language is German; German with the
/// Swiss spelling when the regional format is that of Switzerland or
/// Liechtenstein.
#[must_use]
pub fn system_language(chosen: Option<&str>) -> Language {
    let mut name = [0_u16; 85];
    // SAFETY: plain queries of the user's settings; the buffer has the
    // documented size LOCALE_NAME_MAX_LENGTH.
    let (display, length) = unsafe {
        (
            GetUserDefaultUILanguage(),
            GetUserDefaultLocaleName(&mut name),
        )
    };
    // The length counts the closing null; zero means failure.
    let length = usize::try_from(length).unwrap_or(0).saturating_sub(1);
    let locale = String::from_utf16_lossy(&name[..length.min(name.len())]);
    let region = locale.rsplit('-').next().unwrap_or_default();
    // The primary language of the LANGID; 0x07 is LANG_GERMAN.
    let own = if display & 0x3FF == 0x07 { "de" } else { "en" };
    Language::from_system(chosen.unwrap_or(own), region)
}
