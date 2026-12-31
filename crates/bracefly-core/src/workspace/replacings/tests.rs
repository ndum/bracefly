//! Tests of replacing in folders as one step, through the panel and the tabs of
//! one or two windows: what changes where, taking it back and bringing it back,
//! files that changed since, and files opened or renamed in between. What
//! happens while files are still being written is in the tests beside these.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::messages::{NAMED, ask_for_tab, left_out, refused};
use super::*;
use crate::system_error::SystemError;
use crate::testing::{Place, Random, TestPlatform, has_usual_numbers};
use crate::ui::{Command, Event, Key, Language};
use crate::workspace::driven::{Driven, assert_files, close_at_once, folder};
use crate::workspace::searches::Kind;
use crate::workspace::{Keys, Workspace};

/// The files of most tests: one with Windows line endings and a byte order
/// mark, and one in a folder.
pub(super) const FILES: [(&str, &str); 4] = [
    ("a.txt", "one\nand one\n"),
    ("b.txt", "\u{FEFF}one\r\nmore\r\n"),
    ("other.txt", "two\n"),
    ("sub/c.txt", "no\none, one"),
];

/// They with `one` replaced by `1`.
pub(super) const REPLACED: [(&str, &str); 4] = [
    ("a.txt", "1\nand 1\n"),
    ("b.txt", "\u{FEFF}1\r\nmore\r\n"),
    ("other.txt", "two\n"),
    ("sub/c.txt", "no\n1, 1"),
];

impl Driven {
    /// The text of the active tab, and whether it differs from its file.
    pub(super) fn text(&self) -> (String, bool) {
        let view = self.workspace.active_view().expect("a tab");
        (view.text.to_string(), view.modified)
    }

    /// The first line that the active tab shows.
    fn first_line(&self) -> usize {
        let view = self.workspace.active_view().expect("a tab");
        view.first_line()
    }

    /// The questions asked since the last call.
    pub(super) fn questions(&mut self) -> Vec<String> {
        let questions = std::mem::take(&mut self.platform.questions);
        questions.into_iter().map(|(text, _)| text).collect()
    }

    /// The number of files of each record, and whether it was taken back; no
    /// files while they are being written.
    pub(super) fn records(&self) -> Vec<(usize, bool)> {
        let editor = self.workspace.editor.borrow();
        let records = editor.replacings.records.iter();
        records
            .map(|record| (record.files.len(), record.undone > 0))
            .collect()
    }
}

/// Hands on the events that the windows sent to each other, until there are
/// none.
pub(super) fn deliver(windows: &mut [&mut Driven]) {
    loop {
        let posted: Vec<(u64, Event)> = windows
            .iter_mut()
            .flat_map(|driven| std::mem::take(&mut driven.platform.posted))
            .collect();
        if posted.is_empty() {
            return;
        }
        for (id, event) in posted {
            let mut windows = windows.iter_mut();
            let window = windows.find(|driven| driven.workspace.id == id);
            window.expect("a window").send(&event);
        }
    }
}

/// Lets what the windows hold back run, and hands on what it tells them. From
/// then on they hold back nothing.
pub(super) fn release(windows: &mut [&mut Driven]) {
    for driven in &mut *windows {
        let tasks = driven.platform.held.take().into_iter().flatten();
        let events: Vec<Event> = tasks.filter_map(|task| task()).collect();
        for event in events {
            driven.send(&event);
        }
    }
    deliver(windows);
}

/// Two windows of one editor on the folder of `place`.
pub(super) fn two_windows(place: &Place) -> (Driven, Driven) {
    let first = Driven::new(place);
    let mut second = Driven::of(Workspace::with_editor(Rc::clone(&first.workspace.editor)));
    second.workspace.open_folder(&place.0);
    second.workspace.keys = Keys::Text;
    (first, second)
}

#[test]
fn replace_all_changes_tabs_and_files_and_undo_and_redo_go_through_all() {
    let place = folder("all", &FILES);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.replace_all("one", "1");
    assert_eq!(
        driven.questions(),
        ["Replace 5 matches of \u{201C}one\u{201D} in 3 files with \u{201C}1\u{201D}?"]
    );
    // The tab changed in place, to be saved as after typing.
    assert_eq!(driven.text(), ("1\nand 1\n".to_owned(), true));
    assert_files(&place, &[FILES[0]]);
    assert_files(&place, &REPLACED[1..]);
    assert_eq!(driven.status(), "5 matches replaced in 3 files.");
    assert_eq!(driven.records(), [(3, false)]);
    // Undo in the panel, after its own question.
    assert!(driven.run(Command::Undo));
    assert_eq!(
        driven.questions(),
        ["Undo replacing \u{201C}one\u{201D} with \u{201C}1\u{201D} in 3 files?"]
    );
    assert_eq!(driven.text(), ("one\nand one\n".to_owned(), false));
    assert_files(&place, &FILES);
    assert_eq!(
        driven.status(),
        "Replacement undone in 3 files. 5 matches in 3 files"
    );
    assert_eq!(driven.records(), [(3, true)]);
    assert!(driven.run(Command::Redo));
    assert_eq!(
        driven.questions(),
        ["Replace \u{201C}one\u{201D} with \u{201C}1\u{201D} in 3 files again?"]
    );
    assert_eq!(driven.text(), ("1\nand 1\n".to_owned(), true));
    assert_files(&place, &REPLACED[1..]);
    assert_eq!(driven.status(), "Replaced again in 3 files.");
    driven.go_to("a.txt");
    driven.run(Command::Save);
    assert_files(&place, &REPLACED);
    assert_eq!(driven.errors(), [""; 0]);
}

#[test]
fn undo_in_a_tab_means_the_replacing_when_that_was_the_last_step() {
    let place = folder("tab", &FILES);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.typed("0");
    driven.replace_all("one", "1");
    driven.questions();
    // The tree has no steps.
    driven.choose_in_tree("a.txt");
    assert!(!driven.run(Command::Undo));
    assert!(driven.questions().is_empty());
    driven.go_to("a.txt");
    driven.typed("!");
    // What was typed after the replacing goes first, without a question.
    driven.run(Command::Undo);
    assert_eq!(driven.text().0, "01\nand 1\n");
    assert!(driven.questions().is_empty());
    driven.run(Command::Undo);
    assert_eq!(driven.questions().len(), 1);
    assert_eq!(driven.text().0, "0one\nand one\n");
    assert_files(&place, &FILES[1..]);
    // Then what was typed before it.
    driven.run(Command::Undo);
    assert_eq!(driven.text().0, FILES[0].1);
    assert!(driven.questions().is_empty());
    // Redo goes the same way back.
    driven.run(Command::Redo);
    assert_eq!(driven.text().0, "0one\nand one\n");
    assert!(driven.questions().is_empty());
    driven.run(Command::Redo);
    assert_eq!(driven.questions().len(), 1);
    assert_eq!(driven.text().0, "01\nand 1\n");
    assert_files(&place, &REPLACED[1..]);
    driven.run(Command::Redo);
    assert_eq!(driven.text().0, "0!1\nand 1\n");
    // A question that is cancelled changes nothing.
    driven.run(Command::Undo);
    driven.platform.cancels = true;
    assert!(driven.run(Command::Undo));
    assert_eq!(driven.text().0, "01\nand 1\n");
    assert_files(&place, &REPLACED[1..]);
    assert_eq!(driven.records(), [(3, false)]);
}

#[test]
fn a_changed_tab_is_saved_a_second_later() {
    let place = folder("due", &FILES);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.replace_all("one", "1");
    assert_files(&place, &[FILES[0]]);
    driven.a_second_passes();
    assert_files(&place, &REPLACED);
    driven.run(Command::Undo);
    assert_files(&place, &[REPLACED[0]]);
    driven.a_second_passes();
    assert_files(&place, &FILES);
}

