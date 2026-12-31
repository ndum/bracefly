//! What happens to a window: keys, the mouse, text, and what threads and the system have to
//! say.

use crate::access::Span;
use crate::composition::Composition;
use crate::folder_search::Portion;
use std::path::PathBuf;

use super::{Command, Listing, SettingsWrite};
/// A key that the editor handles itself; every other key reaches the core
/// as composed text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Arrow left.
    Left,
    /// Arrow right.
    Right,
    /// Arrow up.
    Up,
    /// Arrow down.
    Down,
    /// Home (Pos1).
    Home,
    /// End (Ende).
    End,
    /// To the start of the line, over all its rows when it is wrapped; macOS
    /// has keys for it (⌃ A).
    LineStart,
    /// To the end of the line in the same way (⌃ E).
    LineEnd,
    /// Page up (Bild auf).
    PageUp,
    /// Page down (Bild ab).
    PageDown,
    /// Backspace.
    Backspace,
    /// Delete (Entf).
    Delete,
    /// Enter.
    Enter,
    /// Tab.
    Tab,
    /// Escape.
    Escape,
    /// Insert (Einfg), which means something only in a terminal.
    Insert,
    /// A function key by its number, for a terminal.
    Function(u8),
}

/// The modifier keys held with a key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    /// Shift.
    pub shift: bool,
    /// Control.
    pub control: bool,
    /// Alt or Option.
    pub alt: bool,
}

/// What a turn of the mouse wheel is counted in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WheelUnit {
    /// Notches of the wheel, parts of them included, each of which scrolls
    /// so many lines, after the system's setting; a page when it is infinite.
    Notches(f32),
    /// Physical pixels that fingers moved on a touchpad.
    Pixels,
}

/// A turn of the mouse wheel or a move of the fingers on a touchpad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wheel {
    /// How many units it goes down; negative ones go up.
    pub down: f32,
    /// How many units it goes to the right; negative ones go to the left.
    pub right: f32,
    /// The unit.
    pub unit: WheelUnit,
}

/// What a start of the program found when it handed its paths to an editor that
/// may run already.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandOver {
    /// The running editor took the paths, and with `--wait` reported the end.
    Done,
    /// No editor of this user listens, or the one that does is about to end.
    NoEditor,
    /// An editor listens that has more rights than this start, such as one that
    /// runs as administrator: the system lets nothing through to it.
    Refused,
    /// Somebody else listens in the place of an editor of this user, and gets
    /// nothing.
    Foreign,
}

