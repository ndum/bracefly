//! Two texts with their lines level: an older state of a file, that of the local
//! history or of a commit, and the present one. Lines that both have stand in the
//! same row, and where they differ is a place, which can be taken back alone.
//!
//! Lines are compared without their endings, so a file whose endings were changed
//! as a whole has no places. Which lines go together says [`crate::diff`]. Lines
//! that only came or only went can often be found in more than one way, such as
//! a function between two empty lines; a place then begins with the line that
//! stands farthest to the left.

mod tracked;

use std::borrow::Cow;
use std::ops::Range;

pub(crate) use tracked::Tracked;

use crate::diff::{self, Apart};
use crate::file::LineEnding;
use crate::rope::Rope;
use crate::words::parts;

/// How the lines of a place that differ stand: the old ones beside the new ones,
/// or above them in one column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Columns {
    Two,
    One,
}

/// What stands in a row: a line of each text, counted from zero, or none, and the
/// place that it belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) old: Option<usize>,
    pub(crate) new: Option<usize>,
    pub(crate) place: Option<usize>,
}

/// Where two texts differ.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Leveled {
    /// The places from the first on: lines of the old text that gave way to lines
    /// of the new one.
    places: Vec<Apart>,
    /// The first row of each place, in two columns and in one.
    starts: [Vec<usize>; 2],
    /// How many lines the old text has.
    lines: usize,
}

/// The lines of `text` without their endings. The last one has none, so that a
/// carriage return there is a part of it.
fn lines_of(text: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = text.split('\n').collect();
    if let Some((_, others)) = lines.split_last_mut() {
        for line in others {
            *line = line.strip_suffix('\r').unwrap_or(line);
        }
    }
    lines
}

/// How far to the right the text of `line` begins; an empty line counts as the
/// farthest.
fn indent_of(line: &str) -> usize {
    line.find(|sign: char| !sign.is_whitespace())
        .unwrap_or(usize::MAX)
}

/// The lines of a text, without their endings.
trait Lines {
    fn count(&self) -> usize;
    fn line(&self, line: usize) -> Cow<'_, str>;
}

impl Lines for [&str] {
    fn count(&self) -> usize {
        self.len()
    }

    fn line(&self, line: usize) -> Cow<'_, str> {
        Cow::Borrowed(self[line])
    }
}

/// How far a place goes up or down at most to where a reader expects it, in lines.
const FARTHEST: usize = 200;

/// Where the block of lines `own` of `lines` begins best, which could as well
/// stand `up` lines higher or `down` lines lower.
fn best_start(lines: &(impl Lines + ?Sized), own: &Range<usize>, up: usize, down: usize) -> usize {
    let starts = own.start - up..=own.start + down;
    // Empty lines stand right behind what they come after.
    if own.clone().all(|line| lines.line(line).trim().is_empty()) {
        return own.start - up;
    }
    let cost = |start: &usize| {
        let before = start.checked_sub(1).map(|before| lines.line(before));
        let is_after_text = before.is_none_or(|before| !before.trim().is_empty());
        (indent_of(&lines.line(*start)), is_after_text)
    };
    // The last one of several that are as good.
    starts.rev().min_by_key(cost).unwrap_or(own.start)
}

/// Moves each of `places` with an index in `which` where lines only came or only
/// went to where a reader expects it. The lines around it, up to the next places,
/// are the same in both texts.
fn settle<L: Lines + ?Sized>(places: &mut [Apart], which: Range<usize>, old: &L, new: &L) {
    for index in which {
        let is_new = places[index].old.is_empty();
        if !is_new && !places[index].new.is_empty() {
            continue;
        }
        let side = |place: &Apart| {
            if is_new {
                place.new.clone()
            } else {
                place.old.clone()
            }
        };
        let lines = if is_new { new } else { old };
        let own = side(&places[index]);
        let before = index.checked_sub(1).map(|before| side(&places[before]).end);
        let after = places.get(index + 1).map(|after| side(after).start);
        let above = (own.start - before.unwrap_or(0)).min(FARTHEST);
        let below = (after.unwrap_or(lines.count()) - own.end).min(FARTHEST);
        let is_same = |one: usize, other: usize| lines.line(one) == lines.line(other);
        let up = (0..above).take_while(|up| is_same(own.start - up - 1, own.end - up - 1));
        let down = (0..below).take_while(|down| is_same(own.start + down, own.end + down));
        let start = best_start(lines, &own, up.count(), down.count());
        let place = &mut places[index];
        for range in [&mut place.old, &mut place.new] {
            let (from, length) = (range.start + start - own.start, range.len());
            *range = from..from + length;
        }
    }
}