#[test]
fn undo_in_a_tab_shows_the_place() {
    let text = format!("{}one\n", "line\n".repeat(200));
    let place = folder("shows", &[("a.txt", &text), FILES[1]]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.select("one");
    driven.replace_all("one", "1");
    driven.go_to("a.txt");
    for command in [Command::Undo, Command::Redo] {
        driven.run(Command::ScrollToStart);
        assert_eq!(driven.first_line(), 0);
        driven.run(command);
        assert!(driven.first_line() > 100);
    }
}

#[test]
fn a_text_saved_under_another_name_has_its_own_steps() {
    // Also under the name of another file that the replacing changed.
    for name in ["new.txt", "b.txt"] {
        let place = folder("own-steps", &FILES);
        let mut driven = Driven::new(&place);
        driven.open(&place, "a.txt");
        driven.replace_all("one", "1");
        driven.questions();
        driven.go_to("a.txt");
        driven.platform.save_as = Some(place.join(name));
        assert!(driven.run(Command::SaveAs));
        assert_files(&place, &[FILES[0], (name, REPLACED[0].1)]);
        assert!(driven.run(Command::Undo));
        assert!(driven.questions().is_empty());
        assert_eq!(driven.errors(), [""; 0]);
        assert_eq!(driven.text().0, FILES[0].1);
        assert_files(&place, &REPLACED[2..]);
    }
}

#[test]
fn a_cancelled_question_replaces_nothing() {
    let place = folder("cancel", &FILES);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.platform.cancels = true;
    driven.find_to_replace("one", "1");
    assert!(!driven.run(Command::ReplaceAll));
    let (_, button) = driven.platform.questions.remove(0);
    assert_eq!(button, "Replace");
    assert_files(&place, &FILES);
    assert!(!driven.text().1);
    assert!(driven.records().is_empty());
}

#[test]
fn a_replacing_that_changes_no_text_is_no_step() {
    let place = folder("no-step", &FILES);
    let mut driven = Driven::new(&place);
    driven.replace_all("one", "1");
    driven.run(Command::Undo);
    driven.replace_all("one", "one");
    assert_eq!(driven.questions().len(), 3);
    assert_files(&place, &FILES);
    // What was taken back before it can still be brought back.
    assert_eq!(driven.records(), [(3, true)]);
    driven.find_to_replace("one", "1");
    assert!(driven.run(Command::Redo));
    assert_files(&place, &REPLACED);
}

#[test]
fn a_file_that_changed_since_refuses_the_undo_with_its_name() {
    let place = folder("refused", &FILES);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.replace_all("one", "1");
    driven.questions();
    place.write("b.txt", "somebody else\n");
    std::fs::remove_file(place.join("sub/c.txt")).expect("removed");
    driven.run(Command::Undo);
    let message = "The replacement cannot be undone because of these files:\n\
                   \n\
                   sub/c.txt: no longer exists\n\
                   b.txt: changed since the search";
    assert_eq!(driven.errors(), [message]);
    assert!(driven.questions().is_empty());
    assert_eq!(driven.text().0, REPLACED[0].1);
    assert_files(&place, &[("b.txt", "somebody else\n")]);
    // In a tab it does not step behind the replacing by itself either.
    driven.go_to("a.txt");
    driven.platform.cancels = true;
    assert!(driven.run(Command::Undo));
    let question = format!("Undo it in this tab only?\n\n{message}");
    assert_eq!(driven.questions(), [question]);
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(driven.text().0, REPLACED[0].1);
    assert_eq!(driven.records(), [(3, false)]);
    driven.platform.cancels = false;
    // With the files as they were it goes.
    place.write("b.txt", REPLACED[1].1);
    place.write("sub/c.txt", REPLACED[3].1);
    driven.run(Command::Undo);
    assert_eq!(driven.text(), (FILES[0].1.to_owned(), false));
    assert_files(&place, &FILES);
}

/// Undo or Redo of a replacing that another file refuses goes in the tab
/// alone, when the user says so.
#[test]
fn a_refused_step_goes_in_its_tab_only() {
    let place = folder("alone", &FILES);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.typed("0");
    driven.replace_all("one", "1");
    place.write("b.txt", "somebody else\n");
    driven.questions();
    driven.go_to("a.txt");
    assert!(driven.run(Command::Undo));
    let (question, button) = driven.platform.questions.remove(0);
    assert_eq!(
        question,
        "Undo it in this tab only?\n\
         \n\
         The replacement cannot be undone because of this file:\n\
         \n\
         b.txt: changed since the search"
    );
    assert_eq!(button, "Undo in This Tab Only");
    assert_eq!(driven.text().0, "0one\nand one\n");
    assert!(
        driven
            .status()
            .starts_with("Replacement undone in 1 file. ")
    );
    assert_files(&place, &[("b.txt", "somebody else\n"), REPLACED[3]]);
    // The replacing is one of the other files now, and the steps of the tab
    // are its own, there and back and further.
    assert_eq!(driven.records(), [(2, false)]);
    for (command, text) in [
        (Command::Redo, "01\nand 1\n"),
        (Command::Undo, "0one\nand one\n"),
        (Command::Undo, "one\nand one\n"),
        (Command::Redo, "0one\nand one\n"),
        (Command::Redo, "01\nand 1\n"),
    ] {
        assert!(driven.run(command));
        assert_eq!(driven.text().0, text);
    }
    driven.a_second_passes();
    assert_files(&place, &[("a.txt", "01\nand 1\n"), REPLACED[3]]);
    // The others go back and forth together, without the one that left.
    place.write("b.txt", REPLACED[1].1);
    driven.run(Command::ReplaceInFolder);
    for (command, files, undone) in [
        (Command::Undo, &FILES[1..], true),
        (Command::Redo, &REPLACED[1..], false),
    ] {
        assert!(driven.questions().is_empty() && driven.run(command));
        assert_eq!(driven.questions().len(), 1);
        assert_files(&place, files);
        assert_files(&place, &[("a.txt", "01\nand 1\n")]);
        assert_eq!(driven.records(), [(2, undone)]);
    }
    // One of two leaves the other alone, which then goes without a question.
    driven.open(&place, "sub/c.txt");
    place.write("b.txt", "somebody else\n");
    driven.run(Command::Undo);
    assert_eq!(driven.questions().len(), 1);
    assert_eq!(driven.text(), (FILES[3].1.to_owned(), true));
    assert_eq!(driven.records(), [(1, false)]);
    place.write("b.txt", REPLACED[1].1);
    driven.open(&place, "b.txt");
    driven.run(Command::Undo);
    assert_eq!(driven.text(), ("one\r\nmore\r\n".to_owned(), true));
    assert!(driven.questions().is_empty());
    assert_eq!(driven.records(), [(1, true)]);
    assert_eq!(driven.errors(), [""; 0]);
}

#[test]
fn a_refused_redo_goes_in_its_tab_only() {
    // Also in a tab that knows no step of it, because its file was opened
    // later.
    for is_open in [true, false] {
        let place = folder("redo-alone", &FILES);
        let mut driven = Driven::new(&place);
        if is_open {
            driven.open(&place, "a.txt");
        }
        driven.replace_all("one", "1");
        driven.run(Command::Undo);
        driven.a_second_passes();
        assert_files(&place, &FILES);
        std::fs::remove_file(place.join("b.txt")).expect("removed");
        driven.open(&place, "a.txt");
        driven.questions();
        assert!(driven.run(Command::Redo));
        let (question, button) = driven.platform.questions.remove(0);
        let (headline, more) = crate::ui::headline(&question);
        assert_eq!(headline, "Redo it in this tab only?");
        assert!(more.starts_with("The replacement cannot be repeated because of this file:\n"));
        assert_eq!(button, "Redo in This Tab Only");
        assert_eq!(driven.text(), (REPLACED[0].1.to_owned(), true));
        assert_files(&place, &FILES[2..]);
        assert_eq!(driven.records(), [(2, true)]);
        for (command, text) in [(Command::Undo, FILES[0].1), (Command::Redo, REPLACED[0].1)] {
            driven.run(command);
            assert_eq!(driven.text().0, text, "{is_open}");
        }
        assert!(driven.questions().is_empty());
        assert_eq!(driven.errors(), [""; 0]);
    }
}

#[test]
fn a_file_opened_after_the_replacing_leaves_it_alone_too() {
    // Its name has capitals, which the keys of paths may not have.
    let files = [("A.txt", FILES[0].1), FILES[1], FILES[3]];
    let place = folder("later-alone", &files);
    let mut driven = Driven::new(&place);
    driven.replace_all("one", "1");
    place.write("b.txt", "somebody else\n");
    driven.open(&place, "A.txt");
    driven.questions();
    assert!(driven.run(Command::Undo));
    assert_eq!(driven.questions().len(), 1);
    assert_eq!(driven.text(), (FILES[0].1.to_owned(), true));
    // It is no step that Undo could go behind again.
    assert!(!driven.run(Command::Undo));
    driven.run(Command::Redo);
    assert_eq!(driven.text(), (REPLACED[0].1.to_owned(), false));
    driven.run(Command::Undo);
    assert_eq!(driven.text().0, FILES[0].1);
    assert!(driven.questions().is_empty());
    assert_eq!(driven.records(), [(2, false)]);
}

/// Where the file of the tab stands in the way, itself or with others, or
/// where the panel asks, there is nothing to offer.
#[test]
fn a_tab_that_refuses_the_step_itself_is_not_offered_it() {
    let place = folder("not-alone", &FILES);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.replace_all("one", "1");
    driven.a_second_passes();
    driven.questions();
    // From the panel.
    place.write("b.txt", "somebody else\n");
    assert!(driven.run(Command::Undo));
    // From the tab, whose file another program wrote too.
    place.write("a.txt", "somebody else\n");
    driven.go_to("a.txt");
    assert!(driven.run(Command::Undo));
    let head = "The replacement cannot be undone because of";
    assert_eq!(
        driven.errors(),
        [
            format!(
                "{head} this file:\n\
                 \n\
                 b.txt: changed since the search"
            ),
            format!(
                "{head} these files:\n\
                 \n\
                 a.txt: changed since the search\n\
                 b.txt: changed since the search"
            ),
        ]
    );
    assert!(driven.questions().is_empty());
    assert_eq!(driven.records(), [(3, false)]);
}

/// While the question for the tab is open, its file can change too.
#[test]
fn a_tab_that_changes_while_it_is_asked_about_stays() {
    let place = folder("alone-question", &FILES);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.replace_all("one", "1");
    driven.a_second_passes();
    place.write("b.txt", "somebody else\n");
    driven.go_to("a.txt");
    let path = place.join("a.txt");
    driven.platform.meanwhile = Some(Box::new(move || {
        std::fs::write(path, "somebody else\n").expect("written");
    }));
    assert!(driven.run(Command::Undo));
    let message = "The replacement cannot be undone because of this file:\n\
                   \n\
                   a.txt: changed since the search";
    assert_eq!(driven.errors(), [message]);
    assert_eq!(driven.text(), ("somebody else\n".to_owned(), false));
    assert_eq!(driven.records(), [(3, false)]);
}

#[test]
fn tabs_and_files_that_refuse_the_undo_are_named_in_the_order_of_the_list() {
    let place = folder("order", &FILES);
    let mut driven = Driven::new(&place);
    driven.replace_all("one", "1");
    driven.open(&place, "b.txt");
    driven.typed("!");
    std::fs::remove_file(place.join("sub/c.txt")).expect("removed");
    driven.run(Command::ReplaceInFolder);
    assert!(driven.run(Command::Undo));
    let message = "The replacement cannot be undone because of these files:\n\
                   \n\
                   sub/c.txt: no longer exists\n\
                   b.txt: changed since the search";
    assert_eq!(driven.errors(), [message]);
}

#[test]
fn files_opened_after_the_replacing_take_it_back_and_bring_it_back() {
    let place = folder("later", &FILES);
    let mut driven = Driven::new(&place);
    driven.replace_all("one", "1");
    driven.questions();
    assert_files(&place, &REPLACED);
    driven.open(&place, "a.txt");
    driven.open(&place, "sub/c.txt");
    assert!(driven.run(Command::Undo));
    assert_eq!(driven.questions().len(), 1);
    assert_eq!(driven.text(), (FILES[3].1.to_owned(), true));
    assert_files(&place, &FILES[1..3]);
    // The tabs are modified now and are saved; then Redo.
    driven.go_to("a.txt");
    assert_eq!(driven.text(), (FILES[0].1.to_owned(), true));
    // Taking it back is no step that Undo could go behind again.
    assert!(!driven.run(Command::Undo));
    assert_eq!(driven.text().0, FILES[0].1);
    driven.run(Command::Save);
    assert_files(&place, &FILES);
    assert!(driven.run(Command::Redo));
    assert_eq!(driven.questions().len(), 1);
    assert_eq!(driven.text().0, REPLACED[0].1);
    driven.go_to("c.txt");
    assert_eq!(driven.text().0, REPLACED[3].1);
    // Undo again, now from the step that the tab knows.
    driven.run(Command::Undo);
    assert_eq!(driven.text().0, FILES[3].1);
    assert_files(&place, &FILES[1..3]);
    // A file that was opened after the undo brings the replacing back too.
    driven.open(&place, "b.txt");
    assert!(driven.run(Command::Redo));
    assert_eq!(driven.text().0, "1\r\nmore\r\n");
    driven.run(Command::Save);
    assert_files(&place, &[REPLACED[1]]);
    // A file that the replacing did not touch has its own history only.
    driven.open(&place, "other.txt");
    assert!(!driven.run(Command::Undo));
    assert_eq!(driven.records(), [(3, false)]);
}

#[test]
fn a_file_opened_with_another_text_has_no_step() {
    let place = folder("another-text", &FILES);
    let mut driven = Driven::new(&place);
    driven.replace_all("one", "1");
    place.write("a.txt", "somebody else\n");
    driven.open(&place, "a.txt");
    assert!(!driven.run(Command::Undo));
    assert_eq!(driven.errors(), [""; 0]);
    assert_files(&place, &REPLACED[1..]);
}

#[test]
fn a_replacing_in_one_file_asks_nothing() {
    let place = folder("single", &[FILES[0], FILES[2]]);
    let mut driven = Driven::new(&place);
    driven.replace_all("one", "");
    assert_files(&place, &[("a.txt", "\nand \n"), FILES[2]]);
    assert_eq!(driven.status(), "2 matches replaced in 1 file.");
    driven.run(Command::Undo);
    assert_files(&place, &[FILES[0]]);
    driven.run(Command::Redo);
    assert_files(&place, &[("a.txt", "\nand \n")]);
    assert!(driven.questions().is_empty());
    assert_eq!(driven.records(), [(1, false)]);
}

#[test]
fn undo_in_the_panel_belongs_to_the_fields_once_their_texts_differ() {
    let place = folder("fields", &FILES);
    let mut driven = Driven::new(&place);
    driven.replace_all("one", "1");
    // Typed on: Undo takes that back first, then the replacing, also when
    // the fields have the same texts again.
    driven.typed("2");
    driven.run(Command::Undo);
    assert_files(&place, &REPLACED);
    assert_eq!(driven.workspace.panel_text(Kind::Replacement), "1");
    driven.typed("2");
    driven.key(Key::Backspace);
    for text in ["12", "1"] {
        driven.run(Command::Undo);
        assert_files(&place, &REPLACED);
        assert_eq!(driven.workspace.panel_text(Kind::Replacement), text);
    }
    driven.run(Command::Undo);
    assert_files(&place, &FILES);
    // The next one is the field's again, and Redo goes the same way back.
    driven.run(Command::Undo);
    assert_eq!(driven.workspace.panel_text(Kind::Replacement), "");
    assert_files(&place, &FILES);
    driven.run(Command::Redo);
    assert_eq!(driven.workspace.panel_text(Kind::Replacement), "1");
    assert_files(&place, &FILES);
    driven.run(Command::Redo);
    assert_files(&place, &REPLACED);
    // Without the row of Replace the fields have only their own undo.
    driven.run(Command::FindInFolder);
    driven.run(Command::Undo);
    assert_files(&place, &REPLACED);
    assert_eq!(driven.errors(), [""; 0]);
}

#[test]
fn undo_in_the_panel_belongs_to_the_folder_of_its_window() {
    let files = [("x/a.txt", "one"), ("x/b.txt", "one"), ("y/a.txt", "one")];
    let place = folder("two-folders", &files);
    let mut first = Driven::of(Workspace::new());
    first.workspace.open_folder(&place.join("x"));
    let mut second = Driven::of(Workspace::with_editor(Rc::clone(&first.workspace.editor)));
    second.workspace.open_folder(&place.join("y"));
    first.replace_all("one", "1");
    second.replace_all("one", "1");
    assert_files(
        &place,
        &[("x/a.txt", "1"), ("x/b.txt", "1"), ("y/a.txt", "1")],
    );
    assert!(first.run(Command::Undo));
    assert_files(&place, &[files[0], files[1], ("y/a.txt", "1")]);
    // The next replacing there leaves this one to be brought back.
    second.replace_all("1", "2");
    assert!(first.run(Command::Redo));
    assert_files(
        &place,
        &[("x/a.txt", "1"), ("x/b.txt", "1"), ("y/a.txt", "2")],
    );
}

#[test]
fn a_name_with_capitals_is_found_in_its_tab() {
    let files = [("Big/A.TXT", "one"), ("Big/B.TXT", "one")];
    let place = folder("capitals", &files);
    let mut driven = Driven::new(&place);
    driven.open(&place, "Big/A.TXT");
    driven.replace_all("one", "1");
    assert_eq!(driven.text(), ("1".to_owned(), true));
    assert_files(&place, &[files[0], ("Big/B.TXT", "1")]);
    driven.go_to("A.TXT");
    assert!(driven.run(Command::Undo));
    assert_files(&place, &files);
}

#[test]
fn a_text_that_two_windows_show_changes_in_both() {
    let place = folder("windows", &FILES);
    let (mut first, mut second) = two_windows(&place);
    second.open(&place, "a.txt");
    second.send(&Event::Tick);
    // The first window replaces; the tab of the second one changes, is
    // drawn again and saved by its window.
    first.replace_all("one", "1");
    let told = (second.workspace.id, Event::TextsChanged);
    assert!(first.platform.posted.contains(&told));
    second.platform.wake = None;
    deliver(&mut [&mut first, &mut second]);
    assert_eq!(second.text(), (REPLACED[0].1.to_owned(), true));
    assert!(second.platform.wake.is_some());
    // Undo in the second window reaches the files that the first one wrote,
    // and the second one asks.
    first.questions();
    assert!(second.run(Command::Undo));
    assert_eq!((first.questions().len(), second.questions().len()), (0, 1));
    assert_files(&place, &FILES);
    assert_eq!(second.text(), (FILES[0].1.to_owned(), false));
    deliver(&mut [&mut first, &mut second]);
    // Redo in the panel of the first one brings it back in the second.
    assert!(first.run(Command::Redo));
    assert_eq!(second.text().0, REPLACED[0].1);
}

#[test]
fn typing_in_one_window_draws_the_other_ones_again() {
    let place = folder("typing-windows", &FILES);
    let (mut first, mut second) = two_windows(&place);
    first.open(&place, "a.txt");
    first.send(&Event::Tick);
    second.open(&place, "a.txt");
    second.send(&Event::Tick);
    assert!(first.platform.posted.is_empty() && second.platform.posted.is_empty());
    first.typed("x");
    let told = (second.workspace.id, Event::TextsChanged);
    assert_eq!(first.platform.posted, [told]);
    assert!(second.send(&Event::TextsChanged));
    assert!(second.platform.posted.is_empty());
    // The save that comes with another tab takes the mark from the tabs of
    // both windows. A text that only one window shows concerns no other.
    first.platform.posted.clear();
    first.open(&place, "b.txt");
    first.typed("y");
    let told = (second.workspace.id, Event::TextsChanged);
    assert_eq!(first.platform.posted, [told]);
    first.platform.posted.clear();
    first.typed("z");
    assert!(first.platform.posted.is_empty());
}

#[test]
fn files_left_out_are_named_and_the_others_can_be_taken_back() {
    let place = folder("left-out", &FILES);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.find_to_replace("one", "1");
    place.write("b.txt", "one one\n");
    driven.typed("");
    driven.run(Command::ReplaceAll);
    assert_eq!(
        driven.errors(),
        ["Nothing was replaced in 1 file:\n\
          \n\
          b.txt: changed since the search"]
    );
    assert_eq!(
        driven.status(),
        "4 matches replaced in 2 files. 2 matches in 1 file"
    );
    assert_eq!(driven.records(), [(2, false)]);
    driven.questions();
    // A tab with other text than when it was searched is left out too.
    driven.run(Command::Undo);
    assert_eq!(driven.questions().len(), 1);
    driven.go_to("a.txt");
    driven.typed("one ");
    driven.workspace.keys = Keys::Lower;
    driven.run(Command::ReplaceAll);
    assert_eq!(
        driven.errors(),
        ["Nothing was replaced in 1 file:\n\
          \n\
          a.txt: changed since the search"]
    );
    assert_eq!(driven.text().0, "one one\nand one\n");
    assert_files(&place, &[("b.txt", "1 1\n"), REPLACED[3]]);
}

#[test]
fn a_tab_whose_file_changed_or_went_before_the_editor_was_told_is_left_out() {
    let place = folder("untold", &FILES);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.open(&place, "sub/c.txt");
    driven.find_to_replace("one", "1");
    // One goes on changing, so that the window leaves it alone for a while.
    let later = Instant::now() + Duration::from_secs(3600);
    driven.workspace.tabs[0].doc_mut().rests = Some(later);
    place.write("a.txt", "another one\n");
    std::fs::remove_file(place.join("sub/c.txt")).expect("removed");
    assert!(driven.run(Command::ReplaceAll));
    let message = "Nothing was replaced in 2 files:\n\
                   \n\
                   sub/c.txt: no longer exists\n\
                   a.txt: changed since the search";
    assert_eq!(driven.errors(), [message]);
    assert_eq!(driven.text().0, FILES[3].1);
    // The other tab took over the text of its file.
    driven.go_to("a.txt");
    assert_eq!(driven.text(), ("another one\n".to_owned(), false));
    assert_files(&place, &[REPLACED[1]]);
    assert!(!place.join("sub/c.txt").exists());
}

/// The bytes of the file `name`.
fn bytes(place: &Place, name: &str) -> Vec<u8> {
    std::fs::read(place.join(name)).expect("a file")
}

#[test]
fn files_and_tabs_keep_their_encodings_there_and_back() {
    let place = Place::new("driven-encodings");
    let utf16 = |text: &str| {
        let units = std::iter::once(0xFEFF).chain(text.encode_utf16());
        units.flat_map(u16::to_le_bytes).collect::<Vec<u8>>()
    };
    let before: [(&str, Vec<u8>); 4] = [
        ("later.txt", b"gr\xFCn\n".to_vec()),
        ("shut.txt", b"\xFC\n".to_vec()),
        ("tab.txt", b"\xFC \xFC\n".to_vec()),
        ("wide.txt", utf16("\u{FC}\n")),
    ];
    let after: [(&str, Vec<u8>); 4] = [
        ("later.txt", b"gruen\n".to_vec()),
        ("shut.txt", b"ue\n".to_vec()),
        ("tab.txt", b"ue ue\n".to_vec()),
        ("wide.txt", utf16("ue\n")),
    ];
    let assert_bytes = |files: &[(&str, Vec<u8>)]| {
        for (name, expected) in files {
            assert_eq!(bytes(&place, name), *expected, "{name}");
        }
    };
    for (name, bytes) in &before {
        place.write(name, bytes);
    }
    let mut driven = Driven::new(&place);
    driven.open(&place, "tab.txt");
    driven.open(&place, "wide.txt");
    driven.replace_all("\u{FC}", "ue");
    assert_eq!(driven.errors(), [""; 0]);
    driven.a_second_passes();
    assert_bytes(&after);
    // A file opened since shows only ASCII, and Undo makes it again what it
    // was.
    driven.open(&place, "later.txt");
    driven.workspace.keys = Keys::Lower;
    let steps = [
        (Command::Undo, &before),
        (Command::Redo, &after),
        (Command::Undo, &before),
    ];
    for (command, files) in steps {
        driven.run(command);
        assert_eq!(driven.errors(), [""; 0]);
        driven.a_second_passes();
        assert_bytes(files);
    }
}

#[test]
fn a_tab_whose_encoding_lacks_a_character_is_left_out() {
    let place = Place::new("driven-lacking");
    place.write("a.txt", b"gr\xFCn\none\n");
    place.write("b.txt", b"\xFC one\n");
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.replace_all("one", "\u{2192}");
    assert_eq!(
        driven.errors(),
        ["Nothing was replaced in 2 files:\n\
          \n\
          a.txt: Windows-1252 cannot represent the character \u{201C}→\u{201D} (line 2)\n\
          b.txt: Windows-1252 cannot represent the character \u{201C}→\u{201D} (line 1)"]
    );
    assert_eq!(driven.text(), ("gr\u{FC}n\none\n".to_owned(), false));
    assert_eq!(bytes(&place, "b.txt"), b"\xFC one\n");
    // The same tab takes it once it is to be written as UTF-8.
    driven.workspace.keys = Keys::Text;
    driven.run(Command::ChangeEncoding);
    driven.search("UTF-8");
    driven.workspace.keys = Keys::Lower;
    driven.run(Command::ReplaceAll);
    assert_eq!(driven.errors().len(), 1);
    assert_eq!(driven.text().0, "gr\u{FC}n\n\u{2192}\n");
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), "gr\u{FC}n\n\u{2192}\n".as_bytes());
}

