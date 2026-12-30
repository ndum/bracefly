//! Tests of a text whose long lines are wrapped: how it is drawn, where keys
//! and the mouse go, and how the window scrolls over its rows. The rows
//! themselves are tested with [`super::rows`].

use std::time::Instant;

use super::cursors::Cursor;
use super::search::Marks;
use super::{Extras, Scroll, TextView, ViewState};
use crate::frame::{Color, Viewport};
use crate::lang::{BUILT_IN, Language};
use crate::rope::Rope;
use crate::testing::{Random, TestPlatform, glyphs_of, quads_of, turn, viewport};
use crate::theme::DARK;
use crate::ui::{App, Binding, Command, Event, Key, Modifiers, MouseAction};

/// A window of ten rows with room for twenty cells of text and the free one
/// after them; the text starts at 40 pixels, a cell is 8 wide and a row 16
/// high.
fn window() -> Viewport {
    Viewport {
        width: 40 + 21 * 8,
        ..viewport(160)
    }
}

/// A view of the plain text `text`, whose long lines are wrapped.
fn view_of(text: &str) -> TextView {
    TextView::new(Rope::from(text))
}

/// The bytes of a line of [`forty_lines`] with its line feed.
const LINE: usize = 48;

/// Forty lines of three rows each: `line 00 has words `, `and more words in
/// it ` and `its rows`, which start at the bytes 0, 18 and 39.
fn forty_lines() -> TextView {
    let lines: Vec<String> = (0..40)
        .map(|line| format!("line {line:02} has words and more words in it its rows"))
        .collect();
    view_of(&lines.join("\n"))
}

fn send(view: &mut TextView, event: &Event) -> bool {
    view.handle(event, &window(), &mut TestPlatform::default())
}

fn press(view: &mut TextView, key: Key) -> bool {
    let modifiers = Modifiers::default();
    send(view, &Event::Key { key, modifiers })
}

fn run(view: &mut TextView, command: Command) -> bool {
    send(view, &Event::Command(command))
}

fn mouse(view: &mut TextView, action: MouseAction, cell: f32, row: f32, alt: bool) {
    let event = Event::Mouse {
        action,
        x: 40.0 + cell * 8.0,
        y: row * 16.0 + 4.0,
        modifiers: Modifiers {
            alt,
            ..Modifiers::default()
        },
    };
    send(view, &event);
}

const PRESS: MouseAction = MouseAction::Press { clicks: 1 };

/// Turns the wheel by `rows` rows down.
fn wheel(view: &mut TextView, rows: f32) -> bool {
    send(view, &turn(rows, 60.0, 60.0))
}

/// What the window shows: a character for every cell from that of the first
/// digit of a line number on. A row that shows in part counts as one.
fn screen(view: &mut TextView) -> Vec<String> {
    let mut rows = vec![[' '; 25]; 11];
    for glyph in glyphs_of(&view.frame(&window())) {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a cell of the window"
        )]
        let (row, cell) = (
            (glyph.baseline / 16.0) as usize,
            ((glyph.x - 8.0) / 8.0) as usize,
        );
        rows[row][cell] = glyph.character;
    }
    let rows = rows.iter().map(|row| row.iter().collect::<String>());
    let mut rows: Vec<String> = rows.map(|row| row.trim_end().to_owned()).collect();
    while rows.last().is_some_and(String::is_empty) {
        rows.pop();
    }
    rows
}

/// The rectangles in `color` as rows and cells: the row, the first cell and
/// how many of them.
fn cells_in(view: &mut TextView, marks: &Marks<'_>, color: Color) -> Vec<(f32, f32, f32)> {
    let extras = Extras {
        marks: Some(marks),
        ..Extras::default()
    };
    quads_of(&view.frame_with(&window(), extras, Vec::new()))
        .iter()
        .filter(|quad| quad.color == color)
        .map(|quad| {
            let rect = quad.rect;
            (rect.y / 16.0, (rect.x - 40.0) / 8.0, rect.width / 8.0)
        })
        .collect()
}

/// The row of the window and the cell where the cursor is drawn.
fn cursor(view: &mut TextView) -> Option<(f32, f32)> {
    let cursors = cells_in(view, &Marks::default(), DARK.cursor);
    cursors.first().map(|(row, cell, _)| (*row, *cell))
}

/// The line and the byte in it where the row at the top starts, and how much
/// of the row is out of sight.
fn top(view: &TextView) -> (usize, usize, f32) {
    let rows = view.rows(&window());
    let shown = &view.grid(&window()).rows[0];
    assert_eq!(shown.row, rows.at(shown.row.bytes.start));
    (
        shown.row.line,
        shown.row.bytes.start - shown.row.line_start,
        -shown.top / 16.0,
    )
}

#[test]
fn only_prose_is_wrapped_until_the_user_has_it_otherwise() {
    let mut view = view_of("text");
    for language in BUILT_IN {
        view.choose_language(language);
        let of_prose = [Language::PlainText, Language::Markdown, Language::Latex];
        let prose = of_prose.contains(&language);
        assert_eq!(view.wraps(), prose, "{language:?}");
        // Only what differs from the language is kept.
        view.set_wrapping(!prose);
        assert_eq!((view.wraps(), view.wrapping()), (!prose, Some(!prose)));
        view.set_wrapping(prose);
        assert_eq!((view.wraps(), view.wrapping()), (prose, None));
    }
    // What the user chose stays through a change of the language.
    view.choose_language(Language::Rust);
    assert!(run(&mut view, Command::ToggleWrapping));
    view.choose_language(Language::Toml);
    assert_eq!((view.wraps(), view.wrapping()), (true, Some(true)));
}

