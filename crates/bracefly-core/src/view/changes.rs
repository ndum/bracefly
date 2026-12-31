//! The record of a text's latest changes. With it the places that others keep
//! in the text move along: the cursors of a window that was away, what the
//! search marks, and the places of Back and Forward.
//!
//! A place before a change stays, and one behind it moves by the difference.
//! Where text gave way to other text, a range is gone, and a cursor keeps its
//! distance from the start as far as the new text reaches. A change that
//! joins many places knows what stayed between them. Lines written anew, as
//! by Indent Lines, by an undo or by another program that changed the file,
//! are looked for among the new ones, and every place goes with its line; so
//! does one at the start of a line that whole new lines push down.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::history::{Change, Piece};
use crate::rope::Rope;

/// How many changes the record keeps from before the last edit.
const KEPT: usize = 4096;
/// How many pieces of lines written anew it keeps with them.
const PIECES: usize = 65_536;
/// After how many changes a place is due to move along, long before the
/// record no longer reaches back to it.
const BEHIND: u64 = 1024;
/// The most bytes, old and new ones, whose lines are looked for in one edit;
/// in a larger one each line is taken for the one with the same number.
pub(super) const LARGEST: usize = 4 * 1024 * 1024;

/// The most bytes whose lines are paired at all. In a still larger edit, as when
/// another program writes a large file anew, the pieces that stayed would take
/// more memory than the texts, and a place keeps its distance from the start.
const PAIRED: usize = 64 * 1024 * 1024;
/// The most lines of both texts together that are paired. Each takes a hundred bytes for that.
const LINES: usize = 2_000_000;

/// How often lines are looked for between those found before.
const ROUNDS: usize = 8;

/// What a place is to the text around it, which decides where it goes when
/// the text changes right there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Role {
    /// A cursor, which stays before what comes in at its place.
    Cursor,
    /// The start of a range: it belongs to the text behind it.
    Start,
    /// The end of a range: it belongs to the text before it.
    End,
}

/// One change of a text: at `at`, `removed` bytes gave way to `inserted`
/// bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Shift {
    at: usize,
    removed: usize,
    inserted: usize,
    /// What the new text kept, in the order of the old one.
    kept: Box<[Piece]>,
}

impl Shift {
    /// Where `position`, a `role` in the text before the change, lies after
    /// it.
    fn map(&self, position: usize, role: Role) -> usize {
        // A cursor at the start stays there, unless its line was written
        // anew or pushed down.
        let stays = match role {
            Role::Cursor => self.kept.first().is_none_or(|piece| piece.old > 0),
            Role::Start => false,
            Role::End => true,
        };
        if position < self.at || position == self.at && stays {
            return position;
        }
        let offset = position - self.at;
        // Right behind the change the text goes on, but for a cursor at the
        // end of what was kept there.
        let is_kept = |piece: &Piece| piece.old + piece.length == self.removed;
        let goes_on = match role {
            Role::Cursor => !self.kept.last().is_some_and(is_kept),
            Role::Start => true,
            Role::End => false,
        };
        if offset > self.removed || offset == self.removed && goes_on {
            return self.at + offset - self.removed + self.inserted;
        }
        let inside = match role {
            // In a gap between the pieces that are kept, a start goes to the
            // next one.
            Role::Start => {
                let next = self
                    .kept
                    .partition_point(|piece| piece.old + piece.length <= offset);
                self.kept.get(next).map_or(self.inserted, |piece| {
                    piece.new + offset.saturating_sub(piece.old)
                })
            }
            Role::Cursor if self.kept.is_empty() => offset.min(self.inserted),
            // A cursor goes to the end of the one before.
            Role::Cursor => {
                let next = self.kept.partition_point(|piece| piece.old <= offset);
                self.end_before(next, offset)
            }
            // So does an end, but right behind a gap it is behind what came
            // into it.
            Role::End => {
                let next = self.kept.partition_point(|piece| piece.old < offset);
                let is_behind = next == 0 || {
                    let before = self.kept[next - 1];
                    before.old + before.length < offset
                };
                match self.kept.get(next) {
                    Some(piece) if is_behind && piece.old == offset => piece.new,
                    None if is_behind && self.removed == offset => self.inserted,
                    _ => self.end_before(next, offset),
                }
            }
        };
        self.at + inside
    }

    /// Where `offset` lies in the piece before piece `next`, at most at its
    /// end.
    fn end_before(&self, next: usize, offset: usize) -> usize {
        next.checked_sub(1).map_or(0, |index| {
            let piece = self.kept[index];
            piece.new + (offset - piece.old).min(piece.length)
        })
    }
}

