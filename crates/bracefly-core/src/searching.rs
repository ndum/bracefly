//! The matches of an expression in a text of any size.
//!
//! A large text is searched in pieces of about a megabyte that begin at lines,
//! on several threads at once. Where no match can hold a line feed, the pieces
//! have exactly the matches of the whole, and they are taken in the order of
//! the text, up to where it is enough. An expression whose matches can reach
//! over the end of a line is searched in one piece.

use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;

use crate::regex::{Cache, Haystack, Regex, Replacement};
use crate::replacements::Replacements;
use crate::rope::Rope;

/// About how many bytes a piece has.
#[cfg(not(test))]
const PIECE: usize = 1 << 20;
/// A few lines in the tests, so that short texts have several.
#[cfg(test)]
const PIECE: usize = 24;

/// An expression, the text as it was when the search began, and the part of it
/// that the search looks at.
#[derive(Clone, Debug)]
pub(crate) struct Sought {
    pub(crate) regex: Arc<Regex>,
    pub(crate) text: Rope,
    pub(crate) range: Range<usize>,
}

/// How a search is done: on how many threads, and what ends it early. One that
/// was ended has nothing to say.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Effort<'a> {
    pub(crate) threads: usize,
    pub(crate) stop: &'a AtomicBool,
}

impl Effort<'static> {
    /// On this thread alone, and to its end.
    pub(crate) fn here() -> Self {
        static NEVER: AtomicBool = AtomicBool::new(false);
        Self {
            threads: 1,
            stop: &NEVER,
        }
    }
}

/// The matches in a piece of a text, one after the other.
type Matches<'m> = &'m mut dyn Iterator<Item = Range<usize>>;

/// What the search keeps of a piece: matches, or the new texts of them.
#[derive(Default)]
struct Part {
    matches: Vec<Range<usize>>,
    replaced: Replacements,
}

impl FromIterator<Range<usize>> for Part {
    fn from_iter<I: IntoIterator<Item = Range<usize>>>(matches: I) -> Self {
        Self {
            matches: matches.into_iter().collect(),
            ..Self::default()
        }
    }
}

/// Whether a match is one that is looked for.
type Fits<'f> = &'f (dyn Fn(&Range<usize>) -> bool + Sync);

/// A part of the text, cut into pieces.
struct Pieces {
    range: Range<usize>,
    count: usize,
    /// Whether the last one comes first.
    backwards: bool,
}

/// Whether `found`, which the engine found in `range` of `text`, is a match
/// that the search counts. An empty match inside a CRLF is none, as there is
/// no place for the cursor there. Nor is one at the end of a scope that ends
/// where a line starts: who selects two lines does not mean the third.
pub(crate) fn counts(text: &Rope, found: &Range<usize>, range: &Range<usize>) -> bool {
    if !found.is_empty() {
        return true;
    }
    let at = found.start;
    let next_line = at == range.end
        && !range.is_empty()
        && at < text.len_bytes()
        && text.line_to_byte(text.byte_to_line(at)) == at;
    !next_line && !text.is_inside_crlf(at)
}

/// How far behind the end of a place a longer match there is looked for, when
/// the question is whether the place is the match.
const REACH: usize = 1 << 16;

/// The match of `regex` in `range` of `text` that starts right where `place`
/// does. Each frame asks it, so nothing is read that lies more than [`REACH`]
/// bytes behind `place`.
pub(crate) fn match_right_at(
    regex: &Regex,
    cache: &mut Cache,
    text: &Rope,
    place: &Range<usize>,
    range: &Range<usize>,
) -> Option<Range<usize>> {
    let limit = text.floor_char_boundary(range.end.min(place.end.saturating_add(REACH)));
    if !(range.start..=limit).contains(&place.start) {
        return None;
    }
    let place = place.start..limit;
    let haystack = Haystack::around(text, place.clone(), &[]);
    regex.match_at(cache, &haystack, place)
}

impl Sought {
    /// The first `most` matches, and whether there are more.
    pub(crate) fn first(&self, most: usize, effort: Effort<'_>) -> (Vec<Range<usize>>, bool) {
        let mut all: Vec<Range<usize>> = Vec::new();
        self.scan(
            &self.pieces(self.range.clone(), false),
            effort,
            &|matches, _| matches.take(most + 1).collect(),
            &mut |part| {
                all.extend(part.matches);
                all.len() <= most
            },
        );
        let more = all.len() > most;
        all.truncate(most);
        (all, more)
    }