#[test]
fn a_long_line_is_drawn_in_rows_with_one_number() {
    let text = "# A short one\n- an entry that is longer than the window\nend";
    let mut view = view_of(text);
    let rows = [
        " 1  # A short one",
        " 2  - an entry that is",
        "      longer than the",
        "      window",
        " 3  end",
    ];
    assert_eq!(screen(&mut view), rows);
    // The line of the cursor has its ground under all its rows, also while
    // the cursor is on one that does not show.
    view.cursor = text.find("longer").expect("a word");
    let ground = |view: &mut TextView| -> Vec<f32> {
        let quads = cells_in(view, &Marks::default(), DARK.current_line);
        quads.iter().map(|(row, ..)| *row).collect()
    };
    assert_eq!(ground(&mut view), [1.0, 2.0, 3.0]);
    let number = |view: &mut TextView| -> Vec<char> {
        glyphs_of(&view.frame(&window()))
            .iter()
            .filter(|glyph| glyph.color == DARK.current_line_number)
            .map(|glyph| glyph.character)
            .collect()
    };
    assert_eq!(number(&mut view), ['2']);
    wheel(&mut view, 3.0);
    assert_eq!(screen(&mut view), rows[3..]);
    assert_eq!((ground(&mut view), cursor(&mut view)), (vec![0.0], None));
    assert!(number(&mut view).is_empty());
    let mut lines = forty_lines();
    lines.cursor = 3 * LINE + 45;
    assert_eq!((ground(&mut lines), cursor(&mut lines)), (vec![9.0], None));
    assert_eq!(number(&mut lines), ['4']);
    // Without wrapping it goes on beyond the edge.
    run(&mut view, Command::ToggleWrapping);
    wheel(&mut view, -9.0);
    assert_eq!(
        screen(&mut view),
        [rows[0], " 2  - an entry that is lo", rows[4]]
    );
}

#[test]
fn the_colours_go_on_in_the_next_row() {
    let mut view = view_of(
        "let name = \"some words of a string\"; // a comment on it\n// and a line of its own",
    );
    view.choose_language(Language::Rust);
    run(&mut view, Command::ToggleWrapping);
    assert_eq!(
        screen(&mut view),
        [
            " 1  let name = \"some",
            "    words of a string\";",
            "    // a comment on it",
            " 2  // and a line of its",
            "    own"
        ]
    );
    let mut runs: Vec<(Color, String)> = Vec::new();
    for glyph in glyphs_of(&view.frame(&window())) {
        match runs.last_mut() {
            Some((color, run)) if *color == glyph.color => run.push(glyph.character),
            _ => runs.push((glyph.color, glyph.character.to_string())),
        }
    }
    let texts: Vec<&str> = runs.iter().map(|(_, run)| run.as_str()).collect();
    assert_eq!(
        texts,
        [
            "1",
            "2",
            "let",
            "name=",
            "\"somewordsofastring\"",
            ";",
            "//acommentonit//andalineofitsown"
        ]
    );
}

#[test]
fn up_and_down_go_by_the_rows_one_sees() {
    let text = "one two three four five six\nab\n    indented words that go on\n";
    let mut view = view_of(text);
    assert_eq!(
        screen(&mut view),
        [
            " 1  one two three four",
            "    five six",
            " 2  ab",
            " 3      indented words",
            "        that go on",
            " 4",
        ]
    );
    let word = |word: &str| text.find(word).expect("a word");
    // From cell 9 over shorter rows, whose ends are as near as it gets.
    view.cursor = word("hree");
    let mut stops = Vec::new();
    while press(&mut view, Key::Down) {
        stops.push(view.cursor);
    }
    assert_eq!(
        stops,
        [
            word("six") + 3,
            word("ab") + 2,
            word("ted"),
            word("go"),
            text.len()
        ]
    );
    let mut stops = Vec::new();
    while press(&mut view, Key::Up) {
        stops.push(view.cursor);
    }
    assert_eq!(
        stops,
        [
            word("go"),
            word("ted"),
            word("ab") + 2,
            word("six") + 3,
            word("hree")
        ]
    );
    // Beyond the end of a row that goes on it is before its last character:
    // the place after that is the start of the next row.
    (view.cursor, view.goal_column) = (word("four") + 4, None);
    assert_eq!(cursor(&mut view), Some((0.0, 18.0)));
    press(&mut view, Key::Down);
    press(&mut view, Key::Down);
    press(&mut view, Key::Down);
    assert_eq!(cursor(&mut view), Some((3.0, 18.0)));
    assert_eq!(view.cursor, word(" that"));
    // Another key forgets the cell.
    press(&mut view, Key::Right);
    assert_eq!(
        (view.cursor, cursor(&mut view)),
        (word("that"), Some((4.0, 4.0)))
    );
    press(&mut view, Key::Up);
    assert_eq!(view.cursor, word("indented"));
}

