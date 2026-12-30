//! Tests of the tidying at a save: which lines lose their blanks, the line
//! break at the end, undo and redo around it, and what goes on over it.

use std::path::PathBuf;

use super::super::changes::{common_end, common_start};
use super::super::cursor_tests::{ALT, mouse_with};
use super::super::helper_tests::shown;
use super::super::tests::{command, mouse, press, press_with, typed, viewport};
use super::{FEW, TextView, touched};
use crate::editorconfig::Properties;
use crate::file::{LineEnding, TextFile};
use crate::history::{Caret, Change, EditKind};
use crate::lang::Language;
use crate::replacements::SINGLE;
use crate::testing::Random;
use crate::ui::{Command, Key, MouseAction};

const TRIM: &str = "trim_trailing_whitespace = true\n";
const BREAK: &str = "insert_final_newline = true\n";

/// A view of a file with `text`, of which `.editorconfig` says `pairs`.
fn opened(pairs: &str, text: &str) -> TextView {
    let file = TextFile::decode(text.as_bytes()).expect("text");
    TextView::of_file(file, PathBuf::from("/a.js"), Properties::of_pairs(pairs))
}

/// Has the text of `view` say what `marked` says, in one step of undo with the
/// cursor at `‸` and the selection from `¦`: written anew as a whole, or
/// without `whole` only between the first and the last difference.
fn change(view: &mut TextView, marked: &str, whole: bool) {
    let old = view.text.to_string();
    let new = marked.replace(['‸', '¦'], "");
    let (mut start, mut end) = (0, 0);
    if !whole {
        start = common_start(&old, &new);
        end = common_end(&old, &new, old.len().min(new.len()) - start);
    }
    let change = Change {
        at: start,
        removed: old[start..old.len() - end].to_owned(),
        inserted: new[start..new.len() - end].to_owned(),
        ..Change::default()
    };
    view.history.seal();
    let before = view.begin_edit();
    if old != new {
        view.make(&change, true);
        let pending = view.pending.as_mut().expect("an edit");
        pending.push(EditKind::Other, change);
    }
    assert_eq!(view.text.to_string(), new);
    let place = |mark: char, other: char| {
        let before = marked.split_once(mark)?.0;
        Some(before.replace(other, "").len())
    };
    view.set_carets(&[Caret {
        cursor: place('‸', '¦').expect("a cursor"),
        anchor: place('¦', '‸'),
    }]);
    view.end_edit(before);
}

/// Asserts that a file with `old`, changed to `now`, is tidied to `tidy`.
fn assert_tidied(pairs: &str, old: &str, now: &str, tidy: &str) {
    for whole in [false, true] {
        let mut view = opened(pairs, old);
        change(&mut view, now, whole);
        let (state, version) = (view.history_state(), view.text_version());
        view.tidy(Vec::new());
        assert_eq!(shown(&view), tidy, "{old:?} to {now:?}");
        let is_same = now == tidy;
        assert_eq!(view.history_state() == state, is_same, "{now:?}");
        assert_eq!(view.text_version() == version, is_same, "{now:?}");
        assert!(view.is_as_of(version));
        assert!(!view.is_as_of(version - 1));
        // A second time there is nothing left to do.
        let state = view.history_state();
        view.tidy(Vec::new());
        assert_eq!(view.history_state(), state);
        // The step takes it back and brings it back.
        if now.replace(['‸', '¦'], "") != old {
            assert!(view.undo_redo(true, &viewport(160)));
            assert_eq!(view.text.to_string(), old);
            assert!(!view.can_undo());
            assert!(view.undo_redo(false, &viewport(160)));
            assert_eq!(shown(&view).replace('¦', ""), tidy.replace('¦', ""));
        }
    }
}

