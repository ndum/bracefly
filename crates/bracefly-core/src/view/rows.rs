//! The rows of a text: what stands in one row of a window. Without wrapping
//! that is a line. With it, a line that is wider than the window takes several
//! rows: it breaks after a blank, and a word longer than a row at the edge. The
//! rows after the first start under the first character of their line, and in a
//! list under the text of its entry. The last cell of the window stays free for
//! the cursor at the end of a row; only the blank that ends a row may take it.
//!
//! The rows are not kept, because two windows can show one text in different
//! widths. They are found from the start of their line whenever they are
//! needed. The rows of a very long line begin again at fixed places, so that
//! no more than a stretch of it is gone over for that.

use std::borrow::Cow;
use std::ops::Range;

use super::TextView;
use super::grid::Walk;
use crate::frame::Viewport;
use crate::unicode::{self, GraphemeBreak};

/// How long the stretches of a very long line are, in bytes. The rows begin
/// again with each of them.
const STRETCH: usize = if cfg!(test) { 256 } else { 16 * 1024 };
/// How far before its end a stretch may end after a blank, in bytes.
const BACK: usize = if cfg!(test) { 64 } else { 1024 };
/// How many bytes of a line can stand before its text: the indentation and
/// the mark of a list.
const HEAD: usize = if cfg!(test) { 128 } else { 256 };

/// A row of the text: a line, or with wrapping a part of one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Row {
    /// The line, counted from zero.
    pub(super) line: usize,
    /// Where the line starts.
    pub(super) line_start: usize,
    /// The bytes of the row without a line ending. The next row of the same
    /// line starts where they end.
    pub(super) bytes: Range<usize>,
    /// Where the row ends with the line ending, which the last one of a line
    /// has.
    pub(super) end: usize,
    /// Whether its line ends with it.
    pub(super) ends_line: bool,
    /// The cell where it starts.
    pub(super) cell: usize,
}

impl Row {
    /// Whether its line starts with it.
    pub(super) const fn starts_line(&self) -> bool {
        self.bytes.start == self.line_start
    }

    /// Whether it lies above `other`.
    pub(super) const fn is_above(&self, other: &Self) -> bool {
        self.bytes.start < other.bytes.start
    }

    /// Whether a cursor at byte `at` stands in it. The place between two rows
    /// of a line is in the second one.
    pub(super) fn holds(&self, at: usize) -> bool {
        self.bytes.contains(&at) || self.ends_line && at == self.bytes.end
    }

    /// The part of `range`, which has some of the row in it, that lies in the
    /// row's text, from one byte to another, and whether `range` reaches into
    /// the line ending after it.
    pub(super) fn part_of(&self, range: &Range<usize>) -> ([usize; 2], bool) {
        let part = [range.start, range.end].map(|at| at.clamp(self.bytes.start, self.bytes.end));
        (part, range.end.min(self.end) > self.bytes.end)
    }
}

/// The rows of a text in a window.
#[derive(Clone, Copy)]
pub(super) struct Rows<'a> {
    view: &'a TextView,
    /// How many cells a row has for text; `None` when lines are not wrapped.
    width: Option<usize>,
}

impl TextView {
    /// The rows of the text in the window `viewport`.
    pub(super) fn rows(&self, viewport: &Viewport) -> Rows<'_> {
        let width = self
            .wraps()
            .then(|| self.whole_cells(viewport).saturating_sub(1).max(1));
        Rows { view: self, width }
    }

    /// The text in `range`, which is borrowed when it lies in one chunk.
    fn slice(&self, range: Range<usize>) -> Cow<'_, str> {
        let first = self.text.chunks(range.clone()).next().unwrap_or("");
        if first.len() == range.len() {
            Cow::Borrowed(first)
        } else {
            Cow::Owned(self.text.slice_to_string(range))
        }
    }
}

impl<'a> Rows<'a> {
    /// The row that a cursor at byte `index` stands in.
    pub(super) fn at(&self, index: usize) -> Row {
        self.on_line(self.view.text.byte_to_line(index), index)
    }

    /// The row of `line` with byte `index`, the last one when that lies
    /// behind the text of the line.
    pub(super) fn on_line(&self, line: usize, index: usize) -> Row {
        self.stretch(line, index)
            .find(|row| row.ends_line || index < row.bytes.end)
            .unwrap_or_else(|| self.whole(line))
    }

    /// The last row of the text.
    pub(super) fn last(&self) -> Row {
        self.at(self.view.text.len_bytes())
    }

    /// Whether `row` is the last one of the text.
    pub(super) fn is_last(&self, row: &Row) -> bool {
        row.ends_line && row.line + 1 == self.view.text.len_lines()
    }