#[test]
fn a_locked_tab_and_one_that_is_no_longer_text_are_left_out() {
    let place = folder("locked", &[("a.txt", "one\n"), ("b.txt", "one\n")]);
    let mut driven = Driven::new(&place);
    let path = place.join("a.txt");
    let usual = std::fs::metadata(&path).expect("a file").permissions();
    let mut locked = usual.clone();
    locked.set_readonly(true);
    std::fs::set_permissions(&path, locked).expect("locked");
    driven.open(&place, "a.txt");
    driven.open(&place, "b.txt");
    driven.find_to_replace("one", "1");
    place.write("b.txt", b"one\0\xFF");
    driven.run(Command::ReplaceAll);
    let errors = driven.errors();
    std::fs::set_permissions(&path, usual).expect("unlocked");
    assert_eq!(
        errors,
        ["Nothing was replaced in 2 files:\n\
          \n\
          a.txt: read-only\n\
          b.txt: changed since the search"]
    );
    assert_files(&place, &[("a.txt", "one\n")]);
    assert_eq!(bytes(&place, "b.txt"), b"one\0\xFF");
    driven.go_to("a.txt");
    assert_eq!(driven.text(), ("one\n".to_owned(), false));
}

#[test]
fn an_undo_that_failed_in_between_can_be_tried_again() {
    let place = folder("again", &FILES);
    let mut driven = Driven::new(&place);
    driven.replace_all("one", "1");
    // The file changes after the look at all files: while the question is
    // open or a moment later.
    driven.platform.held = Some(Vec::new());
    driven.run(Command::Undo);
    place.write("b.txt", "somebody else\n");
    let tasks = driven.platform.held.take().expect("tasks");
    for event in tasks.into_iter().filter_map(|task| task()) {
        driven.send(&event);
    }
    assert_eq!(
        driven.errors(),
        ["The replacement could not be undone in 1 file:\n\
          \n\
          b.txt: changed since the search"]
    );
    assert_files(&place, &[FILES[0], FILES[3]]);
    // It counts as not taken back, and the files that are there already are
    // passed over.
    assert_eq!(driven.records(), [(3, false)]);
    place.write("b.txt", REPLACED[1].1);
    driven.run(Command::Undo);
    assert_eq!(driven.errors(), [""; 0]);
    assert_files(&place, &FILES);
    assert_eq!(driven.records(), [(3, true)]);
    assert!(
        driven
            .status()
            .starts_with("Replacement undone in 3 files.")
    );
}

