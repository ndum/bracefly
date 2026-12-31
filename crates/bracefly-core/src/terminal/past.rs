//! The lines that have left the screen of a terminal upwards, for scrolling
//! back.

use std::collections::VecDeque;

use super::row::{Line, Row};

/// How many lines are kept until somebody says otherwise.
const MOST: usize = if cfg!(test) { 100 } else { 10_000 };

/// The lines, each with a number that it keeps for as long as it is there.
#[derive(Debug)]
pub(super) struct Past {
    lines: VecDeque<Line>,
    /// How many are gone, which is the number of the first one that is left.
    gone: u64,
    /// How many are kept.
    most: usize,
}

impl Default for Past {
    fn default() -> Self {
        Self {
            lines: VecDeque::new(),
            gone: 0,
            most: MOST,
        }
    }
}

impl Past {
    /// Keeps at most the last `most` lines from now on.
    pub(super) fn keep(&mut self, most: usize) {
        self.most = most;
        self.trim();
        self.lines.shrink_to_fit();
    }

    /// Has the first lines go when there are too many.
    fn trim(&mut self) {
        let over = self.lines.len().saturating_sub(self.most);
        self.lines.drain(..over);
        self.gone += over as u64;
    }

    /// The number of the first line.
    pub(super) const fn first(&self) -> u64 {
        self.gone
    }

    /// The number of the line that comes next, which is the first one on the
    /// screen.
    pub(super) const fn end(&self) -> u64 {
        self.gone + self.lines.len() as u64
    }

    /// Line `number`.
    pub(super) fn line(&self, number: u64) -> Option<&Line> {
        let index = number.checked_sub(self.gone)?;
        self.lines.get(usize::try_from(index).ok()?)
    }

    /// Adds `row` at the end; the first line goes when there are too many.
    pub(super) fn push(&mut self, row: &Row) {
        if self.lines.len() >= self.most {
            self.gone += 1;
            if self.lines.pop_front().is_none() {
                return;
            }
        }
        self.lines.push_back(Line::from(row));
    }

    /// Takes the last line back.
    pub(super) fn pop(&mut self) -> Option<Line> {
        self.lines.pop_back()
    }

    /// Forgets every line.
    pub(super) fn clear(&mut self) {
        self.gone = self.end();
        self.lines.clear();
    }

    /// Breaks the lines anew for a width of `columns`. They get other numbers
    /// then, all of which lie behind those that they and the `shown` lines of
    /// the screen had: an old number means no line any more.
    pub(super) fn reflow(&mut self, columns: usize, shown: usize) {
        let old = std::mem::take(&mut self.lines);
        self.gone += (old.len() + shown) as u64;
        let mut open: Option<Row> = None;
        for line in old {
            // Most lines fit as they are.
            if open.is_none() && !line.wraps && line.most_cells() <= columns {
                self.lines.push_back(line);
                continue;
            }
            let row = line.unpacked();
            let whole = match open.take() {
                Some(mut whole) => {
                    whole.append(&row);
                    whole
                }
                None => row,
            };
            if whole.wraps {
                open = Some(whole);
            } else {
                self.add(&whole, columns);
            }
        }
        // The last one goes on on the screen.
        if let Some(whole) = open {
            self.add(&whole, columns);
        }
        self.trim();
    }

    fn add(&mut self, whole: &Row, columns: usize) {
        let parts = whole.split(columns, &whole.breaks(columns));
        self.lines.extend(parts.iter().map(Line::from));
    }
}

#[cfg(test)]
mod tests {
    use super::{MOST, Past, Row};
    use crate::terminal::row::Style;

    /// Lines with `texts`; one that ends in a backslash goes on in the next
    /// one.
    fn past(texts: &[&str]) -> Past {
        let mut past = Past::default();
        for text in texts {
            let (text, wraps) = match text.strip_suffix('\\') {
                Some(text) => (text, true),
                None => (*text, false),
            };
            let mut row = Row::new(text.len().max(1), Style::default());
            row.write(0, text.as_bytes(), Style::default());
            row.wraps = wraps;
            past.push(&row);
        }
        past
    }

    fn shown(past: &Past) -> Vec<String> {
        let numbers = past.first()..past.end();
        let lines = numbers.map(|number| past.line(number).expect("a line"));
        let text = |line: &super::Line| {
            let row = line.unpacked();
            let mut text: String = (0..row.cells().len()).flat_map(|at| row.text(at)).collect();
            text.extend(line.wraps.then_some('\\'));
            text
        };
        lines.map(text).collect()
    }

    #[test]
    fn a_line_keeps_its_number_until_it_goes() {
        let mut past = past(&["a", "b", "c"]);
        assert_eq!((past.first(), past.end()), (0, 3));
        assert!(past.line(3).is_none());
        for _ in 0..MOST {
            past.push(&Row::new(3, Style::default()));
        }
        assert_eq!((past.first(), past.end()), (3, 3 + MOST as u64));
        assert!(past.line(2).is_none() && past.line(3).is_some());
        assert!(past.pop().is_some());
        assert_eq!(past.end(), 2 + MOST as u64);
        past.clear();
        assert_eq!((past.first(), past.end()), (102, 102));
        assert!(past.pop().is_none());
    }

    /// A number keeps its line while fewer are kept, and with none of them the
    /// numbers still go on.
    #[test]
    fn as_many_lines_are_kept_as_somebody_says() {
        let mut past = past(&["a", "b", "c", "d"]);
        past.keep(2);
        assert_eq!((past.first(), past.end()), (2, 4));
        assert_eq!(shown(&past), ["c", "d"]);
        past.push(&Row::new(1, Style::default()));
        assert_eq!((past.first(), past.end()), (3, 5));
        past.keep(MOST + 3);
        for _ in 0..2 * MOST {
            past.push(&Row::new(1, Style::default()));
        }
        assert_eq!(past.end() - past.first(), MOST as u64 + 3);
        let end = past.end();
        past.keep(0);
        assert_eq!((past.first(), past.end()), (end, end));
        past.push(&Row::new(1, Style::default()));
        assert_eq!((past.first(), past.end()), (end + 1, end + 1));
        assert!(past.pop().is_none());
    }

    #[test]
    fn a_new_width_breaks_the_long_lines_anew() {
        let texts = ["abcde\\", "fghij\\", "k", "short", "", "12345\\", "678"];
        let mut past = past(&texts);
        past.reflow(7, 0);
        let shown_then = ["abcdefg\\", "hijk", "short", "", "1234567\\", "8"];
        assert_eq!(shown(&past), shown_then);
        // No number means another line than before, not even one of the screen.
        assert_eq!(past.first(), 7);
        past.reflow(3, 4);
        assert_eq!(past.first(), 7 + 6 + 4);
        assert_eq!(shown(&past)[4..6], ["sho\\", "rt"]);
        past.reflow(5, 0);
        assert_eq!(shown(&past), texts);
        // One whose rest is still on the screen stays open.
        let mut open = super::tests::past(&["abcde\\", "fg\\"]);
        open.reflow(4, 0);
        assert_eq!(shown(&open), ["abcd\\", "efg\\"]);
    }

    #[test]
    fn a_smaller_width_leaves_no_more_lines_than_there_may_be() {
        let mut past = past(&["0123456789"; MOST]);
        past.reflow(4, 0);
        assert_eq!(past.end() - past.first(), MOST as u64);
        assert_eq!(shown(&past)[MOST - 1], "89");
    }
}
