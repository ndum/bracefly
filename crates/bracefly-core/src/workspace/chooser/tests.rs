//! Tests of the box at the top: its field, its choice and its lists.

use super::{Chooser, ENTRIES, Kind, LEAST, palette};
use crate::commands::PALETTE;
use crate::frame::{Rect, Viewport};
use crate::testing::{Place, Random, turn};
use crate::ui::{App, Command, Event, Key, Language, Modifiers, MouseAction};
use crate::workspace::driven::{Driven, folder, rows_of, whole_window, window};
use crate::workspace::search::edits_text;
use crate::workspace::{Keys, Workspace};
use std::rc::Rc;

mod around;

const NONE: Modifiers = Modifiers {
    shift: false,
    control: false,
    alt: false,
};
const SHIFT: Modifiers = Modifiers {
    shift: true,
    ..NONE
};

/// The commands for updates, which only a build for a release lists.
pub(in crate::workspace) const OF_UPDATES: usize = 2;

/// The commands that only an open search takes.
pub(in crate::workspace) const OF_A_SEARCH: [Command; 8] = [
    Command::ToggleMatchCase,
    Command::ToggleWholeWords,
    Command::ToggleRegex,
    Command::ToggleInSelection,
    Command::ReplaceMatch,
    Command::ReplaceAll,
    Command::ExcludeMatch,
    Command::TogglePreserveCase,
];

impl Workspace {
    /// The names in the list of the open box, in its order; none without a
    /// box.
    pub(in crate::workspace) fn listed_names(&self) -> Vec<String> {
        let names = self.chooser.iter().flat_map(|chooser| {
            let name = |row| self.row_name(row, chooser);
            chooser.rows.iter().map(name)
        });
        names.collect()
    }
}

impl Driven {
    fn chooser(&self) -> &Chooser {
        self.workspace.chooser.as_ref().expect("an open box")
    }

    pub(in crate::workspace) fn is_closed(&self) -> bool {
        self.workspace.chooser.is_none()
    }

    pub(in crate::workspace) fn names(&self) -> Vec<String> {
        self.workspace.listed_names()
    }

    /// The name of the chosen row.
    pub(in crate::workspace) fn entry(&self) -> String {
        let chosen = self.chooser().choice.chosen;
        self.names().get(chosen).cloned().unwrap_or_default()
    }

    /// What is typed in the box and what is selected of it.
    fn field(&self) -> (String, String) {
        let input = &self.chooser().input;
        (input.text(), input.selected())
    }

    fn shifted(&mut self, key: Key) -> bool {
        self.send(&Event::Key {
            key,
            modifiers: SHIFT,
        })
    }

    /// The rows of the box as the window shows them, its field first.
    pub(in crate::workspace) fn box_rows(&mut self) -> Vec<String> {
        rows_of(self.workspace.frame(&whole_window()).overlay.glyphs.iter())
    }

    /// The names of the tabs, in their order.
    fn tabs(&self) -> Vec<String> {
        let name = |tab: &crate::workspace::Tab| tab.name(Language::English);
        self.workspace.tabs.iter().map(name).collect()
    }
}

/// A window with `files` in its folder, each open as a tab in their order,
/// the last one active.
fn opened(test: &str, files: &[&str]) -> (Place, Driven) {
    let texts: Vec<(&str, &str)> = files.iter().map(|name| (*name, "text\n")).collect();
    let place = folder(test, &texts);
    let mut driven = Driven::new(&place);
    for name in files {
        driven.open(&place, name);
    }
    (place, driven)
}

