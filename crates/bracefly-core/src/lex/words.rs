//! Lists of words in which a lexer looks up every name of a text. The
//! compiler makes them of a text with one blank between two words, which have
//! to be in the order of their bytes.

/// The [`Words`] of a text.
macro_rules! words {
    ($text:literal) => {{
        const LIST: [&str; $crate::lex::words::count($text)] = $crate::lex::words::split($text);
        $crate::lex::words::Words::new(&LIST)
    }};
}
pub(crate) use words;

/// The [`Words`] of a list, and a function that knows them. For the words that a
/// lexer asks for at every name of a text what the compiler makes of a pattern is
/// faster than the search in a list.
macro_rules! known_words {
    ($(#[$about:meta])* $list:ident, $knows:ident: $($word:literal)+) => {
        $(#[$about])*
        pub(crate) static $list: $crate::lex::words::Words =
            $crate::lex::words::Words::new(&[$($word),+]);

        /// Whether `word` is one of them.
        fn $knows(word: &str) -> bool {
            matches!(word, $($word)|+)
        }
    };
}
pub(super) use known_words;

/// The length that the words of a list are shorter than, in bytes.
pub(crate) const LONGEST: usize = 32;

/// A list of words, each shorter than [`LONGEST`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct Words {
    list: &'static [&'static str],
    /// The lengths of the words that begin with a letter, a bit for each
    /// length, at the last five bits of the letter, which are the same for a
    /// capital. Most names are no keywords, and most of those show it here.
    lengths: [u32; 32],
    /// Where the words with each small letter begin in the list, with the end of the
    /// last ones behind them.
    letters: [u16; LETTERS + 1],
}

/// The most words of a list.
const MOST: usize = u16::MAX as usize - 1;

/// How many small letters there are.
const LETTERS: usize = 26;

/// Whether `one` comes before `other` in the order of their bytes.
const fn comes_before(one: &[u8], other: &[u8]) -> bool {
    let mut at = 0;
    while at < one.len() && at < other.len() {
        if one[at] != other[at] {
            return one[at] < other[at];
        }
        at += 1;
    }
    one.len() < other.len()
}

impl Words {
    /// The words of `list`; the program does not compile with a list out of
    /// its order.
    pub(crate) const fn new(list: &'static [&'static str]) -> Self {
        let mut lengths = [0; 32];
        let mut letters = [0; LETTERS + 1];
        let mut index = 0;
        assert!(list.len() <= MOST, "as many words as a list can have");
        while index < list.len() {
            let word = list[index].as_bytes();
            assert!(
                !word.is_empty() && word.len() < LONGEST,
                "a word of 1 to 31 bytes"
            );
            assert!(
                index == 0 || comes_before(list[index - 1].as_bytes(), word),
                "words in the order of their bytes"
            );
            lengths[(word[0] & 31) as usize] |= 1 << word.len();
            // Every letter from the one behind this word on begins no sooner.
            let mut letter = 0;
            while letter <= LETTERS {
                if (word[0] as usize) < b'a' as usize + letter {
                    #[expect(
                        clippy::cast_possible_truncation,
                        reason = "no list has so many words"
                    )]
                    let next = index as u16 + 1;
                    letters[letter] = next;
                }
                letter += 1;
            }
            index += 1;
        }
        Self {
            list,
            lengths,
            letters,
        }
    }

    /// The words of `list` in any order, kept for as long as the editor runs;
    /// one that is empty or too long is left out, and so is what goes beyond [`MOST`].
    pub(crate) fn of(mut list: Vec<String>) -> Self {
        list.retain(|word| !word.is_empty() && word.len() < LONGEST);
        list.sort_unstable();
        list.dedup();
        list.truncate(MOST);
        let keep = |word: String| -> &'static str { Box::leak(word.into_boxed_str()) };
        let kept: Vec<&'static str> = list.into_iter().map(keep).collect();
        Self::new(Box::leak(kept.into_boxed_slice()))
    }

    /// The words themselves.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &'static str> + use<> {
        self.list.iter().copied()
    }

    /// Whether a word with the first letter and the length of `word` is in
    /// the list.
    fn may_have(&self, word: &str) -> bool {
        let first = word.as_bytes().first().map_or(0, |first| first & 31);
        word.len() < LONGEST && self.lengths[usize::from(first)] & (1 << word.len()) != 0
    }

    /// Whether `word` is in the list; with `any_case` without regard to case,
    /// for lists in small letters.
    pub(crate) fn has(&self, word: &str, any_case: bool) -> bool {
        if !self.may_have(word) {
            return false;
        }
        let first = word.as_bytes()[0];
        let small = if any_case {
            first.to_ascii_lowercase()
        } else {
            first
        };
        let known = if small.is_ascii_lowercase() {
            let letter = usize::from(small - b'a');
            usize::from(self.letters[letter])..usize::from(self.letters[letter + 1])
        } else {
            0..self.list.len()
        };
        self.list[known].iter().any(|known| {
            known.len() == word.len()
                && (*known == word || (any_case && known.eq_ignore_ascii_case(word)))
        })
    }
}

