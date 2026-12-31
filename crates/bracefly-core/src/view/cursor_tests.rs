//! Tests of several cursors: typing, moves and merging, the mouse gestures, the
//! rectangle, the occurrence commands, cloning above and below, Escape, the
//! clipboard, the commands on lines and the frame.

use super::TextView;
use super::tests::{TestPlatform, click, command, command_on, press, press_with, typed, viewport};
use crate::file::LineEnding;
use crate::history::Caret;
use crate::lang::Language;
use crate::rope::Rope;
use crate::testing::{Random, glyphs_of, quads_of};
use crate::ui::{App, Command, Event, Key, Modifiers, MouseAction};

/// The colours of line numbers in the dark scheme of the test viewport.
const CURRENT_LINE_NUMBER: crate::frame::Color = crate::theme::DARK.current_line_number;
const LINE_NUMBER: crate::frame::Color = crate::theme::DARK.line_number;

/// The cursors in the order of the text, each with the other end of its
/// selection when it has one.
fn cursors(view: &TextView) -> Vec<(usize, Option<usize>)> {
    view.all_cursors()
        .iter()
        .map(|cursor| {
            (
                cursor.cursor,
                cursor.anchor.filter(|anchor| *anchor != cursor.cursor),
            )
        })
        .collect()
}

/// The places of the cursors, in the order of the text.
fn places(view: &TextView) -> Vec<usize> {
    cursors(view).iter().map(|(cursor, _)| *cursor).collect()
}

/// The mouse button at a cell and row of the test viewport with `modifiers`.
pub(super) fn mouse_with(
    view: &mut TextView,
    action: MouseAction,
    cell: f32,
    row: f32,
    modifiers: Modifiers,
) -> bool {
    view.handle(
        &Event::Mouse {
            action,
            x: 40.0 + cell * 8.0,
            y: row * 16.0 + 4.0,
            modifiers,
        },
        &viewport(160),
        &mut TestPlatform::default(),
    )
}

pub(super) const ALT: Modifiers = Modifiers {
    shift: false,
    control: false,
    alt: true,
};

const ALT_SHIFT: Modifiers = Modifiers {
    shift: true,
    control: false,
    alt: true,
};

/// A click with Alt and Shift, which adds or removes a cursor.
fn alt_shift_click(view: &mut TextView, cell: f32, row: f32) -> bool {
    let changed = mouse_with(view, MouseAction::Press { clicks: 1 }, cell, row, ALT_SHIFT);
    mouse_with(view, MouseAction::Release, cell, row, ALT_SHIFT);
    changed
}

/// A drag with Alt from one cell to another, which selects a rectangle.
fn alt_drag(view: &mut TextView, from: (f32, f32), to: (f32, f32)) {
    mouse_with(view, MouseAction::Press { clicks: 1 }, from.0, from.1, ALT);
    mouse_with(view, MouseAction::Drag, to.0, to.1, ALT);
    mouse_with(view, MouseAction::Release, to.0, to.1, ALT);
}

#[test]
fn typing_at_several_cursors_is_one_step_of_undo() {
    let mut view = TextView::new(Rope::from("ab\ncd\nef"));
    assert!(alt_shift_click(&mut view, 1.0, 1.0));
    assert!(alt_shift_click(&mut view, 1.0, 2.0));
    assert_eq!(places(&view), vec![0, 4, 7]);
    // The cursor added last is the primary one.
    assert_eq!(view.cursor, 7);
    typed(&mut view, "x");
    typed(&mut view, "y");
    assert_eq!(view.text.to_string(), "xyab\ncxyd\nexyf");
    assert_eq!(places(&view), vec![2, 8, 13]);
    // One undo takes back the word at every cursor.
    command(&mut view, Command::Undo);
    assert_eq!(view.text.to_string(), "ab\ncd\nef");
    assert_eq!((places(&view), view.cursor), (vec![0, 4, 7], 7));
    command(&mut view, Command::Redo);
    assert_eq!(view.text.to_string(), "xyab\ncxyd\nexyf");
    // A click without modifiers leaves one cursor.
    click(&mut view, 1, 0.0, 0.0, false);
    assert_eq!(places(&view), vec![0]);
}

#[test]
fn cursors_that_meet_are_merged() {
    let mut view = TextView::new(Rope::from("abc\nd"));
    alt_shift_click(&mut view, 3.0, 0.0);
    assert_eq!(places(&view), vec![0, 3]);
    press(&mut view, Key::End);
    assert_eq!(places(&view), vec![3]);
    // Backspace at two neighbouring cursors.
    let mut view = TextView::new(Rope::from("abcd"));
    press(&mut view, Key::Right);
    alt_shift_click(&mut view, 2.0, 0.0);
    press(&mut view, Key::Backspace);
    assert_eq!(
        (view.text.to_string().as_str(), places(&view)),
        ("cd", vec![0])
    );
    command(&mut view, Command::Undo);
    assert_eq!(
        (view.text.to_string().as_str(), places(&view)),
        ("abcd", vec![1, 2])
    );
    // Shift and the arrows extend every selection; selections that only
    // touch stay apart.
    press_with(&mut view, Key::Right, true);
    assert_eq!(cursors(&view), vec![(2, Some(1)), (3, Some(2))]);
}

