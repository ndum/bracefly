//! Tests of what the editor keeps of a file whose tab closed: the steps of undo
//! and the choices by hand, for the next tab with the file in any window.

use std::rc::Rc;

use crate::reading::{Memory, Reader};
use crate::testing::{Held, Place};
use crate::ui::{App, Command, Event, Key, SaveChoice};
use crate::view::Choices;
use crate::workspace::Workspace;
use crate::workspace::driven::{Driven, assert_files, folder};

/// A window with a folder of its own, in which `a.txt` holds "one"; the file
/// is open and got "two " and "three " typed before it.
fn typed_twice(test: &str) -> (Place, Driven) {
    let place = folder(
        &format!("kept-{test}"),
        &[("a.txt", "one"), ("sub/b.txt", "b")],
    );
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.typed("two three ");
    (place, driven)
}

/// The text of the active tab after each step of undo, or of redo, from
/// here.
fn steps(driven: &mut Driven, step: Command) -> Vec<String> {
    let mut texts = Vec::new();
    while driven.run(step) {
        texts.push(driven.whole_text());
    }
    texts
}

/// Whether the active tab has unsaved changes.
fn is_modified(driven: &Driven) -> bool {
    driven.workspace.active_view().expect("a tab").modified
}

#[test]
fn undo_goes_on_after_a_tab_was_closed() {
    let (place, mut driven) = typed_twice("closed");
    driven.run(Command::CloseTab);
    assert!(driven.workspace.tabs.is_empty());
    assert_files(&place, &[("a.txt", "two three one")]);
    driven.open(&place, "a.txt");
    assert!(!is_modified(&driven));
    assert_eq!(steps(&mut driven, Command::Undo), ["two one", "one"]);
    assert!(is_modified(&driven));
    driven.a_second_passes();
    assert_files(&place, &[("a.txt", "one")]);
    // What was undone can be brought back after the next time, too.
    driven.run(Command::CloseTab);
    driven.run(Command::ReopenClosedTab);
    assert_eq!(
        steps(&mut driven, Command::Redo),
        ["two one", "two three one"]
    );
}

#[test]
fn a_tab_that_closes_before_its_text_is_there_leaves_what_is_kept() {
    let (place, mut driven) = typed_twice("unread");
    let json = crate::lang::Language::Json;
    let doc = Rc::clone(&driven.workspace.tabs[0].doc);
    doc.borrow_mut().view.choose_language(json);
    drop(doc);
    driven.run(Command::CloseTab);
    let closes_early = |driven: &mut Driven, name: &str, choices: Choices| {
        let held = Held::early();
        let reader = Reader::held(Memory::new(|_| None), &held);
        driven.workspace.editor.borrow_mut().reader = reader;
        driven.open_path(place.join(name));
        held.at();
        driven.workspace.tabs[0].doc_mut().view.choose(choices);
        driven.run(Command::CloseTab);
        held.go_on(Ok(()));
        driven.workspace.editor.borrow_mut().reader = Reader::default();
        driven.open(&place, name);
        driven.workspace.active_view().expect("a tab").choices()
    };
    let choices = closes_early(&mut driven, "a.txt", Choices::default());
    assert_eq!(choices.language, Some(json));
    assert_eq!(steps(&mut driven, Command::Undo), ["two one", "one"]);
    driven.run(Command::CloseTab);
    // One of the session can have choices before its text is there.
    let chosen = Choices {
        language: Some(json),
        wrap: Some(true),
        ..Choices::default()
    };
    assert_eq!(closes_early(&mut driven, "a.txt", chosen), chosen);
    let steps = steps(&mut driven, Command::Redo);
    assert_eq!(steps, ["two one", "two three one"]);
    driven.run(Command::CloseTab);
    assert_eq!(closes_early(&mut driven, "sub/b.txt", chosen), chosen);
}

#[test]
fn changes_that_were_discarded_can_be_brought_back() {
    let (place, mut driven) = typed_twice("discarded");
    driven.a_second_passes();
    // Without a disk to write to the question comes.
    driven.platform.disk.set_full(true);
    driven.typed("four ");
    driven.platform.choice = Some(SaveChoice::Discard);
    driven.run(Command::CloseTab);
    assert!(driven.workspace.tabs.is_empty());
    driven.platform.disk.set_full(false);
    driven.open(&place, "a.txt");
    assert_eq!(driven.whole_text(), "two three one");
    assert!(!is_modified(&driven));
    assert_eq!(steps(&mut driven, Command::Redo), ["two three four one"]);
    let all = ["two three one", "two one", "one"];
    assert_eq!(steps(&mut driven, Command::Undo), all);
}

