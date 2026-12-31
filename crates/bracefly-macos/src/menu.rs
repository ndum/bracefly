//! The menu bar of macOS as a list, and the shortcuts that it and the command
//! palette show, free of system calls, so that the tests run on every system.
//!
//! A command has the name that the core gives it in the language of the
//! interface, and the key that the palette shows for it.

use std::borrow::Cow;
use std::ffi::CStr;

use bracefly_core::commands;
use bracefly_core::ui::{Command, Language};

use Entry::{Keyless, Line, Run, Services, System};

/// A menu of the menu bar.
pub(crate) struct Menu {
    english: &'static str,
    german: &'static str,
    /// The entries of the editor, above those of the system.
    pub(crate) entries: &'static [Entry],
    /// What the system adds to the menu.
    pub(crate) adds: Option<Adds>,
}

/// What the system adds to a menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Adds {
    /// The windows and where to put them.
    Windows,
    /// The search over the items of all menus.
    Search,
}

/// An entry of a menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    /// A command of the editor.
    Run(Command),
    /// A command of the editor whose key goes another way, because another
    /// command has the same one.
    Keyless(Command),
    /// An action of the system: its name in English and in German, its
    /// selector and its key.
    System(&'static str, &'static str, &'static CStr, &'static str),
    /// The menu of the services, which the system fills.
    Services,
    /// The line between two groups.
    Line,
}

/// An entry as an item of AppKit.
pub(crate) struct Item {
    pub(crate) title: Cow<'static, str>,
    /// The selector of its action.
    pub(crate) action: &'static CStr,
    /// Its key.
    pub(crate) key: Option<MenuKey>,
}

