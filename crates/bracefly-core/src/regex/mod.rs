//! Regular expressions in linear time: the engine for the search in a file and
//! in a folder.
//!
//! The syntax is that of the regex crate and RE2 without look-around,
//! backreferences and `\p{...}` classes ([`parse`] lists it). A pattern
//! compiles to a Thompson automaton over characters ([`program`]). A search
//! runs a lazy DFA forwards to find where the leftmost match ends and a second
//! one backwards to find where it starts ([`dfa`]); the Pike VM ([`pike`])
//! finds the groups of a match and takes over when the DFA gives up. All of
//! them find a match in time in proportion to the length of the text times the
//! size of the pattern at most, so no pattern makes a search for one hang. A
//! search for every match begins anew behind each, and can take time with the
//! square of the length where many have to be looked for up to the end: whoever
//! asks for that in a longer text does it beside the window. Where a match must
//! start with one of up to three bytes, a quick scan skips to those bytes
//! ([`prefilter`]). A [`Replacement`] writes the groups of a match into the
//! text that takes its place.
//!
//! Matches follow the priorities of the pattern, as in the regex crate:
//! the leftmost match, and of those the one the earlier alternatives and
//! the greedy or lazy repetitions prefer.
//!
//! A search reads a [`Haystack`]: one string or the chunks of a rope,
//! without a copy. Each thread of searches keeps a [`Cache`].

mod charset;
mod dfa;
mod haystack;
mod parse;
mod pike;
mod prefilter;
mod program;
mod replace;
mod sparse;

#[cfg(test)]
mod measure;
#[cfg(test)]
mod reference;
#[cfg(test)]
mod tests;

use std::fmt;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};

pub use haystack::Haystack;
pub use replace::{Replacement, ReplacementError, ReplacementErrorKind};

use dfa::Dfa;
use parse::{Look, Node};
use pike::NONE;
use prefilter::Prefilter;
use program::{Alphabet, Program};

use crate::ui::Language;

/// How a pattern is read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Search the pattern as written, not as a regular expression.
    pub literal: bool,
    /// Ignore upper and lower case: the search's option Match Case off. The
    /// flag `(?-i)` in a pattern turns it off again.
    pub ignore_case: bool,
    /// Find only whole words: a match neither starts nor ends between two word
    /// characters.
    pub whole_words: bool,
}

/// A compiled regular expression.
#[derive(Debug)]
pub struct Regex {
    /// Tells caches of different expressions apart.
    id: u64,
    forward: Program,
    reverse: Program,
    fast: Option<Fast>,
    prefilter: Option<Prefilter>,
    stays_in_line: bool,
    names: Vec<Option<String>>,
}

/// The lazy DFAs of an expression and their alphabet.
#[derive(Debug)]
struct Fast {
    alphabet: Alphabet,
    forward: Dfa,
    reverse: Dfa,
}

/// The memory of the searches of one expression, kept from one search to
/// the next; a search with the cache of another expression resets it.
#[derive(Debug)]
pub struct Cache {
    id: u64,
    forward: dfa::Cache,
    reverse: dfa::Cache,
    pike: pike::Cache,
    /// The lazy DFA gave up on the present text; the Pike VM searches.
    gave_up: bool,
    /// The length of the text that the last iterator went through.
    text: usize,
}

impl Cache {
    /// Notes that an iterator starts on a text of `length` bytes. The lazy
    /// DFAs count over all the texts how far they get with their states, so
    /// that many small texts are no reason to give up, and where they gave
    /// up on one, they are asked again for the next.
    const fn enter_text(&mut self, length: usize) {
        self.forward.leave_text(self.text);
        self.reverse.leave_text(self.text);
        self.text = length;
        self.gave_up = false;
    }
}

/// Where a search looks, and how. The text around it counts for the assertions.
#[derive(Clone, Copy)]
struct Span<'a, 'h> {
    haystack: &'a Haystack<'h>,
    start: usize,
    end: usize,
    /// Whether the match has to begin at `start`.
    anchored: bool,
    /// What finds the places where a match can begin, for a search that is not
    /// anchored.
    prefilter: Option<&'a Prefilter>,
}

