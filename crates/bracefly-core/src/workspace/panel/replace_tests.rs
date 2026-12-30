//! Tests of Replace in the folder from its panel: the row and its
//! fields, Replace, Replace All and Exclude by keys and clicks, what the
//! line below the fields says, and what the list does afterwards. What
//! happens to the files is tested with [`crate::workspace::replacings`].

use super::super::Focus;
use crate::folder_search::LIMIT;
use crate::frame::{Rect, Viewport};
use crate::testing::{quads_of, turn, viewport};
use crate::ui::{App, Command, Event, Key, Language, MenuEntry, Modifiers};
use crate::workspace::Keys;
use crate::workspace::driven::{Driven, assert_files, folder, whole_window, window};
use crate::workspace::lower::Lower;
use crate::workspace::searches::Kind;

/// Files that list as `sub/c.txt`, `a.txt` and `b.txt`.
const FILES: [(&str, &str); 3] = [
    ("a.txt", "one\nand one\n"),
    ("b.txt", "one\r\nmore\r\n"),
    ("sub/c.txt", "no\none, one"),
];

impl Driven {
    /// The chosen row of the list.
    pub(in crate::workspace) fn chosen(&self) -> String {
        let chosen = self.workspace.panel.results.chosen;
        self.rows().swap_remove(chosen.expect("a chosen row"))
    }

    pub(in crate::workspace::panel) fn focus(&self) -> Focus {
        self.workspace.panel.focus
    }

    /// Presses Enter with the modifiers of a line break in a field.
    pub(in crate::workspace::panel) fn line_break(&mut self) {
        self.send(&Event::Key {
            key: Key::Enter,
            modifiers: Modifiers {
                control: true,
                shift: true,
                ..Modifiers::default()
            },
        });
    }

    /// Presses Tab, with `shift` backwards, and tells which field has the
    /// keys then.
    pub(in crate::workspace::panel) fn tab(&mut self, shift: bool) -> Focus {
        self.send(&Event::Key {
            key: Key::Tab,
            modifiers: Modifiers {
                shift,
                ..Modifiers::default()
            },
        });
        self.focus()
    }

    /// The lines through matches in the list.
    pub(in crate::workspace::panel) fn struck(&mut self) -> usize {
        let top = self.places().top;
        let quads = quads_of(&self.workspace.frame(&whole_window()));
        let color = window().palette().text;
        quads
            .iter()
            .filter(|quad| quad.color == color && quad.rect.y > top && quad.rect.height == 1.0)
            .count()
    }

    /// Clicks into the middle of `rect` of the panel.
    fn click_middle(&mut self, rect: Rect) {
        let (x, y) = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
        self.click_panel(x, y);
    }
}

#[test]
fn replace_in_folder_opens_a_row_and_tab_goes_through_the_fields() {
    let place = folder("row", &FILES);
    let mut driven = Driven::new(&place);
    driven.run(Command::FindInFolder);
    let (height, rows) = (driven.places().height, driven.places().rows);
    assert!(driven.places().replace.is_none());
    assert_eq!(driven.tab(false), Focus::Patterns);
    assert_eq!(driven.tab(false), Focus::Query);
    assert_eq!(driven.tab(true), Focus::Patterns);
    // The row takes its room from the list.
    assert!(driven.run(Command::ReplaceInFolder));
    assert!(driven.places().replace.is_some());
    assert!((driven.places().height - height).abs() <= 16.0);
    assert!(driven.places().rows < rows);
    assert_eq!(driven.focus(), Focus::Query);
    let forward = [(); 3].map(|()| driven.tab(false));
    assert_eq!(forward, [Focus::Replacement, Focus::Patterns, Focus::Query]);
    let back = [(); 3].map(|()| driven.tab(true));
    assert_eq!(back, [Focus::Patterns, Focus::Replacement, Focus::Query]);
    let shown = driven.shown();
    assert_eq!(shown[0], "Search Cc W .* Files: *.rs, !*.test.ts \u{D7}");
    assert_eq!(shown[1], "Replace with AB Replace Replace All Exclude");
    driven.search("one");
    // What was found does not depend on the replacement.
    driven.tab(false);
    driven.typed("1");
    assert!(driven.workspace.panel.due.is_none());
    assert_eq!(driven.status(), "5 matches in 3 files");
    // A line break makes the field grow, and the list has a row less.
    let rows = driven.places().rows;
    driven.line_break();
    assert_eq!(driven.workspace.panel.replacement.text(), "1\n");
    assert_eq!(driven.places().rows, rows - 1);
    assert_files(&place, &FILES);
    // Find in Folder closes the row; its replacement comes back with it.
    driven.run(Command::FindInFolder);
    assert!(driven.places().replace.is_none());
    assert_eq!(driven.focus(), Focus::Query);
    assert_eq!(driven.tab(false), Focus::Patterns);
    driven.run(Command::ReplaceInFolder);
    assert_eq!(driven.workspace.panel.replacement.text(), "1\n");
    // It is selected, so that typing starts a new one.
    driven.tab(false);
    driven.typed("2");
    assert_eq!(driven.workspace.panel.replacement.text(), "2");
}

