//! Tests of the rows of a text.

use std::ops::Range;

use super::{BACK, HEAD, Row, STRETCH, head_of};
use crate::frame::Viewport;
use crate::indentation::Level;
use crate::rope::Rope;
use crate::testing::{Random, viewport};
use crate::ui::App;
use crate::unicode;
use crate::view::TextView;

/// A window with room for `cells` cells of text and the free one after them,
/// beside the line numbers of a text of fewer than a hundred lines.
fn window(cells: usize) -> Viewport {
    Viewport {
        width: 40 + 8 * u32::try_from(cells + 1).expect("a small window"),
        ..viewport(160)
    }
}

fn wrapped(text: &str) -> TextView {
    let mut view = TextView::new(Rope::from(text));
    view.set_wrapping(true);
    view
}

/// The rows of `text` in a window with room for `cells` cells, each with the
/// cell where it starts and its text.
fn broken(text: &str, cells: usize) -> Vec<(usize, String)> {
    let view = wrapped(text);
    let window = window(cells);
    let rows = view.rows(&window);
    let shown = |row: Row| (row.cell, view.text.slice_to_string(row.bytes));
    rows.from(&rows.at(0)).map(shown).collect()
}

/// Whether the rows of `text` in ten cells are `expected`, all of them at the
/// left edge.
#[track_caller]
fn assert_breaks(text: &str, expected: &[&str]) {
    let expected: Vec<_> = expected.iter().map(|row| (0, (*row).to_owned())).collect();
    assert_eq!(broken(text, 10), expected, "{text:?}");
}

#[test]
fn a_line_breaks_after_a_blank_and_a_long_word_at_the_edge() {
    assert_breaks("", &[""]);
    assert_breaks("0123456789", &["0123456789"]);
    assert_breaks("one two three four", &["one two ", "three four"]);
    // The blank that ends a row may take the free cell, a further one not.
    assert_breaks("0123456789 next", &["0123456789 ", "next"]);
    assert_breaks("0123456789  next", &["0123456789 ", " next"]);
    assert_breaks("012345678  next", &["012345678  ", "next"]);
    assert_breaks("0123456789 ", &["0123456789 "]);
    // A tab too, however many cells it takes.
    assert_breaks("01234567\tnext", &["01234567\t", "next"]);
    assert_breaks("0123\tnext", &["0123\t", "next"]);
    // A long word goes to a row of its own first.
    assert_breaks("0123456789a", &["0123456789", "a"]);
    assert_breaks("ab 0123456789xy z", &["ab ", "0123456789", "xy z"]);
    // Not after a hyphen or another sign.
    assert_breaks("half-way-round", &["half-way-r", "ound"]);
    // Every line has rows of its own, whatever ends it.
    assert_breaks(
        "one two three\r\n\nfour five six\n",
        &["one two ", "three", "", "four five ", "six", ""],
    );
}

#[test]
fn a_window_without_room_for_a_cell_has_rows_all_the_same() {
    for width in [0, 1, 39, 40, 47, 48] {
        let window = Viewport {
            width,
            ..viewport(160)
        };
        let mut view = wrapped("ab c\n\td");
        let rows = view.rows(&window);
        let shown: Vec<_> = rows
            .from(&rows.at(0))
            .map(|row| view.text.slice_to_string(row.bytes))
            .collect();
        assert_eq!(shown, ["a", "b ", "c", "\t", "d"], "{width}");
        // The scroll bar knows its way in it.
        let long = Viewport {
            height: 32,
            ..window
        };
        let last = view.extent_down(&long).expect("rows out of sight").last;
        view.scroll_down_to(last, false, &long);
        let extent = view.extent_down(&long).expect("rows out of sight");
        assert!((extent.place - last).abs() < 1e-6, "{extent:?}");
        assert_eq!(view.frame(&long).layers.len(), 2);
    }
}

