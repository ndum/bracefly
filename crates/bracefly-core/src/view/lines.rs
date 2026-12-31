//! The commands of the view that work on whole lines: indenting and
//! unindenting, duplicating, deleting and moving lines. With several cursors
//! they work on the lines of every cursor: the touched lines form blocks, each
//! block is rewritten in one replacement, and the whole command is one step of
//! undo. The cursors and selections stay on the same text.

use std::ops::Range;

use super::TextView;
use super::cursors::Cursor;
use crate::frame::Viewport;
use crate::history::EditKind;
use crate::indentation::split;

impl TextView {
    /// The first and the last line that `cursor`'s selection, or the cursor
    /// without one, touches; a selection that ends at the start of a line
    /// does not touch that line.
    fn touched_lines(&self, cursor: &Cursor) -> (usize, usize) {
        self.text.touched_lines(&(cursor.start()..cursor.end()))
    }

    /// The blocks of lines that the cursors touch, in the order of the text.
    /// Blocks that share a line are one, and with `adjacent` also blocks that
    /// follow each other directly.
    pub(super) fn line_blocks(&self, adjacent: bool) -> Vec<(usize, usize)> {
        let mut blocks: Vec<(usize, usize)> = Vec::new();
        for cursor in self.all_cursors() {
            let (first, last) = self.touched_lines(&cursor);
            match blocks.last_mut() {
                Some(block) if first <= block.1 + usize::from(adjacent) => {
                    block.1 = block.1.max(last);
                }
                _ => blocks.push((first, last)),
            }
        }
        blocks
    }

    /// The lines that the cursors and the selections touch, in blocks.
    pub(crate) fn lines_of_cursors(&self) -> Vec<Range<usize>> {
        let blocks = self.line_blocks(true).into_iter();
        blocks.map(|(first, last)| first..last + 1).collect()
    }

    /// Whether the selection of a cursor goes over the end of a line.
    pub(super) fn touches_lines(&self) -> bool {
        self.all_cursors().iter().any(|cursor| {
            self.text.byte_to_line(cursor.start()) < self.text.byte_to_line(cursor.end())
        })
    }

    /// The line of `index` and its byte offset within that line.
    fn line_and_offset(&self, index: usize) -> (usize, usize) {
        let line = self.text.byte_to_line(index);
        (line, index - self.text.line_to_byte(line))
    }

    /// The contents of lines `first` to `last`, without their line endings.
    pub(super) fn line_contents(&self, first: usize, last: usize) -> Vec<String> {
        (first..=last)
            .map(|line| {
                self.text
                    .slice_to_string(self.text.line_to_byte(line)..self.content_end(line))
            })
            .collect()
    }

    /// Runs `action`, which rewrites lines, for each of `blocks`, from the last
    /// in the text to the first, so that the numbers of the lines before stay
    /// right; its changes are one step of undo. Cursors that meet are merged
    /// afterwards. Returns whether any call of `action` returned true.
    pub(super) fn for_each_block(
        &mut self,
        blocks: Vec<(usize, usize)>,
        mut action: impl FnMut(&mut Self, (usize, usize)) -> bool,
    ) -> bool {
        let before = self.begin_edit();
        let primary = self.part_cursors();
        let mut changed = false;
        for block in blocks.into_iter().rev() {
            changed |= action(self, block);
        }
        self.join_cursors(primary);
        self.merge_cursors();
        if changed {
            self.forget_goals();
        }
        self.end_edit(before);
        changed
    }