#[test]
fn the_steps_go_when_another_program_changed_the_file_and_the_choices_stay() {
    let (place, mut driven) = typed_twice("changed");
    let chosen = Choices {
        wrap: Some(false),
        ..Choices::default()
    };
    let choose = |driven: &Driven| {
        let tab = &driven.workspace.tabs[driven.workspace.tabs.active_index()];
        tab.doc_mut().view.choose(chosen);
    };
    let choices = |driven: &Driven| driven.workspace.active_view().expect("a tab").choices();
    choose(&driven);
    driven.run(Command::CloseTab);
    place.write("a.txt", "theirs");
    driven.open(&place, "a.txt");
    assert_eq!(steps(&mut driven, Command::Undo), [""; 0]);
    assert_eq!(driven.whole_text(), "theirs");
    assert_eq!(choices(&driven), chosen);
    // They are kept again, now without a step.
    driven.run(Command::CloseTab);
    driven.open(&place, "a.txt");
    assert_eq!(choices(&driven), chosen);
}

#[test]
fn another_window_has_the_steps_of_a_closed_file() {
    let (place, mut driven) = typed_twice("windows");
    let other = Rc::clone(&driven.workspace.editor);
    // While a tab shows the text, all of it is there.
    let beside = driven.beside(&place, "a.txt");
    driven.run(Command::CloseTab);
    assert!(driven.workspace.editor.borrow().kept.is_empty());
    let mut third = driven.beside(&place, "a.txt");
    assert!(third.run(Command::Undo));
    assert!(third.run(Command::Redo));
    // The windows close with their tabs in them.
    for mut window in [beside, third] {
        window.workspace.closed(&mut window.platform);
    }
    assert_eq!(other.borrow().kept.len(), 1);
    let mut last = Driven::of(Workspace::with_editor(other));
    last.open(&place, "a.txt");
    assert_eq!(steps(&mut last, Command::Undo), ["two one", "one"]);
}

#[test]
fn a_closed_file_that_gets_another_name_keeps_its_steps() {
    let (place, mut driven) = typed_twice("renamed");
    driven.open(&place, "sub/b.txt");
    driven.typed("c");
    driven.run(Command::CloseAllTabs);
    assert_eq!(driven.workspace.editor.borrow().kept.len(), 2);
    driven.rename("a.txt", "new");
    driven.rename("sub", "below");
    driven.open(&place, "new.txt");
    assert_eq!(steps(&mut driven, Command::Undo), ["two one", "one"]);
    driven.open(&place, "below/b.txt");
    assert_eq!(steps(&mut driven, Command::Undo), ["b"]);
    // An entry that takes the name of one that is gone has nothing of it.
    driven.run(Command::CloseAllTabs);
    std::fs::remove_file(place.join("new.txt")).expect("removed");
    place.write("other.txt", "one");
    driven.send(&crate::ui::Event::FilesChanged);
    driven.rename("other.txt", "new");
    driven.open(&place, "new.txt");
    assert_eq!(steps(&mut driven, Command::Redo), [""; 0]);
}

#[test]
fn a_new_name_is_for_one_entry_and_in_another_case_it_is_the_same() {
    let files = [("sub/a.txt", "a"), ("sub2/a.txt", "b"), ("sub.txt", "c")];
    let place = folder("kept-beside", &files);
    let mut driven = Driven::new(&place);
    for (name, _) in files {
        driven.open(&place, name);
        driven.typed("x");
    }
    driven.run(Command::CloseAllTabs);
    driven.rename("sub", "new");
    driven.rename("new", "NEW");
    for (name, text) in [("NEW/a.txt", "a"), ("sub2/a.txt", "b"), ("sub.txt", "c")] {
        driven.open(&place, name);
        assert_eq!(steps(&mut driven, Command::Undo), [text], "{name}");
    }
}

#[test]
fn a_file_that_comes_back_from_the_trash_has_its_steps() {
    let (place, mut driven) = typed_twice("trash");
    driven.choose_in_tree("a.txt");
    driven.key(Key::Delete);
    assert!(driven.workspace.tabs.is_empty());
    assert_eq!(driven.platform.trashed, [place.join("a.txt")]);
    driven.send(&Event::FilesChanged);
    place.write("a.txt", "two three one");
    driven.open(&place, "a.txt");
    assert_eq!(steps(&mut driven, Command::Undo), ["two one", "one"]);
}

#[test]
fn a_replacing_in_the_folder_is_undone_from_a_tab_that_was_closed_since() {
    let files = [("a.txt", "one"), ("b.txt", "one")];
    let place = folder("kept-replaced", &files);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.replace_all("one", "1");
    let replaced = [("a.txt", "1"), ("b.txt", "1")];
    driven.a_second_passes();
    assert_files(&place, &replaced);
    driven.workspace.keys = crate::workspace::Keys::Text;
    driven.run(Command::CloseTab);
    driven.open(&place, "a.txt");
    assert!(driven.run(Command::Undo));
    driven.a_second_passes();
    assert_eq!(driven.whole_text(), "one");
    assert_files(&place, &files);
}