/// Where the number of the text begins in the numbers of its versions.
const TEXT: u32 = 40;

/// The changes of a text: how many there were, and the latest of them.
#[derive(Clone, Debug)]
pub(crate) struct Changes {
    count: u64,
    latest: VecDeque<Shift>,
    /// How many pieces the latest changes kept.
    pieces: usize,
    /// The count after the last change that wrote lines anew.
    rewritten: u64,
    /// How many bytes, old and new ones, the edit in hand wrote anew in
    /// lines.
    looked_at: usize,
}

impl Default for Changes {
    fn default() -> Self {
        // Every text counts from a number of its own, so that a version of
        // one text is never taken for one of another.
        static TEXTS: AtomicU64 = AtomicU64::new(1);
        Self {
            count: TEXTS.fetch_add(1, Ordering::Relaxed) << TEXT,
            latest: VecDeque::new(),
            pieces: 0,
            rewritten: 0,
            looked_at: 0,
        }
    }
}

impl Changes {
    /// A number that every change makes larger, which tells one version of
    /// the text from another.
    pub(super) const fn count(&self) -> u64 {
        self.count
    }

    /// The number of the text, which no other one of this run has.
    pub(super) const fn text(&self) -> u64 {
        self.count >> TEXT
    }

    /// An edit begins: what lies long before it leaves the record, which
    /// keeps the whole edit, however many changes it makes.
    pub(super) fn begin_edit(&mut self) {
        self.looked_at = 0;
        while self.latest.len() > KEPT || self.pieces > PIECES {
            let Some(oldest) = self.latest.pop_front() else {
                return;
            };
            self.pieces -= oldest.kept.len();
        }
    }

    /// Records that at `at` `removed` bytes gave way to `inserted` other
    /// ones.
    pub(super) fn push(&mut self, at: usize, removed: usize, inserted: usize) {
        self.push_keeping(at, removed, inserted, Box::default());
    }

    /// Records that at `at` the text `removed` gave way to `inserted`, which
    /// `text` has by now. Where both have several lines, the edit may have
    /// written the same ones anew; whole lines that came in at the start of a
    /// line pushed that one down.
    pub(super) fn push_text(&mut self, at: usize, removed: &str, inserted: &str, text: &Rope) {
        let is_whole = || {
            let starts = text.line_to_byte(text.byte_to_line(at)) == at;
            // The last line of a text can have no ending.
            starts && (removed.is_empty() || at + inserted.len() == text.len_bytes())
        };
        let are_lines = match (removed.contains('\n'), inserted.contains('\n')) {
            (true, true) => true,
            (false, false) => false,
            _ => is_whole(),
        };
        if are_lines {
            self.push_lines(at, removed, inserted);
        } else {
            self.push(at, removed.len(), inserted.len());
        }
    }

    /// Records that at `at`, the start of a line, the lines `removed` were
    /// written anew as `inserted`.
    pub(super) fn push_lines(&mut self, at: usize, removed: &str, inserted: &str) {
        self.looked_at += removed.len() + inserted.len();
        let kept = kept_lines(removed, inserted, self.looked_at);
        self.push_keeping(at, removed.len(), inserted.len(), kept);
    }

    /// Records `change`, or with `undo` that it was taken back; `text` is the
    /// one right after it.
    pub(super) fn record(&mut self, change: &Change, undo: bool, text: &Rope) {
        let (removed, inserted) = change.texts(undo);
        if change.kept.is_empty() {
            self.push_text(change.at, removed, inserted, text);
        } else {
            let turn = |piece: &Piece| if undo { piece.turned() } else { *piece };
            let kept = change.kept.iter().map(turn).collect();
            self.push_keeping(change.at, removed.len(), inserted.len(), kept);
        }
    }

    /// Records that at `at` `removed` bytes gave way to `inserted` ones, which
    /// `kept` pieces of them.
    pub(super) fn push_keeping(
        &mut self,
        at: usize,
        removed: usize,
        inserted: usize,
        kept: Box<[Piece]>,
    ) {
        self.count += 1;
        if !kept.is_empty() {
            self.pieces += kept.len();
            self.rewritten = self.count;
        }
        self.latest.push_back(Shift {
            at,
            removed,
            inserted,
            kept,
        });
    }

