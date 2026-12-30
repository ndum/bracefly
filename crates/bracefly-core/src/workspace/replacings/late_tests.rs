//! Tests of the steps of replacings that take their time: what the
//! window shows and lets the user do while files are looked at and written in
//! the background, what waits for which of them, and a step that stops
//! another one.

use super::tests::{FILES, REPLACED, release, two_windows};
use super::{Action, SEVERAL};
use crate::testing::{Held, Place};
use crate::ui::{Command, Event};
use crate::workspace::Keys;
use crate::workspace::driven::{Driven, assert_files, close_at_once, folder};
use crate::workspace::sides::Side;

/// A folder with `count` files "one", called `0.txt` and so on.
pub(super) fn ones(test: &str, count: usize) -> Place {
    let place = folder(test, &[]);
    for file in 0..count {
        place.write(&format!("{file}.txt"), "one\n");
    }
    place
}

/// How each of the first `count` of those files begins: with an `o` where it
/// says "one", and with a `1` where that is replaced.
pub(super) fn begin(place: &Place, count: usize) -> String {
    let first = |file: usize| {
        let text = std::fs::read_to_string(place.join(format!("{file}.txt")));
        text.expect("a file").chars().next().expect("a text")
    };
    (0..count).map(first).collect()
}

/// Holds back what `driven` gives to the background from now on.
pub(super) fn hold_back(driven: &mut Driven) {
    driven.platform.held = Some(Vec::new());
}

/// Has `driven` replace every `one` by `1`, which it holds back.
pub(super) fn begin_replacing(driven: &mut Driven) {
    driven.find_to_replace("one", "1");
    hold_back(driven);
    assert!(driven.run(Command::ReplaceAll));
    driven.questions();
    assert_eq!(driven.status(), "Replacing\u{2026}");
}

/// Has the files at `names` written, as if somebody needed them.
pub(super) fn write_first(driven: &Driven, place: &Place, names: &[&str]) {
    for name in names {
        driven.workspace.finish_at(&place.join(name));
    }
}

/// Does what `driven` gave to the background, and returns the events at its
/// end without handing them on.
pub(super) fn work(driven: &mut Driven) -> Vec<Event> {
    let tasks = driven.platform.held.replace(Vec::new());
    let tasks = tasks.expect("held tasks").into_iter();
    tasks.filter_map(|task| task()).collect()
}

/// How many steps wait for their turn.
pub(super) fn waiting(driven: &Driven) -> usize {
    driven.workspace.editor.borrow().replacings.waiting.len()
}

/// What the question before a step that changes `files` files asks.
pub(super) fn undo_of(files: usize) -> [String; 1] {
    [format!(
        "Undo replacing \u{201C}one\u{201D} with \u{201C}1\u{201D} in {files} files?"
    )]
}

pub(super) fn redo_of(files: usize) -> [String; 1] {
    [format!(
        "Replace \u{201C}one\u{201D} with \u{201C}1\u{201D} in {files} files again?"
    )]
}

/// A file that opens while a replacing writes, from the window or, as the
/// system does it, from outside, is written at once, and the others are not.
#[test]
fn a_file_that_opens_is_written_before_the_others() {
    for from_outside in [false, true] {
        let place = folder("late-open", &FILES);
        let mut driven = Driven::new(&place);
        begin_replacing(&mut driven);
        assert_files(&place, &FILES);
        let path = place.join("sub/c.txt");
        if from_outside {
            driven.send(&Event::OpenPaths {
                paths: vec![path],
                wait: None,
                routed: true,
            });
        } else {
            driven.open_path(path);
        }
        assert_eq!(driven.text(), (REPLACED[3].1.to_owned(), false));
        assert_files(&place, &[FILES[0], FILES[1], REPLACED[3]]);
        assert_eq!(driven.records(), [(0, false)]);
        release(&mut [&mut driven]);
        assert_files(&place, &REPLACED);
        assert_eq!(driven.records(), [(3, false)]);
        assert_eq!(driven.status(), "5 matches replaced in 3 files.");
    }
}