/// The key of an item: the character that AppKit knows it by, and the signs of
/// its modifiers.
pub(crate) type MenuKey = (char, &'static str);

/// The signs of Control, Option, Shift and Command.
pub(crate) const MODIFIERS: [char; 4] = ['⌃', '⌥', '⇧', '⌘'];

/// The action of the commands that only the editor has; the tag of the item
/// says which one it is.
const RUN: &CStr = c"runCommand:";

/// The menus in their order.
pub(crate) const BAR: &[Menu] = &[
    Menu {
        // The system writes the name of the program here.
        english: "Bracefly",
        german: "Bracefly",
        entries: &[
            Run(Command::About),
            Run(Command::CheckForUpdates),
            Run(Command::InstallUpdate),
            Line,
            Run(Command::Settings),
            Line,
            Services,
            Line,
            System("Hide Bracefly", "Bracefly ausblenden", c"hide:", "⌘H"),
            System(
                "Hide Others",
                "Andere ausblenden",
                c"hideOtherApplications:",
                "⌥⌘H",
            ),
            System("Show All", "Alle einblenden", c"unhideAllApplications:", ""),
            Line,
            Run(Command::Quit),
        ],
        adds: None,
    },
    Menu {
        english: "File",
        german: "Datei",
        entries: &[
            Run(Command::NewFile),
            Run(Command::NewFolder),
            Run(Command::Open),
            Run(Command::RecentFiles),
            Run(Command::ReopenClosedTab),
            Line,
            Run(Command::Save),
            Run(Command::SaveAs),
            Run(Command::FileHistory),
            Line,
            Run(Command::Rename),
            // The key is that of Delete Line, which the core turns into this
            // while the tree has the keys.
            Keyless(Command::MoveToTrash),
            Line,
            Run(Command::CloseTab),
            Run(Command::CloseOtherTabs),
            Run(Command::CloseAllTabs),
            Run(Command::CloseFolder),
        ],
        adds: None,
    },
    Menu {
        english: "Edit",
        german: "Bearbeiten",
        entries: &[
            Run(Command::Undo),
            Run(Command::Redo),
            Line,
            Run(Command::Cut),
            Run(Command::Copy),
            Run(Command::Paste),
            Run(Command::SelectAll),
            Line,
            Run(Command::DuplicateLine),
            Run(Command::DeleteLine),
            Run(Command::MoveLineUp),
            Run(Command::MoveLineDown),
            Line,
            Run(Command::CompleteWord),
            Run(Command::ShowParameters),
            Run(Command::Format),
            Run(Command::CommentLine),
            Run(Command::BlockComment),
            Run(Command::ExtendSelection),
            Run(Command::ShrinkSelection),
            Line,
            Run(Command::AddNextOccurrence),
            Run(Command::RemoveLastOccurrence),
            Run(Command::SelectAllOccurrences),
            Line,
            Run(Command::ChangeLanguage),
            Run(Command::ChangeEncoding),
            Run(Command::ChangeLineEnding),
            Run(Command::ChangeIndentation),
        ],
        adds: None,
    },
    Menu {
        english: "Find",
        german: "Suchen",
        entries: &[
            Run(Command::Find),
            Run(Command::FindNext),
            Run(Command::FindPrevious),
            Run(Command::Replace),
            Line,
            Run(Command::ReplaceMatch),
            Run(Command::ReplaceAll),
            Run(Command::ExcludeMatch),
            Run(Command::ToggleMatchCase),
            Run(Command::ToggleWholeWords),
            Run(Command::ToggleRegex),
            // Both have ⌃ ⌥ E, as in IntelliJ: the core tells them apart by the
            // field that has the keys.
            Keyless(Command::ToggleInSelection),
            Keyless(Command::TogglePreserveCase),
            Line,
            Run(Command::FindInFolder),
            Run(Command::ReplaceInFolder),
            Run(Command::NextResult),
            Run(Command::PreviousResult),
        ],
        adds: None,
    },
    Menu {
        english: "View",
        german: "Ansicht",
        entries: &[
            Run(Command::CommandPalette),
            Run(Command::ToggleFileTree),
            Run(Command::ToggleChanges),
            Line,
            Run(Command::OpenBeside),
            Run(Command::MoveTab),
            Run(Command::OtherSide),
            Line,
            Run(Command::LargerFont),
            Run(Command::SmallerFont),
            Run(Command::ResetFontSize),
            Line,
            Run(Command::ToggleWrapping),
            Run(Command::SwitchPreview),
            Line,
            // A name for both ways, because Apple does not say that the
            // system would change it.
            System(
                "Toggle Full Screen",
                "Vollbildmodus ein-/ausschalten",
                c"toggleFullScreen:",
                "⌃⌘F",
            ),
        ],
        adds: None,
    },
    Menu {
        english: "Go",
        german: "Gehe zu",
        entries: &[
            Run(Command::QuickOpen),
            Run(Command::SearchEverywhere),
            Run(Command::GoToLine),
            Run(Command::Outline),
            Line,
            Run(Command::Back),
            Run(Command::Forward),
            Line,
            // The key is that of Step Into, which the core turns into this on the
            // page where two states of a file stand beside each other.
            Keyless(Command::NextDifference),
            Run(Command::PreviousDifference),
            Line,
            Run(Command::NextTab),
            Run(Command::PreviousTab),
            Run(Command::SwitchTab),
        ],
        adds: None,
    },
    Menu {
        english: "Run",
        german: "Ausführen",
        entries: &[
            Run(Command::Run),
            Run(Command::Debug),
            Run(Command::Stop),
            Line,
            Run(Command::Resume),
            Run(Command::StepOver),
            Run(Command::StepInto),
            Run(Command::StepOut),
            Line,
            Run(Command::ToggleBreakpoint),
            Run(Command::RemoveBreakpoints),
            Line,
            Run(Command::ToggleDebugger),
            Run(Command::EditRuns),
        ],
        adds: None,
    },
    Menu {
        english: "Git",
        german: "Git",
        entries: &[
            Run(Command::Commit),
            Run(Command::CommitAndPush),
            Run(Command::AmendCommit),
            Line,
            Run(Command::Push),
            Run(Command::Pull),
            Run(Command::Fetch),
            Line,
            Run(Command::Branches),
            Run(Command::NewBranch),
            Run(Command::MergeBranch),
            Run(Command::RenameBranch),
            Run(Command::DeleteBranch),
            Line,
            Run(Command::CompareWithCommit),
            Run(Command::RevertChange),
            Run(Command::NextChange),
            Run(Command::PreviousChange),
            Line,
            Run(Command::OpenOnServer),
            Run(Command::NewRequest),
            Run(Command::ShowRequests),
            Run(Command::CheckOutRequest),
            Line,
            Run(Command::CreateRepository),
            Run(Command::Clone),
            Run(Command::SignIn),
        ],
        adds: None,
    },
    Menu {
        english: "Terminal",
        german: "Terminal",
        entries: &[
            Run(Command::ToggleTerminal),
            Run(Command::NewTerminal),
            Run(Command::OpenInTerminal),
            Line,
            Run(Command::ClearTerminal),
            Run(Command::CloseTerminal),
        ],
        adds: None,
    },
    Menu {
        english: "Window",
        german: "Fenster",
        entries: &[
            System("Minimize", "Im Dock ablegen", c"performMiniaturize:", "⌘M"),
            System("Zoom", "Zoomen", c"performZoom:", ""),
            Line,
            System(
                "Bring All to Front",
                "Alle nach vorne bringen",
                c"arrangeInFront:",
                "",
            ),
        ],
        adds: Some(Adds::Windows),
    },
    Menu {
        english: "Help",
        german: "Hilfe",
        entries: &[
            Run(Command::WhatIsNew),
            Run(Command::CopyFacts),
            Run(Command::Licenses),
        ],
        adds: Some(Adds::Search),
    },
];

impl Menu {
    /// The title in `language`.
    pub(crate) fn title(&self, language: Language) -> Cow<'static, str> {
        language.pick(self.english, self.german)
    }
}

