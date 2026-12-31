//! The texts of a window for whoever reads them aloud: their characters, words and lines,
//! what is selected, and where that stands.

use std::ops::Range;

use super::around;
use crate::frame::Rect;
use crate::rope::Rope;
use crate::unicode;
use crate::words::{CharClass, Runs};

/// How far around a place a cluster or a word is looked for, in bytes. In a line of a
/// megabyte nobody waits for its start.
const NEAR: usize = 4096;

/// How much of a text is told at once, in units of UTF-16. Nobody listens to more, and a
/// copy of a gigabyte for another program could end the editor.
const MOST: usize = if cfg!(test) { 1 << 16 } else { 16 << 20 };

/// How much of a text is looked through at once for some words, in bytes; little for the
/// tests.
const PIECE: usize = if cfg!(test) { 8 } else { 1 << 20 };

/// A piece of a text, in bytes, by which one goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// What the cursor passes with one press of an arrow.
    Character,
    /// A word or a run of signs, with the blanks behind it.
    Word,
    /// A row where a line is wrapped and shows, and otherwise a line, with its ending.
    Row,
    /// A line with its ending.
    Line,
    /// All of it.
    Whole,
}

/// A stretch of a text, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    /// Where it begins.
    pub start: usize,
    /// Where it ends.
    pub end: usize,
}

impl Span {
    /// The one without a length at `place`.
    #[must_use]
    pub const fn at(place: usize) -> Self {
        Self {
            start: place,
            end: place,
        }
    }

    /// Whether nothing lies in it.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.start >= self.end
    }
}

/// A row of a text that shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    /// What of the text shows in it.
    pub bytes: Range<usize>,
    /// Where the row ends, which is behind the ending of a line.
    pub end: usize,
    /// The whole row in the window.
    pub rect: Rect,
    /// Where its clusters begin, each by its byte and its left edge, and the end behind
    /// the last one.
    pub stops: Vec<(usize, f32)>,
}

impl Row {
    /// The left edge of what begins at byte `at` or holds it.
    fn left_of(&self, at: usize) -> f32 {
        let after = self.stops.partition_point(|(byte, _)| *byte <= at);
        let stop = self.stops.get(after.saturating_sub(1));
        stop.map_or(self.rect.x, |(_, x)| *x)
    }

    /// The right edge of what ends at byte `at` or holds it. A cursor shows there as well:
    /// somebody can have typed the first part of what makes one sign with the next.
    fn right_of(&self, at: usize) -> f32 {
        let before = self.stops.partition_point(|(byte, _)| *byte < at);
        let stop = self.stops.get(before).or_else(|| self.stops.last());
        stop.map_or(self.rect.x, |(_, x)| *x)
    }
}

/// A text in the window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Text {
    /// Its characters.
    pub content: Rope,
    /// What is selected, each from where it began to its cursor; the last one is the one
    /// that was added last, and one without a length is a cursor alone.
    pub selected: Vec<(usize, usize)>,
    /// Those of its rows that show.
    pub rows: Vec<Row>,
    /// Whether it has several lines.
    pub has_lines: bool,
    /// Whether it stays as it is.
    pub is_fixed: bool,
    /// Which row of all that a program wrote its first one is, for a text that grows by
    /// itself.
    pub first: Option<u64>,
}

impl Text {
    /// The cursor that was added last.
    #[must_use]
    pub fn cursor(&self) -> Option<usize> {
        self.selected.last().map(|(_, cursor)| *cursor)
    }

