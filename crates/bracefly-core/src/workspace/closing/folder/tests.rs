//! Tests of Close Folder: what goes with the folder and what stays, the questions before
//! that, and what a window knows of its folder afterwards.

use std::path::PathBuf;

use crate::editorconfig::Properties;
use crate::testing::Place;
use crate::ui::{App, Command, Event, Key, Language, MenuEntry, SaveChoice};
use crate::view::TextView;
use crate::workspace::document::Document;
use crate::workspace::driven::{Driven, FILE, folder, started, whole_window};
use crate::workspace::lower::Lower;
use crate::workspace::overlay::row_height;
use crate::workspace::sides::Side;
use crate::workspace::{Keys, Workspace};

/// The files of the folder, and one beside it.
const FILES: &[(&str, &str)] = &[
    ("app/a.txt", "one\n"),
    ("app/sub/b.txt", "one two\n"),
    ("app/sub/c.txt", "three\n"),
    ("far.txt", "one far\n"),
];

/// A window with the folder `app` and with a file of it and one from elsewhere.
fn window(test: &str) -> (Place, Driven) {
    let place = folder(&format!("close-folder-{test}"), FILES);
    let mut driven = Driven::of(Workspace::new());
    driven.workspace.open_folder(&place.join("app"));
    for name in ["app/a.txt", "far.txt", "app/sub/b.txt"] {
        driven.open(&place, name);
    }
    (place, driven)
}

/// Opens the folder `app` in the same window again, as Open does.
fn open_again(driven: &mut Driven, place: &Place) {
    let (workspace, platform) = (&mut driven.workspace, &mut driven.platform);
    assert!(workspace.open_folder_window(&place.join("app"), platform));
    driven.send(&Event::Tick);
}

/// The commands of the menu that a right click at `at` opens.
fn menu_at(driven: &mut Driven, at: (f32, f32)) -> Vec<Command> {
    driven.platform.menus.clear();
    driven.send(&Event::ContextMenu(Some(at)));
    let (entries, _) = driven.platform.menus.pop().expect("a menu");
    let command = |entry: MenuEntry| match entry {
        MenuEntry::Command { command, .. } => Some(command),
        _ => None,
    };
    entries.into_iter().filter_map(command).collect()
}

#[test]
fn the_files_of_the_folder_go_with_it_and_the_window_stays() {
    let (place, mut driven) = window("goes");
    assert_eq!(driven.row(), ["a.txt", "far.txt", "[b.txt]"]);
    assert!(driven.workspace.can_run(Command::CloseFolder));
    assert!(driven.run(Command::CloseFolder));
    assert_eq!(driven.row(), ["[far.txt]"]);
    assert!(driven.workspace.tree.is_none());
    assert_eq!(driven.workspace.keys, Keys::Text);
    assert!(!driven.platform.closed_window);
    assert!(driven.platform.questions.is_empty() && driven.platform.asked.is_empty());
    // There is nothing left to close, and nobody watches the folder any more.
    assert!(!driven.workspace.can_run(Command::CloseFolder));
    assert!(!driven.run(Command::CloseFolder));
    let watched = |driven: &Driven, path: PathBuf| {
        let mut watches = driven.platform.watches.iter();
        watches.any(|watch| watch.folder == path)
    };
    assert!(!watched(&driven, place.join("app")));
    // Its files come back one by one in their order.
    driven.run(Command::ReopenClosedTab);
    assert_eq!(driven.row(), ["far.txt", "[a.txt]"]);
    driven.run(Command::ReopenClosedTab);
    assert_eq!(driven.row(), ["far.txt", "a.txt", "[b.txt]"]);
    assert!(!driven.workspace.can_run(Command::ReopenClosedTab));
}

/// What a window without a folder shows is what one shows that never had any.
#[test]
fn nothing_of_the_folder_shows_afterwards() {
    let (place, mut driven) = window("frame");
    driven.workspace.has_focus = true;
    driven.go_to("far.txt");
    driven.run(Command::FindInFolder);
    driven.search("one");
    assert!(driven.workspace.shows(Lower::Search));
    driven.run(Command::CloseFolder);
    let mut other = Driven::of(Workspace::new());
    other.workspace.has_focus = true;
    other.open(&place, "far.txt");
    other.send(&Event::Tick);
    driven.send(&Event::Tick);
    let window = whole_window();
    assert_eq!(
        driven.workspace.frame(&window),
        other.workspace.frame(&window)
    );
}

