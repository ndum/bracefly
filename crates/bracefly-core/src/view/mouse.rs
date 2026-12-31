//! The mouse over a text: a press puts the cursor or selects a word or a line, and a drag
//! selects on from there.

use crate::frame::Viewport;
use crate::ui::{Modifiers, MouseAction};
use std::ops::Range;
use std::time::Instant;

use super::{Drag, Gesture, TextView, Unit};
impl TextView {
    /// The range that a press selects at `index` in `unit`: nothing, the
    /// word or run of spaces around it, or its line with the line ending.
    fn unit_range(&self, index: usize, unit: Unit) -> Range<usize> {
        match unit {
            Unit::Character => index..index,
            Unit::Word => self.word_of(index),
            Unit::Line => {
                let line = self.text.byte_to_line(index);
                self.text.line_to_byte(line)..self.line_end_with_ending(line)
            }
        }
    }

    /// Handles the main mouse button; returns whether anything changed.
    pub(super) fn mouse(
        &mut self,
        action: MouseAction,
        (x, y): (f32, f32),
        modifiers: Modifiers,
        viewport: &Viewport,
    ) -> bool {
        // A move of the cursor ends the open step of undo.
        self.history.seal();
        self.auto_closers.clear();
        match action {
            MouseAction::Press { clicks } => {
                // Beside the text a press goes to the first cell that shows.
                let x = x.max(self.text_left(viewport));
                let index = self.position_at(x, y, viewport);
                self.end_drag();
                if modifiers.alt && !modifiers.control {
                    if modifiers.shift {
                        // Alt and Shift with a click add a cursor, or remove
                        // the one there; a drag gives the added cursor a
                        // selection.
                        let added = !self
                            .all_cursors()
                            .iter()
                            .any(|cursor| cursor.cursor == index);
                        let changed = self.toggle_cursor(index);
                        if added {
                            self.drag = Some(Drag {
                                unit: Unit::Character,
                                start: index,
                                end: index,
                            });
                        }
                        return changed;
                    }
                    // Alt and a drag select a rectangle.
                    if let Some((row, cell)) = self.cell_at(x, y, viewport) {
                        self.single_cursor();
                        let row = row.bytes.start;
                        self.gesture = Some(Gesture { row, cell });
                        return self.drag_rectangle(x, y, viewport) | true;
                    }
                }
                // A click without Alt leaves one cursor.
                self.single_cursor();
                let unit = match clicks {
                    0 | 1 => Unit::Character,
                    2 => Unit::Word,
                    _ => Unit::Line,
                };
                if unit == Unit::Character && modifiers.shift {
                    // Shift and a click extend the selection from its anchor.
                    let anchor = self.anchor.unwrap_or(self.cursor);
                    self.anchor = Some(anchor);
                    self.drag = Some(Drag {
                        unit,
                        start: anchor,
                        end: anchor,
                    });
                    self.put_cursor(index);
                } else {
                    let range = self.unit_range(index, unit);
                    self.anchor = Some(range.start);
                    self.drag = Some(Drag {
                        unit,
                        start: range.start,
                        end: range.end,
                    });
                    self.put_cursor(range.end);
                }
                true
            }
            MouseAction::Drag => self.drag_to((x, y), Instant::now(), viewport),
            MouseAction::Release => {
                self.end_drag();
                false
            }
        }
    }

    /// Ends the drag in hand: the button of the mouse is up.
    pub(crate) const fn end_drag(&mut self) {
        self.drag = None;
        self.gesture = None;
        self.beyond = None;
    }

    /// Extends the selection of the drag in hand to the point `(x, y)`;
    /// returns whether anything changed.
    pub(super) fn select_to(&mut self, (x, y): (f32, f32), viewport: &Viewport) -> bool {
        if self.gesture.is_some() {
            return self.drag_rectangle(x, y, viewport);
        }
        let Some(drag) = self.drag else {
            return false;
        };
        let index = self.position_at(x, y, viewport);
        let range = self.unit_range(index, drag.unit);
        let (anchor, cursor) = if range.start < drag.start {
            (drag.end, range.start)
        } else {
            (drag.start, range.end.max(drag.end))
        };
        let scroll = self.scroll;
        let changed = self.anchor != Some(anchor) || self.cursor != cursor;
        self.anchor = Some(anchor);
        self.put_cursor(cursor);
        self.drop_met_cursors();
        self.follow_drag(x, y, viewport);
        changed || self.scroll != scroll
    }
}
