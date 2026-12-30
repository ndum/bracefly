//! Tests of the steps of replacings that take their time with several
//! windows: which of them begins and ends a step, what each one shows, and
//! what comes of a window that is closed or gone meanwhile.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use super::MANY;
use super::late_tests::{
    begin, begin_replacing, hold_back, ones, undo_of, waiting, work, write_first,
};
use super::tests::{FILES, REPLACED, deliver, release, two_windows};
use crate::testing::{Held, turn};
use crate::ui::{App, Command, Event, Key, MouseAction};
use crate::workspace::Keys;
use crate::workspace::driven::{Driven, assert_files, close_at_once, folder};

#[test]
fn nothing_is_replaced_while_another_window_replaces() {
    let place = folder("late-second", &FILES);
    let (mut first, mut second) = two_windows(&place);
    second.find_to_replace("two", "2");
    begin_replacing(&mut first);
    second.send(&Event::Tick);
    for command in [Command::ReplaceAll, Command::ReplaceMatch] {
        assert!(!second.run(command));
    }
    assert_eq!(second.questions(), [""; 0]);
    assert_eq!(second.status(), "Replacing\u{2026}");
    assert_files(&place, &FILES);
    release(&mut [&mut first, &mut second]);
    assert_eq!(first.status(), "5 matches replaced in 3 files.");
    assert_eq!(second.status(), "1 match in 1 file");
    assert!(second.run(Command::ReplaceAll));
    assert_files(&place, &[REPLACED[0], ("other.txt", "2\n")]);
    assert_eq!(second.records(), [(3, false), (1, false)]);
}

/// Another window can begin a replacing while the question of this one is
/// open. This one waits for it as long as nobody notices, and replaces
/// nothing when that takes longer.
#[test]
fn a_replacing_waits_for_one_that_began_during_its_question() {
    let files = [
        ("a.txt", "one\n"),
        ("b.txt", "one\n"),
        ("c.txt", "two\n"),
        ("d.txt", "two\n"),
    ];
    for is_patient in [true, false] {
        let place = folder("late-during", &files);
        let (mut first, second) = two_windows(&place);
        if !is_patient {
            close_at_once(&first.workspace);
        }
        first.find_to_replace("one", "1");
        let second = Rc::new(RefCell::new(second));
        let other = Rc::clone(&second);
        first.platform.meanwhile = Some(Box::new(move || {
            let mut other = other.borrow_mut();
            other.find_to_replace("two", "2");
            hold_back(&mut other);
            assert!(other.run(Command::ReplaceAll));
        }));
        first.run(Command::ReplaceAll);
        assert_eq!(first.questions().len(), 1);
        let mut second = second.borrow_mut();
        let replaced = [("c.txt", "2\n"), ("d.txt", "2\n")];
        if is_patient {
            assert_files(&place, &[("a.txt", "1\n"), ("b.txt", "1\n")]);
            assert_files(&place, &replaced);
            assert_eq!(first.records(), [(2, false); 2]);
        } else {
            assert_files(&place, &files);
            assert_eq!(first.status(), "Replacing\u{2026}");
        }
        release(&mut [&mut first, &mut second]);
        assert_files(&place, &replaced);
        assert_eq!(second.status(), "2 matches replaced in 2 files.");
        let expected = if is_patient { 2 } else { 1 };
        assert_eq!(first.records().len(), expected);
        if !is_patient {
            assert_files(&place, &files[..2]);
            assert_eq!(first.status(), "2 matches in 2 files");
        }
    }
}

/// While the question about a small step is open, another window can begin to
/// write other files: the step goes on without them.
#[test]
fn a_question_that_is_answered_during_another_replacing_goes_on() {
    let files = [FILES[0], FILES[1], FILES[2], ("sub/d.txt", "two two\n")];
    for is_refused in [false, true] {
        let place = folder("late-question", &files);
        let (mut first, second) = two_windows(&place);
        first.open(&place, "a.txt");
        first.replace_all("one", "1");
        first.questions();
        if is_refused {
            place.write("b.txt", "somebody else\n");
        }
        let second = Rc::new(RefCell::new(second));
        let other = Rc::clone(&second);
        first.platform.meanwhile = Some(Box::new(move || {
            let mut other = other.borrow_mut();
            other.find_to_replace("two", "2");
            hold_back(&mut other);
            assert!(other.run(Command::ReplaceAll));
        }));
        first.go_to("a.txt");
        assert!(first.run(Command::Undo));
        assert_eq!(first.text().0, FILES[0].1);
        assert_files(&place, &files[2..]);
        let own = if is_refused { (1, false) } else { (2, true) };
        assert_eq!(first.records(), [own, (0, false)]);
        let mut second = second.borrow_mut();
        release(&mut [&mut first, &mut second]);
        assert_files(&place, &[("other.txt", "2\n"), ("sub/d.txt", "2 2\n")]);
        let status = second.status();
        assert!(
            status.starts_with("3 matches replaced in 2 files."),
            "{status}"
        );
        assert_eq!(second.errors(), [""; 0]);
    }
}

