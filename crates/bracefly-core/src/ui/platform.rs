//! What the editor wants of the system. Each layer has it once, and so do the tests.

use crate::debug::line::{self, Connector};
use crate::file::{RenameReplace, ReplaceFile, WriteError};
use crate::pictures::Decoder;
use crate::programs::Environment;
use crate::system_error::SystemError;
use crate::terminal::{Launch, Running, Shell};
use crate::updates::Verifier;
use crate::watch::Watch;
use crate::web::Asker;
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use super::{App, BarMenu, Command, Event, Language, MenuEntry, Starter, Task};
/// What came of writing changed settings into their file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsWrite {
    /// The file has them.
    Done,
    /// A newer write had the file first, so they still wait.
    Late,
    /// The file is no TOML, or would be none with them.
    Refused,
    /// The file could not be read or written.
    Failed(WriteError),
}

/// What the system says of the computer and of the program at the moment, for the
/// section About of the settings. What it does not know is empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// What draws the window: the interface of the system and the card.
    pub graphics: String,
    /// The size of the screen that the window is on, in its pixels.
    pub screen: Option<(u32, u32)>,
    /// How many bytes of memory the program has.
    pub memory: Option<u64>,
    /// How long it took from the start of the program to its first frame.
    pub first_frame: Option<Duration>,
    /// How long the program has run.
    pub running: Option<Duration>,
}

/// Where a window stands on the screen and how large it is, as its system
/// counts: on Windows the screen pixels of the window's normal rectangle, on
/// macOS the points of its frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    /// The left edge.
    pub x: i32,
    /// The top edge on Windows, the bottom edge on macOS.
    pub y: i32,
    /// The width.
    pub width: u32,
    /// The height.
    pub height: u32,
    /// Whether the window fills the screen as the system's maximised or
    /// zoomed state.
    pub maximized: bool,
}

/// The answer to the question before a file with unsaved changes is closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveChoice {
    /// Save the file, then close it.
    Save,
    /// Close the file without saving.
    Discard,
    /// Keep the file open.
    Cancel,
}

/// The question before a file with unsaved changes is closed, with the names of
/// the buttons for a system that lets them have one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveQuestion {
    /// The question, to which Save says yes and Discard no.
    pub text: String,
    /// What Discard does with the changes.
    pub warning: Cow<'static, str>,
    /// The button for [`SaveChoice::Save`].
    pub save: Cow<'static, str>,
    /// The button for [`SaveChoice::Discard`].
    pub discard: Cow<'static, str>,
    /// The button for [`SaveChoice::Cancel`].
    pub cancel: Cow<'static, str>,
}

/// The services of the system that the core asks the platform layer for:
/// replacing a file in one step, the dialogs the system draws and the
/// clipboard.
pub trait Platform: ReplaceFile {
    /// Shows the system's dialog for opening a file; `None` when the user
    /// cancels it.
    fn choose_file_to_open(&mut self) -> Option<PathBuf>;

    /// Shows the system's dialog of Open: for a folder on Windows, for a folder
    /// or a file on macOS; `None` when the user cancels it.
    fn choose_to_open(&mut self) -> Option<PathBuf> {
        self.choose_file_to_open()
    }

    /// Shows the system's dialog for saving a file under a new name, with
    /// the name of `suggested` and in its folder, if it has one; `None` when
    /// the user cancels it. `every_file` names files of every type, for a
    /// dialog that has a field for the type.
    fn choose_file_to_save(&mut self, suggested: &Path, every_file: &str) -> Option<PathBuf>;

    /// The system and its version, such as "macOS 27.1".
    fn system(&self) -> String;

    /// What it says of the computer and of the program at the moment.
    fn facts(&self) -> Facts {
        Facts::default()
    }

    /// Shows `folder` in the file manager of the system.
    ///
    /// # Errors
    ///
    /// Why the system did not show it.
    fn show_folder(&mut self, folder: &Path) -> Result<(), SystemError>;

    /// Opens `address`, one of the web or for a mail, in the program that the user has
    /// for it.
    ///
    /// # Errors
    ///
    /// Why the system did not open it.
    fn open_address(&mut self, address: &str) -> Result<(), SystemError>;

    /// What decodes the pictures of a preview, for a thread; `None` where none of
    /// them show.
    fn picture_decoder(&self) -> Option<Decoder> {
        None
    }