#[test]
fn of_cursors_that_meet_the_oldest_stays() {
    // One after the other: in the first line, in the second, again in the
    // first and in the third.
    let mut view = TextView::new(Rope::from("abc\nd\ne"));
    press(&mut view, Key::Right);
    for (cell, row) in [(0.0, 1.0), (2.0, 0.0), (0.0, 2.0)] {
        alt_shift_click(&mut view, cell, row);
    }
    assert_eq!(places(&view), vec![1, 2, 4, 6]);
    press(&mut view, Key::Home);
    assert_eq!((places(&view), view.cursor), (vec![0, 4, 6], 6));
    press(&mut view, Key::Escape);
    assert_eq!(places(&view), vec![0]);
}

#[test]
fn what_comes_in_right_behind_a_selection_does_not_join_it() {
    // One cursor selects "cde" backwards, the other stands behind the "e".
    let mut view = TextView::new(Rope::from("abcdefg"));
    alt_shift_click(&mut view, 5.0, 0.0);
    view.others[0].cursor = 2;
    view.others[0].anchor = Some(5);
    assert_eq!(cursors(&view), vec![(2, Some(5)), (5, None)]);
    typed(&mut view, "x");
    assert_eq!(view.text.to_string(), "abxxfg");
    assert_eq!(places(&view), vec![3, 4]);
    command(&mut view, Command::Undo);
    assert_eq!(cursors(&view), vec![(2, Some(5)), (5, None)]);
    // Two selections that touch each get marks of their own.
    let mut view = TextView::new(Rope::from("abcabc"));
    view.choose_language(Language::Rust);
    press(&mut view, Key::Right);
    command(&mut view, Command::SelectAll);
    view.others = vec![view.current()];
    view.others[0].cursor = 3;
    view.anchor = Some(3);
    command(&mut view, Command::BlockComment);
    assert_eq!(view.text.to_string(), "/*abc*//*abc*/");
}

#[test]
fn cursors_that_meet_through_a_command_on_lines_become_one() {
    // Both columns lie in the blanks that go.
    let mut view = TextView::new(Rope::from("    ab\n"));
    press(&mut view, Key::Right);
    alt_shift_click(&mut view, 3.0, 0.0);
    assert_eq!(places(&view), vec![1, 3]);
    command(&mut view, Command::UnindentLines);
    assert_eq!(
        (view.text.to_string().as_str(), places(&view)),
        ("ab\n", vec![0])
    );
    typed(&mut view, "x");
    assert_eq!(view.text.to_string(), "xab\n");
    // Undo and Redo bring back what was before and after it.
    command(&mut view, Command::Undo);
    command(&mut view, Command::Undo);
    assert_eq!(places(&view), vec![1, 3]);
    command(&mut view, Command::Redo);
    assert_eq!(places(&view), vec![0]);
}

#[test]
fn whatever_happens_the_cursors_stay_apart_and_in_order() {
    const WORDS: [&str; 12] = [
        "a", "ab", " ", "    ", "\t", "(", "\"", "/*", "*/", "// ", "\u{E9}", "\r\n",
    ];
    const KEYS: [Key; 9] = [
        Key::Left,
        Key::Right,
        Key::Up,
        Key::Down,
        Key::Home,
        Key::End,
        Key::Backspace,
        Key::Delete,
        Key::Enter,
    ];
    const COMMANDS: [Command; 18] = [
        Command::AddCursorAbove,
        Command::AddCursorBelow,
        Command::AddCursorBelow,
        Command::AddNextOccurrence,
        Command::SelectAllOccurrences,
        Command::DuplicateLine,
        Command::DeleteLine,
        Command::MoveLineUp,
        Command::MoveLineDown,
        Command::IndentLines,
        Command::UnindentLines,
        Command::UnindentLines,
        Command::CommentLine,
        Command::BlockComment,
        Command::ExtendSelection,
        Command::ShrinkSelection,
        Command::Undo,
        Command::Redo,
    ];
    let mut random = Random(0x9C_0C55);
    let mut most = 0;
    for round in 0..150 {
        let count = 4 + random.below(60);
        let mut text: String = (0..count).map(|_| random.pick(&WORDS)).collect();
        for line in 0..random.below(8) {
            text.insert_str(0, ["    x = 1\r\n", "  x (y)\r\n"][line % 2]);
        }
        let mut view = TextView::new(Rope::from(text.as_str()));
        view.choose_language(random.pick(&[Language::Rust, Language::Html, Language::PlainText]));
        for _ in 0..40 {
            let before = cursors(&view);
            let action = match random.below(10) {
                0..3 => {
                    let (key, shift) = (random.pick(&KEYS), random.below(2) == 0);
                    press_with(&mut view, key, shift);
                    format!("{key:?}, {shift}")
                }
                3..5 => {
                    let text = random.pick(&["x", "(", ")", "\"", " "]);
                    typed(&mut view, text);
                    text.to_owned()
                }
                5 => {
                    let mut at = || {
                        let cell = random.pick(&[0.0, 1.0, 2.0, 5.0]);
                        (cell, random.pick(&[0.0, 1.0, 2.0, 4.0]))
                    };
                    let (from, to) = (at(), at());
                    let press = MouseAction::Press { clicks: 1 };
                    mouse_with(&mut view, press, from.0, from.1, ALT_SHIFT);
                    // The button is up at the next press.
                    mouse_with(&mut view, MouseAction::Drag, to.0, to.1, ALT_SHIFT);
                    format!("a drag from {from:?} to {to:?}")
                }
                _ => {
                    let which = random.pick(&COMMANDS);
                    command(&mut view, which);
                    format!("{which:?}")
                }
            };
            let all = view.all_cursors();
            most = most.max(all.len());
            assert!(view.others.is_sorted_by_key(|other| other.cursor));
            // None of them stands within the ending of a line.
            for place in all.iter().flat_map(|own| [Some(own.cursor), own.anchor]) {
                let is_inside = place.is_some_and(|at| view.text.is_inside_crlf(at));
                let text = view.text.to_string();
                assert!(
                    !is_inside,
                    "{place:?} in round {round} after {action} at {before:?}: {text:?}"
                );
            }
            for pair in all.windows(2) {
                let [one, next] = [pair[0], pair[1]].map(|cursor| {
                    let anchor = cursor.anchor.unwrap_or(cursor.cursor);
                    (cursor.cursor.min(anchor), cursor.cursor.max(anchor))
                });
                assert!(
                    one.1 <= next.0 && one != next,
                    "{one:?} and {next:?} in round {round} after {action} at {before:?}: {:?}",
                    view.text.to_string()
                );
            }
        }
        // Undo leads back to the text of the beginning, and Redo to that of
        // the end, once what was undone before is there again.
        while command(&mut view, Command::Redo) {}
        let end = view.text.to_string();
        while command(&mut view, Command::Undo) {}
        assert_eq!(view.text.to_string(), text, "round {round}");
        while command(&mut view, Command::Redo) {}
        assert_eq!(view.text.to_string(), end, "round {round}");
    }
    assert!(most > 8, "at most {most} cursors");
}

