//! Tests of the conventions of a file over a whole window: what its
//! `.editorconfig` files say of its indentation and its encoding from the
//! moment it opens, the list that chooses another indentation, and what the
//! session keeps of it.

use std::rc::Rc;

use super::driven::{Driven, folder, whole_window};
use super::reach::Reach;
use super::{Keys, Workspace};
use crate::encoding::Encoding;
use crate::indentation::Level::{self, Spaces, Tab};
use crate::testing::Place;
use crate::ui::{App, Command, Event, Key, Language};

/// The level of indentation of the active file.
fn level(driven: &Driven) -> Level {
    let view = driven.workspace.active_view().expect("a tab");
    view.indentation().level()
}

/// A window with `files` in its folder; the first one is open.
fn opened(test: &str, files: &[(&str, &str)]) -> (Place, Driven) {
    let place = folder(&format!("conventions-{test}"), files);
    let mut driven = Driven::new(&place);
    driven.open(&place, files[0].0);
    (place, driven)
}

#[test]
fn a_file_is_indented_as_its_conventions_say_from_the_moment_it_opens() {
    let config = "root = true\n[*.rs]\nindent_style = tab\n[*.py]\nindent_size = 3\n";
    let (place, mut driven) = opened(
        "open",
        &[
            ("a.rs", "fn f() {}"),
            ("sub/b.py", "x\n"),
            (".editorconfig", config),
        ],
    );
    driven.key(Key::Tab);
    assert_eq!(driven.whole_text(), "\tfn f() {}");
    driven.open(&place, "sub/b.py");
    driven.key(Key::Tab);
    assert_eq!(driven.whole_text(), "   x\n");
    // A file that does not exist yet, named from outside.
    let paths = vec![place.join("new.rs")];
    let event = Event::OpenPaths {
        paths,
        wait: None,
        routed: false,
    };
    driven.send(&event);
    assert_eq!(level(&driven), Tab(4));
    // At the start and from the session it is the same.
    driven
        .workspace
        .open_at_start(&place.join("sub").join("c.py"));
    assert_eq!(level(&driven), Spaces(3));
    let record = driven.workspace.record(&driven.platform);
    let restored = Workspace::restore(&Workspace::new().editor, &record, &Reach::default());
    let levels: Vec<Level> = restored
        .tabs
        .iter()
        .map(|tab| tab.doc().view.indentation().level())
        .collect();
    // Those that do not exist are no tabs of the next start.
    assert_eq!(levels, [Tab(4), Spaces(3)]);
}

#[test]
fn a_change_of_the_conventions_counts_at_once() {
    let place = folder(
        "conventions-change",
        &[("a.md", "\ta\n"), ("b.md", "\tb\n")],
    );
    // Without a folder, whose tree would be drawn anew every time.
    let mut driven = Driven::default();
    driven.open(&place, "a.md");
    driven.open(&place, "b.md");
    driven.workspace.activate(0);
    assert!(!driven.send(&Event::FilesChanged));
    assert_eq!(level(&driven), Tab(4));
    // The tab at the start of the line gets wider, and the window says that
    // it changed.
    place.write(".editorconfig", "[*]\ntab_width = 8\nindent_style = tab\n");
    assert!(driven.send(&Event::FilesChanged));
    assert_eq!(level(&driven), Tab(8));
    // The tab behind follows, too.
    driven.workspace.activate(1);
    assert_eq!(level(&driven), Tab(8));
    // Nothing changed for this file, nor for the window.
    place.write(
        ".editorconfig",
        "[*]\ntab_width = 8\nindent_style = tab\n[*.x]\n",
    );
    assert!(!driven.send(&Event::FilesChanged));
    // Without the file the lines say it again.
    std::fs::remove_file(place.join(".editorconfig")).expect("removed");
    driven.send(&Event::FilesChanged);
    assert_eq!(level(&driven), Tab(4));
}

#[test]
fn what_is_said_of_a_file_already_changes_nothing_again() {
    let (place, mut driven) = opened("again", &[("a.rs", "a\n  b\n"), ("b.rs", "b\n")]);
    assert_eq!(level(&driven), Spaces(2));
    // The lines are looked at when the file opens, and not at every change
    // in the folder.
    driven.platform.clipboard = Some("a\n   b\n".to_owned());
    driven.run(Command::SelectAll);
    driven.run(Command::Paste);
    assert_eq!(driven.whole_text(), "a\n   b\n");
    place.write("b.rs", "c\n");
    driven.send(&Event::FilesChanged);
    assert_eq!(level(&driven), Spaces(2));
}

