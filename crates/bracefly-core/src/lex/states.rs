//! The states at the starts of a text's lines, kept over its edits.
//!
//! An edit makes the states of its lines unknown. Those behind it stay where
//! they are, and hold again as soon as lexing meets the first of them with
//! the same state. An action at many cursors makes many edits, from the end
//! of the text to its start; the lines that come and go with them are put in
//! and taken out at once when lexing goes on, because each time the states
//! of all lines behind them move.

/// Marks a state that need not follow from the line before it, because that
/// line or its state has changed. The states after it follow from each other
/// up to the next mark.
const APART: u32 = 1 << 31;
/// Stands for the state of a new line.
const UNKNOWN: u32 = u32::MAX;

/// The largest number that a state can have.
pub(super) const MOST: u32 = APART - 2;

/// The numbers of the states at the starts of the lines.
#[derive(Clone, Debug, Default)]
pub(super) struct LineStates {
    /// Four bytes a line, up to the last line that was ever lexed. The edits
    /// of `late` are missing in it.
    states: Vec<u32>,
    /// How many lines have a state, with the edits of `late`.
    count: usize,
    /// How many of the first states are right.
    valid: usize,
    /// From this line on no state is marked.
    unmarked: usize,
    /// The edits that still have to put lines in or take some out, from the
    /// last one in the text to the first.
    late: Vec<Late>,
    /// How many lines the text had after the last edit.
    lines: usize,
}

/// An edit that is still to be carried out: the states from `start` to `end`
/// give way to `unknown` unknown ones. The edits before it in the list lie
/// behind it, so that these are places in the states as they are.
#[derive(Clone, Copy, Debug)]
struct Late {
    start: usize,
    end: usize,
    unknown: usize,
}

impl LineStates {
    /// How many lines, from the first on, have a state that is right.
    pub(super) const fn valid(&self) -> usize {
        self.valid
    }

    /// The number of the state at the start of `line`, if it is right.
    pub(super) fn get(&self, line: usize) -> Option<u32> {
        (line < self.valid).then(|| self.states[line])
    }

    /// Forgets the states after the first `count` ones that are right.
    pub(super) fn forget_from(&mut self, count: usize) {
        self.valid = self.valid.min(count);
        self.truncate(self.valid);
    }

    /// Keeps the first `count` states, which no edit that is late lies in.
    fn truncate(&mut self, count: usize) {
        self.states.truncate(count);
        self.count = count;
        self.unmarked = self.unmarked.min(count);
        self.late.clear();
    }

    /// Takes note of an edit of line `first`, which has become the lines
    /// `first` to `last`; the text had `old_lines` lines before and has
    /// `lines` now. The state of line `first` stays.
    pub(super) fn edited(&mut self, first: usize, last: usize, old_lines: usize, lines: usize) {
        if self.lines != old_lines {
            // It was not told of all edits.
            self.forget_from(old_lines);
        }
        self.lines = lines;
        self.valid = self.valid.min(first + 1);
        let mut edit = Late {
            start: first + 1,
            // The line behind the edit.
            end: last + 1 + old_lines - lines,
            unknown: last - first,
        };
        if edit.start >= self.count {
            return;
        }
        if self.late.last().is_some_and(|late| late.start < edit.start) {
            self.catch_up();
        }
        if edit.end >= self.count {
            // Nothing is known behind it.
            self.truncate(edit.start);
            return;
        }
        let (gone, behind) = (edit.end - edit.start, edit.start + edit.unknown);
        self.unmarked = if edit.end < self.unmarked {
            self.unmarked - gone + edit.unknown
        } else {
            behind + 1
        };
        self.count = self.count - gone + edit.unknown;
        // Where it reaches into the lines of one that is late, both are one.
        while let Some(late) = self.late.pop_if(|late| late.start < edit.end) {
            let behind = late.start + late.unknown;
            if edit.end <= behind {
                edit.unknown += behind - edit.end;
                edit.end = late.end;
            } else {
                edit.end = edit.end - behind + late.end;
            }
        }
        self.states[edit.end] |= APART;
        if edit.end - edit.start == edit.unknown {
            self.states[edit.start..edit.end].fill(UNKNOWN);
        } else {
            self.late.push(edit);
        }
    }