/// In a text with both kinds of line endings a line feed alone is no part of the other kind:
/// a cursor in the middle of one ended the editor with the next key.
#[test]
fn an_occurrence_takes_no_part_of_a_line_ending() {
    for all in [false, true] {
        let mut view = TextView::new(Rope::from("a\nb\r\n  c\n  d\r\n"));
        press_with(&mut view, Key::End, false);
        press_with(&mut view, Key::Right, true);
        assert_eq!(view.selection(), Some(1..2));
        if all {
            assert!(command(&mut view, Command::SelectAllOccurrences));
        } else {
            assert!(command(&mut view, Command::AddNextOccurrence));
            assert!(!command(&mut view, Command::AddNextOccurrence));
        }
        let own = cursors(&view);
        assert_eq!(own, [(2, Some(1)), (9, Some(8))]);
        typed(&mut view, "x");
        typed(&mut view, " ");
        assert_eq!(view.text.to_string(), "ax b\r\n  cx   d\r\n");
    }
    // The same for a carriage return that stands alone in one place.
    let mut view = TextView::new(Rope::from("a\rb a\r\na\r"));
    press_with(&mut view, Key::Right, true);
    press_with(&mut view, Key::Right, true);
    assert_eq!(view.selection(), Some(0..2));
    assert!(command(&mut view, Command::SelectAllOccurrences));
    assert_eq!(cursors(&view), [(2, Some(0)), (9, Some(7))]);
}

#[test]
fn alt_shift_click_adds_and_removes_cursors() {
    let mut view = TextView::new(Rope::from("one\ntwo"));
    assert!(alt_shift_click(&mut view, 1.0, 1.0));
    assert_eq!(places(&view), vec![0, 5]);
    // A click on a cursor removes it, but never the last one.
    assert!(alt_shift_click(&mut view, 1.0, 1.0));
    assert_eq!(places(&view), vec![0]);
    assert!(!alt_shift_click(&mut view, 0.0, 0.0));
    assert_eq!(places(&view), vec![0]);
    // A drag after the press gives the new cursor a selection and keeps the
    // others.
    mouse_with(
        &mut view,
        MouseAction::Press { clicks: 1 },
        0.0,
        1.0,
        ALT_SHIFT,
    );
    mouse_with(&mut view, MouseAction::Drag, 2.0, 1.0, ALT_SHIFT);
    mouse_with(&mut view, MouseAction::Release, 2.0, 1.0, ALT_SHIFT);
    assert_eq!(cursors(&view), vec![(0, None), (6, Some(4))]);
}