/// Both can have the question open at the same time.
#[test]
fn a_step_that_two_windows_ask_for_is_done_once() {
    let place = ones("late-both", 4);
    let (mut first, mut second) = two_windows(&place);
    close_at_once(&first.workspace);
    first.replace_all("one", "1");
    first.questions();
    for driven in [&mut first, &mut second] {
        driven.open_path(place.join("0.txt"));
        driven.workspace.keys = Keys::Text;
        hold_back(driven);
    }
    let second = Rc::new(RefCell::new(second));
    let other = Rc::clone(&second);
    first.platform.meanwhile = Some(Box::new(move || {
        assert!(other.borrow_mut().run(Command::Undo));
    }));
    assert!(first.run(Command::Undo));
    let mut second = second.borrow_mut();
    for driven in [&mut first, &mut *second] {
        assert_eq!(driven.questions(), undo_of(4));
        assert_eq!(waiting(driven), 0);
    }
    // The one that runs goes on.
    let running = {
        let replacings = &first.workspace.editor.borrow().replacings;
        let running = replacings.running.as_ref();
        running.map(|running| running.request.window)
    };
    assert_eq!(running, Some(second.workspace.id));
    release(&mut [&mut first, &mut second]);
    assert_eq!(first.text().0, "one\n");
    assert_eq!(begin(&place, 4), "1ooo");
    assert_eq!(first.records(), [(4, true)]);
}

#[test]
fn a_step_of_another_window_begins_there() {
    let place = ones("late-turn", 5);
    let (mut first, mut second) = two_windows(&place);
    close_at_once(&first.workspace);
    second.open(&place, "0.txt");
    let mut held = Held::new();
    first.platform.disk.hold(&held);
    begin_replacing(&mut first);
    let thread = first.platform.go_on();
    held.at();
    deliver(&mut [&mut first, &mut second]);
    assert_eq!(second.text().0, "1\n");
    assert!(second.run(Command::Undo));
    assert_eq!(second.questions(), undo_of(5));
    // The panel of the first window says what comes of its replacing.
    first.send(&Event::Tick);
    assert_eq!(first.status(), "Undoing the replacement\u{2026}");
    held.open();
    for event in thread.join().expect("the thread") {
        first.send(&event);
    }
    // The first window ended its own, and tells the other one that it is its
    // turn.
    assert_eq!(second.text().0, "1\n");
    let turn = (second.workspace.id, Event::Replaced);
    assert!(first.platform.posted.contains(&turn));
    deliver(&mut [&mut first, &mut second]);
    assert_eq!(second.text().0, "one\n");
    assert_eq!(begin(&place, 5), "ooooo");
    assert_eq!(first.questions(), [""; 0]);
    assert_eq!(first.status(), "5 matches in 5 files");
    for driven in [first, second] {
        assert_eq!(driven.records(), [(0, false); 0]);
        assert_eq!(driven.platform.errors, [""; 0]);
    }
}