/// A window with one tab of `lines` lines of ten letters.
fn with_lines(test: &str, lines: usize) -> (Place, Driven) {
    let place = folder(test, &[("a.txt", &"abcdefghij\n".repeat(lines - 1))]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    (place, driven)
}

#[test]
fn the_field_edits_its_own_text_and_not_the_file() {
    let (_place, mut driven) = opened("box-field", &["a.txt"]);
    driven.run(Command::CommandPalette);
    driven.typed("dupl x");
    assert!(driven.names().is_empty());
    driven.key(Key::Backspace);
    driven.key(Key::Backspace);
    assert_eq!(driven.names(), ["Duplicate Line or Selection"]);
    // The caret moves in the field, and what is typed goes there.
    driven.key(Key::Home);
    driven.typed("e ");
    assert_eq!(driven.field().0, "e dupl");
    // Select All, Cut, Copy and Paste are those of the field.
    driven.run(Command::SelectAll);
    assert_eq!(driven.field(), ("e dupl".into(), "e dupl".into()));
    driven.run(Command::Cut);
    assert_eq!(driven.platform.clipboard.as_deref(), Some("e dupl"));
    assert_eq!(driven.field().0, "");
    let usual = PALETTE.len() - OF_A_SEARCH.len() - OF_UPDATES;
    assert_eq!(driven.names().len(), usual);
    driven.run(Command::Paste);
    driven.shifted(Key::Left);
    driven.run(Command::Copy);
    assert_eq!(driven.platform.clipboard.as_deref(), Some("l"));
    // Undo and Redo, too, and the list follows.
    driven.run(Command::Undo);
    let usual = PALETTE.len() - OF_A_SEARCH.len() - OF_UPDATES;
    assert_eq!(driven.names().len(), usual);
    driven.run(Command::Redo);
    assert_eq!(driven.names(), ["Duplicate Line or Selection"]);
    // Only the first line with something in it is pasted.
    driven.run(Command::SelectAll);
    driven.platform.clipboard = Some("\r\n  \n\tselect all\nmore".into());
    driven.run(Command::Paste);
    assert_eq!(driven.field().0, "select all");
    // Without a selection, Copy leaves the clipboard alone, and so does
    // pasting nothing the field.
    driven.platform.clipboard = Some("\n\n".into());
    driven.run(Command::Copy);
    driven.run(Command::Paste);
    assert_eq!(driven.platform.clipboard.as_deref(), Some("\n\n"));
    assert_eq!(driven.field().0, "select all");
    // ⌘ ⌫ deletes in the field; on Windows the command is Ctrl+Y.
    driven.run(Command::DeleteLine);
    assert_eq!(driven.field().0, "select all");
    driven.platform.mac_keys = true;
    driven.run(Command::DeleteLine);
    assert_eq!(driven.field().0, "");
    assert_eq!(driven.whole_text(), "text\n");
    assert_eq!(driven.selected().1, "");
}

#[test]
fn the_palette_lists_the_commands_of_a_search_while_one_is_open() {
    let (_place, mut driven) = opened("box-of-a-search", &["a.txt"]);
    // Which of them the window offers with its keys where they are now, and
    // whether the palette lists just these.
    let offered = |driven: &mut Driven| -> Vec<Command> {
        driven.run(Command::CommandPalette);
        let names = driven.names();
        driven.key(Key::Escape);
        let of_a_search = OF_A_SEARCH.iter().copied();
        let is_listed = |command: &Command| {
            let name = crate::commands::name(*command, Language::English);
            names.contains(&name.expect("a name").into_owned())
        };
        of_a_search.filter(is_listed).collect()
    };
    assert_eq!(offered(&mut driven), []);
    driven.run(Command::Find);
    assert_eq!(offered(&mut driven), OF_A_SEARCH[..4]);
    driven.run(Command::Replace);
    assert_eq!(offered(&mut driven), OF_A_SEARCH);
    // The panel of the folder search has no In Selection.
    driven.run(Command::FindInFolder);
    assert_eq!(offered(&mut driven), OF_A_SEARCH[..3]);
    driven.run(Command::ReplaceInFolder);
    let of_the_panel = [&OF_A_SEARCH[..3], &OF_A_SEARCH[4..]].concat();
    assert_eq!(offered(&mut driven), of_the_panel);
    // From the text they reach the bar of its tab.
    driven.key(Key::Escape);
    driven.workspace.keys = Keys::Text;
    assert_eq!(offered(&mut driven), OF_A_SEARCH);
    driven.run(Command::Find);
    driven.search("TEXT");
    assert!(!driven.workspace.search.options_mut().case);
    driven.run(Command::CommandPalette);
    driven.search("match case");
    assert!(driven.workspace.search.options_mut().case && driven.is_closed());
    // Search Everywhere lists them, too, and once the bar is closed the
    // command that ran last is not offered any more.
    driven.run(Command::SearchEverywhere);
    assert!(driven.names().contains(&"Match Case".to_owned()));
    driven.key(Key::Escape);
    driven.key(Key::Escape);
    assert_eq!(offered(&mut driven), []);
    driven.run(Command::SearchEverywhere);
    assert!(!driven.names().contains(&"Match Case".to_owned()));
}

/// New Folder needs a folder, Rename and Move to Trash an entry in it, and Save
/// As a text. A key for one that has none says why nothing happens.
#[test]
fn the_palette_lists_only_what_has_something_to_work_on() {
    let place = folder("box-works", &[("in/a.txt", "a\n"), ("out.txt", "b\n")]);
    let mut driven = Driven::of(Workspace::new());
    let offered = |driven: &mut Driven| -> Vec<Command> {
        driven.run(Command::CommandPalette);
        let names = driven.names();
        driven.key(Key::Escape);
        let commands = [
            Command::NewFolder,
            Command::Rename,
            Command::MoveToTrash,
            Command::SaveAs,
        ];
        let is_listed = |command: &Command| {
            let name = crate::commands::name(*command, Language::English);
            names.contains(&name.expect("a name").into_owned())
        };
        commands.into_iter().filter(is_listed).collect()
    };
    let told = |driven: &mut Driven, command: Command| {
        assert!(!driven.run(command));
        std::mem::take(&mut driven.platform.infos).join("\n")
    };
    assert_eq!(offered(&mut driven), []);
    assert_eq!(told(&mut driven, Command::Rename), "");
    driven.open(&place, "out.txt");
    assert_eq!(offered(&mut driven), [Command::SaveAs]);
    let outside = "out.txt is not in the open folder and cannot be renamed or moved to the trash \
                   here.";
    assert_eq!(told(&mut driven, Command::Rename), outside);
    let text = told(&mut driven, Command::NewFolder);
    assert!(text.starts_with("No folder is open"), "{text}");
    driven.workspace.open_folder(&place.join("in"));
    driven.workspace.keys = Keys::Text;
    let without_entry = [Command::NewFolder, Command::SaveAs];
    assert_eq!(offered(&mut driven), without_entry);
    assert_eq!(told(&mut driven, Command::MoveToTrash), outside);
    assert!(place.join("out.txt").exists());
    // The folder itself is no entry of it.
    driven.workspace.keys = Keys::Tree;
    assert_eq!(offered(&mut driven), without_entry);
    driven.open(&place, "in/a.txt");
    assert_eq!(offered(&mut driven).len(), 4);
    for command in [Command::Settings, Command::Licenses] {
        driven.run(command);
        assert_eq!(offered(&mut driven), [Command::NewFolder]);
        driven.run(Command::SaveAs);
        assert!(driven.platform.suggested.is_empty());
    }
}

#[test]
fn german_names_with_an_umlaut_stand_with_their_letter() {
    let names = |language| -> Vec<String> {
        let all = palette::commands("", &[], language, |_| true);
        all.iter()
            .map(|&index| PALETTE[index].name(language).into_owned())
            .collect()
    };
    let german = names(Language::German);
    assert!(
        german[0].starts_with('A') || german[0].starts_with('Ä'),
        "{german:?}"
    );
    let at = |name: &str| german.iter().position(|other| other == name).expect(name);
    assert!(at("Öffnen …") < at("Rückgängig"));
    assert!(at("Über Bracefly") < at("Weitersuchen"));
    assert_eq!(names(Language::English)[0], "About Bracefly");
}

#[test]
fn commands_of_the_text_wait_and_the_others_close_the_box() {
    for kind in [
        Kind::Commands,
        Kind::Files,
        Kind::Recent,
        Kind::Everywhere,
        Kind::Line,
    ] {
        let (_place, mut driven) = opened("box-commands", &["a.txt", "b.txt"]);
        for entry in PALETTE {
            let command = entry.command;
            if !edits_text(command) {
                continue;
            }
            driven.run(kind.command());
            assert!(!driven.run(command), "{command:?}");
            assert_eq!(driven.whole_text(), "text\n", "{command:?}");
            assert!(!driven.is_closed(), "{command:?}");
            driven.key(Key::Escape);
            assert!(driven.is_closed());
        }
        // Home and End of the Mac scroll nothing.
        driven.run(kind.command());
        assert!(!driven.run(Command::ScrollToEnd));
        assert!(!driven.is_closed());
        // A command of the window closes the box and runs.
        driven.run(Command::PreviousTab);
        assert!(driven.is_closed());
        assert_eq!(driven.at(), ("a.txt".into(), 1));
        // One that opens a list of its own takes the place of this one.
        driven.run(kind.command());
        let other = if kind == Kind::Commands {
            Kind::Files
        } else {
            Kind::Commands
        };
        driven.run(other.command());
        assert_eq!(driven.chooser().kind, other);
        driven.key(Key::Escape);
        // Dropped files open, and the context menu and a click beside only
        // close.
        for event in [
            Event::Dropped(Vec::new()),
            Event::ContextMenu(Some((500.0, 500.0))),
            Event::Mouse {
                action: MouseAction::Press { clicks: 1 },
                x: 500.0,
                y: 700.0,
                modifiers: NONE,
            },
        ] {
            driven.run(kind.command());
            assert!(!driven.is_closed());
            driven.send(&event);
            assert!(driven.is_closed(), "{event:?}");
        }
    }
}

#[test]
fn every_list_opens_from_wherever_the_keys_are() {
    let (_place, mut driven) = opened("box-anywhere", &["a.txt", "b.txt"]);
    let lists = [
        Kind::Commands,
        Kind::Files,
        Kind::Recent,
        Kind::Everywhere,
        Kind::Line,
    ];
    for kind in lists {
        for from in 0..5 {
            match from {
                0 => driven.workspace.keys = Keys::Text,
                1 => driven.choose_in_tree("a.txt"),
                2 => {
                    driven.run(Command::Find);
                }
                3 => {
                    driven.run(Command::FindInFolder);
                }
                _ => {
                    driven.choose_in_tree("a.txt");
                    driven.run(Command::Rename);
                }
            }
            assert!(driven.run(kind.command()), "{kind:?} from {from}");
            assert_eq!(driven.chooser().kind, kind, "from {from}");
            driven.key(Key::Escape);
            assert!(driven.is_closed());
        }
    }
}

#[test]
fn recent_files_lists_what_was_open_last_and_goes_on_with_its_key() {
    let (place, mut driven) = opened("box-recent", &["a.txt", "src/b.txt", "c.txt", "d.txt"]);
    let outside = Place::new("box-recent-outside");
    outside.write("e.txt", "text\n");
    driven.open(&outside, "e.txt");
    let whole = outside.join("e.txt").to_string_lossy().replace('\\', "/");
    driven.open(&place, "a.txt");
    driven.run(Command::RecentFiles);
    // The active file is not among them; one outside the folder shows its
    // whole path.
    assert_eq!(driven.names(), [&whole, "d.txt", "c.txt", "src/b.txt"]);
    assert_eq!(driven.entry(), whole);
    // The key again goes on, round the list.
    for name in ["d.txt", "c.txt", "src/b.txt", &whole, "d.txt"] {
        driven.run(Command::RecentFiles);
        assert_eq!(driven.entry(), name);
    }
    driven.key(Key::Enter);
    assert!(driven.is_closed());
    assert_eq!(driven.at().0, "d.txt");
    // Enter alone goes back to the file before.
    driven.run(Command::RecentFiles);
    driven.key(Key::Enter);
    assert_eq!(driven.at().0, "a.txt");
    // A closed file stays in the list, one that is gone does not.
    driven.run(Command::PreviousTab);
    driven.run(Command::CloseTab);
    std::fs::remove_file(place.join("c.txt")).expect("removed");
    driven.run(Command::RecentFiles);
    let names = driven.names();
    assert!(names.contains(&whole), "{names:?}");
    let open = driven.tabs().contains(&"c.txt".into());
    assert_eq!(names.contains(&"c.txt".into()), open, "{names:?}");
    // Typing looks at the names.
    driven.typed("b");
    assert_eq!(driven.names(), ["src/b.txt"]);
    driven.key(Key::Enter);
    assert_eq!(driven.at().0, "b.txt");
}

#[test]
fn quick_open_offers_only_the_files_of_the_folder() {
    let (_place, mut driven) = opened("box-inside", &["a.txt", "b.txt"]);
    let outside = Place::new("box-inside-outside");
    outside.write("other.txt", "text\n");
    driven.open(&outside, "other.txt");
    driven.run(Command::PreviousTab);
    for (kind, offers) in [
        (Kind::Files, false),
        (Kind::Recent, true),
        (Kind::Everywhere, true),
    ] {
        driven.run(kind.command());
        let names = driven.names();
        let is_there = names.iter().any(|name| name.ends_with("/other.txt"));
        assert_eq!(is_there, offers, "{kind:?}: {names:?}");
    }
}

#[test]
fn a_file_that_is_gone_leaves_the_lists_and_a_new_one_with_a_tab_stays() {
    let (place, mut driven) = opened("box-gone", &["a.txt", "b.txt", "c.txt"]);
    driven.run(Command::CloseTab);
    std::fs::remove_file(place.join("c.txt")).expect("removed");
    // A name from the command line without a file yet.
    driven.send(&Event::OpenPaths {
        paths: vec![place.join("new.txt")],
        wait: None,
        routed: true,
    });
    driven.run(Command::PreviousTab);
    for kind in [Kind::Recent, Kind::Files, Kind::Everywhere] {
        driven.run(kind.command());
        let names = driven.names();
        assert!(names.contains(&"new.txt".into()), "{kind:?}: {names:?}");
        assert!(!names.contains(&"c.txt".into()), "{kind:?}: {names:?}");
        driven.key(Key::Escape);
    }
}

#[test]
fn the_list_stands_before_the_disk_told_what_is_there() {
    let (place, mut driven) = opened("box-disk", &["a.txt", "b.txt", "c.txt", "d.txt"]);
    for _ in 0..3 {
        driven.run(Command::CloseTab);
    }
    std::fs::remove_file(place.join("c.txt")).expect("removed");
    for kind in [Kind::Recent, Kind::Files, Kind::Everywhere] {
        driven.platform.held = Some(Vec::new());
        driven.run(kind.command());
        let tasks = driven.platform.held.take().expect("the tasks");
        let names = |driven: &Driven| {
            let mut names = driven.names();
            names.retain(|name| name != "Files");
            names
        };
        assert_eq!(names(&driven), ["b.txt", "c.txt", "d.txt"], "{kind:?}");
        // The chosen file stays chosen when one goes.
        for _ in 0..2 {
            driven.key(Key::Down);
        }
        assert_eq!(driven.entry(), "d.txt");
        let events: Vec<Event> = tasks.into_iter().filter_map(|task| task()).collect();
        let looked = |event: &&Event| matches!(event, Event::LookedUp(_));
        let event = events.iter().find(looked).expect("a look at the disk");
        assert!(driven.send(event));
        assert_eq!(names(&driven), ["b.txt", "d.txt"], "{kind:?}");
        assert_eq!(driven.entry(), "d.txt");
        // The same answer changes nothing more, and after the box nothing.
        assert!(!driven.send(event));
        driven.key(Key::Escape);
        assert!(!driven.send(event));
    }
    // It is back in the list once the file is back.
    place.write("c.txt", "text\n");
    driven.run(Command::RecentFiles);
    assert_eq!(driven.names(), ["b.txt", "c.txt", "d.txt"]);
    // With every file in a tab there is nothing to look up.
    driven.key(Key::Escape);
    for name in ["b.txt", "c.txt", "d.txt"] {
        driven.open(&place, name);
    }
    driven.platform.held = Some(Vec::new());
    driven.run(Command::RecentFiles);
    assert!(driven.platform.held.take().expect("no task").is_empty());
}

#[test]
fn without_a_folder_recent_files_goes_on_with_those_of_the_first_page() {
    let place = folder(
        "box-page",
        &[("a.txt", "a"), ("b.txt", "b"), ("c.txt", "c")],
    );
    let paths: Vec<_> = ["a.txt", "b.txt"].map(|name| place.join(name)).into();
    let mut driven = Driven::of(Workspace::open(&paths).expect("the files open"));
    // One of them closes again.
    driven.run(Command::NextTab);
    driven.run(Command::NextTab);
    while driven.at().0 != "b.txt" {
        driven.run(Command::NextTab);
    }
    driven.run(Command::CloseTab);
    let editor = Rc::clone(&driven.workspace.editor);
    editor.borrow_mut().remember(&place.join("c.txt"));
    // A folder is no file to go to, and a file on the page that was open in
    // the window is listed once.
    editor.borrow_mut().remember(&place.0);
    editor.borrow_mut().remember(&place.join("b.txt"));
    // They come when the disk told which of them are files.
    driven.platform.held = Some(Vec::new());
    driven.run(Command::RecentFiles);
    assert_eq!(driven.names().len(), 1);
    for task in driven.platform.held.take().expect("the task") {
        let event = task().expect("what is there");
        driven.send(&event);
    }
    let names = driven.names();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names[0].ends_with("/b.txt") && names[1].ends_with("/c.txt"));
    driven.typed("c");
    driven.key(Key::Enter);
    assert_eq!(driven.at().0, "c.txt");
}