#[test]
fn alt_and_a_drag_select_a_rectangle() {
    let text = "abcdef\nab\nabcdef";
    let mut view = TextView::new(Rope::from(text));
    alt_drag(&mut view, (1.0, 0.0), (4.0, 2.0));
    // The short line is selected to its end; the cursor of the pointer's
    // line is the primary one.
    assert_eq!(
        cursors(&view),
        vec![(4, Some(1)), (9, Some(8)), (14, Some(11))]
    );
    assert_eq!(view.cursor, 14);
    // A line that ends before the rectangle gets no cursor while the others
    // have a selection.
    alt_drag(&mut view, (3.0, 0.0), (5.0, 2.0));
    assert_eq!(cursors(&view), vec![(5, Some(3)), (15, Some(13))]);
    // A rectangle without width keeps a cursor on every line, at the end of
    // a shorter one, and typing goes to all of them.
    alt_drag(&mut view, (4.0, 0.0), (4.0, 2.0));
    assert_eq!(places(&view), vec![4, 9, 14]);
    typed(&mut view, "|");
    assert_eq!(view.text.to_string(), "abcd|ef\nab|\nabcd|ef");
    // A drag upwards makes the top line the primary one.
    let mut view = TextView::new(Rope::from(text));
    alt_drag(&mut view, (2.0, 2.0), (4.0, 0.0));
    assert_eq!(view.cursor, 4);
}

#[test]
fn the_occurrence_commands_add_and_remove_selections() {
    let mut view = TextView::new(Rope::from("foo foobar Foo foo"));
    // The first press selects the word at the cursor.
    assert!(command(&mut view, Command::AddNextOccurrence));
    assert_eq!(cursors(&view), vec![(3, Some(0))]);
    // The next one finds whole words in the same case only.
    assert!(command(&mut view, Command::AddNextOccurrence));
    assert_eq!(cursors(&view), vec![(3, Some(0)), (18, Some(15))]);
    assert_eq!(view.cursor, 18);
    // After the end the search starts again, and finds only what is
    // already selected.
    assert!(!command(&mut view, Command::AddNextOccurrence));
    assert!(command(&mut view, Command::RemoveLastOccurrence));
    assert_eq!(cursors(&view), vec![(3, Some(0))]);
    assert!(command(&mut view, Command::RemoveLastOccurrence));
    assert_eq!(cursors(&view), vec![(3, None)]);
    // A selection made otherwise is found inside other words too.
    press(&mut view, Key::Home);
    for _ in 0..3 {
        press_with(&mut view, Key::Right, true);
    }
    assert!(command(&mut view, Command::AddNextOccurrence));
    assert_eq!(cursors(&view), vec![(3, Some(0)), (7, Some(4))]);
    // Select All Occurrences of the word at a cursor puts its cursors in
    // place of the others.
    press(&mut view, Key::Left);
    press(&mut view, Key::End);
    assert!(command(&mut view, Command::SelectAllOccurrences));
    assert_eq!(cursors(&view), vec![(3, Some(0)), (18, Some(15))]);
    assert_eq!(view.cursor, 18);
    // The word at the primary cursor takes the place of all cursors in it.
    let mut view = TextView::new(Rope::from("foobar foobar"));
    press(&mut view, Key::Right);
    alt_shift_click(&mut view, 4.0, 0.0);
    alt_shift_click(&mut view, 8.0, 0.0);
    alt_shift_click(&mut view, 5.0, 0.0);
    assert_eq!(places(&view), vec![1, 4, 5, 8]);
    assert!(command(&mut view, Command::AddNextOccurrence));
    assert_eq!(cursors(&view), vec![(6, Some(0)), (8, None)]);
}

#[test]
fn cursors_are_cloned_above_and_below_in_layers() {
    let mut view = TextView::new(Rope::from("abcd\nab\nabcd\nabcd"));
    for _ in 0..3 {
        press(&mut view, Key::Right);
    }
    // A clone keeps the column of its chain, at the end of a shorter line.
    for _ in 0..3 {
        assert!(command(&mut view, Command::AddCursorBelow));
    }
    assert_eq!(places(&view), vec![3, 7, 11, 16]);
    assert_eq!(view.cursor, 16);
    // The other direction takes the clones back, the last press first.
    assert!(command(&mut view, Command::AddCursorAbove));
    assert_eq!(places(&view), vec![3, 7, 11]);
    assert!(command(&mut view, Command::AddCursorAbove));
    assert!(command(&mut view, Command::AddCursorAbove));
    assert_eq!(places(&view), vec![3]);
    assert!(!command(&mut view, Command::AddCursorAbove));
    // Another command forgets the presses: after a move, Above clones
    // instead of taking the clone of Below back.
    assert!(command(&mut view, Command::AddCursorBelow));
    press(&mut view, Key::Left);
    assert!(command(&mut view, Command::AddCursorAbove));
    assert_eq!(places(&view), vec![1, 2, 6]);
    // A clone onto another cursor is not added.
    let mut view = TextView::new(Rope::from("abcd\nabcd\nabcd"));
    press(&mut view, Key::Right);
    alt_shift_click(&mut view, 1.0, 1.0);
    assert!(command(&mut view, Command::AddCursorBelow));
    assert_eq!(places(&view), vec![1, 6, 11]);
    // Nor is one onto another clone of the same press: the end of a short
    // line is the place for all cells behind it.
    let mut view = TextView::new(Rope::from("abcd\na\nabcd"));
    press(&mut view, Key::Right);
    press(&mut view, Key::Right);
    alt_shift_click(&mut view, 4.0, 0.0);
    assert!(command(&mut view, Command::AddCursorBelow));
    assert_eq!(places(&view), vec![2, 4, 6]);
    assert!(command(&mut view, Command::AddCursorBelow));
    assert_eq!(places(&view), vec![2, 4, 6, 9]);
    // A selection that passes over a short line gets there before the
    // cursor on that line, whose cell lies in it.
    let mut view = TextView::new(Rope::from("abcdef\na\nabcdef"));
    alt_shift_click(&mut view, 1.0, 1.0);
    (view.others[0].cursor, view.others[0].anchor) = (5, Some(2));
    view.goal_column = Some(4);
    assert_eq!(cursors(&view), vec![(5, Some(2)), (8, None)]);
    assert!(command(&mut view, Command::AddCursorBelow));
    assert_eq!(
        cursors(&view),
        vec![(5, Some(2)), (8, None), (14, Some(11))]
    );
    // A selection is cloned between the same columns, past a line too short
    // for it.
    let mut view = TextView::new(Rope::from("abcd\na\nabcd"));
    press(&mut view, Key::Right);
    press_with(&mut view, Key::Right, true);
    press_with(&mut view, Key::Right, true);
    assert!(command(&mut view, Command::AddCursorBelow));
    assert_eq!(cursors(&view), vec![(3, Some(1)), (10, Some(8))]);
}

