//! Slow matchers that the tests compare the engine with.
//!
//! The backtracker runs the same automaton depth first; with each state
//! and position tried once it finds the same match and groups as the Pike
//! VM, as the regex crate's bounded backtracker does. The other two read
//! the parsed pattern directly and know nothing of the automaton: one
//! gives every place a match from a start can end, the other the first
//! end in the order of the pattern's priorities, for patterns whose
//! repetitions cannot repeat an empty match.

use std::collections::{BTreeSet, HashSet};

use super::parse::{Node, context};
use super::pike::NONE;
use super::program::{Inst, Program};

fn char_at(text: &str, position: usize) -> Option<char> {
    text[position..].chars().next()
}

fn char_before(text: &str, position: usize) -> Option<char> {
    text[..position].chars().next_back()
}

/// The places where a match may start: every character boundary from
/// `start` on, the end included.
pub(super) fn boundaries(text: &str, start: usize) -> Vec<usize> {
    (start..=text.len())
        .filter(|&position| text.is_char_boundary(position))
        .collect()
}

/// The first match from `start` on with its capture slots, found by
/// backtracking over `program`.
pub(super) fn backtrack(program: &Program, text: &str, start: usize) -> Option<Vec<usize>> {
    boundaries(text, start)
        .into_iter()
        .find_map(|position| backtrack_at(program, text, position))
}

enum Frame {
    Step(u32, usize),
    Restore(usize, usize),
}

fn backtrack_at(program: &Program, text: &str, start: usize) -> Option<Vec<usize>> {
    let mut visited = HashSet::new();
    let mut slots = vec![NONE; program.slots];
    let mut stack = vec![Frame::Step(program.start, start)];
    while let Some(frame) = stack.pop() {
        match frame {
            Frame::Restore(slot, value) => slots[slot] = value,
            Frame::Step(inst, position) => {
                if !visited.insert((inst, position)) {
                    continue;
                }
                match program.insts[inst as usize] {
                    Inst::Match => return Some(slots),
                    Inst::Split { first, second } => {
                        stack.push(Frame::Step(second, position));
                        stack.push(Frame::Step(first, position));
                    }
                    Inst::Look { look, next } => {
                        let before = context(char_before(text, position));
                        let after = context(char_at(text, position));
                        if look.holds(before, after) {
                            stack.push(Frame::Step(next, position));
                        }
                    }
                    Inst::Save { slot, next } => {
                        let slot = slot as usize;
                        stack.push(Frame::Restore(slot, slots[slot]));
                        slots[slot] = position;
                        stack.push(Frame::Step(next, position));
                    }
                    reader => {
                        if let Some(read) = char_at(text, position)
                            && let Some(next) = reader.step(&program.sets, read)
                        {
                            stack.push(Frame::Step(next, position + read.len_utf8()));
                        }
                    }
                }
            }
        }
    }
    None
}

/// Every place where a match of `node` that starts at `position` can end.
pub(super) fn ends(node: &Node, text: &str, position: usize) -> BTreeSet<usize> {
    let one = |fits: &dyn Fn(char) -> bool| -> BTreeSet<usize> {
        char_at(text, position)
            .filter(|&read| fits(read))
            .map(|read| position + read.len_utf8())
            .into_iter()
            .collect()
    };
    match node {
        Node::Empty => BTreeSet::from([position]),
        Node::Char(character) => one(&|read| read == *character),
        Node::Set(set) => one(&|read| set.contains(read)),
        Node::Any => one(&|_| true),
        Node::AnyNotLine => one(&|read| read != '\n' && read != '\r'),
        Node::LineBreak => {
            let rest = &text[position..];
            if rest.starts_with("\r\n") {
                BTreeSet::from([position + 2])
            } else if rest.starts_with('\n') {
                BTreeSet::from([position + 1])
            } else {
                BTreeSet::new()
            }
        }
        Node::Look(look) => {
            let before = context(char_before(text, position));
            let after = context(char_at(text, position));
            if look.holds(before, after) {
                BTreeSet::from([position])
            } else {
                BTreeSet::new()
            }
        }
        Node::Group { node, .. } => ends(node, text, position),
        Node::Concat(nodes) => {
            let mut places = BTreeSet::from([position]);
            for node in nodes {
                places = places
                    .iter()
                    .flat_map(|&place| ends(node, text, place))
                    .collect();
            }
            places
        }
        Node::Alternate(nodes) => nodes
            .iter()
            .flat_map(|node| ends(node, text, position))
            .collect(),
        Node::Repeat { node, min, max, .. } => {
            let mut result = BTreeSet::new();
            let mut frontier = BTreeSet::from([position]);
            let mut count = 0;
            loop {
                if count >= *min {
                    result.extend(frontier.iter().copied());
                }
                if max.is_some_and(|max| count >= max) || frontier.is_empty() {
                    break;
                }
                let next: BTreeSet<usize> = frontier
                    .iter()
                    .flat_map(|&place| ends(node, text, place))
                    .collect();
                count += 1;
                if count > *min && next.is_subset(&result) {
                    break;
                }
                frontier = next;
            }
            result
        }
    }
}

