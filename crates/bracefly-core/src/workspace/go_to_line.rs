//! Go to Line: the box at the top, filled with the line and the column of the
//! cursor. It takes a line, a line and a column with a colon or a comma between
//! them, or +N and −N for lines below and above the cursor's; without a line
//! before the colon the cursor's stays, and without a column it is the first.
//! The row below the field says where Enter goes, cut to what the text has, or
//! what the field takes.

use super::{Keys, Workspace};
use crate::frame::Viewport;
use crate::ui::{Command, Event, Language};

/// A line as it is typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    /// This one, counted from one.
    At(usize),
    /// This many lines below the cursor's.
    Down(usize),
    /// This many lines above the cursor's.
    Up(usize),
}

/// Where Enter goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Target {
    /// The byte of the text.
    pub(super) at: usize,
    /// Its line and its column.
    line: usize,
    column: usize,
}

/// The number that `digits` write; one that is too large is past the end of
/// every text.
fn number(digits: &str) -> Option<usize> {
    let digits = digits.trim();
    (!digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| digits.parse().unwrap_or(usize::MAX))
}

/// The line and the column that `typed` writes; `None` when it writes none.
fn read(typed: &str) -> Option<(Line, usize)> {
    let (line, column) = typed.split_once([':', ',']).unwrap_or((typed, ""));
    let column = match column.trim() {
        "" => None,
        digits => Some(number(digits)?),
    };
    let line = line.trim();
    let line = if line.is_empty() {
        // A column alone is one of the cursor's line.
        column?;
        Line::Down(0)
    } else if let Some(digits) = line.strip_prefix('+') {
        Line::Down(number(digits)?)
    } else if let Some(digits) = line.strip_prefix(['-', '\u{2212}']) {
        Line::Up(number(digits)?)
    } else {
        Line::At(number(line)?)
    };
    Some((line, column.unwrap_or(1)))
}

impl Workspace {
    /// The line and the column of the cursor, as the field starts with them;
    /// `None` without a text.
    pub(super) fn line_to_start_with(&self) -> Option<String> {
        self.active_text()?;
        let view = self.active_view()?;
        let (line, column) = view.line_and_column(view.cursor);
        Some(format!("{line}:{column}"))
    }

    /// Where `typed` leads in the active tab's text.
    pub(super) fn line_target(&self, typed: &str) -> Option<Target> {
        let view = self.active_view()?;
        let (line, column) = read(typed)?;
        let now = view.text.byte_to_line(view.cursor) + 1;
        let line = match line {
            Line::At(line) => line,
            Line::Down(lines) => now.saturating_add(lines),
            Line::Up(lines) => now.saturating_sub(lines),
        };
        let at = view.place_at(line, column);
        let (line, column) = view.line_and_column(at);
        Some(Target { at, line, column })
    }

    /// What the row below the field says in `language`: where `typed` leads,
    /// or what the field takes when it leads nowhere.
    pub(super) fn line_row(&self, typed: &str, language: Language) -> String {
        let lines = self.active_view().map_or(1, |view| view.text.len_lines());
        let (english, german) = match self.line_target(typed) {
            Some(Target { line, column, .. }) => (
                format!("Go to line {line} of {lines}, column {column}"),
                format!("Gehe zu Zeile {line} von {lines}, Spalte {column}"),
            ),
            None => (
                format!("Enter a line number from 1 to {lines}, line:column, +N or −N"),
                format!("Zeilennummer von 1 bis {lines} eingeben, Zeile:Spalte, +N oder −N"),
            ),
        };
        language.pick(&english, &german).into_owned()
    }

    /// Goes to byte `at` of the active text, which gets the keys. That is a jump
    /// by `command`, with whatever key or click it was chosen.
    pub(super) fn jump_to(&mut self, at: usize, command: Command, viewport: &Viewport) {
        self.keys = Keys::Text;
        self.stand_at(at, viewport);
        self.after_event(&Event::Command(command));
    }

    /// Puts the cursor at byte `at` of the active text, or at the end of one
    /// that is shorter by now. Whoever has the keys keeps them.
    pub(super) fn stand_at(&mut self, at: usize, viewport: &Viewport) {
        self.leave_search();
        let text_viewport = self.text_viewport_in(viewport);
        let tab = &self.tabs[self.tabs.active_index()];
        let mut doc = tab.doc_mut();
        let view = doc.view_of(tab.id);
        let at = view.text.floor_char_boundary(at);
        view.place_cursor(at, &text_viewport);
    }
}

#[cfg(test)]
mod tests {
    use super::{Line, read};

    #[test]
    fn a_line_and_a_column_are_read_as_they_are_typed() {
        for (typed, wanted) in [
            ("12", Some((Line::At(12), 1))),
            (" 12 ", Some((Line::At(12), 1))),
            ("12:5", Some((Line::At(12), 5))),
            ("12,5", Some((Line::At(12), 5))),
            (" 12 : 5 ", Some((Line::At(12), 5))),
            ("12:", Some((Line::At(12), 1))),
            (":5", Some((Line::Down(0), 5))),
            ("+3", Some((Line::Down(3), 1))),
            ("+ 3:4", Some((Line::Down(3), 4))),
            ("-3", Some((Line::Up(3), 1))),
            ("\u{2212}3:4", Some((Line::Up(3), 4))),
            ("0", Some((Line::At(0), 1))),
            ("007:08", Some((Line::At(7), 8))),
            ("99999999999999999999999", Some((Line::At(usize::MAX), 1))),
            ("", None),
            ("  ", None),
            (":", None),
            ("+", None),
            ("-:5", None),
            ("x", None),
            ("12x", None),
            ("12:x", None),
            ("1 2", None),
            ("1:2:3", None),
            ("--3", None),
            ("+-3", None),
            ("1.5", None),
        ] {
            assert_eq!(read(typed), wanted, "{typed:?}");
        }
    }
}