#[test]
fn escape_keeps_the_oldest_cursor_without_its_selection() {
    let mut view = TextView::new(Rope::from("ab\ncd\nef"));
    alt_shift_click(&mut view, 1.0, 1.0);
    alt_shift_click(&mut view, 1.0, 2.0);
    press_with(&mut view, Key::Left, true);
    assert_eq!(cursors(&view).len(), 3);
    press(&mut view, Key::Escape);
    assert_eq!(cursors(&view), vec![(0, None)]);
    press_with(&mut view, Key::Right, true);
    press(&mut view, Key::Escape);
    assert_eq!(cursors(&view), vec![(1, None)]);
    assert!(!view.handle(
        &Event::Key {
            key: Key::Escape,
            modifiers: Modifiers::default(),
        },
        &viewport(160),
        &mut TestPlatform::default(),
    ));
}

/// The cursor that stays can be out of sight, and the window goes to it.
#[test]
fn escape_shows_the_cursor_that_stays() {
    let text = vec!["line"; 60].join("\n");
    let mut view = TextView::new(Rope::from(text));
    view.scroll_to_line(40);
    view.add_cursor(45 * 5, None);
    assert_eq!((view.first_line(), places(&view)), (40, vec![0, 45 * 5]));
    press(&mut view, Key::Escape);
    assert_eq!((view.first_line(), places(&view)), (0, vec![0]));
}

#[test]
fn several_cursors_copy_and_paste_one_line_each() {
    let mut view = TextView::new(Rope::from("one\ntwo\nthree"));
    let mut platform = TestPlatform::default();
    alt_drag(&mut view, (0.0, 0.0), (3.0, 2.0));
    command_on(&mut view, Command::Copy, &mut platform);
    assert_eq!(platform.clipboard.as_deref(), Some("one\ntwo\nthr"));
    // As many pieces as cursors: each cursor gets its own.
    alt_drag(&mut view, (0.0, 0.0), (0.0, 2.0));
    command_on(&mut view, Command::Paste, &mut platform);
    assert_eq!(view.text.to_string(), "oneone\ntwotwo\nthrthree");
    // Otherwise every cursor gets the whole text.
    let mut view = TextView::new(Rope::from("x\ny"));
    let mut platform = TestPlatform {
        clipboard: Some("a\nb\nc".to_owned()),
        ..TestPlatform::default()
    };
    alt_shift_click(&mut view, 1.0, 1.0);
    command_on(&mut view, Command::Paste, &mut platform);
    assert_eq!(view.text.to_string(), "a\nb\ncx\nya\nb\nc");
    // Without selections the cursors copy their whole lines, which go above
    // the lines of the cursors again; Cut takes the lines away.
    let mut view = TextView::new(Rope::from("one\ntwo\nthree"));
    let mut platform = TestPlatform::default();
    alt_shift_click(&mut view, 0.0, 2.0);
    command_on(&mut view, Command::Copy, &mut platform);
    assert_eq!(platform.clipboard.as_deref(), Some("one\nthree\n"));
    command_on(&mut view, Command::Paste, &mut platform);
    assert_eq!(view.text.to_string(), "one\none\ntwo\nthree\nthree");
    command_on(&mut view, Command::Undo, &mut platform);
    command_on(&mut view, Command::Cut, &mut platform);
    assert_eq!(view.text.to_string(), "two");
}

