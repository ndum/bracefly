//! Taking the text that a tool for formatting made of this one. Only the lines
//! from the first to the last difference are replaced, as one step of undo.
//! Such a tool changes the blanks above all, so everything that keeps a place
//! in the text goes along with its word: the cursors, the top of the window,
//! the breakpoints and what the search marks.
//!
//! What takes its time with a large text is done before, in [`Reformed`], which
//! a thread makes; the view then takes it at once.

use std::convert::Infallible;
use std::ops::Range;

use super::TextView;
use super::changes::{LARGEST, common_end, common_start, kept_lines};
use super::reload::Exchange;
use crate::comparing::{Difference, difference};
use crate::diff;
use crate::history::Piece;
use crate::rope::Rope;
use crate::words::{CharClass, parts};

/// A text that was formatted, held against the one that it was made of.
#[derive(Debug)]
pub(crate) struct Reformed(Exchange);

impl Reformed {
    /// What `new` has otherwise than `old`; `None` when it is the same.
    pub(crate) fn of(old: &Rope, new: &str) -> Option<Self> {
        let new = Rope::from(new);
        let go_on = |_| Ok::<_, Infallible>(());
        let Ok(difference) = difference(old, &mut &new, go_on);
        let Difference { gone, came } = difference?;
        let inserted = new.slice_to_string(came);
        // It goes before the text of the view is made anew.
        drop(new);
        let keep = |removed: &str, inserted: &str| {
            let bytes = removed.len() + inserted.len();
            if bytes <= LARGEST {
                kept_words(removed, inserted)
            } else {
                kept_lines(removed, inserted, bytes)
            }
        };
        Some(Self(Exchange::new(old, gone, inserted, keep)))
    }
}

/// The words of `text` and each of its other signs, without the blanks.
fn words(text: &str) -> Vec<Range<usize>> {
    let parts = parts(text).into_iter();
    let words = parts.filter(|(_, class)| *class != CharClass::Space);
    words.map(|(part, _)| part).collect()
}

/// What stands in two texts, piece by piece.
struct Kept<'a> {
    removed: &'a str,
    inserted: &'a str,
    pieces: Vec<Piece>,
    /// Where the last word ended in each of them that stands in both.
    end: (usize, usize),
}

impl Kept<'_> {
    fn keep(&mut self, old: usize, new: usize, length: usize) {
        Piece { old, new, length }.join(&mut self.pieces);
    }

    /// Keeps what is alike between the last word and the places `old` and
    /// `new`, behind that word and before these.
    fn keep_up_to(&mut self, old: usize, new: usize) {
        let gone = &self.removed[self.end.0..old];
        let came = &self.inserted[self.end.1..new];
        let front = common_start(gone, came);
        let back = common_end(gone, came, gone.len().min(came.len()) - front);
        if front > 0 {
            self.keep(self.end.0, self.end.1, front);
        }
        if back > 0 {
            self.keep(old - back, new - back, back);
        }
    }
}

/// What `inserted` kept of `removed`: the words and signs that stand in both,
/// with as much as is alike of what lies between them.
fn kept_words(removed: &str, inserted: &str) -> Box<[Piece]> {
    let (old, new) = (words(removed), words(inserted));
    let common = {
        let old: Vec<&str> = old.iter().map(|word| &removed[word.clone()]).collect();
        let new: Vec<&str> = new.iter().map(|word| &inserted[word.clone()]).collect();
        diff::common(&old, &new)
    };
    let mut kept = Kept {
        removed,
        inserted,
        pieces: Vec::new(),
        end: (0, 0),
    };
    for piece in common {
        let words = old[piece.old..].iter().zip(&new[piece.new..]);
        for (one, other) in words.take(piece.length) {
            kept.keep_up_to(one.start, other.start);
            kept.keep(one.start, other.start, one.len());
            kept.end = (one.end, other.end);
        }
    }
    kept.keep_up_to(removed.len(), inserted.len());
    if removed.ends_with('\n') {
        // The line behind them is still behind them.
        kept.keep(removed.len(), inserted.len(), 0);
    }
    kept.pieces.into()
}