/// An event from the platform layer.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A key the editor handles itself.
    Key {
        /// The key.
        key: Key,
        /// The modifiers held with it.
        modifiers: Modifiers,
    },
    /// Text from the keyboard, with dead keys already composed by the system.
    /// While a terminal has the keys ([`App::has_raw_keys`]), it holds also the
    /// control characters that Control gives, and an escape before a character
    /// that was typed with Alt.
    Text(String),
    /// Keys were pressed while the app waits for those of a shortcut
    /// ([`App::waits_for_keys`]). What they run otherwise does not run.
    Pressed {
        /// The keys, as [`Platform::shortcut_label`] writes them.
        keys: String,
        /// What they run, if anything.
        command: Option<Command>,
    },
    /// A screen reader puts the cursor behind this stretch of the text that has the
    /// keys, and selects it.
    Select(Span),
    /// What an input method composes changed, or it is over: then what it came to
    /// follows as a text, if it came to one.
    Composition(Option<Composition>),
    /// A turn of the mouse wheel or a move of the fingers on a touchpad,
    /// with the pointer at a point of the window in physical pixels from its
    /// top left corner.
    Scroll {
        /// How far to scroll, and where to.
        wheel: Wheel,
        /// The pointer's distance from the left edge.
        x: f32,
        /// The pointer's distance from the top edge.
        y: f32,
    },
    /// The main mouse button at a point of the window, in physical pixels
    /// from its top left corner; the point may lie outside the window while
    /// the button is held.
    Mouse {
        /// What the button did.
        action: MouseAction,
        /// The distance from the left edge.
        x: f32,
        /// The distance from the top edge.
        y: f32,
        /// The modifiers held.
        modifiers: Modifiers,
    },
    /// The middle button went down at a point of the window, in physical pixels
    /// from its top left corner.
    MiddlePress {
        /// The distance from the left edge.
        x: f32,
        /// The distance from the top edge.
        y: f32,
    },
    /// The pointer moved to this point of the window without the main button,
    /// or it left the window.
    Pointer(Option<(f32, f32)>),
    /// A command from a shortcut, a menu or the command palette.
    Command(Command),
    /// The delay asked for with [`Platform::wake_after`] has run out.
    Tick,
    /// The window gained (`true`) or lost (`false`) the keyboard focus.
    Focus(bool),
    /// A write of a text that ran in the background has ended.
    Saved {
        /// The number of the write.
        number: u64,
    },
    /// The context menu was asked for: by the secondary button at a point of
    /// the window in physical pixels from its top left corner, or from the
    /// keyboard without a point.
    ContextMenu(Option<(f32, f32)>),
    /// A menu of the title bar opened, by its place there, or none is open any
    /// more.
    MenuOpen(Option<usize>),
    /// The key for the menus of the title bar was pressed: F10 or Alt alone.
    MenuKey,
    /// The files of the window's folder, gathered in the background for quick
    /// open.
    Listed(Listing),
    /// Whether each of these files is there, looked up in the background for
    /// the lists of files opened last.
    LookedUp(Vec<(PathBuf, bool)>),
    /// The names of the installed fonts whose characters all have one width,
    /// gathered in the background for the settings.
    Fonts(Vec<String>),
    /// Results of a folder search that runs in the background.
    Found {
        /// The number of the search, so that the results of one that was
        /// stopped are dropped.
        number: u64,
        /// The results since the last ones.
        portion: Portion,
    },
    /// Something changed in the folders watched through [`Platform::watch`], or
    /// changes were lost.
    FilesChanged,
    /// Folders are watched from now on through [`Platform::watch`]. What changed in them
    /// before, since the window looked at them, nobody told.
    Watched,
    /// Files of a replacing in the folder were written or looked at, or it is
    /// this window's turn to go on with one.
    Replaced,
    /// Another window changed a text that this window shows too.
    TextsChanged,
    /// The terminal with this number has something new to show, or its shell has
    /// ended.
    Terminal(u64),
    /// There is news of the program with this number, which runs or is
    /// debugged, or of what is done for its start.
    Run(u64),
    /// The words that can complete what somebody types are gathered.
    Gathered,
    /// A text that is being formatted has come a stage further.
    Formatted,
    /// The programs of the languages were looked for.
    Programs,
    /// What the local history takes on the disk was counted.
    Counted,
    /// A preview was laid out, or its pictures were read.
    Previewed,
    /// What is known of a newer version of the editor changed.
    Updates,
    /// Something was found out about the repository, or a call of Git has come
    /// further or to its end.
    Repository,
    /// Something changed in the state of the repository that is watched through
    /// [`Platform::watch`].
    RepositoryChanged,
    /// Something happened to the settings file or to the folder that it is to
    /// lie in, or another window changed the settings.
    SettingsChanged,
    /// A write of changed settings into their file has ended.
    SettingsWritten {
        /// The number of the write.
        number: u64,
        /// What came of it.
        outcome: SettingsWrite,
    },
    /// Folders and files dropped onto the window, which open in it.
    Dropped(Vec<PathBuf>),
    /// Folders and files from outside the editor: the command line of a later
    /// start or the system's Open with.
    OpenPaths {
        /// The paths, absolute.
        paths: Vec<PathBuf>,
        /// The number of a command line tool that waits until the tabs of
        /// these files close (`--wait`).
        wait: Option<u64>,
        /// Whether the paths were sent on to this window as the window of
        /// their folder, so that they open here.
        routed: bool,
    },
}

/// What the main mouse button did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseAction {
    /// It was pressed, the given time in a row: one for a click, two for a
    /// double click, three for a triple click, as the system counts them.
    Press {
        /// The clicks in a row.
        clicks: u32,
    },
    /// The mouse moved while the button was held.
    Drag,
    /// The button was released.
    Release,
}

impl Wheel {
    /// The rows of `line_height` pixels to scroll down in a window that shows
    /// `page` of them whole; none when it goes further sideways, because
    /// fingers never move quite straight. No notch scrolls by more than a
    /// page.
    #[must_use]
    pub(crate) fn rows(&self, page: usize, line_height: f32) -> f32 {
        if self.right.abs() > self.down.abs() {
            0.0
        } else {
            self.in_rows(self.down, page, line_height)
        }
    }