impl Entry {
    /// The command that the entry runs.
    const fn command(self) -> Option<Command> {
        match self {
            Run(command) | Keyless(command) => Some(command),
            System(..) | Services | Line => None,
        }
    }

    /// The entry as an item with its name in `language`; `None` for a line
    /// and for the services, which are a menu of their own.
    pub(crate) fn item(self, language: Language) -> Option<Item> {
        let (title, action, shortcut) = match self {
            Run(command) => (
                commands::name(command, language)?,
                action(command),
                shortcut_label(command),
            ),
            Keyless(command) => (commands::name(command, language)?, action(command), None),
            System(english, german, action, shortcut) => {
                (language.pick(english, german), action, Some(shortcut))
            }
            Services | Line => return None,
        };
        Some(Item {
            title,
            action,
            key: shortcut.and_then(menu_key),
        })
    }
}

/// The name of the menu of the services in `language`.
pub(crate) fn services(language: Language) -> Cow<'static, str> {
    language.pick("Services", "Dienste")
}

/// The command of the item with the tag `tag`, which counts the entries of all
/// menus from zero.
pub(crate) fn command(tag: usize) -> Option<Command> {
    let mut entries = BAR.iter().flat_map(|menu| menu.entries);
    entries.nth(tag)?.command()
}

/// Where the item of `command` is: its menu, counted from zero, and its tag.
pub(crate) fn place(command: Command) -> Option<(usize, usize)> {
    let entries = BAR
        .iter()
        .enumerate()
        .flat_map(|(menu, list)| list.entries.iter().map(move |entry| (menu, entry)));
    let (tag, (menu, _)) = entries
        .enumerate()
        .find(|(_, (_, entry))| entry.command() == Some(command))?;
    Some((menu, tag))
}

/// Whether `command` has something to do without a window: it opens one for
/// itself, or quits.
pub(crate) const fn goes_without_window(command: Command) -> bool {
    matches!(
        command,
        Command::Open
            | Command::NewFile
            | Command::Settings
            | Command::About
            | Command::CheckForUpdates
            | Command::WhatIsNew
            | Command::Licenses
            | Command::Quit
    )
}

/// The selector of the action for `command`: the system's own where every text
/// field of the system knows it as well, such as those of its panels.
const fn action(command: Command) -> &'static CStr {
    match command {
        Command::Undo => c"undo:",
        Command::Redo => c"redo:",
        Command::Cut => c"cut:",
        Command::Copy => c"copy:",
        Command::Paste => c"paste:",
        Command::SelectAll => c"selectAll:",
        _ => RUN,
    }
}