    /// Where `position`, a `role` in the text at version `since`, lies now;
    /// `None` when the record does not reach back so far.
    pub(super) fn map(&self, position: usize, since: u64, role: Role) -> Option<usize> {
        let missing = usize::try_from(self.count.checked_sub(since)?).ok()?;
        let known = self.latest.len().checked_sub(missing)?;
        let later = self.latest.iter().skip(known);
        Some(later.fold(position, |position, shift| shift.map(position, role)))
    }

    /// Whether a place noted at version `since` should move along now: the
    /// record may let go of what it needs with one of the next edits.
    pub(super) const fn is_due(&self, since: u64) -> bool {
        self.count.saturating_sub(since) > BEHIND || since < self.rewritten
    }
}

/// The length of the common start of `old` and `new`, ending on a
/// character boundary of both and not between a carriage return and its
/// line feed.
pub(super) fn common_start(old: &str, new: &str) -> usize {
    let mut length = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(left, right)| left == right)
        .count();
    while length > 0 && !(old.is_char_boundary(length) && new.is_char_boundary(length)) {
        length -= 1;
    }
    if length > 0 && old.as_bytes()[length - 1] == b'\r' {
        length -= 1;
    }
    length
}

/// The length of the common end of `old` and `new`, at most `limit` bytes,
/// starting on a character boundary of both and not between a carriage
/// return and its line feed.
pub(super) fn common_end(old: &str, new: &str, limit: usize) -> usize {
    let mut length = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take(limit)
        .take_while(|(left, right)| left == right)
        .count();
    while length > 0
        && !(old.is_char_boundary(old.len() - length) && new.is_char_boundary(new.len() - length))
    {
        length -= 1;
    }
    let is_split = |text: &str| text[..text.len() - length].ends_with('\r');
    if length > 0 && old.as_bytes()[old.len() - length] == b'\n' && (is_split(old) || is_split(new))
    {
        length -= 1;
    }
    length
}

/// What `inserted` kept of `removed`: the lines that are the same, and of
/// those that changed the start and the end. The lines are looked for when the
/// edit has written at most [`LARGEST`] bytes, `looked_at` with these; else
/// each is the one with the same number, up to [`PAIRED`].
pub(super) fn kept_lines<'a>(
    removed: &'a str,
    inserted: &'a str,
    looked_at: usize,
) -> Box<[Piece]> {
    let count = |text: &str| text.bytes().filter(|byte| *byte == b'\n').count();
    if looked_at > PAIRED || count(removed) + count(inserted) > LINES {
        return Box::default();
    }
    let lines = |text| str::split_inclusive(text, '\n').collect::<Vec<&str>>();
    let (old_lines, new_lines) = (lines(removed), lines(inserted));
    let mut starts = Vec::with_capacity(new_lines.len());
    let mut start = 0;
    for line in &new_lines {
        starts.push(start);
        start += line.len();
    }
    let partners = if looked_at <= LARGEST {
        // White space around a line does not make another one of it.
        let trimmed =
            |lines: &[&'a str]| -> Vec<&'a str> { lines.iter().map(|line| line.trim()).collect() };
        partners(&trimmed(&old_lines), &trimmed(&new_lines))
    } else {
        let numbers = 0..old_lines.len();
        numbers
            .map(|index| (index < new_lines.len()).then_some(index))
            .collect()
    };
    let mut pieces: Vec<Piece> = Vec::new();
    let mut keep = |old, new, length| Piece { old, new, length }.join(&mut pieces);
    let mut at = 0;
    for (old, became) in old_lines.iter().zip(partners) {
        if let Some(index) = became {
            let (start, mut new) = (starts[index], new_lines[index]);
            if !old.ends_with('\n') {
                // What the last line of a text got behind it is not its own.
                new = new.strip_suffix('\n').unwrap_or(new);
                new = new.strip_suffix('\r').unwrap_or(new);
            }
            let front = common_start(old, new);
            let back = common_end(old, new, old.len().min(new.len()) - front);
            // A changed line without a common start is held at its start.
            if front > 0 || back < old.len() {
                keep(at, start, front);
            }
            keep(at + old.len() - back, start + new.len() - back, back);
        }
        at += old.len();
    }
    if removed.ends_with('\n') || removed.is_empty() && inserted.ends_with('\n') {
        // The line behind them is still behind them.
        keep(removed.len(), inserted.len(), 0);
    }
    pieces.into()
}

/// Which line of a new text each line of an old one became.
struct Partners<'a> {
    old: Vec<&'a str>,
    new: Vec<&'a str>,
    /// The new line of each old one, as far as it is known.
    of: Vec<Option<usize>>,
    /// Whether a new line is one of these.
    is_taken: Vec<bool>,
}