    /// Replaces `range` with `text` as one change of an action of
    /// [`Self::for_each_block`], and moves every cursor along: a position for
    /// which `inside` holds, which also gets whether a selection ends there, goes
    /// where `place` puts it in the changed text, given the text before the
    /// change and whether its cursor has a selection; positions after the range
    /// move with the text, and the others stay.
    fn replace_placing(
        &mut self,
        range: Range<usize>,
        text: &str,
        inside: impl Fn(usize, bool) -> bool,
        place: impl Fn(&Self, usize, bool) -> usize,
    ) {
        let map = |view: &Self, at: usize, selection: Option<&Range<usize>>| -> usize {
            if inside(at, selection.is_some_and(|own| own.end == at)) {
                place(view, at, selection.is_some())
            } else if at >= range.end {
                at - (range.end - range.start) + text.len()
            } else {
                at.min(range.start)
            }
        };
        // The cursors that the range touches: some may have been touched by
        // the block after it already, and those that were not lie before it.
        let mut touched = Vec::new();
        while let Some(cursor) = self.acted.pop_before(range.end + 1) {
            touched.push(cursor);
        }
        touched.reverse();
        while let Some(cursor) = self.others.pop_if(|other| other.end() >= range.start) {
            touched.push(cursor);
        }
        for cursor in &mut touched {
            let selection = cursor.selection();
            cursor.cursor = map(self, cursor.cursor, selection.as_ref());
            let anchor = cursor.anchor;
            cursor.anchor = anchor.map(|anchor| map(self, anchor, selection.as_ref()));
        }
        self.acted.follow(&range, text.len());
        for cursor in touched {
            self.acted.push(cursor);
        }
        let change = self.put(range, text);
        self.auto_closers.clear();
        if let Some(pending) = &mut self.pending {
            pending.push(EditKind::Other, change);
        }
    }

    /// Replaces lines `first` to `last` with `lines`, joined by the file's
    /// line ending, in an action of [`Self::for_each_block`]; the range keeps
    /// its final line ending if it had one. A cursor on these lines goes
    /// where `place` puts it: given its line, counted from `first`, its byte
    /// offset in that line and whether it has a selection, `place` answers
    /// with a line counted from `first` in the new lines and an offset in it;
    /// a line past the new lines means the end of the replaced text.
    pub(super) fn rewrite_lines(
        &mut self,
        range: (usize, usize),
        lines: &[String],
        place: impl Fn(usize, usize, bool) -> (usize, usize),
    ) {
        self.rewrite_lines_above(range, lines, None, place);
    }

    /// The same, but a selection that ends right below the range, as one of whole lines
    /// does, ends at the start of the new line `below` then.
    fn rewrite_lines_above(
        &mut self,
        (first, last): (usize, usize),
        lines: &[String],
        below: Option<usize>,
        place: impl Fn(usize, usize, bool) -> (usize, usize),
    ) {
        let start = self.text.line_to_byte(first);
        let end = self.line_end_with_ending(last);
        // The last line of the text ends without a line ending, and a cursor
        // at its end is on it.
        let open_end = end == self.content_end(last);
        let ending = self.ending();
        let mut text = lines.join(ending);
        if !open_end {
            text.push_str(ending);
        }
        let old_starts: Vec<usize> = (first..=last)
            .map(|line| self.text.line_to_byte(line))
            .collect();
        let mut new_starts = Vec::with_capacity(lines.len());
        let mut at = start;
        for content in lines {
            new_starts.push(at);
            at += content.len() + ending.len();
        }
        let new_end = start + text.len();
        let lengths: Vec<usize> = lines.iter().map(String::len).collect();
        self.replace_placing(
            start..end,
            &text,
            |at, is_end| {
                let is_below = open_end || is_end && below.is_some();
                at >= start && (at < end || at == end && is_below)
            },
            |_, at, selected| {
                if let Some(line) = below.filter(|_| at == end && !open_end) {
                    return new_starts[line];
                }
                let line = old_starts.partition_point(|line_start| *line_start <= at) - 1;
                let (line, offset) = place(line, at - old_starts[line], selected);
                if line >= lengths.len() {
                    new_end
                } else {
                    new_starts[line] + offset.min(lengths[line])
                }
            },
        );
    }