#[test]
fn home_and_end_go_to_the_ends_of_the_row_and_then_of_the_line() {
    let text = "    indented words that go on and on\nnext";
    let mut view = view_of(text);
    assert_eq!(
        screen(&mut view)[..3],
        [
            " 1      indented words",
            "        that go on and",
            "        on"
        ]
    );
    let word = |word: &str| text.find(word).expect("a word");
    let end = word("\n");
    // On all these ways the window stays where it is, sideways too.
    let go = |view: &mut TextView, key: Key| {
        press(view, key);
        assert_eq!(view.scrolled(), Scroll::default());
        view.cursor
    };
    view.cursor = word("go");
    assert_eq!(go(&mut view, Key::End), word(" on\n"));
    assert_eq!(go(&mut view, Key::End), end);
    assert_eq!(go(&mut view, Key::End), end);
    assert_eq!(go(&mut view, Key::Home), word("on\n"));
    assert_eq!(go(&mut view, Key::Home), 4);
    assert_eq!(go(&mut view, Key::Home), 0);
    assert_eq!(go(&mut view, Key::Home), 4);
    // In the first row of a line Home goes by its indentation at once.
    view.cursor = word("words");
    assert_eq!(go(&mut view, Key::Home), 4);
    // Shift selects the way.
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    view.cursor = word("go");
    for (key, selected) in [(Key::Home, "that "), (Key::Home, "indented words that ")] {
        let modifiers = shift;
        send(&mut view, &Event::Key { key, modifiers });
        let range = view.selection().expect("a selection");
        assert_eq!(view.text.slice_to_string(range), selected);
    }
    // The keys of macOS for the line go there at once.
    for (key, target, selected) in [
        (Key::LineStart, 4, "indented words that "),
        (Key::LineEnd, end, "go on and on"),
    ] {
        view.anchor = Some(word("words"));
        view.cursor = word("go");
        assert_eq!(go(&mut view, key), target);
        assert_eq!(view.selection(), None);
        view.cursor = word("go");
        let modifiers = shift;
        send(&mut view, &Event::Key { key, modifiers });
        let range = view.selection().expect("a selection");
        assert_eq!(view.text.slice_to_string(range), selected);
        view.anchor = None;
    }
    view.cursor = 4;
    assert_eq!(go(&mut view, Key::LineStart), 0);
}

#[test]
fn a_page_is_a_page_of_rows() {
    let mut view = forty_lines();
    assert_eq!(
        screen(&mut view)[..4],
        [
            " 1  line 00 has words",
            "    and more words in it",
            "    its rows",
            " 2  line 01 has words",
        ]
    );
    // Nine rows are three lines; the cursor keeps a row from the edge.
    press(&mut view, Key::PageDown);
    assert_eq!((top(&view), view.cursor), ((2, 39, 0.0), 3 * LINE));
    press(&mut view, Key::PageUp);
    assert_eq!((top(&view), view.cursor), ((0, 0, 0.0), 0));
    // By command the window goes without the cursor.
    run(&mut view, Command::ScrollPageDown);
    assert_eq!((top(&view), view.cursor), ((3, 0, 0.0), 0));
    // The last page ends with the last row.
    run(&mut view, Command::ScrollToEnd);
    assert_eq!(top(&view), (36, 39, 0.0));
    assert_eq!(screen(&mut view)[9], "    its rows");
    run(&mut view, Command::ScrollPageUp);
    assert_eq!(top(&view), (33, 39, 0.0));
    run(&mut view, Command::ScrollToStart);
    assert_eq!(top(&view), (0, 0, 0.0));
}

#[test]
fn the_wheel_goes_until_the_last_row_is_at_the_top() {
    let mut view = forty_lines();
    assert!(wheel(&mut view, 1.25));
    assert_eq!(top(&view), (0, 18, 0.25));
    assert!(wheel(&mut view, 2.5));
    assert_eq!(top(&view), (1, 0, 0.75));
    assert!(wheel(&mut view, -1.0));
    assert_eq!(top(&view), (0, 39, 0.75));
    assert!(wheel(&mut view, 500.0));
    assert_eq!(top(&view), (39, 39, 0.0));
    assert_eq!(screen(&mut view), ["    its rows"]);
    assert!(!wheel(&mut view, 1.0));
    // Back over the start of the text.
    assert!(wheel(&mut view, -118.75));
    assert_eq!(top(&view), (0, 0, 0.25));
    assert!(wheel(&mut view, -1.0));
    assert_eq!(top(&view), (0, 0, 0.0));
    assert!(!wheel(&mut view, -1.0));
    // Sideways there is nowhere to go.
    let sideways = Event::Scroll {
        wheel: crate::ui::Wheel {
            down: 0.0,
            right: 3.0,
            unit: crate::ui::WheelUnit::Notches(1.0),
        },
        x: 60.0,
        y: 60.0,
    };
    assert!(!send(&mut view, &sideways));
    assert!(view.extent_across(&window()).is_none());
}

#[test]
fn the_cursor_keeps_a_row_from_the_edge() {
    let mut view = forty_lines();
    for _ in 0..8 {
        press(&mut view, Key::Down);
    }
    assert_eq!(
        (top(&view), cursor(&mut view)),
        ((0, 0, 0.0), Some((8.0, 0.0)))
    );
    press(&mut view, Key::Down);
    assert_eq!(
        (top(&view), cursor(&mut view)),
        ((0, 18, 0.0), Some((8.0, 0.0)))
    );
    // What is typed at the end of the text makes new rows, and the window
    // follows them.
    let mut view = view_of("");
    for _ in 0..9 {
        for character in "a few words in a row ".chars() {
            send(&mut view, &Event::Text(character.to_string()));
            assert!(cursor(&mut view).is_some());
        }
    }
    assert_eq!(view.text.len_lines(), 1);
    assert_eq!(top(&view).0, 0);
    let rows = screen(&mut view);
    assert_eq!(
        rows.first().map(String::as_str),
        Some(" 1  a few words in a row")
    );
    view.cursor = 0;
    send(&mut view, &Event::Text("many words before it, ".repeat(4)));
    assert_eq!(cursor(&mut view), Some((5.0, 4.0)));
}