#[test]
fn blanks_go_from_the_lines_that_changed() {
    for (old, now, tidy) in [
        ("one\ntwo\n", "one  \ntwo‸\n", "one\ntwo‸\n"),
        ("one\ntwo\n", "one \t \ntwo\t\n‸", "one\ntwo\n‸"),
        // Not where a cursor is, wherever in the line.
        ("one\ntwo\n", "one  \ntwo  ‸\n", "one\ntwo  ‸\n"),
        ("one\ntwo\n", "one  \n‸two  \n", "one\n‸two  \n"),
        ("one\ntwo\n", "one  ‸\ntwo  \n", "one  ‸\ntwo\n"),
        ("one\ntwo\n", "one  \ntwo  \n‸", "one\ntwo\n‸"),
        // Not where they stood when the file was opened.
        (
            "one  \ntwo\nsix  \n",
            "one  \ntwo!‸\nsix  \n",
            "one  \ntwo!‸\nsix  \n",
        ),
        ("one  \ntwo\n", "one  \ntwo\n‸", "one  \ntwo\n‸"),
        // But where the line changed otherwise, or they did.
        ("one  \ntwo\n", "ones  \ntwo\n‸", "ones\ntwo\n‸"),
        ("one  \ntwo\n", "one   \ntwo\n‸", "one\ntwo\n‸"),
        // A line that moved is the same line, and one that came in before a
        // line like it is another one.
        ("a  \nb\nc\n", "b\na  \nc\n‸", "b\na  \nc\n‸"),
        ("a  \nb\n", "a  \nx\na  \nb\n‸", "a  \nx\na\nb\n‸"),
        ("a  \nb\n", "x\na\na  \nb\n‸", "x\na\na  \nb\n‸"),
        ("f\n  \ng\n", "f\n  \n  \ng\n‸", "f\n  \n\ng\n‸"),
        // Also where every line around it changed and others came in.
        (
            "a\n  \nb\n  \nc\n",
            "A\n  \nx\nB\n  \nC  \n  \n‸",
            "A\n  \nx\nB\n  \nC\n\n‸",
        ),
        // Lines of nothing but blanks, and the last one without a line
        // ending.
        ("one\n", "one\n    \n  \n‸two", "one\n\n\n‸two"),
        ("one\ntwo", "‸one\ntwo  ", "‸one\ntwo"),
        ("one\n", "‸one\n    ", "‸one\n"),
        // Line endings stay as they are.
        ("one\r\ntwo\r\n", "one  \r\ntwo  \n‸", "one\r\ntwo\n‸"),
        ("one\n", "one \r \n‸", "one \r \n‸"),
        // Other blanks belong to the text.
        ("a\n", "a\u{3000}\nb\u{A0} \n‸", "a\u{3000}\nb\u{A0}\n‸"),
        // The other end of a selection does not count as a cursor.
        ("one\ntwo\n", "on¦e  \ntwo‸\n", "on¦e\ntwo‸\n"),
        ("one\ntwo\n", "one ¦ \ntwo‸\n", "one¦\ntwo‸\n"),
        ("one\ntwo\n", "one  ¦\ntwo‸\n", "one¦\ntwo‸\n"),
        // In a new file every line is one that changed.
        ("", "one  \ntwo  \n‸", "one\ntwo\n‸"),
    ] {
        assert_tidied(TRIM, old, now, tidy);
        // Nothing of that where nobody asks for it.
        for pairs in ["", "trim_trailing_whitespace = false"] {
            assert_tidied(pairs, old, now, now);
        }
    }
}

#[test]
fn of_lines_that_say_the_same_as_many_stay_as_there_were() {
    let mut random = Random(0x71D1_0E53);
    let mut some_came_in = 0;
    for _ in 0..4000 {
        let mut lines = || -> Vec<&str> {
            let count = random.below(9);
            let line = |_| random.pick(&["a", "a ", " ", " ", "\t", "b\t"]);
            (0..count).map(line).collect()
        };
        let (old, new) = (lines(), lines());
        let is_touched = touched(&old, &new);
        assert_eq!(is_touched.len(), new.len());
        for line in ["a", "a ", " ", "\t", "b\t"] {
            let count = |lines: &[&str]| lines.iter().filter(|other| **other == line).count();
            let gone = new.iter().zip(&is_touched);
            let gone = gone.filter(|(other, gone)| **other == line && **gone);
            let more = match line {
                "a" => 0,
                _ => count(&new).saturating_sub(count(&old)),
            };
            assert_eq!(gone.count(), more, "{line:?} in {old:?} to {new:?}");
            some_came_in += usize::from(more > 0 && count(&old) > 0);
        }
        // What is the same at the start and at the end of both stays.
        let both = |(old, new): &(&&str, &&str)| old == new;
        let start = old.iter().zip(&new).take_while(both).count();
        let ends = old[start..].iter().rev().zip(new[start..].iter().rev());
        let end = ends.take_while(both).count();
        let beside = is_touched[..start].iter();
        let mut beside = beside.chain(&is_touched[new.len() - end..]);
        assert!(!beside.any(|gone| *gone), "{old:?} to {new:?}");
    }
    assert!(some_came_in > 1000, "{some_came_in} times");
}