#[test]
fn replace_takes_the_chosen_line_and_goes_on_to_the_end_of_the_list() {
    let place = folder("line", &FILES);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("one", "1");
    assert_eq!(
        driven.rows(),
        [
            "sub/c.txt",
            "2: one, one",
            "a.txt",
            "1: one",
            "2: and one",
            "b.txt",
            "1: one"
        ]
    );
    // Enter in the field of the replacement replaces both matches of the
    // line, whose file leaves the list.
    assert!(driven.key(Key::Enter));
    assert_files(&place, &[FILES[0], FILES[1], ("sub/c.txt", "no\n1, 1")]);
    assert_eq!(driven.rows()[0], "a.txt");
    assert_eq!(driven.chosen(), "1: one");
    assert!(driven.run(Command::ReplaceMatch));
    assert_files(&place, &[("a.txt", "1\nand one\n")]);
    assert_eq!(driven.chosen(), "2: and one");
    // Down passes a line, and Replace goes over the end of the list.
    driven.key(Key::Down);
    driven.run(Command::ReplaceMatch);
    assert_files(&place, &[("b.txt", "1\r\nmore\r\n")]);
    assert_eq!(driven.rows(), ["a.txt", "2: and one"]);
    assert_eq!(
        driven.status(),
        "End of the list. Replace continues at the top. 1 match in 1 file"
    );
    // The next press only goes there, the one after it replaces.
    assert!(driven.run(Command::ReplaceMatch));
    assert_files(&place, &[("a.txt", "1\nand one\n")]);
    assert_eq!(driven.status(), "1 match in 1 file");
    assert!(driven.run(Command::ReplaceMatch));
    assert_files(&place, &[("a.txt", "1\nand 1\n")]);
    // An empty list is no failure after a replacing.
    assert!(driven.rows().is_empty());
    let (status, wrong) = driven.workspace.panel_status();
    assert_eq!(status, "1 match replaced in 1 file.");
    assert_eq!(wrong, None);
    assert!(!driven.run(Command::ReplaceMatch));
    assert!(!driven.run(Command::ReplaceAll));
    assert!(driven.platform.questions.is_empty());
}

#[test]
fn a_new_text_that_matches_is_not_replaced_again() {
    let place = folder("matches", &[("a.txt", "one one\none\n"), ("b.txt", "one")]);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("one", "one+one");
    driven.key(Key::Enter);
    assert_files(&place, &[("a.txt", "one+one one+one\none\n")]);
    assert_eq!(driven.chosen(), "2: one");
    driven.key(Key::Enter);
    assert_eq!(driven.chosen(), "1: one");
    driven.key(Key::Enter);
    let done = [
        ("a.txt", "one+one one+one\none+one\n"),
        ("b.txt", "one+one"),
    ];
    assert_files(&place, &done);
    // Once more would be the last line again.
    assert_eq!(driven.chosen(), "1: one+one");
    driven.key(Key::Enter);
    assert_files(&place, &done);
    assert_eq!(driven.chosen(), "1: one+one one+one");
    // A key that chooses a line goes on from there, also at the end.
    driven.key(Key::PageDown);
    driven.key(Key::Enter);
    assert_files(&place, &[done[0], ("b.txt", "one+one+one+one")]);
    assert!(driven.status().starts_with("End of the list"));
    driven.key(Key::Up);
    assert_eq!(driven.status(), "10 matches in 2 files");
    // The text that a match is replaced by may be the match itself.
    let place = folder("same", &[("a.txt", "one\none")]);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("one", "one");
    driven.key(Key::Enter);
    assert_eq!(driven.chosen(), "2: one");
    driven.key(Key::Enter);
    assert!(driven.status().starts_with("End of the list"));
    assert_files(&place, &[("a.txt", "one\none")]);
    // A match without characters that nothing replaces is passed too.
    driven.run(Command::ToggleRegex);
    driven.tab(true);
    driven.run(Command::SelectAll);
    driven.search("^");
    driven.tab(false);
    driven.run(Command::SelectAll);
    driven.key(Key::Delete);
    assert_eq!(driven.rows(), ["a.txt", "1: one", "2: one"]);
    assert_eq!(driven.chosen(), "1: one");
    driven.key(Key::Enter);
    assert_eq!(driven.chosen(), "2: one");
    assert_files(&place, &[("a.txt", "one\none")]);
}

#[test]
fn a_line_of_a_tab_goes_by_the_text_of_the_tab() {
    let place = folder("in-tab", &FILES);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.find_to_replace("one", "1");
    driven.key(Key::Down);
    assert_eq!(driven.chosen(), "1: one");
    driven.key(Key::Enter);
    // The file is not saved yet, and the list goes by the tab.
    assert_files(&place, &[FILES[0]]);
    assert_eq!(driven.rows()[2..5], ["a.txt", "2: and one", "b.txt"]);
    assert_eq!(driven.chosen(), "2: and one");
}

#[test]
fn a_file_that_gets_too_many_matches_is_cut() {
    let place = folder("grows", &[("a.txt", &"x\n".repeat(LIMIT))]);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("x", "x x");
    assert_eq!(driven.status(), "10000 matches in 1 file");
    driven.key(Key::Enter);
    assert_eq!(
        driven.status(),
        "More than 10000 matches, showing the first 10000 in 1 file"
    );
}