#[test]
fn a_file_that_changes_while_the_question_is_open_refuses_the_undo() {
    let place = folder("question", &FILES);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.replace_all("one", "1");
    let path = place.join("b.txt");
    driven.platform.meanwhile = Some(Box::new(move || {
        std::fs::write(path, "somebody else\n").expect("written");
    }));
    assert!(driven.run(Command::Undo));
    let message = "The replacement cannot be undone because of this file:\n\
                   \n\
                   b.txt: changed since the search";
    assert_eq!(driven.errors(), [message]);
    // Nothing changed, not even in the tab.
    assert_eq!(driven.text().0, REPLACED[0].1);
    assert_files(&place, &[("b.txt", "somebody else\n"), REPLACED[3]]);
    assert_eq!(driven.records(), [(3, false)]);
}

#[test]
fn a_rename_through_another_spelling_of_the_folder_is_followed() {
    let place = folder("spelled", &[]);
    for (path, text) in FILES {
        place.write(&format!("real/{path}"), text);
    }
    place.link("link", &place.join("real"));
    let mut driven = Driven::of(Workspace::new());
    driven.workspace.open_folder(&place.join("link"));
    driven.replace_all("one", "1");
    // Another window shows the folder itself.
    let mut other = Driven::of(Workspace::with_editor(Rc::clone(&driven.workspace.editor)));
    other.workspace.open_folder(&place.join("real"));
    other.rename("a.txt", "new");
    other.rename("sub", "below");
    assert!(driven.run(Command::Undo));
    assert_eq!(driven.errors(), [""; 0]);
    let renamed = ["real/new.txt", "real/b.txt", "real/below/c.txt"];
    let texts = |files: [(&'static str, &'static str); 4]| {
        [files[0], files[1], files[3]].map(|(_, text)| text)
    };
    let expected = |names: [&'static str; 3], files| -> Vec<(&str, &str)> {
        names.into_iter().zip(texts(files)).collect()
    };
    assert_files(&place, &expected(renamed, FILES));
    // Its panel means the same replacing, whatever the folder is called.
    other.workspace.keys = Keys::Text;
    other.find_to_replace("one", "1");
    assert!(other.run(Command::Redo));
    assert_files(&place, &expected(renamed, REPLACED));
    // A window on the folder above renames the folder itself.
    let mut above = Driven::of(Workspace::with_editor(Rc::clone(&driven.workspace.editor)));
    above.workspace.open_folder(&place.0);
    above.rename("real", "moved");
    above.open(&place, "moved/new.txt");
    assert!(above.run(Command::Undo));
    assert_eq!(above.errors(), [""; 0]);
    assert_eq!(above.text().0, FILES[0].1);
    let moved = ["moved/b.txt", "moved/below/c.txt"];
    let expected: Vec<(&str, &str)> = moved.into_iter().zip([FILES[1].1, FILES[3].1]).collect();
    assert_files(&place, &expected);
}