#[test]
fn what_is_renamed_or_trashed_is_written_before_the_others() {
    let place = folder("late-names", &FILES);
    let mut driven = Driven::new(&place);
    begin_replacing(&mut driven);
    // A file in which nothing is replaced waits for none of them.
    driven.rename("other.txt", "another");
    assert_files(&place, &[FILES[0], FILES[1], FILES[3]]);
    driven.rename("b.txt", "new");
    assert_files(&place, &[FILES[0], ("new.txt", REPLACED[1].1), FILES[3]]);
    // A folder waits for all that lies in it.
    driven.rename("sub", "below");
    let below = ("below/c.txt", REPLACED[3].1);
    assert_files(&place, &[FILES[0], ("new.txt", REPLACED[1].1), below]);
    driven.choose_in_tree("a.txt");
    driven.run(Command::MoveToTrash);
    assert!(!place.join("a.txt").exists());
    release(&mut [&mut driven]);
    // It was written before it went, so that nothing is left out.
    assert_eq!(driven.errors(), [""; 0]);
    let status = driven.status();
    assert!(
        status.starts_with("5 matches replaced in 3 files."),
        "{status}"
    );
    // The replacing knows its files by their new names.
    place.write("a.txt", REPLACED[0].1);
    driven.run(Command::ReplaceInFolder);
    assert!(driven.run(Command::Undo));
    assert_eq!(driven.errors(), [""; 0]);
    let back = [
        FILES[0],
        ("new.txt", FILES[1].1),
        ("below/c.txt", FILES[3].1),
    ];
    assert_files(&place, &back);
}

#[test]
fn the_folder_and_those_above_it_wait_for_all_files() {
    for above in [false, true] {
        let place = ones("late-folder", 3);
        let mut driven = Driven::new(&place);
        begin_replacing(&mut driven);
        let folder = place.0.parent().filter(|_| above);
        driven.workspace.finish_at(folder.unwrap_or(&place.0));
        assert_eq!(begin(&place, 3), "111");
        // No thread tells of the end, which the window sees by itself.
        driven.send(&Event::Tick);
        assert_eq!(driven.records(), [(3, false)]);
        let status = driven.status();
        assert!(
            status.starts_with("3 matches replaced in 3 files."),
            "{status}"
        );
    }
}

/// A name that goes on is another one.
#[test]
fn only_the_files_at_the_place_come_before_the_others() {
    let files = [
        ("a/b.txt", "one\n"),
        ("a.txt", "one\n"),
        ("a.txt.old", "one\n"),
        ("ab/c.txt", "one\n"),
    ];
    let place = folder("late-alike", &files);
    let mut driven = Driven::new(&place);
    begin_replacing(&mut driven);
    write_first(&driven, &place, &["a"]);
    assert_files(&place, &[("a/b.txt", "1\n"), files[1], files[2], files[3]]);
    write_first(&driven, &place, &["a.txt"]);
    assert_files(&place, &[("a.txt", "1\n"), files[2], files[3]]);
    release(&mut [&mut driven]);
    assert_eq!(driven.records(), [(4, false)]);
}

/// A tab that opens while files are written knows what the replacing did to
/// its file, also behind those that other tabs show.
#[test]
fn undo_in_a_tab_that_opened_meanwhile_means_the_replacing() {
    let place = ones("late-tab", 5);
    let mut driven = Driven::new(&place);
    close_at_once(&driven.workspace);
    driven.open(&place, "0.txt");
    begin_replacing(&mut driven);
    driven.open_path(place.join("2.txt"));
    assert_eq!(driven.text(), ("1\n".to_owned(), false));
    assert_eq!(begin(&place, 5), "oo1oo");
    driven.workspace.keys = Keys::Text;
    assert!(driven.run(Command::Undo));
    assert_eq!(driven.questions(), undo_of(5));
    release(&mut [&mut driven]);
    // It is back in the tab, which is not saved.
    assert_eq!(driven.text(), ("one\n".to_owned(), true));
    assert_eq!(begin(&place, 5), "oo1oo");
}

#[test]
fn a_text_that_is_saved_over_a_file_comes_after_the_replacing() {
    let place = folder("late-save-as", &FILES);
    let mut driven = Driven::new(&place);
    driven.open(&place, "other.txt");
    begin_replacing(&mut driven);
    let tasks = driven.platform.held.take().expect("the writes");
    driven.go_to("other.txt");
    driven.platform.save_as = Some(place.join("b.txt"));
    assert!(driven.run(Command::SaveAs));
    assert_files(&place, &[FILES[0], ("b.txt", FILES[2].1), FILES[3]]);
    driven.platform.held = Some(tasks);
    release(&mut [&mut driven]);
    assert_files(&place, &[REPLACED[0], ("b.txt", FILES[2].1), REPLACED[3]]);
    assert_eq!(driven.errors(), [""; 0]);
    let status = driven.status();
    assert!(
        status.starts_with("5 matches replaced in 3 files."),
        "{status}"
    );
}

#[test]
fn undo_stops_a_replacing_that_has_written_nothing() {
    let place = folder("late-nothing", &FILES);
    let mut driven = Driven::new(&place);
    begin_replacing(&mut driven);
    // The threads never come to it.
    driven.platform.held = None;
    assert!(driven.run(Command::Undo));
    assert_eq!(driven.questions(), undo_of(3));
    assert_files(&place, &FILES);
    // It is none.
    assert_eq!(driven.records(), [(0, false); 0]);
    assert_eq!(driven.status(), "5 matches in 3 files");
    assert_eq!(driven.errors(), [""; 0]);
}

