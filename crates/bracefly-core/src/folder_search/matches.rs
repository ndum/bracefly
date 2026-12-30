//! The matches in one text as the folder search lists them: by line, each with
//! its number, a piece of the line to show and the parts of it that matched.

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use crate::regex::{Cache, Haystack, Regex};
use crate::rope::Rope;
use crate::searching::match_right_at;

/// The most characters of a line that a result shows; what a window shows
/// of a line is shorter, and a line of a minified file can be megabytes
/// long.
const SHOWN: usize = 400;
/// The most characters of a line before its first match; a line with more
/// begins [`LEAD`] characters before the match.
const BEFORE: usize = 100;
/// The characters shown before a match far into its line.
const LEAD: usize = 30;
/// How many lines above and below its old place a line is looked for in a
/// text that changed.
const NEARBY: usize = 5_000;
/// The most matches looked at for it.
const NEARBY_MATCHES: usize = 1_000_000;

/// A line with matches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// The number of the line, counted from zero.
    pub number: usize,
    /// The matches that start on the line, as bytes of the text; the last
    /// one can reach beyond the line.
    pub matches: Vec<Range<usize>>,
    /// What to show of the line: without its indentation, from near the
    /// first match on where that is far into it.
    pub shown: String,
    /// Where `shown` begins, as a byte of the text.
    pub from: usize,
    /// Whether `shown` begins inside the line, after more than its
    /// indentation.
    pub cut: bool,
}

impl Line {
    /// The bytes of `shown` that belong to matches; matches side by side
    /// give one range.
    #[must_use]
    pub fn marked(&self) -> Vec<Range<usize>> {
        let within = |at: usize| at.saturating_sub(self.from).min(self.shown.len());
        let mut marked: Vec<Range<usize>> = Vec::new();
        for found in &self.matches {
            let (start, end) = (within(found.start), within(found.end));
            if start == self.shown.len() {
                break;
            }
            match marked.last_mut() {
                _ if start == end => {}
                Some(mark) if mark.end == start => mark.end = end,
                _ => marked.push(start..end),
            }
        }
        marked
    }
}

/// Where a line with matches lies in the text.
struct Place {
    number: usize,
    /// The line without its line ending.
    content: Range<usize>,
    /// The end of the line with its line feed; at the end of the text one
    /// more, so that a match there belongs to the line.
    end: usize,
    matches: Vec<Range<usize>>,
}

/// The lines of `text` with matches of `regex`, at most `most` matches. Ends
/// early when `stop` is set.
pub(super) fn lines(
    text: &str,
    regex: &Regex,
    cache: &mut Cache,
    most: usize,
    stop: &AtomicBool,
) -> Vec<Line> {
    let bytes = text.as_bytes();
    let stops = [stop];
    let haystack = Haystack::stoppable(text, &stops);
    let mut places: Vec<Place> = Vec::new();
    let mut number = 0;
    let mut counted = 0;
    for found in regex.find_iter(cache, &haystack).take(most) {
        if let Some(place) = places.last_mut()
            && found.start < place.end
        {
            place.matches.push(found);
            continue;
        }
        let at = found.start;
        number += line_feeds(&bytes[counted..at]);
        counted = at;
        let is_feed = |byte: &u8| *byte == b'\n';
        let start = bytes[..at].iter().rposition(is_feed).map_or(0, |at| at + 1);
        let (feed, end) = match bytes[at..].iter().position(is_feed) {
            Some(length) => (at + length, at + length + 1),
            None => (bytes.len(), bytes.len() + 1),
        };
        let content = start..if bytes[start..feed].ends_with(b"\r") {
            feed - 1
        } else {
            feed
        };
        places.push(Place {
            number,
            content,
            end,
            matches: vec![found],
        });
    }
    places
        .into_iter()
        .map(|place| shown_line(text, place))
        .collect()
}

/// Where the first match of `line`, which a search with `regex` found, lies
/// in `text` as it is now: on the line nearby that shows what `line` did, or
/// else on the nearest one with a match. `None` when no line nearby has one.
#[must_use]
pub fn locate(regex: &Regex, text: &Rope, line: &Line) -> Option<Range<usize>> {
    let first = line.matches.first()?;
    let mut cache = regex.cache();
    if is_unchanged(regex, &mut cache, text, line) {
        return Some(first.clone());
    }
    let count = text.len_lines();
    let from_line = line.number.saturating_sub(NEARBY).min(count);
    let from = text.line_to_byte(from_line);
    let to = text.line_to_byte((line.number + NEARBY).min(count));
    let part = text.slice_to_string(from..to);
    let stop = AtomicBool::new(false);
    lines(&part, regex, &mut cache, NEARBY_MATCHES, &stop)
        .into_iter()
        .min_by_key(|now| {
            let distance = (from_line + now.number).abs_diff(line.number);
            (now.shown != line.shown, distance)
        })
        .map(|now| from + now.matches[0].start..from + now.matches[0].end)
}

