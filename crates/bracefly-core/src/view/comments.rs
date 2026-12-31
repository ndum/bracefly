//! The comment commands. Comment Line comments or uncomments the lines of each
//! cursor: with the language's line mark at the smallest indentation of the
//! lines, or, where the language has no line mark, by wrapping each line in its
//! block marks; blank lines stay as they are; without a selection the cursors
//! go down a line afterwards, as in the IntelliJ Platform. Block Comment wraps
//! the selection, or the line without one, in the block marks, or takes them
//! away again; it does nothing where the language has no block marks. Both do
//! nothing in JSON without comments and in plain text. A region that HTML or
//! Markdown handed over uses the marks of its own language, and the text
//! between JSX tags uses `{/* */}`. Without tokens the marks are the file's.

use super::cursors::Cursor;
use std::ops::Range;

use super::TextView;
use crate::frame::Viewport;
use crate::history::{Caret, EditKind};
use crate::indentation::split;
use crate::lang::{CommentMarks, JSX_COMMENT};

/// How one line of `end` bytes changes: `removed` bytes at `at` give way to
/// `inserted` bytes; what changes at its end only shortens or lengthens it.
#[derive(Clone, Copy, Default)]
struct LineChange {
    at: usize,
    removed: usize,
    inserted: usize,
    end: usize,
}

impl LineChange {
    /// Where a position `offset` of the old line lies in the new one, which
    /// is `length` bytes long; the end stays the end.
    fn place(&self, offset: usize, length: usize) -> usize {
        if offset >= self.end && self.end > 0 {
            return length;
        }
        let moved = if offset <= self.at {
            offset
        } else if offset < self.at + self.removed {
            self.at + self.inserted
        } else {
            offset - self.removed + self.inserted
        };
        moved.min(length)
    }
}

/// The marks before and after a block comment.
type BlockMarks = (&'static str, &'static str);

/// What Block Comment changes in a text, before and behind what lies in the
/// marks: the bytes that go, and what comes in their place.
struct Toggle {
    open: (Range<usize>, String),
    close: (Range<usize>, String),
}

impl TextView {
    /// The comment marks at byte `at`: those of the region there, `{/* */}`
    /// between JSX tags, and the file's language's without tokens.
    fn marks_at(&mut self, at: usize) -> CommentMarks {
        match self.highlight.context(&self.text, at) {
            Some(context) if context.region.jsx_text => CommentMarks {
                line: None,
                block: Some(JSX_COMMENT),
            },
            Some(context) => context.region.language.comment_marks(),
            None => self.highlight.language().comment_marks(),
        }
    }

    /// Comment Line: comments the lines of every cursor, or uncomments them
    /// when all of them are comments already. Returns whether anything changed.
    pub(super) fn comment_lines(&mut self, viewport: &Viewport) -> bool {
        let selected = self
            .all_cursors()
            .iter()
            .any(|cursor| cursor.selection().is_some());
        let blocks = self.line_blocks(false);
        let before = self.begin_edit();
        let changed = self.for_each_block(blocks, |view, (first, last)| {
            let old = view.line_contents(first, last);
            // The marks of the region where the first line with text starts.
            let Some((line, content)) = (first..=last)
                .zip(&old)
                .find(|(_, content)| !content.trim().is_empty())
            else {
                return false;
            };
            let (blanks, _) = split(content);
            let marks = view.marks_at(view.text.line_to_byte(line) + blanks.len());
            let Some((lines, changes)) = comment_block(&old, marks) else {
                return false;
            };
            if lines == old {
                return false;
            }
            view.rewrite_lines((first, last), &lines, |line, offset, _| {
                (line, changes[line].place(offset, lines[line].len()))
            });
            true
        });
        if changed && !selected {
            // As in the IntelliJ Platform, the cursors go down a line.
            self.for_each_cursor(viewport, |view, _| {
                let line = view.text.byte_to_line(view.cursor);
                if line + 1 < view.text.len_lines() {
                    let column = view.column_of(view.cursor);
                    view.put_cursor(view.byte_at_column(line + 1, column));
                    // In a wrapped line the cell of the row is another one.
                    view.goal_column = (!view.wraps()).then_some(column);
                }
                false
            });
        }
        // Redo brings the cursors to where they went.
        self.end_edit(before);
        if changed {
            self.reveal(viewport);
        }
        changed
    }