    /// About how many rows lie above `row`, for the scroll bar: without
    /// wrapping the lines, and with it one more for as many bytes as a row
    /// has cells. Counting them would mean to break all the lines above.
    pub(super) fn rank(&self, row: &Row) -> f64 {
        self.rank_of(row.line, row.bytes.start)
    }

    /// The rank of a row of `line` that starts at byte `start`.
    #[expect(
        clippy::cast_precision_loss,
        reason = "lines and bytes are far below 2^52"
    )]
    fn rank_of(&self, line: usize, start: usize) -> f64 {
        let further = self.width.map_or(0.0, |width| start as f64 / width as f64);
        line as f64 + further
    }

    /// The last row whose rank is at most `rank`, or the first one.
    pub(super) fn ranked(&self, rank: f64) -> Row {
        let text = &self.view.text;
        // The line that starts there or before, and the first one behind.
        let (mut line, mut behind) = (0, text.len_lines());
        while behind - line > 1 {
            let middle = line.midpoint(behind);
            if self.rank_of(middle, text.line_to_byte(middle)) <= rank {
                line = middle;
            } else {
                behind = middle;
            }
        }
        let start = text.line_to_byte(line);
        let rest = rank - self.rank_of(line, start);
        #[expect(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "bytes of a line, and a negative number is none"
        )]
        let bytes = self.width.map_or(0, |width| (rest * width as f64) as usize);
        self.on_line(line, start.saturating_add(bytes))
    }

    /// `row` and all those below it.
    pub(super) fn from(&self, row: &Row) -> Below<'a> {
        let mut stretch = self.stretch(row.line, row.bytes.start);
        stretch.next = Some(row.bytes.start);
        Below {
            rows: *self,
            stretch,
        }
    }

    /// The row `by` rows below `row`, at most the last one.
    pub(super) fn down(&self, row: &Row, by: usize) -> Row {
        if by == 0 {
            return row.clone();
        }
        if self.width.is_none() {
            let last = self.view.text.len_lines() - 1;
            return self.whole(row.line.saturating_add(by).min(last));
        }
        let below = self.from(row).take(by.saturating_add(1));
        below.last().unwrap_or_else(|| row.clone())
    }

    /// The row `by` rows above `row`, at least the first one.
    pub(super) fn up(&self, row: &Row, by: usize) -> Row {
        self.climb(row, by).0
    }

    /// The row `by` rows above `row`, or the first one with the number of
    /// rows that are missing above it.
    pub(super) fn climb(&self, row: &Row, by: usize) -> (Row, usize) {
        if self.width.is_none() {
            let line = row.line.saturating_sub(by);
            return (self.whole(line), by - (row.line - line));
        }
        let (mut row, mut left) = (row.clone(), by);
        while left > 0 {
            // The stretch before the row, from whose start its rows are
            // found.
            let (line, before) = if row.starts_line() {
                let Some(line) = row.line.checked_sub(1) else {
                    break;
                };
                (line, usize::MAX)
            } else {
                (row.line, row.bytes.start - 1)
            };
            let mut above: Vec<Row> = self
                .stretch(line, before)
                .take_while(|other| other.is_above(&row))
                .collect();
            let steps = left.min(above.len());
            if steps == 0 {
                break;
            }
            row = above.swap_remove(above.len() - steps);
            left -= steps;
        }
        (row, left)
    }

    /// How many rows `to` lies below `from`, at most `most`; none when it
    /// lies above.
    pub(super) fn between(&self, from: &Row, to: &Row, most: usize) -> usize {
        if self.width.is_none() {
            return to.line.saturating_sub(from.line).min(most);
        }
        self.from(from)
            .take(most)
            .take_while(|row| row.is_above(to))
            .count()
    }

    /// The cell that byte `index` of `row`, a cluster boundary, starts in.
    pub(super) fn cell_of(&self, row: &Row, index: usize) -> usize {
        self.view.walk(row.bytes.start..index, row.cell).last_cell()
    }

    /// The place for a cursor in `row` nearest to `cell`.
    pub(super) fn place_near(&self, row: &Row, cell: usize) -> usize {
        self.place_in(
            row,
            self.view.walk(row.bytes.clone(), row.cell).nearest(cell),
        )
    }

    /// That before the cluster that `cell` is in.
    pub(super) fn place_under(&self, row: &Row, cell: usize) -> usize {
        self.place_in(row, self.view.walk(row.bytes.clone(), row.cell).under(cell))
    }

    /// `place` if a cursor can stand there in `row`, or else the last one there.
    fn place_in(&self, row: &Row, place: usize) -> usize {
        if row.holds(place) {
            place
        } else {
            self.end_of(row)
        }
    }

    /// The last place for a cursor in `row`. When the line goes on below it
    /// that is before the blank or the character that ends the row, because
    /// the place after it is the start of the next row.
    pub(super) fn end_of(&self, row: &Row) -> usize {
        if row.ends_line {
            return row.bytes.end;
        }
        self.view
            .walk(row.bytes.clone(), row.cell)
            .filter(|(.., starts)| *starts)
            .last()
            .map_or(row.bytes.start, |(index, ..)| index)
    }

    /// The whole of `line` as a row.
    fn whole(&self, line: usize) -> Row {
        self.whole_from(line, self.view.text.line_to_byte(line))
    }

    /// The whole of `line`, which starts at byte `line_start`, as a row.
    fn whole_from(&self, line: usize, line_start: usize) -> Row {
        let (bytes, end) = self.view.line_from(line, line_start);
        Row {
            line,
            line_start,
            bytes,
            end,
            ends_line: true,
            cell: 0,
        }
    }

    /// The rows of the stretch of `line` that holds byte `index`, the first
    /// or the last stretch when that lies before or behind the text of the
    /// line. Without wrapping the line is its only row.
    fn stretch(&self, line: usize, index: usize) -> Stretch<'a> {
        self.stretch_of(self.whole(line), index)
    }

    /// The same for the line that is `whole` as a row.
    fn stretch_of(&self, whole: Row, index: usize) -> Stretch<'a> {
        let content = whole.bytes.clone();
        let Some(width) = self.width else {
            return Stretch {
                next: Some(content.start),
                bytes: content,
                text: Cow::Borrowed(""),
                whole,
                head: 0,
                hang: 0,
                width: usize::MAX,
                tab_width: self.view.tab_width(),
            };
        };
        let bytes = self.stretch_with(&content, index);
        let text = self.view.slice(bytes.clone());
        let (head, cells) = if bytes.start == content.start {
            head_of(&text, self.view.tab_width())
        } else {
            let end = content.end.min(content.start + HEAD);
            let end = self.view.text.floor_char_boundary(end);
            head_of(&self.view.slice(content.start..end), self.view.tab_width())
        };
        Stretch {
            next: Some(bytes.start),
            head: content.start + head,
            hang: cells.min(width / 2),
            bytes,
            text,
            whole,
            width,
            tab_width: self.view.tab_width(),
        }
    }

    /// The bytes of the stretch with byte `index` of a line whose text is
    /// `content`, or of the one nearest to it.
    fn stretch_with(&self, content: &Range<usize>, index: usize) -> Range<usize> {
        if content.len() <= STRETCH {
            return content.clone();
        }
        let index = index.clamp(content.start, content.end - 1);
        let number = (index - content.start) / STRETCH;
        let (start, end) = (
            self.stretch_start(content, number),
            self.stretch_start(content, number + 1),
        );
        if index < end {
            start..end
        } else {
            end..self.stretch_start(content, number + 2)
        }
    }

    /// Where stretch `number` of a line with the text `content` starts: at
    /// its share of the bytes, or a little before it after the last blank
    /// there, and else at the last cluster boundary. Behind the last stretch
    /// it is the end of the text.
    fn stretch_start(&self, content: &Range<usize>, number: usize) -> usize {
        if number == 0 {
            return content.start;
        }
        let text = &self.view.text;
        let place = content.start + number * STRETCH;
        if place >= content.end {
            return content.end;
        }
        let place = text.floor_char_boundary(place);
        let from = text.floor_char_boundary(place - BACK);
        // The character after the place says whether a cluster starts there.
        let end = text.floor_char_boundary(content.end.min(place + 4));
        let piece = self.view.slice(from..end);
        let most = place - from;
        let blank = after_blank(&piece, 0..most);
        from + blank.unwrap_or_else(|| {
            let boundaries = unicode::boundaries(&piece).into_iter();
            let before = boundaries.take_while(|boundary| *boundary <= most);
            before.last().unwrap_or(0)
        })
    }
}