impl<'a> Partners<'a> {
    fn join(&mut self, old: usize, new: usize) {
        self.of[old] = Some(new);
        self.is_taken[new] = true;
    }

    /// Joins what is right below a pair or the start of both texts, and then
    /// what is right above a pair or the end, where it is alike or, with
    /// `changed`, whatever it says.
    fn join_beside(&mut self, changed: bool) {
        let mut beside = Some(0);
        for index in 0..self.old.len() {
            self.join_free(index, beside, changed);
            beside = self.of[index].map(|place| place + 1);
        }
        let mut beside = self.new.len().checked_sub(1);
        for index in (0..self.old.len()).rev() {
            self.join_free(index, beside, changed);
            beside = self.of[index].and_then(|place| place.checked_sub(1));
        }
    }

    /// Joins the two when neither has a partner yet and they are alike or
    /// `changed`.
    fn join_free(&mut self, old: usize, new: Option<usize>, changed: bool) {
        if let Some(new) = new
            && self.of[old].is_none()
            && self.is_taken.get(new) == Some(&false)
            && (changed || self.old[old] == self.new[new])
        {
            self.join(old, new);
        }
    }

    /// Joins the lines whose text stands once in both texts between the same
    /// pairs; returns whether there were any.
    fn join_unique(&mut self) -> bool {
        // By the pair above and the text, how often it stands in the old
        // text and in the new one, and where last.
        let mut known: HashMap<(usize, &'a str), [(usize, usize); 2]> = HashMap::new();
        let mut note = |side: usize, lines: &[&'a str], pair: &dyn Fn(usize) -> Option<usize>| {
            let mut above = 0;
            for (index, line) in lines.iter().enumerate() {
                if let Some(place) = pair(index) {
                    above = place + 1;
                } else if !line.is_empty() {
                    let (count, last) = &mut known.entry((above, *line)).or_default()[side];
                    *count += 1;
                    *last = index;
                }
            }
        };
        note(0, &self.old, &|index| self.of[index]);
        note(1, &self.new, &|index| self.is_taken[index].then_some(index));
        let mut found = false;
        for places in known.into_values() {
            if let [(1, old), (1, new)] = places {
                self.join(old, new);
                found = true;
            }
        }
        found
    }

    /// Whether every line has the one with its number in it or stands in it,
    /// as after Comment Line.
    fn are_around(&self) -> bool {
        let is_around = |(old, new): (&&str, &&str)| {
            old.is_empty() == new.is_empty() && (old.contains(new) || new.contains(old))
        };
        self.old.len() == self.new.len() && self.old.iter().zip(&self.new).all(is_around)
    }
}

/// Which line of `new` each line of `old` became, `None` for one that is
/// gone: the line with the same text at the start and at the end of both, or
/// where it stands once in both, or once between two others; at last, a line
/// that changed is the one beside its neighbour's.
pub(super) fn partners(old: &[&str], new: &[&str]) -> Vec<Option<usize>> {
    let mut all = Partners {
        old: old.to_vec(),
        new: new.to_vec(),
        of: vec![None; old.len()],
        is_taken: vec![false; new.len()],
    };
    for round in 0..ROUNDS {
        all.join_beside(false);
        let found = all.join_unique();
        // A comment may say what another line said before.
        if round == 0 && all.of.contains(&None) && all.are_around() {
            return (0..old.len()).map(Some).collect();
        }
        if !found {
            break;
        }
    }
    all.join_beside(true);
    all.of
}

#[cfg(test)]
mod tests {
    use super::{Changes, KEPT, LARGEST, PAIRED, Role, Shift};
    use super::{common_end, common_start, kept_lines};
    use crate::replacements::tests::random_places;
    use crate::rope::Rope;
    use crate::testing::Random;

    #[test]
    fn the_common_parts_end_on_boundaries() {
        assert_eq!(common_start("abcX", "abcY"), 3);
        assert_eq!(common_start("\u{E4}b", "\u{E4}c"), 2);
        // Two characters that share their first byte.
        assert_eq!(common_start("\u{E9}", "\u{E8}"), 0);
        assert_eq!(common_start("a\r\nb", "a\rx"), 1);
        assert_eq!(common_end("Xabc", "Yabc", 4), 3);
        assert_eq!(common_end("aaa", "aaaa", 3), 3);
        assert_eq!(common_end("a\r\nb", "x\nb", 3), 1);
        assert_eq!(common_end("a\nb", "x\r\nb", 3), 1);
        assert_eq!(common_end("a\nb", "x\nb", 3), 2);
    }