#[test]
fn the_cursor_stays_in_sight_when_the_conventions_change() {
    let line = "\t".repeat(20) + "x";
    let (place, mut driven) = opened("in-sight", &[("a.rs", &line)]);
    driven.key(Key::End);
    let across = |driven: &Driven| {
        let view = driven.workspace.active_view().expect("a tab");
        view.scrolled().places().1
    };
    driven.workspace.frame(&whole_window());
    assert!(across(&driven).abs() < f64::EPSILON);
    place.write(".editorconfig", "[*]\ntab_width = 8\n");
    driven.send(&Event::FilesChanged);
    assert_eq!(level(&driven), Tab(8));
    assert!(across(&driven) > 0.0);
}

#[test]
fn another_name_brings_the_conventions_of_its_place() {
    let config = "[*.rs]\nindent_size = 2\nindent_style = space\n[x/**]\nindent_style = tab\n";
    let (place, mut driven) = opened(
        "rename",
        &[
            ("a.txt", "a\n"),
            ("y/b.txt", "b\n"),
            (".editorconfig", config),
        ],
    );
    assert_eq!(level(&driven), Spaces(4));
    let rename = |driven: &mut Driven, from: &str, to: &str| {
        driven.choose_in_tree(from);
        driven.run(Command::Rename);
        driven.run(Command::SelectAll);
        driven.search(to);
        assert_eq!(driven.errors(), [""; 0]);
    };
    rename(&mut driven, "a.txt", "a.rs");
    assert_eq!(level(&driven), Spaces(2));
    // So does another name of its folder.
    driven.open(&place, "y/b.txt");
    assert_eq!(level(&driven), Spaces(4));
    rename(&mut driven, "y", "x");
    assert_eq!(level(&driven), Tab(4));
    // And so does Save As.
    driven.workspace.keys = Keys::Text;
    driven.platform.save_as = Some(place.join("c.rs"));
    driven.run(Command::SaveAs);
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(level(&driven), Spaces(2));
}

#[test]
fn latin1_is_the_encoding_of_files_that_are_no_unicode() {
    // 0x93 is a quotation mark in Windows-1252 and a control character in
    // ISO-8859-1.
    let place = folder(
        "conventions-latin1",
        &[(".editorconfig", "[*.txt]\ncharset = latin1\n")],
    );
    place.write("a.txt", b"Gr\xF6sse \x93\n");
    place.write("b.md", b"Gr\xF6sse \x93\n");
    place.write("c.txt", "Gr\u{F6}sse \u{201C}\n");
    let mut driven = Driven::new(&place);
    let read = |driven: &mut Driven, name: &str| {
        driven.open(&place, name);
        let encoding = driven.workspace.active_view().map(|view| view.encoding);
        (encoding.expect("a tab"), driven.whole_text())
    };
    let (latin, windows) = ("Gr\u{F6}sse \u{93}\n", "Gr\u{F6}sse \u{201C}\n");
    assert_eq!(
        read(&mut driven, "b.md"),
        (Encoding::Windows1252, windows.to_owned())
    );
    // A file in UTF-8 stays one, whatever its conventions say.
    assert_eq!(
        read(&mut driven, "c.txt"),
        (Encoding::Utf8, windows.to_owned())
    );
    assert_eq!(
        read(&mut driven, "a.txt"),
        (Encoding::Iso8859_1, latin.to_owned())
    );
    // It is written as it was read, and read again the same way.
    driven.typed("x");
    driven.a_second_passes();
    let bytes = || std::fs::read(place.join("a.txt")).expect("a file");
    assert_eq!(bytes(), b"xGr\xF6sse \x93\n");
    place.write("a.txt", b"\xF6 \x93\n");
    assert!(driven.send(&Event::FilesChanged));
    assert_eq!(driven.whole_text(), "\u{F6} \u{93}\n");
    let encoding = driven.workspace.active_view().map(|view| view.encoding);
    assert_eq!(encoding, Some(Encoding::Iso8859_1));
    // The search in the folder reads it alike.
    place.write("a.txt", b"Gr\xF6sse \x93\n");
    driven.run(Command::FindInFolder);
    driven.search("\u{201C}");
    let found = "1: Gr\u{F6}sse \u{201C}";
    assert_eq!(driven.rows(), ["b.md", found, "c.txt", found]);
}