/// The first window hears of its own small step only after the second one has
/// ended what was written before it.
#[test]
fn a_window_is_told_of_its_turn_behind_a_small_step() {
    let place = ones("late-behind", 4);
    for file in 4..7 {
        place.write(&format!("{file}.txt"), "six\n");
    }
    let (mut first, mut second) = two_windows(&place);
    close_at_once(&first.workspace);
    second.replace_all("six", "6");
    second.open_path(place.join("4.txt"));
    second.workspace.keys = Keys::Text;
    first.open(&place, "0.txt");
    first.replace_all("one", "two");
    first.find_to_replace("two", "three");
    assert!(first.run(Command::ReplaceMatch));
    first.go_to("0.txt");
    hold_back(&mut first);
    hold_back(&mut second);
    for command in [Command::Undo, Command::Undo, Command::Redo, Command::Redo] {
        assert!(first.run(command));
    }
    assert!(second.run(Command::Undo));
    // The look at the files, and then what is written.
    for event in work(&mut first) {
        first.send(&event);
    }
    let written = work(&mut first);
    assert!(written.contains(&Event::Replaced));
    for (window, event) in std::mem::take(&mut first.platform.posted) {
        assert_eq!(window, second.workspace.id);
        second.send(&event);
    }
    assert_eq!(
        (first.text().0, second.text().0),
        ("two\n".into(), "6\n".into())
    );
    for event in written {
        first.send(&event);
    }
    assert_eq!(first.text().0, "three\n");
    release(&mut [&mut first, &mut second]);
    assert_eq!(second.text().0, "six\n");
    assert_files(&place, &[("1.txt", "two\n"), ("5.txt", "six\n")]);
    assert_eq!(first.records(), [(3, true), (4, false), (1, false)]);
    for driven in [first, second] {
        assert_eq!(driven.platform.errors, [""; 0]);
    }
}

/// Another window can hear of an event first. It does not decide on the
/// step.
#[test]
fn what_comes_of_a_look_is_asked_where_the_step_was() {
    let place = ones("late-own", 4);
    let (mut first, mut second) = two_windows(&place);
    close_at_once(&first.workspace);
    first.replace_all("one", "1");
    first.questions();
    place.write("3.txt", "somebody else\n");
    second.open_path(place.join("0.txt"));
    second.workspace.keys = Keys::Text;
    hold_back(&mut second);
    assert!(second.run(Command::Undo));
    assert_eq!(second.questions(), undo_of(4));
    let events = work(&mut second);
    first.send(&Event::Tick);
    assert_eq!(
        (first.questions(), first.errors()),
        (Vec::new(), Vec::new())
    );
    for event in events {
        second.send(&event);
    }
    let questions = second.questions();
    assert_eq!(questions.len(), 1);
    assert!(questions[0].contains("3.txt: changed since the search"));
    assert_eq!(second.text().0, "one\n");
    assert_eq!(begin(&place, 4), "111s");
}

#[test]
fn every_open_panel_says_how_far_many_files_are() {
    let place = folder("late-percent", &[]);
    for file in 0..=MANY {
        let folder = if file < 50 { "a" } else { "b" };
        place.write(&format!("{folder}/{file}.txt"), "one\n");
    }
    let (mut first, mut second) = two_windows(&place);
    second.run(Command::FindInFolder);
    first.find_to_replace("one", "1");
    hold_back(&mut first);
    first.run(Command::ReplaceAll);
    assert_eq!(first.status(), "Replacing\u{2026} 0%");
    // The other window is told at once.
    second.platform.wake = None;
    assert!(second.workspace.replacing_wait().is_none());
    deliver(&mut [&mut first, &mut second]);
    write_first(&first, &place, &["a"]);
    // Both look again in a moment.
    let soon = Duration::from_millis(100);
    for driven in [&mut first, &mut second] {
        assert!(driven.platform.wake.is_some_and(|wake| wake <= soon));
        assert!(driven.send(&Event::Tick));
        assert_eq!(driven.status(), "Replacing\u{2026} 49%");
        assert!(!driven.send(&Event::Tick));
    }
    release(&mut [&mut first, &mut second]);
    assert_eq!(first.status(), "101 matches replaced in 101 files.");
    assert_eq!(second.status(), "");
    for driven in [&first, &second] {
        assert!(driven.workspace.replacing_wait().is_none());
    }
    // Undo is as far as its own files.
    hold_back(&mut first);
    first.run(Command::Undo);
    write_first(&first, &place, &["b"]);
    first.send(&Event::Tick);
    assert_eq!(first.status(), "Undoing the replacement\u{2026} 50%");
    release(&mut [&mut first, &mut second]);
    // The look before that has none.
    close_at_once(&first.workspace);
    hold_back(&mut first);
    first.run(Command::Redo);
    assert_eq!(first.status(), "Replacing\u{2026}");
    first.send(&Event::Tick);
    assert_eq!(first.status(), "Replacing\u{2026}");
    release(&mut [&mut first, &mut second]);
}