    /// The first match from `from` on that `fits`, where `from` is the start
    /// of a line or the end of a match.
    pub(crate) fn next(
        &self,
        from: usize,
        fits: Fits<'_>,
        effort: Effort<'_>,
    ) -> Option<Range<usize>> {
        let mut next = None;
        self.scan(
            &self.pieces(from..self.range.end, false),
            effort,
            &|matches, _| matches.filter(fits).take(1).collect(),
            &mut |mut part| {
                next = part.matches.pop();
                next.is_none()
            },
        );
        next
    }

    /// The last match from `from` on that starts before `before` and `fits`,
    /// with `from` as for [`Self::next`].
    pub(crate) fn last(
        &self,
        from: usize,
        before: usize,
        fits: Fits<'_>,
        effort: Effort<'_>,
    ) -> Option<Range<usize>> {
        // No match that starts further on is of use.
        let mut end = self.range.end;
        if self.regex.stays_in_line() && before < end {
            let next_line = self.text.byte_to_line(before) + 1;
            end = end.min(self.text.line_to_byte(next_line));
        }
        if from > end {
            return None;
        }
        let mut last = None;
        self.scan(
            &self.pieces(from..end, true),
            effort,
            &|matches, _| {
                let ahead = matches.take_while(|found| found.start < before);
                ahead.filter(fits).last().into_iter().collect()
            },
            &mut |mut part| {
                last = part.matches.pop();
                last.is_none()
            },
        );
        last
    }

    /// The new text of every match but those of `excluded`, which are in the
    /// order of the text.
    pub(crate) fn replaced(
        &self,
        replacement: &Replacement,
        excluded: &[Range<usize>],
        effort: Effort<'_>,
    ) -> Replacements {
        let key = |range: &Range<usize>| (range.start, range.end);
        let mut all = Replacements::default();
        self.scan(
            &self.pieces(self.range.clone(), false),
            effort,
            &|matches, haystack| {
                let mut cache = self.regex.cache();
                let mut part = Part::default();
                for found in matches {
                    if excluded.binary_search_by_key(&key(&found), key).is_err() {
                        part.replaced.push(found.clone(), |out| {
                            replacement.write(&self.regex, &mut cache, haystack, &found, out);
                        });
                    }
                }
                part
            },
            &mut |part| {
                all.append(part.replaced);
                true
            },
        );
        all
    }

    /// `range` in pieces.
    fn pieces(&self, range: Range<usize>, backwards: bool) -> Pieces {
        let count = if self.regex.stays_in_line() {
            range.len().div_ceil(PIECE).max(1)
        } else {
            1
        };
        Pieces {
            range,
            count,
            backwards,
        }
    }

    /// Where piece `index` of `pieces` begins and the one before it ends. A
    /// line that is longer than a piece is all in one, and those that would
    /// begin in it are empty.
    fn cut(&self, pieces: &Pieces, index: usize) -> usize {
        let Range { start, end } = pieces.range;
        if index == 0 {
            return start;
        }
        if index == pieces.count {
            return end;
        }
        let at = self.text.floor_char_boundary(start + index * PIECE);
        let line = self.text.byte_to_line(at);
        self.text.line_to_byte(line).max(start)
    }

