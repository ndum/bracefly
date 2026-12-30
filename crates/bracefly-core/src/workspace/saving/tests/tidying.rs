//! Tests of what a save tidies where `.editorconfig` asks for it, over a whole
//! window: every way to save, the texts that stay as they are, what the user
//! goes on with, and the files that begin.

use std::rc::Rc;

use super::{bytes, opened};
use crate::encoding::Encoding;
use crate::file::{LineEnding, WriteError};
use crate::testing::Place;
use crate::ui::{App, Command, Event, Key, Language};
use crate::workspace::document::Document;
use crate::workspace::driven::{Driven, FILE, assert_files, folder, started};
use crate::workspace::{Keys, Workspace};

/// Conventions that ask for a tidy text.
const TIDY: &str = "[*]\ntrim_trailing_whitespace = true\ninsert_final_newline = true\n";

/// A window with the folder of the test `test`, whose conventions ask for a
/// tidy text; its file `a.txt` with `text` is open.
fn tidy(test: &str, text: &str) -> (Place, Driven) {
    let files = [("a.txt", text), (".editorconfig", TIDY)];
    let place = folder(&format!("tidy-{test}"), &files);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    (place, driven)
}

impl Driven {
    /// Leaves two blanks at the end of the line with the cursor and types
    /// `text` at the end of the next one.
    fn leave_blanks(&mut self, text: &str) {
        self.key(Key::End);
        self.typed("  ");
        self.key(Key::Down);
        self.key(Key::End);
        self.typed(text);
    }

    /// The byte of the active tab's cursor.
    fn cursor(&self) -> usize {
        self.workspace.active_view().expect("a tab").cursor
    }
}

/// A way to save the active tab, with its name.
type Save = (&'static str, fn(&mut Driven));

#[test]
fn every_save_tidies_the_text() {
    let saves: [Save; 3] = [
        ("pause", Driven::a_second_passes),
        ("command", |driven| {
            driven.run(Command::Save);
        }),
        ("focus", |driven| {
            driven.send(&Event::Focus(false));
        }),
    ];
    for (name, save) in saves {
        let (place, mut driven) = tidy("saves", "one\ntwo");
        driven.leave_blanks("x");
        assert_eq!(driven.whole_text(), "one  \ntwox", "{name}");
        save(&mut driven);
        assert_eq!(bytes(&place, "a.txt"), b"one\ntwox\n", "{name}");
        assert_eq!(driven.whole_text(), "one\ntwox\n");
        assert_eq!(driven.file_state(), ("a.txt".to_owned(), false));
        // The cursor stays where it is, and only a command ends the word that
        // is typed.
        driven.typed("y");
        assert_eq!(driven.whole_text(), "one\ntwoxy\n");
        driven.run(Command::Undo);
        if name == "command" {
            assert_eq!(driven.whole_text(), "one\ntwox\n");
            driven.run(Command::Undo);
        }
        assert_eq!(driven.whole_text(), "one  \ntwo");
        driven.run(Command::Undo);
        assert_eq!(driven.whole_text(), "one\ntwo");
        assert!(!driven.workspace.active_view().expect("a tab").can_undo());
        while driven.run(Command::Redo) {}
        assert_eq!(driven.whole_text(), "one\ntwoxy\n");
    }
    // Closing writes a tidy file, too.
    for is_window in [false, true] {
        let (place, mut driven) = tidy("closes", "one\ntwo");
        driven.leave_blanks("x");
        if is_window {
            assert!(driven.workspace.close_requested(&mut driven.platform));
        } else {
            driven.run(Command::CloseTab);
            assert!(driven.workspace.tabs.is_empty());
        }
        assert_eq!(bytes(&place, "a.txt"), b"one\ntwox\n");
        assert!(driven.platform.asked.is_empty());
    }
}

#[test]
fn the_window_shows_at_once_what_a_save_tidied() {
    let place = folder(
        "tidy-draws",
        &[("a.txt", "one\ntwo"), (".editorconfig", TIDY)],
    );
    // The pause ends when the test says so, and not because a machine is slow.
    place.write(FILE, "auto_save_delay = 60\n");
    let mut windows = started(&place, None, &[place.join("a.txt")], Language::English);
    let mut driven = windows.remove(0);
    driven.workspace.follow_readings();
    driven.leave_blanks("x");
    // The writing itself still waits, and the text is tidy already.
    driven.platform.held = Some(Vec::new());
    assert!(!driven.send(&Event::Tick));
    crate::workspace::tests::pause_passes(&mut driven.workspace);
    assert!(driven.send(&Event::Tick));
    assert_eq!(driven.whole_text(), "one\ntwox\n");
    assert!(driven.file_state().1);
    assert!(!driven.send(&Event::Tick));
    // What is typed in the meantime is not in that file.
    driven.typed("y");
    assert_eq!(driven.release(), 1);
    assert_eq!(bytes(&place, "a.txt"), b"one\ntwox\n");
    assert_eq!(driven.file_state(), ("a.txt".to_owned(), true));
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"one\ntwoxy\n");
    // Save shows it as well, and without anything to do the window stays as
    // it is.
    driven.typed("  ");
    driven.key(Key::Up);
    driven.platform.held = Some(Vec::new());
    assert!(driven.run(Command::Save));
    assert_eq!(driven.whole_text(), "one\ntwoxy\n");
    driven.release();
    assert!(!driven.run(Command::Save));
}