#[test]
fn a_cursor_in_the_row_below_the_window_does_not_show() {
    // Its place is the end of the last row that shows as well.
    let mut view = forty_lines();
    view.cursor = 3 * LINE + 18;
    assert_eq!(cursor(&mut view), None);
    view.cursor -= 1;
    assert_eq!(cursor(&mut view), Some((9.0, 17.0)));
}

#[test]
fn the_cursor_shows_behind_the_blank_that_ends_the_window() {
    // Twenty cells are full, and the blank takes the free one.
    let mut view = view_of("01234567890123456789 ");
    view.cursor = 20;
    assert_eq!(cursor(&mut view), Some((0.0, 20.0)));
    view.cursor = 21;
    // Two pixels wide at the edge, and not in the cell beyond it.
    assert_eq!(cursor(&mut view), Some((0.0, 20.75)));
    send(&mut view, &Event::Text("x".into()));
    assert_eq!(cursor(&mut view), Some((1.0, 1.0)));
}

#[test]
fn a_click_finds_the_text_of_the_row() {
    let text = "- an entry that is longer than the window\nend";
    let mut view = view_of(text);
    let click = |view: &mut TextView, clicks: u32, cell: f32, row: f32| {
        mouse(view, MouseAction::Press { clicks }, cell, row, false);
        mouse(view, MouseAction::Release, cell, row, false);
        let range = view.selection().unwrap_or(view.cursor..view.cursor);
        view.text.slice_to_string(range.clone()) + "|" + &text[range.end..][..3]
    };
    assert_eq!(click(&mut view, 1, 2.0, 1.0), "|lon");
    // Left of the row is its start, and right of it its last place.
    assert_eq!(click(&mut view, 1, 0.3, 1.0), "|lon");
    assert_eq!(click(&mut view, 1, 20.0, 1.0), "| wi");
    assert_eq!(click(&mut view, 1, 20.0, 0.0), "| lo");
    // Two clicks select the word and three the line with all its rows.
    assert_eq!(click(&mut view, 2, 5.0, 1.0), "longer| th");
    let line = &text[..text.find("end").expect("the end")];
    assert_eq!(click(&mut view, 3, 5.0, 1.0), format!("{line}|end"));
    // Below the text is its last row.
    assert_eq!(view.position_at(400.0, 150.0, &window()), text.len());
}

#[test]
fn a_selection_and_the_marks_go_over_the_break() {
    let text = "- an entry that is longer than the window\nend";
    let mut view = view_of(text);
    let word = |word: &str| text.find(word).expect("a word");
    let none = Marks::default();
    // The blank at the end of the row is a cell of the selection, the break
    // itself is nothing; a line ending is one more cell.
    view.anchor = Some(word("is"));
    view.cursor = word("than");
    assert_eq!(
        cells_in(&mut view, &none, DARK.selection),
        [(0.0, 16.0, 3.0), (1.0, 2.0, 7.0)]
    );
    view.cursor = word("end") + 1;
    assert_eq!(
        cells_in(&mut view, &none, DARK.selection),
        [
            (0.0, 16.0, 3.0),
            (1.0, 2.0, 16.0),
            (2.0, 2.0, 7.0),
            (3.0, 0.0, 1.0)
        ]
    );
    // A match over the break has a mark and a box on both rows, and an
    // excluded one two lines through it.
    view.anchor = None;
    view.cursor = 0;
    let range = word("is")..word("than");
    let matches = std::slice::from_ref(&range);
    let marks = Marks {
        scope: None,
        matches,
        current: Some(range.clone()),
        excluded: Vec::new(),
    };
    assert_eq!(
        cells_in(&mut view, &marks, DARK.search_match),
        [(0.0, 16.0, 3.0), (1.0, 2.0, 7.0)]
    );
    let boxes = cells_in(&mut view, &marks, DARK.cursor);
    assert_eq!(
        (boxes.len(), boxes[0], boxes[4]),
        (9, (0.0, 16.0, 3.0), (1.0, 2.0, 7.0))
    );
    let marks = Marks {
        excluded: vec![range.clone()],
        current: None,
        ..marks
    };
    assert!(cells_in(&mut view, &marks, DARK.search_match).is_empty());
    let extras = Extras {
        marks: Some(&marks),
        ..Extras::default()
    };
    let frame = view.frame_with(&window(), extras, Vec::new());
    let lines = quads_of(&frame);
    let lines = lines.iter().filter(|quad| quad.color == DARK.text);
    assert_eq!(lines.count(), 2);
    // Brackets on two rows of a line.
    let mut view = view_of("(some words that go on in brackets)");
    assert_eq!(
        cells_in(&mut view, &none, DARK.bracket_match),
        [(0.0, 0.0, 1.0), (1.0, 14.0, 1.0)]
    );
}

#[test]
fn a_rectangle_goes_over_the_rows_one_sees() {
    let mut view = view_of("one two three four five six seven\nab\n    indented words");
    assert_eq!(
        screen(&mut view),
        [
            " 1  one two three four",
            "    five six seven",
            " 2  ab",
            " 3      indented words"
        ]
    );
    let selected = |view: &TextView| -> Vec<String> {
        let cursors = view.all_cursors();
        let ranges = cursors.iter().map(|cursor| cursor.start()..cursor.end());
        ranges
            .map(|range| view.text.slice_to_string(range))
            .collect()
    };
    mouse(&mut view, PRESS, 4.0, 0.0, true);
    mouse(&mut view, MouseAction::Drag, 8.0, 0.0, true);
    assert_eq!(selected(&view), ["two "]);
    mouse(&mut view, MouseAction::Drag, 8.0, 1.0, true);
    assert_eq!(selected(&view), ["two ", " six"]);
    // The row without a character there gets no cursor.
    mouse(&mut view, MouseAction::Drag, 8.0, 3.0, true);
    assert_eq!(selected(&view), ["two ", " six", "inde"]);
    assert_eq!(cursor(&mut view), Some((0.0, 8.0)));
    mouse(&mut view, MouseAction::Release, 8.0, 3.0, true);
    // Upwards the same, with the primary cursor on the pointer's row.
    mouse(&mut view, PRESS, 9.0, 1.0, true);
    mouse(&mut view, MouseAction::Drag, 5.0, 0.0, true);
    assert_eq!(selected(&view), ["wo t", "six "]);
    assert_eq!(view.cursor, 5);
    mouse(&mut view, MouseAction::Release, 5.0, 0.0, true);
}