/// The groups of a match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Captures {
    slots: Vec<usize>,
}

impl Captures {
    /// The groups of a match whose groups nobody asks for: only the whole
    /// match, `found`.
    #[must_use]
    pub fn whole(found: &Range<usize>) -> Self {
        Self {
            slots: vec![found.start, found.end],
        }
    }

    /// The range of group `group`, 0 for the whole match, when it took
    /// part in the match.
    #[must_use]
    pub fn get(&self, group: usize) -> Option<Range<usize>> {
        let start = *self.slots.get(2 * group)?;
        let end = *self.slots.get(2 * group + 1)?;
        (start != NONE && end != NONE).then_some(start..end)
    }

    /// How many groups there are, the whole match counted.
    #[cfg(test)]
    pub(crate) const fn count(&self) -> usize {
        self.slots.len() / 2
    }
}

impl Regex {
    /// Compiles `pattern` as a regular expression with the default
    /// options.
    ///
    /// # Errors
    ///
    /// When the pattern is not valid; the error says why and where.
    pub fn new(pattern: &str) -> Result<Self, Error> {
        Self::with_options(pattern, Options::default())
    }

    /// Compiles `pattern` with `options`.
    ///
    /// # Errors
    ///
    /// When the pattern is not valid; the error says why and where.
    pub fn with_options(pattern: &str, options: Options) -> Result<Self, Error> {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        let (node, names) = parse_with(pattern, options)?;
        let forward = program::compile(&node, names.len(), false)?;
        let reverse = program::compile(&node, 0, true)?;
        let prefilter = Prefilter::new(&node);
        let context_mask = forward.context_mask | reverse.context_mask;
        let fast = Alphabet::new(&forward, context_mask).map(|alphabet| Fast {
            forward: Dfa::new(&alphabet, context_mask, false, prefilter.is_some()),
            reverse: Dfa::new(&alphabet, context_mask, true, false),
            alphabet,
        });
        Ok(Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            forward,
            reverse,
            fast,
            prefilter,
            stays_in_line: node.stays_in_line(),
            names,
        })
    }

    /// A cache for searches with this expression.
    #[must_use]
    pub fn cache(&self) -> Cache {
        Cache {
            id: self.id,
            forward: dfa::Cache::new(self.forward.insts.len()),
            reverse: dfa::Cache::new(self.reverse.insts.len()),
            pike: pike::Cache::default(),
            gave_up: false,
            text: 0,
        }
    }

    /// Whether every match lies in one line of the text and none holds its
    /// line feed. The lines of a text can be searched apart from each other
    /// then, and together they give the matches of the whole text.
    #[must_use]
    pub const fn stays_in_line(&self) -> bool {
        self.stays_in_line
    }

    /// How many groups the expression has, the whole match counted.
    #[must_use]
    pub const fn group_count(&self) -> usize {
        self.names.len()
    }

    /// The number of the group named `name`.
    #[must_use]
    pub fn group_index(&self, name: &str) -> Option<usize> {
        self.names
            .iter()
            .position(|known| known.as_deref() == Some(name))
    }

    /// The first match at or after `start`.
    ///
    /// # Panics
    ///
    /// When `start` is not a character boundary of `haystack`.
    pub fn find_at(
        &self,
        cache: &mut Cache,
        haystack: &Haystack<'_>,
        start: usize,
    ) -> Option<Range<usize>> {
        self.find_in(cache, haystack, start..haystack.len())
    }

    /// The first match that lies in `range`. The text around the range
    /// counts for the assertions: `^` matches at the start of the range
    /// only when a line starts there.
    ///
    /// # Panics
    ///
    /// When the range does not lie in `haystack` on character boundaries.
    pub fn find_in(
        &self,
        cache: &mut Cache,
        haystack: &Haystack<'_>,
        range: Range<usize>,
    ) -> Option<Range<usize>> {
        let Range { start, end } = range;
        assert!(
            start <= end
                && end <= haystack.len()
                && haystack.is_char_boundary(start)
                && haystack.is_char_boundary(end),
            "range {start}..{end} does not lie on character boundaries of a text of {} bytes",
            haystack.len()
        );
        let prefilter = self.prefilter.as_ref();
        self.find_one(
            cache,
            Span {
                haystack,
                start,
                end,
                anchored: false,
                prefilter,
            },
        )
    }

    /// The match that starts right at the start of `range` and lies in it.
    /// Unlike [`Regex::find_in`] it reads no further than such a match can
    /// reach.
    ///
    /// # Panics
    ///
    /// When the range does not lie in `haystack` on character boundaries.
    pub fn match_at(
        &self,
        cache: &mut Cache,
        haystack: &Haystack<'_>,
        range: Range<usize>,
    ) -> Option<Range<usize>> {
        let Range { start, end } = range;
        self.find_one(
            cache,
            Span {
                haystack,
                start,
                end,
                anchored: true,
                prefilter: None,
            },
        )
    }

    /// The first match in `span`: by the DFA, or by the Pike VM once that gave
    /// up.
    fn find_one(&self, cache: &mut Cache, span: Span<'_, '_>) -> Option<Range<usize>> {
        self.prepare(cache);
        if let Some(fast) = &self.fast
            && !cache.gave_up
        {
            match self.find_fast(fast, cache, span) {
                Ok(found) => return found,
                Err(dfa::GaveUp) => cache.gave_up = true,
            }
        }
        let mut slots = [NONE; 2];
        let is_found = pike::search(&self.forward, &mut cache.pike, span, &mut slots);
        is_found.then(|| slots[0]..slots[1])
    }

    /// The same by the DFA alone: forwards to the end of the match, and from
    /// there backwards to its start.
    fn find_fast(
        &self,
        fast: &Fast,
        cache: &mut Cache,
        span: Span<'_, '_>,
    ) -> Result<Option<Range<usize>>, dfa::GaveUp> {
        let (alphabet, forward) = (&fast.alphabet, &mut cache.forward);
        let end = fast
            .forward
            .find_forward(&self.forward, alphabet, forward, span)?;
        let Some(end) = end else {
            return Ok(None);
        };
        if span.anchored {
            return Ok(Some(span.start..end));
        }
        let (before, reverse) = (Span { end, ..span }, &mut cache.reverse);
        let start = fast
            .reverse
            .find_reverse(&self.reverse, alphabet, reverse, before)?;
        debug_assert!(start.is_some(), "a match without a start");
        Ok(start.map(|start| start..end))
    }

    /// The matches from the start of `haystack` on, one after the other,
    /// without overlaps. An empty match right where the previous one ended
    /// is skipped, as in the regex crate.
    pub fn find_iter<'r, 'c, 'h>(
        &'r self,
        cache: &'c mut Cache,
        haystack: &'r Haystack<'h>,
    ) -> Matches<'r, 'c, 'h> {
        self.find_iter_in(cache, haystack, 0..haystack.len())
    }

    /// The matches that lie in `range`, one after the other, as
    /// [`Regex::find_iter`] finds them; the text around the range counts
    /// for the assertions, as in [`Regex::find_in`].
    ///
    /// # Panics
    ///
    /// When the range does not lie in `haystack` on character boundaries.
    pub fn find_iter_in<'r, 'c, 'h>(
        &'r self,
        cache: &'c mut Cache,
        haystack: &'r Haystack<'h>,
        range: Range<usize>,
    ) -> Matches<'r, 'c, 'h> {
        assert!(
            range.start <= range.end
                && range.end <= haystack.len()
                && haystack.is_char_boundary(range.start)
                && haystack.is_char_boundary(range.end),
            "range {}..{} does not lie on character boundaries of a text of {} bytes",
            range.start,
            range.end,
            haystack.len()
        );
        self.prepare(cache);
        cache.enter_text(haystack.len());
        Matches {
            regex: self,
            cache,
            haystack,
            position: range.start,
            end: range.end,
            last_end: None,
        }
    }

    /// The groups of the first match at or after `start`.
    #[cfg(test)]
    fn captures_at(
        &self,
        cache: &mut Cache,
        haystack: &Haystack<'_>,
        start: usize,
    ) -> Option<Captures> {
        let found = self.find_at(cache, haystack, start)?;
        Some(self.captures_of(cache, haystack, found))
    }

    /// The groups of `found`, a match that this expression found in
    /// `haystack`, also in a range of it: of all matches that start there
    /// and end no later, it is the one the pattern prefers.
    ///
    /// # Panics
    ///
    /// When `found` does not lie in `haystack` on character boundaries.
    pub fn captures_of(
        &self,
        cache: &mut Cache,
        haystack: &Haystack<'_>,
        found: Range<usize>,
    ) -> Captures {
        self.prepare(cache);
        let mut slots = vec![NONE; self.forward.slots];
        let Range { start, end } = found;
        let span = Span {
            haystack,
            start,
            end,
            anchored: true,
            prefilter: None,
        };
        let is_found = pike::search(&self.forward, &mut cache.pike, span, &mut slots);
        // Nobody asks for the groups of a search that was stopped.
        debug_assert!(haystack.stopped() || (is_found && slots[..2] == [start, end]));
        Captures { slots }
    }

    /// Resets `cache` when it belongs to another expression.
    fn prepare(&self, cache: &mut Cache) {
        if cache.id != self.id {
            *cache = self.cache();
        }
    }

    /// Searches with the Pike VM alone, for the tests.
    #[cfg(test)]
    fn find_slow(
        &self,
        cache: &mut Cache,
        haystack: &Haystack<'_>,
        start: usize,
    ) -> Option<Range<usize>> {
        self.prepare(cache);
        let mut slots = [NONE; 2];
        let span = Span {
            haystack,
            start,
            end: haystack.len(),
            anchored: false,
            prefilter: None,
        };
        let is_found = pike::search(&self.forward, &mut cache.pike, span, &mut slots);
        is_found.then(|| slots[0]..slots[1])
    }
}