    /// Carries out the edits that are late.
    fn catch_up(&mut self) {
        let late = std::mem::take(&mut self.late);
        if let [edit] = late[..] {
            let unknown = std::iter::repeat_n(UNKNOWN, edit.unknown);
            self.states.splice(edit.start..edit.end, unknown);
        } else if !late.is_empty() {
            let mut states = Vec::with_capacity(self.count);
            let mut next = 0;
            for edit in late.into_iter().rev() {
                states.extend_from_slice(&self.states[next..edit.start]);
                states.extend(std::iter::repeat_n(UNKNOWN, edit.unknown));
                next = edit.end;
            }
            states.extend_from_slice(&self.states[next..]);
            self.states = states;
        }
    }

    /// Makes ready to go on lexing a text of `lines` lines, of which the
    /// first starts in state 0.
    pub(super) fn begin(&mut self, lines: usize) {
        if self.lines != lines {
            self.forget_from(lines);
            self.lines = lines;
        }
        if self.valid == 0 {
            self.states.reserve_exact(lines);
            self.states.push(0);
            (self.count, self.valid) = (1, 1);
        }
    }

    /// Takes `number` for the state of the first line without a right one;
    /// if it is the one from before the edits, those after it are right as
    /// well.
    pub(super) fn push(&mut self, number: u32) {
        self.catch_up();
        let next = self.valid;
        self.valid += 1;
        let Some(state) = self.states.get_mut(next) else {
            self.states.push(number);
            self.count = self.states.len();
            return;
        };
        let holds = *state & !APART == number;
        *state = number;
        if holds {
            let marked = self.states.get(self.valid..self.unmarked);
            let mark = marked.and_then(|states| states.iter().position(|state| *state >= APART));
            if let Some(at) = mark {
                self.valid += at;
            } else {
                self.unmarked = self.unmarked.min(self.valid);
                self.valid = self.count;
            }
        } else if let Some(behind) = self.states.get_mut(self.valid) {
            *behind |= APART;
            self.unmarked = self.unmarked.max(self.valid + 1);
        }
    }

    /// The bytes they take.
    #[cfg(test)]
    pub(super) const fn bytes(&self) -> usize {
        self.states.capacity() * size_of::<u32>()
    }
}

#[cfg(test)]
mod tests {
    use super::LineStates;
    use crate::testing::Random;

    /// The lines of a text for which a line's number decides what follows: 0
    /// passes the state on, and another one is the state after it.
    struct Text {
        lines: Vec<u32>,
        states: LineStates,
        lexed: usize,
    }

    impl Text {
        fn new(lines: Vec<u32>) -> Self {
            Self {
                lines,
                states: LineStates::default(),
                lexed: 0,
            }
        }

        /// The lines from `first` on, `gone` of them, become `new`.
        fn edit(&mut self, first: usize, gone: usize, new: &[u32]) {
            let old_lines = self.lines.len();
            self.lines.splice(first..first + gone, new.iter().copied());
            let last = first + new.len() - 1;
            self.states.edited(first, last, old_lines, self.lines.len());
        }

        /// Makes the states known up to line `last`.
        fn prepare(&mut self, last: usize) {
            self.states.begin(self.lines.len());
            while self.states.valid() <= last {
                let line = self.states.valid() - 1;
                let state = self.states.get(line).expect("it is right");
                self.lexed += 1;
                self.states.push(match self.lines[line] {
                    0 => state,
                    number => number,
                });
            }
        }

        /// The states that are known are those that lexing from the first
        /// line on gives.
        fn check(&self) {
            let mut state = 0;
            for (line, number) in self.lines.iter().enumerate() {
                if let Some(known) = self.states.get(line) {
                    assert_eq!(known, state, "line {line} of {:?}", self.lines);
                }
                if *number > 0 {
                    state = *number;
                }
            }
            assert!(self.states.valid() <= self.lines.len());
        }
    }