/// Where the text `new` differs from `old`.
fn places_of(old: &Rope, new: &Rope) -> Vec<Apart> {
    let (old, new) = (old.to_string(), new.to_string());
    let (old, new) = (lines_of(&old), lines_of(&new));
    let pieces = diff::common(&old, &new);
    let mut places = diff::between(&pieces, old.len(), new.len());
    let all = 0..places.len();
    settle(&mut places, all, &*old, &*new);
    places
}

impl Leveled {
    /// Holds `old` against `new`.
    pub(crate) fn of(old: &Rope, new: &Rope) -> Self {
        Self::with(places_of(old, new), old.len_lines())
    }

    /// The same for the `places` that are known, with an old text of `lines` lines.
    fn with(places: Vec<Apart>, lines: usize) -> Self {
        let starts = [Columns::Two, Columns::One].map(|columns| {
            // How many rows the places so far have besides the lines of the old
            // text.
            let mut more = 0;
            let starts = places.iter().map(|place| {
                let start = place.old.start + more;
                more += Self::height(place, columns) - place.old.len();
                start
            });
            starts.collect()
        });
        Self {
            places,
            starts,
            lines,
        }
    }

    /// How many rows `place` takes.
    fn height(place: &Apart, columns: Columns) -> usize {
        match columns {
            Columns::Two => place.old.len().max(place.new.len()),
            Columns::One => place.old.len() + place.new.len(),
        }
    }

    /// How many places there are.
    pub(crate) const fn count(&self) -> usize {
        self.places.len()
    }

    /// How many lines came and how many went.
    pub(crate) fn sizes(&self) -> (usize, usize) {
        let add = |(came, gone), place: &Apart| (came + place.new.len(), gone + place.old.len());
        self.places.iter().fold((0, 0), add)
    }

    /// How many rows there are.
    pub(crate) fn rows(&self, columns: Columns) -> usize {
        let more = |place: &Apart| Self::height(place, columns) - place.old.len();
        self.lines + self.places.iter().map(more).sum::<usize>()
    }

    /// The rows of place `place`.
    pub(crate) fn rows_of(&self, place: usize, columns: Columns) -> Range<usize> {
        let start = self.starts[columns as usize][place];
        start..start + Self::height(&self.places[place], columns)
    }

    /// What stands in row `row`, one of [`Self::rows`].
    pub(crate) fn row(&self, row: usize, columns: Columns) -> Row {
        let starts = &self.starts[columns as usize];
        let last = starts.partition_point(|start| *start <= row).checked_sub(1);
        let Some(last) = last else {
            return Row {
                old: Some(row),
                new: Some(row),
                place: None,
            };
        };
        let (place, down) = (&self.places[last], row - starts[last]);
        let height = Self::height(place, columns);
        if down >= height {
            let down = down - height;
            return Row {
                old: Some(place.old.end + down),
                new: Some(place.new.end + down),
                place: None,
            };
        }
        // In one column the new lines follow the old ones.
        let ahead = match columns {
            Columns::Two => 0,
            Columns::One => place.old.len(),
        };
        let new = down.checked_sub(ahead).map(|down| place.new.start + down);
        Row {
            old: Some(place.old.start + down).filter(|line| place.old.contains(line)),
            new: new.filter(|line| place.new.contains(line)),
            place: Some(last),
        }
    }

    /// The other line of the place that a changed line stands level with, the
    /// first with the first and so on: that of the new text for line `line` of the
    /// old one, and the other way round with `is_new`.
    pub(crate) fn beside(&self, place: usize, line: usize, is_new: bool) -> Option<usize> {
        let Apart { old, new } = &self.places[place];
        let (own, other) = if is_new { (new, old) } else { (old, new) };
        let line = other.start + line.checked_sub(own.start)?;
        other.contains(&line).then_some(line)
    }

