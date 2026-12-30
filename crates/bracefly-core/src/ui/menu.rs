//! The menus that the system shows, and what lies in the title bar.

use std::sync::Arc;

use super::Command;
/// The files of a folder, gathered in the background.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    /// The number of the gathering, so that the result of an older one that
    /// ends late is dropped.
    pub number: u64,
    /// The files, as paths relative to the folder with `/` between the
    /// folders, shared so that handing the event on copies no list.
    pub files: Arc<Vec<String>>,
    /// Whether the gathering listed every file before its limit stopped it.
    pub complete: bool,
}

/// An entry of a context menu that the system draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuEntry {
    /// A command.
    Command {
        /// The command.
        command: Command,
        /// Its name in the window's language.
        name: String,
        /// Whether it switches something that is on now, which gets a check
        /// mark.
        is_on: bool,
        /// Whether it can do something now; one that cannot shows dimmed.
        can_run: bool,
    },
    /// A line between groups of entries.
    Separator,
    /// A menu that opens beside its name.
    Menu(String, Vec<Self>),
}

/// A menu of the title bar that the editor draws.
#[derive(Clone, Debug, PartialEq)]
pub struct BarMenu {
    /// Where its name stands, in physical pixels from the top left corner of
    /// the window; the menu opens below.
    pub area: crate::frame::Rect,
    /// What it offers.
    pub entries: Vec<MenuEntry>,
}

/// What lies at a point of the title bar that the editor draws, for the system,
/// which moves the window by the bar and knows its buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitlePart {
    /// Nothing: a drag moves the window, and a double click fills the screen
    /// with it.
    Empty,
    /// The name of a menu or a button of the app, whose presses are for it.
    Menu,
    /// The button that hides the window.
    Minimize,
    /// The one that fills the screen with it or gives it its size back.
    Maximize,
    /// The one that closes it.
    Close,
}

impl MenuEntry {
    /// `entries` in one line, for a check, where no menu opens.
    #[must_use]
    pub fn in_a_line(entries: &[Self]) -> String {
        let name = |entry: &Self| match entry {
            Self::Command { name, is_on, .. } if *is_on => format!("{name} (on)"),
            Self::Command { name, .. } => name.clone(),
            Self::Separator => "-".to_owned(),
            Self::Menu(name, entries) => format!("{name} [{}]", Self::in_a_line(entries)),
        };
        entries.iter().map(name).collect::<Vec<_>>().join(" | ")
    }
}
