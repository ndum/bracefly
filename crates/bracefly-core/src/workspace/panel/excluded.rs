//! The lines of a file that Replace leaves out. They are known by what the list
//! shows of them, so that they stay out when the same search runs again, also
//! over a text that somebody else has changed. When the editor itself changes
//! the text, they go where their matches go.

use std::collections::HashMap;

use crate::folder_search::Line;
use crate::replacements::Replacements;

/// A line that is left out.
#[derive(Clone, Debug)]
struct Mark {
    /// What the list shows of it.
    shown: String,
    /// Which one it is of the lines of the file that show the same, and how
    /// many there are.
    nth: usize,
    of: usize,
    /// Which of its matches the user left out, in order. A line that was
    /// joined with another one has more, and Undo parts them again.
    matches: Vec<usize>,
}

/// Which of the lines of a file show the same.
struct Alike<'a> {
    lines: &'a [Line],
    /// For each line which one it is of those that show the same.
    nth: Vec<usize>,
    /// How many lines show each text.
    counts: HashMap<&'a str, usize>,
}

impl<'a> Alike<'a> {
    fn among(lines: &'a [Line]) -> Self {
        let mut counts = HashMap::new();
        let nth = lines.iter().map(|line| {
            let count = counts.entry(line.shown.as_str()).or_insert(0);
            *count += 1;
            *count - 1
        });
        Self {
            nth: nth.collect(),
            lines,
            counts,
        }
    }

    /// The mark of `matches` of the line `index`.
    fn mark(&self, index: usize, matches: Vec<usize>) -> Mark {
        let shown = &self.lines[index].shown;
        Mark {
            shown: shown.clone(),
            nth: self.nth[index],
            of: self.counts[shown.as_str()],
            matches,
        }
    }
}

/// The lines of a file that are left out, those among them that the last
/// search found first and in their order. The others stay known: Undo can
/// bring them back.
#[derive(Clone, Debug, Default)]
pub(super) struct Marks(Vec<Mark>);

impl Marks {
    /// Leaves out the line `index` of `lines` with its matches from the byte
    /// `from` of the text on.
    pub(super) fn leave_out(&mut self, lines: &[Line], index: usize, from: usize) {
        let matches = &lines[index].matches;
        let first = matches.partition_point(|found| found.start < from);
        let left_out = (first..matches.len()).collect();
        self.0.push(Alike::among(lines).mark(index, left_out));
    }

    /// Takes the line `index` of `lines` in again.
    pub(super) fn take_in(&mut self, lines: &[Line], index: usize) {
        let mark = Alike::among(lines).mark(index, Vec::new());
        self.0
            .retain(|known| (known.nth, &known.shown) != (mark.nth, &mark.shown));
    }

    /// The places among `lines`, which a search found in the file, of those
    /// that are left out, in order. A mark stands for the same one of as many
    /// lines that show the same as before, or for all of them when their
    /// number changed, so that no line is replaced that was left out.
    pub(super) fn find(&mut self, lines: &[Line]) -> Vec<usize> {
        if self.0.is_empty() {
            return Vec::new();
        }
        let alike = Alike::among(lines);
        let (mut one, mut all) = (HashMap::new(), HashMap::new());
        for mark in &self.0 {
            let shown = mark.shown.as_str();
            if alike.counts.get(shown) == Some(&mark.of) {
                one.insert((shown, mark.nth), mark);
            } else {
                all.insert(shown, mark);
            }
        }
        let (mut found, mut marks) = (Vec::new(), Vec::new());
        for (index, line) in lines.iter().enumerate() {
            let shown = line.shown.as_str();
            let same = one.get(&(shown, alike.nth[index]));
            let Some(mark) = same.or_else(|| all.get(shown)) else {
                continue;
            };
            let mut matches = mark.matches.clone();
            matches.retain(|&at| at < line.matches.len());
            if matches.is_empty() {
                // It shows the same and has fewer matches than before.
                matches.extend(0..line.matches.len());
            }
            found.push(index);
            marks.push(alike.mark(index, matches));
        }
        let gone = |mark: &Mark| !alike.counts.contains_key(mark.shown.as_str());
        marks.extend(self.0.iter().filter(|mark| gone(mark)).cloned());
        self.0 = marks;
        found
    }

