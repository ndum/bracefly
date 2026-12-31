//! The keys in a text: what moves the cursor, and what types, deletes and indents. Each works
//! for one cursor; several take turns ([`super::cursors`]).

use crate::frame::Viewport;
use crate::history::EditKind;
use crate::ui::{Key, Modifiers};

use super::TextView;
impl TextView {
    /// Moves the cursor up or down by a row, with a Page key by a page of them,
    /// in the cell that it keeps; returns whether there was a row to go to.
    fn move_by_rows(&mut self, key: Key, viewport: &Viewport) -> bool {
        let rows = self.rows(viewport);
        let row = rows.at(self.cursor);
        let goal = self
            .goal_column
            .unwrap_or_else(|| rows.cell_of(&row, self.cursor));
        let target = match key {
            Key::Up => rows.up(&row, 1),
            Key::Down => rows.down(&row, 1),
            Key::PageUp => rows.up(&row, Self::page_step(viewport)),
            _ => rows.down(&row, Self::page_step(viewport)),
        };
        if target == row {
            return false;
        }
        self.cursor = rows.place_near(&target, goal);
        self.goal_column = Some(goal);
        self.reveal(viewport);
        true
    }

    /// Where Home goes on the cursor's line, as in the JetBrains IDEs: first
    /// to the first character that is not whitespace, from there to the start
    /// of the line.
    fn home(&self) -> usize {
        let line = self.text.byte_to_line(self.cursor);
        let start = self.text.line_to_byte(line);
        let first = start + self.blanks_of(line, self.content_end(line)).len();
        if self.cursor == first { start } else { first }
    }

    /// Handles a key; returns whether anything changed.
    pub(super) fn key(&mut self, key: Key, modifiers: Modifiers, viewport: &Viewport) -> bool {
        if key == Key::Escape {
            let had_several = self.cursor_count() > 1;
            let changed = self.escape();
            if had_several {
                self.reveal(viewport);
            }
            return changed;
        }
        if Self::moves(key) {
            // A move of the cursor ends the open step of undo.
            self.history.seal();
            self.auto_closers.clear();
        }
        let mut scrolled = false;
        if matches!(key, Key::PageUp | Key::PageDown) {
            // The window moves by a page once, and every cursor by as many
            // rows.
            let old = self.scroll;
            self.turn_page(key == Key::PageDown, viewport);
            scrolled = self.scroll != old;
        }
        // Shift and Tab unindents the lines of every cursor, and Tab indents
        // them when a selection reaches over more than one line.
        if key == Key::Tab && (modifiers.shift || self.touches_lines()) {
            return self.shift_lines(!modifiers.shift, viewport);
        }
        let changed = self.for_each_cursor(viewport, |view, _| {
            view.cursor_key(key, modifiers, viewport)
        });
        changed || scrolled
    }

    /// Types `text` at every cursor, in the place of what is selected; returns whether anything
    /// changed.
    pub(super) fn type_text(&mut self, text: &str, viewport: &Viewport) -> bool {
        let text: String = text
            .chars()
            .filter(|character| !character.is_control())
            .collect();
        if text.is_empty() {
            return false;
        }
        let mut characters = text.chars();
        let single = match (characters.next(), characters.next()) {
            (Some(character), None) => Some(character),
            _ => None,
        };
        self.for_each_cursor(viewport, |view, _| {
            if let Some(character) = single {
                if let Some(changed) = view.type_pair(character, viewport) {
                    return changed;
                }
                // A closing bracket at the start of a line goes back a level,
                // and a word that ends a block does once a blank or a sign
                // follows it.
                if view.type_closing_bracket(character, viewport) {
                    return true;
                }
                if character == ' ' || character.is_ascii_punctuation() {
                    view.outdent_word(Some(character), viewport);
                }
            }
            // Typed text replaces the selection.
            view.replace(
                view.selection_or_cursor(),
                &text,
                EditKind::Typing,
                viewport,
            );
            true
        })
    }

    /// Whether `key` moves the cursor.
    pub(super) const fn moves(key: Key) -> bool {
        matches!(
            key,
            Key::Left
                | Key::Right
                | Key::Up
                | Key::Down
                | Key::Home
                | Key::End
                | Key::LineStart
                | Key::LineEnd
                | Key::PageUp
                | Key::PageDown
        )
    }