#[test]
fn undo_takes_back_what_was_written_by_then() {
    for is_patient in [true, false] {
        let place = ones("late-undo", 5);
        let mut driven = Driven::new(&place);
        if !is_patient {
            close_at_once(&driven.workspace);
        }
        driven.open(&place, "0.txt");
        begin_replacing(&mut driven);
        assert_eq!(driven.text(), ("1\n".to_owned(), true));
        write_first(&driven, &place, &["2.txt", "3.txt"]);
        assert_eq!(begin(&place, 5), "oo11o");
        assert!(driven.run(Command::Undo));
        assert_eq!(driven.questions(), undo_of(5));
        // One that is not waited for changes nothing before all of its files
        // are looked at.
        let text = if is_patient { "one\n" } else { "1\n" };
        assert_eq!(driven.text().0, text);
        assert_eq!(begin(&place, 5), "oo11o");
        assert_eq!(driven.status(), "Undoing the replacement\u{2026}");
        release(&mut [&mut driven]);
        assert_eq!(begin(&place, 5), "ooooo");
        assert_eq!(driven.text(), ("one\n".to_owned(), false));
        assert_eq!(
            driven.status(),
            "Replacement undone in 3 files. 5 matches in 5 files"
        );
        // It does not come back, which would replace in a part of the files
        // only. In the tab it is a step of the text.
        assert_eq!(driven.records(), [(0, false); 0]);
        driven.run(Command::Redo);
        assert_eq!(begin(&place, 5), "ooooo");
        driven.go_to("0.txt");
        assert!(driven.run(Command::Redo));
        assert_eq!(driven.text(), ("1\n".to_owned(), true));
        assert_eq!(begin(&place, 5), "ooooo");
        assert_eq!(driven.questions(), [""; 0]);
        assert_eq!(driven.errors(), [""; 0]);
    }
}

/// Undo leaves the file that is being written to its end, and begins when
/// that is there.
/// The keys can go to the other side of the text while the files are looked at.
/// The place shows where Undo was asked for.
#[test]
fn undo_shows_its_place_without_the_keys() {
    let text = format!("{}one\n", "line\n".repeat(200));
    // Several files without a tab are looked at in the background.
    let files = [("a.txt", &*text), FILES[1], FILES[3], ("d.txt", "one\n")];
    let place = folder("late-shows", &files);
    let mut driven = Driven::new(&place);
    close_at_once(&driven.workspace);
    driven.open(&place, "b.txt");
    driven.open(&place, "a.txt");
    driven.select("one");
    driven.replace_all("one", "1");
    driven.go_to("a.txt");
    driven.run(Command::MoveTab);
    driven.run(Command::ScrollToStart);
    let first_line = |driven: &Driven| {
        let tab = driven.workspace.tab_on(Side::Right).expect("a tab");
        tab.doc_mut().view_of(tab.id).first_line()
    };
    assert_eq!(first_line(&driven), 0);
    hold_back(&mut driven);
    driven.run(Command::Undo);
    driven.run(Command::OtherSide);
    assert_eq!(first_line(&driven), 0);
    release(&mut [&mut driven]);
    assert!(first_line(&driven) > 100);
    assert_eq!(driven.workspace.tabs.side(), Side::Left);
}

#[test]
fn undo_waits_for_the_file_that_is_being_written() {
    let place = ones("late-begun", 4);
    let mut driven = Driven::new(&place);
    close_at_once(&driven.workspace);
    let held = Held::new();
    driven.platform.disk.hold(&held);
    begin_replacing(&mut driven);
    let thread = driven.platform.go_on();
    held.at();
    assert!(driven.run(Command::Undo));
    assert_eq!(driven.questions(), undo_of(4));
    assert_eq!(driven.status(), "Undoing the replacement\u{2026}");
    // Redo cannot ask for it again, as not all files were replaced in.
    assert!(!driven.run(Command::Redo));
    assert_eq!(driven.questions(), [""; 0]);
    assert!(!driven.send(&Event::Tick));
    assert_eq!(begin(&place, 4), "oooo");
    let mut held = held;
    held.open();
    // The end of the stopped one is told once.
    let events = thread.join().expect("the thread");
    assert_eq!(events, [Event::Replaced]);
    assert_eq!(begin(&place, 4), "1ooo");
    driven.send(&events[0]);
    assert_eq!(begin(&place, 4), "oooo");
    assert_eq!(driven.records(), [(0, false); 0]);
    assert_eq!(driven.errors(), [""; 0]);
}

