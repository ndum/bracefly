//! The Pike VM: runs the automaton's threads in step over the text, in the
//! order of their priority, and keeps the capture positions of each.
//!
//! It takes time in proportion to the length of the text times the size of
//! the automaton, for any pattern. The search uses it for the groups of a
//! match, which the lazy DFA does not track, and in place of the lazy DFA
//! when that one gives up.

use super::Span;
use super::haystack::Cursor;
use super::parse::context;
use super::program::{Inst, Program};
use super::sparse::SparseSet;

/// A capture slot that holds no position.
pub(super) const NONE: usize = usize::MAX;

/// The threads at one position: the instructions in order of priority, and
/// the capture slots of those that read a character or match.
#[derive(Debug, Default)]
struct Threads {
    set: SparseSet,
    slots: Vec<usize>,
    width: usize,
}

impl Threads {
    fn reset(&mut self, instructions: usize, width: usize) {
        if self.set.capacity() != instructions {
            self.set = SparseSet::new(instructions);
        }
        self.set.clear();
        self.width = width;
        // Every slot is written when its instruction joins the set, before
        // it is read, so the old values may stay.
        let size = instructions * width;
        if self.slots.len() != size {
            self.slots.clear();
            self.slots.resize(size, NONE);
        }
    }

    fn slots(&self, inst: u32) -> &[usize] {
        let start = inst as usize * self.width;
        &self.slots[start..start + self.width]
    }
}

/// A step of the depth-first walk over the empty transitions.
#[derive(Clone, Copy, Debug)]
enum Frame {
    Explore(u32),
    Restore { slot: usize, value: usize },
}

/// The memory of the Pike VM, kept between searches.
#[derive(Debug, Default)]
pub(super) struct Cache {
    current: Threads,
    next: Threads,
    stack: Vec<Frame>,
    scratch: Vec<usize>,
}

/// Searches `span` for the first match after the priorities of the pattern.
/// Fills `slots` with the capture positions it tracks, as many as `slots`
/// holds, and tells whether it found a match.
pub(super) fn search(
    program: &Program,
    cache: &mut Cache,
    span: Span<'_, '_>,
    slots: &mut [usize],
) -> bool {
    let Span {
        haystack,
        start,
        end,
        anchored,
        prefilter,
    } = span;
    let width = slots.len();
    let instructions = program.insts.len();
    cache.current.reset(instructions, width);
    cache.next.reset(instructions, width);
    cache.scratch.clear();
    cache.scratch.resize(width, NONE);
    let Cache {
        current,
        next,
        stack,
        scratch,
    } = cache;

    let mut matched = false;
    let mut position = start;
    let mut before = context(haystack.char_before(start));
    let mut cursor = Cursor::new(haystack, start);
    loop {
        if haystack.stopped() {
            return false;
        }
        if !matched
            && !anchored
            && current.set.is_empty()
            && let Some(prefilter) = prefilter
        {
            match prefilter.find(haystack, position, end) {
                None => break,
                Some(found) if found > position => {
                    position = found;
                    before = context(haystack.char_before(found));
                    cursor = Cursor::new(haystack, found);
                }
                Some(_) => {}
            }
        }
        let here = cursor.current();
        let character = if position < end { here } else { None };
        let after = context(here.map(|(read, _)| read));
        if !matched && (!anchored || position == start) {
            scratch.fill(NONE);
            add(
                program,
                current,
                stack,
                scratch,
                program.start,
                position,
                before,
                after,
            );
        }
        if current.set.is_empty() {
            break;
        }
        let (after_next, width_read) = match character {
            Some((_, width_read)) => {
                let mut ahead = cursor.clone();
                ahead.advance(width_read);
                (context(ahead.current().map(|(read, _)| read)), width_read)
            }
            None => (0, 0),
        };
        for index in 0..current.set.len() {
            let inst = current.set.get(index);
            match &program.insts[inst as usize] {
                Inst::Match => {
                    slots.copy_from_slice(current.slots(inst));
                    matched = true;
                    break;
                }
                reader => {
                    if let Some((read, _)) = character
                        && let Some(target) = reader.step(&program.sets, read)
                    {
                        scratch.copy_from_slice(current.slots(inst));
                        add(
                            program,
                            next,
                            stack,
                            scratch,
                            target,
                            position + width_read,
                            context(Some(read)),
                            after_next,
                        );
                    }
                }
            }
        }
        std::mem::swap(current, next);
        next.set.clear();
        let Some((read, _)) = character else {
            break;
        };
        position += width_read;
        before = context(Some(read));
        cursor.advance(width_read);
    }
    matched
}

/// Adds the thread at `inst` and every instruction it reaches without
/// reading a character, in order of priority, at `position`, between
/// neighbours of the contexts `before` and `after`. `scratch` holds the
/// capture positions of the thread.
#[allow(clippy::too_many_arguments)]
fn add(
    program: &Program,
    threads: &mut Threads,
    stack: &mut Vec<Frame>,
    scratch: &mut [usize],
    inst: u32,
    position: usize,
    before: u8,
    after: u8,
) {
    stack.push(Frame::Explore(inst));
    while let Some(frame) = stack.pop() {
        match frame {
            Frame::Restore { slot, value } => scratch[slot] = value,
            Frame::Explore(inst) => {
                if !threads.set.insert(inst) {
                    continue;
                }
                match program.insts[inst as usize] {
                    Inst::Split { first, second } => {
                        stack.push(Frame::Explore(second));
                        stack.push(Frame::Explore(first));
                    }
                    Inst::Look { look, next } => {
                        if look.holds(before, after) {
                            stack.push(Frame::Explore(next));
                        }
                    }
                    Inst::Save { slot, next } => {
                        let slot = slot as usize;
                        if slot < scratch.len() {
                            stack.push(Frame::Restore {
                                slot,
                                value: scratch[slot],
                            });
                            scratch[slot] = position;
                        }
                        stack.push(Frame::Explore(next));
                    }
                    _ => {
                        let start = inst as usize * threads.width;
                        threads.slots[start..start + threads.width].copy_from_slice(scratch);
                    }
                }
            }
        }
    }
}