#[test]
fn a_cursor_is_cloned_to_the_next_row() {
    let text = "one two three four five six seven\nab\nmore words";
    let mut view = view_of(text);
    let word = |word: &str| text.find(word).expect("a word");
    let places = |view: &TextView| -> Vec<usize> {
        let cursors = view.all_cursors();
        cursors.iter().map(|cursor| cursor.cursor).collect()
    };
    view.cursor = word("two");
    run(&mut view, Command::AddCursorBelow);
    assert_eq!(places(&view), [word("two"), word(" six")]);
    run(&mut view, Command::AddCursorBelow);
    run(&mut view, Command::AddCursorBelow);
    let all = [word("two"), word(" six"), word("ab") + 2, word(" words")];
    assert_eq!(places(&view), all);
    // Each keeps the cell of the first one for Up and Down.
    let mut moved = view_of(text);
    moved.cursor = word("two");
    run(&mut moved, Command::AddCursorBelow);
    run(&mut moved, Command::AddCursorBelow);
    press(&mut moved, Key::Down);
    assert_eq!(places(&moved), all[1..]);
    // One that came to a short row has its cell from further above.
    let mut short = view_of(text);
    short.cursor = word(" six");
    press(&mut short, Key::Down);
    run(&mut short, Command::AddCursorBelow);
    assert_eq!(places(&short), all[2..]);
    // Below the last row there is none; upwards the clones go again.
    run(&mut view, Command::AddCursorBelow);
    assert_eq!(places(&view), all);
    run(&mut view, Command::AddCursorAbove);
    assert_eq!(places(&view), all[..3]);
    // A selection goes with it, over a row that is too short for it, and not
    // when it reaches over more than one row.
    let selected = |view: &TextView| -> Vec<String> {
        let cursors = view.all_cursors();
        let ranges = cursors.iter().filter_map(super::cursors::Cursor::selection);
        ranges
            .map(|range| view.text.slice_to_string(range))
            .collect()
    };
    let mut view = view_of(text);
    (view.anchor, view.cursor) = (Some(word("two")), word("two") + 3);
    run(&mut view, Command::AddCursorBelow);
    run(&mut view, Command::AddCursorBelow);
    assert_eq!(selected(&view), ["two", " si", " wo"]);
    let mut view = view_of(text);
    (view.anchor, view.cursor) = (Some(word("four")), word("five") + 4);
    assert!(!run(&mut view, Command::AddCursorBelow));
}

#[test]
fn switching_keeps_the_row_at_the_top_and_the_cursor_in_sight() {
    let mut view = forty_lines();
    wheel(&mut view, 31.5);
    assert_eq!(top(&view), (10, 18, 0.5));
    // The cursor is far above, and stays out of sight.
    assert!(run(&mut view, Command::ToggleWrapping));
    assert!(!view.wraps());
    assert_eq!((view.first_line(), cursor(&mut view)), (10, None));
    assert!(run(&mut view, Command::ToggleWrapping));
    assert_eq!((top(&view), view.wrapping()), ((10, 18, 0.5), None));
    // One in sight shows afterwards as well: the ninth line below the top is
    // the twenty-sixth row.
    run(&mut view, Command::ToggleWrapping);
    view.cursor = 19 * LINE + 12;
    assert_eq!(cursor(&mut view), Some((8.5, 12.0)));
    run(&mut view, Command::ToggleWrapping);
    assert_eq!(top(&view), (16, 18, 0.0));
    assert_eq!(cursor(&mut view), Some((8.0, 12.0)));
    // Up and Down start anew from where the cursors are now.
    view.cursor = 19 * LINE + 30;
    view.goal_column = Some(30);
    let mut other = Cursor::at(20 * LINE + 30, None, 0);
    other.goal_column = Some(30);
    view.others = vec![other];
    run(&mut view, Command::ToggleWrapping);
    assert_eq!(view.goal_column, None);
    assert_eq!(view.others, [Cursor::at(20 * LINE + 30, None, 0)]);
    // A change of the language that wraps the lines does the same.
    let mut view = forty_lines();
    view.choose_language(Language::Rust);
    view.cursor = 7 * LINE;
    view.goal_column = Some(3);
    view.rewrap(&window(), |view| view.choose_language(Language::Markdown));
    assert!(view.wraps() && view.goal_column.is_none());
    assert_eq!(cursor(&mut view), Some((8.0, 0.0)));
    // One between two languages of code changes nothing of it, also with the
    // cursor at the edge, where the wheel can leave it.
    view.choose_language(Language::Rust);
    view.goal_column = Some(3);
    view.scroll = Scroll::at(7, 0);
    view.rewrap(&window(), |view| view.choose_language(Language::Toml));
    assert_eq!(
        (view.scrolled(), view.goal_column),
        (Scroll::at(7, 0), Some(3))
    );
    assert_eq!(cursor(&mut view), Some((0.0, 0.0)));
}

