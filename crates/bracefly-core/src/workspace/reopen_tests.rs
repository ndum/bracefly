//! Tests of Reopen Closed Tab: the tab comes back as it was, with its place and
//! with what was chosen for its file by hand.

use super::driven::{Driven, folder};
use super::session::TabRecord;
use crate::indentation::Level;
use crate::lang::Language;
use crate::testing::Place;
use crate::ui::{Command, Event, Key};
use crate::view::{Choices, TextView};

/// A window with the folder of the test `test`, in which `a.txt` and `b.txt`
/// have two hundred lines, each longer than a row of the window; both are
/// open, `a.txt` with everything chosen otherwise and far down in its text.
fn two_files(test: &str) -> (Place, Driven) {
    let line = "some words in a long line ".repeat(8) + "\n";
    let text = line.repeat(200);
    let place = folder(
        &format!("reopen-{test}"),
        &[("a.txt", &text), ("b.txt", &text)],
    );
    let mut driven = Driven::new(&place);
    driven.open(&place, "b.txt");
    driven.open(&place, "a.txt");
    choose(&driven);
    for _ in 0..3 {
        driven.key(Key::PageDown);
    }
    driven.run(Command::ExtendSelection);
    (place, driven)
}

/// A language, wrapping and an indentation that a text file does not have by
/// itself.
const CHOSEN: Choices = Choices {
    language: Some(Language::Rust),
    wrap: Some(true),
    indentation: Some(Level::Tab(3)),
    as_text: false,
};

/// Chooses them for the active file.
fn choose(driven: &Driven) {
    let mut doc = driven.workspace.tabs[driven.workspace.tabs.active_index()].doc_mut();
    doc.view.choose(CHOSEN);
}

/// What the session would keep of the active tab.
fn active(driven: &Driven) -> TabRecord {
    let record = driven.workspace.tabs[driven.workspace.tabs.active_index()].record();
    record.expect("a file")
}

#[test]
fn a_closed_tab_comes_back_as_it_was() {
    let (_place, mut driven) = two_files("whole");
    let before = active(&driven);
    assert!(before.cursor > 0 && before.anchor.is_some() && before.first_line > 20);
    assert_eq!(before.choices, CHOSEN);
    driven.run(Command::CloseTab);
    assert!(active(&driven).path.ends_with("b.txt"));
    assert!(driven.run(Command::ReopenClosedTab));
    assert_eq!(active(&driven), before);
    // Nothing else was closed, so there is nothing more to open.
    assert!(!driven.run(Command::ReopenClosedTab));
    assert_eq!(driven.workspace.tabs.len(), 2);
}

#[test]
fn a_closed_file_that_opens_in_another_way_keeps_what_was_chosen() {
    let (place, mut driven) = two_files("other-way");
    let before = active(&driven);
    driven.run(Command::CloseTab);
    driven.run(Command::CloseTab);
    assert!(driven.workspace.tabs.is_empty());
    driven.send(&Event::Dropped(vec![place.join("a.txt")]));
    let now = active(&driven);
    assert_eq!((now.cursor, now.anchor, now.first_line), (0, None, 0));
    assert_eq!(now.choices, before.choices);
    // It is open, so the one closed after it is the next to come back.
    assert!(driven.run(Command::ReopenClosedTab));
    assert!(active(&driven).path.ends_with("b.txt"));
    assert_eq!(active(&driven).choices, Choices::default());
    assert!(!driven.run(Command::ReopenClosedTab));
}

#[test]
fn a_file_that_another_window_shows_stays_as_it_is_there() {
    let (place, mut driven) = two_files("windows");
    let before = active(&driven);
    let other = driven.beside(&place, "a.txt");
    driven.run(Command::CloseTab);
    let change = |driven: &Driven, change: fn(&mut TextView)| {
        change(
            &mut driven.workspace.tabs[driven.workspace.tabs.active_index()]
                .doc_mut()
                .view,
        );
    };
    change(&other, |view| view.choose_language(Language::Json));
    assert!(driven.run(Command::ReopenClosedTab));
    let now = active(&driven);
    assert_eq!(now.choices.language, Some(Language::Json));
    assert_eq!(active(&other).choices, now.choices);
    // The place is the tab's own.
    assert_eq!((now.cursor, now.anchor), (before.cursor, before.anchor));
}

#[test]
fn a_tab_that_is_open_keeps_its_place() {
    let (place, mut driven) = two_files("renamed");
    driven.run(Command::CloseTab);
    // The other file takes the name of the closed one, which is gone.
    std::fs::remove_file(place.join("a.txt")).expect("the file goes");
    driven.run(Command::Rename);
    driven.run(Command::SelectAll);
    driven.search("a.txt");
    assert!(place.join("a.txt").is_file());
    let before = active(&driven);
    assert!(before.path.ends_with("a.txt") && before.cursor == 0);
    driven.run(Command::ReopenClosedTab);
    assert_eq!(active(&driven), before);
    assert_eq!(driven.workspace.tabs.len(), 1);
}