/// The parsed pattern with `options` applied, and the names of its groups.
fn parse_with(pattern: &str, options: Options) -> Result<(Node, Vec<Option<String>>), Error> {
    let parsed = if options.literal {
        parse::literal(pattern, options.ignore_case)
    } else {
        parse::parse(pattern, options.ignore_case)?
    };
    let node = if options.whole_words {
        Node::Concat(vec![
            Node::Look(Look::NotInWord),
            parsed.node,
            Node::Look(Look::NotInWord),
        ])
    } else {
        parsed.node
    };
    Ok((node, parsed.names))
}

/// The matches of an expression, one after the other.
pub struct Matches<'r, 'c, 'h> {
    regex: &'r Regex,
    cache: &'c mut Cache,
    haystack: &'r Haystack<'h>,
    position: usize,
    /// Where the range of the search ends.
    end: usize,
    last_end: Option<usize>,
}

impl Iterator for Matches<'_, '_, '_> {
    type Item = Range<usize>;

    fn next(&mut self) -> Option<Range<usize>> {
        loop {
            if self.position > self.end {
                return None;
            }
            let found = self
                .regex
                .find_in(self.cache, self.haystack, self.position..self.end)?;
            if found.is_empty() && Some(found.end) == self.last_end {
                match self.haystack.char_at(self.position) {
                    Some(character) if self.position < self.end => {
                        self.position += character.len_utf8();
                        // A CRLF counts as one character.
                        if character == '\r'
                            && self.position < self.end
                            && self.haystack.char_at(self.position) == Some('\n')
                        {
                            self.position += 1;
                        }
                    }
                    _ => self.position = self.end + 1,
                }
                continue;
            }
            self.position = found.end;
            self.last_end = Some(found.end);
            return Some(found);
        }
    }
}