/// The page of what was opened last has the folder at the top, whatever was opened in it
/// since, and a click there opens it again.
#[test]
fn the_folder_stands_first_on_the_page_of_the_start() {
    let (place, mut driven) = window("start");
    driven.go_to("far.txt");
    driven.run(Command::CloseTab);
    driven.run(Command::CloseFolder);
    assert_eq!(driven.workspace.tab_count(), 0);
    let recent = driven.workspace.editor.borrow().recent_paths.clone();
    assert_eq!(recent[0], place.join("app"));
    // The third row of the page is the first path, below the title and a gap.
    let row = row_height(&whole_window());
    driven.click(
        400.0,
        2.5f32.mul_add(row, Workspace::bar_height(&whole_window())),
    );
    assert!(driven.platform.windows.is_empty() && driven.platform.raised.is_empty());
    let tree = driven.workspace.tree.as_ref().expect("a tree");
    let names: Vec<&str> = tree.rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["app", "sub", "a.txt"]);
    assert_eq!(driven.workspace.keys, Keys::Tree);
}

#[test]
fn an_unsaved_file_of_the_folder_is_asked_about_and_the_others_stay() {
    let (place, mut driven) = window("asks");
    let view = TextView::without_file(Properties::default());
    driven.workspace.add_new(Document::new(view, None));
    driven.typed("mine");
    // Nothing can be saved from now on.
    driven.platform.disk.set_full(true);
    for name in ["far.txt", "b.txt", "a.txt"] {
        driven.go_to(name);
        driven.typed("x");
    }
    let all = ["[a.txt]", "far.txt", "b.txt", "Untitled"];
    assert_eq!(driven.row(), all);
    // The question about the first file is cancelled, and everything is as it was.
    driven.errors();
    driven.platform.asked.clear();
    driven.platform.choice = Some(SaveChoice::Cancel);
    driven.run(Command::CloseFolder);
    assert_eq!(driven.row(), all);
    assert!(driven.workspace.tree.is_some());
    let asked = std::mem::take(&mut driven.platform.asked);
    assert_eq!(asked, ["Save the changes to a.txt?"]);
    // Neither the file from elsewhere nor the text without a file is asked about.
    driven.platform.choice = Some(SaveChoice::Discard);
    driven.run(Command::CloseFolder);
    assert!(driven.workspace.tree.is_none());
    let asked = std::mem::take(&mut driven.platform.asked);
    let expected = ["Save the changes to a.txt?", "Save the changes to b.txt?"];
    assert_eq!(asked, expected);
    assert_eq!(driven.row(), ["[far.txt]", "Untitled"]);
    // What was typed in them is there as before.
    assert_eq!(driven.whole_text(), "xone far\n");
    driven.go_to("Untitled");
    assert_eq!(driven.whole_text(), "mine");
    drop(place);
}

#[test]
fn what_was_typed_in_its_files_is_saved_first() {
    let (place, mut driven) = window("saved");
    driven.typed("x");
    driven.run(Command::CloseFolder);
    assert_eq!(driven.row(), ["[far.txt]"]);
    let text = std::fs::read_to_string(place.join("app/sub/b.txt"));
    assert_eq!(text.expect("a file"), "xone two\n");
    assert!(driven.platform.asked.is_empty());
}

/// A file on both sides is one text, and the side of its own goes with its tabs.
#[test]
fn the_files_go_from_both_sides() {
    let (place, mut driven) = window("sides");
    driven.run(Command::OpenBeside);
    driven.open(&place, "app/a.txt");
    driven.typed("x");
    assert_eq!(driven.workspace.tabs.side(), Side::Right);
    driven.run(Command::CloseFolder);
    assert_eq!(driven.row(), ["[far.txt]"]);
    assert_eq!(driven.workspace.tabs.side(), Side::Left);
    assert!(!driven.workspace.tabs.has_two());
}

/// The settings belong to no folder, and neither does what is new.
#[test]
fn the_settings_stay() {
    let place = folder("close-folder-settings", FILES);
    place.write(FILE, "wrap = false\n");
    let paths = [place.join("app"), place.join("app/a.txt")];
    let mut windows = started(&place, None, &paths, Language::English);
    let mut driven = windows.pop().expect("a window");
    driven.workspace.follow_readings();
    driven.run(Command::WhatIsNew);
    driven.run(Command::Settings);
    driven.run(Command::CloseFolder);
    assert_eq!(driven.row(), ["What’s New", "[Settings]"]);
    driven.run(Command::PreviousTab);
    driven.run(Command::CloseTab);
    assert_eq!(driven.row(), ["[Settings]"]);
    // As a text they are a file from elsewhere.
    driven.open(&place, FILE);
    open_again(&mut driven, &place);
    driven.run(Command::CloseFolder);
    assert_eq!(driven.row(), ["Settings", "[settings.toml]"]);
}