#[test]
fn copied_pieces_that_are_not_as_many_as_the_cursors_count_by_their_lines() {
    // Two pieces, of which one has two lines, for three cursors.
    let mut view = TextView::new(Rope::from("a\nb\nc"));
    let mut platform = TestPlatform::default();
    view.set_carets(&[
        Caret {
            cursor: 5,
            anchor: Some(4),
        },
        Caret {
            cursor: 3,
            anchor: Some(0),
        },
    ]);
    command_on(&mut view, Command::Copy, &mut platform);
    assert_eq!(platform.clipboard.as_deref(), Some("a\nb\nc"));
    let at = |cursor| Caret {
        cursor,
        anchor: None,
    };
    view.set_carets(&[at(1), at(3), at(5)]);
    command_on(&mut view, Command::Paste, &mut platform);
    assert_eq!(view.text.to_string(), "aa\nbb\ncc");
    // As pieces they go to two cursors, and as a whole to four.
    let mut paste = |cursors: &[Caret]| {
        command(&mut view, Command::Undo);
        view.set_carets(cursors);
        command_on(&mut view, Command::Paste, &mut platform);
        view.text.to_string()
    };
    assert_eq!(paste(&[at(1), at(5)]), "aa\nb\nb\ncc");
    let all = "a\nb\nc";
    assert_eq!(
        paste(&[at(0), at(1), at(2), at(5)]),
        format!("{all}a{all}\n{all}b\nc{all}")
    );
}

#[test]
fn the_commands_on_lines_work_on_the_lines_of_every_cursor() {
    let mut view = TextView::new(Rope::from("a\nb\nc\nd"));
    alt_shift_click(&mut view, 0.0, 2.0);
    command(&mut view, Command::MoveLineDown);
    assert_eq!(view.text.to_string(), "b\na\nd\nc");
    assert_eq!(places(&view), vec![2, 6]);
    command(&mut view, Command::DeleteLine);
    assert_eq!(view.text.to_string(), "b\nd");
    // Both commands are one step of undo each.
    command(&mut view, Command::Undo);
    assert_eq!(view.text.to_string(), "b\na\nd\nc");
    command(&mut view, Command::Undo);
    assert_eq!(view.text.to_string(), "a\nb\nc\nd");
    command(&mut view, Command::DuplicateLine);
    assert_eq!(view.text.to_string(), "a\na\nb\nc\nc\nd");
    // Tab gives each cursor its spaces; Shift and Tab unindents the lines
    // of all cursors.
    let mut view = TextView::new(Rope::from("    a\n    b\n    c"));
    alt_shift_click(&mut view, 0.0, 2.0);
    press_with(&mut view, Key::Tab, true);
    assert_eq!(view.text.to_string(), "a\n    b\nc");
    press(&mut view, Key::Tab);
    assert_eq!(view.text.to_string(), "    a\n    b\n    c");
}

/// The view of `text` with `cursors`, each with the other end of its selection.
fn with_cursors(text: &str, cursors: &[(usize, Option<usize>)]) -> TextView {
    let mut view = TextView::new(Rope::from(text));
    let (first, rest) = cursors.split_first().expect("a cursor");
    (view.cursor, view.anchor) = *first;
    for (cursor, anchor) in rest {
        view.add_cursor(*cursor, *anchor);
    }
    view
}

/// A selection of whole lines, as a triple click makes one, ends at the start of the line
/// below them. It stays on its lines however often they move.
#[test]
fn a_selection_of_whole_lines_moves_with_them() {
    let text = "zero\none\ntwo\nthree\nfour";
    for backwards in [false, true] {
        let turned = |cursor: (usize, Option<usize>)| match cursor {
            (cursor, Some(anchor)) if backwards => (anchor, Some(cursor)),
            own => own,
        };
        let mut view = with_cursors(text, &[turned((13, Some(9)))]);
        assert!(command(&mut view, Command::MoveLineUp));
        assert_eq!(view.text.to_string(), "zero\ntwo\none\nthree\nfour");
        assert_eq!(cursors(&view), [turned((9, Some(5)))]);
        assert!(command(&mut view, Command::MoveLineUp));
        assert_eq!(view.text.to_string(), "two\nzero\none\nthree\nfour");
        assert_eq!(cursors(&view), [turned((4, Some(0)))]);
        assert!(!command(&mut view, Command::MoveLineUp));
        for _ in 0..2 {
            assert!(command(&mut view, Command::MoveLineDown));
        }
        assert_eq!(view.text.to_string(), text);
        assert_eq!(cursors(&view), [turned((13, Some(9)))]);
    }
    // The line that moves up right below it leaves its end alone.
    let mut view = with_cursors(text, &[(9, Some(5)), (13, None)]);
    assert!(command(&mut view, Command::MoveLineUp));
    assert_eq!(view.text.to_string(), "one\nzero\nthree\ntwo\nfour");
    assert_eq!(cursors(&view), [(4, Some(0)), (9, None)]);
    // The last line has no ending, and the end of its selection is on it.
    let mut view = with_cursors("one\ntwo", &[(7, Some(4))]);
    assert!(command(&mut view, Command::MoveLineUp));
    assert_eq!(view.text.to_string(), "two\none");
    assert_eq!(cursors(&view), [(3, Some(0))]);
}