    /// The change that turns `old` into `new` at byte 10 of a text, the start
    /// of a line.
    fn change(old: &str, new: &str) -> Shift {
        let mut changes = Changes::default();
        let text = Rope::from(&*format!("012345678\n{new}"));
        changes.push_text(10, old, new, &text);
        changes.latest.remove(0).expect("the change")
    }

    #[test]
    fn a_place_beside_a_change_stays_with_the_text_that_it_belongs_to() {
        let roles = [Role::Cursor, Role::Start, Role::End];
        for (old, new, places) in [
            // What comes in at a place is behind a cursor and the end of a
            // range, and before its start.
            (
                "",
                "new",
                [(9, [9, 9, 9]), (10, [10, 13, 10]), (11, [14; 3])],
            ),
            // A range whose text is gone is empty, and a cursor in it keeps
            // its distance as far as the new text reaches.
            ("one", "", [(10, [10; 3]), (12, [10; 3]), (13, [10; 3])]),
            (
                "three",
                "3",
                [(11, [11, 11, 10]), (14, [11, 11, 10]), (15, [11; 3])],
            ),
            (
                "3",
                "three",
                [(10, [10, 15, 10]), (11, [15; 3]), (12, [16; 3])],
            ),
        ] {
            let change = change(old, new);
            for (from, wanted) in places {
                let found = roles.map(|role| change.map(from, role));
                assert_eq!(found, wanted, "{from} in {old:?} to {new:?}");
            }
        }
    }

    /// Asserts that a cursor at the bar in `old` goes to the bar in `new`,
    /// and with `is_kept` that a range beside it goes there, too.
    fn goes(old: &str, new: &str, is_kept: bool) {
        let bar = |text: &str| text.find('|').expect("a bar");
        let (from, to) = (bar(old), bar(new));
        let change = change(&old.replace('|', ""), &new.replace('|', ""));
        assert_eq!(change.map(10 + from, Role::Cursor), 10 + to, "{old:?}");
        if is_kept {
            assert_eq!(change.map(10 + from, Role::Start), 10 + to, "{old:?}");
            assert_eq!(change.map(10 + from + 1, Role::End), 10 + to + 1, "{old:?}");
        }
    }

    #[test]
    fn a_place_goes_with_its_line_among_lines_written_anew() {
        for (old, new) in [
            // Indented, also at the start of the line, and back.
            ("one\ntw|o\nthree\n", "    one\n    tw|o\n    three\n"),
            ("one\n|two\n", "    one\n    |two\n"),
            ("    if a {\n        b|c\n    }\n", "if a {\n    b|c\n}\n"),
            ("one\ntw|o\n", "// one\n// tw|o\n"),
            // Commented where a comment has the text of another line.
            ("}\none\ntw|o\n// }\n", "// }\n// one\n// tw|o\n// // }\n"),
            ("// }\n// one\n// tw|o\n// // }\n", "}\none\ntw|o\n// }\n"),
            // Lines that are a part of each other, moved.
            ("a|b\nabc\n", "abc\na|b\n"),
            // Moved over an empty line.
            ("\non|e\n", "on|e\n\n"),
            ("one\r\ntw|o\r\n", "\tone\r\n\ttw|o\r\n"),
            // Moved below another line, and above it.
            ("one\ntw|o\nthree\n", "one\nthree\ntw|o\n"),
            ("one\ntwo\nth|ree\n", "th|ree\none\ntwo\n"),
            // Between two changes.
            ("a\nb\nc|d\ne\nf\n", "A\nb\nc|d\ne\nF\n"),
            ("a\nb\nc|d\ne\nf\n", "x\ny\na\nb\nc|d\ne\n"),
            // Lines that stand there more than once go with their neighbours.
            ("a {\n|}\nb {\n}\nc\n", "x\na {\n|}\nb {\n}\nc!\n"),
            ("a {\n}\nb {\n|}\nc\n", "x\na {\n}\nb {\n|}\nc!\n"),
            // Lines that stand twice are found between those that do not.
            ("a\nb\nc|c\nd\nx\nb\ncc\nd\n", "n\na\nc|c\nd\nx\nb\ncc\n"),
            // Also where they stand once more behind the next of those.
            (
                "a\np\nx|x\nq\nb\nr\nxx\ns\nc\n",
                "a\nm\nn\nx|x\no\nb\nt\nu\nxx\nv\nC\n",
            ),
            // Below what came in before them.
            ("a\n|}\n}\nb\nc\n", "a\nx\n|}\n}\nb\nC\n"),
            // So do those above and below what changed.
            ("}\n|}\n}\nx\n", "}\n|}\n}\ny\n"),
            ("x\n}\n|}\n}\n", "y\n}\n|}\n}\n"),
            ("x\n}\n|}\n}\n", "y\nz\n}\n|}\n}\n"),
            // The end of the last line, without a line ending.
            ("one\ntwo|", "    one\n    two|"),
            ("one\ntwo|", "one\ntwo|\nthree"),
            ("one\ntwo|", "one\r\ntwo|\r\nthree\r\n"),
            ("one\ntwo|", "two|\none"),
            ("one\ntw|o", "tw|o\none"),
        ] {
            goes(old, new, !old.ends_with('|'));
        }
    }