    /// What a program wrote since `before`, once the cursor is in a line further down: the
    /// lines from the one on in which it was that are new or say something else now, up to
    /// where it is. As long as it stays in its line, what changes there is what one types.
    pub(super) fn written_since(&self, before: &Self) -> Option<String> {
        let number_of = |text: &Self| {
            let row = text.content.byte_to_line(text.cursor()?);
            Some(text.first? + row as u64)
        };
        let (from, to) = (number_of(before)?, number_of(self)?);
        let line = |text: &Self, number: u64| {
            let row = usize::try_from(number.checked_sub(text.first?)?).ok()?;
            let line = (row < text.content.len_lines()).then(|| text.content.line_range(row));
            Some(text.content.slice_to_string(line?).trim().to_owned())
        };
        if to <= from {
            return None;
        }
        let lines = (from..=to).filter_map(|number| {
            let own = line(self, number)?;
            let was = line(before, number).unwrap_or_default();
            let new = if number == from {
                // Only what came behind what stood there.
                own.strip_prefix(&was).unwrap_or(&own).trim()
            } else if own == was {
                ""
            } else {
                &own
            };
            (!new.is_empty()).then(|| new.to_owned())
        });
        let lines: Vec<String> = lines.collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    /// `span` within the text and between its characters, however old it is.
    #[must_use]
    pub fn settled(&self, span: Span) -> Span {
        let start = self.content.floor_char_boundary(span.start);
        let end = self.content.floor_char_boundary(span.end).max(start);
        Span { start, end }
    }

    /// What stands in `span`, at most so many units of UTF-16, and of a text of many
    /// megabytes never all.
    #[must_use]
    pub fn read(&self, span: Span, most: Option<usize>) -> String {
        let Span { start, end } = self.settled(span);
        let most = most.map_or(MOST, |most| most.min(MOST));
        // A unit has at most three bytes.
        let end = end.min(start.saturating_add(most.saturating_mul(3)));
        let end = self.content.floor_char_boundary(end);
        let mut text = self.content.slice_to_string(start..end);
        let mut units = 0;
        let cut = text.char_indices().find(|(_, character)| {
            units += character.len_utf16();
            units > most
        });
        if let Some((cut, _)) = cut {
            text.truncate(cut);
        }
        text
    }

    /// The `unit` that byte `at` lies in. The end of the text lies in its last line, and in
    /// no character and no word.
    #[must_use]
    pub fn unit_at(&self, at: usize, unit: Unit) -> Span {
        let at = self.content.floor_char_boundary(at);
        let whole = Span {
            start: 0,
            end: self.content.len_bytes(),
        };
        match unit {
            Unit::Whole => whole,
            Unit::Line => self.line_at(at),
            Unit::Row => {
                let mut rows = self.rows.iter();
                let is_in = |row: &&Row| {
                    let is_last = row.end == whole.end && row.end == at;
                    (row.bytes.start..row.end).contains(&at) || (is_last && row.bytes.end == at)
                };
                rows.find(is_in).map_or_else(
                    || self.line_at(at),
                    |row| Span {
                        start: row.bytes.start,
                        end: row.end,
                    },
                )
            }
            Unit::Character | Unit::Word => self.piece_at(at, unit),
        }
    }

    fn line_at(&self, at: usize) -> Span {
        let line = self.content.byte_to_line(at);
        Span {
            start: self.content.line_to_byte(line),
            end: self.content.line_to_byte(line + 1),
        }
    }

    /// The cluster or the word at byte `at`. A line ending is one of both.
    fn piece_at(&self, at: usize, unit: Unit) -> Span {
        let line = self.line_at(at);
        let from = self.content.floor_char_boundary(at.saturating_sub(NEAR));
        let to = self.content.floor_char_boundary(at + NEAR);
        let (from, to) = (from.max(line.start), to.min(line.end));
        let near = self.content.slice_to_string(from..to);
        let text = near.trim_end_matches('\n');
        let text = if text.len() < near.len() {
            text.strip_suffix('\r').unwrap_or(text)
        } else {
            text
        };
        let end = from + text.len();
        if at >= end {
            return Span {
                start: end,
                end: to,
            };
        }
        let at = at - from;
        let mut span = Span { start: 0, end: 0 };
        if unit == Unit::Character {
            for cluster in unicode::clusters(text) {
                span = Span {
                    start: span.end,
                    end: span.end + cluster.len(),
                };
                if span.end > at {
                    break;
                }
            }
        } else {
            for (class, run) in Runs::new(text.chars(), char::len_utf8) {
                if class == CharClass::Space {
                    span.end = run.end;
                } else if run.start > at {
                    break;
                } else {
                    span = Span {
                        start: run.start,
                        end: run.end,
                    };
                }
            }
        }
        Span {
            start: from + span.start,
            end: from + span.end,
        }
    }

    /// Where the next `unit` behind byte `at` begins, or the one before it; `None` at the
    /// end and at the start of the text.
    #[must_use]
    pub fn next(&self, at: usize, unit: Unit, forward: bool) -> Option<usize> {
        let at = self.content.floor_char_boundary(at);
        if forward {
            let end = self.unit_at(at, unit).end;
            return (end > at).then_some(end);
        }
        // From within one it goes to its start.
        Some(self.unit_at(at.checked_sub(1)?, unit).start)
    }

    /// `span` widened to the `unit` that it begins in.
    #[must_use]
    pub fn enclosing(&self, span: Span, unit: Unit) -> Span {
        self.unit_at(self.settled(span).start, unit)
    }

    /// `span` moved on by `count` units, or back, and how many it went. One without a
    /// length stays without, and any other covers one unit then.
    #[must_use]
    pub fn moved(&self, span: Span, unit: Unit, count: i32) -> (Span, i32) {
        let span = self.settled(span);
        let was_empty = span.is_empty();
        let start = if was_empty {
            span.start
        } else {
            self.unit_at(span.start, unit).start
        };
        let (mut at, mut went) = (start, 0);
        while went != count {
            let Some(next) = self.next(at, unit, count > 0) else {
                break;
            };
            // At the end of the text there is another unit only where an empty line is.
            // A cursor alone also goes behind the last character.
            let there = self.unit_at(next, unit);
            let is_one = match unit {
                Unit::Character => was_empty || !there.is_empty(),
                Unit::Word => !there.is_empty(),
                Unit::Row | Unit::Line | Unit::Whole => there.start == next,
            };
            if !is_one {
                break;
            }
            at = next;
            went += count.signum();
        }
        let span = if was_empty {
            Span::at(at)
        } else {
            self.unit_at(at, unit)
        };
        (span, went)
    }

    /// The end or the start of `span` moved by `count` units, and how many it went. The
    /// other one goes along where it would lie on the wrong side.
    #[must_use]
    pub fn stretched(&self, span: Span, is_end: bool, unit: Unit, count: i32) -> (Span, i32) {
        let span = self.settled(span);
        let (mut at, mut went) = (if is_end { span.end } else { span.start }, 0);
        while went != count {
            let Some(next) = self.next(at, unit, count > 0) else {
                break;
            };
            at = next;
            went += count.signum();
        }
        let span = if is_end {
            Span {
                start: span.start.min(at),
                end: at,
            }
        } else {
            Span {
                start: at,
                end: span.end.max(at),
            }
        };
        (span, went)
    }

    /// The first place in `span` where `words` stand, or the last one.
    #[must_use]
    pub fn find(
        &self,
        span: Span,
        words: &str,
        backward: bool,
        ignores_case: bool,
    ) -> Option<Span> {
        let Span { start, end } = self.settled(span);
        let length_in = |text: &str| -> Option<usize> {
            let mut rest = text.chars();
            let mut length = 0;
            for wanted in words.chars() {
                let own = rest.next()?;
                let is_same =
                    own == wanted || (ignores_case && own.to_lowercase().eq(wanted.to_lowercase()));
                if !is_same {
                    return None;
                }
                length += own.len_utf8();
            }
            (length > 0).then_some(length)
        };
        // Piece by piece, each with as much of the next one as the words can take.
        let over = words.chars().count() * 4;
        let in_piece = |piece: usize| {
            let from = start + piece * PIECE;
            let ends = [from, from + PIECE + over].map(|at| {
                let at = at.min(end);
                self.content.floor_char_boundary(at)
            });
            let text = self.content.slice_to_string(ends[0]..ends[1]);
            let mut places = text.char_indices().map(|(at, _)| at);
            let found = |at: usize| {
                length_in(&text[at..]).map(|length| Span {
                    start: ends[0] + at,
                    end: ends[0] + at + length,
                })
            };
            if backward {
                places.rev().find_map(found)
            } else {
                places.find_map(found)
            }
        };
        let mut pieces = 0..=(end - start) / PIECE;
        if backward {
            pieces.rev().find_map(in_piece)
        } else {
            pieces.find_map(in_piece)
        }
    }

    /// Where `span` shows in the window, a rectangle for each row. A place without a length
    /// has one as wide as a cursor.
    #[must_use]
    pub fn places(&self, span: Span) -> Vec<Rect> {
        let span = self.settled(span);
        let rows = self.rows.iter().filter_map(|row| {
            // What a window that is scrolled sideways shows of the row.
            let ends = row.stops.first().zip(row.stops.last());
            let (first, last) = ends.map(|((first, _), (last, _))| (*first, *last))?;
            let start = span.start.max(first);
            let end = span.end.min(last);
            let is_there = if span.is_empty() {
                start == span.start && start <= last && self.is_row_of(row, start)
            } else {
                start < end
            };
            if !is_there {
                return None;
            }
            let right = row.right_of(end);
            let left = if span.is_empty() {
                right
            } else {
                row.left_of(start)
            };
            Some(Rect {
                x: left,
                width: (right - left).max(1.0),
                ..row.rect
            })
        });
        rows.collect()
    }

    /// The smallest rectangle around all that shows of `span`; `None` when nothing does.
    #[must_use]
    pub fn place(&self, span: Span) -> Option<Rect> {
        self.places(span).into_iter().reduce(around)
    }

    /// Whether a cursor at `at` stands in `row` and not in the next one of the same line.
    fn is_row_of(&self, row: &Row, at: usize) -> bool {
        at < row.end || (at == row.end && row.end == self.content.len_bytes())
    }

    /// The byte nearest to the point `(x, y)`.
    #[must_use]
    pub fn nearest(&self, x: f32, y: f32) -> usize {
        let mut rows = self.rows.iter();
        let row = rows.find(|row| y < row.rect.y + row.rect.height);
        let Some(row) = row.or_else(|| self.rows.last()) else {
            return self.cursor().unwrap_or(0);
        };
        let mut stops = row.stops.windows(2);
        let stop = stops.find(|pair| x < f32::midpoint(pair[0].1, pair[1].1));
        stop.map_or(row.bytes.end, |pair| pair[0].0)
    }
}