    /// The text `new` with the lines of `old` at place `place`, or with `None` at
    /// all of them. Lines that stay keep their endings, and those that come back
    /// get `ending`.
    pub(crate) fn taken_back(
        &self,
        place: Option<usize>,
        old: &Rope,
        new: &Rope,
        ending: LineEnding,
    ) -> String {
        let is_meant = |own: usize| place.is_none_or(|place| place == own);
        self.taken_back_where(is_meant, old, new, ending)
    }

    /// The same at every place of whose number `is_meant` says so.
    pub(crate) fn taken_back_where(
        &self,
        is_meant: impl Fn(usize) -> bool,
        old: &Rope,
        new: &Rope,
        ending: LineEnding,
    ) -> String {
        let (old, new) = (old.to_string(), new.to_string());
        let (old, own) = (lines_of(&old), lines_of(&new));
        let whole: Vec<&str> = new.split_inclusive('\n').collect();
        let mut lines: Vec<(&str, &str)> = Vec::with_capacity(old.len().max(own.len()));
        let stay = |lines: &mut Vec<_>, range: Range<usize>| {
            for line in range {
                let whole = whole.get(line).copied().unwrap_or_default();
                lines.push((own[line], &whole[own[line].len()..]));
            }
        };
        let places = self.places.iter().enumerate();
        let mut from = 0;
        for (_, place) in places.filter(|(own, _)| is_meant(*own)) {
            stay(&mut lines, from..place.new.start);
            lines.extend(old[place.old.clone()].iter().map(|line| (*line, "")));
            from = place.new.end;
        }
        stay(&mut lines, from..own.len());
        let mut text = String::with_capacity(old.len().max(new.len()));
        let last = lines.len().saturating_sub(1);
        for (index, (line, own)) in lines.into_iter().enumerate() {
            text.push_str(line);
            if index < last {
                // The one that was the last had none.
                text.push_str(if own.is_empty() { ending.as_str() } else { own });
            }
        }
        text
    }
}

/// The longest lines in which words are marked, in bytes.
const LONGEST: usize = 1_000;
/// How much of two lines has to be the same, in parts of a hundred, for the rest
/// to be marked. Below that the whole line is another one.
const ALIKE: usize = 35;

/// Which parts of the lines `old` and `new` differ, in bytes of each; nothing
/// where they have too little in common to say so.
pub(crate) fn differing(old: &str, new: &str) -> [Vec<Range<usize>>; 2] {
    if old == new || old.len().max(new.len()) > LONGEST {
        return Default::default();
    }
    let lines = [old, new];
    let pieces =
        lines.map(|line| -> Vec<_> { parts(line).into_iter().map(|part| part.0).collect() });
    let [one, other] = [0, 1].map(|side: usize| -> Vec<&str> {
        let own = pieces[side].iter();
        own.map(|piece| &lines[side][piece.clone()]).collect()
    });
    let common = diff::common(&one, &other);
    let is_blank = |piece: &str| piece.trim().is_empty();
    let size = |pieces: &[&str]| -> usize {
        let own = pieces.iter().filter(|piece| !is_blank(piece));
        own.map(|piece| piece.len()).sum()
    };
    let alike = common
        .iter()
        .map(|piece| size(&one[piece.old..piece.old + piece.length]));
    if alike.sum::<usize>() * 100 < size(&one).max(size(&other)) * ALIKE {
        return Default::default();
    }
    let parts = diff::between(&common, one.len(), other.len());
    [0, 1].map(|side: usize| {
        let mut marks: Vec<Range<usize>> = Vec::new();
        for part in &parts {
            let own = if side == 0 { &part.old } else { &part.new };
            let Some(last) = own.end.checked_sub(1).filter(|last| *last >= own.start) else {
                continue;
            };
            let mark = pieces[side][own.start].start..pieces[side][last].end;
            match marks.last_mut() {
                // What is only parted by blanks is one.
                Some(before) if is_blank(&lines[side][before.end..mark.start]) => {
                    before.end = mark.end;
                }
                _ => marks.push(mark),
            }
        }
        marks
    })
}

#[cfg(test)]
mod tests;