/// The words for the values that nearly every language of data has.
pub(crate) static OF_DATA: Words = words!("false null true");

/// How many words `text` has.
pub(crate) const fn count(text: &str) -> usize {
    let bytes = text.as_bytes();
    let (mut words, mut at) = (1, 0);
    while at < bytes.len() {
        if bytes[at] == b' ' {
            words += 1;
        }
        at += 1;
    }
    words
}

/// The words of `text`.
pub(crate) const fn split<const COUNT: usize>(text: &'static str) -> [&'static str; COUNT] {
    let mut words = [""; COUNT];
    let (mut rest, mut index) = (text, 0);
    while index < COUNT {
        let bytes = rest.as_bytes();
        let mut end = 0;
        while end < bytes.len() && bytes[end] != b' ' {
            end += 1;
        }
        let (word, after) = rest.split_at(end);
        words[index] = word;
        rest = if after.is_empty() {
            after
        } else {
            after.split_at(1).1
        };
        index += 1;
    }
    words
}

#[cfg(test)]
mod tests {
    use super::Words;
    use crate::lang::Lexer;

    static LIST: Words = words!("False __x__ and as assert while");

    #[test]
    fn a_word_is_found_and_what_looks_like_one_is_not() {
        for (word, any_case, is_there) in [
            ("False", false, true),
            ("and", false, true),
            ("__x__", false, true),
            ("while", false, true),
            ("While", false, false),
            ("WHILE", true, true),
            ("AS", true, true),
            // The same first letter and length as `and`, `as` and `assert`.
            ("ant", false, false),
            ("ax", true, false),
            ("asserx", false, false),
            ("", true, false),
            ("a", true, false),
            ("ä", false, false),
        ] {
            assert_eq!(LIST.has(word, any_case), is_there, "{word}");
        }
        assert!(!LIST.has(&"a".repeat(40), false));
        assert!(!Words::new(&[]).has("a", false));
        // A file of the user can hold more than any language has.
        let many = (0..70_000).map(|number| format!("a{number:05}"));
        let many = Words::of(many.collect());
        assert!(many.has("a00000", false) && many.has("A65533", true));
        assert!(!many.has("a65534", false));
    }

    /// Each word of a language is found, whatever its first letter, and no other one that
    /// only its last letter tells from it.
    #[test]
    fn every_word_of_every_language_is_found() {
        for language in crate::lang::BUILT_IN {
            let Lexer::Shared(grammar) = language.definition().lexer else {
                continue;
            };
            for list in [&grammar.keywords, &grammar.contextual, &grammar.types] {
                for word in list.iter() {
                    assert!(list.has(word, false), "{language:?} {word}");
                    let is_small = word.bytes().all(|byte| !byte.is_ascii_uppercase());
                    let capital = word.to_ascii_uppercase();
                    assert!(!is_small || list.has(&capital, true), "{language:?} {word}");
                    let other = format!("{}\u{7f}", &word[..word.len() - 1]);
                    assert!(!list.has(&other, true), "{language:?} {other:?}");
                }
            }
        }
    }
}
