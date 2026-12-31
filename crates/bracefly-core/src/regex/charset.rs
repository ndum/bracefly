//! Sets of characters for the classes of regular expressions, and the
//! Unicode properties they need.
//!
//! The properties come from Rust's own `char` methods: `\d` is `is_numeric`,
//! `\s` is `is_whitespace`, and `\w` is `is_alphanumeric` or `_`, the editor's
//! word characters. Case-insensitive matching joins the characters that Rust's
//! single-character upper and lower case mappings connect, so `k` also finds
//! `K` and the Kelvin sign, and `σ` finds `Σ` and `ς`. No table of the Unicode
//! Character Database is needed.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// A set of characters as sorted ranges that neither overlap nor touch.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct CharSet {
    ranges: Vec<(char, char)>,
}

impl CharSet {
    /// The empty set.
    pub(super) fn new() -> Self {
        Self::default()
    }

    /// The set of one character.
    pub(super) fn from_char(character: char) -> Self {
        Self {
            ranges: vec![(character, character)],
        }
    }

    /// The set of the characters in `ranges`, which may overlap.
    pub(super) fn from_ranges(ranges: impl IntoIterator<Item = (char, char)>) -> Self {
        let mut set = Self {
            ranges: ranges.into_iter().collect(),
        };
        set.canonicalize();
        set
    }

    /// Every character.
    pub(super) fn all() -> Self {
        Self::from_char('\0').negated()
    }

    /// The ranges, sorted, without overlaps or neighbours.
    pub(super) fn ranges(&self) -> &[(char, char)] {
        &self.ranges
    }

    /// The character, when the set holds exactly one.
    pub(super) fn single(&self) -> Option<char> {
        match self.ranges.as_slice() {
            [(start, end)] if start == end => Some(*start),
            _ => None,
        }
    }

    /// Whether the set holds `character`.
    pub(super) fn contains(&self, character: char) -> bool {
        let index = self.ranges.partition_point(|&(_, end)| end < character);
        self.ranges
            .get(index)
            .is_some_and(|&(start, _)| start <= character)
    }

    /// Adds the characters from `start` to `end`.
    pub(super) fn push(&mut self, start: char, end: char) {
        self.ranges.push((start, end));
        self.canonicalize();
    }

    /// Adds every character of `other`.
    pub(super) fn union(&mut self, other: &Self) {
        self.ranges.extend_from_slice(&other.ranges);
        self.canonicalize();
    }

    /// Keeps the characters that `other` holds too.
    pub(super) fn intersect(&mut self, other: &Self) {
        let mut out = Vec::new();
        let (mut a, mut b) = (0, 0);
        while a < self.ranges.len() && b < other.ranges.len() {
            let (start_a, end_a) = self.ranges[a];
            let (start_b, end_b) = other.ranges[b];
            let start = start_a.max(start_b);
            let end = end_a.min(end_b);
            if start <= end {
                out.push((start, end));
            }
            if end_a < end_b {
                a += 1;
            } else {
                b += 1;
            }
        }
        self.ranges = out;
    }

    /// Removes the characters that `other` holds.
    pub(super) fn difference(&mut self, other: &Self) {
        self.intersect(&other.negated());
    }

    /// Keeps the characters that exactly one of the two sets holds.
    pub(super) fn symmetric_difference(&mut self, other: &Self) {
        let mut both = self.clone();
        both.intersect(other);
        self.union(other);
        self.difference(&both);
    }

    /// The characters this set does not hold.
    pub(super) fn negated(&self) -> Self {
        let mut out = Vec::new();
        let mut next = Some('\0');
        for &(start, end) in &self.ranges {
            if let Some(from) = next
                && from < start
                && let Some(to) = previous_char(start)
            {
                out.push((from, to));
            }
            next = next_char(end);
        }
        if let Some(from) = next {
            out.push((from, char::MAX));
        }
        Self { ranges: out }
    }

    /// Adds the other cases of every character, after Rust's upper and lower
    /// case mappings.
    pub(super) fn case_fold(&mut self) {
        let pairs = case_pairs();
        let mut added = Vec::new();
        for &(start, end) in &self.ranges {
            let first = pairs.partition_point(|&(character, _)| character < start);
            for &(character, other) in &pairs[first..] {
                if character > end {
                    break;
                }
                added.push((other, other));
            }
        }
        if !added.is_empty() {
            self.ranges.extend(added);
            self.canonicalize();
        }
    }

    /// Sorts the ranges and joins those that overlap or touch.
    fn canonicalize(&mut self) {
        self.ranges.sort_unstable();
        let mut out: Vec<(char, char)> = Vec::with_capacity(self.ranges.len());
        for &(start, end) in &self.ranges {
            if let Some(last) = out.last_mut()
                && next_char(last.1).is_none_or(|after| after >= start)
            {
                last.1 = last.1.max(end);
                continue;
            }
            out.push((start, end));
        }
        self.ranges = out;
    }
}