#[test]
fn a_line_is_tidied_once_the_cursor_left_it() {
    let (place, mut driven) = tidy("leaves", "one\ntwo\nold  \n");
    driven.key(Key::End);
    driven.typed("  ");
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"one  \ntwo\nold  \n");
    driven.typed("x");
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"one  x\ntwo\nold  \n");
    driven.typed(" ");
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"one  x \ntwo\nold  \n");
    driven.key(Key::Down);
    driven.typed("y");
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"one  x\ntwoy\nold  \n");
}

#[test]
fn the_cursor_of_another_window_keeps_its_line() {
    let (place, mut first) = tidy("windows", "one\ntwo\nsix\n");
    let editor = Rc::clone(&first.workspace.editor);
    let mut second = Driven::of(Workspace::with_editor(editor));
    second.open(&place, "a.txt");
    second.send(&Event::Tick);
    first.leave_blanks("  ");
    first.key(Key::Down);
    first.typed("x");
    second.send(&Event::TextsChanged);
    second.key(Key::Down);
    second.key(Key::End);
    assert_eq!(second.whole_text(), "one  \ntwo  \nsixx\n");
    assert_eq!(second.cursor(), 11);
    // The first window saves; the other one learns of the tidy text.
    first.platform.posted.clear();
    first.a_second_passes();
    let told = (second.workspace.id, Event::TextsChanged);
    assert!(first.platform.posted.contains(&told));
    assert!(second.send(&Event::TextsChanged));
    assert_eq!(bytes(&place, "a.txt"), b"one\ntwo  \nsixx\n");
    assert_eq!(second.cursor(), 9);
    second.typed("y");
    first.typed("z");
    assert_eq!(first.whole_text(), "one\ntwo  y\nsixxz\n");
    // With the cursor gone, in whichever window, the line goes like others.
    second.key(Key::Backspace);
    second.key(Key::Up);
    first.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"one\ntwo\nsixxz\n");
}

#[test]
fn every_cursor_of_another_window_keeps_its_line() {
    let (place, mut first) = tidy("cursors", "one\ntwo\nsix\nten\n");
    let editor = Rc::clone(&first.workspace.editor);
    let mut second = Driven::of(Workspace::with_editor(editor));
    second.open(&place, "a.txt");
    second.key(Key::Down);
    second.run(Command::AddCursorBelow);
    // The lines move away from where the two cursors were.
    first.typed("long ");
    first.leave_blanks("  ");
    first.key(Key::Down);
    first.leave_blanks("x");
    first.a_second_passes();
    let text = b"long one\ntwo  \nsix  \ntenx\n";
    assert_eq!(bytes(&place, "a.txt"), text);
    // Save As leaves them alone, too.
    first.will_name(&place, "b.txt");
    first.run(Command::SaveAs);
    assert_eq!(bytes(&place, "b.txt"), text);
}

