//! The clipboard: Cut, Copy and Paste for one cursor and for several. Without a
//! selection Copy and Cut take the whole line, and Paste puts such a line above
//! the cursor's line. With several cursors each cursor's text is one line of
//! the clipboard, and Paste gives each cursor its own piece when there are as
//! many pieces or lines as cursors, otherwise the whole text at every cursor.
//! Pasted text takes the file's line ending.

use super::{Clip, TextView, to_line_feeds};
use crate::frame::Viewport;
use crate::history::EditKind;
use crate::ui::Platform;

impl TextView {
    /// Copies the selection, or without one the whole line of the cursor with
    /// its line ending, to the clipboard; with `cut` also removes it once it is
    /// there. Returns whether the text changed.
    pub(super) fn copy(
        &mut self,
        cut: bool,
        platform: &mut dyn Platform,
        viewport: &Viewport,
    ) -> bool {
        if !self.others.is_empty() {
            return self.copy_cursors(cut, platform, viewport);
        }
        let line = self.text.byte_to_line(self.cursor);
        let (mut range, whole_line) = match self.selection() {
            Some(range) => (range, false),
            None => (
                self.text.line_to_byte(line)..self.line_end_with_ending(line),
                true,
            ),
        };
        let mut text = to_line_feeds(&self.text.slice_to_string(range.clone()));
        if whole_line && !text.ends_with('\n') {
            text.push('\n');
        }
        if !platform.set_clipboard_text(&text) {
            return false;
        }
        self.clip.borrow_mut().copied = Some(Clip {
            text,
            whole_lines: whole_line,
            pieces: Vec::new(),
        });
        if !cut || range.is_empty() && !whole_line {
            return false;
        }
        // The last line, which has no line ending, takes the one before it,
        // so that no empty line stays behind.
        let is_open = range.end == self.text.len_bytes() && range.end == self.content_end(line);
        if whole_line && line > 0 && is_open {
            range.start = self.content_end(line - 1);
        }
        if range.is_empty() {
            return false;
        }
        self.replace(range, "", EditKind::Other, viewport);
        true
    }

    /// Inserts the clipboard's text, in the file's line ending, in place of the
    /// selection; a whole line copied without a selection goes above the
    /// cursor's line instead, and the cursor keeps its place. Returns whether
    /// the text changed.
    pub(super) fn paste(&mut self, platform: &mut dyn Platform, viewport: &Viewport) -> bool {
        let Some(text) = platform.clipboard_text().map(|text| to_line_feeds(&text)) else {
            return false;
        };
        if text.is_empty() {
            return false;
        }
        if !self.others.is_empty() {
            return self.paste_cursors(&text, viewport);
        }
        let clip = self.clip.borrow();
        let is_whole = |clip: &Clip| clip.whole_lines && clip.text == text;
        let whole_line = self.selection().is_none() && clip.copied.as_ref().is_some_and(is_whole);
        drop(clip);
        let text = text.replace('\n', self.ending());
        if whole_line {
            let start = self.text.line_to_byte(self.text.byte_to_line(self.cursor));
            let cursor = self.cursor + text.len();
            self.replace_to(start..start, &text, EditKind::Other, cursor, viewport);
        } else {
            self.replace(self.selection_or_cursor(), &text, EditKind::Other, viewport);
        }
        true
    }

    /// Copies the text of every cursor: its selection, or without one its line,
    /// one line of the clipboard each; when no cursor has a selection, the whole
    /// lines with their line endings, once per line. With `cut` also removes them
    /// once they are there. Returns whether the text changed.
    fn copy_cursors(
        &mut self,
        cut: bool,
        platform: &mut dyn Platform,
        viewport: &Viewport,
    ) -> bool {
        let cursors = self.all_cursors();
        let whole_lines = cursors.iter().all(|cursor| cursor.selection().is_none());
        let mut pieces = Vec::with_capacity(cursors.len());
        // Which cursors cut their whole line: the first on each line.
        let mut cuts_line = Vec::with_capacity(cursors.len());
        let mut last_line = None;
        for cursor in &cursors {
            if let Some(range) = cursor.selection() {
                pieces.push(to_line_feeds(&self.text.slice_to_string(range)));
                cuts_line.push(false);
                continue;
            }
            let line = self.text.byte_to_line(cursor.cursor);
            let first_on_line = last_line != Some(line);
            last_line = Some(line);
            cuts_line.push(first_on_line);
            if first_on_line {
                pieces.push(
                    self.text
                        .slice_to_string(self.text.line_to_byte(line)..self.content_end(line)),
                );
            }
        }
        let text = if whole_lines {
            pieces.iter().map(|piece| format!("{piece}\n")).collect()
        } else {
            pieces.join("\n")
        };
        if !platform.set_clipboard_text(&text) {
            return false;
        }
        self.clip.borrow_mut().copied = Some(Clip {
            text,
            whole_lines,
            pieces,
        });
        if !cut {
            return false;
        }
        if whole_lines {
            return self.delete_lines(viewport);
        }
        self.for_each_cursor(viewport, |view, index| {
            if let Some(range) = view.selection() {
                view.replace(range, "", EditKind::Other, viewport);
                return true;
            }
            if !cuts_line[index] {
                return false;
            }
            // The whole line goes, the last line of the text with the line
            // ending before it.
            let line = view.text.byte_to_line(view.cursor);
            let mut range = view.text.line_to_byte(line)..view.line_end_with_ending(line);
            if line > 0 && range.end == view.text.len_bytes() && range.end == view.content_end(line)
            {
                range.start = view.content_end(line - 1);
            }
            if range.is_empty() {
                return false;
            }
            view.replace(range, "", EditKind::Other, viewport);
            true
        })
    }

    /// Pastes `text`, with line feeds, at several cursors: each cursor gets its
    /// own piece when the clipboard holds as many pieces from the editor's last
    /// Copy, or else as many lines, as there are cursors; otherwise every
    /// cursor gets the whole text. Whole lines go above the line of a cursor
    /// without a selection. Returns whether the text changed.
    fn paste_cursors(&mut self, text: &str, viewport: &Viewport) -> bool {
        let count = self.others.len() + 1;
        let clip = self.clip.borrow();
        let own = clip.copied.as_ref().filter(|clip| clip.text == text);
        let whole_lines = own.is_some_and(|clip| clip.whole_lines);
        let copied = own.map(|clip| clip.pieces.clone());
        drop(clip);
        let lines = text.strip_suffix('\n').unwrap_or(text).split('\n');
        let lines = Some(lines.map(str::to_owned).collect());
        let pieces = [copied, lines].into_iter().flatten();
        let mut pieces = pieces.filter(|pieces: &Vec<String>| pieces.len() == count);
        let pieces = pieces.next();
        let ending = self.ending();
        self.for_each_cursor(viewport, |view, index| {
            let piece = match &pieces {
                Some(pieces) if whole_lines => format!("{}\n", pieces[index]),
                Some(pieces) => pieces[index].clone(),
                None => text.to_owned(),
            };
            let piece = piece.replace('\n', ending);
            if whole_lines && view.selection().is_none() {
                let start = view.text.line_to_byte(view.text.byte_to_line(view.cursor));
                let cursor = view.cursor + piece.len();
                view.replace_to(start..start, &piece, EditKind::Other, cursor, viewport);
            } else {
                view.replace(
                    view.selection_or_cursor(),
                    &piece,
                    EditKind::Other,
                    viewport,
                );
            }
            true
        })
    }
}