/// A closed panel says nothing of it.
#[test]
fn a_window_without_a_panel_is_not_drawn_anew() {
    let place = ones("late-closed", 4);
    let (mut first, mut second) = two_windows(&place);
    close_at_once(&first.workspace);
    begin_replacing(&mut first);
    assert!(!second.send(&Event::Replaced));
    release(&mut [&mut first, &mut second]);
    assert_eq!(begin(&place, 4), "1111");
}

#[test]
fn a_window_closes_once_its_files_are_there() {
    let place = ones("late-closing", 5);
    let mut driven = Driven::new(&place);
    close_at_once(&driven.workspace);
    begin_replacing(&mut driven);
    // The panel, which was shut, says why the window stays.
    let says_so = |driven: &mut Driven| {
        let rows = driven.rows_shown();
        let says = |row: &String| {
            row.starts_with("Replacing\u{2026}") || row.contains("after the replacement\u{2026}")
        };
        rows.iter().any(says)
    };
    assert!(says_so(&mut driven));
    driven.key(Key::Escape);
    assert!(!says_so(&mut driven));
    assert!(!driven.workspace.close_requested(&mut driven.platform));
    assert!(says_so(&mut driven));
    let status = "The window will close after the replacement\u{2026}";
    assert_eq!(driven.status(), status);
    assert_eq!(driven.platform.wake, Some(Duration::ZERO));
    // What still comes of the way to the close button does not keep it.
    driven.send(&turn(1.0, 500.0, 300.0));
    driven.mouse(MouseAction::Release, 990.0, 5.0);
    driven.send(&Event::Focus(false));
    driven.send(&Event::Tick);
    assert_eq!(driven.status(), status);
    assert!(!driven.platform.closed_window);
    release(&mut [&mut driven]);
    assert_eq!(begin(&place, 5), "11111");
    assert!(driven.platform.closed_window);
    assert!(driven.workspace.close_requested(&mut driven.platform));
    assert_eq!(driven.errors(), [""; 0]);
}

/// So does its folder, and the window stays.
#[test]
fn a_folder_closes_once_its_files_are_there() {
    let place = ones("late-folder", 5);
    let mut driven = Driven::new(&place);
    close_at_once(&driven.workspace);
    begin_replacing(&mut driven);
    driven.key(Key::Escape);
    let status = "The folder will close after the replacement\u{2026}";
    driven.run(Command::CloseFolder);
    assert_eq!(driven.status(), status);
    assert!(driven.workspace.tree.is_some());
    // Whoever goes on working keeps it, and can ask for it again.
    driven.typed("x");
    assert_eq!(driven.status(), "Replacing\u{2026}");
    driven.run(Command::CloseFolder);
    assert_eq!(driven.status(), status);
    release(&mut [&mut driven]);
    assert_eq!(begin(&place, 5), "11111");
    assert!(driven.workspace.tree.is_none());
    assert!(!driven.platform.closed_window);
    assert_eq!(driven.errors(), [""; 0]);
}

/// It also stays for what it asked for and what has not begun yet.
#[test]
fn a_window_closes_after_its_steps_that_wait() {
    let place = ones("late-waits", 4);
    for file in 4..7 {
        place.write(&format!("{file}.txt"), "six\n");
    }
    let (mut first, mut second) = two_windows(&place);
    close_at_once(&first.workspace);
    first.replace_all("one", "1");
    second.find_to_replace("six", "6");
    hold_back(&mut second);
    assert!(second.run(Command::ReplaceAll));
    assert!(first.run(Command::Undo));
    assert_eq!(waiting(&first), 1);
    assert!(!first.workspace.close_requested(&mut first.platform));
    let status = "The window will close after the undo\u{2026}";
    assert_eq!(first.status(), status);
    release(&mut [&mut first, &mut second]);
    assert_eq!(begin(&place, 4), "oooo");
    assert_files(&place, &[("4.txt", "6\n"), ("6.txt", "6\n")]);
    assert!(first.platform.closed_window);
}