    fn random_lines(random: &mut Random, count: usize) -> Vec<u32> {
        (0..count).map(|_| random.pick(&[0, 0, 0, 1, 2])).collect()
    }

    #[test]
    fn the_states_are_those_of_lexing_all_lines() {
        let mut random = Random(0x9C_57A7);
        let mut lexed = 0;
        for _ in 0..400 {
            let count = 1 + random.below(60);
            let mut text = Text::new(random_lines(&mut random, count));
            for _ in 0..12 {
                // Some edits from the last line to the first, as at several
                // cursors, or in any order.
                let is_in_order = random.below(3) > 0;
                let mut from = text.lines.len();
                for _ in 0..random.below(8) {
                    let below = if is_in_order { from } else { text.lines.len() };
                    let first = random.below(below.max(1));
                    from = first + random.below(2);
                    let gone = 1 + random.below(3).min(text.lines.len() - first - 1);
                    let count = [1, 1, 2, 4][random.below(4)];
                    let new = random_lines(&mut random, count);
                    text.edit(first, gone, &new);
                    text.check();
                    if random.below(6) == 0 {
                        let last = random.below(text.lines.len());
                        text.prepare(last);
                        assert!(text.states.valid() > last);
                        text.check();
                    }
                }
                if random.below(10) == 0 {
                    text.states.forget_from(random.below(40));
                }
                text.prepare(text.lines.len() - 1);
                assert_eq!(text.states.valid(), text.lines.len());
                text.check();
            }
            lexed += text.lexed;
        }
        assert!(lexed > 10_000, "only {lexed}");
    }

    #[test]
    fn edits_at_many_lines_make_only_these_lexed_again() {
        // A new line in every tenth one, twice, from the last to the first.
        let mut text = Text::new(vec![0; 10_000]);
        text.prepare(9_999);
        assert_eq!(text.lexed, 9_999);
        for new in [&[0, 0][..], &[0], &[0, 0, 0]] {
            text.lexed = 0;
            for line in (0..1_000).rev() {
                let first = line * text.lines.len() / 1_000;
                text.edit(first, 1, new);
                // A look at its line, as an action takes at each cursor,
                // moves nothing.
                text.prepare(first);
            }
            let late = if new.len() > 1 { 1_000 } else { 0 };
            assert_eq!((text.states.late.len(), text.lexed), (late, 0));
            let last = text.lines.len() - 1;
            text.prepare(last);
            assert_eq!(text.lexed, 1_000 * new.len());
            text.check();
        }
        // One after the other in the same place looks at no other line.
        for _ in 0..3 {
            text.edit(5_000, 1, &[0]);
            text.prepare(text.lines.len() - 1);
            assert!(text.states.unmarked <= 5_002);
        }
        // Another state goes on up to the next line that sets one.
        text.edit(20, 1, &[1]);
        text.edit(40, 1, &[2]);
        text.lexed = 0;
        text.prepare(30);
        assert_eq!((text.lexed, text.states.valid()), (10, 31));
        text.prepare(50);
        assert_eq!((text.lexed, text.states.valid()), (30, 51));
    }

    #[test]
    fn nothing_is_kept_for_lines_that_were_never_lexed() {
        let mut text = Text::new(vec![0; 1_000]);
        text.edit(5, 1, &[0, 0]);
        assert_eq!(text.states.bytes(), 0);
        text.prepare(10);
        assert_eq!((text.states.states.len(), text.lexed), (11, 10));
        text.edit(500, 1, &[0, 0]);
        text.edit(8, 1, &[1, 1]);
        assert_eq!((text.states.valid(), text.states.late.len()), (9, 1));
        // The last line that is known goes.
        text.edit(9, 3, &[2]);
        assert_eq!((text.states.states.len(), text.states.count), (10, 10));
        text.prepare(20);
        text.check();
        // Without a word of an edit, the rest is forgotten.
        text.lines.truncate(15);
        text.prepare(14);
        text.check();
        assert_eq!(text.states.states.len(), 15);
    }
}