#[test]
fn what_was_undone_while_a_write_ran_is_written_as_it_was() {
    for closes in [true, false] {
        let (place, mut driven) = tidy("undone", "one\ntwo");
        driven.platform.held = Some(Vec::new());
        driven.typed("x");
        driven.a_second_passes();
        assert_eq!(driven.whole_text(), "xone\ntwo\n");
        driven.run(Command::Undo);
        assert_eq!(driven.file_state(), ("a.txt".to_owned(), false));
        if closes {
            let writes = driven.platform.go_on();
            driven.run(Command::CloseTab);
            assert!(driven.workspace.tabs.is_empty());
            writes.join().expect("no panic");
        } else {
            driven.release();
            driven.a_second_passes();
        }
        assert_eq!(bytes(&place, "a.txt"), b"one\ntwo");
        if closes {
            continue;
        }
        // The next change is tidied like any other.
        driven.typed("y");
        driven.a_second_passes();
        assert_eq!(bytes(&place, "a.txt"), b"yone\ntwo\n");
    }
}

#[test]
fn what_is_typed_while_a_write_runs_is_tidied_by_the_next_one() {
    let (place, mut driven) = tidy("running", "one\ntwo\n");
    driven.platform.held = Some(Vec::new());
    driven.typed("x");
    driven.a_second_passes();
    driven.leave_blanks("y");
    driven.run(Command::Save);
    // The next write waits, and the text with it: the cursor can still go
    // back to the blanks.
    assert_eq!(driven.whole_text(), "xone  \ntwoy\n");
    let mut texts = Vec::new();
    for _ in 0..2 {
        let writes = driven.platform.held.replace(Vec::new());
        for write in writes.expect("a write") {
            let event = write().expect("its end");
            texts.push(bytes(&place, "a.txt"));
            driven.send(&event);
        }
        assert_eq!(driven.whole_text(), "xone\ntwoy\n");
    }
    assert_eq!(texts, [&b"xone\ntwo\n"[..], b"xone\ntwoy\n"]);
    assert_eq!(driven.file_state(), ("a.txt".to_owned(), false));
}

#[test]
fn a_replacing_in_the_folder_leaves_the_texts_as_they_are() {
    let files = [
        ("a.txt", "one x\nend"),
        ("b.txt", "two x\nend"),
        (".editorconfig", TIDY),
    ];
    let place = folder("tidy-replacing", &files);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.find_to_replace("x", "");
    assert!(driven.run(Command::ReplaceAll));
    driven.a_second_passes();
    let replaced = [("a.txt", "one \nend"), ("b.txt", "two \nend")];
    assert_files(&place, &replaced);
    // So it can be taken back and brought back in all of them.
    driven.run(Command::Undo);
    driven.a_second_passes();
    assert_files(&place, &files);
    driven.run(Command::Redo);
    driven.a_second_passes();
    assert_files(&place, &replaced);
    assert_eq!(driven.errors(), [""; 0]);
    // The next change of the user is another matter.
    driven.workspace.keys = Keys::Text;
    driven.run(Command::ScrollToEnd);
    driven.key(Key::Down);
    driven.key(Key::End);
    driven.typed("y");
    driven.a_second_passes();
    assert_files(&place, &[("a.txt", "one\nendy\n"), replaced[1]]);
    driven.run(Command::Undo);
    driven.a_second_passes();
    assert_files(&place, &replaced);
    driven.run(Command::Undo);
    driven.a_second_passes();
    assert_files(&place, &files);
    assert_eq!(driven.errors(), [""; 0]);
}

#[test]
fn a_save_that_fails_leaves_the_text_tidy_and_unsaved() {
    let (place, mut driven) = tidy("fails", "one\ntwo");
    driven.leave_blanks("x");
    driven.platform.disk.set_full(true);
    driven.run(Command::Save);
    assert!(driven.workspace.tabs[0].doc().is_stuck());
    assert_eq!(driven.whole_text(), "one\ntwox\n");
    assert!(driven.file_state().1);
    driven.platform.disk.set_full(false);
    driven.run(Command::Save);
    assert_eq!(bytes(&place, "a.txt"), b"one\ntwox\n");
    assert!(!driven.file_state().1);
    // A character that the encoding lacks stops the save, not the tidying.
    let (place, mut driven) = opened("tidy-lacks", "b.txt", b"Gr\xF6sse\ntwo");
    place.write(".editorconfig", TIDY);
    driven.send(&Event::FilesChanged);
    driven.leave_blanks("\u{3A9}");
    driven.a_second_passes();
    let failure = driven.workspace.tabs[0].doc().failure.clone();
    assert!(matches!(failure, Some(WriteError::Lacking(_))));
    assert_eq!(bytes(&place, "b.txt"), b"Gr\xF6sse\ntwo");
    driven.key(Key::Backspace);
    driven.typed("x");
    driven.a_second_passes();
    assert_eq!(bytes(&place, "b.txt"), b"Gr\xF6sse\ntwox\n");
}