#[test]
fn the_text_ends_with_a_line_break() {
    for (now, tidy) in [
        ("one‸", "one‸\n"),
        ("‸one\ntwo", "‸one\ntwo\n"),
        ("one\r\ntwo‸", "one\r\ntwo‸\r\n"),
        ("on¦e‸", "on¦e‸\n"),
        ("one‸\n", "one‸\n"),
        ("one\n\n‸", "one\n\n‸"),
        // An empty text stays empty, and a carriage return ends a line, too.
        ("‸", "‸"),
        ("one\r‸", "one\r‸"),
        // Blanks are text here.
        ("one\n  ‸", "one\n  ‸\n"),
        ("‸one\n  ", "‸one\n  \n"),
    ] {
        let old = if now.contains('\r') { "a\r\n" } else { "a\n" };
        assert_tidied(BREAK, old, now, tidy);
        for pairs in ["", "insert_final_newline = false"] {
            assert_tidied(pairs, old, now, now);
        }
    }
    let both = format!("{TRIM}{BREAK}");
    for (now, tidy) in [
        // Where the last line goes empty there is one already.
        ("‸one\n  ", "‸one\n"),
        ("‸one  \ntwo  ", "‸one  \ntwo\n"),
        ("one  \ntwo  ‸", "one\ntwo  ‸\n"),
    ] {
        assert_tidied(&both, "a\n", now, tidy);
    }
}

#[test]
fn no_line_with_a_cursor_of_any_tab_changes() {
    let mut view = opened(TRIM, "a\nb\nc\nd\ne\n");
    change(&mut view, "a \nb \nc \nd \ne ‸\n", false);
    view.add_cursor(3, None);
    // The cursors of the other tabs come in any order.
    view.tidy(vec![11, 0]);
    assert_eq!(view.text.to_string(), "a \nb \nc\nd \ne \n");
    let mut cursors: Vec<usize> = view.all_cursors().iter().map(|at| at.cursor).collect();
    assert_eq!(cursors.len(), 2);
    cursors.sort_unstable();
    assert_eq!(cursors, [3, 13]);
    // The next save sees to the lines that they left.
    view.set_carets(&[]);
    view.tidy(Vec::new());
    assert_eq!(view.text.to_string(), "a \nb\nc\nd\ne\n");
}

#[test]
fn typing_goes_on_with_the_word_over_a_save() {
    let mut view = opened(&format!("{TRIM}{BREAK}"), "one\ntwo");
    change(&mut view, "one  \ntwo‸", false);
    press(&mut view, Key::Left);
    press(&mut view, Key::Right);
    for text in ["a", "b"] {
        typed(&mut view, text);
    }
    view.tidy(Vec::new());
    assert_eq!(shown(&view), "one\ntwoab‸\n");
    typed(&mut view, "c");
    assert_eq!(shown(&view), "one\ntwoabc‸\n");
    // The word is one step, with what the save did.
    assert!(view.undo_redo(true, &viewport(160)));
    assert_eq!(shown(&view), "one  \ntwo‸");
    assert!(view.undo_redo(false, &viewport(160)));
    assert_eq!(shown(&view), "one\ntwoabc‸\n");
    // So is a run of Backspace.
    press(&mut view, Key::Backspace);
    view.text.insert(3, " ");
    view.cursor += 1;
    view.tidy(Vec::new());
    press(&mut view, Key::Backspace);
    assert_eq!(shown(&view), "one\ntwoa‸\n");
}

