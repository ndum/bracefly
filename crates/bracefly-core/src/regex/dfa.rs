//! The lazy DFA: the deterministic automaton of the Pike VM's sets of
//! threads, built state by state while the text is read, as the regex crate
//! and RE2 do.
//!
//! A state is a list of instructions in order of priority, what the last
//! character read was (for the assertions), and whether a match ended just
//! before that character. A transition reads one class of characters
//! ([`Alphabet`]); it is computed once and then looked up in a table, so a
//! search reads most characters with one table lookup. Assertions are
//! decided at the transition, when the next character is known, which is
//! why a match is seen one character late.
//!
//! Forwards, the DFA keeps the priorities of the pattern and finds where the
//! leftmost match ends; backwards, on the reversed automaton, it finds the
//! leftmost place where a match with that end starts. The states take at
//! most [`CACHE_LIMIT`] bytes; when they need more they are thrown away, and
//! when that happens too often the DFA gives up and the Pike VM searches.

use std::collections::HashMap;

use super::Span;
use super::haystack::{char_start_before, decode};
use super::parse::{CONTEXT_EDGE, context};
use super::program::{Alphabet, Inst, Program};
use super::sparse::SparseSet;

/// The memory the states of one DFA may take.
const CACHE_LIMIT: usize = 2 << 20;

/// A transition not computed yet.
const UNKNOWN: u32 = u32::MAX;
/// The state from which no match can follow.
const DEAD: u32 = u32::MAX - 4;
/// A match ended before the character that led into the state.
const MATCH: u32 = 1;
/// No match is under way: the prefilter may skip ahead.
const START: u32 = 2;
/// The tag bits of an entry; both are set for [`UNKNOWN`] and [`DEAD`].
const TAGS: u32 = 3;

/// The DFA threw its states away too often for the text it read.
#[derive(Debug)]
pub(super) struct GaveUp;

/// A lazy DFA for one direction of a program.
#[derive(Debug)]
pub(super) struct Dfa {
    reverse: bool,
    /// Whether states without a match under way are tagged for the
    /// prefilter.
    tag_starts: bool,
    context_mask: u8,
    /// The entries of a state in the table: one per class and one for the
    /// end of the text.
    stride: usize,
    /// The class that stands for the end of the text.
    end_class: usize,
}

/// What makes a state.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Key {
    roots: Box<[u32]>,
    context: u8,
    matched: bool,
}

/// The states and transitions of a DFA, kept between searches.
#[derive(Debug)]
pub(super) struct Cache {
    /// The transitions; an entry is the offset of the target's row,
    /// shifted left by two, with the tags in the low bits.
    table: Vec<u32>,
    keys: Vec<Key>,
    map: HashMap<Key, u32>,
    /// The start states by anchoring and context.
    starts: [u32; 32],
    memory: usize,
    /// The memory the states may take; [`CACHE_LIMIT`] but in tests.
    limit: usize,
    clears: u32,
    /// Where that happened last, counted over all the texts searched.
    cleared_at: usize,
    /// The length of the texts searched before the present one.
    before: usize,
    stack: Vec<u32>,
    seen: SparseSet,
    consumers: Vec<u32>,
    roots: Vec<u32>,
    roots_seen: SparseSet,
}

impl Cache {
    /// An empty cache for a program of `instructions` instructions.
    pub(super) fn new(instructions: usize) -> Self {
        Self {
            table: Vec::new(),
            keys: Vec::new(),
            map: HashMap::new(),
            starts: [UNKNOWN; 32],
            memory: 0,
            limit: CACHE_LIMIT,
            clears: 0,
            cleared_at: 0,
            before: 0,
            stack: Vec::new(),
            seen: SparseSet::new(instructions),
            consumers: Vec::new(),
            roots: Vec::new(),
            roots_seen: SparseSet::new(instructions),
        }
    }

    fn clear(&mut self) {
        self.table.clear();
        self.keys.clear();
        self.map.clear();
        self.starts = [UNKNOWN; 32];
        self.memory = 0;
    }

    /// Notes that the searches go on in another text after one of `length`
    /// bytes.
    pub(super) const fn leave_text(&mut self, length: usize) {
        self.before += length;
    }

    /// How many states the cache holds.
    #[cfg(test)]
    pub(super) const fn states(&self) -> usize {
        self.keys.len()
    }

    /// Sets the memory the states may take, so that a test can make them
    /// overflow.
    #[cfg(test)]
    pub(super) const fn limit(&mut self, bytes: usize) {
        self.limit = bytes;
    }

    /// How often the states were thrown away.
    #[cfg(test)]
    pub(super) const fn clears(&self) -> u32 {
        self.clears
    }
}