    /// How many seconds the clock of the user is ahead of that of Greenwich at the
    /// moment `at`, in seconds since 1970; less than zero west of it.
    fn ahead_of_greenwich(&self, at: i64) -> i64;

    /// Asks `question` before a file with unsaved changes is closed.
    fn ask_to_save(&mut self, question: &SaveQuestion) -> SaveChoice;

    /// Asks the user `question`, to which a button with the name `action` says
    /// yes and one with the name `cancel` no; false when the user cancels. Its
    /// first paragraph is the [`headline`].
    fn confirm(&mut self, question: &str, action: &str, cancel: &str) -> bool;

    /// The same where yes has programs of somebody else run or loses something
    /// for good. Enter does not say yes there, because it can come from a user
    /// who was still typing when the box came up.
    fn confirm_with_care(&mut self, question: &str, action: &str, cancel: &str) -> bool;

    /// Tells the user that something failed.
    fn show_error(&mut self, message: &str);

    /// Shows the context menu with `entries` that the system draws, at `at` in
    /// physical pixels from the top left corner of the window. It opens after
    /// this call, so that the window goes on drawing and saving below it, and
    /// the chosen entry comes back as an [`Event::Command`].
    fn show_context_menu(&mut self, _entries: &[MenuEntry], _at: (f32, f32)) {}

    /// Opens the menu `first` of the title bar that the editor draws; the
    /// pointer over another name and the arrow keys then go from one menu to
    /// the next. `by_key` when a key asked for it, so that the first entry is
    /// chosen. It opens after this call as a context menu does, and the app
    /// learns by [`Event::MenuOpen`] which one is open.
    fn show_menus(&mut self, _menus: Vec<BarMenu>, _first: usize, _by_key: bool) {}

    /// Moves the file or folder at `path` to the system's trash; returns
    /// whether it is gone. What the trash cannot take, as on a drive of the
    /// network, Windows asks about before it deletes it for good, and the user
    /// can say no.
    ///
    /// # Errors
    ///
    /// Why the system did not move it there.
    fn move_to_trash(&mut self, path: &Path) -> Result<bool, SystemError>;