/// Then nothing was cut, and Redo brings back all of it.
#[test]
fn undo_that_comes_after_the_last_file_can_be_redone() {
    let place = ones("late-end", 4);
    let mut driven = Driven::new(&place);
    close_at_once(&driven.workspace);
    begin_replacing(&mut driven);
    // The window has not heard of the end yet.
    let events = work(&mut driven);
    assert_eq!(begin(&place, 4), "1111");
    assert!(driven.run(Command::Undo));
    assert_eq!(driven.questions(), undo_of(4));
    for event in events {
        driven.send(&event);
    }
    release(&mut [&mut driven]);
    assert_eq!(begin(&place, 4), "oooo");
    assert_eq!(driven.records(), [(4, true)]);
    assert!(driven.run(Command::Redo));
    assert_eq!(driven.questions(), redo_of(4));
    assert_eq!(begin(&place, 4), "1111");
}

#[test]
fn undo_and_redo_go_by_what_was_asked_for() {
    let place = ones("late-succession", 5);
    let mut driven = Driven::new(&place);
    close_at_once(&driven.workspace);
    driven.open(&place, "0.txt");
    driven.replace_all("one", "1");
    driven.a_second_passes();
    driven.questions();
    driven.go_to("0.txt");
    hold_back(&mut driven);
    assert!(driven.run(Command::Undo));
    assert_eq!(driven.questions(), undo_of(5));
    // The same again does nothing before it came.
    assert!(!driven.run(Command::Undo));
    assert_eq!(driven.questions(), [""; 0]);
    assert!(driven.run(Command::Redo));
    assert_eq!(driven.questions(), redo_of(5));
    assert!(!driven.run(Command::Redo));
    assert_eq!(driven.questions(), [""; 0]);
    assert!(driven.run(Command::Undo));
    assert_eq!(driven.questions(), undo_of(5));
    assert_eq!(driven.text(), ("1\n".to_owned(), false));
    assert_eq!(begin(&place, 5), "11111");
    release(&mut [&mut driven]);
    assert_eq!(driven.text(), ("one\n".to_owned(), true));
    assert_eq!(begin(&place, 5), "1oooo");
    assert_eq!(driven.records(), [(5, true)]);
    // The panel tells of the last one only.
    let status = driven.status();
    assert!(
        status.starts_with("Replacement undone in 5 files."),
        "{status}"
    );
    assert_eq!(driven.errors(), [""; 0]);
}

/// In the panel Redo means the replacing that was taken back last, also while
/// that waits for its turn.
#[test]
fn redo_in_the_panel_goes_by_the_last_undo_that_was_asked_for() {
    // The one of the first three files, then that of the others, and the other
    // way round. The first file is back in its tab only.
    for (names, records, files) in [
        (["0.txt", "3.txt"], [(3, true), (3, false)], "1oo111"),
        (["3.txt", "0.txt"], [(3, false), (3, true)], "1111oo"),
    ] {
        let place = ones("late-last", 3);
        let mut driven = Driven::new(&place);
        driven.replace_all("one", "1");
        for file in 3..6 {
            place.write(&format!("{file}.txt"), "one\n");
        }
        driven.replace_all("one", "1");
        assert_eq!(driven.records(), [(3, false), (3, false)]);
        driven.questions();
        close_at_once(&driven.workspace);
        hold_back(&mut driven);
        for name in names {
            driven.open_path(place.join(name));
            driven.workspace.keys = Keys::Text;
            assert!(driven.run(Command::Undo));
            assert_eq!(driven.questions(), undo_of(3));
        }
        assert_eq!(waiting(&driven), 1);
        driven.find_to_replace("one", "1");
        assert!(driven.run(Command::Redo));
        assert_eq!(driven.questions(), redo_of(3));
        release(&mut [&mut driven]);
        assert_eq!(driven.records(), records);
        assert_eq!(begin(&place, 6), files);
        assert_eq!(driven.errors(), [""; 0]);
    }
}