/// Whether `text` still has `line` with its first match where the search
/// found them.
fn is_unchanged(regex: &Regex, cache: &mut Cache, text: &Rope, line: &Line) -> bool {
    let first = &line.matches[0];
    if first.end > text.len_bytes()
        || !text.is_char_boundary(first.start)
        || text.byte_to_line(first.start) != line.number
    {
        return false;
    }
    let now = match_right_at(regex, cache, text, first, &(0..text.len_bytes()));
    if now.as_ref() != Some(first) {
        return false;
    }
    let start = text.line_to_byte(line.number);
    let end = text.line_to_byte(line.number + 1);
    let content = text.slice_to_string(start..end);
    let length = content.trim_end_matches(['\r', '\n']).len();
    let first = first.start - start..first.end - start;
    let place = Place {
        number: line.number,
        content: 0..length,
        end: content.len(),
        matches: vec![first],
    };
    shown_line(&content, place).shown == line.shown
}

/// The line feeds in `bytes`.
fn line_feeds(bytes: &[u8]) -> usize {
    // Blocks of at most 255 bytes count in a byte each, which the compiler
    // turns into vector instructions.
    bytes
        .chunks(255)
        .map(|block| {
            usize::from(
                block
                    .iter()
                    .fold(0_u8, |count, &byte| count + u8::from(byte == b'\n')),
            )
        })
        .sum()
}