#[test]
fn a_line_that_goes_leaves_nothing_selected() {
    let mut view = with_cursors("abcdef\nghijkl\n", &[(3, Some(0))]);
    assert!(command(&mut view, Command::DeleteLine));
    assert_eq!(view.text.to_string(), "ghijkl\n");
    assert_eq!(cursors(&view), [(3, None)]);
    // Undo brings the selection back with the line.
    command(&mut view, Command::Undo);
    assert_eq!(cursors(&view), [(3, Some(0))]);
}

/// Cut takes the line ending before the line only where it has none of its own.
#[test]
fn cut_without_a_selection_takes_the_line_with_its_own_ending() {
    for (text, cursor, left, back) in [
        ("a\nb\n", 2, "a\n", "a\nb\n"),
        ("a\r\nb\r\n", 3, "a\r\n", "a\r\nb\r\n"),
        ("a\nb", 2, "a", "b\na"),
        ("a\n\n", 2, "a\n", "a\n\n"),
        ("b\n", 0, "", "b\n"),
    ] {
        let mut view = with_cursors(text, &[(cursor, None)]);
        if text.contains('\r') {
            view.line_ending = LineEnding::CrLf;
        }
        let mut platform = TestPlatform::default();
        assert!(
            command_on(&mut view, Command::Cut, &mut platform),
            "{text:?}"
        );
        assert_eq!(view.text.to_string(), left, "{text:?}");
        command_on(&mut view, Command::Paste, &mut platform);
        assert_eq!(view.text.to_string(), back, "{text:?}");
    }
}

/// What stood between a CR and an LF can go, and the two are one line ending then: the
/// cursor stands before it, and the next key finds a place that is one.
#[test]
fn no_cursor_stays_between_the_halves_of_a_line_ending() {
    let next = [
        (Key::Right, true),
        (Key::Left, true),
        (Key::Delete, true),
        (Key::Backspace, true),
        (Key::Enter, false),
        (Key::Right, false),
    ];
    for (key, control) in next {
        for deletes in [Key::Backspace, Key::Delete] {
            let mut view = TextView::new(Rope::from("10%\rdone\n    end\n"));
            view.cursor = if deletes == Key::Delete { 4 } else { 8 };
            let modifiers = Modifiers {
                control: true,
                ..Modifiers::default()
            };
            let mut platform = TestPlatform::default();
            let mut send = |view: &mut TextView, event: &Event| {
                view.handle(event, &viewport(160), &mut platform);
            };
            send(
                &mut view,
                &Event::Key {
                    key: deletes,
                    modifiers,
                },
            );
            assert_eq!(view.text.to_string(), "10%\r\n    end\n");
            assert_eq!(cursors(&view), [(3, None)]);
            let modifiers = Modifiers {
                control,
                ..Modifiers::default()
            };
            send(&mut view, &Event::Key { key, modifiers });
            send(&mut view, &Event::Command(Command::ExtendSelection));
            send(&mut view, &Event::Text(" ".to_owned()));
        }
    }
    // The last line gets an ending when it goes up, which its CR becomes a part of.
    let mut view = with_cursors("one\ntwo\r", &[(8, None)]);
    assert!(command(&mut view, Command::MoveLineUp));
    assert_eq!(view.text.to_string(), "two\r\none");
    assert_eq!(cursors(&view), [(3, None)]);
}

#[test]
fn a_command_on_lines_forgets_the_cells_that_up_and_down_keep() {
    let long = "abcdefghijkl";
    for (which, key, cell) in [
        (Command::MoveLineUp, Key::Down, 5),
        (Command::MoveLineDown, Key::Up, 5),
        (Command::IndentLines, Key::Up, 9),
        (Command::UnindentLines, Key::Down, 1),
    ] {
        let text = format!("{long}\n    x\n{long}");
        let mut view = TextView::new(Rope::from(text));
        press(&mut view, Key::End);
        press(&mut view, Key::Down);
        assert_eq!(view.goal_column, Some(12));
        assert!(command(&mut view, which));
        assert_eq!(view.column_of(view.cursor), cell, "{which:?}");
        press(&mut view, key);
        assert_eq!(view.column_of(view.cursor), cell, "{which:?}");
    }
}

#[test]
fn the_window_follows_only_the_primary_cursor() {
    let text = vec!["line"; 60].join("\n");
    let mut view = TextView::new(Rope::from(text.as_str()));
    // One cursor far below the window, and one in it, added last.
    view.cursor = 50 * 5;
    view.scroll_to_line(10);
    alt_shift_click(&mut view, 1.0, 5.0);
    assert_eq!(places(&view), [15 * 5 + 1, 50 * 5]);
    typed(&mut view, "x");
    press(&mut view, Key::Left);
    assert_eq!(view.first_line(), 10);
    assert_eq!(places(&view), [15 * 5 + 1, 50 * 5 + 1]);
}