    #[test]
    fn whole_lines_that_come_in_push_a_line_down() {
        goes("|", "new\n|", false);
        goes("|", "one\r\ntwo\r\n|", false);
        // What is no whole line does not.
        goes("|", "|new", false);
        goes("|", "|one\ntwo", false);
        // Nor does a line that begins within another one.
        let mut changes = Changes::default();
        let since = changes.count();
        changes.push_text(3, "", "new\n", &Rope::from("012new\n3456789"));
        assert_eq!(changes.map(3, since, Role::Cursor), Some(3));
    }

    #[test]
    fn a_place_in_a_line_that_is_gone_stays_near() {
        for (old, new) in [
            // The line that took its place.
            ("one\ntw|o\nthree\n", "one\n|three\n"),
            // A line that changed at the end, in the middle and altogether.
            ("a\nlet on|e;\nb\n", "A\nlet |two;\nb\n"),
            ("a\nlet o|ne = 1;\nb\n", "A\nlet |a = 1;\nb\n"),
            ("a\non|e\nb\n", "A\n|xy\nb\n"),
            // Nothing is the same: the line with the same number.
            ("a\nb\n|c\nd\n", "1\n2\n|3\n4\n5\n"),
            // Past the last new line.
            ("a\nb\nc\n|d\n", "1\n2\n|"),
            // The end of a line that is another one altogether.
            ("a\none|\nb\n", "A\nxy|\nb\n"),
        ] {
            goes(old, new, false);
        }
    }

    #[test]
    fn a_range_of_whole_lines_keeps_out_what_comes_beside_it() {
        // The lines two and three.
        let change = change(
            "one\ntwo\nthree\nfour\n",
            "one\nnew\ntwo\nthree\nnew\nfour\n",
        );
        assert_eq!(change.map(14, Role::Start), 18);
        assert_eq!(change.map(24, Role::End), 28);
        // A range in a line that is gone is gone, too.
        let change = change_of_two();
        assert!(change.map(14, Role::Start) >= change.map(17, Role::End));
    }

    /// The change that takes the line two away and writes another one anew.
    fn change_of_two() -> Shift {
        change("one\ntwo\nthree\n", "ONE\nthree\n")
    }

    /// A text can have nothing but line feeds, and each of them is a line.
    #[test]
    fn an_edit_with_very_many_lines_pairs_none() {
        let lines = |count: usize| "\n".repeat(count);
        assert!(!kept_lines(&lines(1_000), &lines(1_001), 0).is_empty());
        let half = super::LINES / 2;
        assert!(kept_lines(&lines(half), &lines(half + 1), LARGEST + 1).is_empty());
    }

    #[test]
    fn in_a_large_edit_each_line_is_the_one_with_its_number() {
        // Together the texts are larger than what is looked at.
        let line = format!("{}\n", "0123456789".repeat(8));
        let old = line.repeat(LARGEST / 160);
        let new: String = old.lines().map(|line| format!("    {line}\n")).collect();
        assert!(old.len() + new.len() > LARGEST);
        let change = change(&old, &new);
        for (number, column) in [(0, 0), (1, 0), (9_000, 40), (20_000, 80)] {
            let from = 10 + number * line.len() + column;
            let to = 10 + number * (line.len() + 4) + 4 + column;
            for role in [Role::Cursor, Role::Start] {
                assert_eq!(change.map(from, role), to, "line {number}");
            }
        }
        // Past the end of the new text.
        let short = &new[..new.len() / 2];
        let change = super::tests::change(&old, short);
        assert_eq!(
            change.map(10 + old.len() - 5, Role::Cursor),
            10 + short.len()
        );
    }