/// The line of `place` with the piece of it to show.
fn shown_line(text: &str, place: Place) -> Line {
    let Range { start, end } = place.content;
    let first = place.matches[0].start.min(end);
    // The indentation is left out, unless a match lies in it.
    let indented = text[start..first]
        .find(|character: char| !character.is_whitespace())
        .map_or(first, |offset| start + offset);
    let before = &text[indented..first];
    let far = before.chars().nth(BEFORE).is_some();
    let from = if far {
        before
            .char_indices()
            .rev()
            .nth(LEAD - 1)
            .map_or(first, |(offset, _)| indented + offset)
    } else {
        indented
    };
    Line {
        number: place.number,
        matches: place.matches,
        shown: text[from..end].chars().take(SHOWN).collect(),
        from,
        cut: far,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use super::{Line, lines, locate};
    use crate::regex::{Options, Regex};
    use crate::rope::Rope;

    fn find(pattern: &str, text: &str, most: usize) -> Vec<Line> {
        let regex = Regex::with_options(pattern, Options::default()).expect("a pattern");
        lines(
            text,
            &regex,
            &mut regex.cache(),
            most,
            &AtomicBool::new(false),
        )
    }

    /// The parts of the line that are marked.
    fn marks(line: &Line) -> Vec<&str> {
        let marked = line.marked().into_iter();
        marked.map(|mark| &line.shown[mark]).collect()
    }

    #[test]
    fn matches_are_grouped_by_line_with_their_numbers_and_marks() {
        let text = "one two\r\n\r\n\t two äö two three\nnone\ntwo";
        let found = find("two", text, 100);
        let numbers: Vec<usize> = found.iter().map(|line| line.number).collect();
        assert_eq!(numbers, [0, 2, 4]);
        assert_eq!(found[0].shown, "one two");
        // The indentation is left out.
        assert_eq!(found[1].shown, "two äö two three");
        assert_eq!(found[1].marked(), [0..3, 9..12]);
        for line in &found {
            for range in &line.matches {
                assert_eq!(&text[range.clone()], "two");
            }
            assert!(marks(line).iter().all(|mark| *mark == "two"));
            assert!(!line.cut);
        }
        // The limit counts matches.
        assert_eq!(find("two", text, 2)[1].matches.len(), 1);
        assert!(find("four", text, 100).is_empty());
    }

    #[test]
    fn a_match_over_several_lines_belongs_to_the_line_it_starts_on() {
        let text = "  if a {\n    b;\n  }\nif c {}\n";
        let found = find(r"\{\n\s*b", text, 100);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].shown, "if a {");
        assert_eq!(marks(&found[0]), ["{"]);
        // A match of a line feed alone lies after the shown text.
        let feeds = find(r"\n", text, 100);
        let numbers: Vec<usize> = feeds.iter().map(|line| line.number).collect();
        assert_eq!(numbers, [0, 1, 2, 3]);
        assert!(feeds.iter().all(|line| line.marked().is_empty()));
    }

    #[test]
    fn empty_matches_have_lines_and_none_lies_inside_a_line_ending() {
        let found = find("^", "a\r\nb\n", 100);
        let numbers: Vec<usize> = found.iter().map(|line| line.number).collect();
        assert_eq!(numbers, [0, 1, 2]);
        assert_eq!(found[2].shown, "");
        let found = find("$", "a\r\nb", 100);
        let ends: Vec<usize> = found.iter().map(|line| line.matches[0].start).collect();
        assert!(!ends.contains(&2), "{ends:?}");
        let starts: Vec<usize> = find("x*", "a\r\nb", 100)
            .iter()
            .flat_map(|line| line.matches.iter().map(|found| found.start))
            .collect();
        assert_eq!(starts, [0, 1, 3, 4]);
        // `\B` holds between the two characters of the line ending.
        assert!(find(r"\B", "a\r\nb", 100).is_empty());
        // The end of a text without a line feed belongs to its last line.
        let found = find("a|$", "a b", 100);
        assert_eq!((found.len(), found[0].matches.len()), (1, 2));
    }

    #[test]
    fn spaces_can_be_found_in_the_indentation() {
        let found = find("  ", "    a", 100);
        assert_eq!(found[0].shown, "    a");
        assert_eq!(marks(&found[0]), ["    "]);
    }

    #[test]
    fn empty_matches_and_those_beyond_the_shown_part_leave_no_marks() {
        assert_eq!(marks(&find("x*", "axxb", 100)[0]), ["xx"]);
        let text = "ab".repeat(super::SHOWN);
        let line = &find("a", &text, 1_000)[0];
        assert_eq!(line.matches.len(), super::SHOWN);
        assert_eq!(marks(line), vec!["a"; super::SHOWN / 2]);
        // A match that goes on after the shown part is marked up to there.
        let line = &find("b.*", &text, 1_000)[0];
        assert_eq!(marks(line), [&text[1..super::SHOWN]]);
    }

    #[test]
    fn a_long_line_is_shown_from_near_its_first_match() {
        let text = format!("{}needle{}", "ä".repeat(5_000), "ö".repeat(5_000));
        let found = &find("needle", &text, 100)[0];
        assert!(found.cut);
        assert_eq!(found.shown.chars().count(), super::SHOWN);
        assert_eq!(found.shown.find("needle"), Some(2 * super::LEAD));
        assert_eq!(marks(found), ["needle"]);
        // Up to the limit the line shows from its start.
        let text = format!("  {}needle", "x".repeat(super::BEFORE));
        let found = &find("needle", &text, 100)[0];
        assert!(!found.cut);
        assert_eq!(found.shown.find("needle"), Some(super::BEFORE));
        assert_eq!(marks(found), ["needle"]);
        let text = format!("  {}needle", "x".repeat(super::BEFORE + 1));
        assert!(find("needle", &text, 100)[0].cut);
    }

    #[test]
    fn a_line_is_found_again_in_a_text_that_changed() {
        let text = "let a = 1;\nlet b = 2;\nlet a = 3;\n";
        let regex = Regex::with_options("let \\w", Options::default()).expect("a pattern");
        let found = find("let \\w", text, 100);
        let at = |text: &str, line: usize| {
            locate(&regex, &Rope::from(text), &found[line])
                .map(|range| (text[..range.start].matches('\n').count(), range.start))
        };
        for line in 0..3 {
            assert_eq!(at(text, line), Some((line, 11 * line)));
        }
        // Two lines above it, a line keeps what it shows.
        let below = format!("// one\n// two\n{text}");
        assert_eq!(at(&below, 1), Some((3, 25)));
        // The last line went; the nearest match stands for it.
        assert_eq!(at("let a = 1;\nlet b = 2;\n", 2), Some((1, 11)));
        // A line that shows the same wins over a nearer one.
        assert_eq!(
            at("let c = 0;\nlet a = 0;\nx\nx\nlet a = 1;\n", 0).map(|at| at.0),
            Some(4)
        );
        // A match that grew at the same place is another one.
        assert_eq!(at("nothing here", 0), None);
        assert_eq!(at("", 2), None);
    }

    #[test]
    fn line_feeds_are_counted_over_long_stretches() {
        let text = "\n".repeat(1_000) + &"x".repeat(700) + "\nend";
        assert_eq!(find("end", &text, 100)[0].number, 1_001);
    }
}