/// A window whose folder has `count` files with `save` in their names.
fn saves(test: &str, count: usize) -> (Place, Driven) {
    let names: Vec<String> = (0..count)
        .map(|index| format!("save{index:02}.txt"))
        .collect();
    let files: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "text\n")).collect();
    let place = folder(test, &files);
    let driven = Driven::new(&place);
    (place, driven)
}

#[test]
fn search_everywhere_lists_files_and_commands_under_headings() {
    let (_place, mut driven) = saves("box-everywhere", 3);
    // With a text there is Save As, too.
    driven
        .workspace
        .add_new(crate::workspace::document::Document::default());
    driven.run(Command::SearchEverywhere);
    // Nothing was used yet, so nothing is listed before typing.
    assert!(driven.names().is_empty());
    assert_eq!(driven.box_rows(), ["Search Everywhere"]);
    driven.typed("save");
    assert_eq!(
        driven.names(),
        [
            "Files",
            "save00.txt",
            "save01.txt",
            "save02.txt",
            "Commands",
            "Save",
            "Save As\u{2026}"
        ]
    );
    assert_eq!(driven.entry(), "save00.txt");
    // No heading is ever chosen.
    let mut way = Vec::new();
    for key in [
        Key::Up,
        Key::Down,
        Key::Down,
        Key::Down,
        Key::Down,
        Key::Down,
        Key::Up,
        Key::Up,
        Key::PageUp,
        Key::PageDown,
        Key::PageUp,
    ] {
        driven.key(key);
        way.push(driven.entry());
    }
    assert_eq!(
        way,
        [
            "save00.txt",
            "save01.txt",
            "save02.txt",
            "Save",
            "Save As\u{2026}",
            "Save As\u{2026}",
            "Save",
            "save02.txt",
            "save00.txt",
            "Save As\u{2026}",
            "save00.txt"
        ]
    );
    // Tab and the gesture of the box go to the other group and back.
    driven.key(Key::Down);
    driven.key(Key::Tab);
    assert_eq!(driven.entry(), "Save");
    driven.shifted(Key::Tab);
    assert_eq!(driven.entry(), "save00.txt");
    driven.run(Command::SearchEverywhere);
    assert_eq!(driven.entry(), "Save");
    driven.run(Command::SearchEverywhere);
    assert_eq!(driven.entry(), "save00.txt");
    // With one group there is no other.
    driven.typed("0");
    driven.key(Key::Down);
    assert_eq!(driven.names().len(), 4);
    assert!(!driven.key(Key::Tab));
    assert_eq!(driven.entry(), "save01.txt");
    driven.key(Key::Enter);
    assert_eq!(driven.at().0, "save01.txt");
}