    /// Indents the lines of the cursors' selections by one level, or unindents
    /// the lines of the cursors and selections by one, as far as they go. The
    /// blanks at the start of each line are written anew, the way the text is
    /// indented; empty lines stay empty. Returns whether anything changed.
    pub(super) fn shift_lines(&mut self, indent: bool, viewport: &Viewport) -> bool {
        let indentation = self.indentation();
        let blocks = self.line_blocks(false);
        let changed = self.for_each_block(blocks, |view, (first, last)| {
            let old = view.line_contents(first, last);
            let mut lines = Vec::with_capacity(old.len());
            // The blanks of each line before and after.
            let mut changes = Vec::with_capacity(old.len());
            for content in &old {
                let (blanks, text) = split(content);
                let shifted = match indent {
                    true if content.is_empty() => String::new(),
                    true => indentation.deeper(blanks),
                    false => indentation.less_deep(blanks),
                };
                lines.push(format!("{shifted}{text}"));
                changes.push((blanks, shifted));
            }
            if lines == old {
                return false;
            }
            view.rewrite_lines((first, last), &lines, |line, offset, selected| {
                let (blanks, shifted) = &changes[line];
                let offset = if offset == 0 && selected {
                    // It stays there, so that whole selected lines stay
                    // whole.
                    0
                } else if offset >= blanks.len() {
                    offset - blanks.len() + shifted.len()
                } else {
                    // Between the blanks it goes as far as the text does.
                    let cell_after = |blanks: &str| indentation.cell_after(blanks);
                    let cell = cell_after(&blanks[..offset]) + cell_after(shifted);
                    indentation.place_at(shifted, cell.saturating_sub(cell_after(blanks)))
                };
                (line, offset)
            });
            true
        });
        if changed {
            self.reveal(viewport);
        }
        changed
    }

    /// Duplicates each cursor's selection after itself and selects the copy, or
    /// without a selection the cursor's line below itself, with the cursor on
    /// the copy. Returns whether anything changed.
    pub(super) fn duplicate(&mut self, viewport: &Viewport) -> bool {
        self.for_each_cursor(viewport, |view, _| {
            if let Some(range) = view.selection() {
                let copy = view.text.slice_to_string(range.clone());
                let caret = crate::history::Caret {
                    cursor: range.end + copy.len(),
                    anchor: Some(range.end),
                };
                view.replace_with_caret(
                    range.end..range.end,
                    &copy,
                    EditKind::Other,
                    caret,
                    viewport,
                );
                return true;
            }
            let (line, offset) = view.line_and_offset(view.cursor);
            let at = view.content_end(line);
            let ending = view.ending();
            let copy = format!("{ending}{}", view.line_contents(line, line).concat());
            let cursor = at + ending.len() + offset;
            view.replace_to(at..at, &copy, EditKind::Other, cursor, viewport);
            true
        })
    }

    /// Deletes the lines of the cursors and selections with their line endings;
    /// each cursor keeps its column on the line that takes their place, and
    /// what was selected went with them. Returns whether anything changed.
    pub(super) fn delete_lines(&mut self, viewport: &Viewport) -> bool {
        let blocks = self.line_blocks(true);
        let before = self.begin_edit();
        self.anchor = None;
        for other in &mut self.others {
            other.anchor = None;
        }
        let changed = self.for_each_block(blocks, |view, (first, last)| {
            let block_start = view.text.line_to_byte(first);
            let end = view.line_end_with_ending(last);
            let next = last + 1 < view.text.len_lines();
            // The last lines of the text take the line ending before them, so
            // that no empty line stays behind.
            let start = if !next && first > 0 {
                view.content_end(first - 1)
            } else {
                block_start
            };
            if start == end {
                return false;
            }
            view.replace_placing(
                start..end,
                "",
                |at, _| at >= block_start && (at < end || (!next && at == end)),
                |view, at, _| {
                    let column = view.column_of(at);
                    if next {
                        // The next line moves up into the place of the deleted
                        // ones.
                        view.byte_at_column(last + 1, column) - (end - start)
                    } else if first > 0 {
                        view.byte_at_column(first - 1, column)
                    } else {
                        0
                    }
                },
            );
            true
        });
        self.end_edit(before);
        if changed {
            self.reveal(viewport);
        }
        changed
    }