/// The rows of a stretch of a line from one of them on.
struct Stretch<'a> {
    /// The line as one row.
    whole: Row,
    /// The bytes of the stretch: all of the line unless that is very long.
    bytes: Range<usize>,
    /// Its text, without wrapping none.
    text: Cow<'a, str>,
    /// Where the text of the line starts, after its indentation and the mark
    /// of a list; no row ends there because of the blank before it.
    head: usize,
    /// The cell where the rows of the line after the first one start.
    hang: usize,
    /// How many cells a row has for text.
    width: usize,
    /// The cells from one tab stop to the next.
    tab_width: usize,
    /// Where the next row starts.
    next: Option<usize>,
}

impl Stretch<'_> {
    /// Where the row ends that starts at byte `start` of the text in cell
    /// `cell`.
    fn end_of_row(&self, start: usize, cell: usize) -> usize {
        if self.width == usize::MAX {
            return self.bytes.end;
        }
        let first = self.bytes.start;
        let from = start - first;
        // The first cluster that reaches beyond the cells for text.
        let mut walk = Walk::over(&self.text[from..], from, cell, self.tab_width);
        let [(place, _), (after, _)] = walk.find(self.width);
        if place == self.text.len() {
            return first + place;
        }
        if is_blank(self.text.as_bytes()[place]) {
            return first + after;
        }
        let floor = from.max(self.head.saturating_sub(first));
        let blank = after_blank(&self.text, floor..place.max(floor));
        first
            + match blank {
                Some(place) => place,
                None if place > from => place,
                // A cluster wider than the window has a row all the same.
                None => after,
            }
    }
}