#[test]
fn a_heading_shows_above_the_first_entry_where_two_rows_have_room() {
    let (_place, mut driven) = saves("box-headings", 14);
    driven.run(Command::SearchEverywhere);
    driven.typed("s");
    let names = driven.names();
    let headings = ["Files", "Commands"]
        .map(|name| names.iter().position(|row| row == name).expect("a heading"));
    assert_eq!(names.len(), ENTRIES + 2);
    for rows in 1..=4 {
        // Above the list and below it are 36 pixels, and a row takes 16.
        let low = Viewport {
            height: 36 + 16 * rows,
            ..window()
        };
        let rows = rows as usize;
        let press = |driven: &mut Driven, key| {
            let modifiers = NONE;
            let event = Event::Key { key, modifiers };
            let platform = &mut driven.platform;
            driven.workspace.handle(&event, &low, platform);
            let choice = driven.chooser().choice;
            assert!((choice.first..choice.first + rows).contains(&choice.chosen));
            choice
        };
        for _ in 0..names.len() {
            press(&mut driven, Key::Down);
        }
        for heading in headings.into_iter().rev() {
            let mut choice = driven.chooser().choice;
            while choice.chosen > heading + 1 {
                choice = press(&mut driven, Key::Up);
            }
            let first = if rows == 1 { heading + 1 } else { heading };
            assert_eq!((choice.chosen, choice.first), (heading + 1, first));
        }
    }
}