#[test]
fn a_window_that_changes_its_width_and_back_stands_where_it_was() {
    let mut view = forty_lines();
    wheel(&mut view, 32.0);
    assert_eq!(top(&view), (10, 39, 0.0));
    // In a window with one row for a line that row has the place in it.
    let wide = Viewport {
        width: 1000,
        ..window()
    };
    let shown = &view.grid(&wide).rows[0].row;
    assert_eq!((shown.line, shown.bytes.len()), (10, LINE - 1));
    view.frame(&wide);
    assert_eq!(top(&view), (10, 39, 0.0));
}

#[test]
fn a_line_that_loses_the_row_at_the_top_shows_its_last_one_there() {
    // The primary cursor is further down, and another one takes the end of
    // the line at the top away.
    let mut view = forty_lines();
    wheel(&mut view, 32.5);
    assert_eq!(top(&view), (10, 39, 0.5));
    (view.anchor, view.cursor) = (Some(10 * LINE + 5), 10 * LINE + 47);
    view.add_cursor(12 * LINE + 3, None);
    send(&mut view, &Event::Text("x".to_owned()));
    assert_eq!(top(&view), (10, 0, 0.5));
    assert_eq!(screen(&mut view)[0], "11  line x");
}

#[test]
fn a_kept_place_is_a_row_of_the_text() {
    // Another window writes above, and the row at the top moves with its
    // text.
    let mut view = forty_lines();
    wheel(&mut view, 31.25);
    let mut away = ViewState::default();
    view.swap_state(&mut away);
    assert_eq!(top(&view), (0, 0, 0.0));
    press(&mut view, Key::Enter);
    press(&mut view, Key::Enter);
    view.swap_state(&mut away);
    assert_eq!(top(&view), (12, 18, 0.25));
    // The session names the line and the byte in it.
    let mut view = forty_lines();
    view.swap_state(&mut ViewState::at(0, None, Scroll::at(10, 18)));
    assert_eq!(top(&view), (10, 18, 0.0));
    // A place beyond the line, as after a change outside the editor, is its
    // last row, and one beyond the text the last of all.
    view.swap_state(&mut ViewState::at(0, None, Scroll::at(10, 500)));
    assert_eq!(top(&view), (10, 39, 0.0));
    view.swap_state(&mut ViewState::at(0, None, Scroll::at(99, 0)));
    assert_eq!((top(&view).0, screen(&mut view).len()), (39, 3));
    // Without wrapping it is a line, whatever is left of a row: the line
    // stays at the top when another window divides it.
    let mut view = forty_lines();
    view.set_wrapping(false);
    let mut away = ViewState::at(0, None, Scroll::at(10, 18));
    view.swap_state(&mut away);
    assert_eq!(view.first_line(), 10);
    view.swap_state(&mut away);
    view.cursor = 10 * LINE + 8;
    press(&mut view, Key::Enter);
    view.swap_state(&mut away);
    assert_eq!(view.first_line(), 10);
    // Where the lines are not wrapped now, the cells of Up and Down are
    // forgotten, which another window did.
    let mut view = forty_lines();
    view.goal_column = Some(9);
    let mut away = ViewState::default();
    view.swap_state(&mut away);
    view.swap_state(&mut away);
    assert_eq!(view.goal_column, Some(9));
    view.swap_state(&mut away);
    run(&mut view, Command::ToggleWrapping);
    view.swap_state(&mut away);
    assert_eq!(view.goal_column, None);
}

#[test]
fn the_bar_goes_to_the_rows_it_shows() {
    let mut random = Random(0x8C_0140);
    let words = [
        "a ",
        "word ",
        "longer words, ",
        "\u{4E2D}\u{6587}",
        "0123456789",
    ];
    for _ in 0..60 {
        let lines: Vec<String> = (0..random.below(60) + 20)
            .map(|_| {
                let count = random.pick(&[0, 1, 3, 12, 50]);
                (0..count).map(|_| random.pick(&words)).collect()
            })
            .collect();
        let mut view = view_of(&lines.join("\n"));
        let last = view.rows(&window()).last();
        let mut before = -1.0;
        // Down the whole text: the bar goes down with it, and brings the
        // window back to every place that it shows.
        while wheel(&mut view, random.pick(&[0.25, 0.8125, 1.0, 3.5])) {
            let extent = view.extent_down(&window()).expect("a long text");
            assert!(extent.place > before && extent.place <= extent.last);
            before = extent.place;
            let there = top(&view);
            view.scroll_down_to(extent.place, false, &window());
            let (line, start, part) = top(&view);
            assert_eq!((line, start), (there.0, there.1));
            assert!((part - there.2).abs() < 0.07, "{part} {there:?}");
            // By whole rows it is the nearer one, of two as near either.
            view.scroll_down_to(extent.place, true, &window());
            assert_eq!(top(&view).2, 0.0);
            if there.2 != 0.5 {
                let row = view.rows(&window()).at(view.top_byte());
                let back = usize::from(there.2 > 0.5);
                let row = view.rows(&window()).up(&row, back);
                assert_eq!(row.line_start + there.1, row.bytes.start);
                assert_eq!(row.line, there.0);
            }
            view.scroll_down_to(extent.place, false, &window());
        }
        let extent = view.extent_down(&window()).expect("a long text");
        assert_eq!(extent.place, extent.last);
        assert!(view.scroll_down_to(0.0, false, &window()));
        assert_eq!(top(&view), (0, 0, 0.0));
        assert!(view.scroll_down_to(extent.last, false, &window()));
        assert_eq!(top(&view).1, last.bytes.start - last.line_start);
        assert!(!view.scroll_down_to(extent.last * 2.0, false, &window()));
    }
    // A text whose rows all show has none, and one with a row too many has.
    let mut view = view_of(&"nineteen characters ".repeat(10));
    assert!(view.extent_down(&window()).is_none());
    view.text = Rope::from("nineteen characters ".repeat(11).as_str());
    assert!(view.extent_down(&window()).is_some());
}

