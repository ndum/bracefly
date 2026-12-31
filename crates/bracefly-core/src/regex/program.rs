//! The compiled form of a pattern: a Thompson automaton over characters,
//! and the classes of characters that its lazy DFA reads.

use std::collections::HashMap;

use super::charset::{self, CharSet};
use super::parse::{CONTEXT_CARRIAGE_RETURN, CONTEXT_LINE_FEED, CONTEXT_WORD, Look, Node, context};
use super::{Error, ErrorKind};

/// The most instructions a pattern may compile to.
pub(super) const MAX_INSTRUCTIONS: usize = 100_000;

/// The most capture positions the Pike VM may keep for all instructions
/// together: instructions times twice the groups.
const MAX_CAPTURE_CELLS: usize = 4_000_000;

/// The most classes of characters for which the lazy DFA runs; beyond them
/// its states grow too large, and the Pike VM searches alone.
const MAX_CLASSES: usize = 2048;

/// The most sets of characters the classes are made from.
const MAX_SETS: usize = 4096;

/// One step of the automaton.
#[derive(Clone, Copy, Debug)]
pub(super) enum Inst {
    /// Reads `character`.
    Char { character: char, next: u32 },
    /// Reads a character of the set with this number.
    Set { set: u32, next: u32 },
    /// Reads any character.
    Any { next: u32 },
    /// Reads any character but `\r` and `\n`.
    AnyNotLine { next: u32 },
    /// Goes on at both, `first` with the higher priority.
    Split { first: u32, second: u32 },
    /// Goes on when the assertion holds.
    Look { look: Look, next: u32 },
    /// Notes the position in a capture slot.
    Save { slot: u32, next: u32 },
    /// The pattern has matched.
    Match,
}

impl Inst {
    /// Where the automaton goes on when this instruction reads `character`,
    /// or `None` when it does not read it or reads no character at all.
    #[inline]
    pub(super) fn step(&self, sets: &[CharSet], character: char) -> Option<u32> {
        match *self {
            Self::Char {
                character: wanted,
                next,
            } => (character == wanted).then_some(next),
            Self::Set { set, next } => sets[set as usize].contains(character).then_some(next),
            Self::Any { next } => Some(next),
            Self::AnyNotLine { next } => (character != '\n' && character != '\r').then_some(next),
            _ => None,
        }
    }
}

/// A compiled pattern.
#[derive(Debug)]
pub(super) struct Program {
    pub(super) insts: Vec<Inst>,
    pub(super) sets: Vec<CharSet>,
    /// Where a match that starts here begins.
    pub(super) start: u32,
    /// Where a search for a match at any later place begins: a lazy loop
    /// over any character before `start`. The same as `start` in a reversed
    /// program.
    pub(super) start_unanchored: u32,
    /// The capture slots: two per group, the whole match first; none in a
    /// reversed program.
    pub(super) slots: usize,
    /// What the assertions read of the neighbouring characters.
    pub(super) context_mask: u8,
}

/// Compiles `node`, which has `groups` groups counting the whole match;
/// `reverse` compiles it to run backwards, without captures.
pub(super) fn compile(node: &Node, groups: usize, reverse: bool) -> Result<Program, Error> {
    let mut compiler = Compiler {
        insts: Vec::new(),
        sets: Vec::new(),
        set_numbers: HashMap::new(),
        reverse,
        context_mask: 0,
    };
    let matched = compiler.push(Inst::Match)?;
    let start = if reverse {
        compiler.compile(node, matched)?
    } else {
        let end = compiler.push(Inst::Save {
            slot: 1,
            next: matched,
        })?;
        let body = compiler.compile(node, end)?;
        compiler.push(Inst::Save {
            slot: 0,
            next: body,
        })?
    };
    let start_unanchored = if reverse {
        start
    } else {
        let split = compiler.push(Inst::Split {
            first: start,
            second: start,
        })?;
        let any = compiler.push(Inst::Any { next: split })?;
        compiler.insts[split as usize] = Inst::Split {
            first: start,
            second: any,
        };
        split
    };
    let slots = if reverse { 0 } else { 2 * groups };
    if compiler.insts.len().saturating_mul(slots) > MAX_CAPTURE_CELLS {
        return Err(Error {
            kind: ErrorKind::TooBig,
            at: 0,
        });
    }
    Ok(Program {
        insts: compiler.insts,
        sets: compiler.sets,
        start,
        start_unanchored,
        slots,
        context_mask: compiler.context_mask,
    })
}

struct Compiler {
    insts: Vec<Inst>,
    sets: Vec<CharSet>,
    set_numbers: HashMap<CharSet, u32>,
    reverse: bool,
    context_mask: u8,
}