#[test]
fn whoever_goes_on_working_keeps_the_window() {
    let place = ones("late-kept", 5);
    let mut driven = Driven::new(&place);
    close_at_once(&driven.workspace);
    begin_replacing(&mut driven);
    assert!(!driven.workspace.close_requested(&mut driven.platform));
    driven.typed("x");
    assert_eq!(driven.status(), "Replacing\u{2026}");
    release(&mut [&mut driven]);
    assert_eq!(begin(&place, 5), "11111");
    assert!(!driven.platform.closed_window);
}

#[test]
fn a_window_closes_without_the_files_of_another_one() {
    let place = folder("late-other", &FILES);
    let (mut first, mut second) = two_windows(&place);
    second.open(&place, "a.txt");
    begin_replacing(&mut first);
    // It only saves its tab.
    assert!(second.workspace.close_requested(&mut second.platform));
    assert_eq!(second.records(), [(0, false)]);
    assert_files(&place, &[REPLACED[0], FILES[1], FILES[3]]);
    release(&mut [&mut first, &mut second]);
    assert_files(&place, &REPLACED);
}

#[test]
fn a_window_that_closes_tells_what_another_one_ended() {
    let place = folder("late-told", &FILES);
    let (mut first, mut second) = two_windows(&place);
    begin_replacing(&mut first);
    place.write("b.txt", "somebody else\n");
    // The second window comes first after the end of the files.
    for task in first.platform.held.take().expect("the writes") {
        task();
    }
    second.send(&Event::Tick);
    assert_eq!(first.errors(), [""; 0]);
    assert!(first.workspace.close_requested(&mut first.platform));
    assert_eq!(
        first.errors(),
        ["Nothing was replaced in 1 file:\n\
          \n\
          b.txt: changed since the search"]
    );
    let editor = second.workspace.editor.borrow();
    assert!(editor.replacings.reports.is_empty());
}

/// Quit waits for the files of every window, and ends then unless somebody
/// goes on working in any of them.
#[test]
fn quit_waits_for_the_files_of_every_window() {
    for goes_on in [false, true] {
        let place = ones("late-quit", 5);
        let (mut first, mut second) = two_windows(&place);
        close_at_once(&first.workspace);
        first.open(&place, "0.txt");
        begin_replacing(&mut second);
        first.run(Command::Quit);
        // A newer version waits for the end, too, and is to start then.
        first.workspace.editor.borrow_mut().updates.starts_again = true;
        assert!(std::mem::take(&mut first.platform.quit));
        assert!(first.workspace.close_requested(&mut first.platform));
        assert!(!second.workspace.close_requested(&mut second.platform));
        let status = "The window will close after the replacement\u{2026}";
        assert_eq!(second.status(), status);
        // The session goes on as if nobody had wanted to quit.
        assert!(!first.workspace.editor.borrow().quitting);
        if goes_on {
            first.typed("x");
            assert_eq!(second.status(), "Replacing\u{2026}");
        }
        release(&mut [&mut first, &mut second]);
        assert_eq!(second.platform.quit, !goes_on);
        let editor = first.workspace.editor.borrow();
        assert_eq!(editor.quitting, !goes_on);
        assert_eq!(editor.updates.starts_again, !goes_on);
        drop(editor);
        assert!(!second.platform.closed_window);
        assert!(second.workspace.close_requested(&mut second.platform));
    }
}

#[test]
fn a_session_ends_after_the_files_are_written() {
    let place = ones("late-session", 5);
    let mut driven = Driven::new(&place);
    close_at_once(&driven.workspace);
    begin_replacing(&mut driven);
    assert!(driven.workspace.may_session_end(&mut driven.platform));
    assert_eq!(begin(&place, 5), "11111");
}