    #[test]
    fn in_a_very_large_edit_a_place_keeps_its_distance_from_the_start() {
        let (old, new) = ("one\ntwo\n", "zero\none\ntwo\n");
        assert!(!kept_lines(old, new, PAIRED).is_empty());
        let change = Shift {
            at: 10,
            removed: old.len(),
            inserted: new.len(),
            kept: kept_lines(old, new, PAIRED + 1),
        };
        let places = [9, 10, 14, 17, 18, 20].map(|at| change.map(at, Role::Cursor));
        assert_eq!(places, [9, 10, 14, 17, 23, 25]);
        // As far as the new text reaches.
        let change = Shift {
            inserted: 3,
            ..change
        };
        let places = [12, 14, 17, 18].map(|at| change.map(at, Role::Cursor));
        assert_eq!(places, [12, 13, 13, 13]);
    }

    #[test]
    fn the_changes_of_one_edit_are_looked_at_up_to_a_bound() {
        // A little more than a quarter of what an edit has looked at.
        let rest = format!("{}\n", "x".repeat(999)).repeat(LARGEST / 4000 + 1);
        let old = format!("one\ntwo\nthree\n{rest}");
        let new = format!("three\none\ntwo\n{rest}");
        let mut changes = Changes::default();
        // Where the middle of the second line goes: with it, or to the line
        // with its number.
        let mut goes = || {
            changes.push_text(0, &old, &new, &Rope::new());
            let change = changes.latest.back().expect("the change");
            change.map(5, Role::Cursor)
        };
        assert_eq!([goes(), goes()], [11, 6]);
        // The next edit starts anew.
        changes.begin_edit();
        changes.push_text(0, &old, &new, &Rope::new());
        let change = changes.latest.back().expect("the change");
        assert_eq!(change.map(5, Role::Cursor), 11);
    }

    #[test]
    fn a_change_that_joins_places_moves_as_its_places_do() {
        let mut random = Random(0x7F7F_1234_5678_9ABC);
        for round in 0..600 {
            let pieces = random.below(30);
            let (text, all, new_text) = random_places(&mut random, pieces);
            let rope = Rope::from(&*text);
            if all.len() < 2 {
                continue;
            }
            let joined = all.change(0..all.len(), &rope);
            for undo in [false, true] {
                let (mut one, mut each) = (Changes::default(), Changes::default());
                let since = [one.count(), each.count()];
                one.record(&joined, undo, &rope);
                // The places one by one, from the last to the first, and
                // back in the other order.
                for index in 0..all.len() {
                    let index = if undo { index } else { all.len() - 1 - index };
                    let change = all.change(index..index + 1, &rope);
                    let (removed, inserted) = (change.removed.len(), change.inserted.len());
                    if undo {
                        each.push(change.at, inserted, removed);
                    } else {
                        each.push(change.at, removed, inserted);
                    }
                }
                let length = if undo { new_text.len() } else { text.len() };
                for at in 0..=length {
                    for role in [Role::Start, Role::End] {
                        let found = one.map(at, since[0], role);
                        let wanted = each.map(at, since[1], role);
                        assert_eq!(found, wanted, "round {round}, {at}, {role:?}");
                    }
                    // A cursor goes as those of the text's own window do.
                    if !undo {
                        let found = one.map(at, since[0], Role::Cursor);
                        assert_eq!(found, Some(all.moved(at)), "round {round}, {at}");
                    }
                }
            }
        }
    }