/// Why a pattern is not valid, and the byte offset in the pattern where
/// the trouble starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Error {
    /// What is wrong.
    pub kind: ErrorKind,
    /// Where it is, as a byte offset in the pattern.
    pub at: usize,
}

/// What is wrong with a pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// A `(` without its `)`.
    UnclosedGroup,
    /// A `)` without its `(`.
    UnopenedGroup,
    /// A `[` without its `]`.
    UnclosedClass,
    /// A range in a class that runs backwards or lacks a character at an
    /// end.
    InvalidRange,
    /// A repetition without anything before it.
    NothingToRepeat,
    /// A count in braces that is not valid.
    InvalidRepetition,
    /// A `{` without its `}`.
    UnclosedRepetition,
    /// A backslash at the end of the pattern.
    EscapeAtEnd,
    /// A backslash before a character that it does not escape.
    UnknownEscape,
    /// A character code that is not valid.
    InvalidCodePoint,
    /// `\1` and the like.
    Backreference,
    /// `\p{...}` and `\P{...}`.
    UnicodeClass,
    /// `(?=`, `(?!`, `(?<=` and `(?<!`.
    LookAround,
    /// A flag other than `i`, `m`, `s` and `x`.
    UnknownFlag,
    /// The same flag twice in a group.
    DuplicateFlag,
    /// Flags that are empty or end with `-`.
    InvalidFlags,
    /// A group name that is not valid.
    InvalidGroupName,
    /// The same group name twice.
    DuplicateGroupName,
    /// Groups, classes or repetitions nested too deeply.
    TooDeep,
    /// A pattern that compiles to too large an automaton.
    TooBig,
}