#[test]
fn a_list_without_lines_that_was_cut_is_searched_anew() {
    let many = "x".repeat(LIMIT);
    let place = folder("empty-cut", &[("a.txt", &many), ("b.txt", "x")]);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("x", "y");
    assert_eq!(driven.rows().len(), 2);
    assert!(driven.workspace.panel.results.more);
    driven.key(Key::Enter);
    assert_eq!(driven.rows(), ["b.txt", "1: x"]);
    assert_eq!(
        driven.status(),
        "10000 matches replaced in 1 file. 1 match in 1 file"
    );
}

#[test]
fn excluded_lines_stay_and_are_struck_through() {
    let place = folder("excluded", &FILES);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("one", "1");
    // Exclude goes on to the next line.
    assert!(driven.run(Command::ExcludeMatch));
    assert_eq!(driven.chosen(), "1: one");
    assert_eq!(driven.status(), "5 matches in 3 files, 2 excluded");
    assert_eq!(driven.struck(), 2);
    // On such a line the button takes it in again, and Replace passes it.
    driven.key(Key::Up);
    assert!(driven.shown()[1].ends_with("Include"));
    assert!(driven.run(Command::ReplaceMatch));
    assert_eq!(driven.chosen(), "1: one");
    assert_files(&place, &FILES);
    driven.run(Command::ReplaceAll);
    assert_eq!(
        driven.platform.questions.pop().expect("a question").0,
        "Replace 3 matches of \u{201C}one\u{201D} in 2 files with \u{201C}1\u{201D}?"
    );
    assert_files(&place, &[("a.txt", "1\nand 1\n"), FILES[2]]);
    // The search ran again, and the line is still left out.
    assert_eq!(
        driven.status(),
        "3 matches replaced in 2 files. 2 matches in 1 file, 2 excluded"
    );
    assert_eq!(driven.struck(), 2);
    assert!(!driven.run(Command::ReplaceAll));
    // Replace only passes it, and the note goes.
    assert!(driven.run(Command::ReplaceMatch));
    assert!(driven.status().starts_with("End of the list"));
    // At the end of the list Exclude stays where it is.
    assert!(driven.run(Command::ExcludeMatch));
    assert_eq!(driven.struck(), 0);
    driven.run(Command::ExcludeMatch);
    assert_eq!(driven.struck(), 2);
    // Without the row nothing says so, and the command does nothing.
    driven.run(Command::FindInFolder);
    assert_eq!(
        (driven.struck(), driven.status()),
        (0, "2 matches in 1 file".to_owned())
    );
    assert!(!driven.run(Command::ExcludeMatch));
    driven.run(Command::ReplaceInFolder);
    assert_eq!(driven.struck(), 2);
    // Passing an excluded line at the end starts over too.
    driven.run(Command::ReplaceMatch);
    assert!(driven.status().starts_with("End of the list"));
    // Another query does not know it.
    driven.search("one,");
    assert_eq!(driven.struck(), 0);
}

#[test]
fn exclusions_follow_their_lines() {
    let place = folder("follow", &[("a.txt", "x one\nx one\nx one\n")]);
    let mut driven = Driven::new(&place);
    let excluded = |driven: &Driven| {
        let results = &driven.workspace.panel.results;
        let lines = results.files().first().map_or(0, |file| file.lines.len());
        (0..lines)
            .filter(|&line| results.is_excluded(0, line))
            .collect::<Vec<_>>()
    };
    driven.find_to_replace("one", "1\n11");
    driven.key(Key::Down);
    driven.run(Command::ExcludeMatch);
    assert_eq!(excluded(&driven), [1]);
    // The first line becomes two; the others move down with the mark.
    driven.key(Key::PageUp);
    driven.run(Command::ReplaceMatch);
    assert_files(&place, &[("a.txt", "x 1\n11\nx one\nx one\n")]);
    assert_eq!(excluded(&driven), [0]);
    // Undo and Redo move it as well.
    driven.run(Command::Undo);
    assert_eq!(
        (excluded(&driven), driven.chosen()),
        (vec![1], "1: x one".to_owned())
    );
    driven.run(Command::Redo);
    assert_eq!(excluded(&driven), [0]);
    // Another program added a line above: the first of two lines with this
    // text is still the one.
    place.write("a.txt", "new one\nx one\nx one\n");
    driven.workspace.keys = Keys::Lower;
    driven.run(Command::ReplaceInFolder);
    assert_eq!(excluded(&driven), [1]);
    // With another number of them it could be any: all are left out.
    place.write("a.txt", "x one\nnew one\nx one\nx one\n");
    driven.run(Command::ReplaceInFolder);
    assert_eq!(excluded(&driven), [0, 2, 3]);
    place.write("a.txt", "one\n");
    driven.run(Command::ReplaceInFolder);
    assert_eq!(excluded(&driven), [0; 0]);
}