impl Compiler {
    fn push(&mut self, inst: Inst) -> Result<u32, Error> {
        if self.insts.len() >= MAX_INSTRUCTIONS {
            return Err(Error {
                kind: ErrorKind::TooBig,
                at: 0,
            });
        }
        self.insts.push(inst);
        #[expect(clippy::cast_possible_truncation, reason = "checked above")]
        Ok(self.insts.len() as u32 - 1)
    }

    fn set_number(&mut self, set: &CharSet) -> u32 {
        if let Some(&number) = self.set_numbers.get(set) {
            return number;
        }
        #[expect(clippy::cast_possible_truncation, reason = "fewer than instructions")]
        let number = self.sets.len() as u32;
        self.sets.push(set.clone());
        self.set_numbers.insert(set.clone(), number);
        number
    }

    /// Compiles `node` so that it continues at `next`; gives its entry.
    /// The automaton is built from its end, so no jump needs patching but
    /// the loops.
    fn compile(&mut self, node: &Node, next: u32) -> Result<u32, Error> {
        match node {
            Node::Empty => Ok(next),
            Node::Char(character) => self.push(Inst::Char {
                character: *character,
                next,
            }),
            Node::Set(set) => {
                let set = self.set_number(set);
                self.push(Inst::Set { set, next })
            }
            Node::Any => self.push(Inst::Any { next }),
            Node::AnyNotLine => self.push(Inst::AnyNotLine { next }),
            Node::LineBreak => {
                if self.reverse {
                    let carriage_return = self.push(Inst::Char {
                        character: '\r',
                        next,
                    })?;
                    let optional = self.push(Inst::Split {
                        first: carriage_return,
                        second: next,
                    })?;
                    self.push(Inst::Char {
                        character: '\n',
                        next: optional,
                    })
                } else {
                    let line_feed = self.push(Inst::Char {
                        character: '\n',
                        next,
                    })?;
                    let carriage_return = self.push(Inst::Char {
                        character: '\r',
                        next: line_feed,
                    })?;
                    self.push(Inst::Split {
                        first: carriage_return,
                        second: line_feed,
                    })
                }
            }
            Node::Look(look) => {
                self.context_mask |= look.needs();
                self.push(Inst::Look { look: *look, next })
            }
            Node::Group { node, index } => match index {
                Some(index) if !self.reverse => {
                    let end = self.push(Inst::Save {
                        slot: 2 * index + 1,
                        next,
                    })?;
                    let body = self.compile(node, end)?;
                    self.push(Inst::Save {
                        slot: 2 * index,
                        next: body,
                    })
                }
                _ => self.compile(node, next),
            },
            Node::Concat(nodes) => {
                let mut next = next;
                if self.reverse {
                    for node in nodes {
                        next = self.compile(node, next)?;
                    }
                } else {
                    for node in nodes.iter().rev() {
                        next = self.compile(node, next)?;
                    }
                }
                Ok(next)
            }
            Node::Alternate(nodes) => {
                let mut entries = Vec::with_capacity(nodes.len());
                for node in nodes {
                    entries.push(self.compile(node, next)?);
                }
                let mut entry = entries.pop().unwrap_or(next);
                while let Some(first) = entries.pop() {
                    entry = self.push(Inst::Split {
                        first,
                        second: entry,
                    })?;
                }
                Ok(entry)
            }
            Node::Repeat {
                node,
                min,
                max,
                greedy,
            } => self.repeat(node, *min, *max, *greedy, next),
        }
    }

    /// A repetition: the required copies, then the optional ones, nested so
    /// that no copy is tried before the one before it matched.
    fn repeat(
        &mut self,
        node: &Node,
        min: u32,
        max: Option<u32>,
        greedy: bool,
        next: u32,
    ) -> Result<u32, Error> {
        let split = |body: u32| {
            if greedy {
                Inst::Split {
                    first: body,
                    second: next,
                }
            } else {
                Inst::Split {
                    first: next,
                    second: body,
                }
            }
        };
        let mut entry = match max {
            None => {
                let loop_start = self.push(split(next))?;
                let body = self.compile(node, loop_start)?;
                self.insts[loop_start as usize] = split(body);
                loop_start
            }
            Some(max) => {
                let mut entry = next;
                for _ in min..max {
                    let body = self.compile(node, entry)?;
                    if body == entry {
                        break;
                    }
                    entry = self.push(split(body))?;
                }
                entry
            }
        };
        for _ in 0..min {
            let body = self.compile(node, entry)?;
            if body == entry {
                break;
            }
            entry = body;
        }
        Ok(entry)
    }
}

/// The classes of characters that no instruction tells apart: the
/// alphabet of the lazy DFA. Every character of a class is read the same
/// by every instruction and has the same context for the assertions.
#[derive(Debug)]
pub(super) struct Alphabet {
    ascii: [u16; 128],
    /// Where the segments above ASCII start, the first at 0x80.
    boundaries: Vec<u32>,
    /// The class of each segment above ASCII.
    segments: Vec<u16>,
    /// A character of each class.
    representatives: Vec<char>,
    /// The context of each class, as the assertions read it.
    contexts: Vec<u8>,
}