impl TextView {
    /// Takes `reformed`, which was made of the text as it is; see the module's
    /// description. The present indentation is that of the new text.
    pub(crate) fn reform(&mut self, reformed: Reformed) {
        let moment = self.moment();
        self.exchange(reformed.0, false);
        self.detect_indentation();
        self.note_turn(moment);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::Reformed;
    use crate::editorconfig::Properties;
    use crate::file::TextFile;
    use crate::indentation::Level;
    use crate::rope::Rope;
    use crate::testing::{Random, viewport};
    use crate::view::TextView;

    /// The view of `text` without its bars, with a cursor at each of them.
    fn with_cursors(text: &str) -> TextView {
        let mut places = Vec::new();
        let mut plain = String::new();
        for sign in text.chars() {
            if sign == '|' {
                places.push(plain.len());
            } else {
                plain.push(sign);
            }
        }
        let mut view = TextView::new(Rope::from(plain.as_str()));
        view.cursor = places[0];
        for place in &places[1..] {
            view.add_cursor(*place, None);
        }
        view
    }

    /// The text of `view` with a bar at each cursor.
    fn shown(view: &TextView) -> String {
        let mut text = view.text.to_string();
        let mut places: Vec<usize> = view.carets().iter().map(|caret| caret.cursor).collect();
        places.sort_unstable();
        for place in places.into_iter().rev() {
            text.insert(place, '|');
        }
        text
    }

    /// Asserts that a cursor at each bar in `old` goes to the bars in `new`, and
    /// that undoing and redoing bring both back.
    fn goes(old: &str, new: &str) {
        let mut view = with_cursors(old);
        let reformed = Reformed::of(&view.text, &new.replace('|', ""));
        view.reform(reformed.expect("another text"));
        assert_eq!(shown(&view), new);
        assert!(view.modified);
        assert!(view.undo_redo(true, &viewport(160)));
        assert_eq!(shown(&view), old);
        assert!(!view.modified && !view.can_undo());
        assert!(view.undo_redo(false, &viewport(160)));
        assert_eq!(shown(&view), new);
    }

    #[test]
    fn a_cursor_stays_at_its_word_in_a_formatted_text() {
        for (old, new) in [
            // Blanks come and go around it.
            ("fn main(){let x=1|;}", "fn main() {\n    let x = 1|;\n}\n"),
            ("a\n        fo|o\nb\n", "a\n    fo|o\nb\n"),
            ("a\n  |foo\nb\n", "a\n    |foo\nb\n"),
            // Lines are joined and split.
            ("f(\n    a,\n    |b,\n)\n", "f(a, |b)\n"),
            ("f(aaa, |bbb)\n", "f(\n    aaa,\n    |bbb,\n)\n"),
            // One on an empty line stays there, as long as there is one.
            ("a\n|\n    b\n", "a\n|\n  b\n"),
            ("a\n\n|\nb\n", "a\n\n|b\n"),
            // Also between lines that changed, with what is alike at the start
            // of the blanks or at their end.
            ("a=1\n|\nb=2\n", "a = 1\n|\nb = 2\n"),
            ("a=1  \n|\nb=2\n", "a = 1\n|\nb = 2\n"),
            // One behind the lines that changed goes with its own.
            ("a=1\n|b\n", "a = 1\n\n|b\n"),
            // At the end of a line whose blanks go.
            ("a  |\nb\n", "a|\nb\n"),
            // Right between two words that part it stays behind the first one.
            ("a{b:c|}\n", "a {\n    b: c|;\n}\n"),
            ("f()|;\n", "f()|\n;\n"),
            // Other quotation marks.
            ("x = 'ab|c'\n", "x = \"ab|c\"\n"),
            // Several cursors, and the line behind the last one.
            ("a=1|\nb=2|\n|", "a = 1|\nb = 2|\n|"),
            // Line endings of two signs, and signs of several bytes.
            ("ä=1\r\nö=|2\r\n", "ä = 1\r\nö =| 2\r\n"),
        ] {
            goes(old, new);
        }
    }

    #[test]
    fn a_selection_keeps_its_words() {
        for (from, to) in [(2, 5), (5, 2)] {
            let mut view = TextView::new(Rope::from("a{b:c}\n"));
            (view.cursor, view.anchor) = (from, Some(to));
            let reformed = Reformed::of(&view.text, "a {\n    b: c;\n}\n");
            view.reform(reformed.expect("another text"));
            let selected = view.selected().expect("a selection");
            assert_eq!(view.text.slice_to_string(selected), "b: c");
            assert_eq!(view.cursor < view.anchor.expect("an anchor"), from < to);
        }
    }

    #[test]
    fn the_same_text_is_no_step() {
        assert!(Reformed::of(&Rope::from("a\n"), "a\n").is_none());
        assert!(Reformed::of(&Rope::from(""), "").is_none());
    }

    #[test]
    fn the_indentation_is_that_of_the_formatted_text_until_the_step_goes() {
        let level = |view: &TextView| view.indentation().level();
        let mut view = TextView::new(Rope::from("a {\n    b {\n        c\n    }\n}\n"));
        view.detect_indentation();
        assert_eq!(level(&view), Level::Spaces(4));
        let new = "a {\n\tb {\n\t\tc\n\t}\n}\n";
        view.reform(Reformed::of(&view.text, new).expect("another text"));
        assert!(matches!(level(&view), Level::Tab(_)));
        view.undo_redo(true, &viewport(160));
        assert_eq!(level(&view), Level::Spaces(4));
        view.undo_redo(false, &viewport(160));
        assert!(matches!(level(&view), Level::Tab(_)));
    }

    #[test]
    fn a_save_still_knows_which_lines_changed_since_the_file() {
        // A tool can leave blanks at the end of a line that it changed.
        let file = TextFile::decode(b"a=1\nb=2  \n").expect("text");
        let properties = Properties::of_pairs("trim_trailing_whitespace = true\n");
        let mut view = TextView::of_file(file, PathBuf::from("/a.js"), properties);
        let reformed = Reformed::of(&view.text, "a = 1  \nb=2  \n");
        view.reform(reformed.expect("another text"));
        view.cursor = view.text.len_bytes();
        view.tidy(Vec::new());
        assert_eq!(view.text.to_string(), "a = 1\nb=2  \n");
    }

    #[test]
    fn random_blanks_leave_every_cursor_at_its_word() {
        let mut random = Random(0x0F0F_1234_5678_9ABC);
        for _ in 0..400 {
            let blanks = [" ", "  ", "\n", "\n    ", "\r\n", "\t"];
            let count = 1 + random.below(40);
            let words: Vec<&str> = (0..count)
                .map(|_| random.pick(&["a", "b", "ab", "{", "}", ";", "ä", "xyz"]))
                .collect();
            let chosen = random.below(count);
            // The same words with other blanks, and a bar before one of them.
            let mut with_blanks = || {
                let mut text = String::new();
                for (index, word) in words.iter().enumerate() {
                    text.push_str(if index == chosen { "|" } else { "" });
                    text.push_str(word);
                    text.push_str(random.pick(&blanks));
                }
                text
            };
            let (old, new) = (with_blanks(), with_blanks());
            if old != new {
                goes(&old, &new);
            }
        }
    }
}