#[test]
fn the_files_are_read_and_written_as_their_conventions_say() {
    // 0x93 is a quotation mark in Windows-1252 and a control character in
    // ISO-8859-1, which takes a byte less in the editor. The euro sign is
    // only in the first of the two.
    let conventions = "[a.txt]\ncharset = latin1\n";
    let place = folder("latin1", &[(".editorconfig", conventions)]);
    let written = |name: &str| std::fs::read(place.join(name)).expect("a file");
    for name in ["a.txt", "b.txt"] {
        place.write(name, b"\x93\none\none\none\n");
    }
    let mut driven = Driven::new(&place);
    driven.find_to_replace("one", "1");
    driven.key(Key::Down);
    driven.key(Key::Down);
    assert_eq!(driven.chosen(), "4: one");
    driven.run(Command::ExcludeMatch);
    driven.key(Key::PageUp);
    driven.run(Command::ReplaceMatch);
    assert_eq!(written("a.txt"), b"\x93\n1\none\none\n");
    // The mark goes along with its line, though others say the same.
    let excluded = |driven: &Driven, line: usize| {
        let results = &driven.workspace.panel.results;
        results.is_excluded(0, line)
    };
    assert_eq!([0, 1].map(|line| excluded(&driven, line)), [false, true]);
    driven.run(Command::Undo);
    assert_eq!(written("a.txt"), b"\x93\none\none\none\n");
    let marked = [0, 1, 2].map(|line| excluded(&driven, line));
    assert_eq!(marked, [false, false, true]);
    driven.run(Command::Redo);
    assert_eq!([0, 1].map(|line| excluded(&driven, line)), [false, true]);
    driven.find_to_replace("one", "\u{20AC}");
    driven.run(Command::ReplaceAll);
    let lacks = "Nothing was replaced in 1 file:\n\
                 \n\
                 a.txt: ISO-8859-1 cannot represent the character \u{201C}€\u{201D} (line 3)";
    assert_eq!(driven.errors(), [lacks]);
    assert_eq!(written("a.txt"), b"\x93\n1\none\none\n");
    assert_eq!(written("b.txt"), b"\x93\n\x80\n\x80\n\x80\n");
}

#[test]
fn what_the_fields_ask_for_is_listed_first() {
    let place = folder("due", &FILES);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("one", "1");
    driven.tab(true);
    driven.run(Command::SelectAll);
    driven.typed("m");
    assert!(driven.workspace.panel.due.is_some());
    // The list is still that of the query before: it is searched first.
    assert!(driven.run(Command::ReplaceAll));
    assert_files(&place, &FILES);
    assert_eq!(driven.status(), "1 match in 1 file");
    // While the search runs nothing is replaced or excluded, nor while the
    // list still shows the results before.
    driven.platform.held = Some(Vec::new());
    driven.typed("o");
    driven.key(Key::Enter);
    for command in [
        Command::ReplaceMatch,
        Command::ReplaceAll,
        Command::ExcludeMatch,
    ] {
        assert!(!driven.run(command), "{command:?}");
    }
    assert_files(&place, &FILES);
    assert!(driven.platform.questions.is_empty());
}

#[test]
fn a_replacement_that_is_not_valid_replaces_nothing() {
    let place = folder("invalid", &FILES);
    let mut driven = Driven::new(&place);
    driven.run(Command::ReplaceInFolder);
    driven.run(Command::ToggleRegex);
    driven.search("(o)ne");
    driven.tab(false);
    driven.typed("$2");
    let (status, wrong) = driven.workspace.panel_status();
    assert_eq!(wrong, Some(Focus::Replacement));
    assert!(status.contains('2'), "{status}");
    let failed = window().palette().failed;
    let edges = |driven: &mut Driven| {
        let quads = quads_of(&driven.workspace.frame(&whole_window()));
        quads.iter().filter(|quad| quad.color == failed).count()
    };
    assert_eq!(edges(&mut driven), 1);
    assert!(!driven.run(Command::ReplaceMatch));
    assert!(!driven.run(Command::ReplaceAll));
    assert_files(&place, &FILES);
    // The row closed, it concerns nothing.
    driven.run(Command::FindInFolder);
    assert_eq!(driven.workspace.panel_status().1, None);
    assert_eq!(edges(&mut driven), 0);
    // Without a pattern the sign is a text like others.
    driven.run(Command::ReplaceInFolder);
    driven.run(Command::ToggleRegex);
    driven.search("one,");
    assert_eq!(driven.workspace.panel_status().1, None);
    driven.run(Command::ReplaceMatch);
    assert_files(&place, &[("sub/c.txt", "no\n$2 one")]);
}

#[test]
fn groups_line_breaks_and_the_case_are_kept() {
    let files = [
        ("dos.txt", "One, two\r\nthree, FOUR\r\n"),
        ("unix.txt", "a, b\n"),
    ];
    let place = folder("groups", &files);
    let mut driven = Driven::new(&place);
    driven.run(Command::ReplaceInFolder);
    driven.run(Command::ToggleRegex);
    driven.search(r"(\w+), (\w+)");
    driven.tab(false);
    driven.typed(r"$2\n$1");
    driven.run(Command::ReplaceAll);
    let done = [
        ("dos.txt", "two\r\nOne\r\nFOUR\r\nthree\r\n"),
        ("unix.txt", "b\na\n"),
    ];
    assert_files(&place, &done);
    driven.run(Command::Undo);
    assert_files(&place, &files);
    // Preserve Case has its key and its button in the row only.
    driven.run(Command::ToggleRegex);
    driven.workspace.panel.focus = Focus::Query;
    driven.run(Command::SelectAll);
    driven.search("one, two");
    driven.tab(false);
    driven.run(Command::SelectAll);
    driven.typed("five");
    assert!(driven.run(Command::TogglePreserveCase));
    driven.run(Command::ReplaceAll);
    assert_files(&place, &[("dos.txt", "Five\r\nthree, FOUR\r\n")]);
    driven.run(Command::Undo);
    assert!(driven.run(Command::InSelectionOrPreserveCase));
    driven.run(Command::ReplaceAll);
    assert_files(&place, &[("dos.txt", "five\r\nthree, FOUR\r\n")]);
    driven.run(Command::FindInFolder);
    assert!(!driven.run(Command::TogglePreserveCase));
    assert!(!driven.workspace.panel.preserve_case);
}