/// Not every letter has one small and one large form, and a file with such a name is the same
/// one for the search, the replacing and the tab that shows it.
#[test]
fn a_file_is_replaced_in_its_tab_whatever_letters_its_name_has() {
    for name in ["\u{130}\u{E7}.txt", "\u{3A3}\u{3A3}.txt", "\u{1E9E}.txt"] {
        let place = folder("replacing-letters", &[(name, "one\n"), ("b.txt", "one\n")]);
        let mut driven = Driven::new(&place);
        driven.open(&place, name);
        driven.typed("mine, one, ");
        driven.replace_all("one", "two");
        assert_eq!(driven.whole_text(), "mine, two, two\n", "{name}");
        // The tab has it, and Undo there takes it back in every file.
        driven.workspace.keys = Keys::Text;
        driven.run(Command::Undo);
        assert_eq!(driven.whole_text(), "mine, one, one\n", "{name}");
        assert_files(&place, &[("b.txt", "one\n")]);
    }
}

#[test]
fn undo_in_a_tab_of_another_folder_leaves_the_list_as_it_is() {
    let files = [("x/a.txt", "one\n"), ("y/a.txt", "one\none\none\n")];
    let place = folder("foreign", &files);
    let mut first = Driven::of(Workspace::new());
    first.workspace.open_folder(&place.join("x"));
    first.replace_all("one", "eleven");
    let mut second = Driven::of(Workspace::with_editor(Rc::clone(&first.workspace.editor)));
    second.workspace.open_folder(&place.join("y"));
    second.open(&place, "x/a.txt");
    second.find_to_replace("one", "1");
    second.key(Key::Down);
    second.key(Key::Down);
    assert_eq!(second.chosen(), "3: one");
    // The file has the same path in its folder as the one in the list.
    second.go_to("a.txt");
    assert!(second.run(Command::Undo));
    assert_eq!(second.text().0, "one\n");
    assert_eq!(second.chosen(), "3: one");
}