    /// Handles a key for the cursor in the fields; returns whether anything
    /// changed.
    fn cursor_key(&mut self, key: Key, modifiers: Modifiers, viewport: &Viewport) -> bool {
        let selection = self.selection();
        if Self::moves(key) {
            if modifiers.shift {
                // Shift with a key that moves the cursor extends the selection.
                self.anchor.get_or_insert(self.cursor);
            } else {
                self.anchor = None;
                // Left and Right end a selection at its start or its end; by
                // words they go on from the cursor.
                if let Some(range) = &selection
                    && matches!(key, Key::Left | Key::Right)
                    && !modifiers.control
                {
                    let target = if key == Key::Left {
                        range.start
                    } else {
                        range.end
                    };
                    self.move_cursor(target, viewport);
                    return true;
                }
                // Up and Down go on from there, as in the IntelliJ Platform.
                match (&selection, key) {
                    (Some(range), Key::Up) => self.put_cursor(range.start),
                    (Some(range), Key::Down) => self.put_cursor(range.end),
                    _ => {}
                }
            }
        } else if let Some(range) = selection.clone()
            && matches!(key, Key::Backspace | Key::Delete)
        {
            // Backspace and Delete remove the selection; Enter and Tab
            // replace it below.
            let kind = if key == Key::Backspace {
                EditKind::DeleteBackward
            } else {
                EditKind::DeleteForward
            };
            self.replace(range, "", kind, viewport);
            return true;
        }
        let changed = self.edit_key(key, modifiers, viewport);
        changed || (selection.is_some() && self.selection() != selection)
    }

    /// Moves the cursor or edits for a key, the selection already handled;
    /// returns whether anything changed.
    fn edit_key(&mut self, key: Key, modifiers: Modifiers, viewport: &Viewport) -> bool {
        match key {
            // The arrows pass a whole grapheme cluster, a CRLF included, with
            // Control a word.
            Key::Left if self.cursor > 0 => {
                let target = if modifiers.control {
                    self.word_left(self.cursor, false)
                } else {
                    self.previous_cluster(self.cursor)
                };
                self.move_cursor(target, viewport);
            }
            Key::Right if self.cursor < self.text.len_bytes() => {
                let target = if modifiers.control {
                    self.word_right(self.cursor, false)
                } else {
                    self.next_cluster(self.cursor)
                };
                self.move_cursor(target, viewport);
            }
            Key::Up | Key::Down | Key::PageUp | Key::PageDown => {
                return self.move_by_rows(key, viewport);
            }
            Key::Home if modifiers.control => self.move_cursor(0, viewport),
            Key::End if modifiers.control => self.move_cursor(self.text.len_bytes(), viewport),
            // Home and End go to the ends of the row, and from there to those
            // of the line.
            Key::Home => {
                let row = self.rows(viewport).at(self.cursor);
                let target = if row.starts_line() || self.cursor == row.bytes.start {
                    self.home()
                } else {
                    row.bytes.start
                };
                self.move_cursor(target, viewport);
            }
            Key::End => {
                let rows = self.rows(viewport);
                let row = rows.at(self.cursor);
                let end = rows.end_of(&row);
                let target = if self.cursor == end {
                    self.content_end(row.line)
                } else {
                    end
                };
                self.move_cursor(target, viewport);
            }
            Key::LineStart => self.move_cursor(self.home(), viewport),
            Key::LineEnd => {
                let line = self.text.byte_to_line(self.cursor);
                self.move_cursor(self.content_end(line), viewport);
            }
            // Backspace and Delete remove a whole cluster, a CRLF included, and
            // with Control a word, each a step of undo.
            Key::Backspace if self.cursor > 0 => {
                // In an empty pair the editor inserted, both brackets go.
                if !self.delete_pair(viewport) {
                    let (start, kind) = if modifiers.control {
                        (self.word_left(self.cursor, true), EditKind::Other)
                    } else {
                        let start = self.previous_cluster(self.cursor);
                        (start, EditKind::DeleteBackward)
                    };
                    self.replace(start..self.cursor, "", kind, viewport);
                }
            }
            Key::Delete if self.cursor < self.text.len_bytes() => {
                let (end, kind) = if modifiers.control {
                    (self.word_right(self.cursor, true), EditKind::Other)
                } else {
                    (self.next_cluster(self.cursor), EditKind::DeleteForward)
                };
                self.replace(self.cursor..end, "", kind, viewport);
            }
            // The new line keeps the indentation, or goes one level deeper
            // after what opens a block.
            Key::Enter => {
                self.enter(viewport);
            }
            // Tab with a selection inside one line replaces it.
            Key::Tab => {
                let range = self.selection_or_cursor();
                let step = self.indentation().step(self.column_of(range.start));
                self.replace(range, &step, EditKind::Other, viewport);
            }
            _ => return false,
        }
        true
    }
}