#[test]
fn the_buttons_of_the_row_answer_clicks() {
    let place = folder("clicks", &FILES);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("one", "1");
    driven.workspace.keys = Keys::Text;
    let row = driven.places().replace.expect("the row of Replace");
    let button = |wanted: Command| {
        let mut buttons = row.buttons.iter();
        let (_, rect) = buttons.find(|(command, _)| *command == wanted)?;
        Some(*rect)
    };
    driven.click_middle(button(Command::ExcludeMatch).expect("a button"));
    assert!(driven.workspace.is_in(Lower::Search));
    assert_eq!(driven.status(), "5 matches in 3 files, 2 excluded");
    driven.click_middle(button(Command::ReplaceMatch).expect("a button"));
    assert_files(&place, &[("a.txt", "1\nand one\n"), FILES[1], FILES[2]]);
    driven.click_middle(row.preserve.expect("the toggle"));
    assert!(driven.workspace.panel.preserve_case);
    driven.click_middle(button(Command::ReplaceAll).expect("a button"));
    assert_eq!(driven.platform.questions.len(), 1);
    assert_files(
        &place,
        &[("a.txt", "1\nand 1\n"), ("b.txt", "1\r\nmore\r\n")],
    );
    // A click into the field gives it the keys, one on its button opens the
    // list of the replacements.
    driven.workspace.panel.focus = Focus::Query;
    let field = &row.field;
    driven.click_panel(field.text.left + 1.0, field.field.y + 8.0);
    assert_eq!(driven.focus(), Focus::Replacement);
    driven.typed("0");
    driven.click_middle(field.recall);
    assert!(driven.workspace.recall.is_some());
    driven.key(Key::Enter);
    assert_eq!(driven.workspace.panel_text(Kind::Replacement), "1");
}

#[test]
fn a_replacement_comes_back_from_the_list_without_a_search() {
    let place = folder("recall", &FILES);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("one", "1");
    driven.run(Command::ReplaceMatch);
    driven.run(Command::SelectAll);
    driven.typed("2");
    driven.run(Command::ReplaceMatch);
    let number = driven.workspace.panel.number;
    driven.alt_down();
    driven.key(Key::Down);
    driven.key(Key::Enter);
    assert_eq!(driven.workspace.panel_text(Kind::Replacement), "1");
    assert_eq!(driven.focus(), Focus::Replacement);
    assert_eq!(driven.workspace.panel.number, number);
}

#[test]
fn the_notes_come_in_the_language_of_the_window() {
    let place = folder("language", &FILES);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("one", "1");
    for (language, undone, done) in [
        (
            Language::German,
            "Ersetzen in 3 Dateien rückgängig gemacht. 5 Treffer in 3 Dateien",
            "In 3 Dateien erneut ersetzt.",
        ),
        (
            Language::SwissGerman,
            "Ersetzen in 3 Dateien rückgängig gemacht. 5 Treffer in 3 Dateien",
            "In 3 Dateien erneut ersetzt.",
        ),
        (
            Language::English,
            "Replacement undone in 3 files. 5 matches in 3 files",
            "Replaced again in 3 files.",
        ),
    ] {
        driven.workspace.language = language;
        if language == Language::German {
            driven.run(Command::ReplaceAll);
            assert_eq!(driven.status(), "5 Treffer in 3 Dateien ersetzt.");
            let (question, button) = driven.platform.questions.remove(0);
            assert_eq!(
                question,
                "5 Treffer von \u{201E}one\u{201C} in 3 Dateien durch \u{201E}1\u{201C} ersetzen?"
            );
            assert_eq!(button, "Ersetzen");
        }
        driven.run(Command::Undo);
        assert_eq!(driven.status(), undone);
        driven.run(Command::Redo);
        assert_eq!(driven.status(), done);
    }
    driven.run(Command::Undo);
    driven.workspace.language = Language::German;
    driven.run(Command::ExcludeMatch);
    assert_eq!(driven.status(), "5 Treffer in 3 Dateien, 2 ausgeschlossen");
    driven.key(Key::PageDown);
    driven.run(Command::ReplaceMatch);
    assert_eq!(
        driven.status(),
        "Ende der Liste. Ersetzen wird oben fortgesetzt. 4 Treffer in 2 Dateien, 2 ausgeschlossen"
    );
    place.write("sub/c.txt", "one more");
    driven.key(Key::PageUp);
    driven.run(Command::ExcludeMatch);
    driven.key(Key::PageUp);
    driven.run(Command::ReplaceMatch);
    assert_eq!(
        driven.status(),
        "Die Datei hat sich seit der Suche geändert. Ihre Treffer wurden aktualisiert. 3 Treffer \
         in 2 Dateien"
    );
}