#[test]
fn what_can_be_redone_stays() {
    let mut view = opened(&format!("{TRIM}{BREAK}"), "one");
    change(&mut view, "one  \ntwo‸", false);
    change(&mut view, "one  \ntwo  \nthree‸", false);
    assert!(view.undo_redo(true, &viewport(160)));
    assert_eq!(shown(&view), "one  \ntwo‸");
    view.tidy(Vec::new());
    assert_eq!(shown(&view), "one\ntwo‸\n");
    // The step to redo gives the text that it gave, and Undo comes back to
    // the tidy one with the cursor in its place.
    assert!(view.undo_redo(false, &viewport(160)));
    assert_eq!(view.text.to_string(), "one  \ntwo  \nthree");
    assert!(view.undo_redo(true, &viewport(160)));
    assert_eq!(shown(&view), "one\ntwo‸\n");
    assert!(view.undo_redo(true, &viewport(160)));
    assert_eq!(view.text.to_string(), "one");
    // Where there is nothing left to undo the text only gets its end.
    view.tidy(Vec::new());
    assert_eq!(view.text.to_string(), "one\n");
    assert!(!view.can_undo());
    assert!(view.undo_redo(false, &viewport(160)));
    assert_eq!(shown(&view), "one\ntwo‸\n");
}

#[test]
fn the_step_that_turned_the_line_endings_still_turns_them_back() {
    let mut view = opened(BREAK, "one\ntwo");
    view.turn_endings(LineEnding::CrLf);
    view.tidy(Vec::new());
    assert_eq!(view.text.to_string(), "one\r\ntwo\r\n");
    assert!(view.undo_redo(true, &viewport(160)));
    assert_eq!(
        (view.text.to_string().as_str(), view.ending()),
        ("one\ntwo", "\n")
    );
    assert!(view.undo_redo(false, &viewport(160)));
    assert_eq!(view.ending(), "\r\n");
    typed(&mut view, "x");
    assert!(view.undo_redo(true, &viewport(160)));
    assert_eq!(view.ending(), "\r\n");
    // The state before the step can become another one, too.
    assert!(view.undo_redo(true, &viewport(160)));
    view.tidy(Vec::new());
    assert_eq!(
        (view.text.to_string().as_str(), view.ending()),
        ("one\ntwo\n", "\n")
    );
    assert!(view.undo_redo(false, &viewport(160)));
    assert_eq!(
        (view.text.to_string().as_str(), view.ending()),
        ("one\r\ntwo\r\n", "\r\n")
    );
    assert!(view.undo_redo(true, &viewport(160)));
    assert_eq!(view.ending(), "\n");
}

#[test]
fn what_is_in_progress_goes_on() {
    // The bracket that the editor inserted is typed over.
    let mut view = opened(TRIM, "one\nf\n");
    change(&mut view, "one   \nf‸\n", false);
    typed(&mut view, "(");
    assert_eq!(shown(&view), "one   \nf(‸)\n");
    view.tidy(Vec::new());
    typed(&mut view, ")");
    assert_eq!(shown(&view), "one\nf()‸\n");
    // Shrink Selection takes back what Extend Selection did.
    change(&mut view, "one   \nf(a‸b)\n", false);
    for _ in 0..2 {
        command(&mut view, Command::ExtendSelection);
    }
    assert_eq!(shown(&view), "one   \nf¦(ab)‸\n");
    view.tidy(Vec::new());
    assert_eq!(shown(&view), "one\nf¦(ab)‸\n");
    command(&mut view, Command::ShrinkSelection);
    assert_eq!(shown(&view), "one\nf(¦ab‸)\n");
    command(&mut view, Command::ShrinkSelection);
    assert_eq!(shown(&view), "one\nf(a‸b)\n");
    // Up and Down keep the cell.
    change(&mut view, "one   \nlong line‸\nx\nlong line\n", false);
    press(&mut view, Key::Left);
    press(&mut view, Key::Down);
    assert_eq!(shown(&view), "one   \nlong line\nx‸\nlong line\n");
    view.tidy(Vec::new());
    press(&mut view, Key::Down);
    assert_eq!(shown(&view), "one\nlong line\nx\nlong lin‸e\n");
    // The mouse goes on selecting from where its button went down.
    change(&mut view, "‸one   \ntwo two\n", false);
    mouse(&mut view, MouseAction::Press { clicks: 2 }, 5.0, 1.0, false);
    assert_eq!(shown(&view), "one   \ntwo ¦two‸\n");
    view.tidy(Vec::new());
    mouse(&mut view, MouseAction::Drag, 1.0, 1.0, false);
    assert_eq!(shown(&view), "one\n‸two two¦\n");
    change(&mut view, "‸one   \ntwo two\n", false);
    mouse(&mut view, MouseAction::Press { clicks: 2 }, 1.0, 1.0, false);
    view.tidy(Vec::new());
    mouse(&mut view, MouseAction::Drag, 5.0, 1.0, false);
    assert_eq!(shown(&view), "one\n¦two two‸\n");
    // So it does with a rectangle.
    change(&mut view, "‸one           \nabc\nabc\n", false);
    let press = MouseAction::Press { clicks: 1 };
    mouse_with(&mut view, press, 1.0, 1.0, ALT);
    view.tidy(Vec::new());
    mouse_with(&mut view, MouseAction::Drag, 2.0, 2.0, ALT);
    let selections: Vec<_> = view.carets().iter().map(|c| (c.anchor, c.cursor)).collect();
    assert_eq!(selections, [(Some(9), 10), (Some(5), 6)]);
}