    /// The range with the block marks that stand right around `range`, which
    /// lies in a comment then, and these marks.
    fn marks_around(&mut self, range: &Range<usize>) -> Option<(Range<usize>, BlockMarks)> {
        let own = self.marks_at(range.start).block;
        [Some(JSX_COMMENT), own]
            .into_iter()
            .flatten()
            .find_map(|marks| {
                let (open, close) = marks;
                let start = range.start.checked_sub(open.len())?;
                let end = range.end + close.len();
                let stands = |place: Range<usize>, mark: &str| {
                    self.text.is_char_boundary(place.start)
                        && self.text.is_char_boundary(place.end)
                        && self.text.slice_to_string(place) == mark
                };
                let is_there = end <= self.text.len_bytes()
                    && stands(start..range.start, open)
                    && stands(range.end..end, close);
                // They are the marks of what the comment stands in.
                (is_there && self.marks_at(start).block == Some(marks))
                    .then_some((start..end, marks))
            })
    }

    /// Block Comment: wraps the selection of every cursor, or its line without
    /// one, in the block marks, or takes them away when it is wrapped already.
    /// Returns whether anything changed.
    pub(super) fn block_comment(&mut self, viewport: &Viewport) -> bool {
        // A line gets its marks once, however many cursors stand in it. One
        // without a selection adds none beside a selection, which would lie
        // in a comment in a comment then.
        let lines_of = |range: Range<usize>| self.text.touched_lines(&range);
        let cursors = self.all_cursors();
        let selections = cursors.iter().filter_map(Cursor::selection);
        let mut selected: Vec<(usize, usize)> = selections.map(lines_of).collect();
        selected.sort_unstable();
        let is_selected = |line: usize| {
            let place = selected.partition_point(|(_, last)| *last < line);
            selected.get(place).is_some_and(|(first, _)| *first <= line)
        };
        let mut done = None;
        self.for_each_cursor(viewport, |view, _| {
            let selection = view.selection();
            let range = if let Some(range) = &selection {
                range.clone()
            } else {
                let line = view.text.byte_to_line(view.cursor);
                if done.replace(line) == Some(line) || is_selected(line) {
                    return false;
                }
                // The line without its indentation.
                let start = view.text.line_to_byte(line);
                let end = view.content_end(line);
                start + view.blanks_of(line, end).len()..end
            };
            // The first time leaves only what is in the marks selected.
            let around = selection
                .as_ref()
                .and_then(|range| view.marks_around(range));
            let own = view.marks_at(range.start).block;
            let Some((range, (open, close))) = around.or(own.map(|marks| (range, marks))) else {
                return false;
            };
            let text = view.text.slice_to_string(range.clone());
            let Some(toggle) = toggle_block(&text, open, close, selection.is_none()) else {
                return false;
            };
            let in_text = |part: Range<usize>| range.start + part.start..range.start + part.end;
            let ((open, opening), (close, closing)) = (toggle.open, toggle.close);
            let (open, close) = (in_text(open), in_text(close));
            // Where a place between the marks lies afterwards.
            let moved =
                |at: usize| at.clamp(open.end, close.start) - open.end + open.start + opening.len();
            let caret = Caret {
                cursor: moved(selection.as_ref().map_or(view.cursor, |_| close.start)),
                anchor: selection.map(|_| moved(open.end)),
            };
            // Only the marks change, so that the other cursors in the line
            // go with their letters; the end first, which moves nothing.
            view.replace(close, &closing, EditKind::Other, viewport);
            view.replace_with_caret(open, &opening, EditKind::Other, caret, viewport);
            true
        })
    }
}