/// The search of the folder comes back with it, and what the last one still finds is for
/// nobody.
#[test]
fn the_search_goes_and_comes_back_with_the_folder() {
    let (place, mut driven) = window("search");
    driven.run(Command::FindInFolder);
    driven.search("one");
    assert_eq!(driven.status(), "2 matches in 2 files");
    driven.platform.held = Some(Vec::new());
    driven.run(Command::SelectAll);
    driven.search("two");
    driven.run(Command::CloseFolder);
    assert!(driven.workspace.lower.is_none());
    for task in driven.platform.held.take().expect("the tasks") {
        if let Some(event) = task() {
            driven.send(&event);
        }
    }
    assert!(driven.workspace.lower.is_none());
    assert!(!driven.workspace.panel.has_results());
    open_again(&mut driven, &place);
    driven.run(Command::FindInFolder);
    assert_eq!(driven.status(), "1 match in 1 file");
}

#[test]
fn the_lists_and_the_places_know_nothing_of_the_folder_any_more() {
    let (place, mut driven) = window("lists");
    driven.run(Command::QuickOpen);
    assert!(
        driven
            .workspace
            .listed_names()
            .contains(&"a.txt".to_owned())
    );
    driven.key(Key::Escape);
    driven.go_to_file(&place, "app/a.txt");
    driven.go_to_file(&place, "far.txt");
    assert!(driven.workspace.can_run(Command::Back));
    driven.run(Command::CloseFolder);
    assert_eq!(driven.row(), ["[far.txt]"]);
    // Back would open its files again.
    assert!(!driven.run(Command::Back));
    assert_eq!(driven.row(), ["[far.txt]"]);
    // The lists have what they have in any window without a folder.
    let mut other = driven.beside(&place, "far.txt");
    for command in [Command::QuickOpen, Command::RecentFiles] {
        for driven in [&mut driven, &mut other] {
            driven.run(command);
        }
        let names = driven.workspace.listed_names();
        assert_eq!(names, other.workspace.listed_names(), "{command:?}");
        for driven in [&mut driven, &mut other] {
            driven.key(Key::Escape);
        }
    }
}

#[test]
fn the_session_has_the_window_without_the_folder() {
    let (place, mut driven) = window("session");
    let root = place.join("app");
    let record = driven.workspace.record(&driven.platform);
    assert_eq!(record.folder, Some(root));
    driven.run(Command::CloseFolder);
    let record = driven.workspace.record(&driven.platform);
    assert_eq!(record.folder, None);
    let paths: Vec<PathBuf> = record.tabs.iter().map(|tab| tab.path.clone()).collect();
    assert_eq!(paths, [place.join("far.txt")]);
}

/// A box, a name that is being typed and a list of the window can be open over it.
#[test]
fn what_is_open_over_the_folder_closes_with_it() {
    let (_place, mut driven) = window("boxes");
    driven.choose_in_tree("a.txt");
    driven.run(Command::Rename);
    driven.typed("renamed");
    driven.run(Command::CloseFolder);
    assert!(driven.workspace.field.is_none());
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(driven.row(), ["[far.txt]"]);
    assert!(driven.workspace.tree.is_none());
}

/// It is in the menu of the uppermost folder, in that for the file and in the palette, and
/// only where there is a folder.
#[test]
fn the_uppermost_folder_has_it_in_its_menu() {
    let (_place, mut driven) = window("menu");
    let row = row_height(&whole_window());
    let at = |line: f32| (60.0, row * (line + 0.5));
    let root = menu_at(&mut driven, at(0.0));
    assert_eq!(root.last(), Some(&Command::CloseFolder), "{root:?}");
    for line in [1.0, 2.0] {
        let below = menu_at(&mut driven, at(line));
        assert!(below.contains(&Command::Rename), "{below:?}");
        assert!(!below.contains(&Command::CloseFolder), "{below:?}");
    }
    // The palette lists it by its name.
    let listed = |driven: &mut Driven| {
        driven.run(Command::CommandPalette);
        driven.typed("close folder");
        let names = driven.workspace.listed_names();
        driven.key(Key::Escape);
        names.iter().any(|name| name.contains("Close Folder"))
    };
    assert!(listed(&mut driven));
    driven.run(Command::CommandPalette);
    driven.typed("close folder");
    driven.key(Key::Enter);
    assert_eq!(driven.row(), ["[far.txt]"]);
    assert!(!listed(&mut driven));
}