#[test]
fn renamed_files_and_folders_are_followed() {
    // The last one begins like the folder that is renamed.
    let files = FILES.into_iter().chain([("subs.txt", "one\n")]);
    let files: Vec<(String, &str)> = files
        .map(|(path, text)| (format!("outer/inner/{path}"), text))
        .collect();
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), *text))
        .collect();
    let place = folder("renamed", &files);
    let mut driven = Driven::of(Workspace::new());
    driven.workspace.open_folder(&place.join("outer/inner"));
    driven.open(&place, "outer/inner/a.txt");
    driven.replace_all("one", "1");
    driven.rename("a.txt", "new");
    driven.rename("sub", "below");
    driven.go_to("new.txt");
    assert!(driven.run(Command::Undo));
    assert_eq!(driven.text().0, FILES[0].1);
    let back = [
        ("outer/inner/b.txt", FILES[1].1),
        ("outer/inner/below/c.txt", FILES[3].1),
        ("outer/inner/subs.txt", "one\n"),
    ];
    assert_files(&place, &back);
    // Another window, on the folder above it, renames the folder itself.
    // The file that only the first window shows moves too, and that window
    // is told.
    let mut above = Driven::of(Workspace::with_editor(Rc::clone(&driven.workspace.editor)));
    above.workspace.open_folder(&place.join("outer"));
    driven.send(&Event::Tick);
    above.rename("inner", "moved");
    let told = [Event::FilesChanged, Event::TextsChanged];
    let told = told.map(|event| (driven.workspace.id, event));
    assert_eq!(above.platform.posted, told);
    let path = driven
        .workspace
        .active_view()
        .and_then(|view| view.path.clone());
    assert_eq!(path, Some(place.join("outer/moved/new.txt")));
    assert!(driven.run(Command::Redo));
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(driven.text().0, REPLACED[0].1);
    let moved = [
        ("outer/moved/b.txt", REPLACED[1].1),
        ("outer/moved/below/c.txt", REPLACED[3].1),
        ("outer/moved/subs.txt", "1\n"),
    ];
    assert_files(&place, &moved);
    // The folder in which it lies is renamed as well.
    let mut top = Driven::of(Workspace::with_editor(Rc::clone(&driven.workspace.editor)));
    top.workspace.open_folder(&place.0);
    top.rename("outer", "up");
    assert!(driven.run(Command::Undo));
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(driven.text().0, FILES[0].1);
    let back = [
        ("up/moved/b.txt", FILES[1].1),
        ("up/moved/below/c.txt", FILES[3].1),
        ("up/moved/subs.txt", "one\n"),
    ];
    assert_files(&place, &back);
}

#[test]
fn the_latest_replacings_are_kept_by_their_size() {
    let place = folder("kept", &FILES);
    let mut driven = Driven::new(&place);
    // Every one of them changes three files.
    let mut from = "one".to_owned();
    for number in 0..=SEVERAL {
        let to = format!("t{number}t");
        driven.replace_all(&from, &to);
        from = to;
    }
    assert_eq!(driven.records(), [(3, false); SEVERAL]);
    // Those in a single file do not push them out.
    let single = "x".repeat(SINGLE + 5);
    place.write("x.txt", &single);
    driven.find_to_replace("x", "y");
    for _ in 0..SINGLE + 5 {
        // The matches of a line go at once; every step writes the file.
        place.write("x.txt", "x");
        driven.run(Command::FindInFolder);
        driven.run(Command::ReplaceInFolder);
        assert!(driven.run(Command::ReplaceMatch));
    }
    let records = driven.records();
    let singles = records.iter().filter(|(files, _)| *files == 1);
    assert_eq!((singles.count(), records.len()), (SINGLE, SEVERAL + SINGLE));
    // What was taken back is dropped by the next replacing in the folder.
    driven.run(Command::Undo);
    assert_eq!(driven.records().last(), Some(&(1, true)));
    driven.run(Command::ReplaceMatch);
    assert!(driven.records().iter().all(|(_, undone)| !undone));
}

#[test]
fn a_replacing_that_was_brought_back_keeps_its_age() {
    let files: Vec<(String, String)> = (0..=SEVERAL)
        .flat_map(|number| {
            ["a", "b"].map(|name| (format!("{name}{number}.txt"), format!("w{number}w")))
        })
        .collect();
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    let place = folder("age", &files);
    let mut driven = Driven::new(&place);
    for number in 0..SEVERAL {
        driven.replace_all(&format!("w{number}w"), "x");
    }
    // The first one is taken back and brought back, and still is the first
    // one to go.
    let first = driven.workspace.editor.borrow().replacings.records[0].number;
    for (action, is_undone) in [(Action::Undo, true), (Action::Redo, false)] {
        let platform = &mut driven.platform;
        driven.workspace.put(first, action, None, platform);
        driven.send(&Event::Tick);
        assert_eq!(driven.records()[0], (2, is_undone));
    }
    driven.replace_all(&format!("w{SEVERAL}w"), "x");
    let queries: Vec<String> = {
        let editor = driven.workspace.editor.borrow();
        let records = editor.replacings.records.iter();
        records.map(|record| record.texts.query.clone()).collect()
    };
    let latest: Vec<String> = (1..=SEVERAL).map(|number| format!("w{number}w")).collect();
    assert_eq!(queries, latest);
}

#[test]
fn the_panel_takes_back_one_replacing_after_the_other() {
    let place = folder("stack", &FILES);
    let mut driven = Driven::new(&place);
    driven.replace_all("one", "two");
    assert_files(&place, &[("a.txt", "two\nand two\n"), FILES[2]]);
    driven.replace_all("two", "3");
    assert_files(&place, &[("a.txt", "3\nand 3\n"), ("other.txt", "3\n")]);
    // Those texts stand in the fields: the last one goes first.
    driven.run(Command::Undo);
    assert_files(&place, &[("a.txt", "two\nand two\n"), FILES[2]]);
    // The first one has other texts, so that Undo is the field's now; the
    // file itself knows both.
    driven.open(&place, "a.txt");
    assert!(driven.run(Command::Undo));
    assert_eq!(driven.text().0, FILES[0].1);
    assert!(driven.run(Command::Redo));
    assert!(driven.run(Command::Redo));
    assert_eq!(driven.text().0, "3\nand 3\n");
    assert_files(&place, &[("other.txt", "3\n")]);
}

/// The bytes of each of `files` as they are or, in a tab that is not saved
/// yet, will be.
fn bytes_of(windows: &[Driven; 2], place: &Place, files: &[&str]) -> Vec<Vec<u8>> {
    let editor = windows[0].workspace.editor.borrow();
    let open = editor.documents_below(place);
    let bytes = |file: &&str| match open.get(*file) {
        Some(document) => {
            let file = document.borrow().view.text_file();
            file.encode().expect("UTF-8 has every character")
        }
        None => std::fs::read(place.join(file)).expect("a file"),
    };
    files.iter().map(bytes).collect()
}