#[test]
fn the_list_chooses_another_indentation_and_shows_the_own_one() {
    let (_place, mut driven) = opened("list", &[("a.rs", "a\n  b\n")]);
    driven.run(Command::ChangeIndentation);
    let rows = driven.box_rows();
    assert_eq!(rows[0], "Change Indentation");
    assert_eq!(rows[1..4], ["1 space", "2 spaces current", "3 spaces"]);
    assert_eq!(driven.names().len(), 16);
    assert_eq!(driven.names()[15], "Tabs, width 8");
    assert_eq!(driven.entry(), "2 spaces");
    // The words of the name find it; the text stays as it is, and the next
    // Tab gives one.
    driven.search("tab 8");
    assert!(driven.is_closed());
    assert_eq!(driven.whole_text(), "a\n  b\n");
    assert!(!driven.workspace.active_view().expect("a tab").modified);
    driven.key(Key::Tab);
    assert_eq!(driven.whole_text(), "\ta\n  b\n");
    // The list opens at what is chosen and says what the file has of itself.
    driven.platform.language = Language::SwissGerman;
    driven.run(Command::ChangeIndentation);
    assert_eq!(driven.entry(), "Tabulatoren, Breite 8");
    let first = driven.workspace.chooser_first().expect("an open box");
    assert!(first > 0);
    driven.typed("2");
    assert_eq!(
        driven.box_rows(),
        ["2", "2 Leerzeichen Standard", "Tabulatoren, Breite 2"]
    );
    driven.key(Key::Enter);
    assert_eq!(level(&driven), Spaces(2));
    let chosen = driven
        .workspace
        .active_view()
        .map(|view| view.chosen_level());
    assert_eq!(chosen, Some(None));
    // The same command closes the box, and so does Escape.
    for closes in [Command::ChangeIndentation, Command::Save] {
        driven.run(Command::ChangeIndentation);
        driven.run(closes);
        assert!(driven.is_closed());
    }
}

#[test]
fn the_list_has_what_the_file_can_have() {
    let config = "[a.rs]\nindent_size = 12\nindent_style = space\n";
    let (place, mut driven) = opened(
        "list-own",
        &[("a.rs", ""), ("b.yaml", ""), (".editorconfig", config)],
    );
    driven.run(Command::ChangeIndentation);
    assert_eq!(driven.names().len(), 17);
    assert_eq!(driven.entry(), "12 spaces");
    driven.key(Key::Escape);
    driven.open(&place, "b.yaml");
    driven.run(Command::ChangeIndentation);
    assert_eq!(driven.entry(), "2 spaces");
    assert_eq!(driven.names().len(), 8);
    driven.key(Key::Escape);
    // A new text without a file can have one, too; without a tab there is
    // no list.
    let mut empty = Driven::default();
    empty.run(Command::ChangeIndentation);
    assert!(empty.is_closed());
    empty.run(Command::NewFile);
    empty.run(Command::ChangeIndentation);
    empty.search("3 spaces");
    empty.key(Key::Tab);
    assert_eq!(empty.whole_text(), "   ");
}

#[test]
fn a_chosen_indentation_stays_with_the_file_in_the_session() {
    let (place, mut driven) = opened("session", &[("a.rs", "a\n"), ("b.rs", "b\n")]);
    driven.open(&place, "b.rs");
    driven.run(Command::ChangeIndentation);
    driven.search("width 8");
    // Another setting for the file does not take it away.
    place.write(
        ".editorconfig",
        "[*]\nindent_size = 2\nindent_style = space\n",
    );
    driven.send(&Event::FilesChanged);
    assert_eq!(level(&driven), Tab(8));
    let record = driven.workspace.record(&driven.platform);
    let tabs = record.tabs.iter();
    let kept: Vec<Option<Level>> = tabs.map(|tab| tab.choices.indentation).collect();
    assert_eq!(kept, [None, Some(Tab(8))]);
    let again = Driven::of(Workspace::restore(
        &Workspace::new().editor,
        &record,
        &Reach::default(),
    ));
    assert_eq!(level(&again), Tab(8));
    assert_eq!(again.workspace.record(&again.platform).tabs, record.tabs);
}

#[test]
fn a_chosen_indentation_reaches_the_other_windows_of_the_file() {
    let (place, mut first) = opened("windows", &[("a.rs", "\ta\n")]);
    first.send(&Event::Tick);
    let editor = Rc::clone(&first.workspace.editor);
    let mut second = Driven::of(Workspace::with_editor(editor));
    second.open(&place, "a.rs");
    first.platform.posted.clear();
    first.run(Command::ChangeIndentation);
    first.search("width 2");
    // The other window draws the tab anew.
    let told = [(second.workspace.id, Event::TextsChanged)];
    assert_eq!(first.platform.posted, told);
    assert!(second.send(&Event::TextsChanged));
    assert_eq!(level(&second), Tab(2));
}