    /// The editor put new texts into `places` of the text whose lines with
    /// matches were `before`, and `after` are those of the text that it
    /// made: left out are the lines where the matches lie now that were left
    /// out.
    pub(super) fn follow(&mut self, before: &[Line], places: &Replacements, after: &[Line]) {
        let found = self.find(before);
        let gone = self.0.split_off(found.len());
        // Each match by its line and its place there.
        let matches: Vec<_> = after
            .iter()
            .enumerate()
            .flat_map(|(line, now)| {
                let matches = now.matches.iter().enumerate();
                matches.map(move |(at, found)| (line, at, found))
            })
            .collect();
        let mut left_out = Vec::new();
        let mut lost = Vec::new();
        for (mark, index) in std::mem::take(&mut self.0).into_iter().zip(found) {
            let known = left_out.len();
            for &at in &mark.matches {
                // New text can join a match, so what lies in the place of
                // the old one counts, wherever it starts.
                let place = places.moved_range(&before[index].matches[at]);
                let first = matches.partition_point(|(.., found)| {
                    found.end <= place.start && found.start < place.start
                });
                left_out.extend(
                    matches[first..]
                        .iter()
                        .take_while(|(.., found)| {
                            found.start <= place.start || found.start < place.end
                        })
                        .map(|&(line, at, _)| (line, at)),
                );
            }
            if left_out.len() == known {
                lost.push(mark);
            }
        }
        // The new texts can join several matches to one.
        left_out.dedup();
        let alike = Alike::among(after);
        self.0 = left_out
            .chunk_by(|(line, _), (other, _)| line == other)
            .map(|matches| {
                let (line, _) = matches[0];
                alike.mark(line, matches.iter().map(|&(_, at)| at).collect())
            })
            .collect();
        self.0.extend(lost);
        self.0.extend(gone);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use super::Marks;
    use crate::folder_search::{Line, Patterns, Query, Run};
    use crate::near::Followed;
    use crate::regex::{Options, Regex};
    use crate::replacements::Replacements;

    /// The lines of `text` with matches of `one`.
    fn lines(text: &str) -> Vec<Line> {
        lines_with("one", text)
    }

    /// The lines of `text` with matches of `pattern`.
    fn lines_with(pattern: &str, text: &str) -> Vec<Line> {
        let regex = Regex::with_options(pattern, Options::default());
        let run = Run::new(Query {
            root: PathBuf::new(),
            followed: Followed::default(),
            regex: regex.expect("a pattern"),
            patterns: Patterns::default(),
            include_ignored: false,
            unsaved: HashMap::new(),
        });
        run.lines_of(text)
    }

    #[test]
    fn a_line_taken_in_again_leaves_the_others_out_that_show_the_same() {
        let lines = lines("x one\ny one\nx one\nx one\n");
        let mut marks = Marks::default();
        for index in [3, 0, 2] {
            marks.leave_out(&lines, index, 0);
        }
        assert_eq!(marks.find(&lines), [0, 2, 3]);
        marks.take_in(&lines, 2);
        assert_eq!(marks.find(&lines), [0, 3]);
    }

    #[test]
    fn a_line_that_shows_the_same_with_fewer_matches_stays_out() {
        // The second match lies beyond what the list shows of the line.
        let start = format!("one {}", "x".repeat(3_000));
        let (two, one) = (lines(&format!("{start} one")), lines(&start));
        assert_eq!((two[0].matches.len(), one[0].matches.len()), (2, 1));
        assert_eq!(two[0].shown, one[0].shown);
        let mut marks = Marks::default();
        marks.leave_out(&two, 0, 1);
        assert_eq!(marks.find(&one), [0]);
        // It is the match that is left which goes along with a change.
        let mut places = Replacements::default();
        places.push(0..0, |out| out.push_str("one\none "));
        let after = lines(&format!("one\none {start}"));
        marks.follow(&one, &places, &after);
        assert_eq!(marks.find(&after), [1]);
    }

    #[test]
    fn matches_go_along_that_are_empty_or_joined_to_one() {
        for (pattern, text, index, (place, new)) in [
            // The end of the second line, which joins the first one.
            ("a\\n|$", "a\nb", 1, (0..2, "x")),
            // The two on a line, when the text between them goes.
            ("a+", "a a", 0, (1..2, "")),
        ] {
            let lines = |text| lines_with(pattern, text);
            let mut marks = Marks::default();
            marks.leave_out(&lines(text), index, 0);
            let mut places = Replacements::default();
            places.push(place, |out| out.push_str(new));
            let mut after = String::new();
            places.apply(text, &mut after);
            marks.follow(&lines(text), &places, &lines(&after));
            assert_eq!(marks.find(&lines(&after)), [0], "{after:?}");
            assert_eq!(marks.0[0].matches, [0]);
        }
    }

    #[test]
    fn a_line_that_a_change_took_away_is_left_out_when_it_is_back() {
        let text = "one\ntwo one\n";
        let mut marks = Marks::default();
        marks.leave_out(&lines(text), 1, 0);
        let mut places = Replacements::default();
        places.push(4..11, |out| out.push('2'));
        let after = "one\n2\n";
        marks.follow(&lines(text), &places, &lines(after));
        assert_eq!(marks.find(&lines(after)), []);
        marks.follow(&lines(after), &places.reversed(text), &lines(text));
        assert_eq!(marks.find(&lines(text)), [1]);
    }
}