    /// Gives the entry at `from` the path `to` in the same folder, where
    /// nothing else lies; that a window watches a folder in it does not stand
    /// in the way.
    ///
    /// # Errors
    ///
    /// Why the system did not rename it.
    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), SystemError> {
        std::fs::rename(from, to).map_err(SystemError::from)
    }

    /// Whether the keys are those of macOS, whose menu takes some that mean
    /// something else outside the text: ⌘ ⌫, the key of Delete Line, moves the
    /// chosen entry of the file tree to the trash and deletes in a field as far
    /// as the start of its line, and ⌥ ↓, the key of Shrink Selection, opens
    /// the list of what a search field had before.
    fn has_keys_of_macos(&self) -> bool;

    /// The text on the system's clipboard, if it holds text.
    fn clipboard_text(&mut self) -> Option<String>;

    /// Puts `text` on the system's clipboard, its lines ending in line
    /// feeds; the platform layer writes them as its system expects. Returns
    /// whether it is there: another program can keep the clipboard for itself.
    fn set_clipboard_text(&mut self, text: &str) -> bool;

    /// The shortcut of `command` as the system writes it, such as
    /// "Ctrl+Shift+A" on Windows or "⇧⌘A" on macOS, for the command palette,
    /// with the names that the keys have in `language`; `None` for a command
    /// without one.
    fn shortcut_label(&self, _command: Command, _language: Language) -> Option<String> {
        None
    }

    /// What gathers the names of the installed fonts whose characters all have
    /// one width, in any order. It opens each font, so it is for a thread.
    fn fonts_of_one_width(&self) -> fn() -> Vec<String> {
        Vec::new
    }

    /// The language of the interface: that with the tag `chosen`, such as "de",
    /// when the settings name one, otherwise the one that the user prefers in
    /// the system, written as in the region of the system. English when the
    /// system says nothing.
    fn language(&self, chosen: Option<&str>) -> Language {
        chosen.map_or(Language::English, |tag| Language::from_system(tag, ""))
    }

    /// Closes the window, as its close button does, with the questions of
    /// [`App::close_requested`] (Close Tab without tabs).
    fn close_window(&mut self) {}

    /// Asks for an [`Event::Tick`] after `delay`; a later call replaces an
    /// earlier one.
    fn wake_after(&mut self, _delay: Duration) {}

    /// Runs `task` on a thread of its own and hands the event it returns to the
    /// app on the main thread.
    fn run_in_background(&mut self, task: Task);

    /// What hands an event to this window from any thread, for work that has
    /// more than one, such as the output of a program in a terminal.
    fn sender(&self) -> Arc<dyn Fn(Event) + Send + Sync> {
        Arc::new(|_| {})
    }

    /// The shells that the user has, the usual one first.
    fn shells(&self) -> Vec<Shell> {
        Vec::new()
    }

    /// Starts what `launch` says, in a terminal of the system or with pipes.
    ///
    /// # Errors
    ///
    /// Why the system did not start it.
    fn start(&mut self, launch: &Launch<'_>) -> Result<Running, SystemError> {
        self.starter()(launch)
    }

    /// What starts programs as [`Self::start`] does, for a thread.
    fn starter(&self) -> Starter;

    /// What sends a request to a server and waits for its answer, for a thread.
    fn asker(&self) -> Asker;

    /// What says whether the project signed a release of the editor.
    fn verifier(&self) -> Verifier {
        |_, _, _| false
    }

    /// Whether a newer version can take the place of this program: it lies where the
    /// installer puts it, and the user may write there.
    fn can_be_updated(&self) -> bool {
        false
    }

    /// What tells which programs there are and what they find around them, as
    /// in a new shell of the user. It can take a moment, so it is for a thread.
    fn environment(&self) -> Arc<dyn Fn() -> Environment + Send + Sync> {
        Arc::new(Environment::default)
    }

    /// What opens a connection to an address on this computer, once somebody
    /// listens there or, when the flag says that nobody will, not at all. It is
    /// for a thread.
    fn connector(&self) -> Connector {
        Arc::new(line::connect)
    }

    /// Watches the folders of `watches` and no others, and hands the app the
    /// event of each when something changed there that counts, a burst of
    /// changes as one event.
    fn watch(&mut self, _watches: &[Watch]) {}

    /// Opens a new window that shows `app`, at `placement` or where the system
    /// puts a new window.
    fn open_window(&mut self, _app: Box<dyn App>, _placement: Option<Placement>) {}

    /// Brings the window whose app has the number `id` to the front.
    fn raise_window(&mut self, _id: u64) {}

    /// Where the window of this call stands and how large it is.
    fn placement(&self) -> Option<Placement> {
        None
    }

    /// Closes every window, after asking each as its close button does, and
    /// ends the editor when all closed.
    fn quit(&mut self) {}

    /// Hands `event` to the app of the window numbered `id`, after the running
    /// call.
    fn post_to_window(&mut self, _id: u64, _event: Event) {}

    /// Registers the editor for the user, or with `on` false removes what
    /// registering added: on Windows Open with for the file types of
    /// [`crate::lang::extensions`] and the user's Path, on macOS the command
    /// line tool in the Path. Returns whether Open with changed too, or `None`
    /// when the user cancelled a question of the system, such as for an
    /// administrator's password on macOS.
    ///
    /// # Errors
    ///
    /// Why the system did not take it.
    fn register(&mut self, on: bool) -> Result<Option<bool>, SystemError>;

    /// Shows `message` in a box that the system draws, with an OK button.
    fn show_info(&mut self, _message: &str) {}

    /// Tells the command line tool that waits with the number `wait` that the
    /// tabs of its files closed, so that it ends.
    fn release_wait(&mut self, _wait: u64) {}

    /// The system's way of replacing a file, for threads.
    fn file_writer(&self) -> Arc<dyn ReplaceFile + Send + Sync> {
        Arc::new(RenameReplace)
    }
}

impl SaveQuestion {
    /// The question in `language` about the text with the name `name`, whose
    /// spelling stays as it is.
    #[must_use]
    pub fn new(name: &str, language: Language) -> Self {
        Self {
            text: match language {
                Language::English => format!("Save the changes to {name}?"),
                Language::German | Language::SwissGerman => {
                    format!("Änderungen an {name} speichern?")
                }
            },
            warning: language.pick(
                "Your changes will be lost if you don’t save them.",
                "Nicht gespeicherte Änderungen gehen verloren.",
            ),
            save: language.pick("Save", "Speichern"),
            discard: language.pick("Don\u{2019}t Save", "Nicht speichern"),
            cancel: language.pick("Cancel", "Abbrechen"),
        }
    }
}