#[test]
fn a_row_never_ends_inside_a_cluster() {
    // Wide characters, of which the fifth or the sixth has no room.
    let wide = "\u{4E2D}".repeat(6);
    assert_breaks(&wide, &[&wide[..15], &wide[15..]]);
    assert_breaks(
        &format!("x{wide}"),
        &[&format!("x{}", &wide[..12]), &wide[12..]],
    );
    // A letter with an accent of its own at the edge.
    assert_breaks(
        "012345678e\u{301}f\u{301}",
        &["012345678e\u{301}", "f\u{301}"],
    );
    // A blank with an accent is no place to break.
    assert_breaks("0123 567 \u{301}9ab", &["0123 ", "567 \u{301}9ab"]);
    // A flag is wider than the only cell of the window, and has a row.
    let flags = "\u{1F1E8}\u{1F1ED}".repeat(2);
    let expected = [(0, flags[..8].to_owned()), (0, flags[8..].to_owned())];
    assert_eq!(broken(&flags, 1), expected);
}

#[test]
fn the_rows_of_a_list_start_under_the_text_of_its_entry() {
    let second = |line: &str| {
        let rows = broken(&format!("{line} word word"), 20);
        (rows[0].0, rows[1].0)
    };
    // Under the first character of the line.
    assert_eq!(second("words and more words"), (0, 0));
    assert_eq!(second("    words, words, wo"), (0, 4));
    assert_eq!(second("\twords and more word"), (0, 4));
    // Under the text of the entry.
    for (line, cell) in [
        ("- words, words, words", 2),
        ("* words, words, words", 2),
        ("+ words, words, words", 2),
        ("\u{2022} words, words, words", 2),
        ("\u{2013} words, words, words", 2),
        ("  -   words, words, words", 6),
        ("1. words, words, words", 3),
        ("12) words, words, words", 4),
        ("- [ ] words, words, words", 6),
        ("- [x] words, words, words", 6),
        (" 3. [X] words, words, words", 8),
        // Not a mark, a box or a number of a list.
        ("-words, words, words", 0),
        ("> words, words, words", 0),
        ("1.5 words, words, words", 0),
        ("1234567890. words, words", 0),
        (". words, words, words", 0),
        ("- [] words, words, words", 2),
        ("- [ ]words, words, words", 2),
    ] {
        assert_eq!(second(line), (0, cell), "{line:?}");
    }
    // At most half of the row stays free before them.
    assert_eq!(second(&format!("{}word", " ".repeat(12))), (0, 10));
}

#[test]
fn no_row_ends_before_the_text_of_its_line() {
    // The blank after the mark is no place to break, so that the mark never
    // stands alone in its row.
    assert_eq!(
        broken("- 0123456789", 10),
        [(0, "- 01234567".into()), (2, "89".into())]
    );
    assert_eq!(
        broken("    0123456789", 10),
        [(0, "    012345".into()), (4, "6789".into())]
    );
    // More blanks than the row has cells fill it.
    assert_eq!(
        broken(&format!("{}ab cd", " ".repeat(11)), 10),
        [(0, " ".repeat(11)), (5, "ab cd".into())]
    );
    // What is looked at for the start of the text ends somewhere.
    let blanks = " ".repeat(HEAD + 40);
    assert_eq!(head_of(&blanks, 4), (HEAD, HEAD));
    assert_eq!(
        head_of(&format!("{}\u{E4}", &blanks[..HEAD - 1]), 4).0,
        HEAD - 1
    );
}

#[test]
fn the_rows_after_the_first_start_under_the_text_whatever_a_tab_is_wide() {
    for (width, start) in [(2, 4), (3, 6), (8, 12)] {
        let mut view = wrapped("\t\t0123456789 0123456789");
        view.choose_level(Level::Tab(width));
        let window = window(24);
        let rows = view.rows(&window);
        let cells: Vec<usize> = rows.from(&rows.at(0)).map(|row| row.cell).collect();
        // At most half of the row, as before.
        assert_eq!(cells[..2], [0, start], "{width}");
    }
}

/// The widths of a tab that the random texts are tried with.
const TABS: [usize; 5] = [1, 2, 3, 4, 8];

/// The cells of `cluster` when it starts in `cell`.
fn cells_of(cluster: &str, cell: usize, tab_width: usize) -> usize {
    let is_flag = |character: char| {
        unicode::grapheme_break(character) == unicode::GraphemeBreak::RegionalIndicator
    };
    let mut characters = cluster.chars();
    let first = characters.next().expect("a character");
    let widened = characters.any(|character| character == '\u{FE0F}' || is_flag(character));
    match first {
        '\t' => tab_width - cell % tab_width,
        _ if unicode::is_wide(first) || widened => 2,
        _ => 1,
    }
}