impl Error {
    /// The message for the interface in `language`.
    #[must_use]
    pub fn message(&self, language: Language) -> String {
        let (english, german) = match self.kind {
            ErrorKind::UnclosedGroup => (
                "A group is not closed: ) is missing",
                "Eine Gruppe ist nicht geschlossen: ) fehlt",
            ),
            ErrorKind::UnopenedGroup => ("A ) has no opening (", "Zu ) fehlt die öffnende ("),
            ErrorKind::UnclosedClass => (
                "A class is not closed: ] is missing",
                "Eine Klasse ist nicht geschlossen: ] fehlt",
            ),
            ErrorKind::InvalidRange => (
                "Invalid range in a class",
                "Ungültiger Bereich in einer Klasse",
            ),
            ErrorKind::NothingToRepeat => (
                "A repetition has nothing to repeat",
                "Eine Wiederholung hat nichts zu wiederholen",
            ),
            ErrorKind::InvalidRepetition => (
                "Invalid repetition count",
                "Ungültige Anzahl Wiederholungen",
            ),
            ErrorKind::UnclosedRepetition => (
                "A repetition count is not closed: } is missing",
                "Eine Anzahl ist nicht geschlossen: } fehlt",
            ),
            ErrorKind::EscapeAtEnd => (
                "The pattern ends with a backslash",
                "Das Muster endet mit einem Backslash",
            ),
            ErrorKind::UnknownEscape => ("Unknown escape sequence", "Unbekannte Escape-Sequenz"),
            ErrorKind::InvalidCodePoint => ("Invalid character code", "Ungültiger Zeichencode"),
            ErrorKind::Backreference => (
                "Backreferences are not supported",
                "Rückverweise werden nicht unterstützt",
            ),
            ErrorKind::UnicodeClass => (
                "Unicode classes such as \\p{L} are not supported",
                "Unicode-Klassen wie \\p{L} werden nicht unterstützt",
            ),
            ErrorKind::LookAround => (
                "Look-ahead and look-behind are not supported",
                "Lookahead und Lookbehind werden nicht unterstützt",
            ),
            ErrorKind::UnknownFlag => (
                "Unknown flag; the flags are i, m, s and x",
                "Unbekanntes Flag; erlaubt sind i, m, s und x",
            ),
            ErrorKind::DuplicateFlag => ("A flag appears twice", "Ein Flag steht doppelt"),
            ErrorKind::InvalidFlags => ("Invalid flags", "Ungültige Flags"),
            ErrorKind::InvalidGroupName => ("Invalid group name", "Ungültiger Gruppenname"),
            ErrorKind::DuplicateGroupName => (
                "A group name appears twice",
                "Ein Gruppenname steht doppelt",
            ),
            ErrorKind::TooDeep => (
                "The pattern is nested too deeply",
                "Das Muster ist zu tief verschachtelt",
            ),
            ErrorKind::TooBig => ("The pattern is too large", "Das Muster ist zu groß"),
        };
        language.pick(english, german).into_owned()
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} (at byte {})",
            self.message(Language::English),
            self.at
        )
    }
}

impl std::error::Error for Error {}