#[test]
fn both_groups_get_room_in_search_everywhere() {
    let (_place, mut driven) = saves("box-room", 14);
    let count = |driven: &Driven| {
        let names = driven.names();
        let files = names.iter().filter(|name| name.ends_with(".txt")).count();
        let headings = names
            .iter()
            .filter(|name| ["Files", "Commands"].contains(&name.as_str()))
            .count();
        (files, names.len() - files - headings)
    };
    driven.run(Command::SearchEverywhere);
    for (typed, files, commands) in [
        // Fourteen files and a command: without a text there is no Save As.
        ("save", ENTRIES - 1, 1),
        // Fourteen files and more commands than fit.
        ("s", ENTRIES - LEAST, LEAST),
        ("save1", 5, 0),
        ("toggle", 0, ENTRIES),
        ("saveline", 0, 0),
    ] {
        driven.run(Command::SelectAll);
        driven.typed(typed);
        assert_eq!(count(&driven), (files, commands), "{typed}");
    }
}

#[test]
fn search_everywhere_starts_with_what_was_used_last() {
    let (_place, mut driven) = opened("box-last", &["a.txt", "b.txt", "c.txt"]);
    for _ in 0..2 {
        driven.run(Command::CommandPalette);
        driven.search("select all");
    }
    let run_last = driven.workspace.editor.borrow().recent_commands.clone();
    assert_eq!(run_last, [Command::SelectAll]);
    driven.run(Command::SearchEverywhere);
    assert_eq!(
        driven.names(),
        ["Files", "b.txt", "a.txt", "Commands", "Select All"]
    );
    // A command runs from here as from the palette, and comes first there.
    driven.search("duplicate");
    assert!(driven.is_closed());
    assert_eq!(driven.whole_text(), "text\ntext\n");
    driven.run(Command::CommandPalette);
    assert_eq!(
        driven.names()[..2],
        ["Duplicate Line or Selection", "Select All"]
    );
    driven.run(Command::CommandPalette);
    assert!(driven.is_closed());
    driven.run(Command::SearchEverywhere);
    assert_eq!(driven.names().len(), 6);
}

#[test]
fn a_chosen_row_stays_when_the_files_arrive() {
    let (_place, mut driven) = saves("box-arrive", 3);
    // Until the user moves the choice, it is on the first entry, whatever
    // comes above it.
    for moves in 0..3 {
        driven.workspace.forget_files();
        driven.platform.held = Some(Vec::new());
        driven.run(Command::SearchEverywhere);
        driven.typed("sa");
        assert_eq!(driven.names()[..2], ["Commands", "Save"]);
        for _ in 0..moves {
            driven.key(Key::Down);
        }
        let chosen = driven.entry();
        let tasks = driven.platform.held.take().expect("the task");
        for task in tasks {
            let event = task().expect("the files");
            driven.send(&event);
        }
        assert_eq!(driven.names()[..2], ["Files", "save00.txt"]);
        let wanted = if moves == 0 { "save00.txt" } else { &*chosen };
        assert_eq!(driven.entry(), wanted);
        driven.key(Key::Escape);
    }
    // Typing chooses the first entry again, also where the chosen one stays
    // in the list.
    driven.run(Command::CommandPalette);
    driven.typed("sel");
    driven.key(Key::Down);
    let chosen = driven.entry();
    driven.typed("e");
    assert!(driven.names().contains(&chosen));
    assert_ne!(driven.entry(), chosen);
    assert_eq!(driven.entry(), driven.names()[0]);
    // Files that arrive for Recent Files change nothing there.
    driven.key(Key::Escape);
    driven.platform.held = Some(Vec::new());
    driven.run(Command::QuickOpen);
    let tasks = driven.platform.held.take().expect("the task");
    driven.run(Command::RecentFiles);
    let before = driven.names();
    for task in tasks {
        let event = task().expect("the files");
        assert!(!driven.send(&event));
    }
    assert_eq!(driven.names(), before);
}