impl Alphabet {
    /// The alphabet of `program`, or `None` when it would have too many
    /// classes for the lazy DFA.
    pub(super) fn new(program: &Program, context_mask: u8) -> Option<Self> {
        let mut sets: Vec<CharSet> = program.sets.clone();
        let mut characters: Vec<char> = program
            .insts
            .iter()
            .filter_map(|inst| match inst {
                Inst::Char { character, .. } => Some(*character),
                _ => None,
            })
            .collect();
        let reads_lines = program
            .insts
            .iter()
            .any(|inst| matches!(inst, Inst::AnyNotLine { .. }));
        if reads_lines || context_mask & (CONTEXT_LINE_FEED | CONTEXT_CARRIAGE_RETURN) != 0 {
            characters.extend(['\n', '\r']);
        }
        characters.sort_unstable();
        characters.dedup();
        sets.extend(characters.into_iter().map(CharSet::from_char));
        if context_mask & CONTEXT_WORD != 0 {
            sets.push(charset::words().clone());
        }
        if sets.len() > MAX_SETS {
            return None;
        }

        let mut boundaries: Vec<u32> = vec![0, 0x80];
        for set in &sets {
            for &(start, end) in set.ranges() {
                boundaries.push(start as u32);
                if let Some(after) = charset::next_char(end) {
                    boundaries.push(after as u32);
                }
            }
        }
        boundaries.sort_unstable();
        boundaries.dedup();

        // The sets that hold each segment, as a bit field per segment.
        let words = sets.len().div_ceil(64).max(1);
        let mut members = vec![0_u64; boundaries.len() * words];
        for (number, set) in sets.iter().enumerate() {
            for &(start, end) in set.ranges() {
                let first = boundaries.partition_point(|&boundary| boundary < start as u32);
                let last = match charset::next_char(end) {
                    Some(after) => boundaries.partition_point(|&boundary| boundary < after as u32),
                    None => boundaries.len(),
                };
                for segment in first..last {
                    members[segment * words + number / 64] |= 1 << (number % 64);
                }
            }
        }

        let mut classes: HashMap<&[u64], u16> = HashMap::new();
        let mut representatives = Vec::new();
        let mut contexts = Vec::new();
        let mut segment_classes = Vec::with_capacity(boundaries.len());
        for (segment, &start) in boundaries.iter().enumerate() {
            let key = &members[segment * words..(segment + 1) * words];
            let class = match classes.get(key) {
                Some(&class) => class,
                None => {
                    if classes.len() >= MAX_CLASSES {
                        return None;
                    }
                    #[expect(clippy::cast_possible_truncation, reason = "checked above")]
                    let class = classes.len() as u16;
                    let representative = char::from_u32(start).unwrap_or('\0');
                    representatives.push(representative);
                    contexts.push(context(Some(representative)) & context_mask);
                    classes.insert(key, class);
                    class
                }
            };
            segment_classes.push(class);
        }

        let mut ascii = [0; 128];
        for (byte, class) in (0_u32..).zip(&mut ascii) {
            let segment = boundaries.partition_point(|&boundary| boundary <= byte) - 1;
            *class = segment_classes[segment];
        }
        let first_upper = boundaries.partition_point(|&boundary| boundary < 0x80);
        Some(Self {
            ascii,
            boundaries: boundaries[first_upper..].to_vec(),
            segments: segment_classes[first_upper..].to_vec(),
            representatives,
            contexts,
        })
    }

    /// How many classes there are.
    pub(super) const fn count(&self) -> usize {
        self.representatives.len()
    }

    /// The class of an ASCII byte.
    #[inline]
    pub(super) const fn ascii(&self, byte: u8) -> usize {
        self.ascii[byte as usize & 0x7F] as usize
    }

    /// The class of a character above ASCII.
    #[inline]
    pub(super) fn upper(&self, character: char) -> usize {
        let segment = self
            .boundaries
            .partition_point(|&boundary| boundary <= character as u32)
            .saturating_sub(1);
        self.segments[segment] as usize
    }

    /// The class of any character.
    #[inline]
    pub(super) fn class_of(&self, character: char) -> usize {
        if character.is_ascii() {
            self.ascii(character as u8)
        } else {
            self.upper(character)
        }
    }

    /// A character of `class`.
    pub(super) fn representative(&self, class: usize) -> char {
        self.representatives[class]
    }

    /// The context of the characters of `class`.
    pub(super) fn context(&self, class: usize) -> u8 {
        self.contexts[class]
    }
}