/// The key of a menu item for the shortcut `label`, such as "⇧⌘A"; `None` for
/// a key pressed twice, which a menu does not know.
fn menu_key(label: &'static str) -> Option<MenuKey> {
    let name = label.trim_start_matches(MODIFIERS);
    let modifiers = &label[..label.len() - name.len()];
    let key = match name {
        // The numbers of AppKit for keys without a character of their own.
        "↑" => '\u{F700}',
        "↓" => '\u{F701}',
        "F2" => '\u{F705}',
        "F6" => '\u{F709}',
        "F7" => '\u{F70A}',
        "F8" => '\u{F70B}',
        "F12" => '\u{F70F}',
        "⌫" => '\u{8}',
        "⇥" => '\t',
        "Space" => ' ',
        _ => {
            let mut characters = name.chars();
            let key = characters.next()?;
            if characters.next().is_some() {
                return None;
            }
            // A capital stands for the key with Shift.
            if modifiers.contains('⇧') {
                key
            } else {
                key.to_ascii_lowercase()
            }
        }
    };
    Some((key, modifiers))
}

/// The shortcut `label` as the interface shows it: with the key that its menu
/// item has on the user's layout, when that is another sign than the one on
/// the US layout.
pub(crate) fn with_key(label: &'static str, key: &str) -> Cow<'static, str> {
    let Some((sign, modifiers)) = menu_key(label) else {
        return label.into();
    };
    let is_sign = sign.is_ascii_punctuation() && !key.is_empty();
    if !is_sign || key.chars().eq([sign]) {
        return label.into();
    }
    format!("{modifiers}{}", capitals(key)).into()
}

/// The letter of a key as the menus show it: its capital, but for one whose capital is
/// written with two.
pub(crate) fn capitals(key: &str) -> String {
    let capitals = key.to_uppercase();
    if capitals.chars().count() == key.chars().count() {
        capitals
    } else {
        key.to_owned()
    }
}

/// The shortcut `label` in `language`: the signs of macOS are the same in every one, but
/// the space bar has a name.
pub(crate) fn in_language(label: String, language: Language) -> String {
    if language == Language::English {
        label
    } else {
        label.replace("Space", "Leertaste")
    }
}

/// The shortcut of `command` as macOS writes it, the modifiers in Apple's order
/// ⌃ ⌥ ⇧ ⌘. Those of the menu bar come from it; the others are the system's key
/// bindings, the gestures of Option and Shift pressed twice, and what the view
/// takes itself.
pub(crate) const fn shortcut_label(command: Command) -> Option<&'static str> {
    Some(match command {
        Command::Save => "⌘S",
        Command::SelectAll => "⌘A",
        Command::Undo => "⌘Z",
        Command::Redo => "⇧⌘Z",
        Command::Cut => "⌘X",
        Command::Copy => "⌘C",
        Command::Paste => "⌘V",
        Command::DuplicateLine => "⌘D",
        Command::DeleteLine => "⌘⌫",
        Command::MoveLineUp => "⌥⇧↑",
        Command::MoveLineDown => "⌥⇧↓",
        Command::IndentLines => "⇥",
        Command::UnindentLines => "⇧⇥",
        Command::AddNextOccurrence => "⌃G",
        Command::RemoveLastOccurrence => "⌃⇧G",
        Command::SelectAllOccurrences => "⌃⌘G",
        Command::AddCursorAbove => "⌥, ⌥↑",
        Command::AddCursorBelow => "⌥, ⌥↓",
        Command::CommandPalette => "⇧⌘A",
        Command::Open => "⌘O",
        Command::ToggleFileTree => "⌘1",
        Command::QuickOpen => "⇧⌘O",
        Command::RecentFiles => "⌘E",
        Command::SearchEverywhere => "⇧, ⇧",
        Command::GoToLine => "⌘L",
        Command::Outline => "⌘F12",
        Command::Back => "⌘[",
        Command::Forward => "⌘]",
        Command::Quit => "⌘Q",
        Command::NewFile => "⌘N",
        Command::Rename => "⇧F6",
        Command::MoveToTrash => "⌘⌫",
        Command::CloseTab => "⌘W",
        Command::CloseAllTabs => "⌥⌘W",
        Command::ReopenClosedTab => "⇧⌘T",
        Command::NextTab => "⇧⌘]",
        Command::PreviousTab => "⇧⌘[",
        Command::SwitchTab => "⌃⇥",
        Command::SwitchTabBack => "⌃⇧⇥",
        Command::OtherSide => "⌥⇥",
        Command::CompleteWord => "⌃Space",
        Command::ShowParameters => "⌘P",
        Command::Format => "⌥⌘L",
        // The signs of the US layout, here and with the brackets, the period
        // and the comma: on other layouts the system gives the items of the
        // menu bar other keys, which `with_key` puts into the label.
        Command::CommentLine => "⌘/",
        Command::BlockComment => "⌥⌘/",
        Command::OpenBeside => "⌘\\",
        Command::SwitchPreview => "⇧⌘V",
        // Option with the arrows, which the JetBrains keymap takes over from
        // the system's text navigation.
        Command::ExtendSelection => "⌥↑",
        Command::ShrinkSelection => "⌥↓",
        Command::Find => "⌘F",
        Command::FindNext => "⌘G",
        Command::FindPrevious => "⇧⌘G",
        Command::ToggleMatchCase => "⌃⌥C",
        Command::ToggleWholeWords => "⌃⌥W",
        Command::ToggleRegex => "⌃⌥X",
        Command::ToggleInSelection
        | Command::TogglePreserveCase
        | Command::InSelectionOrPreserveCase => "⌃⌥E",
        Command::Replace => "⌘R",
        Command::ReplaceMatch => "⌃⌥P",
        Command::ReplaceAll => "⌃⌥A",
        Command::ExcludeMatch => "⌃⌥L",
        Command::FindInFolder => "⇧⌘F",
        Command::ReplaceInFolder => "⇧⌘R",
        Command::NextResult => "⌥⌘↓",
        Command::PreviousResult => "⌥⌘↑",
        Command::Settings => "⌘,",
        Command::LargerFont => "⌃⇧.",
        Command::SmallerFont => "⌃⇧,",
        // Alone F12 is the key for the volume, and ⌥ with it opens the settings of the
        // system, so the key of the JetBrains keymap works beside this one only.
        Command::ToggleTerminal => "⌘J",
        // ⌃ D is Debug as in the JetBrains keymap, and no longer the key of the
        // system that deletes forward.
        Command::Run => "⌃R",
        Command::Debug => "⌃D",
        Command::Stop => "⌘F2",
        Command::Resume => "⌥⌘R",
        Command::StepOver => "F8",
        Command::StepInto | Command::NextDifference => "F7",
        Command::PreviousDifference => "⇧F7",
        Command::StepOut => "⇧F8",
        Command::ToggleBreakpoint => "⌘F8",
        Command::ToggleDebugger => "⌘5",
        Command::NextChange => "⌃⌥⇧↓",
        Command::PreviousChange => "⌃⌥⇧↑",
        Command::RevertChange => "⌥⌘Z",
        Command::Commit => "⌘K",
        Command::CommitAndPush => "⌥⌘K",
        Command::Push => "⇧⌘K",
        Command::Pull => "⌘T",
        Command::Branches => "⌃⇧`",
        Command::NewBranch => "⌥⌘N",
        Command::ToggleChanges => "⌘0",
        Command::OpenFile
        | Command::NewFolder
        | Command::SaveAs
        | Command::FileHistory
        | Command::DeleteHistory
        | Command::CompareWithCommit
        | Command::AmendCommit
        | Command::Fetch
        | Command::MergeBranch
        | Command::RenameBranch
        | Command::DeleteBranch
        | Command::OpenChanged
        | Command::DiscardChanges
        | Command::ShowCommit
        | Command::OpenOnServer
        | Command::NewRequest
        | Command::ShowRequests
        | Command::CheckOutRequest
        | Command::CreateRepository
        | Command::Clone
        | Command::SignIn
        | Command::ToggleIgnoredFiles
        | Command::CloseOtherTabs
        | Command::CloseFolder
        | Command::MoveTab
        | Command::Register
        | Command::Unregister
        | Command::ChangeLanguage
        | Command::ChangeEncoding
        | Command::ChangeLineEnding
        | Command::ChangeIndentation
        | Command::ToggleWrapping
        | Command::ResetFontSize
        | Command::OpenSettingsFile
        | Command::AddLanguage
        | Command::AddFormatter
        | Command::AddDebugger
        | Command::RemoveBreakpoints
        | Command::EditRuns
        | Command::ChooseRun(_)
        | Command::About
        | Command::CheckForUpdates
        | Command::InstallUpdate
        | Command::WhatIsNew
        | Command::Licenses
        | Command::CopyFacts
        | Command::ScrollToStart
        | Command::ScrollToEnd
        | Command::ScrollPageUp
        | Command::ScrollPageDown
        // While a terminal has the keys, those for a tab do the same to it.
        | Command::NewTerminal
        | Command::CloseTerminal
        | Command::NextTerminal
        | Command::PreviousTerminal
        | Command::StartShell(_)
        | Command::OpenInTerminal
        | Command::ClearTerminal
        // The system and the user's own key file give them their keys.
        | Command::Binding(_) => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        Adds, BAR, Entry, MODIFIERS, RUN, action, command, goes_without_window, in_language,
        menu_key, place, services, shortcut_label, with_key,
    };
    use bracefly_core::commands::PALETTE;
    use bracefly_core::ui::{Command, Language};

    const LANGUAGES: [Language; 3] = [Language::English, Language::German, Language::SwissGerman];

    fn entries() -> impl Iterator<Item = Entry> {
        BAR.iter().flat_map(|menu| menu.entries).copied()
    }

    fn commands() -> Vec<Command> {
        entries().filter_map(Entry::command).collect()
    }

    #[test]
    fn every_entry_has_a_name_in_every_language() {
        for language in LANGUAGES {
            let titles: Vec<_> = BAR.iter().map(|menu| menu.title(language)).collect();
            let expected = if language == Language::English {
                "Bracefly, File, Edit, Find, View, Go, Run, Git, Terminal, Window, Help"
            } else {
                "Bracefly, Datei, Bearbeiten, Suchen, Ansicht, Gehe zu, Ausführen, Git, Terminal, \
                 Fenster, Hilfe"
            };
            assert_eq!(titles.join(", "), expected);
            let mut names = vec![services(language)];
            for entry in entries() {
                let item = entry.item(language);
                let is_item = !matches!(entry, Entry::Line | Entry::Services);
                assert_eq!(item.is_some(), is_item, "{entry:?}");
                names.extend(item.map(|item| item.title));
            }
            assert!(names.iter().all(|name| !name.is_empty()));
            let count = names.len();
            names.sort_unstable();
            names.dedup();
            assert_eq!(names.len(), count, "two items with one name");
            let is_swiss = language == Language::SwissGerman;
            assert!(!is_swiss || names.iter().all(|name| !name.contains('ß')));
        }
        let hidden = Entry::item(
            entries()
                .find(|entry| matches!(entry, Entry::System(name, ..) if name.starts_with("Hide")))
                .expect("an item to hide the editor"),
            Language::German,
        );
        assert_eq!(hidden.expect("an item").title, "Bracefly ausblenden");
        let services = LANGUAGES.map(services);
        assert_eq!(services, ["Services", "Dienste", "Dienste"]);
    }

    #[test]
    fn only_the_space_bar_is_called_otherwise_in_german() {
        for language in LANGUAGES {
            let is_english = language == Language::English;
            let space = if is_english {
                "\u{2303}Space"
            } else {
                "\u{2303}Leertaste"
            };
            assert_eq!(in_language("\u{2303}Space".to_owned(), language), space);
            assert_eq!(
                in_language("\u{21E7}\u{2318}A".to_owned(), language),
                "\u{21E7}\u{2318}A"
            );
        }
    }

    #[test]
    fn a_line_stands_between_two_groups_only() {
        for menu in BAR {
            let is_line = |entry: Option<&Entry>| entry == Some(&Entry::Line);
            assert!(!is_line(menu.entries.first()) && !is_line(menu.entries.last()));
            let doubled = |two: &[Entry]| two == [Entry::Line, Entry::Line];
            assert!(!menu.entries.windows(2).any(doubled));
        }
    }

    #[test]
    fn the_shortcuts_become_keys_of_the_menu() {
        let key = |command| shortcut_label(command).and_then(menu_key);
        assert_eq!(key(Command::Save), Some(('s', "⌘")));
        // A capital stands for Shift with a letter.
        assert_eq!(key(Command::Redo), Some(('Z', "⇧⌘")));
        assert_eq!(key(Command::RemoveLastOccurrence), Some(('G', "⌃⇧")));
        assert_eq!(key(Command::SelectAllOccurrences), Some(('g', "⌃⌘")));
        assert_eq!(key(Command::NextTab), Some((']', "⇧⌘")));
        assert_eq!(key(Command::LargerFont), Some(('.', "⌃⇧")));
        assert_eq!(key(Command::ToggleFileTree), Some(('1', "⌘")));
        // The keys without a character.
        assert_eq!(key(Command::MoveLineUp), Some(('\u{F700}', "⌥⇧")));
        assert_eq!(key(Command::NextResult), Some(('\u{F701}', "⌥⌘")));
        assert_eq!(key(Command::Rename), Some(('\u{F709}', "⇧")));
        assert_eq!(key(Command::Outline), Some(('\u{F70F}', "⌘")));
        assert_eq!(key(Command::ToggleTerminal), Some(('j', "⌘")));
        assert_eq!(key(Command::StepOver), Some(('\u{F70B}', "")));
        assert_eq!(key(Command::Stop), Some(('\u{F705}', "⌘")));
        assert_eq!(key(Command::DeleteLine), Some(('\u{8}', "⌘")));
        assert_eq!(key(Command::SwitchTab), Some(('\t', "⌃")));
        // A key pressed twice is none, and neither is no key.
        assert_eq!(key(Command::SearchEverywhere), None);
        assert_eq!(key(Command::AddCursorAbove), None);
        assert_eq!(key(Command::About), None);
        assert_eq!(menu_key(""), None);
        assert_eq!(menu_key("⌘"), None);
        // What the system does has the keys that it has everywhere.
        let keys: Vec<_> = entries()
            .filter(|entry| matches!(entry, Entry::System(..)))
            .filter_map(|entry| entry.item(Language::English))
            .filter_map(|item| Some((item.title, item.key?)))
            .collect();
        let expected = [
            ("Hide Bracefly", ('h', "⌘")),
            ("Hide Others", ('h', "⌥⌘")),
            ("Toggle Full Screen", ('f', "⌃⌘")),
            ("Minimize", ('m', "⌘")),
        ];
        assert_eq!(keys.len(), expected.len());
        for ((title, key), (name, expected)) in keys.iter().zip(expected) {
            assert_eq!((&**title, *key), (name, expected));
        }
    }

    #[test]
    fn a_label_has_the_sign_that_the_layout_of_the_user_has() {
        let shown = |command, key| with_key(shortcut_label(command).expect("a key"), key);
        // What macOS makes of the keys on the Swiss German layout.
        assert_eq!(shown(Command::CommentLine, "'"), "⌘'");
        assert_eq!(shown(Command::BlockComment, "'"), "⌥⌘'");
        assert_eq!(shown(Command::Back, "ö"), "⌘Ö");
        assert_eq!(shown(Command::NextTab, "ä"), "⇧⌘Ä");
        // The same sign, letters, keys without a sign and an item without a
        // key change nothing.
        assert_eq!(shown(Command::LargerFont, "."), "⌃⇧.");
        assert_eq!(shown(Command::Settings, ","), "⌘,");
        assert_eq!(shown(Command::Save, "s"), "⌘S");
        assert_eq!(shown(Command::Redo, "Z"), "⇧⌘Z");
        assert_eq!(shown(Command::DeleteLine, "\u{8}"), "⌘⌫");
        assert_eq!(shown(Command::Rename, "\u{F709}"), "⇧F6");
        assert_eq!(shown(Command::SearchEverywhere, "x"), "⇧, ⇧");
        assert_eq!(shown(Command::CommentLine, ""), "⌘/");
    }

    #[test]
    fn no_two_items_share_a_key() {
        let mut keys = Vec::new();
        for item in entries().filter_map(|entry| entry.item(Language::English)) {
            if let Some((key, modifiers)) = item.key {
                // In Apple's order, as everywhere on the system.
                let order: Vec<_> = modifiers
                    .chars()
                    .map(|sign| MODIFIERS.iter().position(|known| *known == sign))
                    .collect();
                // Only a function key is one without another key.
                let is_function = ('\u{F704}'..='\u{F70F}').contains(&key);
                assert!(order.is_sorted(), "{}", item.title);
                assert!(!order.is_empty() || is_function, "{}", item.title);
                // Capitals and small letters are one key.
                keys.push((key.to_ascii_lowercase(), modifiers));
            }
        }
        let count = keys.len();
        assert!(count > 40);
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), count);
    }

    #[test]
    fn the_tag_of_an_item_leads_to_its_command() {
        for (tag, entry) in entries().enumerate() {
            assert_eq!(command(tag), entry.command());
        }
        assert_eq!(command(0), Some(Command::About));
        assert_eq!(command(3), None);
        assert_eq!(command(usize::MAX), None);
        // And back, with the menu that has it.
        for wanted in commands() {
            let (menu, tag) = place(wanted).expect("an item");
            assert_eq!(command(tag), Some(wanted));
            let own = BAR[menu].entries.iter().filter_map(|entry| entry.command());
            assert!(own.into_iter().any(|own| own == wanted), "{wanted:?}");
        }
        assert_eq!(place(Command::SearchEverywhere), Some((5, 94)));
        assert_eq!(place(Command::IndentLines), None);
    }

    #[test]
    fn the_menu_bar_has_the_commands_of_the_palette() {
        let commands = commands();
        for (index, command) in commands.iter().enumerate() {
            assert!(!commands[..index].contains(command), "{command:?} twice");
        }
        // What the palette alone has: Open does it on macOS; the lists, the view of
        // the changes and the page of the settings offer it; keys and gestures of the
        // text; and what one does once.
        let left_out = [
            Command::OpenFile,
            Command::ToggleIgnoredFiles,
            Command::OpenChanged,
            Command::DiscardChanges,
            Command::ShowCommit,
            Command::OpenSettingsFile,
            Command::AddLanguage,
            Command::AddFormatter,
            Command::DeleteHistory,
            Command::AddDebugger,
            Command::IndentLines,
            Command::UnindentLines,
            Command::AddCursorAbove,
            Command::AddCursorBelow,
            Command::Register,
            Command::Unregister,
        ];
        for entry in PALETTE {
            assert_ne!(
                commands.contains(&entry.command),
                left_out.contains(&entry.command),
                "{}",
                entry.english
            );
        }
    }

    #[test]
    fn the_view_has_every_action_of_the_editor() {
        // The view exists on macOS only, but its text is here.
        let view = include_str!("window.rs");
        for entry in entries().filter(|entry| entry.command().is_some()) {
            let item = entry.item(Language::English).expect("an item");
            let action = item.action.to_str().expect("a selector");
            let row = format!("- {}(sender: ", action.trim_end_matches(':'));
            assert!(view.contains(&row), "{action}");
        }
        // The fields in the panels of the system know these by their names.
        let own = commands().into_iter().map(action);
        let own: Vec<_> = own.filter(|action| *action != RUN).collect();
        let expected = [
            c"undo:",
            c"redo:",
            c"cut:",
            c"copy:",
            c"paste:",
            c"selectAll:",
        ];
        assert_eq!(own, expected);
    }

    #[test]
    fn the_system_adds_to_the_last_two_menus() {
        let adds: Vec<_> = BAR.iter().filter_map(|menu| menu.adds).collect();
        assert_eq!(adds, [Adds::Windows, Adds::Search]);
        let last = |back: usize| &BAR[BAR.len() - back];
        assert_eq!(last(2).title(Language::English), "Window");
        assert_eq!(last(1).title(Language::English), "Help");
        assert_eq!(last(1).entries.len(), 3);
    }

    #[test]
    fn eight_commands_need_no_window() {
        let alone: Vec<_> = commands()
            .into_iter()
            .filter(|command| goes_without_window(*command))
            .collect();
        assert_eq!(
            alone,
            [
                Command::About,
                Command::CheckForUpdates,
                Command::Settings,
                Command::Quit,
                Command::NewFile,
                Command::Open,
                Command::WhatIsNew,
                Command::Licenses,
            ]
        );
    }
}