#[test]
fn another_program_changes_what_counts_as_opened() {
    let (place, mut driven) = tidy("outside", "one\ntwo\n");
    place.write("a.txt", "one  \ntwo\nmore  \n");
    driven.send(&Event::FilesChanged);
    driven.key(Key::Down);
    driven.leave_blanks("x");
    driven.a_second_passes();
    // The blanks of the other program stay, and the user's go; the cursor
    // is behind the third line's.
    assert_eq!(bytes(&place, "a.txt"), b"one  \ntwo\nmore  x\n");
    // Conventions that change count from the next save on.
    place.write(".editorconfig", "root = true\n");
    driven.send(&Event::FilesChanged);
    driven.run(Command::ScrollToStart);
    driven.to_start();
    driven.leave_blanks("y");
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"one    \ntwoy\nmore  x\n");
    place.write(".editorconfig", TIDY);
    driven.send(&Event::FilesChanged);
    driven.typed("z");
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"one\ntwoyz\nmore  x\n");
}

#[test]
fn undo_in_a_field_of_the_bar_sees_past_a_save() {
    let (place, mut driven) = tidy("field", "x\none x\nx\n");
    driven.run(Command::Replace);
    driven.typed("x");
    driven.key(Key::Tab);
    driven.run(Command::ReplaceAll);
    assert_eq!(driven.whole_text(), "\none \n\n");
    driven.a_second_passes();
    assert_eq!(driven.whole_text(), "\none\n\n");
    assert_eq!(bytes(&place, "a.txt"), b"\none\n\n");
    // Undo in the field takes the replacing back, with what the save did,
    // and not the typing in the field.
    driven.run(Command::Undo);
    assert_eq!(driven.whole_text(), "x\none x\nx\n");
    driven.run(Command::Redo);
    assert_eq!(driven.whole_text(), "\none\n\n");
    driven.a_second_passes();
    driven.run(Command::Undo);
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"x\none x\nx\n");
    // One after a save counts with the one before it.
    for text in ["\none x\nx\n", "\none\nx\n", "\none\n\n"] {
        driven.run(Command::ReplaceMatch);
        driven.a_second_passes();
        assert_eq!(driven.whole_text(), text);
    }
    for text in ["\none\nx\n", "\none x\nx\n", "x\none x\nx\n"] {
        driven.run(Command::Undo);
        assert_eq!(driven.whole_text(), text);
    }
}

#[test]
fn an_empty_match_that_was_replaced_is_done_over_a_save() {
    let replaced = |test: &str| {
        let (place, mut driven) = tidy(test, "a\nb");
        place.write(".editorconfig", "[*]\ntrim_trailing_whitespace = true\n");
        driven.send(&Event::FilesChanged);
        driven.run(Command::Replace);
        driven.run(Command::ToggleRegex);
        driven.typed("$");
        driven.key(Key::Tab);
        driven.typed(" ");
        for _ in 0..2 {
            driven.run(Command::ReplaceMatch);
        }
        assert_eq!(driven.whole_text(), "a \nb ");
        (place, driven)
    };
    let (_place, mut driven) = replaced("empty-match");
    // The save takes the blank of the first line, before the cursor. The end
    // of the text still matches, but it is done: the next press goes to the
    // top and changes nothing.
    driven.a_second_passes();
    assert_eq!(driven.whole_text(), "a\nb ");
    driven.run(Command::ReplaceMatch);
    assert_eq!(driven.whole_text(), "a\nb ");
    assert_eq!(driven.cursor(), 1);
    // After a change of the user the end of the text is a match again.
    let (_place, mut driven) = replaced("empty-match-anew");
    driven.to_start();
    driven.click(500.0, 400.0);
    driven.typed("x");
    assert_eq!(driven.whole_text(), "a \nb x");
    driven.key(Key::Backspace);
    driven.run(Command::ReplaceMatch);
    assert_eq!(driven.whole_text(), "a \nb  ");
}

