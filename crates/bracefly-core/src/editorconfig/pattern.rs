//! The names of the sections in an `.editorconfig` file: patterns that say
//! for which files a section is, after specification 0.17.2. They differ from
//! those of Git in their braces and in what `**` stands for.
//!
//! A pattern keeps the set of all places of the path that it can have
//! reached and moves it on part by part. So its work is bounded by its own
//! length times that of the path, whatever stands in the file of a folder
//! that somebody opens, and whoever asks says how much all of them may do
//! together. Reading it is bounded by its length times the depth of its
//! braces.

use std::ops::Range;

/// The longest name that counts, in characters, which is as long as the
/// specification asks for.
const LONGEST: usize = 1024;

/// How deep braces may lie in each other.
const DEEPEST: usize = 64;

/// A part of a pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Part {
    /// This character.
    Character(char),
    /// `?`: any character of a name.
    Any,
    /// `*`: any characters of a name, none among them.
    Name,
    /// `**`: any characters, slashes too.
    Path,
    /// `/**/`: a slash, or folders between two of them.
    Folders,
    /// `[…]`: a character in one of the ranges, or with `outside` one of a
    /// name in none of them.
    Set {
        ranges: Vec<(char, char)>,
        outside: bool,
    },
    /// `{…,…}`: one of them.
    Choice(Vec<Vec<Self>>),
    /// `{…..…}`: a whole number between these two, both included.
    Number(i64, i64),
}

/// Which files a section is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Pattern(Vec<Part>);

impl Pattern {
    /// The pattern of the section `name`; `None` for one that is longer than
    /// anybody writes it or whose braces lie deeper.
    pub(super) fn new(name: &str) -> Option<Self> {
        let name: Vec<char> = name.chars().collect();
        if name.len() > LONGEST {
            return None;
        }
        let lengths = lengths(&name);
        // With a slash it is a path from the folder of the file, else a name
        // at any depth.
        let mut start = &['/', '*', '*', '/'][..];
        let (mut opened, mut closed, mut deepest) = (0_usize, 0_usize, 0);
        let mut at = 0;
        while let Some(character) = name.get(at) {
            match character {
                '/' => start = &['/'],
                '{' => opened += 1,
                '}' => closed += 1,
                _ => {}
            }
            deepest = deepest.max(opened.saturating_sub(closed));
            at += lengths[at];
        }
        if deepest > DEEPEST {
            return None;
        }
        let own = usize::from(name.first() == Some(&'/'));
        let whole = Name {
            signs: &[start, &name[own..]].concat(),
            lengths: &[&vec![1; start.len()], &lengths[own..]].concat(),
        };
        // Braces that do not come in pairs all stand for themselves.
        Some(Self(parts(whole, opened == closed)))
    }

    /// Whether the section is for the file at `path`, from the folder of the
    /// `.editorconfig` file on with a slash before every name. It takes what it does off
    /// `steps`, and without any left nobody knows it.
    pub(super) fn matches(&self, path: &[char], steps: &mut u64) -> bool {
        let mut reached = vec![false; path.len() + 1];
        reached[0] = true;
        run(&self.0, path, &mut reached, steps);
        reached[path.len()] && *steps > 0
    }
}

/// A name or a part of one.
#[derive(Clone, Copy)]
struct Name<'a> {
    signs: &'a [char],
    /// For each character how many belong to it, as [`lengths`] tells.
    lengths: &'a [usize],
}

impl Name<'_> {
    fn part(&self, range: Range<usize>) -> Self {
        Self {
            signs: &self.signs[range.clone()],
            lengths: &self.lengths[range],
        }
    }
}

/// How many characters belong to each one of `name`: to a backslash the one
/// that it escapes, to a bracket its set. This is found out once, because the
/// end of a bracket can be far away or missing, and there can be many of them
/// on every level of the braces.
fn lengths(name: &[char]) -> Vec<usize> {
    let mut lengths = vec![1; name.len()];
    // No bracket up to here has an end.
    let mut open = 0;
    let mut at = 0;
    while let Some(character) = name.get(at) {
        lengths[at] = match character {
            '\\' => (name.len() - at).min(2),
            '[' if at >= open => match set(&name[at..]) {
                Ok((_, length)) => length,
                Err(end) => {
                    open = at + end;
                    1
                }
            },
            _ => 1,
        };
        at += lengths[at];
    }
    lengths
}

/// The parts of `name`, whose braces stand for themselves unless they come
/// in `pairs`.
fn parts(name: Name<'_>, pairs: bool) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut at = 0;
    while let Some(&character) = name.signs.get(at) {
        let rest = name.part(at..name.signs.len());
        let own = rest.lengths[0];
        let (part, length) = match character {
            '\\' => (Part::Character(rest.signs[own - 1]), own),
            '?' => (Part::Any, 1),
            '*' if rest.signs.get(1) == Some(&'*') => (Part::Path, 2),
            '*' => (Part::Name, 1),
            '/' if rest.signs.starts_with(&['/', '*', '*', '/']) => (Part::Folders, 4),
            '[' if own > 1 => set(rest.signs).unwrap_or((Part::Character('['), 1)),
            '{' if pairs => choice(rest).unwrap_or((Part::Character('{'), 1)),
            _ => (Part::Character(character), 1),
        };
        parts.push(part);
        at += length;
    }
    parts
}