#[test]
fn the_window_keeps_showing_what_it_shows() {
    let old = "x\n".repeat(60);
    let mut view = opened(&format!("{TRIM}{BREAK}"), &old);
    let now = format!("{}y‸", "x   \n".repeat(60));
    change(&mut view, &now, false);
    for line in [0, 1, 30, 59] {
        let mut view = view.clone();
        view.scroll_to_line(line);
        view.tidy(Vec::new());
        assert_eq!(view.first_line(), line);
        assert_eq!(shown(&view), format!("{old}y‸\n"));
    }
}

#[test]
fn a_long_line_is_one_line_wherever_it_changed() {
    // The text has most of the line in common with the one that was opened.
    let long = "b".repeat(300);
    let mut view = opened(TRIM, &format!("{long}\nx\n"));
    change(&mut view, &format!("a‸{long}\nx\n"), false);
    change(&mut view, &format!("a{long}  \nx‸\n"), false);
    view.tidy(Vec::new());
    assert_eq!(shown(&view), format!("a{long}\nx‸\n"));
    // Nor is the end of an old line a line that stood there.
    let lines = |blanks: &str| -> String {
        let line = |count: usize| "b".repeat(count) + blanks + "\n";
        (1..300).map(line).collect()
    };
    let mut view = opened(TRIM, &format!("a{long}  \n"));
    let now = format!("a{long}  c\n{}‸", lines("  "));
    change(&mut view, &now, false);
    view.tidy(Vec::new());
    assert_eq!(shown(&view), format!("a{long}  c\n{}‸", lines("")));
}

#[test]
fn a_change_after_the_save_is_no_part_of_it() {
    let mut view = opened(TRIM, "one\ntwo\n");
    let start = view.text_version();
    change(&mut view, "one  \ntwo  ‸\n", false);
    let before = view.text_version();
    view.tidy(Vec::new());
    let between = view.text_version();
    assert!(between > before);
    assert!(view.is_as_of(before) && view.is_as_of(between));
    // Two saves in a row count like one.
    press(&mut view, Key::Up);
    view.tidy(Vec::new());
    assert_eq!(view.text.to_string(), "one\ntwo\n");
    let after = view.text_version();
    assert!(after > between);
    assert!(
        [before, between, after]
            .iter()
            .all(|since| view.is_as_of(*since))
    );
    assert!(!view.is_as_of(start) && !view.is_as_of(after + 1));
    // The next change is another matter, and so is what is tidied then.
    change(&mut view, "one\ntwo  \nx‸\n", false);
    let changed = view.text_version();
    assert!(!view.is_as_of(before) && !view.is_as_of(after));
    view.tidy(Vec::new());
    assert!(view.is_as_of(changed));
    assert!(!view.is_as_of(before) && !view.is_as_of(after));
}

/// A line of the random test: what it says, and whether the file had it so
/// when it was opened.
type Line = (String, bool);