impl Dfa {
    /// The DFA of `program` over `alphabet`; `reverse` when the program was
    /// compiled backwards; `tag_starts` when a prefilter will be used.
    pub(super) const fn new(
        alphabet: &Alphabet,
        context_mask: u8,
        reverse: bool,
        tag_starts: bool,
    ) -> Self {
        Self {
            reverse,
            tag_starts: tag_starts && !reverse,
            context_mask,
            stride: alphabet.count() + 1,
            end_class: alphabet.count(),
        }
    }

    /// The start state for a search anchored or not, after a character of
    /// `context`.
    fn start(&self, program: &Program, cache: &mut Cache, anchored: bool, context: u8) -> u32 {
        let context = context & self.context_mask;
        let slot = usize::from(anchored) * 16 + usize::from(context);
        let entry = cache.starts[slot];
        if entry != UNKNOWN {
            return entry;
        }
        let root = if anchored {
            program.start
        } else {
            program.start_unanchored
        };
        let entry = self.insert(
            program,
            cache,
            Key {
                roots: Box::new([root]),
                context,
                matched: false,
            },
        );
        cache.starts[slot] = entry;
        entry
    }

    /// The entry of the state `key`, added when new.
    fn insert(&self, program: &Program, cache: &mut Cache, key: Key) -> u32 {
        if let Some(&entry) = cache.map.get(&key) {
            return entry;
        }
        let index = cache.keys.len();
        let tag = if key.matched {
            MATCH
        } else if self.tag_starts && key.roots[..] == [program.start_unanchored] {
            START
        } else {
            0
        };
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the cache is emptied long before"
        )]
        let entry = (((index * self.stride) as u32) << 2) | tag;
        cache.memory += self.stride * 4 + key.roots.len() * 8 + 2 * size_of::<Key>() + 32;
        cache.table.resize(cache.table.len() + self.stride, UNKNOWN);
        cache.keys.push(key.clone());
        cache.map.insert(key, entry);
        entry
    }

    /// Computes the transition from `from` on `class` at `position`; gives
    /// `from` again, renumbered when the states were thrown away, and the
    /// target.
    fn next(
        &self,
        program: &Program,
        alphabet: &Alphabet,
        cache: &mut Cache,
        from: u32,
        class: usize,
        position: usize,
    ) -> Result<(u32, u32), GaveUp> {
        let index = (from >> 2) as usize / self.stride;
        let next_context = if class == self.end_class {
            CONTEXT_EDGE
        } else {
            alphabet.context(class)
        } & self.context_mask;
        let mut matched = false;
        {
            let Cache {
                keys,
                stack,
                seen,
                consumers,
                roots,
                roots_seen,
                ..
            } = cache;
            let key = &keys[index];
            let (before, after) = if self.reverse {
                (next_context, key.context)
            } else {
                (key.context, next_context)
            };
            seen.clear();
            consumers.clear();
            stack.clear();
            'roots: for &root in &key.roots {
                stack.push(root);
                while let Some(inst) = stack.pop() {
                    if !seen.insert(inst) {
                        continue;
                    }
                    match program.insts[inst as usize] {
                        Inst::Split { first, second } => {
                            stack.push(second);
                            stack.push(first);
                        }
                        Inst::Look { look, next } => {
                            if look.holds(before, after) {
                                stack.push(next);
                            }
                        }
                        Inst::Save { next, .. } => stack.push(next),
                        Inst::Match => {
                            matched = true;
                            // Forwards, the threads after a match have a
                            // lower priority and are dropped.
                            if !self.reverse {
                                stack.clear();
                                break 'roots;
                            }
                        }
                        _ => consumers.push(inst),
                    }
                }
            }
            roots.clear();
            roots_seen.clear();
            if class != self.end_class {
                let read = alphabet.representative(class);
                for &inst in consumers.iter() {
                    if let Some(target) = program.insts[inst as usize].step(&program.sets, read)
                        && roots_seen.insert(target)
                    {
                        roots.push(target);
                    }
                }
            }
        }
        if cache.roots.is_empty() && !matched {
            cache.table[(from >> 2) as usize + class] = DEAD;
            return Ok((from, DEAD));
        }
        let key = Key {
            roots: cache.roots.as_slice().into(),
            context: next_context,
            matched,
        };
        let mut from = from;
        if cache.memory > cache.limit && !cache.map.contains_key(&key) {
            let now = cache.before + position;
            if cache.clears >= 3 && now.abs_diff(cache.cleared_at) < 10 * cache.keys.len() {
                return Err(GaveUp);
            }
            let current = cache.keys[index].clone();
            cache.clear();
            cache.clears += 1;
            cache.cleared_at = now;
            from = self.insert(program, cache, current);
        }
        let entry = self.insert(program, cache, key);
        cache.table[(from >> 2) as usize + class] = entry;
        Ok((from, entry))
    }

    /// Where the leftmost match in `span` ends, or the one that starts right at
    /// its start.
    pub(super) fn find_forward(
        &self,
        program: &Program,
        alphabet: &Alphabet,
        cache: &mut Cache,
        span: Span<'_, '_>,
    ) -> Result<Option<usize>, GaveUp> {
        let Span {
            haystack,
            start,
            end,
            anchored,
            prefilter,
        } = span;
        let mut last = None;
        let before = context(haystack.char_before(start));
        let mut state = self.start(program, cache, anchored, before);
        let mut position = start;
        let mut prefilter = prefilter.filter(|_| !anchored);
        let (mut jumps, mut skipped) = (0_usize, 0_usize);
        'search: loop {
            if state & START != 0
                && let Some(scan) = prefilter
            {
                match scan.find(haystack, position, end) {
                    None => return Ok(last),
                    Some(found) => {
                        // When the bytes it looks for come too close
                        // together, the scan costs more than it skips, as
                        // the byte 0xC3 of é does in text full of ä.
                        jumps += 1;
                        skipped += found - position;
                        if jumps >= 32 && skipped < 16 * jumps {
                            prefilter = None;
                        }
                        if found > position {
                            position = found;
                            state = self.start(
                                program,
                                cache,
                                false,
                                context(haystack.char_before(found)),
                            );
                        }
                    }
                }
            }
            let (mut chunk, offset) = haystack.locate(position);
            let mut index = offset;
            while position < end {
                if haystack.stopped() {
                    return Ok(None);
                }
                let bytes = haystack.chunk(chunk);
                let chunk_start = haystack.chunk_start(chunk);
                let limit = bytes.len().min(end - chunk_start);
                while index < limit {
                    let byte = bytes[index];
                    let (class, width) = if byte < 0x80 {
                        (alphabet.ascii(byte), 1)
                    } else {
                        let (read, width) = decode(bytes, index);
                        (alphabet.upper(read), width)
                    };
                    let mut next = cache.table[(state >> 2) as usize + class];
                    if next & TAGS != 0 {
                        if next == UNKNOWN {
                            (_, next) = self.next(
                                program,
                                alphabet,
                                cache,
                                state,
                                class,
                                chunk_start + index,
                            )?;
                        }
                        if next == DEAD {
                            return Ok(last);
                        }
                        if next & MATCH != 0 {
                            last = Some(chunk_start + index);
                        }
                        if next & START != 0 && prefilter.is_some() {
                            state = next;
                            position = chunk_start + index + width;
                            continue 'search;
                        }
                    }
                    state = next;
                    index += width;
                }
                position = chunk_start + index;
                chunk += 1;
                index = 0;
            }
            break;
        }
        let class = match haystack.char_at(end) {
            Some(read) => alphabet.class_of(read),
            None => self.end_class,
        };
        let mut next = cache.table[(state >> 2) as usize + class];
        if next == UNKNOWN {
            (_, next) = self.next(program, alphabet, cache, state, class, end)?;
        }
        if next != DEAD && next & MATCH != 0 {
            last = Some(end);
        }
        Ok(last)
    }

    /// Where the leftmost match that ends at the end of `span` starts, reading
    /// back no further than its start; this DFA must be the reversed one.
    pub(super) fn find_reverse(
        &self,
        program: &Program,
        alphabet: &Alphabet,
        cache: &mut Cache,
        span: Span<'_, '_>,
    ) -> Result<Option<usize>, GaveUp> {
        let Span {
            haystack,
            start,
            end,
            ..
        } = span;
        let mut last = None;
        let mut state = self.start(program, cache, true, context(haystack.char_at(end)));
        let (mut chunk, mut offset) = haystack.locate(end);
        let mut position = end;
        while position > start {
            if offset == 0 {
                chunk -= 1;
                offset = haystack.chunk(chunk).len();
            }
            let bytes = haystack.chunk(chunk);
            let chunk_start = haystack.chunk_start(chunk);
            let lower = start.saturating_sub(chunk_start);
            let mut index = offset;
            while index > lower {
                let byte = bytes[index - 1];
                let (class, previous) = if byte < 0x80 {
                    (alphabet.ascii(byte), index - 1)
                } else {
                    let previous = char_start_before(bytes, index);
                    (alphabet.upper(decode(bytes, previous).0), previous)
                };
                let mut next = cache.table[(state >> 2) as usize + class];
                if next & TAGS != 0 {
                    if next == UNKNOWN {
                        (_, next) =
                            self.next(program, alphabet, cache, state, class, chunk_start + index)?;
                    }
                    if next == DEAD {
                        return Ok(last);
                    }
                    if next & MATCH != 0 {
                        last = Some(chunk_start + index);
                    }
                }
                state = next;
                index = previous;
            }
            position = chunk_start + index;
            offset = index;
        }
        let class = match haystack.char_before(start) {
            Some(read) => alphabet.class_of(read),
            None => self.end_class,
        };
        let mut next = cache.table[(state >> 2) as usize + class];
        if next == UNKNOWN {
            (_, next) = self.next(program, alphabet, cache, state, class, start)?;
        }
        if next != DEAD && next & MATCH != 0 {
            last = Some(start);
        }
        Ok(last)
    }
}