    /// Moves the lines of the cursors and selections up or down by one line,
    /// with the cursors and selections; nothing moves when a block of them is
    /// at the edge of the text. Returns whether anything changed.
    pub(super) fn move_lines(&mut self, up: bool, viewport: &Viewport) -> bool {
        let blocks = self.line_blocks(true);
        let at_edge = match (blocks.first(), blocks.last()) {
            (Some(top), Some(bottom)) => {
                if up {
                    top.0 == 0
                } else {
                    bottom.1 + 1 >= self.text.len_lines()
                }
            }
            _ => true,
        };
        if at_edge {
            return false;
        }
        self.for_each_block(blocks, |view, (first, last)| {
            let range = if up {
                (first - 1, last)
            } else {
                (first, last + 1)
            };
            let mut lines = view.line_contents(range.0, range.1);
            if up {
                lines.rotate_left(1);
            } else {
                lines.rotate_right(1);
            }
            // The lines of the block move by one; the end of a selection at
            // the start of the line below the block stays after it. On the line
            // that they pass nothing stands but such an end of the block above it.
            let below = up.then(|| lines.len() - 1);
            view.rewrite_lines_above(range, &lines, below, |line, offset, _| {
                let line = if up { line.saturating_sub(1) } else { line + 1 };
                (line, offset)
            });
            true
        });
        self.reveal(viewport);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::cursors::Cursor;
    use super::TextView;
    use crate::testing::Random;

    #[test]
    fn every_cursor_goes_where_a_changed_range_puts_it() {
        const TEXT: &str = "abcdefghijklmnopqrstuvwxyz";
        let mut random = Random(0x9C_11E5);
        let mut at_end = 0;
        for _ in 0..2_000 {
            // In the order of the text, some with a selection.
            let mut all: Vec<Cursor> = Vec::new();
            let mut next = random.below(4);
            while next < TEXT.len() - 3 {
                let end = next + random.below(4);
                let (cursor, anchor) = if random.below(2) == 0 {
                    (next, (end > next).then_some(end))
                } else {
                    (end, (end > next).then_some(next))
                };
                all.push(Cursor::at(cursor, anchor, all.len() as u64));
                next = end + 1 + random.below(4);
            }
            let start = random.below(TEXT.len());
            let end = (start + random.below(6)).min(TEXT.len());
            let has_end = random.below(2) == 0;
            // Or only where a selection ends.
            let has_ends = random.below(2) == 0;
            let inside = |at: usize, is_end: bool| {
                at >= start && (at < end || at == end && (has_end || has_ends && is_end))
            };
            let place = |at: usize, selected: bool| 100 + 2 * at + usize::from(selected);
            // Some of the last ones have acted already.
            let mut view = TextView::new(TEXT.into());
            let split = random.below(all.len() + 1);
            view.others = all[..split].to_vec();
            for cursor in all[split..].iter().rev() {
                view.acted.push(*cursor);
                at_end += usize::from(has_end && cursor.start() == end);
            }
            view.replace_placing(start..end, "XY", inside, |_, at, selected| {
                place(at, selected)
            });
            let mut now = std::mem::take(&mut view.others);
            while let Some(cursor) = view.acted.pop() {
                now.push(cursor);
            }
            let moved = |cursor: &Cursor| {
                let selection = cursor.selection();
                let to = |at: usize| {
                    if inside(at, selection.as_ref().is_some_and(|own| own.end == at)) {
                        place(at, selection.is_some())
                    } else if at >= end {
                        at - (end - start) + 2
                    } else {
                        at.min(start)
                    }
                };
                Cursor {
                    cursor: to(cursor.cursor),
                    anchor: cursor.anchor.map(to),
                    ..*cursor
                }
            };
            let expected: Vec<Cursor> = all.iter().map(moved).collect();
            assert_eq!(now, expected, "{start}..{end}, {has_end}: {all:?}");
        }
        assert!(at_end > 50, "{at_end}");
    }
}