#[test]
fn a_chosen_row_far_down_shows_in_the_list() {
    let (_place, mut driven) = saves("box-far", 40);
    driven.run(Command::QuickOpen);
    // The Page keys, which come as commands of the text on macOS, go on by
    // a row less than the twelve shown.
    let page_down = Event::Key {
        key: Key::PageDown,
        modifiers: NONE,
    };
    for (event, name) in [
        (page_down, "save11.txt"),
        (Event::Command(Command::ScrollPageDown), "save22.txt"),
        (Event::Command(Command::ScrollPageUp), "save11.txt"),
        (Event::Command(Command::ScrollPageUp), "save00.txt"),
    ] {
        assert!(driven.send(&event));
        assert_eq!(driven.entry(), name, "{event:?}");
    }
    for _ in 0..20 {
        driven.key(Key::Down);
    }
    let name = driven.entry();
    let is_shown = |driven: &mut Driven| {
        let row = name.clone();
        driven.box_rows().iter().any(|shown| shown.contains(&row))
    };
    assert!(is_shown(&mut driven));
    // The files gathered again keep it chosen and in sight.
    let root = driven.workspace.tree.as_ref().expect("a tree").root.clone();
    std::fs::write(root.join("another.txt"), "").expect("a file");
    driven.workspace.gather(&mut driven.platform);
    driven.send(&Event::Tick);
    assert_eq!(driven.entry(), name);
    assert!(is_shown(&mut driven));
    // A click takes the row that the scrolled list shows there.
    let (x, y) = (300.0, 40.0 + 16.0 * 2.0);
    driven.send(&turn(5.0, x, y));
    let row = driven.box_rows()[3].clone();
    assert_ne!(row, name);
    driven.click(x, y);
    assert_eq!(driven.at().0, row);
}

#[test]
fn go_to_line_starts_with_the_cursor_and_goes_where_it_says() {
    let (_place, mut driven) = with_lines("box-line", 200);
    driven.key(Key::Down);
    driven.key(Key::Down);
    driven.key(Key::Right);
    driven.run(Command::GoToLine);
    assert_eq!(driven.field(), ("3:2".into(), "3:2".into()));
    // Undo does not take away what the field began with.
    assert!(!driven.run(Command::Undo));
    driven.typed("7");
    driven.run(Command::Undo);
    assert_eq!(driven.field(), ("3:2".into(), "3:2".into()));
    assert_eq!(driven.box_rows(), ["3:2", "Go to line 3 of 200, column 2"]);
    // Typing takes the place of what is selected, and moves nothing yet.
    driven.typed("120:5");
    assert_eq!(
        driven.box_rows(),
        ["120:5", "Go to line 120 of 200, column 5"]
    );
    assert_eq!(driven.line(), 3);
    driven.key(Key::Enter);
    assert!(driven.is_closed());
    assert_eq!(driven.line(), 120);
    driven.typed("X");
    assert!(driven.whole_text().contains("\nabcdXefghij\n"));
    // Relative lines count from the cursor's.
    for (typed, line, row) in [
        ("+10", 130, "Go to line 130 of 200, column 1"),
        ("-30", 100, "Go to line 100 of 200, column 1"),
        ("+1000", 200, "Go to line 200 of 200, column 1"),
        ("-1000", 1, "Go to line 1 of 200, column 1"),
        (":99", 1, "Go to line 1 of 200, column 11"),
        ("0", 1, "Go to line 1 of 200, column 1"),
        ("999999", 200, "Go to line 200 of 200, column 1"),
    ] {
        driven.run(Command::GoToLine);
        driven.typed(typed);
        assert_eq!(driven.box_rows()[1], row, "{typed}");
        driven.key(Key::Enter);
        assert_eq!(driven.line(), line, "{typed}");
    }
    // It is a jump: Back leads to where the last one began.
    assert!(driven.run(Command::Back));
    assert_eq!(driven.line(), 1);
}

#[test]
fn go_to_line_says_what_it_takes_and_waits_for_it() {
    let (_place, mut driven) = with_lines("box-takes", 12);
    driven.platform.language = Language::German;
    driven.run(Command::GoToLine);
    assert_eq!(
        driven.box_rows(),
        ["1:1", "Gehe zu Zeile 1 von 12, Spalte 1"]
    );
    driven.key(Key::Backspace);
    assert_eq!(
        driven.box_rows(),
        [
            "Gehe zu Zeile",
            "Zeilennummer von 1 bis 12 eingeben, Zeile:Spalte, +N oder −N"
        ]
    );
    driven.typed("x");
    assert_eq!(
        driven.box_rows()[1],
        "Zeilennummer von 1 bis 12 eingeben, Zeile:Spalte, +N oder −N"
    );
    assert!(!driven.key(Key::Enter));
    assert!(!driven.is_closed());
    // The command again closes it, and so does Escape; the cursor stays.
    driven.run(Command::GoToLine);
    assert!(driven.is_closed());
    driven.run(Command::GoToLine);
    driven.typed("9");
    driven.key(Key::Escape);
    assert!(driven.is_closed());
    assert_eq!(driven.line(), 1);
    // A click on the row goes there, too.
    driven.run(Command::GoToLine);
    driven.typed("9");
    driven.click(500.0, 40.0);
    assert!(driven.is_closed());
    assert_eq!(driven.line(), 9);
    // Without a text there is nowhere to go.
    driven.run(Command::CloseTab);
    assert!(!driven.run(Command::GoToLine));
    assert!(driven.is_closed());
}