#[test]
fn random_edits_are_tidied_as_a_plain_model_says() {
    let mut random = Random(0x71D1_0E52);
    let mut trimmed = 0;
    for round in 0..400 {
        let mut number = 0;
        let mut new_line = |random: &mut Random| {
            number += 1;
            let start = random.pick(&["", "/* ", "*/ ", "\"", "  "]);
            let end = random.pick(&["", "", " ", "  ", "\t", " \t ", ";", "\u{3000}"]);
            format!("{start}{number:04}{end}")
        };
        let count = random.pick(&[0, 1, 5, 60]);
        let originals: Vec<String> = (0..count).map(|_| new_line(&mut random)).collect();
        let ending = random.pick(&["\n", "\r\n"]);
        let join = |lines: &[Line]| -> String {
            lines
                .iter()
                .map(|(line, _)| format!("{line}{ending}"))
                .collect()
        };
        let mut lines: Vec<Line> = originals.iter().map(|line| (line.clone(), true)).collect();
        let both = format!("{TRIM}{BREAK}");
        let mut view = opened(&both, &join(&lines));
        view.choose_language(Language::JavaScript);
        for step in 0..random.below(12) {
            // One edit of the lines, made in the text around its place only.
            let before = lines.clone();
            let at = random.below(lines.len() + 1);
            match random.below(6) {
                0 | 1 => lines.insert(at, (new_line(&mut random), false)),
                2 if at < lines.len() => drop(lines.remove(at)),
                3 if at + 1 < lines.len() => lines.swap(at, at + 1),
                _ if at < lines.len() => {
                    let line = &mut lines[at].0;
                    match random.below(4) {
                        0 => line.push_str(random.pick(&[" ", "\t", "  ", "x "])),
                        1 => line.truncate(line.trim_end().len()),
                        2 => line.insert(0, '('),
                        _ => {
                            let number: String =
                                line.chars().filter(char::is_ascii_digit).collect();
                            let known = originals.iter().find(|line| line.contains(&number));
                            *line = known.unwrap_or(line).clone();
                        }
                    }
                    lines[at].1 = originals.contains(&lines[at].0);
                }
                _ => {}
            }
            let marked = format!("‸{}", join(&lines));
            let whole = random.below(20) == 0;
            change(&mut view, &marked, whole);
            if random.below(3) > 0 {
                continue;
            }
            // The cursors of the tab and those of others, by line and cell.
            let mut cursors = Vec::new();
            for _ in 0..1 + random.below(3) {
                let line = random.below(lines.len() + 1);
                let length = lines.get(line).map_or(0, |line| line.0.len());
                let start = view.text.line_to_byte(line);
                let at = view
                    .text
                    .floor_char_boundary(start + random.below(length + 1));
                cursors.push((line, at));
            }
            let split = 1 + random.below(cursors.len());
            let places = |cursors: &[(usize, usize)]| -> Vec<usize> {
                cursors.iter().map(|(_, at)| *at).collect()
            };
            view.cursor = cursors[0].1;
            for (_, at) in &cursors[1..split] {
                view.add_cursor(*at, None);
            }
            let last = view.text.len_lines() - 1;
            view.highlight.prepare(&view.text, last);
            let cells: Vec<(usize, usize)> = cursors[..split]
                .iter()
                .map(|(line, at)| (*line, at - view.text.line_to_byte(*line)))
                .collect();
            view.tidy(places(&cursors[split..]));
            for (index, line) in lines.iter_mut().enumerate() {
                let has_cursor = cursors.iter().any(|(line, _)| *line == index);
                let text = line.0.trim_end_matches([' ', '\t']).len();
                if !line.1 && !has_cursor && text < line.0.len() {
                    line.0.truncate(text);
                    line.1 = originals.contains(&line.0);
                    trimmed += 1;
                }
            }
            let context = format!("round {round}, step {step}: {before:?}");
            assert_eq!(view.text.to_string(), join(&lines), "{context}");
            // The cursors stand where they stood in their lines.
            let mut wanted: Vec<usize> = cells
                .iter()
                .map(|(line, cell)| view.text.line_to_byte(*line) + cell)
                .collect();
            wanted.sort_unstable();
            wanted.dedup();
            let found: Vec<usize> = view.all_cursors().iter().map(|at| at.cursor).collect();
            assert_eq!(found, wanted, "{context}");
            // The lines have the colours that they have in a new view.
            let mut fresh = opened("", &join(&lines));
            fresh.choose_language(Language::JavaScript);
            for line in 0..=last {
                assert_eq!(view.line_tokens(line), fresh.line_tokens(line), "{context}");
            }
            // Undo leads to the lines before the step, and Redo back.
            assert!(
                view.undo_redo(true, &viewport(160)) || before == lines,
                "{context}"
            );
            view.undo_redo(false, &viewport(160));
            assert_eq!(view.text.to_string(), join(&lines), "{context}");
        }
        while view.undo_redo(true, &viewport(160)) {}
        let start: String = originals
            .iter()
            .map(|line| format!("{line}{ending}"))
            .collect();
        assert_eq!(view.text.to_string(), start, "round {round}");
    }
    assert!(trimmed > 100, "{trimmed} lines trimmed");
}