/// Lets everything run that the windows of a walk hold back.
fn go_on(windows: &mut [Driven; 2]) {
    let [first, second] = windows;
    release(&mut [first, second]);
    // What a window wrote itself, because it needed the files, ends with its next event.
    for driven in [&mut *first, &mut *second] {
        driven.send(&Event::Tick);
    }
    deliver(&mut [first, second]);
    let editor = first.workspace.editor.borrow();
    assert!(!editor.replacings.is_busy(), "something never goes on");
}

/// Random replacings in the tabs of two windows and in files on disk, taken
/// back and brought back in a random walk, from `seed`: every file is byte
/// for byte what it was at each point. Now and then the threads that look at
/// the files and write them come late, so that the next step is asked for
/// before the last one is done, and stops it when it is the opposite one.
#[expect(
    clippy::too_many_lines,
    reason = "one walk with all that can happen on it"
)]
fn random_walk(seed: u64) {
    const PIECES: &[&str] = &[
        "a",
        "a",
        "b",
        "ab",
        "A",
        " ",
        "\n",
        "\r\n",
        "\u{E4}",
        "x",
        "\u{1F600}",
    ];
    const QUERIES: &[(&str, bool)] = &[
        ("a", false),
        ("ab", false),
        ("\u{E4}", false),
        (r"(a)(b)?", true),
        (r"\w+", true),
        (r"\s", true),
        (r"\n", true),
        ("x*", true),
        ("$", true),
        ("^", true),
    ];
    const NEW: &[&str] = &["", "a", "ab", "xyz", "$1", r"\n", "b$0", "\u{E4}\u{1F600}"];
    const PATHS: &[&str] = &["a.txt", "b.txt", "sub/c.txt", "sub/d.txt", "e.txt"];
    let mut random = Random(seed);
    let (mut undone, mut alone, mut stopped, mut on_its_way) = (0, 0, 0, 0);
    // The number of the last replacing that stands.
    let latest = |windows: &[Driven; 2]| {
        let editor = windows[0].workspace.editor.borrow();
        let mut standing = editor.replacings.records.iter().rev();
        let last = standing.find(|record| record.undone == 0);
        last.map(|record| record.number)
    };
    for round in 0..12 {
        let place = folder("walk", &[]);
        for path in PATHS {
            let mark = ["", "", "\u{FEFF}"][random.below(3)];
            let text: String = (0..random.below(20))
                .map(|_| PIECES[random.below(PIECES.len())])
                .collect();
            place.write(path, format!("{mark}{text}"));
        }
        let (first, second) = two_windows(&place);
        // No window waits for a save or for what runs in the background.
        close_at_once(&first.workspace);
        let mut windows = [first, second];
        // What does not change a text: tabs come and go and are saved.
        let other_things = |windows: &mut [Driven; 2], random: &mut Random| {
            for _ in 0..random.below(4) {
                let driven = &mut windows[random.below(2)];
                driven.workspace.keys = Keys::Text;
                match random.below(7) {
                    0..3 => {
                        let path = place.join(PATHS[random.below(PATHS.len())]);
                        driven.open_path(path);
                    }
                    3 => drop(driven.run(Command::CloseTab)),
                    4 => drop(driven.run(Command::Save)),
                    5 => driven.a_second_passes(),
                    _ => drop(driven.run(Command::NextTab)),
                }
            }
        };
        let mut states = vec![bytes_of(&windows, &place, PATHS)];
        let mut numbers: Vec<u64> = Vec::new();
        for _ in 0..7 {
            other_things(&mut windows, &mut random);
            let driven = &mut windows[random.below(2)];
            let (query, regex) = QUERIES[random.below(QUERIES.len())];
            driven.run(Command::ReplaceInFolder);
            if driven.workspace.panel_uses_regex() != regex {
                driven.run(Command::ToggleRegex);
            }
            driven.find_to_replace(query, NEW[random.below(NEW.len())]);
            if random.below(3) == 0 {
                driven.platform.held = Some(Vec::new());
            }
            match random.below(4) {
                0 => drop(driven.run(Command::ReplaceMatch)),
                1 => {
                    driven.run(Command::ExcludeMatch);
                    driven.run(Command::ReplaceAll);
                }
                _ => drop(driven.run(Command::ReplaceAll)),
            }
            if driven.platform.held.is_some() {
                other_things(&mut windows, &mut random);
                // Taken back before all of its files are written.
                let new = latest(&windows).filter(|new| Some(new) != numbers.last());
                if let Some(new) = new.filter(|_| random.below(3) == 0) {
                    let Driven {
                        workspace,
                        platform,
                        ..
                    } = &mut windows[random.below(2)];
                    workspace.put(new, Action::Undo, None, platform);
                    stopped += 1;
                }
            }
            go_on(&mut windows);
            let latest = latest(&windows);
            let now = bytes_of(&windows, &place, PATHS);
            if latest == numbers.last().copied() {
                assert_eq!(states.last(), Some(&now), "round {round}");
            } else {
                numbers.extend(latest);
                states.push(now);
            }
        }
        let mut at = numbers.len();
        for step in 0..30 {
            other_things(&mut windows, &mut random);
            let back = at > 0 && (at == numbers.len() || random.below(2) == 0);
            if !back && at == numbers.len() {
                break;
            }
            let (number, action, command) = if back {
                (numbers[at - 1], Action::Undo, Command::Undo)
            } else {
                (numbers[at], Action::Redo, Command::Redo)
            };
            let driven = &mut windows[random.below(2)];
            if random.below(3) == 0 && driven.platform.held.is_none() {
                driven.platform.held = Some(Vec::new());
            }
            let meant = match driven.workspace.on_its_way() {
                Some(asked) if asked.action == action => None,
                Some(asked) => Some(asked.number).inspect(|_| on_its_way += 1),
                None => driven.workspace.replacing_in_tab(action),
            };
            if meant == Some(number) {
                undone += 1;
                driven.workspace.keys = Keys::Text;
                assert!(driven.run(command));
            } else {
                let platform = &mut driven.platform;
                driven.workspace.put(number, action, None, platform);
                driven.send(&Event::Tick);
            }
            at = if back { at - 1 } else { at + 1 };
            // The next step may come before this one is done.
            if random.below(2) == 0 {
                go_on(&mut windows);
                let now = bytes_of(&windows, &place, PATHS);
                assert_eq!(now, states[at], "round {round}, step {step}");
            }
        }
        go_on(&mut windows);
        assert_eq!(bytes_of(&windows, &place, PATHS), states[at], "{round}");
        // The replacing that Undo means now, in one tab only.
        if at > 0 {
            let ways = [&states[at - 1], &states[at]];
            let number = numbers[at - 1];
            let is_done = step_alone(&mut windows, &place, PATHS, number, ways, &mut random);
            alone += usize::from(is_done);
        }
        for driven in &mut windows {
            assert_eq!(driven.errors(), [""; 0], "round {round}");
        }
    }
    // The tabs led to many of them, also alone, and some came before the last
    // one was done.
    let counts = [undone, alone, stopped, on_its_way];
    let expected = [20, 3, 3, 3];
    let mut enough = counts.iter().zip(expected);
    assert!(
        !has_usual_numbers() || enough.all(|(count, least)| *count > least),
        "{counts:?}"
    );
}