#[test]
fn whatever_happens_the_cursor_is_where_the_window_shows_it() {
    let mut random = Random(0x8C_0047);
    let words = [
        "a",
        " ",
        "word ",
        "words, ",
        "\t",
        "- ",
        "\u{4E2D}\u{6587}",
        "e\u{301}",
        "\n",
        "\r\n",
        "0123456789012345678901234567",
    ];
    let keys = [
        Key::Up,
        Key::Down,
        Key::Left,
        Key::Right,
        Key::Home,
        Key::End,
        Key::LineStart,
        Key::LineEnd,
        Key::PageUp,
        Key::PageDown,
        Key::Backspace,
        Key::Delete,
        Key::Enter,
        Key::Tab,
    ];
    let commands = [
        Command::AddCursorBelow,
        Command::AddCursorAbove,
        Command::MoveLineDown,
        Command::DuplicateLine,
        Command::DeleteLine,
        Command::CommentLine,
        Command::ToggleWrapping,
        Command::ToggleWrapping,
        Command::Undo,
        Command::Redo,
        Command::ScrollPageDown,
    ];
    let mut moves = 0;
    for _ in 0..60 {
        let count = random.below(120);
        let text: String = (0..count).map(|_| random.pick(&words)).collect();
        let mut view = view_of(&text);
        if random.below(4) == 0 {
            view.choose_language(Language::Markdown);
        }
        for _ in 0..80 {
            let revealed = match random.below(10) {
                0 => {
                    let before = view.text.len_bytes();
                    send(&mut view, &Event::Text(random.pick(&words).into()));
                    view.text.len_bytes() != before
                }
                1 => {
                    wheel(&mut view, random.pick(&[-9.0, -1.3, 0.4, 2.0, 30.0]));
                    false
                }
                2 => {
                    let command = random.pick(&commands);
                    run(&mut view, command);
                    false
                }
                3 => {
                    let cell = random.pick(&[0.0, 3.5, 11.0, 19.0, 30.0]);
                    let row = random.pick(&[0.0, 1.0, 4.0, 9.0]);
                    let alt = random.below(3) == 0;
                    mouse(&mut view, PRESS, cell, row, alt);
                    mouse(&mut view, MouseAction::Drag, 6.0, 5.0, alt);
                    mouse(&mut view, MouseAction::Release, 6.0, 5.0, alt);
                    false
                }
                _ => {
                    let modifiers = Modifiers {
                        shift: random.below(4) == 0,
                        ..Modifiers::default()
                    };
                    let key = random.pick(&keys);
                    let before = view.cursor;
                    send(&mut view, &Event::Key { key, modifiers });
                    view.cursor != before
                }
            };
            let grid = view.grid(&window());
            let rows = view.rows(&window());
            // The rows of the window follow each other.
            for pair in grid.rows.windows(2) {
                assert_eq!(rows.down(&pair[0].row, 1), pair[1].row);
                assert_eq!(pair[0].top + 16.0, pair[1].top);
            }
            for cursor in view.all_cursors() {
                assert!(view.text.is_char_boundary(cursor.cursor));
                let row = rows.at(cursor.cursor);
                assert!(rows.end_of(&row) >= cursor.cursor, "{text:?}");
            }
            if revealed {
                let place = view.place_in(&grid, view.cursor);
                assert!(place.is_some(), "{text:?} {}", view.cursor);
                moves += 1;
            }
            view.frame(&window());
        }
    }
    assert!(moves > 1200, "{moves}");
}

#[test]
fn a_drag_beyond_the_side_goes_nowhere_and_one_below_by_rows() {
    let mut view = forty_lines();
    mouse(&mut view, PRESS, 5.0, 0.0, false);
    mouse(&mut view, MouseAction::Drag, 30.0, 1.0, false);
    // To the last place of the row, and nothing waits to go on.
    assert_eq!((view.anchor, view.cursor), (Some(5), 38));
    assert_eq!(top(&view), (0, 0, 0.0));
    assert!(view.drag_wait(Instant::now()).is_none());
    mouse(&mut view, MouseAction::Drag, 3.0, 11.0, false);
    assert_eq!(top(&view), (0, 39, 0.0));
    assert!(view.drag_wait(Instant::now()).is_some());
    assert_eq!(cursor(&mut view), Some((9.0, 3.0)));
    mouse(&mut view, MouseAction::Release, 3.0, 11.0, false);
}

#[test]
fn a_match_comes_to_the_middle_of_the_rows() {
    let mut view = forty_lines();
    // The third word of the second row of a line far below.
    let at = 30 * LINE + 27;
    view.show_match(at..at + 5, &window());
    assert_eq!((top(&view), view.cursor), ((29, 0, 0.0), at + 5));
    // However far it stands from the start of its line.
    assert_eq!(view.scrolled().across(), Scroll::default());
    // One that shows moves nothing.
    view.show_match(at - 9..at - 6, &window());
    assert_eq!(top(&view), (29, 0, 0.0));
    // A menu finds the cursor below its row, and what lies under a point.
    assert_eq!(view.below_cursor(&window()), (40.0 + 3.0 * 8.0, 5.0 * 16.0));
    assert!(view.is_chosen_at((40.0 + 9.0, 4.5 * 16.0), &window()));
    assert!(!view.is_chosen_at((40.0 + 41.0, 4.5 * 16.0), &window()));
    assert!(!view.is_chosen_at((40.0 + 9.0, 3.5 * 16.0), &window()));
}