impl Iterator for Stretch<'_> {
    type Item = Row;

    fn next(&mut self) -> Option<Row> {
        let start = self.next?;
        let starts_line = start == self.whole.line_start;
        let cell = if starts_line { 0 } else { self.hang };
        let end = self.end_of_row(start, cell);
        self.next = (end < self.bytes.end).then_some(end);
        let ends_line = end == self.whole.bytes.end;
        Some(Row {
            bytes: start..end,
            end: if ends_line { self.whole.end } else { end },
            ends_line,
            cell,
            ..self.whole
        })
    }
}

/// A row of the text and all those below it.
pub(super) struct Below<'a> {
    rows: Rows<'a>,
    stretch: Stretch<'a>,
}

impl Iterator for Below<'_> {
    type Item = Row;

    fn next(&mut self) -> Option<Row> {
        if let Some(row) = self.stretch.next() {
            return Some(row);
        }
        let whole = &self.stretch.whole;
        self.stretch = if self.stretch.bytes.end < whole.bytes.end {
            let whole = whole.clone();
            self.rows.stretch_of(whole, self.stretch.bytes.end)
        } else if whole.line + 1 < self.rows.view.text.len_lines() {
            // The next line starts where this one ends.
            let next = self.rows.whole_from(whole.line + 1, whole.end);
            self.rows.stretch_of(next, 0)
        } else {
            return None;
        };
        self.stretch.next()
    }
}

/// Whether a line may break after `byte`.
const fn is_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t')
}

/// The last place in `range` of `text`, its start excluded, where a cluster
/// starts right after a blank.
fn after_blank(text: &str, range: Range<usize>) -> Option<usize> {
    let bytes = &text.as_bytes()[range.clone()];
    // An accent of its own stands on the space before it, not on a tab.
    let is_marked = |place: usize| {
        let next = text[place..].chars().next();
        next.is_some_and(|character| {
            !character.is_ascii()
                && matches!(
                    unicode::grapheme_break(character),
                    GraphemeBreak::Extend | GraphemeBreak::SpacingMark | GraphemeBreak::Zwj
                )
        })
    };
    let at = bytes.iter().enumerate().rposition(|(at, byte)| {
        *byte == b'\t' || *byte == b' ' && !is_marked(range.start + at + 1)
    })?;
    Some(range.start + at + 1)
}

/// How much of `line` stands before its text, in bytes and in cells: the
/// indentation, and in a list the mark of the entry with the blanks after it
/// and the box of a task.
fn head_of(line: &str, tab_width: usize) -> (usize, usize) {
    let line = &line[..line.floor_char_boundary(HEAD)];
    let after_blanks = |from: usize| {
        let blanks = line.as_bytes()[from..].iter();
        from + blanks.take_while(|byte| is_blank(**byte)).count()
    };
    let mut head = after_blanks(0);
    let rest = &line[head..];
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let mark = match rest[digits..].chars().next() {
        Some('.' | ')') if (1..=9).contains(&digits) => digits + 1,
        Some(mark @ ('-' | '*' | '+' | '\u{2022}' | '\u{2013}')) if digits == 0 => mark.len_utf8(),
        _ => 0,
    };
    let entry = after_blanks(head + mark);
    if mark > 0 && entry > head + mark {
        head = entry;
        let is_task = ["[ ]", "[x]", "[X]"].map(|task| line[entry..].starts_with(task));
        if is_task.contains(&true) && after_blanks(entry + 3) > entry + 3 {
            head = after_blanks(entry + 3);
        }
    }
    let walk = Walk::over(&line[..head], 0, 0, tab_width);
    (head, walk.last_cell())
}

#[cfg(test)]
mod tests;