#[test]
fn a_new_file_is_written_as_its_conventions_ask() {
    let config = "[*.txt]\ncharset = utf-16le\nend_of_line = crlf\ninsert_final_newline = true\n";
    let place = folder("tidy-new", &[(".editorconfig", config), ("a.txt", "")]);
    let mut driven = Driven::new(&place);
    let wanted = b"\xFF\xFEa\x00\r\x00\n\x00b\x00\r\x00\n\x00";
    let type_lines = |driven: &mut Driven| {
        driven.typed("a");
        driven.key(Key::Enter);
        driven.typed("b");
    };
    // A file without a byte, opened from the tree.
    driven.open(&place, "a.txt");
    assert!(!driven.file_state().1);
    assert_eq!(bytes(&place, "a.txt"), b"");
    type_lines(&mut driven);
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), wanted);
    // One that does not exist yet, named from outside.
    let event = Event::OpenPaths {
        paths: vec![place.join("b.txt")],
        wait: None,
        routed: false,
    };
    driven.send(&event);
    assert!(!place.join("b.txt").exists());
    type_lines(&mut driven);
    driven.a_second_passes();
    assert_eq!(bytes(&place, "b.txt"), wanted);
    // A text without a file, with its first Save As.
    driven.workspace.add_new(Document::default());
    type_lines(&mut driven);
    driven.will_name(&place, "c.txt");
    driven.run(Command::SaveAs);
    assert_eq!(bytes(&place, "c.txt"), wanted);
    assert_eq!(driven.file_state(), ("c.txt".to_owned(), false));
    // The cursor stays behind the last letter.
    driven.typed("c");
    assert_eq!(driven.whole_text(), "a\r\nbc\r\n");
    // Files that have something keep their format.
    place.write("d.txt", "a\nb");
    driven.open(&place, "d.txt");
    driven.typed("x");
    driven.a_second_passes();
    assert_eq!(bytes(&place, "d.txt"), b"xa\nb\n");
    assert_eq!(driven.errors(), [""; 0]);
}

#[test]
fn a_save_as_that_fails_tidies_nothing() {
    let config = format!("{TIDY}end_of_line = crlf\ncharset = utf-16be\n");
    let place = folder("tidy-save-as", &[(".editorconfig", &config)]);
    let mut driven = Driven::new(&place);
    driven.workspace.add_new(Document::default());
    driven.typed("one");
    driven.key(Key::Enter);
    driven.typed("two");
    driven.key(Key::Up);
    driven.key(Key::End);
    driven.leave_blanks("x");
    let kept = |driven: &Driven| {
        let doc = driven.workspace.tabs[0].doc();
        let view = &doc.view;
        (
            view.text.to_string(),
            view.history_state(),
            (view.line_ending, view.encoding, view.cursor),
            (view.path.clone(), view.modified, view.can_undo()),
        )
    };
    let before = kept(&driven);
    assert_eq!(before.0, "one  \ntwox");
    // A folder that is not there.
    driven.will_name(&place, "missing/a.txt");
    driven.run(Command::SaveAs);
    assert_eq!(driven.errors().len(), 1);
    assert_eq!(kept(&driven), before);
    // One that is there gets a tidy text.
    driven.will_name(&place, "a.txt");
    driven.run(Command::SaveAs);
    assert_eq!(driven.errors(), [""; 0]);
    let wanted: Vec<u8> = [0xFE, 0xFF]
        .into_iter()
        .chain("one\r\ntwox\r\n".bytes().flat_map(|byte| [0, byte]))
        .collect();
    assert_eq!(bytes(&place, "a.txt"), wanted);
    let doc = driven.workspace.tabs[0].doc();
    assert_eq!(doc.view.encoding, Encoding::Utf16Be);
    assert_eq!(doc.view.line_ending, LineEnding::CrLf);
    drop(doc);
    // Undo takes back the tidying with the line endings, and then what was
    // typed.
    driven.run(Command::Undo);
    assert_eq!(driven.whole_text(), "one  \ntwox");
    driven.run(Command::Undo);
    assert_eq!(driven.whole_text(), "one  \ntwo");
}