#[test]
fn a_file_that_changed_since_the_search_is_listed_anew() {
    let place = folder("changed", &FILES);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("one", "1");
    place.write("sub/c.txt", "one, one\nno\none");
    assert!(driven.run(Command::ReplaceMatch));
    assert_files(&place, &[("sub/c.txt", "one, one\nno\none")]);
    assert_eq!(
        driven.status(),
        "The file has changed since the search. Its results have been updated. 6 matches in 3 \
         files"
    );
    assert_eq!(driven.rows()[..3], ["sub/c.txt", "1: one, one", "3: one"]);
    // The line that shows the same is chosen.
    assert_eq!(driven.chosen(), "1: one, one");
    driven.run(Command::ReplaceMatch);
    assert_files(&place, &[("sub/c.txt", "1, 1\nno\none")]);
    assert_eq!(driven.status(), "4 matches in 3 files");
    // Without such a line the nearest one is.
    assert_eq!(driven.chosen(), "3: one");
    place.write("sub/c.txt", "one: 1\nno\nno\none: 2");
    driven.run(Command::ReplaceMatch);
    assert_eq!(driven.chosen(), "4: one: 2");
    driven.run(Command::ReplaceMatch);
    // A file that is gone leaves the list, and a box says why.
    std::fs::remove_file(place.join("a.txt")).expect("removed");
    driven.run(Command::ReplaceMatch);
    assert_eq!(
        driven.platform.errors,
        ["Nothing was replaced in 1 file:\n\
          \n\
          a.txt: no longer exists"]
    );
    assert_eq!(driven.rows(), ["sub/c.txt", "1: one: 1", "b.txt", "1: one"]);
    assert_eq!(driven.chosen(), "1: one");
}

#[test]
fn undo_of_a_single_line_goes_back_to_it() {
    let place = folder("back", &FILES);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("one", "1");
    for _ in 0..3 {
        driven.run(Command::ReplaceMatch);
    }
    assert_eq!(driven.rows(), ["b.txt", "1: one"]);
    driven.run(Command::Undo);
    assert_eq!(driven.rows()[0], "a.txt");
    assert_eq!(driven.chosen(), "2: and one");
    driven.run(Command::Undo);
    assert_eq!(driven.chosen(), "1: one");
    driven.run(Command::Undo);
    assert_eq!(driven.chosen(), "2: one, one");
    assert_eq!(
        driven.status(),
        "Replacement undone in 1 file. 5 matches in 3 files"
    );
    assert_files(&place, &FILES);
    // Nothing is left: the field's own undo.
    driven.run(Command::Undo);
    assert_eq!(driven.workspace.panel_text(Kind::Replacement), "");
    driven.run(Command::Redo);
    driven.run(Command::Redo);
    driven.run(Command::Redo);
    assert_files(
        &place,
        &[("a.txt", "1\nand one\n"), ("sub/c.txt", "no\n1, 1")],
    );
    assert_eq!(driven.chosen(), "2: and one");
}

#[test]
fn redo_does_not_bring_back_what_was_typed_before_a_replacing() {
    let place = folder("typed-before", &FILES);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("one", "1");
    // Undo in the field takes back what was typed.
    driven.run(Command::Undo);
    assert_eq!(driven.workspace.panel_text(Kind::Replacement), "");
    driven.run(Command::ReplaceMatch);
    assert_files(&place, &[("sub/c.txt", "no\n, ")]);
    assert!(!driven.run(Command::Redo));
    assert_eq!(driven.workspace.panel_text(Kind::Replacement), "");
}

#[test]
fn a_list_that_ends_at_the_limit_says_so_and_fills_up() {
    let many = "x\n".repeat(LIMIT + 3);
    let place = folder("limit", &[("a.txt", "x x\n"), ("b.txt", &many)]);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("x", "y");
    let status = "More than 10000 matches, showing the first 10000 in 2 files";
    assert_eq!(driven.status(), status);
    // Replacing a line does not search the whole folder again.
    let number = driven.workspace.panel.number;
    driven.run(Command::ReplaceMatch);
    let status_after = "9998 matches in 1 file; there may be more";
    assert_eq!(driven.status(), status_after);
    assert_eq!(driven.chosen(), "1: x");
    // The file of the line is searched again as far as there is room.
    driven.run(Command::ReplaceMatch);
    assert_eq!(
        driven.status(),
        "More than 10000 matches, showing the first 10000 in 1 file"
    );
    assert_eq!(driven.workspace.panel.number, number);
    driven.run(Command::Undo);
    driven.run(Command::Undo);
    assert_eq!(
        driven.status(),
        format!("Replacement undone in 1 file. {status}")
    );
    // The matches of the other files take their part of it.
    driven.key(Key::Down);
    assert_eq!(driven.chosen(), "1: x");
    driven.run(Command::ReplaceMatch);
    assert_eq!(driven.status(), status);
    driven.run(Command::Undo);
    driven.run(Command::ReplaceAll);
    assert_eq!(
        driven.platform.questions.pop().expect("a question").0,
        "Replace 10000 matches of \u{201C}x\u{201D} in 2 files with \u{201C}y\u{201D}?\n\
         \n\
         Only the first 10000 matches are listed; the remaining ones are not replaced."
    );
    assert_eq!(
        driven.status(),
        "10000 matches replaced in 2 files. 5 matches in 1 file"
    );
    let rest = format!("{}{}", "y\n".repeat(LIMIT - 2), "x\n".repeat(5));
    assert_files(&place, &[("a.txt", "y y\n"), ("b.txt", &rest)]);
    // The last line of the list that ended is no end of the folder: the next
    // press searches again from the top.
    driven.run(Command::Undo);
    driven.key(Key::End);
    driven
        .workspace
        .panel
        .results
        .choose(driven.rows().len() - 1, 9);
    driven.run(Command::ExcludeMatch);
    driven.run(Command::ReplaceMatch);
    assert!(driven.status().starts_with("End of the list"));
    let number = driven.workspace.panel.number;
    driven.run(Command::ReplaceMatch);
    assert_eq!(driven.workspace.panel.number, number + 1);
    assert_eq!(driven.chosen(), "1: x x");
}