#[test]
fn every_cursor_is_drawn_with_its_line() {
    let mut view = TextView::new(Rope::from("ab\ncd\nef"));
    alt_shift_click(&mut view, 1.0, 2.0);
    let frame = view.frame(&viewport(160));
    let bars: Vec<(f32, f32)> = quads_of(&frame)
        .iter()
        .filter(|quad| quad.rect.width == 2.0)
        .map(|quad| (quad.rect.x, quad.rect.y))
        .collect();
    assert_eq!(bars, vec![(40.0, 0.0), (48.0, 32.0)]);
    let bright: Vec<char> = glyphs_of(&frame)
        .iter()
        .filter(|glyph| glyph.color == CURRENT_LINE_NUMBER)
        .map(|glyph| glyph.character)
        .collect();
    assert_eq!(bright, vec!['1', '3']);
    assert!(
        glyphs_of(&frame)
            .iter()
            .any(|glyph| glyph.color == LINE_NUMBER && glyph.character == '2')
    );
}

/// A cursor without a selection means its line, which gets no marks around
/// those of a selection in it.
#[test]
fn block_comment_nests_no_marks_beside_a_selection() {
    let mut view = TextView::new(Rope::from("let a = b;\nc();\nd();"));
    view.choose_language(Language::JavaScript);
    // `a` selected and a cursor behind `b`, then `c();` with its line ending
    // and a cursor in the line after that.
    let carets = [(5, Some(4)), (9, None), (16, Some(11)), (18, None)];
    let carets = carets.map(|(cursor, anchor)| Caret { cursor, anchor });
    for order in [[0, 1, 2, 3], [3, 2, 1, 0]] {
        view.set_carets(&order.map(|index: usize| carets[index]));
        command(&mut view, Command::BlockComment);
        let text = view.text.slice_to_string(0..view.text.len_bytes());
        assert_eq!(text, "let /*a*/ = b;\n/*c();\n*//* d(); */");
        command(&mut view, Command::Undo);
    }
    // A selection further down leaves the lines above it alone.
    view.set_carets(&[(9, None), (12, Some(11))].map(|(cursor, anchor)| Caret { cursor, anchor }));
    command(&mut view, Command::BlockComment);
    let text = view.text.slice_to_string(0..view.text.len_bytes());
    assert_eq!(text, "/* let a = b; */\n/*c*/();\nd();");
}

#[test]
fn block_comment_marks_a_line_with_several_cursors_once() {
    let mut view = TextView::new(Rope::from("  let a = b;\n  c();"));
    view.choose_language(Language::JavaScript);
    // Behind `a`, behind `b` and behind `c`.
    view.set_carets(&[7, 11, 16].map(|cursor| Caret {
        cursor,
        anchor: None,
    }));
    let text = |view: &TextView| view.text.slice_to_string(0..view.text.len_bytes());
    command(&mut view, Command::BlockComment);
    assert_eq!(text(&view), "  /* let a = b; */\n  /* c(); */");
    // The cursors go with their letters.
    assert_eq!(places(&view), [10, 14, 25]);
    command(&mut view, Command::BlockComment);
    assert_eq!(text(&view), "  let a = b;\n  c();");
    assert_eq!(places(&view), [7, 11, 16]);
    command(&mut view, Command::Undo);
    assert_eq!(text(&view), "  /* let a = b; */\n  /* c(); */");
    assert_eq!(places(&view), [10, 14, 25]);
}

/// Another program can keep the clipboard for itself. Cut then leaves what it
/// could not put there, and Paste brings what was there before.
#[test]
fn cut_leaves_what_the_clipboard_does_not_take() {
    for (text, is_dragged) in [("one\ntwo", false), ("one\ntwo\nthree", true)] {
        let mut view = TextView::new(Rope::from(text));
        let mut platform = TestPlatform {
            clipboard: Some("before".to_owned()),
            clipboard_is_taken: true,
            ..TestPlatform::default()
        };
        if is_dragged {
            alt_drag(&mut view, (0.0, 0.0), (2.0, 2.0));
        }
        command_on(&mut view, Command::Cut, &mut platform);
        command_on(&mut view, Command::Copy, &mut platform);
        assert_eq!(view.text.to_string(), text);
        assert_eq!(platform.clipboard.as_deref(), Some("before"));
        platform.clipboard_is_taken = false;
        command_on(&mut view, Command::Cut, &mut platform);
        assert_ne!(view.text.to_string(), text);
    }
}

/// The search reads the text in pieces, and a selection can be longer than one
/// of them.
#[test]
fn an_occurrence_is_found_wherever_the_pieces_of_the_text_end() {
    let mut random = Random(0x5EED);
    for _ in 0..200 {
        let length = 1 + random.below(3_000);
        let text: String = (0..length)
            .map(|_| random.pick(&['a', 'b', 'ü', '\n']))
            .collect();
        let view = TextView::new(Rope::from(text.as_str()));
        let boundary = |at: usize| (at..=text.len()).find(|at| text.is_char_boundary(*at));
        let start = boundary(random.below(text.len())).unwrap_or(0);
        let end = boundary((start + 1 + random.below(1_500)).min(text.len()));
        let pattern = &text[start..end.unwrap_or(text.len())];
        let from = boundary(random.below(text.len())).unwrap_or(0);
        let expected = (!pattern.is_empty())
            .then(|| text[from..].find(pattern))
            .flatten()
            .map(|at| from + at..from + at + pattern.len());
        assert_eq!(
            view.find(pattern, from, false),
            expected,
            "{pattern:?} from {from}"
        );
    }
}