#[test]
fn go_to_line_goes_by_the_text_as_it_is() {
    let (place, mut driven) = with_lines("box-reload", 20);
    driven.run(Command::GoToLine);
    driven.typed("99:4");
    assert_eq!(driven.box_rows()[1], "Go to line 20 of 20, column 1");
    // Another program adds lines while the box is open.
    place.write("a.txt", "abcdefghij\n".repeat(120));
    driven.send(&Event::FilesChanged);
    assert_eq!(driven.box_rows()[1], "Go to line 99 of 121, column 4");
    driven.key(Key::Enter);
    assert_eq!(driven.line(), 99);
}

#[test]
fn go_to_line_gives_the_text_the_keys() {
    let (_place, mut driven) = with_lines("box-keys", 50);
    let commands = [
        None,
        Some(Command::Find),
        Some(Command::Replace),
        Some(Command::FindInFolder),
    ];
    for command in commands {
        match command {
            Some(command) => {
                driven.run(command);
            }
            None => driven.choose_in_tree("a.txt"),
        }
        driven.run(Command::GoToLine);
        driven.search("30:3");
        driven.typed("!");
        assert_eq!(driven.line(), 30);
        assert!(
            driven.whole_text().contains("\nab!cdefghij\n"),
            "{command:?}"
        );
        driven.run(Command::Undo);
        driven.run(Command::GoToLine);
        driven.search("1");
    }
    // Only one cursor is left, and no selection.
    driven.run(Command::SelectAll);
    driven.run(Command::GoToLine);
    driven.search("2:2");
    driven.typed("!");
    assert_eq!(driven.whole_text().lines().nth(1), Some("a!bcdefghij"));
}

#[test]
fn the_box_shows_its_name_its_note_and_its_caret() {
    let (_place, mut driven) = opened("box-drawn", &["a.txt", "b.txt"]);
    for (kind, english, german) in [
        (Kind::Commands, "Command Palette", "Befehlspalette"),
        (Kind::Files, "Go to File", "Gehe zu Datei"),
        (Kind::Recent, "Recent Files", "Zuletzt verwendete Dateien"),
        (Kind::Everywhere, "Search Everywhere", "Überall suchen"),
    ] {
        for (language, name) in [(Language::English, english), (Language::German, german)] {
            driven.platform.language = language;
            driven.run(kind.command());
            assert_eq!(driven.box_rows()[0], name);
            driven.key(Key::Escape);
        }
    }
    driven.platform.language = Language::English;
    // Quick open says that ignored files are included, and what is typed
    // ends before that.
    driven.run(Command::QuickOpen);
    driven.run(Command::QuickOpen);
    let ends = |driven: &mut Driven| driven.box_rows()[0].ends_with(" with ignored files");
    assert!(ends(&mut driven));
    // So does the other list with the folder's files, and no more.
    for (kind, says) in [
        (Kind::Commands, false),
        (Kind::Recent, false),
        (Kind::Everywhere, true),
        (Kind::Files, true),
    ] {
        driven.run(kind.command());
        assert_eq!(ends(&mut driven), says, "{kind:?}");
    }
    driven.typed(&"x".repeat(100));
    assert!(ends(&mut driven));
    let caret = |driven: &mut Driven| -> Rect {
        let color = window().palette().cursor;
        let frame = driven.workspace.frame(&whole_window());
        let mut quads = frame
            .overlay
            .quads
            .iter()
            .filter(|quad| quad.color == color);
        let caret = quads.next().expect("a caret").rect;
        assert!(quads.next().is_none());
        caret
    };
    // The box is 72 cells of 8 pixels wide, in the middle of 1000; the note
    // takes 18 cells and one before it.
    let (left, right) = (212.0 + 4.0, 788.0 - 4.0);
    assert!(caret(&mut driven).x <= right - 19.0 * 8.0);
    driven.key(Key::Home);
    assert_eq!(caret(&mut driven).x, left);
    // A click in the field puts the caret there, one below the list does
    // nothing.
    driven.click(left + 3.0 * 8.0 + 2.0, 20.0);
    driven.typed("y");
    assert_eq!(driven.field().0.find('y'), Some(3));
    let places = super::Places::new(driven.chooser().rows.len(), &window());
    let bottom = places.top + places.height - 1.0;
    driven.click(left + 6.0 * 8.0, bottom);
    driven.typed("z");
    assert_eq!(driven.field().0.find('z'), Some(4));
}

#[test]
fn a_heading_takes_no_click_and_a_command_shows_its_shortcut() {
    let (_place, mut driven) = saves("box-click", 2);
    driven.run(Command::SearchEverywhere);
    driven.typed("save");
    assert_eq!(
        driven.box_rows(),
        [
            "save",
            "Files",
            "save00.txt",
            "save01.txt",
            "Commands",
            "Save Ctrl+S"
        ]
    );
    // The rows begin at 32, a row per 16 pixels; the entries are indented
    // below the headings.
    let frame = driven.workspace.frame(&whole_window());
    let start = |baseline: f32| {
        let glyphs = frame.overlay.glyphs.iter();
        let xs = glyphs.filter(|glyph| (glyph.baseline - baseline).abs() < 0.5);
        xs.map(|glyph| glyph.x).fold(f32::MAX, f32::min)
    };
    let heading = start(44.0);
    assert_eq!(heading, 216.0);
    assert_eq!(start(44.0 + 16.0), heading + 16.0);
    assert_eq!(start(44.0 + 4.0 * 16.0), heading + 16.0);
    for heading in [0.0, 3.0] {
        assert!(!driven.is_closed());
        driven.click(300.0, 40.0 + 16.0 * heading);
        assert!(!driven.is_closed());
    }
    driven.click(300.0, 40.0 + 16.0 * 2.0);
    assert!(driven.is_closed());
    assert_eq!(driven.at().0, "save01.txt");
    // In a narrow window a name ends a cell before its shortcut.
    driven.run(Command::CommandPalette);
    driven.typed("dupl");
    let narrow = Viewport {
        width: 280,
        ..window()
    };
    let glyphs = &driven.workspace.frame(&narrow).overlay.glyphs;
    assert_eq!(rows_of(glyphs.iter())[1], "Duplicate Line or Sele Ctrl+D");
}