/// Of several steps that wait for the file of a tab the last one counts,
/// also one that was asked for in another tab.
#[test]
fn redo_in_a_tab_goes_by_the_last_step_of_its_file() {
    let files = [
        ("a.txt", "one two\n"),
        ("b.txt", "one\n"),
        ("c.txt", "one\n"),
        ("d.txt", "one\n"),
        ("e.txt", "two\n"),
        ("f.txt", "two\n"),
    ];
    let place = folder("late-both-steps", &files);
    let mut driven = Driven::new(&place);
    close_at_once(&driven.workspace);
    for name in ["a.txt", "b.txt"] {
        driven.open(&place, name);
    }
    for (query, text) in [("one", "1"), ("two", "2")] {
        driven.replace_all(query, text);
    }
    driven.questions();
    hold_back(&mut driven);
    for (name, query, count) in [("a.txt", "two", 3), ("b.txt", "one", 4)] {
        driven.go_to(name);
        assert!(driven.run(Command::Undo));
        let question = driven.questions().join("\n");
        assert!(question.contains(query), "{question}");
        assert!(question.contains(&format!("{count} files")), "{question}");
    }
    driven.go_to("a.txt");
    assert!(driven.run(Command::Redo));
    assert_eq!(driven.questions(), redo_of(4));
    release(&mut [&mut driven]);
    assert_eq!(driven.text().0, "1 two\n");
    assert_files(&place, &[("c.txt", "1\n"), ("e.txt", "two\n")]);
    assert_eq!(driven.records(), [(4, false), (3, true)]);
    assert_eq!(driven.errors(), [""; 0]);
}

#[test]
fn redo_stops_an_undo_that_still_writes() {
    let place = ones("late-redo", 5);
    let mut driven = Driven::new(&place);
    driven.open(&place, "0.txt");
    driven.replace_all("one", "1");
    driven.a_second_passes();
    driven.questions();
    driven.go_to("0.txt");
    hold_back(&mut driven);
    assert!(driven.run(Command::Undo));
    assert_eq!(driven.text(), ("one\n".to_owned(), true));
    write_first(&driven, &place, &["2.txt"]);
    assert_eq!(begin(&place, 5), "11o11");
    driven.questions();
    assert!(driven.run(Command::Redo));
    assert_eq!(driven.questions(), redo_of(5));
    release(&mut [&mut driven]);
    assert_eq!(driven.text(), ("1\n".to_owned(), false));
    assert_eq!(begin(&place, 5), "11111");
    // Undo means all of its files again.
    assert_eq!(driven.records(), [(5, false)]);
    assert!(driven.run(Command::Undo));
    assert_eq!(driven.questions(), undo_of(5));
    assert_eq!(begin(&place, 5), "1oooo");
    assert_eq!(driven.records(), [(5, true)]);
    assert_eq!(driven.errors(), [""; 0]);
}

/// A replacing that was stopped by an Undo that is refused stays with what it
/// did by then, and tells so.
#[test]
fn a_refused_undo_leaves_the_replacing_that_it_stopped() {
    let place = ones("late-refused", 5);
    let mut driven = Driven::new(&place);
    begin_replacing(&mut driven);
    write_first(&driven, &place, &["1.txt", "2.txt"]);
    place.write("1.txt", "somebody else\n");
    assert!(driven.run(Command::Undo));
    release(&mut [&mut driven]);
    assert_eq!(
        driven.errors(),
        ["The replacement cannot be undone because of this file:\n\
          \n\
          1.txt: changed since the search"]
    );
    assert_eq!(begin(&place, 5), "os1oo");
    assert_eq!(
        driven.status(),
        "2 matches replaced in 2 files. 3 matches in 3 files"
    );
    assert_eq!(driven.records(), [(2, false)]);
    // With the file as it was it goes, and there is nothing to bring back.
    place.write("1.txt", "1\n");
    driven.questions();
    assert!(driven.run(Command::Undo));
    assert_eq!(driven.questions(), undo_of(2));
    assert_eq!(begin(&place, 5), "ooooo");
    assert_eq!(driven.records(), [(0, false); 0]);
    assert_eq!(driven.errors(), [""; 0]);
}

/// An Undo that was stopped by a Redo that is refused is not done: it can be
/// asked for again and goes through the files that are left.
#[test]
fn a_refused_redo_leaves_the_undo_that_it_stopped() {
    let place = ones("late-refused-redo", 5);
    let mut driven = Driven::new(&place);
    driven.replace_all("one", "1");
    driven.questions();
    hold_back(&mut driven);
    assert!(driven.run(Command::Undo));
    write_first(&driven, &place, &["1.txt", "2.txt"]);
    place.write("1.txt", "somebody else\n");
    assert!(driven.run(Command::Redo));
    release(&mut [&mut driven]);
    assert_eq!(
        driven.errors(),
        ["The replacement cannot be repeated because of this file:\n\
          \n\
          1.txt: changed since the search"]
    );
    assert_eq!(begin(&place, 5), "1so11");
    assert_eq!(driven.records(), [(5, false)]);
    place.write("1.txt", "1\n");
    driven.questions();
    assert!(driven.run(Command::Undo));
    assert_eq!(driven.questions(), undo_of(5));
    assert_eq!(begin(&place, 5), "ooooo");
    assert_eq!(driven.records(), [(5, true)]);
    assert_eq!(driven.errors(), [""; 0]);
}