/// Takes the replacing `number`, which led the files `paths` from the bytes
/// `before` to those `after`, back in the tab of one of its files, while
/// another program changed a second one, there and back, and then in the
/// others together. Returns whether there was such a tab.
fn step_alone(
    windows: &mut [Driven; 2],
    place: &Place,
    paths: &[&str],
    number: u64,
    [before, after]: [&Vec<Vec<u8>>; 2],
    random: &mut Random,
) -> bool {
    let files: Vec<usize> = {
        let editor = windows[0].workspace.editor.borrow();
        let record = editor.replacings.record(number).expect("a record");
        let place_of = |path: &str| paths.iter().position(|known| *known == path);
        let files = record.files.iter();
        files.filter_map(|(path, _)| place_of(path)).collect()
    };
    if files.len() < 2 {
        return false;
    }
    let own = files[random.below(files.len())];
    let others: Vec<usize> = files.into_iter().filter(|file| *file != own).collect();
    let other = others[random.below(others.len())];
    // Everything is in its file, so that only the second one refuses.
    for driven in &mut *windows {
        driven.a_second_passes();
    }
    let at = random.below(2);
    let driven = &mut windows[at];
    let path = place.join(paths[own]);
    driven.open_path(path);
    driven.workspace.keys = Keys::Text;
    if driven.workspace.replacing_in_tab(Action::Undo) != Some(number) {
        return false;
    }
    let mut now = after.clone();
    now[other] = b"somebody else".to_vec();
    place.write(paths[other], &now[other]);
    for (command, bytes) in [
        (Command::Undo, &before[own]),
        (Command::Redo, &after[own]),
        (Command::Undo, &before[own]),
    ] {
        assert!(windows[at].run(command));
        now[own].clone_from(bytes);
        assert_eq!(bytes_of(windows, place, paths), now);
    }
    place.write(paths[other], &after[other]);
    let driven = &mut windows[1 - at];
    let platform = &mut driven.platform;
    driven.workspace.put(number, Action::Undo, None, platform);
    go_on(windows);
    assert_eq!(&bytes_of(windows, place, paths), before);
    true
}

#[test]
fn random_replacings_come_back_byte_for_byte() {
    random_walk(0x7E00_7E00_1234_0001);
}

#[test]
fn random_replacings_come_back_byte_for_byte_second_part() {
    random_walk(0x7E00_7E00_1234_0002);
}

#[test]
fn the_texts_name_the_files_and_the_reasons_in_each_language() {
    let texts = |query: &str, replacement: &str| Texts {
        query: query.to_owned(),
        replacement: replacement.to_owned(),
        patterns: String::new(),
    };
    let [english, german, swiss] = [Language::English, Language::German, Language::SwissGerman];
    let ask =
        |action, texts: &Texts, matches, language| question(action, texts, matches, 3, language);
    let (usual, empty) = (texts("Maß", "b"), texts("a\nb", ""));
    for (action, english_text, german_text) in [
        (
            Action::Replace,
            "Replace 1 match of \u{201C}Maß\u{201D} in 3 files with \u{201C}b\u{201D}?",
            "1 Treffer von \u{201E}Maß\u{201C} in 3 Dateien durch \u{201E}b\u{201C} ersetzen?",
        ),
        (
            Action::Undo,
            "Undo replacing \u{201C}Maß\u{201D} with \u{201C}b\u{201D} in 3 files?",
            "Das Ersetzen von \u{201E}Maß\u{201C} durch \u{201E}b\u{201C} in 3 Dateien \
             rückgängig machen?",
        ),
        (
            Action::Redo,
            "Replace \u{201C}Maß\u{201D} with \u{201C}b\u{201D} in 3 files again?",
            "\u{201E}Maß\u{201C} in 3 Dateien erneut durch \u{201E}b\u{201C} ersetzen?",
        ),
    ] {
        assert_eq!(ask(action, &usual, 1, english), english_text);
        assert_eq!(ask(action, &usual, 1, german), german_text);
        // The words of the user keep their spelling.
        let swiss_text = german_text
            .replace('\u{201E}', "\u{AB}")
            .replace('\u{201C}', "\u{BB}");
        assert_eq!(ask(action, &usual, 1, swiss), swiss_text);
    }
    for (action, english_text, german_text) in [
        (
            Action::Replace,
            "Remove 2 matches of \u{201C}a\u{23CE}b\u{201D} from 3 files?",
            "2 Treffer von \u{AB}a\u{23CE}b\u{BB} aus 3 Dateien entfernen?",
        ),
        (
            Action::Undo,
            "Undo removing \u{201C}a\u{23CE}b\u{201D} from 3 files?",
            "Das Entfernen von \u{AB}a\u{23CE}b\u{BB} aus 3 Dateien rückgängig machen?",
        ),
        (
            Action::Redo,
            "Remove \u{201C}a\u{23CE}b\u{201D} from 3 files again?",
            "\u{AB}a\u{23CE}b\u{BB} erneut aus 3 Dateien entfernen?",
        ),
    ] {
        assert_eq!(ask(action, &empty, 2, english), english_text);
        assert_eq!(ask(action, &empty, 2, swiss), german_text);
    }
    // A long text is cut.
    let long = ask(Action::Undo, &texts(&"x".repeat(100), "y"), 0, english);
    assert!(long.starts_with(&format!(
        "Undo replacing \u{201C}{}\u{2026}\u{201D}",
        "x".repeat(60)
    )));
    let failed = |count: usize| -> Vec<(String, Failure)> {
        (0..count)
            .map(|file| (format!("{file}.txt"), Failure::ReadOnly))
            .collect()
    };
    let refusal = refused(Action::Redo, &failed(NAMED + 2), german);
    let mut lines = refusal.lines();
    assert_eq!(
        lines.next(),
        Some("Das Ersetzen kann wegen dieser Dateien nicht wiederholt werden:")
    );
    assert_eq!(lines.clone().count(), 1 + NAMED + 1);
    assert_eq!(lines.nth(1), Some("0.txt: schreibgeschützt"));
    assert_eq!(lines.last(), Some("und 2 weitere"));
    let refusal = refused(Action::Redo, &failed(NAMED), german);
    assert_eq!(refusal.lines().last(), Some("9.txt: schreibgeschützt"));
    assert_eq!(
        refused(Action::Undo, &failed(1), swiss),
        "Das Ersetzen kann wegen dieser Datei nicht rückgängig gemacht werden:\n\
         \n\
         0.txt: schreibgeschützt"
    );
    for (action, language, end, button) in [
        (
            Action::Undo,
            german,
            "rückgängig gemacht werden:\n\n0.txt: schreibgeschützt",
            "Nur in diesem Tab rückgängig machen",
        ),
        (
            Action::Redo,
            swiss,
            "wiederholt werden:\n\n0.txt: schreibgeschützt",
            "Nur in diesem Tab wiederholen",
        ),
    ] {
        let mut platform = TestPlatform::default();
        assert!(ask_for_tab(action, &failed(1), language, &mut platform));
        let (asked, named) = platform.questions.remove(0);
        // What is asked stands first, and the button says it once more.
        assert_eq!(crate::ui::headline(&asked).0, format!("{button}?"));
        assert!(asked.ends_with(end), "{asked}");
        assert_eq!(named, button);
    }
    let mut report = Report {
        action: Action::Replace,
        folder: String::new(),
        texts: usual,
        files: 0,
        matches: 0,
        changes: Vec::new(),
        left_out: vec![("a".to_owned(), Failure::System(SystemError::Full))],
    };
    for (action, expected) in [
        (Action::Replace, "In 1 Datei wurde nichts ersetzt:"),
        (
            Action::Undo,
            "In 1 Datei konnte das Ersetzen nicht rückgängig gemacht werden:",
        ),
        (
            Action::Redo,
            "In 1 Datei konnte das Ersetzen nicht wiederholt werden:",
        ),
    ] {
        report.action = action;
        assert_eq!(
            left_out(&report, german),
            format!(
                "{expected}\n\
                 \n\
                 a: kein Speicherplatz auf dem Datenträger"
            )
        );
    }
}

#[test]
fn a_folder_that_is_no_longer_open_keeps_its_replacings_for_its_files() {
    let place = folder("elsewhere", &FILES);
    let other = folder("elsewhere-too", &FILES);
    let mut driven = Driven::new(&place);
    driven.replace_all("one", "1");
    driven.workspace.open_folder(&other.0);
    // In the panel of another folder Undo is not about it, though the texts
    // are the same.
    driven.questions();
    driven.run(Command::Undo);
    assert_files(&place, &REPLACED);
    assert_files(&other, &FILES);
    assert!(driven.questions().is_empty());
    let path: PathBuf = place.join("a.txt");
    driven.open_path(path);
    assert!(driven.run(Command::Undo));
    assert_files(&place, &FILES[1..]);
    assert_files(&other, &FILES);
}