/// The character after `character`, skipping the surrogates.
pub(super) const fn next_char(character: char) -> Option<char> {
    match character {
        '\u{D7FF}' => Some('\u{E000}'),
        char::MAX => None,
        _ => char::from_u32(character as u32 + 1),
    }
}

/// The character before `character`, skipping the surrogates.
pub(super) const fn previous_char(character: char) -> Option<char> {
    match character {
        '\u{E000}' => Some('\u{D7FF}'),
        '\0' => None,
        _ => char::from_u32(character as u32 - 1),
    }
}

/// Whether `character` belongs to a word: a letter or digit after Rust's
/// Unicode properties, or `_`, as the editor's word movements count.
pub(super) fn is_word(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// The characters of `\d`: Rust's `is_numeric`.
pub(super) fn digits() -> &'static CharSet {
    &perl_classes().digits
}

/// The characters of `\s`: Rust's `is_whitespace`.
pub(super) fn spaces() -> &'static CharSet {
    &perl_classes().spaces
}

/// The characters of `\w`: [`is_word`].
pub(super) fn words() -> &'static CharSet {
    &perl_classes().words
}

/// The sets of `\d`, `\s` and `\w`.
struct PerlClasses {
    digits: CharSet,
    spaces: CharSet,
    words: CharSet,
}

/// The highest character that is numeric, white space or alphabetic after
/// Rust: planes 4 to 16 hold none. A test checks it against every
/// character, so that the sets below are found in a quarter of the time,
/// some 4 ms in a release build instead of 15.
pub(super) const LAST_WITH_PROPERTY: char = '\u{3FFFF}';

/// The sets of `\d`, `\s` and `\w`, found once by asking every character.
fn perl_classes() -> &'static PerlClasses {
    static CLASSES: OnceLock<PerlClasses> = OnceLock::new();
    CLASSES.get_or_init(|| {
        let mut digits = Ranges::default();
        let mut spaces = Ranges::default();
        let mut words = Ranges::default();
        for character in ('\0'..='\u{D7FF}').chain('\u{E000}'..=LAST_WITH_PROPERTY) {
            digits.add(character, character.is_numeric());
            spaces.add(character, character.is_whitespace());
            words.add(character, is_word(character));
        }
        PerlClasses {
            digits: digits.finish(),
            spaces: spaces.finish(),
            words: words.finish(),
        }
    })
}

/// Builds the ranges of a property from the characters in order.
#[derive(Default)]
struct Ranges {
    ranges: Vec<(char, char)>,
    open: Option<(char, char)>,
}

impl Ranges {
    fn add(&mut self, character: char, member: bool) {
        match (&mut self.open, member) {
            (Some((_, end)), true) if next_char(*end) == Some(character) => *end = character,
            (_, true) => {
                if let Some(range) = self.open.take() {
                    self.ranges.push(range);
                }
                self.open = Some((character, character));
            }
            (_, false) => {
                if let Some(range) = self.open.take() {
                    self.ranges.push(range);
                }
            }
        }
    }

    fn finish(mut self) -> CharSet {
        if let Some(range) = self.open.take() {
            self.ranges.push(range);
        }
        CharSet::from_ranges(self.ranges)
    }
}

/// The highest character that Rust maps to another case. A test checks it
/// against every character, so that the table below can stop there.
pub(super) const LAST_CASED: char = '\u{1FFFF}';

/// Pairs of different characters that are the same letter in another case,
/// in both orders, sorted: the characters that Rust's single-character
/// upper and lower case mappings connect, directly or through a third one.
pub(super) fn case_pairs() -> &'static [(char, char)] {
    static PAIRS: OnceLock<Vec<(char, char)>> = OnceLock::new();
    PAIRS.get_or_init(|| {
        let mut neighbours: HashMap<char, Vec<char>> = HashMap::new();
        for character in ('\0'..='\u{D7FF}').chain('\u{E000}'..=LAST_CASED) {
            for other in [
                single(character.to_lowercase()),
                single(character.to_uppercase()),
            ]
            .into_iter()
            .flatten()
            {
                if other != character {
                    neighbours.entry(character).or_default().push(other);
                    neighbours.entry(other).or_default().push(character);
                }
            }
        }
        let mut pairs = Vec::new();
        let mut done: HashSet<char> = HashSet::new();
        let mut keys: Vec<char> = neighbours.keys().copied().collect();
        keys.sort_unstable();
        for first in keys {
            if !done.insert(first) {
                continue;
            }
            let mut orbit = vec![first];
            let mut index = 0;
            while index < orbit.len() {
                for &other in &neighbours[&orbit[index]] {
                    if done.insert(other) {
                        orbit.push(other);
                    }
                }
                index += 1;
            }
            for &a in &orbit {
                for &b in &orbit {
                    if a != b {
                        pairs.push((a, b));
                    }
                }
            }
        }
        pairs.sort_unstable();
        pairs
    })
}

/// The one character an iterator gives, if it gives exactly one.
fn single(mut characters: impl Iterator<Item = char>) -> Option<char> {
    let first = characters.next()?;
    characters.next().is_none().then_some(first)
}