/// The rows of `line` with room for `width` cells, found a cluster at a time
/// without any short cut: the bytes and the first cell of each.
fn slowly(line: &str, width: usize, tab_width: usize) -> Vec<(Range<usize>, usize)> {
    let starts = unicode::boundaries(line);
    let floor = |at: usize| {
        let mut places = (0..=at).rev();
        places.find(|at| line.is_char_boundary(*at)).expect("one")
    };
    let after_blank = |at: usize| line[..at].ends_with([' ', '\t']);
    // Where the rows of a very long line begin again.
    let mut edges = vec![0];
    for number in 1.. {
        if number * STRETCH >= line.len() {
            break;
        }
        let place = floor(number * STRETCH);
        let from = floor(place - BACK);
        let near = starts.iter().filter(|at| (from + 1..=place).contains(at));
        let blank = near.clone().rfind(|at| after_blank(**at));
        edges.push(blank.or(near.max()).copied().unwrap_or(from));
    }
    edges.push(line.len());
    let (head, hang) = head_of(line, tab_width);
    let mut rows = Vec::new();
    for edge in edges.windows(2) {
        let (mut start, end) = (edge[0], edge[1]);
        loop {
            let first = if start == 0 { 0 } else { hang.min(width / 2) };
            let (mut at, mut cell, mut blank) = (start, first, None);
            let stop = loop {
                if at == end {
                    break end;
                }
                let after = starts.iter().copied().find(|other| *other > at);
                let after = after.unwrap_or(end).min(end);
                let cells = cells_of(&line[at..after], cell, tab_width);
                if cell + cells > width {
                    // A blank goes with the row, and so does a cluster that
                    // is wider than all of it.
                    let goes_with = line[at..].starts_with([' ', '\t']) || at == start;
                    break if goes_with {
                        after
                    } else {
                        blank.unwrap_or(at)
                    };
                }
                (at, cell) = (after, cell + cells);
                if after_blank(at) && at > head {
                    blank = Some(at);
                }
            };
            rows.push((start..stop, first));
            if stop == end {
                break;
            }
            start = stop;
        }
    }
    rows
}

/// What the lines of the random texts are made of: words short and long,
/// marks of lists, and clusters of every kind.
const PARTS: [&str; 24] = [
    "a",
    "word ",
    "many words, one after another, ",
    "0123456789012345678901234567890123456789",
    " ",
    "   ",
    "\t",
    "- ",
    "* ",
    "12. ",
    "[ ] ",
    "half-way ",
    "\u{4E2D}\u{6587}",
    "\u{4E2D}\u{6587} \u{4E2D}\u{6587} ",
    "\u{E4}\u{F6}\u{FC} ",
    "e\u{301}",
    " \u{301}",
    " \u{FE0F}",
    "\u{1F1E8}\u{1F1ED}",
    "\u{2764}\u{FE0F} ",
    "\u{1F469}\u{200D}\u{1F4BB}",
    "\u{600}",
    "\u{200D}",
    "\r",
];

/// A text of a few lines that end in either way, some of them longer than a
/// stretch.
fn random_text(random: &mut Random) -> String {
    let mut text = String::new();
    for _ in 0..=random.below(6) {
        let most = random.pick(&[1, 6, 20, 90]);
        let line: String = (0..random.below(most))
            .map(|_| random.pick(&PARTS))
            .collect();
        text += line.trim_end_matches('\r');
        text += random.pick(&["\n", "\r\n"]);
    }
    if random.below(2) == 0 {
        text.truncate(text.trim_end().len());
    }
    text
}

/// The rows of `text` with room for `width` cells, found slowly.
fn all_rows(text: &str, width: usize, tab_width: usize) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut line_start = 0;
    let lines: Vec<&str> = text.split('\n').collect();
    for (line, with_return) in lines.iter().enumerate() {
        let is_last = line + 1 == lines.len();
        let content = if is_last {
            with_return
        } else {
            with_return.strip_suffix('\r').unwrap_or(with_return)
        };
        let line_end = line_start + with_return.len() + usize::from(!is_last);
        for (bytes, cell) in slowly(content, width, tab_width) {
            let ends_line = bytes.end == content.len();
            let bytes = line_start + bytes.start..line_start + bytes.end;
            rows.push(Row {
                line,
                line_start,
                end: if ends_line { line_end } else { bytes.end },
                bytes,
                ends_line,
                cell,
            });
        }
        line_start = line_end;
    }
    rows
}

