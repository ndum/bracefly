//! What counts as a word for the keys and for a double click: a run of letters,
//! digits and underscores, or a run of other characters that are no spaces. A
//! grapheme cluster belongs to the class of its first character, so that a word
//! never ends inside one.
//!
//! The text of a view and the text fields share these rules. Where only
//! spaces are left on the line, a move goes on over the line ending, as in
//! the IntelliJ Platform; deleting stops at the edge of the line there, so
//! that a line ending always goes alone.

use std::ops::Range;

use crate::unicode::Segmenter;

/// The kinds of characters that words tell apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CharClass {
    /// Letters, digits and the underscore.
    Word,
    /// Tabs and the spaces of Unicode, the no-break ones included.
    Space,
    /// Everything else.
    Other,
}

impl CharClass {
    pub(crate) fn of(character: char) -> Self {
        if character.is_alphanumeric() || character == '_' {
            Self::Word
        } else if character.is_whitespace() {
            Self::Space
        } else {
            Self::Other
        }
    }
}

/// The words of `text`, its blanks and each of its other signs, one after the
/// other, for comparing two texts.
pub(crate) fn parts(text: &str) -> Vec<(Range<usize>, CharClass)> {
    let mut parts: Vec<(Range<usize>, CharClass)> = Vec::new();
    for (at, sign) in text.char_indices() {
        let class = CharClass::of(sign);
        let end = at + sign.len_utf8();
        match parts.last_mut() {
            Some((part, last)) if *last == class && class != CharClass::Other => part.end = end,
            _ => parts.push((at..end, class)),
        }
    }
    parts
}

/// The runs of clusters of one class in a text that begins at a cluster
/// boundary, one after the other. Their places count what `size` gives each
/// character, such as its bytes.
#[derive(Clone, Debug)]
pub(crate) struct Runs<T, S> {
    text: T,
    size: S,
    segmenter: Segmenter,
    /// Where the next character starts.
    at: usize,
    /// The run read so far, with its start.
    open: Option<(CharClass, usize)>,
}

impl<T: Iterator<Item = char>, S: Fn(char) -> usize> Runs<T, S> {
    pub(crate) fn new(text: T, size: S) -> Self {
        Self {
            text,
            size,
            segmenter: Segmenter::new(),
            at: 0,
            open: None,
        }
    }
}

impl<T: Iterator<Item = char>, S: Fn(char) -> usize> Iterator for Runs<T, S> {
    type Item = (CharClass, Range<usize>);

    fn next(&mut self) -> Option<Self::Item> {
        for character in self.text.by_ref() {
            let at = self.at;
            self.at += (self.size)(character);
            if !self.segmenter.next(character) {
                continue;
            }
            let class = CharClass::of(character);
            match self.open {
                Some((open, _)) if open == class => {}
                Some((open, start)) => {
                    self.open = Some((class, at));
                    return Some((open, start..at));
                }
                None => self.open = Some((class, at)),
            }
        }
        let (class, start) = self.open.take()?;
        Some((class, start..self.at))
    }
}

/// The runs of `text`, counted in characters.
pub(crate) fn runs(text: &[char]) -> impl Iterator<Item = (CharClass, Range<usize>)> {
    Runs::new(text.iter().copied(), |_| 1)
}

/// Where a move by a word to the left goes from `caret` in `text`, whose
/// lines are separated by line feeds; `deletes` when it deletes as far.
pub(crate) fn left(text: &[char], caret: usize, deletes: bool) -> usize {
    let before = &text[..caret];
    let start = before
        .iter()
        .rposition(|&character| character == '\n')
        .map_or(0, |at| at + 1);
    let word = runs(&before[start..])
        .filter(|(class, _)| *class != CharClass::Space)
        .last();
    match word {
        Some((_, word)) => start + word.start,
        None if deletes && caret > start => start,
        None => start.saturating_sub(1),
    }
}

/// Where a move by a word to the right goes from `caret`, as [`left`].
pub(crate) fn right(text: &[char], caret: usize, deletes: bool) -> usize {
    let after = &text[caret..];
    let length = after
        .iter()
        .position(|&character| character == '\n')
        .unwrap_or(after.len());
    let word = runs(&after[..length]).find(|(class, _)| *class != CharClass::Space);
    match word {
        Some((_, word)) => caret + word.end,
        None if deletes && length > 0 => caret + length,
        None => (caret + length + 1).min(text.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::{CharClass, Runs, left, right};

    fn runs(text: &str) -> Vec<(CharClass, &str)> {
        Runs::new(text.chars(), char::len_utf8)
            .map(|(class, run)| (class, &text[run]))
            .collect()
    }

    #[test]
    fn a_text_falls_into_runs_of_one_class() {
        use CharClass::{Other, Space, Word};
        assert_eq!(
            runs("let größe_2 =\t(a+1);"),
            [
                (Word, "let"),
                (Space, " "),
                (Word, "größe_2"),
                (Space, " "),
                (Other, "="),
                (Space, "\t"),
                (Other, "("),
                (Word, "a"),
                (Other, "+"),
                (Word, "1"),
                (Other, ");"),
            ]
        );
        // The accent belongs to its letter, and an emoji of several
        // characters is one cluster of its first one's class.
        assert_eq!(
            runs("cafe\u{301}s\u{1F468}\u{200D}\u{1F469}x"),
            [
                (Word, "cafe\u{301}s"),
                (Other, "\u{1F468}\u{200D}\u{1F469}"),
                (Word, "x"),
            ]
        );
        // The spaces that do not break and those as wide as an ideograph.
        assert_eq!(
            runs("a\u{A0}b\u{3000}\u{2009}c"),
            [
                (Word, "a"),
                (Space, "\u{A0}"),
                (Word, "b"),
                (Space, "\u{3000}\u{2009}"),
                (Word, "c"),
            ]
        );
        assert_eq!(runs(""), []);
    }

    /// The places where moves from one end of `text` to the other stop.
    fn stops(text: &str, step: impl Fn(&[char], usize) -> usize, mut at: usize) -> Vec<usize> {
        let text: Vec<char> = text.chars().collect();
        let mut stops = Vec::new();
        loop {
            let next = step(&text, at);
            if next == at {
                return stops;
            }
            stops.push(next);
            at = next;
        }
    }

    #[test]
    fn moves_go_from_word_to_word_and_over_the_line_ending() {
        let text = "  one, two  \n\n  three";
        let to_the_right = stops(text, |text, at| right(text, at, false), 0);
        // The ends of the words, and past the spaces at the end of the first
        // line the starts of the next ones.
        assert_eq!(to_the_right, [5, 6, 10, 13, 14, 21]);
        let to_the_left = stops(text, |text, at| left(text, at, false), 21);
        // The starts of the words, and past the indentation the end of the
        // line before.
        assert_eq!(to_the_left, [16, 13, 12, 7, 5, 2, 0]);
    }

    #[test]
    fn deleting_stops_at_both_ends_of_a_line() {
        let text = "  one, two  \n\n  three";
        let to_the_right = stops(text, |text, at| right(text, at, true), 0);
        assert_eq!(to_the_right, [5, 6, 10, 12, 13, 14, 21]);
        let to_the_left = stops(text, |text, at| left(text, at, true), 21);
        assert_eq!(to_the_left, [16, 14, 13, 12, 7, 5, 2, 0]);
    }
}