#[test]
fn commands_on_lines_take_the_whole_line() {
    let mut view = forty_lines();
    let line = |view: &TextView, line: usize| {
        let text = view.text.to_string();
        text.lines().nth(line).map(str::to_owned)
    };
    // From the second row of a line.
    view.cursor = 2 * LINE + 25;
    run(&mut view, Command::MoveLineUp);
    let moved = line(&view, 1).expect("a line");
    assert!(moved.starts_with("line 02") && moved.ends_with("its rows"));
    assert_eq!(view.cursor, LINE + 25);
    run(&mut view, Command::DeleteLine);
    assert!(line(&view, 1).is_some_and(|line| line.starts_with("line 01")));
    // A comment goes to the next line in the same column, and Down goes on
    // from the cell that shows.
    view.choose_language(Language::Rust);
    view.set_wrapping(true);
    view.cursor = 25;
    run(&mut view, Command::CommentLine);
    assert_eq!(
        line(&view, 0).as_deref().map(|line| &line[..9]),
        Some("// line 0")
    );
    assert_eq!((view.cursor, view.goal_column), (LINE + 3 + 28, None));
}

/// Does `binding` in the window; returns whether anything changed.
fn bind(view: &mut TextView, binding: Binding) -> bool {
    run(view, Command::Binding(binding))
}

#[test]
fn the_bindings_of_macos_delete_and_select_by_rows() {
    let starts = |view: &TextView, start: &str| {
        let text = view.text.to_string();
        assert!(text.starts_with(start), "{:?}", &text[..60]);
    };
    // In the second row of the first line, in its first word.
    let mut view = forty_lines();
    view.cursor = 22;
    assert!(bind(&mut view, Binding::SelectRow));
    assert_eq!(view.selected(), Some(18..39));
    assert!(!bind(&mut view, Binding::SelectRow));
    assert!(bind(&mut view, Binding::SelectLine));
    assert_eq!(view.selected(), Some(0..LINE));
    let mut view = forty_lines();
    view.cursor = 22;
    assert!(bind(&mut view, Binding::DeleteToRowStart));
    starts(&view, "line 00 has words more words in it its rows\n");
    assert_eq!(view.cursor, 18);
    // The line has all of its rows.
    let mut view = forty_lines();
    view.cursor = 22;
    assert!(bind(&mut view, Binding::DeleteToLineEnd));
    starts(&view, "line 00 has words and \nline 01");
    assert!(bind(&mut view, Binding::DeleteToLineStart));
    starts(&view, "\nline 01");
    let mut view = forty_lines();
    view.cursor = 22;
    assert!(bind(&mut view, Binding::DeleteToRowStart));
    // From the edge of a row in the middle of its line a character goes, and
    // from the end of the line its ending.
    assert!(bind(&mut view, Binding::DeleteToRowStart));
    starts(&view, "line 00 has wordsmore words in it its rows\n");
    let mut view = forty_lines();
    view.cursor = 22;
    assert!(bind(&mut view, Binding::DeleteToRowEnd));
    starts(&view, "line 00 has words and its rows\n");
    view.cursor = "line 00 has words and its rows".len();
    assert!(bind(&mut view, Binding::DeleteToRowEnd));
    starts(&view, "line 00 has words and its rowsline 01");
}

#[test]
fn the_bindings_of_macos_scroll_and_leave_the_cursor() {
    let mut view = forty_lines();
    let row = |view: &TextView, row: f32| view.position_at(40.0, row * 16.0, &window());
    assert!(!bind(&mut view, Binding::ScrollRowUp));
    assert!(bind(&mut view, Binding::ScrollRowDown));
    assert!(bind(&mut view, Binding::ScrollRowDown));
    assert_eq!((view.cursor, row(&view, 0.0)), (0, 39));
    assert!(bind(&mut view, Binding::ScrollRowUp));
    assert_eq!((view.cursor, row(&view, 0.0)), (0, 18));
    // The row of the cursor comes to the middle of the ten, also from another
    // place where it shows, and a selection with all its rows.
    view.cursor = 20 * LINE;
    assert!(bind(&mut view, Binding::Center));
    assert_eq!(row(&view, 4.0), 20 * LINE);
    assert!(!bind(&mut view, Binding::Center));
    bind(&mut view, Binding::ScrollRowUp);
    assert!(bind(&mut view, Binding::Center));
    assert_eq!(row(&view, 4.0), 20 * LINE);
    view.anchor = Some(18 * LINE);
    assert!(bind(&mut view, Binding::Center));
    assert_eq!(row(&view, 1.0), 18 * LINE);
    // Of a longer one the start shows.
    view.anchor = Some(10 * LINE);
    assert!(bind(&mut view, Binding::Center));
    assert_eq!(row(&view, 0.0), 10 * LINE);
    assert_eq!(view.selected(), Some(10 * LINE..20 * LINE));
    // Without wrapping it comes into sight sideways as well.
    let mut view = view_of(&format!("{}\n{}", "x".repeat(80), "\n".repeat(40)));
    view.set_wrapping(false);
    view.cursor = 60;
    assert!(bind(&mut view, Binding::Center));
    let at = view.position_at(40.0, 0.0, &window());
    assert!((41..=60).contains(&at), "{at}");
}