/// The leftmost start from `start` on where `node` matches, with the
/// places where such a match can end.
pub(super) fn leftmost(node: &Node, text: &str, start: usize) -> Option<(usize, BTreeSet<usize>)> {
    boundaries(text, start).into_iter().find_map(|position| {
        let places = ends(node, text, position);
        (!places.is_empty()).then_some((position, places))
    })
}

/// Whether a repetition in `node` can repeat an empty match, where Perl's
/// rule and the automaton's differ.
pub(super) fn repeats_empty(node: &Node) -> bool {
    match node {
        Node::Repeat { node, max, .. } => {
            (nullable(node) && *max != Some(1) && *max != Some(0)) || repeats_empty(node)
        }
        Node::Group { node, .. } => repeats_empty(node),
        Node::Concat(nodes) | Node::Alternate(nodes) => nodes.iter().any(repeats_empty),
        _ => false,
    }
}

fn nullable(node: &Node) -> bool {
    match node {
        Node::Empty | Node::Look(_) => true,
        Node::Char(_) | Node::Set(_) | Node::Any | Node::AnyNotLine | Node::LineBreak => false,
        Node::Group { node, .. } => nullable(node),
        Node::Repeat { node, min, .. } => *min == 0 || nullable(node),
        Node::Concat(nodes) => nodes.iter().all(nullable),
        Node::Alternate(nodes) => nodes.iter().any(nullable),
    }
}

/// The end of the match of `node` at `position` that the priorities of the
/// pattern prefer, by trying the alternatives in order.
pub(super) fn first_end(node: &Node, text: &str, position: usize) -> Option<usize> {
    let mut found = None;
    walk(node, text, position, &mut |end| {
        found = Some(end);
        true
    });
    found
}

/// Calls `next` with each end of a match of `node` at `position` in order
/// of priority, until it returns true; tells whether it did.
fn walk(node: &Node, text: &str, position: usize, next: &mut dyn FnMut(usize) -> bool) -> bool {
    match node {
        Node::Concat(nodes) => walk_sequence(nodes, text, position, next),
        Node::Alternate(nodes) => nodes.iter().any(|node| walk(node, text, position, next)),
        Node::Group { node, .. } => walk(node, text, position, next),
        Node::Repeat {
            node,
            min,
            max,
            greedy,
        } => walk_repeat(node, *min, *max, *greedy, 0, text, position, next),
        _ => ends(node, text, position).into_iter().any(next),
    }
}

fn walk_sequence(
    nodes: &[Node],
    text: &str,
    position: usize,
    next: &mut dyn FnMut(usize) -> bool,
) -> bool {
    match nodes.split_first() {
        None => next(position),
        Some((first, rest)) => walk(first, text, position, &mut |end| {
            walk_sequence(rest, text, end, next)
        }),
    }
}

#[allow(clippy::too_many_arguments)]
fn walk_repeat(
    node: &Node,
    min: u32,
    max: Option<u32>,
    greedy: bool,
    count: u32,
    text: &str,
    position: usize,
    next: &mut dyn FnMut(usize) -> bool,
) -> bool {
    let more = |next: &mut dyn FnMut(usize) -> bool| {
        max.is_none_or(|max| count < max)
            && walk(node, text, position, &mut |end| {
                walk_repeat(node, min, max, greedy, count + 1, text, end, next)
            })
    };
    if count < min {
        return more(next);
    }
    // The order matters: a greedy repetition tries one more round first, a
    // lazy one stops first.
    if greedy {
        if more(next) {
            return true;
        }
        next(position)
    } else {
        if next(position) {
            return true;
        }
        more(next)
    }
}