#[test]
fn the_panel_takes_over_the_replacement_of_the_bar() {
    let place = folder("bar", &FILES);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.run(Command::Replace);
    driven.typed("one");
    driven.key(Key::Tab);
    driven.typed("1");
    driven.run(Command::TogglePreserveCase);
    driven.run(Command::ReplaceInFolder);
    let panel = &driven.workspace.panel;
    assert_eq!(
        (panel.query.text(), panel.replacement.text()),
        ("one".to_owned(), "1".to_owned())
    );
    assert!(panel.preserve_case && panel.replacing);
    assert_eq!(driven.status(), "5 matches in 3 files");
    // Later the panel has its own.
    driven.tab(false);
    driven.typed("2");
    driven.workspace.keys = Keys::Text;
    driven.run(Command::ReplaceInFolder);
    assert_eq!(driven.workspace.panel_text(Kind::Replacement), "2");
    // One that was typed before there was a query stays as well.
    let mut driven = Driven::new(&place);
    driven.run(Command::ReplaceInFolder);
    driven.tab(false);
    driven.typed("3");
    driven.open(&place, "a.txt");
    driven.run(Command::Replace);
    driven.typed("one");
    driven.key(Key::Tab);
    driven.typed("1");
    driven.run(Command::ReplaceInFolder);
    assert_eq!(driven.workspace.panel_text(Kind::Query), "one");
    assert_eq!(driven.workspace.panel_text(Kind::Replacement), "3");
}

#[test]
fn a_folder_of_the_tree_is_where_the_replacing_stays() {
    let place = folder("folder", &FILES);
    let mut driven = Driven::new(&place);
    driven.choose_in_tree("sub");
    driven.send(&Event::ContextMenu(None));
    let (entries, _) = driven.platform.menus.pop().expect("a menu");
    assert!(entries.iter().any(|entry| matches!(
        entry,
        MenuEntry::Command { command: Command::ReplaceInFolder, name, .. } if name == "Replace in Folder\u{2026}"
    )));
    driven.find_to_replace("one", "1");
    assert_eq!(driven.workspace.panel_text(Kind::Patterns), "/sub/");
    driven.run(Command::ReplaceAll);
    assert_files(&place, &[FILES[0], FILES[1], ("sub/c.txt", "no\n1, 1")]);
    // The same texts in the whole folder are another replacing.
    driven.choose_in_tree("a.txt");
    driven.workspace.panel.patterns.set("");
    driven.find_to_replace("one", "1");
    driven.run(Command::Undo);
    assert_files(&place, &[("sub/c.txt", "no\n1, 1")]);
}

#[test]
fn the_commands_of_the_row_need_the_row() {
    let place = folder("without", &FILES);
    let mut driven = Driven::new(&place);
    driven.run(Command::FindInFolder);
    driven.search("one");
    for command in [
        Command::ReplaceMatch,
        Command::ReplaceAll,
        Command::ExcludeMatch,
        Command::TogglePreserveCase,
        Command::InSelectionOrPreserveCase,
    ] {
        assert!(!driven.run(command), "{command:?}");
    }
    assert_files(&place, &FILES);
    // With the keys in the text they are the bar's or nobody's.
    driven.run(Command::ReplaceInFolder);
    driven.workspace.keys = Keys::Text;
    assert!(!driven.run(Command::ReplaceAll));
    assert_files(&place, &FILES);
}

/// Whether the list shows the chosen line below the heading of its file in
/// `window`.
fn shows_chosen(driven: &Driven, window: &Viewport) -> bool {
    let rows = driven.workspace.panel_places(window).expect("a panel").rows;
    let results = &driven.workspace.panel.results;
    let chosen = results.chosen.expect("a chosen row");
    (results.first + 1..results.first + rows).contains(&chosen)
}