/// Whether `text` is wrapped in `open` and `close`.
fn is_wrapped(text: &str, open: &str, close: &str) -> bool {
    text.len() >= open.len() + close.len() && text.starts_with(open) && text.ends_with(close)
}

/// The lines of a block commented or uncommented with `marks`, and how each
/// line changed; `None` when the marks allow nothing or the block has no
/// text.
fn comment_block(old: &[String], marks: CommentMarks) -> Option<(Vec<String>, Vec<LineChange>)> {
    let has_text = |content: &&String| !content.trim().is_empty();
    let indentation = |content: &String| split(content).0.len();
    let smallest = old.iter().filter(has_text).map(indentation).min()?;
    let mut lines = Vec::with_capacity(old.len());
    let mut changes = Vec::with_capacity(old.len());
    if let Some(mark) = marks.line {
        let commented = old
            .iter()
            .filter(has_text)
            .all(|content| split(content).1.starts_with(mark));
        for content in old {
            let (line, change) = if content.trim().is_empty() {
                (content.clone(), LineChange::default())
            } else if commented {
                let at = indentation(content);
                let rest = &content[at + mark.len()..];
                let removed = mark.len() + usize::from(rest.starts_with(' '));
                (
                    format!("{}{}", &content[..at], &content[at + removed..]),
                    LineChange {
                        at,
                        removed,
                        inserted: 0,
                        end: content.len(),
                    },
                )
            } else {
                (
                    format!("{}{mark} {}", &content[..smallest], &content[smallest..]),
                    LineChange {
                        at: smallest,
                        removed: 0,
                        inserted: mark.len() + 1,
                        end: content.len(),
                    },
                )
            };
            lines.push(line);
            changes.push(change);
        }
        return Some((lines, changes));
    }
    let (open, close) = marks.block?;
    let wrapped = old
        .iter()
        .filter(has_text)
        .all(|content| is_wrapped(split(content).1.trim_end(), open, close));
    for content in old {
        let (line, change) = if content.trim().is_empty() {
            (content.clone(), LineChange::default())
        } else if wrapped {
            let at = indentation(content);
            let body = content[at..].trim_end();
            let inner = &body[open.len()..body.len() - close.len()];
            let removed = open.len() + usize::from(inner.starts_with(' '));
            let inner = inner.strip_prefix(' ').unwrap_or(inner);
            let inner = inner.strip_suffix(' ').unwrap_or(inner);
            (
                format!("{}{inner}", &content[..at]),
                LineChange {
                    at,
                    removed,
                    inserted: 0,
                    end: content.len(),
                },
            )
        } else {
            (
                format!(
                    "{}{open} {} {close}",
                    &content[..smallest],
                    content[smallest..].trim_end()
                ),
                LineChange {
                    at: smallest,
                    removed: 0,
                    inserted: open.len() + 1,
                    end: content.len(),
                },
            )
        };
        lines.push(line);
        changes.push(change);
    }
    Some((lines, changes))
}

/// What Block Comment does to `text`: takes the marks `open` and `close`
/// away when they wrap it, blanks inside them included, or wraps it in
/// them, with a blank inside each mark when `spaced`. `None` for a text of
/// blanks only.
fn toggle_block(text: &str, open: &str, close: &str, spaced: bool) -> Option<Toggle> {
    if text.trim().is_empty() {
        return None;
    }
    let trimmed = text.trim();
    if is_wrapped(trimmed, open, close) {
        let first = text.len() - text.trim_start().len();
        let inside = &trimmed[open.len()..trimmed.len() - close.len()];
        let start = first + open.len() + usize::from(inside.starts_with(' '));
        let inside = inside.strip_prefix(' ').unwrap_or(inside);
        let end = start + inside.strip_suffix(' ').unwrap_or(inside).len();
        return Some(Toggle {
            open: (first..start, String::new()),
            close: (end..first + trimmed.len(), String::new()),
        });
    }
    let space = if spaced { " " } else { "" };
    Some(Toggle {
        open: (0..0, format!("{open}{space}")),
        close: (text.len()..text.len(), format!("{space}{close}")),
    })
}