    /// How far to scroll to the right, in the height of such a row, so that a
    /// turn goes as far sideways as it would go down; nothing when it goes
    /// further up or down.
    #[must_use]
    pub(crate) fn sideways(&self, page: usize, line_height: f32) -> f32 {
        if self.right.abs() > self.down.abs() {
            self.in_rows(self.right, page, line_height)
        } else {
            0.0
        }
    }

    fn in_rows(&self, turns: f32, page: usize, line_height: f32) -> f32 {
        match self.unit {
            WheelUnit::Notches(lines) => {
                #[expect(clippy::cast_precision_loss, reason = "the rows of a window")]
                let page = page.saturating_sub(1).max(1) as f32;
                turns * lines.min(page)
            }
            WheelUnit::Pixels if line_height > 0.0 => turns / line_height,
            WheelUnit::Pixels => 0.0,
        }
    }
}

impl Event {
    /// The event with the point of the window where it happened moved by `x`
    /// and `y` pixels; `None` for one that has no point.
    pub(crate) fn moved(&self, (x, y): (f32, f32)) -> Option<Self> {
        let mut moved = self.clone_with_point()?;
        match &mut moved {
            Self::Scroll { x: at, y: down, .. }
            | Self::Mouse { x: at, y: down, .. }
            | Self::MiddlePress { x: at, y: down }
            | Self::Pointer(Some((at, down)))
            | Self::ContextMenu(Some((at, down))) => {
                *at += x;
                *down += y;
            }
            _ => {}
        }
        Some(moved)
    }

    /// Where the mouse presses its button or turns its wheel, and whether it is the
    /// former; `None` for every other event.
    pub(crate) const fn press_or_wheel(&self) -> Option<(f32, f32, bool)> {
        match self {
            Self::Mouse {
                action: MouseAction::Press { .. },
                x,
                y,
                ..
            } => Some((*x, *y, true)),
            Self::Scroll { x, y, .. } => Some((*x, *y, false)),
            _ => None,
        }
    }

    /// The event again when it has a point of the window; the others can hold
    /// long lists.
    fn clone_with_point(&self) -> Option<Self> {
        self.has_point().then(|| self.clone())
    }

    /// Whether it has a point of the window, which says whom it is for. What is
    /// typed goes to whoever has the keys.
    pub(crate) const fn has_point(&self) -> bool {
        matches!(
            self,
            Self::Scroll { .. }
                | Self::Mouse { .. }
                | Self::MiddlePress { .. }
                | Self::Pointer(Some(_))
                | Self::ContextMenu(Some(_))
        )
    }

    /// Whether the user made it in the window, with the keyboard, the mouse
    /// or a menu; the rest comes from the system, from other windows and from
    /// work in the background, or is no more than a move of the pointer.
    #[must_use]
    pub const fn is_input(&self) -> bool {
        match self {
            Self::Key { .. }
            | Self::Text(_)
            | Self::Pressed { .. }
            | Self::Scroll { .. }
            | Self::Mouse { .. }
            | Self::MiddlePress { .. }
            | Self::Command(_)
            | Self::ContextMenu(_)
            | Self::MenuKey
            | Self::Dropped(_) => true,
            Self::Tick
            | Self::Select(_)
            | Self::Composition(_)
            | Self::MenuOpen(_)
            | Self::Pointer(_)
            | Self::Focus(_)
            | Self::Saved { .. }
            | Self::Listed(_)
            | Self::LookedUp(_)
            | Self::Fonts(_)
            | Self::Found { .. }
            | Self::FilesChanged
            | Self::Watched
            | Self::Replaced
            | Self::TextsChanged
            | Self::Terminal(_)
            | Self::Run(_)
            | Self::Gathered
            | Self::Formatted
            | Self::Programs
            | Self::Counted
            | Self::Previewed
            | Self::Updates
            | Self::Repository
            | Self::RepositoryChanged
            | Self::SettingsChanged
            | Self::SettingsWritten { .. }
            | Self::OpenPaths { .. } => false,
        }
    }

    /// Whether what an input method composes is typed before it: it is something else
    /// than typing, as a click at another place or a command.
    #[must_use]
    pub const fn ends_composition(&self) -> bool {
        self.is_input() && !matches!(self, Self::Text(_) | Self::Scroll { .. })
    }
}