    /// Goes through `pieces`. A thread gives its matches in a piece to `look`,
    /// and `take` gets what comes of it, a piece after the other, until it
    /// says that it needs no more.
    fn scan(
        &self,
        pieces: &Pieces,
        effort: Effort<'_>,
        look: &(dyn Fn(Matches<'_>, &Haystack<'_>) -> Part + Sync),
        take: &mut dyn FnMut(Part) -> bool,
    ) {
        let enough = AtomicBool::new(false);
        let stops = [effort.stop, &enough];
        let is_stopped = || stops.iter().any(|stop| stop.load(Ordering::Relaxed));
        let look_at = |cache: &mut Cache, turn: usize| {
            let last = pieces.count - 1;
            let index = if pieces.backwards { last - turn } else { turn };
            let piece = self.cut(pieces, index)..self.cut(pieces, index + 1);
            let haystack = Haystack::around(&self.text, piece.clone(), &stops);
            let found = self.regex.find_iter_in(cache, &haystack, piece.clone());
            // An empty match at the end of a piece is the first of the next.
            let mut matches = found.filter(|found| {
                (index == last || found.start < piece.end) && counts(&self.text, found, &self.range)
            });
            look(&mut matches, &haystack)
        };
        // Often the first piece is enough.
        let mut cache = self.regex.cache();
        if !take(look_at(&mut cache, 0)) {
            return;
        }
        let threads = effort.threads.min(pieces.count - 1);
        if threads <= 1 {
            for turn in 1..pieces.count {
                if is_stopped() || !take(look_at(&mut cache, turn)) {
                    return;
                }
            }
            return;
        }
        let next = AtomicUsize::new(1);
        let (tell, told) = mpsc::channel();
        thread::scope(|scope| {
            for _ in 0..threads {
                let tell = tell.clone();
                let (next, look_at, is_stopped) = (&next, &look_at, &is_stopped);
                scope.spawn(move || {
                    let mut cache = self.regex.cache();
                    loop {
                        let turn = next.fetch_add(1, Ordering::Relaxed);
                        if turn >= pieces.count || is_stopped() {
                            break;
                        }
                        // Nobody listens once it is enough.
                        let _ = tell.send((turn, look_at(&mut cache, turn)));
                    }
                });
            }
            drop(tell);
            // What a thread that is ahead found waits for its turn.
            let mut early: Vec<Option<Part>> = Vec::new();
            early.resize_with(pieces.count, || None);
            let mut turn = 1;
            for (index, part) in told {
                early[index] = Some(part);
                while let Some(part) = early.get_mut(turn).and_then(Option::take) {
                    turn += 1;
                    if !take(part) {
                        enough.store(true, Ordering::Relaxed);
                        return;
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::thread;
    use std::time::Instant;

    use super::{Effort, PIECE, Sought, counts, match_right_at};
    use crate::regex::{Haystack, Options, Regex, Replacement};
    use crate::replacements::Replacements;
    use crate::rope::Rope;
    use crate::testing::{LONGEST, Random};

    const PIECES: &[&str] = &[
        "a",
        "ab",
        "abba",
        " ",
        "\n",
        "\n",
        "\r\n",
        "\r",
        "\u{E4}",
        "\u{1F600}",
        "b b",
        "xxxxxxxxxxxxxxxx",
    ];
    /// The last ones can reach over the end of a line.
    const PATTERNS: &[&str] = &[
        "a",
        "ab",
        "b+",
        "^",
        "$",
        "^a|b$",
        ".*",
        "\\w*",
        "\\w+$",
        "x*",
        "a|",
        "\\b",
        "\\B",
        "\\bb",
        "\\r",
        "\\Aa",
        "b\\z",
        "(a)(b)?",
        "[^\\n]+",
        "[^\\S\\n]+",
        "\\s",
        "\\s*",
        "a\\n",
        "[^b]+",
        "(?s).{30}",
        "b\\n^",
    ];

    /// Nothing stops these searches.
    fn never() -> AtomicBool {
        AtomicBool::new(false)
    }

    fn effort(threads: usize, stop: &AtomicBool) -> Effort<'_> {
        Effort { threads, stop }
    }

    /// What the engine finds in `range` from `from` on, in one go.
    fn plain(sought: &Sought, from: usize) -> Vec<Range<usize>> {
        let whole = sought.text.to_string();
        let haystack = Haystack::new(&whole);
        let regex = &sought.regex;
        regex
            .find_iter_in(&mut regex.cache(), &haystack, from..sought.range.end)
            .filter(|found| counts(&sought.text, found, &sought.range))
            .collect()
    }

    /// `text` with the new texts of `all` in their places.
    fn applied(all: &Replacements, text: &str) -> String {
        let mut out = String::new();
        all.apply(text, &mut out);
        out
    }

    #[test]
    fn the_pieces_have_the_matches_of_the_whole() {
        let mut random = Random(0x9C_5EA6_C41E_0001);
        let stop = never();
        let mut in_pieces = 0;
        for round in 0..600 {
            let text: String = (0..random.below(60)).map(|_| random.pick(PIECES)).collect();
            let rope = Rope::from(text.as_str());
            let place = |random: &mut Random| {
                let at = random.below(text.len() + 1);
                rope.floor_char_boundary(at)
            };
            let range = if round % 3 == 0 {
                let (one, other) = (place(&mut random), place(&mut random));
                one.min(other)..one.max(other)
            } else {
                0..text.len()
            };
            let pattern = random.pick(PATTERNS);
            let regex = Arc::new(Regex::new(pattern).expect("a valid pattern"));
            let stays = regex.stays_in_line();
            let sought = Sought {
                regex,
                text: rope.clone(),
                range: range.clone(),
            };
            let label = format!("{pattern:?} in {range:?} of {text:?}");
            let whole = plain(&sought, range.start);
            in_pieces += usize::from(stays && range.len() > 2 * PIECE && whole.len() > 2);
            for threads in [1, 3] {
                let effort = effort(threads, &stop);
                let all = sought.first(usize::MAX - 1, effort);
                assert_eq!(all, (whole.clone(), false), "{label}");
                let most = random.below(4);
                let (some, more) = sought.first(most, effort);
                assert_eq!(some, whole[..most.min(whole.len())], "{most} {label}");
                assert_eq!(more, whole.len() > most, "{most} {label}");
                // From a line or from the end of a match on.
                let at = place(&mut random);
                let line = rope.line_to_byte(rope.byte_to_line(at));
                let from = if random.below(2) == 0 || whole.is_empty() {
                    line.clamp(range.start, range.end)
                } else {
                    whole[random.below(whole.len())].end
                };
                let rest = plain(&sought, from);
                let fits = |found: &Range<usize>| found.start != at;
                let next = rest.iter().find(|&found| found.start >= at && fits(found));
                assert_eq!(
                    sought
                        .next(from, &|found| found.start >= at && fits(found), effort)
                        .as_ref(),
                    next,
                    "next from {from} at {at}: {label}"
                );
                for before in [at, usize::MAX] {
                    let mut ahead = rest.iter().rev();
                    let last = ahead.find(|&found| found.start < before && fits(found));
                    assert_eq!(
                        sought.last(from, before, &fits, effort).as_ref(),
                        last,
                        "last from {from} before {before}: {label}"
                    );
                }
            }
        }
        assert!(in_pieces > 100, "{in_pieces} texts with matches in pieces");
    }

    #[test]
    fn the_new_texts_of_all_pieces_come_together() {
        let mut random = Random(0x9C_5EA6_C41E_0002);
        let stop = never();
        for _ in 0..300 {
            let text: String = (0..random.below(60)).map(|_| random.pick(PIECES)).collect();
            let pattern = random.pick(&["a", "(b)(b)?", "\\w+", "$", "x*", "\\s", "\u{E4}|^"]);
            let regex = Arc::new(Regex::new(pattern).expect("a valid pattern"));
            let replacement = Replacement::parse("<$0>", &regex, "\n").expect("a valid text");
            let sought = Sought {
                regex,
                text: Rope::from(text.as_str()),
                range: 0..text.len(),
            };
            let whole = plain(&sought, 0);
            let mut excluded = whole.clone();
            excluded.retain(|_| random.below(5) == 0);
            // Written out by hand: each match between its brackets.
            let mut expected = String::new();
            let mut last = 0;
            for found in whole.iter().filter(|found| !excluded.contains(found)) {
                expected.push_str(&text[last..found.start]);
                expected.push('<');
                expected.push_str(&text[found.clone()]);
                expected.push('>');
                last = found.end;
            }
            expected.push_str(&text[last..]);
            for threads in [1, 3] {
                let all = sought.replaced(&replacement, &excluded, effort(threads, &stop));
                assert_eq!(all.len(), whole.len() - excluded.len());
                assert_eq!(applied(&all, &text), expected, "{pattern:?} in {text:?}");
            }
        }
    }

    #[test]
    fn a_search_looks_no_further_than_it_needs() {
        // Each line is a piece; those from the fourth on have a match.
        let empty = format!("{}\n", ".".repeat(PIECE - 1));
        let full = format!("match{}\n", ".".repeat(PIECE - 6));
        let text = format!("{}{}", empty.repeat(3), full.repeat(200));
        let regex = Arc::new(Regex::new("match").expect("a valid pattern"));
        let sought = Sought {
            regex,
            text: Rope::from(text.as_str()),
            range: 0..text.len(),
        };
        let stop = AtomicBool::new(false);
        let looked_at = AtomicUsize::new(0);
        let fits = |_: &Range<usize>| {
            looked_at.fetch_add(1, Ordering::Relaxed);
            true
        };
        let (at, end) = (3 * PIECE, 202 * PIECE);
        assert_eq!(sought.next(0, &fits, effort(1, &stop)), Some(at..at + 5));
        assert_eq!(looked_at.swap(0, Ordering::Relaxed), 1);
        let last = sought.last(0, usize::MAX, &fits, effort(1, &stop));
        assert_eq!(last, Some(end..end + 5));
        assert_eq!(looked_at.load(Ordering::Relaxed), 1);
        // Threads that are ahead have a match, too, but not the first one.
        for _ in 0..50 {
            assert_eq!(sought.next(0, &fits, effort(4, &stop)), Some(at..at + 5));
        }
        // One that is stopped finds nothing.
        stop.store(true, Ordering::Relaxed);
        for threads in [1, 4] {
            assert_eq!(sought.next(0, &fits, effort(threads, &stop)), None);
            assert_eq!(sought.first(10, effort(threads, &stop)), (vec![], false));
        }
    }

    #[test]
    fn no_other_piece_begins_once_it_is_enough() {
        let sought = Sought {
            regex: Arc::new(Regex::new("a").expect("a valid pattern")),
            text: Rope::from("a\n".repeat(PIECE * 50).as_str()),
            range: 0..PIECE * 100,
        };
        let pieces = sought.pieces(sought.range.clone(), false);
        assert_eq!(pieces.count, 100);
        let stop = AtomicBool::new(false);
        let begun = AtomicUsize::new(0);
        // The two pieces that are needed are there at once, all others only
        // once somebody says that it is enough.
        let (threads, needed) = (4, 2);
        let mut taken = 0;
        sought.scan(
            &pieces,
            effort(threads, &stop),
            &|matches, haystack| {
                begun.fetch_add(1, Ordering::Relaxed);
                let found: Vec<_> = matches.collect();
                let first = found.first().map_or(0, |first: &Range<usize>| first.start);
                let until = Instant::now() + LONGEST;
                while first >= needed * PIECE && !haystack.stopped() {
                    assert!(Instant::now() < until, "nobody said that it is enough");
                    thread::yield_now();
                }
                found.into_iter().collect()
            },
            &mut |_| {
                taken += 1;
                taken < needed
            },
        );
        assert_eq!(taken, needed);
        let count = begun.swap(0, Ordering::Relaxed);
        assert!(count <= needed + threads, "{count} pieces were begun");
        // After a stop from outside only the first piece is still looked at.
        stop.store(true, Ordering::Relaxed);
        for threads in [1, 4] {
            sought.scan(
                &pieces,
                effort(threads, &stop),
                &|matches, _| {
                    begun.fetch_add(1, Ordering::Relaxed);
                    matches.collect()
                },
                &mut |_| true,
            );
            assert_eq!(begun.swap(0, Ordering::Relaxed), 1);
        }
    }

    #[test]
    fn an_empty_match_counts_only_where_the_cursor_can_stand() {
        let text = Rope::from("a\r\nb\nc");
        let at = |at: usize, range: Range<usize>| counts(&text, &(at..at), &range);
        // Everywhere but between the two characters of the CRLF.
        let all: Vec<usize> = (0..=6).filter(|&place| at(place, 0..6)).collect();
        assert_eq!(all, [0, 1, 3, 4, 5, 6]);
        // Two selected lines do not mean the start of the third one, but a
        // scope that has nothing else means just that.
        assert!(!at(5, 0..5) && at(5, 5..5) && at(5, 0..6));
        assert!(at(4, 0..4));
        // What has a character counts, whatever it ends with.
        assert!(counts(&text, &(4..5), &(0..5)));
    }

    #[test]
    fn a_place_is_a_match_only_within_the_range() {
        let text = Rope::from("ab ab ab");
        let regex = Regex::new("ab").expect("a valid pattern");
        let at = |place, range| match_right_at(&regex, &mut regex.cache(), &text, &place, &range);
        assert_eq!(at(3..5, 0..8), Some(3..5));
        // Where it starts is what counts.
        assert_eq!(at(3..3, 0..8), Some(3..5));
        assert_eq!(at(4..5, 0..8), None);
        assert_eq!(at(0..2, 0..2), Some(0..2));
        // One before the range, one behind it, one over its end.
        assert_eq!(at(0..2, 3..8), None);
        assert_eq!(at(6..8, 0..5), None);
        assert_eq!(at(3..5, 0..4), None);
    }

    #[test]
    fn a_line_longer_than_a_piece_is_searched_in_one() {
        let long = "ab ".repeat(PIECE);
        let text = format!("ab\n{long}\nab");
        let regex = Regex::with_options("ab", Options::default()).expect("a valid pattern");
        let sought = Sought {
            regex: Arc::new(regex),
            text: Rope::from(text.as_str()),
            range: 0..text.len(),
        };
        let stop = never();
        for threads in [1, 4] {
            let (all, more) = sought.first(usize::MAX - 1, effort(threads, &stop));
            assert_eq!((all.len(), more), (PIECE + 2, false));
            let last = sought.last(0, text.len() - 2, &|_| true, effort(threads, &stop));
            assert_eq!(last, Some(text.len() - 6..text.len() - 4));
        }
    }
}