    /// Random lines, some of which stand there more than once, and what an
    /// edit made of them: lines indented, moved, taken away, added, changed.
    /// A place in a line that stands once in both texts goes with it, and
    /// every other place stays in the text.
    #[test]
    fn a_place_goes_with_its_line_through_random_changes() {
        for seed in 1..=400_u64 {
            let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let ending = random.pick(&["\n", "\r\n"]);
            let mut number = 0;
            let mut line = |random: &mut Random| {
                number += 1;
                match random.below(4) {
                    0 => random.pick(&["}", "", "else {", "\u{E4}\u{F6}"]).to_owned(),
                    _ => format!("let v{number} = \u{E9}{};", random.below(3)),
                }
            };
            let old: Vec<String> = (0..random.below(30)).map(|_| line(&mut random)).collect();
            let mut new = old.clone();
            for _ in 0..random.below(8) {
                let at = random.below(new.len() + 1);
                match random.below(5) {
                    0 => new.insert(at, line(&mut random)),
                    1 if at < new.len() => drop(new.remove(at)),
                    2 if at < new.len() => {
                        let line = new.remove(at);
                        new.insert(random.below(new.len() + 1), line);
                    }
                    3 if at < new.len() => new[at].push_str(" // more"),
                    _ => {
                        let to = (at + random.below(10)).min(new.len());
                        for line in &mut new[at..to] {
                            line.insert_str(0, "    ");
                        }
                    }
                }
            }
            let text = |lines: &[String]| -> String {
                lines.iter().map(|line| format!("{line}{ending}")).collect()
            };
            let (old_text, new_text) = (text(&old), text(&new));
            let change = change(&old_text, &new_text);
            let starts = |lines: &[String]| -> Vec<usize> {
                let mut start = 10;
                let mut next = |line: &String| {
                    let here = start + line.len() - line.trim_start().len();
                    start += line.len() + ending.len();
                    here
                };
                lines.iter().map(&mut next).collect()
            };
            let (from, to) = (starts(&old), starts(&new));
            let places = |lines: &[String], text: &str| -> Vec<usize> {
                let alike = |line: &String| line.trim() == text;
                (0..lines.len()).filter(|at| alike(&lines[*at])).collect()
            };
            for (index, line) in old.iter().enumerate() {
                let text = line.trim();
                if text.is_empty() || places(&old, text).len() > 1 {
                    continue;
                }
                let [place] = places(&new, text)[..] else {
                    continue;
                };
                for (offset, _) in text.char_indices() {
                    let place = to[place] + offset;
                    for role in [Role::Start, Role::Cursor] {
                        let found = change.map(from[index] + offset, role);
                        assert_eq!(found, place, "seed {seed}, {line:?}, {role:?}");
                    }
                    let end = change.map(from[index] + offset + 1, Role::End);
                    assert_eq!(end, place + 1, "seed {seed}, {line:?}");
                }
            }
            for at in 0..=old_text.len() {
                for role in [Role::Cursor, Role::Start, Role::End] {
                    let found = change.map(10 + at, role);
                    assert!((10..=10 + new_text.len()).contains(&found), "seed {seed}");
                }
            }
            // What lies behind keeps its distance from the end.
            let behind = change.map(10 + old_text.len() + 3, Role::Cursor);
            assert_eq!(behind, 10 + new_text.len() + 3);
        }
    }

    #[test]
    fn the_record_keeps_the_last_edit_and_what_came_shortly_before() {
        let mut changes = Changes::default();
        let start = changes.count();
        // An edit of more changes than are kept, each a byte at the start.
        changes.begin_edit();
        for _ in 0..KEPT + 10 {
            changes.push(0, 0, 1);
        }
        assert_eq!(changes.map(1, start, Role::Cursor), Some(KEPT + 11));
        // The next one lets go of what lies further back.
        changes.begin_edit();
        changes.push(0, 0, 1);
        assert_eq!(changes.map(1, start + 9, Role::Cursor), None);
        let far = changes.map(1, start + 10, Role::Cursor);
        assert_eq!(far, Some(KEPT + 2));
        // Lines written anew count for more.
        let lines = "}\nx\n".repeat(20_000);
        let since = changes.count();
        for part in 0..5 {
            changes.begin_edit();
            changes.push_text(0, &lines, &lines.replace('x', "y"), &Rope::new());
            let is_known = changes.map(1, since, Role::Cursor).is_some();
            assert_eq!(is_known, part < 4, "after {} edits", part + 1);
        }
    }

    #[test]
    fn a_place_is_due_after_many_changes_or_after_lines_written_anew() {
        let mut changes = Changes::default();
        let since = changes.count();
        for _ in 0..1024 {
            assert!(!changes.is_due(since));
            changes.push(0, 0, 1);
        }
        assert!(!changes.is_due(since));
        changes.push(0, 0, 1);
        assert!(changes.is_due(since));
        let now = changes.count();
        changes.push_text(0, "a\nb\n", "  a\n  b\n", &Rope::new());
        assert!(changes.is_due(now));
        assert!(!changes.is_due(changes.count()));
        // A place of the session is of no version, and never due.
        assert!(!changes.is_due(u64::MAX));
    }

    #[test]
    fn the_versions_of_two_texts_have_nothing_in_common() {
        let (one, mut other) = (Changes::default(), Changes::default());
        other.push(0, 0, 1);
        assert_eq!(one.map(5, other.count(), Role::Cursor), None);
        assert_eq!(other.map(5, one.count(), Role::Cursor), None);
    }
}