#[test]
fn the_language_of_the_file_is_chosen_and_shows_at_first() {
    let (_place, mut driven) = opened("box-language", &["a.txt"]);
    let all = crate::lang::BUILT_IN;
    let last = all[all.len() - 1];
    driven.workspace.set_language(last, &window());
    driven.run(Command::ChangeLanguage);
    let name = last.name(Language::English);
    assert_eq!(driven.entry(), name);
    let rows = driven.box_rows();
    let row = format!("{name} current");
    assert!(rows.contains(&row), "{rows:?}");
    // It is the only one with the mark.
    let marked = rows.iter().filter(|row| row.ends_with(" current"));
    assert_eq!(marked.count(), 1, "{rows:?}");
}

/// Random events with the box open and closed: the choice is always an
/// entry of the list, no heading, and the text changes only through what
/// closes the box.
fn walk(seed: u64) {
    const COMMANDS: &[Command] = &[
        Command::CommandPalette,
        Command::QuickOpen,
        Command::RecentFiles,
        Command::SearchEverywhere,
        Command::GoToLine,
        Command::ChangeLanguage,
        Command::ToggleIgnoredFiles,
        Command::SelectAll,
        Command::Copy,
        Command::Cut,
        Command::Paste,
        Command::Undo,
        Command::Redo,
        Command::DuplicateLine,
        Command::DeleteLine,
        Command::ScrollPageDown,
        Command::ScrollPageUp,
        Command::ScrollToStart,
        Command::CloseTab,
        Command::ReopenClosedTab,
        Command::NextTab,
        Command::Back,
        Command::Forward,
        Command::ToggleFileTree,
    ];
    const TEXTS: &[&str] = &[
        "s", "a", "e", "sav", " ", "12", ":", "+", "-", "\u{6F22}", "li", ".txt",
    ];
    const KEYS: &[Key] = &[
        Key::Up,
        Key::Down,
        Key::PageUp,
        Key::PageDown,
        Key::Left,
        Key::Right,
        Key::Home,
        Key::End,
        Key::Backspace,
        Key::Delete,
        Key::Tab,
        Key::Enter,
        Key::Escape,
    ];
    let mut random = Random(seed);
    let (_place, mut driven) = saves(&format!("box-walk-{seed}"), 14);
    for step in 0..1500 {
        // Now and then the window has room for few rows or none.
        let window = Viewport {
            height: random.pick(&[800, 800, 800, 300, 90, 64, 48, 20]),
            width: random.pick(&[1000, 1000, 400, 60]),
            ..window()
        };
        let modifiers = Modifiers {
            shift: random.below(4) == 0,
            control: random.below(6) == 0,
            alt: false,
        };
        #[expect(clippy::cast_precision_loss, reason = "a point of a small window")]
        let (x, y) = (random.below(1000) as f32, random.below(260) as f32);
        let event = match random.below(12) {
            0..3 => Event::Command(random.pick(COMMANDS)),
            3..6 => Event::Text(random.pick(TEXTS).to_owned()),
            6..10 => Event::Key {
                key: random.pick(KEYS),
                modifiers,
            },
            10 => Event::Mouse {
                action: random.pick(&[
                    MouseAction::Press { clicks: 1 },
                    MouseAction::Drag,
                    MouseAction::Release,
                ]),
                x,
                y,
                modifiers,
            },
            _ => turn(random.pick(&[-3.0, 1.0, 5.0]), x, y),
        };
        let text = |driven: &Driven| {
            let view = driven.workspace.active_view()?;
            Some((view.path.clone(), view.text.to_string(), view.cursor))
        };
        let before = driven.workspace.chooser.is_some().then(|| text(&driven));
        driven
            .workspace
            .handle(&event, &window, &mut driven.platform);
        while let Some(event) = driven.platform.background.pop() {
            driven
                .workspace
                .handle(&event, &window, &mut driven.platform);
        }
        driven.workspace.frame(&window);
        let Some(chooser) = &driven.workspace.chooser else {
            continue;
        };
        let count = chooser.rows.len();
        assert!(
            chooser.choice.chosen < count.max(1),
            "step {step}: {event:?}: {chooser:?}"
        );
        assert!(
            !chooser.is_heading(chooser.choice.chosen),
            "step {step}: {event:?}: {chooser:?}"
        );
        assert!(!chooser.input.text().contains(['\n', '\t']));
        // The keys that move the choice keep it in sight.
        let shown = super::Places::new(count, &window).rows;
        let moves = matches!(
            event,
            Event::Key {
                key: Key::Up | Key::Down | Key::PageUp | Key::PageDown,
                ..
            }
        );
        if moves && shown > 0 && count > 0 {
            let first = chooser.choice.first;
            assert!(
                (first..first + shown).contains(&chooser.choice.chosen),
                "step {step}: {event:?} with {shown} rows: {chooser:?}"
            );
        }
        if let Some(before) = before
            && !matches!(event, Event::Command(_))
        {
            let ran = matches!(
                event,
                Event::Key {
                    key: Key::Enter,
                    ..
                } | Event::Mouse { .. }
            );
            assert!(ran || text(&driven) == before, "step {step}: {event:?}");
        }
    }
    assert!(driven.platform.errors.is_empty());
}

#[test]
fn random_events_keep_the_choice_on_an_entry() {
    walk(7);
    walk(0x9E37_79B9);
}