#[test]
fn the_rows_are_those_that_going_over_every_cluster_finds() {
    let mut random = Random(0x8C_0139);
    let (mut long, mut many) = (0, 0);
    for _ in 0..500 {
        let text = random_text(&mut random);
        let width = random.pick(&[1, 2, 3, 5, 8, 10, 11, 20, 33, 44, 60]);
        let tab_width = random.pick(&TABS);
        let expected = all_rows(&text, width, tab_width);
        let mut view = wrapped(&text);
        view.choose_level(Level::Tab(tab_width));
        let window = window(width);
        let rows = view.rows(&window);
        let found: Vec<Row> = rows.from(&rows.at(0)).collect();
        for (found, expected) in found.iter().zip(&expected) {
            let before = view
                .text
                .floor_char_boundary(found.bytes.start.saturating_sub(80));
            let around = &text[before..found.bytes.end.max(expected.bytes.end)];
            assert_eq!(found, expected, "in {width} after {around:?}");
        }
        assert_eq!(found.len(), expected.len(), "{text:?} in {width}");
        assert_eq!(Some(&rows.last()), expected.last());
        long += text.lines().filter(|line| line.len() > STRETCH).count();
        many += expected.len();
        for _ in 0..20 {
            let index = random.below(expected.len());
            let row = &expected[index];
            // Every character of a row finds it, and those below it follow.
            let at = row.bytes.start + random.below(row.bytes.len() + 1);
            let at = view.text.floor_char_boundary(at);
            let holds = expected.iter().find(|row| row.holds(at));
            assert_eq!(Some(&rows.at(at)), holds, "{text:?} in {width} at {at}");
            assert_eq!(rows.at(row.bytes.start), *row);
            let below: Vec<Row> = rows.from(row).take(4).collect();
            let end = expected.len().min(index + 4);
            assert_eq!(below, expected[index..end], "{text:?} in {width}");
            // Up and down by some rows, and how many lie between two.
            let by = random.pick(&[0, 1, 2, 3, 9, 40]);
            let lower = expected.len() - 1;
            assert_eq!(rows.down(row, by), expected[(index + by).min(lower)]);
            let (above, missing) = rows.climb(row, by);
            assert_eq!(above, expected[index.saturating_sub(by)], "{text:?}");
            assert_eq!(missing, by.saturating_sub(index), "{text:?}");
            let other = random.below(expected.len());
            let between = other.saturating_sub(index);
            assert_eq!(rows.between(row, &expected[other], 40), between.min(40));
            assert_eq!(rows.is_last(row), index == lower);
            assert_eq!(row.is_above(&expected[other]), index < other);
        }
    }
    assert!(long > 100 && many > 20_000, "{long} {many}");
}