/// Tabs can show all files of a step but one by the time of the opposite
/// one, which still waits for its end.
#[test]
fn redo_waits_for_an_undo_whose_files_opened_meanwhile() {
    let place = ones("late-opened", 4);
    let mut driven = Driven::new(&place);
    driven.replace_all("one", "1");
    driven.questions();
    hold_back(&mut driven);
    assert!(driven.run(Command::Undo));
    for file in ["0.txt", "1.txt", "2.txt"] {
        driven.open_path(place.join(file));
        assert_eq!(driven.text(), ("one\n".to_owned(), false));
    }
    driven.workspace.keys = Keys::Text;
    assert!(driven.run(Command::Redo));
    release(&mut [&mut driven]);
    assert_eq!(driven.text(), ("1\n".to_owned(), true));
    assert_eq!(begin(&place, 4), "ooo1");
    assert_eq!(driven.records(), [(4, false)]);
    assert_eq!(driven.errors(), [""; 0]);
}

/// What a step stopped is told when that step is refused, and not with a
/// later one.
#[test]
fn what_was_stopped_is_told_once_at_the_most() {
    let place = ones("late-told-once", 5);
    let mut driven = Driven::new(&place);
    driven.replace_all("one", "1");
    hold_back(&mut driven);
    assert!(driven.run(Command::Undo));
    write_first(&driven, &place, &["1.txt", "2.txt"]);
    assert!(driven.run(Command::Redo));
    release(&mut [&mut driven]);
    assert_eq!(begin(&place, 5), "11111");
    place.write("3.txt", "somebody else\n");
    driven.run(Command::Undo);
    assert_eq!(driven.errors().len(), 1);
    assert_eq!(begin(&place, 5), "111s1");
    let status = driven.status();
    assert!(!status.contains("undone"), "{status}");
}

/// A file that stands in the way is found after the question when the look at
/// the files takes long. The step for the tab alone is offered in the tab
/// where it was asked for.
#[test]
fn a_late_refusal_offers_the_step_only_where_it_was_asked_for() {
    let refused = "The replacement cannot be undone because of this file:\n\
                   \n\
                   3.txt: changed since the search";
    for stays in [true, false] {
        let place = ones("late-offer", 5);
        let mut driven = Driven::new(&place);
        close_at_once(&driven.workspace);
        driven.open(&place, "0.txt");
        driven.open(&place, "1.txt");
        driven.replace_all("one", "1");
        driven.a_second_passes();
        driven.questions();
        place.write("3.txt", "somebody else\n");
        driven.go_to("0.txt");
        hold_back(&mut driven);
        assert!(driven.run(Command::Undo));
        assert_eq!(driven.questions(), undo_of(5));
        if !stays {
            driven.go_to("1.txt");
        }
        release(&mut [&mut driven]);
        assert_eq!(begin(&place, 5), "111s1");
        if stays {
            let offer = format!("Undo it in this tab only?\n\n{refused}");
            assert_eq!(driven.questions(), [offer]);
            assert_eq!(driven.errors(), [""; 0]);
            assert_eq!(driven.text(), ("one\n".to_owned(), true));
            assert_eq!(driven.records(), [(4, false)]);
        } else {
            assert_eq!(driven.questions(), [""; 0]);
            assert_eq!(driven.errors(), [refused]);
            for name in ["0.txt", "1.txt"] {
                driven.go_to(name);
                assert_eq!(driven.text(), ("1\n".to_owned(), false));
            }
            assert_eq!(driven.records(), [(5, false)]);
        }
    }
}

/// A step with one file on the disk at most does not wait for the replacing
/// in other files that is being written.
#[test]
fn a_small_step_waits_for_no_other_one() {
    let files = [
        ("a.txt", "one"),
        ("b.txt", "one"),
        ("c.txt", "two"),
        ("d.txt", "two"),
    ];
    let place = folder("late-small", &files);
    let (mut first, mut second) = two_windows(&place);
    second.open(&place, "a.txt");
    second.replace_all("one", "1");
    first.find_to_replace("two", "2");
    hold_back(&mut first);
    first.run(Command::ReplaceAll);
    second.go_to("a.txt");
    assert!(second.run(Command::Undo));
    assert_eq!(second.text().0, "one");
    assert_files(&place, &files[1..]);
    assert_eq!(second.records(), [(2, true), (0, false)]);
    release(&mut [&mut first, &mut second]);
    assert_files(&place, &[("c.txt", "2"), ("d.txt", "2")]);
    assert_eq!(first.status(), "2 matches replaced in 2 files.");
    // The new one is the last word on what was taken back in the folder.
    assert_eq!(second.records(), [(2, false)]);
}