/// The look at files of a window that is gone holds up nobody, and whoever
/// waits behind it is told.
#[test]
fn what_a_window_asked_for_goes_with_it() {
    let files = [
        ("a.txt", "one\n"),
        ("b.txt", "one\n"),
        ("c.txt", "one\n"),
        ("d.txt", "two\n"),
        ("e.txt", "two\n"),
        ("f.txt", "two\n"),
    ];
    let place = folder("late-gone", &files);
    let (mut first, mut second) = two_windows(&place);
    close_at_once(&first.workspace);
    for (query, text) in [("one", "1"), ("two", "2")] {
        first.replace_all(query, text);
    }
    second.open_path(place.join("a.txt"));
    first.open_path(place.join("d.txt"));
    for driven in [&mut first, &mut second] {
        hold_back(driven);
        driven.workspace.keys = Keys::Text;
    }
    // The second one has its files looked at, and the first one waits. Of
    // what it asks for only the last is still to come.
    assert!(second.run(Command::Undo));
    for (command, waits) in [(Command::Undo, 1), (Command::Redo, 0), (Command::Undo, 1)] {
        assert!(first.run(command));
        assert_eq!(waiting(&first), waits, "{command:?}");
    }
    second.workspace.closed(&mut second.platform);
    let turn = (first.workspace.id, Event::Replaced);
    assert!(second.platform.posted.contains(&turn));
    // From now on nobody tells it anything.
    first.platform.posted.clear();
    second.platform.held = None;
    first.send(&Event::Replaced);
    release(&mut [&mut first]);
    assert_eq!(first.text().0, "two\n");
    assert_files(
        &place,
        &[("b.txt", "1\n"), ("e.txt", "two\n"), ("f.txt", "two\n")],
    );
    assert_eq!(first.records(), [(3, false), (3, true)]);
}

/// What had not begun never begins.
#[test]
fn a_step_that_waits_goes_with_its_window() {
    let place = ones("late-gone-waiting", 3);
    for file in 3..6 {
        place.write(&format!("{file}.txt"), "six\n");
    }
    let (mut first, mut second) = two_windows(&place);
    close_at_once(&first.workspace);
    first.replace_all("one", "1");
    first.find_to_replace("six", "6");
    hold_back(&mut first);
    assert!(first.run(Command::ReplaceAll));
    second.open_path(place.join("0.txt"));
    second.workspace.keys = Keys::Text;
    assert!(second.run(Command::Undo));
    assert_eq!(waiting(&second), 1);
    second.workspace.closed(&mut second.platform);
    first.platform.posted.clear();
    release(&mut [&mut first]);
    assert_eq!(begin(&place, 6), "111666");
    assert!(!first.workspace.editor.borrow().replacings.is_busy());
    assert_eq!(first.errors(), [""; 0]);
}

/// A small step sees at once what stands in its way, also while such a look
/// has not ended.
#[test]
fn a_small_step_passes_the_look_of_a_window_that_is_gone() {
    let place = ones("late-gone-look", 4);
    for file in 4..6 {
        place.write(&format!("{file}.txt"), "six\n");
    }
    let (mut first, mut second) = two_windows(&place);
    close_at_once(&first.workspace);
    first.open(&place, "4.txt");
    for (query, text) in [("one", "1"), ("six", "6")] {
        first.replace_all(query, text);
    }
    first.questions();
    place.write("5.txt", "somebody else\n");
    second.open_path(place.join("0.txt"));
    second.workspace.keys = Keys::Text;
    hold_back(&mut second);
    assert!(second.run(Command::Undo));
    second.workspace.closed(&mut second.platform);
    first.platform.posted.clear();
    first.go_to("4.txt");
    assert!(first.run(Command::Undo));
    let questions = first.questions();
    assert_eq!(questions.len(), 1, "{questions:?}");
    assert!(questions[0].contains("5.txt: changed since the search"));
    assert_eq!(first.text().0, "six\n");
}

#[test]
fn a_step_that_went_with_its_window_can_be_asked_for_again() {
    let place = ones("late-again", 4);
    let (mut first, mut second) = two_windows(&place);
    close_at_once(&first.workspace);
    first.replace_all("one", "1");
    first.questions();
    for driven in [&mut first, &mut second] {
        driven.open_path(place.join("0.txt"));
        driven.workspace.keys = Keys::Text;
        hold_back(driven);
    }
    assert!(second.run(Command::Undo));
    // It is on its way and not asked for twice.
    first.run(Command::Undo);
    assert_eq!(first.questions(), [""; 0]);
    second.workspace.closed(&mut second.platform);
    first.platform.posted.clear();
    assert!(first.run(Command::Undo));
    assert_eq!(first.questions(), undo_of(4));
    // Nobody hears of the end of the look that the other window began.
    for task in second.platform.held.take().into_iter().flatten() {
        task();
    }
    first.send(&Event::Tick);
    release(&mut [&mut first]);
    assert_eq!(first.text().0, "one\n");
    assert_eq!(begin(&place, 4), "1ooo");
    assert_eq!(first.records(), [(4, true)]);
    assert_eq!(first.errors(), [""; 0]);
}