#[test]
fn the_chosen_line_stays_in_sight_when_the_list_gets_fewer_rows() {
    let text = "one\n".repeat(60);
    let place = folder("in-sight", &[("a.txt", &text)]);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("one", "1");
    let rows = driven.places().rows;
    for _ in 0..rows - 2 {
        driven.key(Key::Down);
    }
    let results = &driven.workspace.panel.results;
    assert_eq!((results.first, results.chosen), (0, Some(rows - 1)));
    // A line break takes a row from the list, and Enter replaces what one
    // sees.
    driven.line_break();
    assert!(shows_chosen(&driven, &window()));
    driven.key(Key::Enter);
    let line = |place: &crate::testing::Place| {
        let text = std::fs::read_to_string(place.join("a.txt")).expect("a file");
        text.lines().position(|line| line == "1")
    };
    assert_eq!(line(&place), Some(rows - 2));
    driven.run(Command::Undo);
    // The same with a text from the list of the replacements.
    driven
        .workspace
        .take_in_panel(Kind::Replacement, "x\ny\nz\nz", &mut driven.platform);
    let _ = driven.workspace.frame(&whole_window());
    assert!(shows_chosen(&driven, &window()));
    // The same in a lower window, once it is drawn.
    let low = Viewport {
        width: 1000,
        ..viewport(300)
    };
    for _ in 0..12 {
        driven.key(Key::Down);
    }
    assert!(!shows_chosen(&driven, &low));
    let _ = driven.workspace.frame(&low);
    assert!(shows_chosen(&driven, &low));
    // The wheel may leave it behind.
    let _ = driven.workspace.frame(&whole_window());
    driven.send(&turn(30.0, 500.0, 790.0));
    let _ = driven.workspace.frame(&whole_window());
    assert!(!shows_chosen(&driven, &window()));
    // At its end the list fills a higher window.
    for _ in 0..9 {
        driven.key(Key::PageDown);
    }
    let high = Viewport {
        width: 1000,
        ..viewport(1600)
    };
    let _ = driven.workspace.frame(&high);
    let rows = driven.workspace.panel_places(&high).expect("a panel").rows;
    let results = &driven.workspace.panel.results;
    assert_eq!(results.first, results.len() - rows);
}

#[test]
fn enter_with_shift_replaces_nothing() {
    let place = folder("shift", &FILES);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("one", "1");
    assert!(!driven.send(&Event::Key {
        key: Key::Enter,
        modifiers: Modifiers {
            shift: true,
            ..Modifiers::default()
        },
    }));
    assert_files(&place, &FILES);
    assert_eq!(driven.workspace.panel.replacement.text(), "1");
}

#[test]
fn the_note_goes_with_the_next_change_of_a_field() {
    let place = folder("note", &FILES);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("one", "one one");
    driven.run(Command::ReplaceAll);
    assert_eq!(
        driven.status(),
        "5 matches replaced in 3 files. 10 matches in 3 files"
    );
    driven.key(Key::Home);
    driven.key(Key::End);
    assert!(driven.status().starts_with("5 matches replaced"));
    driven.typed("x");
    assert_eq!(driven.status(), "10 matches in 3 files");
    driven.run(Command::ReplaceAll);
    assert!(driven.status().starts_with("10 matches replaced"));
    driven
        .workspace
        .take_in_panel(Kind::Replacement, "2", &mut driven.platform);
    assert_eq!(driven.status(), "20 matches in 3 files");
}

#[test]
fn nothing_tells_of_the_end_of_the_list_while_the_search_runs_again() {
    let place = folder("runs", &[("a.txt", "one\n")]);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("one", "one");
    driven.key(Key::Enter);
    // Without the row of Replace it says nothing of it either.
    driven.run(Command::FindInFolder);
    assert_eq!(driven.status(), "1 match in 1 file");
    driven.run(Command::ReplaceInFolder);
    assert!(driven.status().starts_with("End of the list"));
    driven.platform.held = Some(Vec::new());
    driven.run(Command::ReplaceInFolder);
    assert_eq!(driven.status(), "1 match in 1 file so far");
}

#[test]
fn a_result_brings_the_replacement_into_the_search_bar() {
    let place = folder("takes-over", &[("a.txt", "one\ntwo\nOne\none\n")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.to_start();
    driven.run(Command::Replace);
    driven.typed("two");
    driven.key(Key::Tab);
    driven.typed("old");
    driven.workspace.keys = Keys::Text;
    let bar = |driven: &Driven| {
        let (query, _) = driven.workspace.search.query();
        let (replacement, preserve_case) = driven.workspace.search.replacement();
        (query, replacement, preserve_case)
    };
    // Without the row of Replace the bar keeps its own.
    driven.find_to_replace("one", "new");
    driven.run(Command::TogglePreserveCase);
    driven.run(Command::FindInFolder);
    driven.run(Command::NextResult);
    assert_eq!(bar(&driven), ("one".to_owned(), "old".to_owned(), false));
    driven.run(Command::ReplaceInFolder);
    driven.run(Command::NextResult);
    assert_eq!(bar(&driven), ("one".to_owned(), "new".to_owned(), true));
    assert_eq!(driven.selected().1, "One");
    driven.run(Command::ReplaceMatch);
    let text = |driven: &Driven| {
        let view = driven.workspace.active_view().expect("a tab");
        view.text.to_string()
    };
    assert_eq!(text(&driven), "one\ntwo\nNew\none\n");
    // With the panel closed nobody sees its replacement.
    driven.workspace.keys = Keys::Lower;
    driven.key(Key::Escape);
    driven.run(Command::Replace);
    driven.key(Key::Tab);
    driven.run(Command::SelectAll);
    driven.typed("own");
    driven.run(Command::NextResult);
    assert_eq!(bar(&driven), ("one".to_owned(), "own".to_owned(), true));
}