/// Two replacings taken back and brought back again while the first of these
/// steps still looks at its files: the one in between never had its turn, and
/// nothing is left to do for it.
#[test]
fn a_step_that_is_taken_back_before_its_turn_is_none() {
    let place = ones("late-none", 4);
    let mut driven = Driven::new(&place);
    close_at_once(&driven.workspace);
    driven.open(&place, "0.txt");
    driven.replace_all("one", "two");
    driven.replace_all("two", "three");
    driven.a_second_passes();
    driven.go_to("0.txt");
    let numbers: Vec<u64> = {
        let editor = driven.workspace.editor.borrow();
        let records = editor.replacings.records.iter();
        records.map(|record| record.number).collect()
    };
    hold_back(&mut driven);
    for (which, action, waits) in [
        (1, Action::Undo, 0),
        (0, Action::Undo, 1),
        (0, Action::Redo, 0),
        (1, Action::Redo, 0),
    ] {
        let platform = &mut driven.platform;
        driven.workspace.put(numbers[which], action, None, platform);
        assert_eq!(waiting(&driven), waits, "{which}: {action:?}");
    }
    release(&mut [&mut driven]);
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(driven.text(), ("three\n".to_owned(), false));
    assert_eq!(begin(&place, 4), "tttt");
    assert_eq!(driven.records(), [(4, false), (4, false)]);
    // Both can still be taken back, one after the other.
    for text in ["two\n", "one\n"] {
        assert!(driven.run(Command::Undo));
        assert_eq!(driven.text().0, text);
    }
    assert_eq!(driven.errors(), [""; 0]);
}

/// The same asked for once more before its turn, as in the panel of another
/// window, is still to be done.
#[test]
fn a_step_that_is_asked_for_twice_is_done_once() {
    let place = ones("late-twice", 4);
    let mut driven = Driven::new(&place);
    close_at_once(&driven.workspace);
    driven.replace_all("one", "two");
    driven.replace_all("two", "three");
    let numbers: Vec<u64> = {
        let editor = driven.workspace.editor.borrow();
        let records = editor.replacings.records.iter();
        records.map(|record| record.number).collect()
    };
    hold_back(&mut driven);
    for (which, waits) in [(1, 0), (0, 1), (0, 1)] {
        let platform = &mut driven.platform;
        driven
            .workspace
            .put(numbers[which], Action::Undo, None, platform);
        assert_eq!(waiting(&driven), waits, "{which}");
    }
    release(&mut [&mut driven]);
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(begin(&place, 4), "oooo");
    assert_eq!(driven.records(), [(4, true), (4, true)]);
}

/// An Undo that came to a part of the files only, and the next one, which
/// waits for its turn: Redo in its place still brings those back.
#[test]
fn redo_in_the_place_of_an_undo_brings_back_what_an_earlier_one_took() {
    let place = ones("late-mixed", 4);
    let mut driven = Driven::new(&place);
    driven.replace_all("one", "1");
    driven.questions();
    hold_back(&mut driven);
    // Stopped by a Redo that is refused, it leaves one file as it was before.
    assert!(driven.run(Command::Undo));
    write_first(&driven, &place, &["1.txt", "2.txt"]);
    place.write("1.txt", "somebody else\n");
    assert!(driven.run(Command::Redo));
    release(&mut [&mut driven]);
    assert_eq!(driven.errors().len(), 1);
    place.write("1.txt", "1\n");
    assert_eq!(begin(&place, 4), "11o1");
    // Another replacing writes, behind which both of these wait.
    let number = driven.workspace.editor.borrow().replacings.records[0].number;
    for file in 4..7 {
        place.write(&format!("{file}.txt"), "new\n");
    }
    driven.find_to_replace("new", "2");
    close_at_once(&driven.workspace);
    hold_back(&mut driven);
    assert!(driven.run(Command::ReplaceAll));
    for action in [Action::Undo, Action::Redo] {
        let platform = &mut driven.platform;
        driven.workspace.put(number, action, None, platform);
        assert_eq!(waiting(&driven), 1, "{action:?}");
    }
    release(&mut [&mut driven]);
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(begin(&place, 7), "1111222");
}