#[test]
fn a_cursor_stands_in_every_place_of_a_row() {
    let mut random = Random(0x8C_0077);
    for _ in 0..300 {
        let text = random_text(&mut random);
        let width = random.pick(&[1, 2, 5, 10, 20, 44]);
        let tab_width = random.pick(&TABS);
        let mut view = wrapped(&text);
        view.choose_level(Level::Tab(tab_width));
        let window = window(width);
        let rows = view.rows(&window);
        for row in rows.from(&rows.at(0)).take(30) {
            // The places of the row with their cells. The one after its last
            // cluster is the first of the next row, unless the line ends.
            let content = &view.text.slice_to_string(row.bytes.clone());
            let mut places = Vec::new();
            let mut cell = row.cell;
            let ends = unicode::boundaries(content);
            for cluster in ends.windows(2) {
                let cells = cells_of(&content[cluster[0]..cluster[1]], cell, tab_width);
                places.push((row.bytes.start + cluster[0], cell, cell + cells));
                cell += cells;
            }
            let after = cell;
            if row.ends_line {
                places.push((row.bytes.end, cell, cell));
            }
            for &(place, cell, _) in &places {
                assert_eq!(rows.cell_of(&row, place), cell, "{text:?} in {width}");
                assert_eq!(rows.at(place), row, "{text:?} in {width} at {place}");
            }
            let last = places.last().expect("a place").0;
            assert_eq!(rows.end_of(&row), last, "{text:?} in {width}");
            assert_eq!(rows.place_near(&row, after + 9), last, "{text:?}");
            // Left of the row is its start, and in a cluster what is nearer.
            if row.cell > 0 {
                assert_eq!(rows.place_near(&row, 0), row.bytes.start, "{text:?}");
            }
            for _ in 0..4 {
                let cell = row.cell + random.below(after - row.cell + 1);
                let holds = places
                    .iter()
                    .position(|(_, start, end)| (*start..*end).contains(&cell));
                let expected = holds.map_or(last, |index| {
                    let (place, start, end) = places[index];
                    let next = places.get(index + 1).map_or(last, |next| next.0);
                    if cell - start > (end - start) / 2 {
                        next
                    } else {
                        place
                    }
                });
                let found = rows.place_near(&row, cell);
                assert_eq!(found, expected, "{text:?} in {width}, cell {cell}");
                let expected = holds.map_or(last, |index| places[index].0);
                let found = rows.place_under(&row, cell);
                assert_eq!(found, expected, "{text:?} in {width}, cell {cell}");
            }
        }
    }
}

#[test]
fn a_very_long_line_breaks_as_a_short_one_does() {
    // The words of a line of many stretches stay whole, and a row at the end
    // of a stretch is the only one with room left for the next word.
    let line = "seven77 ".repeat(400);
    let rows = broken(&line, 40);
    assert_eq!(joined(&rows), line);
    let short = rows.iter().filter(|(_, row)| row.len() < 40).count();
    assert!(rows.iter().all(|(_, row)| row.ends_with(' ')));
    assert!(short <= line.len() / STRETCH + 1, "{short}");
    // Without a blank it breaks at the edge, and never inside a character.
    let line = "\u{4E2D}".repeat(1000);
    let rows = broken(&line, 40);
    assert_eq!(joined(&rows), line);
    let short = rows.iter().filter(|(_, row)| row.len() < 60).count();
    assert!(short <= line.len() / STRETCH + 1, "{short}");
    // Nor inside a cluster of two characters.
    let line = "e\u{301}".repeat(400);
    let rows = broken(&line, 40);
    assert_eq!(joined(&rows), line);
    assert!(rows.iter().all(|(_, row)| row.starts_with('e')));
    // The rows of all its stretches start under its text.
    let line = format!("  - {}", "word ".repeat(400));
    let rows = broken(&line, 40);
    assert!(rows[1..].iter().all(|(cell, _)| *cell == 4));
}

/// The text of `rows`, one after the other.
fn joined(rows: &[(usize, String)]) -> String {
    rows.iter().map(|(_, row)| row.as_str()).collect()
}

#[test]
fn without_wrapping_a_line_is_a_row() {
    let text = format!("{}\r\nshort\n", "words ".repeat(100));
    let mut view = wrapped(&text);
    view.set_wrapping(false);
    let rows = view.rows(&viewport(160));
    let all: Vec<Row> = rows.from(&rows.at(0)).collect();
    let shape: Vec<_> = all
        .iter()
        .map(|row| {
            (
                row.line,
                row.bytes.clone(),
                row.end,
                row.ends_line,
                row.cell,
            )
        })
        .collect();
    assert_eq!(
        shape,
        [
            (0, 0..600, 602, true, 0),
            (1, 602..607, 608, true, 0),
            (2, 608..608, 608, true, 0),
        ]
    );
    assert_eq!(rows.down(&all[0], 1), all[1]);
    assert_eq!(rows.down(&all[0], 9), all[2]);
    assert_eq!(rows.climb(&all[2], 1), (all[1].clone(), 0));
    assert_eq!(rows.climb(&all[2], 5), (all[0].clone(), 3));
    assert_eq!(rows.between(&all[0], &all[2], 9), 2);
    assert_eq!(rows.between(&all[0], &all[2], 1), 1);
    assert_eq!(rows.at(300), all[0]);
    assert!(rows.is_last(&rows.last()) && !rows.is_last(&all[1]));
}