/// The set in the brackets that `name` starts with, and its length. The
/// bracket stands for itself when no other one closes it, when nothing is in
/// it or when there is a slash; then this is how far it was looked for.
fn set(name: &[char]) -> Result<(Part, usize), usize> {
    // The member at a place of the name, and where the next one starts.
    let member = |at: usize| {
        let sign = *name.get(at).ok_or(at)?;
        let next = at + 1 + usize::from(sign == '\\');
        let member = *name.get(next - 1).ok_or(next)?;
        (member != '/').then_some((member, next)).ok_or(at)
    };
    let outside = name.get(1) == Some(&'!');
    let mut ranges = Vec::new();
    let mut at = 1 + usize::from(outside);
    while *name.get(at).ok_or(at)? != ']' {
        let (first, next) = member(at)?;
        let is_range = name.get(next) == Some(&'-') && name.get(next + 1) != Some(&']');
        let last = is_range.then(|| member(next + 1).ok()).flatten();
        let (last, next) = last.unwrap_or((first, next));
        ranges.push((first, last));
        at = next;
    }
    if ranges.is_empty() {
        return Err(at);
    }
    Ok((Part::Set { ranges, outside }, at + 1))
}

/// What the braces that `name` starts with offer, and their length; `None`
/// when they stand for themselves, because there is neither a comma nor a
/// range of numbers in them.
fn choice(name: Name<'_>) -> Option<(Part, usize)> {
    let mut alternatives = Vec::new();
    let (mut start, mut at, mut depth) = (1, 1, 0);
    loop {
        match *name.signs.get(at)? {
            '{' => depth += 1,
            '}' if depth == 0 => break,
            '}' => depth -= 1,
            ',' if depth == 0 => {
                alternatives.push(name.part(start..at));
                start = at + 1;
            }
            _ => {}
        }
        at += name.lengths[at];
    }
    let last = name.part(start..at);
    let part = if alternatives.is_empty() {
        numbers(last.signs)?
    } else {
        alternatives.push(last);
        let alternatives = alternatives.into_iter();
        Part::Choice(alternatives.map(|name| parts(name, true)).collect())
    };
    Some((part, at + 1))
}

/// The numbers from the first to the second that `range` names.
fn numbers(range: &[char]) -> Option<Part> {
    let range: String = range.iter().collect();
    let (first, second) = range.split_once("..")?;
    let (first, second): (i64, i64) = (first.parse().ok()?, second.parse().ok()?);
    Some(Part::Number(first.min(second), first.max(second)))
}

/// Moves the places of `path` that were `reached` on by `parts`: a place is
/// the number of the characters before it.
fn run(parts: &[Part], path: &[char], reached: &mut Vec<bool>, steps: &mut u64) {
    for part in parts {
        // Each character is held against all that stands in square brackets.
        let each = match part {
            Part::Set { ranges, .. } => ranges.len().max(1) as u64,
            _ => 1,
        };
        *steps = steps.saturating_sub(each * (path.len() as u64 + 1));
        if *steps == 0 {
            return;
        }
        match part {
            Part::Character(own) => step(path, reached, |character| character == *own),
            Part::Any => step(path, reached, |character| character != '/'),
            Part::Set { ranges, outside } => step(path, reached, |character| {
                let mut ranges = ranges.iter();
                let inside = ranges.any(|(first, last)| (first..=last).contains(&&character));
                character != '/' && inside != *outside
            }),
            Part::Name => {
                for (at, character) in path.iter().enumerate() {
                    reached[at + 1] |= reached[at] && *character != '/';
                }
            }
            Part::Path => {
                for at in 0..path.len() {
                    reached[at + 1] |= reached[at];
                }
            }
            Part::Folders => {
                let mut inside = false;
                let mut here = std::mem::take(&mut reached[0]);
                for (at, character) in path.iter().enumerate() {
                    let slash = *character == '/';
                    inside |= here && slash;
                    here = std::mem::replace(&mut reached[at + 1], inside && slash);
                }
            }
            Part::Number(first, last) => {
                reached[path.len()] = false;
                for start in (0..path.len()).rev() {
                    if std::mem::take(&mut reached[start]) {
                        for end in ends_of_numbers(path, start, *first..=*last) {
                            reached[end] = true;
                        }
                    }
                }
            }
            Part::Choice(alternatives) => {
                let starts = std::mem::replace(reached, vec![false; path.len() + 1]);
                for alternative in alternatives {
                    // An empty one takes its time as well.
                    *steps = steps.saturating_sub(path.len() as u64 + 1);
                    if *steps == 0 {
                        return;
                    }
                    let mut ends = starts.clone();
                    run(alternative, path, &mut ends, steps);
                    for (reached, end) in reached.iter_mut().zip(ends) {
                        *reached |= end;
                    }
                }
            }
        }
    }
}

/// Moves the places of `path` that were `reached` on by a character for
/// which `is_it` holds.
fn step(path: &[char], reached: &mut [bool], is_it: impl Fn(char) -> bool) {
    for (at, character) in path.iter().enumerate().rev() {
        reached[at + 1] = reached[at] && is_it(*character);
    }
    reached[0] = false;
}

/// Where the whole numbers in `range` end that `path` has at `start`; one
/// with a zero before it does not count.
fn ends_of_numbers(
    path: &[char],
    start: usize,
    range: std::ops::RangeInclusive<i64>,
) -> impl Iterator<Item = usize> {
    let is_below_zero = path[start] == '-';
    let from = start + usize::from(is_below_zero);
    // As many as the largest number has.
    let most = if path.get(from) == Some(&'0') { 1 } else { 19 };
    let digits = path[from..].iter().map_while(|sign| sign.to_digit(10));
    // Below zero there is one number more than above.
    let mut below = Some(0_i64);
    let ends = digits.take(most).enumerate().map(move |(at, digit)| {
        below = below.and_then(|own| own.checked_mul(10)?.checked_sub(i64::from(digit)));
        let number = below.and_then(|own| {
            if is_below_zero {
                Some(own)
            } else {
                own.checked_neg()
            }
        });
        (from + at + 1, number)
    });
    ends.filter_map(move |(end, number)| range.contains(&number?).then_some(end))
}