#[test]
fn very_many_lines_are_tidied_at_once() {
    for count in [FEW, FEW + 1, SINGLE + 1] {
        // Without the blanks the command goes on in the next line.
        let line = |blanks: &str| format!("echo b \\{blanks}\nthen{blanks}\n");
        let mut view = opened(TRIM, &line("").repeat(count));
        view.choose_language(Language::Shell);
        let now = format!("{}‸", line("  ").repeat(count));
        change(&mut view, &now, true);
        let last = view.text.len_lines() - 1;
        view.highlight.prepare(&view.text, last);
        let cursor = view.text.line_to_byte(count);
        let version = view.text_version();
        view.tidy(vec![cursor]);
        let lines = 2 * count;
        let kept = view.text.line_range(count);
        assert!(view.text.slice_to_string(kept).ends_with("  "));
        assert_eq!(view.text.len_bytes(), line("").len() * count + 2);
        assert_eq!(view.text.len_lines(), lines + 1);
        // A place of before is found again, whatever was joined.
        for index in [0, 1, count, lines - 1] {
            let width = |index: usize| if index.is_multiple_of(2) { 11 } else { 7 };
            let before: usize = (0..index).map(width).sum();
            let now = view.position_since(before + 3, version);
            assert_eq!(now, Some(view.text.line_to_byte(index) + 3), "line {index}");
        }
        let mut fresh = opened("", &view.text.to_string());
        fresh.choose_language(Language::Shell);
        for index in [0, 1, 2, count, lines - 1] {
            assert_eq!(view.line_tokens(index), fresh.line_tokens(index));
        }
        assert!(view.undo_redo(true, &viewport(160)));
        assert_eq!(view.text.to_string(), line("").repeat(count));
    }
}

#[test]
fn blanks_stay_where_very_much_changed() {
    let line = "0123456789 ".repeat(9);
    let count = super::LARGEST / 100 + 1;
    let mut view = opened(&format!("{TRIM}{BREAK}"), "a\n");
    change(
        &mut view,
        &format!("‸{}end", format!("{line}\n").repeat(count)),
        true,
    );
    let long = view.text.len_bytes();
    assert!(long > super::LARGEST);
    view.tidy(Vec::new());
    // The line break at the end costs nothing.
    assert_eq!(view.text.len_bytes(), long + 1);
}

#[test]
fn a_file_read_again_is_the_one_that_was_opened() {
    let decode = |text: &str| TextFile::decode(text.as_bytes()).expect("text");
    let mut view = opened(TRIM, "one\ntwo\n");
    // Another program put blanks at the end of a line.
    view.reload(decode("one  \ntwo\n"));
    change(&mut view, "one  \ntwo  \n‸", false);
    view.tidy(Vec::new());
    assert_eq!(shown(&view), "one  \ntwo\n‸");
    // The same text again changes nothing of what the user changed.
    let mut view = opened(TRIM, "one\ntwo\n");
    change(&mut view, "one  ‸\ntwo\n", false);
    view.reload(decode("one  \ntwo\n"));
    press_with(&mut view, Key::Down, false);
    view.tidy(Vec::new());
    assert_eq!(view.text.to_string(), "one\ntwo\n");
    // A view that begins anew has nothing that changed.
    let mut view = opened(TRIM, "one\ntwo\n");
    change(&mut view, "one  \ntwo\n‸", false);
    view.begin_anew();
    view.set_carets(&[]);
    press(&mut view, Key::Down);
    view.tidy(Vec::new());
    assert_eq!(view.text.to_string(), "one  \ntwo\n");
}
