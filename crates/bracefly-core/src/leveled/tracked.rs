//! Where a text differs from an older one, kept up with every edit: the bars beside
//! the lines are right with the next frame. Holding all of a long text against the
//! older one with every key would take too long. Two versions of a text tell by
//! what they share where an edit was ([`Rope::stretches_since`]), and only what
//! lies there is looked at again, with the places that it touches.

use std::borrow::Cow;
use std::ops::Range;

use super::{Leveled, Lines, places_of, settle};
use crate::diff::{self, Apart};
use crate::rope::Rope;

/// A text held against an older one.
#[derive(Clone, Debug)]
pub(crate) struct Tracked {
    old: Rope,
    /// The text that the places are of, which shares with the present one what no
    /// edit has touched since.
    text: Rope,
    places: Vec<Apart>,
}

impl Lines for Rope {
    fn count(&self) -> usize {
        self.len_lines()
    }

    fn line(&self, line: usize) -> Cow<'_, str> {
        let mut text = self.slice_to_string(self.line_range(line));
        // At the end of the text a carriage return belongs to the line.
        if line + 1 < self.len_lines() && text.ends_with('\r') {
            text.pop();
        }
        Cow::Owned(text)
    }
}

/// The lines `lines` of `text` with their endings.
fn bytes_of(text: &Rope, lines: &Range<usize>) -> Range<usize> {
    let end = if lines.end < text.len_lines() {
        text.line_to_byte(lines.end)
    } else {
        text.len_bytes()
    };
    text.line_to_byte(lines.start.min(text.len_lines() - 1))..end
}

/// Which lines of `old` gave way to which of `new`, a version of the same text: the
/// whole lines around every edit, where some can still be the same.
fn touched(old: &Rope, new: &Rope) -> Vec<Apart> {
    let lines = |text: &Rope, bytes: &Range<usize>| {
        text.byte_to_line(bytes.start)..text.byte_to_line(bytes.end) + 1
    };
    let mut touched: Vec<Apart> = Vec::new();
    for stretch in new.stretches_since(old) {
        let own = Apart {
            old: lines(old, &stretch.old),
            new: lines(new, &stretch.new),
        };
        match touched.last_mut() {
            Some(last) if own.old.start <= last.old.end || own.new.start <= last.new.end => {
                last.old.end = own.old.end.max(last.old.end);
                last.new.end = own.new.end.max(last.new.end);
            }
            _ => touched.push(own),
        }
    }
    touched
}

/// A part that is looked at again or stays as it is.
struct Part {
    apart: Apart,
    is_touched: bool,
}

/// How many lines the end `one` stands behind the end `other`.
fn ahead(one: usize, other: usize) -> isize {
    one.checked_signed_diff(other).unwrap_or(0)
}

/// The parts of the older text and of the new one that can differ, when `places` says
/// so of the older text and the one in between, and `touched` of that one and the new
/// one.
fn joined(places: &[Apart], touched: &[Apart]) -> Vec<Part> {
    let mut parts = Vec::with_capacity(places.len() + touched.len());
    let (mut places, mut touched) = (places.iter().peekable(), touched.iter().peekable());
    // How far the lines of the older text and of the new one are ahead of those in
    // between, behind the last part.
    let (mut old_ahead, mut new_ahead) = (0, 0);
    loop {
        let next = [
            places.peek().map(|place| place.new.start),
            touched.peek().map(|edit| edit.old.start),
        ];
        let Some(start) = next.into_iter().flatten().min() else {
            return parts;
        };
        let mut end = start;
        let mut is_touched = false;
        let from = [old_ahead, new_ahead].map(|ahead| start.saturating_add_signed(ahead));
        // What touches belongs together.
        loop {
            if let Some(place) = places.next_if(|place| place.new.start <= end) {
                old_ahead = ahead(place.old.end, place.new.end);
                end = end.max(place.new.end);
            } else if let Some(edit) = touched.next_if(|edit| edit.old.start <= end) {
                new_ahead = ahead(edit.new.end, edit.old.end);
                end = end.max(edit.old.end);
                is_touched = true;
            } else {
                break;
            }
        }
        let to = [old_ahead, new_ahead].map(|ahead| end.saturating_add_signed(ahead));
        parts.push(Part {
            apart: Apart {
                old: from[0]..to[0],
                new: from[1]..to[1],
            },
            is_touched,
        });
    }
}

impl Tracked {
    /// Holds all of `old` against all of `text`.
    pub(crate) fn new(old: Rope, text: Rope) -> Self {
        let places = places_of(&old, &text);
        Self { old, text, places }
    }

    /// The places where the texts differ, in their order.
    pub(crate) fn places(&self) -> &[Apart] {
        &self.places
    }

    /// The older text.
    pub(crate) const fn old(&self) -> &Rope {
        &self.old
    }

    /// Both texts with their lines level.
    pub(crate) fn leveled(&self) -> Leveled {
        Leveled::with(self.places.clone(), self.old.len_lines())
    }

    /// Goes on to `text`, a later version of the same text, unless more than `most`
    /// bytes would have to be looked at again. Returns whether the places are those of
    /// `text`.
    pub(crate) fn follow(&mut self, text: &Rope, most: usize) -> bool {
        if self.text.is_same(text) {
            return true;
        }
        let parts = joined(&self.places, &touched(&self.text, text));
        let bytes = parts.iter().filter(|part| part.is_touched).map(|part| {
            let (old, new) = (&part.apart.old, &part.apart.new);
            bytes_of(&self.old, old).len() + bytes_of(text, new).len()
        });
        if bytes.sum::<usize>() > most {
            return false;
        }
        let mut places: Vec<Apart> = Vec::with_capacity(self.places.len() + 1);
        let mut looked_at = Vec::new();
        for Part { apart, is_touched } in parts {
            if !is_touched {
                places.push(apart);
                continue;
            }
            let from = places.len();
            places.extend(self.between(&apart, text));
            looked_at.push(from..places.len());
        }
        for which in looked_at {
            settle(&mut places, which, &self.old, text);
        }
        self.places = places;
        self.text = text.clone();
        true
    }

    /// Where the lines `apart.old` of the older text and `apart.new` of `text` differ.
    fn between(&self, apart: &Apart, text: &Rope) -> Vec<Apart> {
        let read = |text: &Rope, lines: &Range<usize>| {
            let mut read = text.slice_to_string(bytes_of(text, lines));
            // Without the line behind the last ending, which is not among them.
            if lines.end < text.len_lines() {
                read.pop();
            }
            read
        };
        let (old, new) = (read(&self.old, &apart.old), read(text, &apart.new));
        let lines = |read: &'_ str, lines: &Range<usize>, whole: &Rope| -> Vec<String> {
            if lines.is_empty() {
                return Vec::new();
            }
            let is_last = lines.end == whole.len_lines();
            let count = lines.len();
            let line = |(index, line): (usize, &str)| {
                let is_whole = is_last && index + 1 == count;
                let line = if is_whole {
                    line
                } else {
                    line.strip_suffix('\r').unwrap_or(line)
                };
                line.to_owned()
            };
            read.split('\n').enumerate().map(line).collect()
        };
        let old = lines(&old, &apart.old, &self.old);
        let new = lines(&new, &apart.new, text);
        let pieces = diff::common(&old, &new);
        let parts = diff::between(&pieces, old.len(), new.len());
        let moved = |part: Apart| Apart {
            old: apart.old.start + part.old.start..apart.old.start + part.old.end,
            new: apart.new.start + part.new.start..apart.new.start + part.new.end,
        };
        parts.into_iter().map(moved).collect()
    }
}

#[cfg(test)]
mod tests;