/// A small step in a file whose earlier step has not begun yet waits behind
/// it.
#[test]
fn steps_come_in_the_order_in_which_they_were_asked_for() {
    let place = ones("late-order", 4);
    let mut driven = Driven::new(&place);
    close_at_once(&driven.workspace);
    driven.open(&place, "0.txt");
    driven.replace_all("one", "two");
    driven.find_to_replace("two", "three");
    // The first line of the list is that of the tab.
    assert!(driven.run(Command::ReplaceMatch));
    assert_eq!(driven.text().0, "three\n");
    driven.go_to("0.txt");
    driven.questions();
    hold_back(&mut driven);
    assert!(driven.run(Command::Undo));
    assert_eq!(driven.questions(), [""; 0]);
    assert!(driven.run(Command::Undo));
    assert!(driven.run(Command::Redo));
    assert_eq!(driven.questions().len(), 2);
    assert_eq!(driven.text().0, "two\n");
    assert!(driven.run(Command::Redo));
    assert_eq!(driven.questions(), [""; 0]);
    assert_eq!(driven.text().0, "two\n");
    release(&mut [&mut driven]);
    assert_eq!(driven.text().0, "three\n");
    assert_files(&place, &[("1.txt", "two\n"), ("3.txt", "two\n")]);
    assert_eq!(driven.records(), [(4, false), (1, false)]);
    assert_eq!(driven.errors(), [""; 0]);
}

/// The one file of a small step can be among those that are being written:
/// the look at it comes after that.
#[test]
fn a_small_step_sees_its_file_as_another_replacing_leaves_it() {
    let files = [
        ("a.txt", "one two\n"),
        ("b.txt", "two\n"),
        ("c.txt", "one\n"),
    ];
    let place = folder("late-shared", &files);
    let mut driven = Driven::new(&place);
    driven.open(&place, "c.txt");
    driven.replace_all("one", "1");
    driven.find_to_replace("two", "2");
    hold_back(&mut driven);
    assert!(driven.run(Command::ReplaceAll));
    driven.questions();
    driven.go_to("c.txt");
    assert!(driven.run(Command::Undo));
    let questions = driven.questions();
    assert_eq!(questions.len(), 1);
    assert!(questions[0].contains("a.txt: changed since the search"));
    assert_eq!(driven.text().0, "one\n");
    assert_files(&place, &[("a.txt", "1 2\n"), files[1]]);
    release(&mut [&mut driven]);
    assert_files(&place, &[("a.txt", "1 2\n"), ("b.txt", "2\n")]);
    assert_eq!(driven.errors(), [""; 0]);
}

/// A new replacing drops what was taken back in its folder at its beginning;
/// what is left of it is the step of the text in its tab.
#[test]
fn redo_in_a_tab_goes_alone_while_a_new_replacing_writes() {
    let files = [
        ("a.txt", "one"),
        ("b.txt", "one"),
        ("c.txt", "two"),
        ("d.txt", "two"),
    ];
    let place = folder("late-alone", &files);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.replace_all("one", "1");
    driven.go_to("a.txt");
    driven.run(Command::Undo);
    driven.find_to_replace("two", "2");
    hold_back(&mut driven);
    driven.run(Command::ReplaceAll);
    driven.questions();
    driven.go_to("a.txt");
    assert!(driven.run(Command::Redo));
    assert_eq!(driven.text().0, "1");
    assert_eq!(driven.questions(), [""; 0]);
    assert_files(&place, &files[1..]);
    release(&mut [&mut driven]);
    assert_files(&place, &[files[1], ("c.txt", "2"), ("d.txt", "2")]);
    assert_eq!(driven.records(), [(2, false)]);
}

#[test]
fn a_replacing_that_undo_waits_for_is_kept() {
    let files: Vec<(String, String)> = (0..=SEVERAL)
        .flat_map(|number| {
            ["a", "b", "c"].map(|name| (format!("{name}{number}.txt"), format!("w{number}w\n")))
        })
        .collect();
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    let place = folder("late-awaited", &files);
    let mut driven = Driven::new(&place);
    close_at_once(&driven.workspace);
    for number in 0..SEVERAL {
        driven.replace_all(&format!("w{number}w"), "x");
    }
    driven.find_to_replace(&format!("w{SEVERAL}w"), "x");
    hold_back(&mut driven);
    assert!(driven.run(Command::ReplaceAll));
    // The oldest one goes when the new one is there, unless it is to be taken
    // back.
    driven.open_path(place.join("a0.txt"));
    driven.workspace.keys = Keys::Text;
    assert!(driven.run(Command::Undo));
    release(&mut [&mut driven]);
    assert_files(&place, &[("b0.txt", "w0w\n"), ("c0.txt", "w0w\n")]);
    assert_files(&place, &[("a10.txt", "x\n"), ("c10.txt", "x\n")]);
    let mut expected = vec![(3, false); SEVERAL + 1];
    expected[0].1 = true;
    assert_eq!(driven.records(), expected);
    assert_eq!(driven.errors(), [""; 0]);
}
