//! A window's own view of a text that other windows may show as well (a file
//! open in two windows has one text). The text, its history and its file are
//! shared; the cursors, the selection and the place of the window in the text
//! are each window's. They live in the view while one window uses it, and in
//! that window's tab otherwise. The cursors and the row at the top of a window
//! that was away move along with the changes another window made, as the
//! cursors of a text move along with its own edits.

use std::mem::swap;
use std::ops::Range;

use super::changes::Role;
use super::cursors::{Cloning, Cursor};
use super::extend::Step;
use super::followers::Closers;
use super::scroll::Beyond;
use super::{Drag, Gesture, Scroll, TextView};

/// What a window keeps of its view of a text while it does not use it.
#[derive(Clone, Debug, Default)]
pub(crate) struct ViewState {
    /// The count of the text's changes when the state was taken.
    version: u64,
    /// Whether long lines were wrapped then.
    wrapped: bool,
    scroll: Scroll,
    /// Where the row at the top starts, which moves along with the text.
    top: usize,
    cursor: usize,
    anchor: Option<usize>,
    goal_column: Option<usize>,
    stamp: u64,
    stamps: u64,
    others: Vec<Cursor>,
    drag: Option<Drag>,
    beyond: Option<Beyond>,
    gesture: Option<Gesture>,
    auto_closers: Closers,
    occurrence_words: bool,
    cloning: Option<Cloning>,
    selection_steps: Vec<Step>,
    mark: Option<Range<usize>>,
}

impl ViewState {
    /// The state of a view with its primary cursor at `cursor`, the selection
    /// from `anchor`, and the window at `scroll`, as a session keeps it. It
    /// comes from outside the text's record, so its positions are always
    /// settled onto places of the text.
    pub(crate) fn at(cursor: usize, anchor: Option<usize>, scroll: Scroll) -> Self {
        Self {
            version: u64::MAX,
            cursor,
            anchor,
            scroll,
            ..Self::default()
        }
    }
}

/// A place in a text that Back and Forward return to: the primary cursor with
/// the other end of its selection, as of a version of the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Spot {
    /// The count of the text's changes when the place was taken.
    version: u64,
    pub(super) cursor: usize,
    pub(super) anchor: Option<usize>,
    /// The line of the cursor, which finds the place again where the text's
    /// record does not reach back to it.
    line: usize,
}

impl Spot {
    /// The count of the text's changes that the place goes by.
    pub(crate) const fn version(&self) -> u64 {
        self.version
    }

    /// The line of the cursor, counted from zero.
    pub(crate) const fn line(&self) -> usize {
        self.line
    }
}

impl TextView {
    /// The other end of the primary cursor's selection, when it selects.
    pub(crate) fn selection_anchor(&self) -> Option<usize> {
        self.anchor.filter(|anchor| *anchor != self.cursor)
    }

    /// The place of the primary cursor now.
    pub(crate) fn spot(&self) -> Spot {
        Spot {
            version: self.changes.count(),
            cursor: self.cursor,
            anchor: self.selection_anchor(),
            line: self.text.byte_to_line(self.cursor),
        }
    }

    /// Whether the whole text is selected at `spot`, up to the cursor.
    pub(crate) fn is_all(&self, spot: &Spot) -> bool {
        spot.anchor == Some(0) && spot.cursor == self.text.len_bytes()
    }

    /// Moves `spot` along with the changes the text had since it was taken.
    /// Where the record does not reach back so far, or the place was taken in
    /// another text, as in the file before it closed, it stays where it was
    /// while that is on its line, and goes to the start of the line
    /// otherwise.
    pub(crate) fn follow(&self, spot: &mut Spot) {
        let since = spot.version;
        if since == self.changes.count() {
            return;
        }
        let moved = |position: usize| self.moved(position, since);
        if let Some(cursor) = moved(spot.cursor) {
            spot.cursor = cursor;
            spot.anchor = spot.anchor.and_then(moved);
        } else {
            let cursor = self.settle_strange(spot.cursor);
            if self.text.byte_to_line(cursor) == spot.line {
                spot.cursor = cursor;
                spot.anchor = spot.anchor.map(|anchor| self.settle_strange(anchor));
            } else {
                let last = self.text.len_lines().saturating_sub(1);
                spot.cursor = self.text.line_to_byte(spot.line.min(last));
                spot.anchor = None;
            }
        }
        spot.line = self.text.byte_to_line(spot.cursor);
        spot.version = self.changes.count();
    }

    /// Moves `spot` along when it is due: the record of the text's changes
    /// may soon no longer reach back to it.
    pub(crate) fn keep_spot(&self, spot: &mut Spot) {
        if self.changes.is_due(spot.version) {
            self.follow(spot);
        }
    }

    /// Moves the places of `state` along when they are due, as
    /// [`Self::keep_spot`] does.
    pub(crate) fn keep_state(&self, state: &mut ViewState) {
        if self.changes.is_due(state.version) {
            self.settle_state(state);
        }
    }

    /// Exchanges the view's cursors, selection, place and gestures with
    /// `state`. The positions of `state` first move along with the
    /// changes the text had since `state` was taken; afterwards `state`
    /// holds what the view had, as of now.
    pub(crate) fn swap_state(&mut self, state: &mut ViewState) {
        if state.version != self.changes.count() {
            self.settle_state(state);
        }
        let wraps = self.wraps();
        let rewrapped = std::mem::replace(&mut state.wrapped, wraps) != wraps;
        state.top = self.top_byte();
        // Every field by its name, so that none is forgotten.
        let ViewState {
            version: _,
            wrapped: _,
            scroll,
            top: _,
            cursor,
            anchor,
            goal_column,
            stamp,
            stamps,
            others,
            drag,
            beyond,
            gesture,
            auto_closers,
            occurrence_words,
            cloning,
            selection_steps,
            mark,
        } = state;
        swap(&mut self.scroll, scroll);
        swap(&mut self.cursor, cursor);
        swap(&mut self.anchor, anchor);
        swap(&mut self.goal_column, goal_column);
        swap(&mut self.stamp, stamp);
        swap(&mut self.stamps, stamps);
        swap(&mut self.others, others);
        swap(&mut self.drag, drag);
        swap(&mut self.beyond, beyond);
        swap(&mut self.gesture, gesture);
        swap(&mut self.auto_closers, auto_closers);
        swap(&mut self.occurrence_words, occurrence_words);
        swap(&mut self.cloning, cloning);
        swap(&mut self.selection_steps, selection_steps);
        swap(&mut self.mark, mark);
        // Cursors meet where the text between them is gone, now or while the
        // window was away.
        self.merge_cursors();
        if rewrapped {
            self.forget_goals();
        }
    }

    /// The primary cursor of `state` with the other end of its selection, and
    /// where its window stands, as of the text now, for the session.
    pub(crate) fn place_of(&self, state: &ViewState) -> (usize, Option<usize>, Scroll) {
        let mut state = state.clone();
        self.settle_state(&mut state);
        (state.cursor, state.anchor, state.scroll)
    }

    /// Where the cursors of `state` stand in the text now.
    pub(crate) fn cursors_of(&self, state: &ViewState) -> Vec<usize> {
        let others = state.others.iter().map(|other| other.cursor);
        std::iter::once(state.cursor)
            .chain(others)
            .map(|at| {
                self.moved(at, state.version)
                    .unwrap_or_else(|| self.settle_strange(at))
            })
            .collect()
    }

    /// Moves the positions of `state` along with the changes since it was
    /// taken, onto places where a cursor may stand.
    fn settle_state(&self, state: &mut ViewState) {
        let since = state.version;
        let at = |position: usize| -> usize {
            self.moved(position, since)
                .unwrap_or_else(|| self.settle_strange(position))
        };
        let mut top = self.top_of(&state.scroll);
        // A window at the top of the text stays there.
        if top > 0 {
            top = self.moved(state.top, since).unwrap_or(top);
            state.scroll.follow(&self.text, top);
        }
        state.top = top;
        state.cursor = at(state.cursor);
        state.anchor = state.anchor.map(at);
        for other in &mut state.others {
            other.cursor = at(other.cursor);
            other.anchor = other.anchor.map(at);
        }
        state.auto_closers.clear();
        // A gesture of the mouse or the keyboard does not survive another
        // window's change.
        state.drag = None;
        state.gesture = None;
        state.cloning = None;
        state.goal_column = None;
        state.version = self.changes.count();
    }

    /// Where the cursor at `position` of the text at version `since` stands
    /// now; `None` when the record does not reach back so far.
    pub(super) fn moved(&self, position: usize, since: u64) -> Option<usize> {
        self.moved_as(position, since, Role::Cursor)
    }

    /// The same of a place that is a `role` in the text.
    pub(super) fn moved_as(&self, position: usize, since: u64, role: Role) -> Option<usize> {
        let moved = self.changes.map(position, since, role)?;
        Some(self.settle(moved))
    }

    /// `position` moved into the text, onto a character boundary and off
    /// the line feed of a CRLF.
    fn settle(&self, position: usize) -> usize {
        let position = self.text.floor_char_boundary(position);
        if self.text.is_inside_crlf(position) {
            position - 1
        } else {
            position
        }
    }

    /// The same for a `position` of another text, such as the one that the file had when the
    /// editor ended: at the start of the grapheme cluster that it is in now.
    fn settle_strange(&self, position: usize) -> usize {
        let position = self.settle(position);
        if position == self.text.len_bytes() {
            return position;
        }
        self.previous_cluster(self.next_boundary(position))
    }
}

#[cfg(test)]
mod tests {
    use super::{Scroll, Spot, ViewState};
    use crate::rope::Rope;
    use crate::ui::App;
    use crate::view::TextView;

    /// Another program can have changed the file since the session was written, and so any
    /// number can stand there.
    #[test]
    fn a_place_from_elsewhere_is_never_within_a_character() {
        let emoji = "\u{1F469}\u{200D}\u{1F4BB}";
        let text = format!("a\r\n{emoji}e\u{301}\u{FC}\n\nb");
        let mut view = TextView::new(Rope::from(text.as_str()));
        let places: Vec<usize> = (0..=text.len() + 2)
            .map(|at| {
                view.swap_state(&mut ViewState::at(at, None, Scroll::default()));
                view.cursor
            })
            .collect();
        let mut expected = vec![0, 1, 1];
        expected.extend([3; 11]);
        expected.extend([14, 14, 14, 17, 17, 19, 20, 21, 22, 22, 22]);
        assert_eq!(places, expected);
        view.swap_state(&mut ViewState::at(7, Some(15), Scroll::default()));
        assert_eq!((view.cursor, view.anchor), (3, Some(14)));
        // One that Back returns to comes from the file before it closed.
        let mut spot = Spot {
            version: u64::MAX,
            cursor: 7,
            anchor: Some(15),
            line: 1,
        };
        view.follow(&mut spot);
        assert_eq!((spot.cursor, spot.anchor), (3, Some(14)));
    }

    #[test]
    fn a_window_that_was_away_finds_its_cursor_moved_with_the_text() {
        let mut view = TextView::new(Rope::from("one\ntwo\n"));
        // Window B leaves its cursor at "two".
        view.cursor = 4;
        let mut b = ViewState::default();
        view.swap_state(&mut b);
        assert_eq!(view.cursor, 0);
        // Window A, with the view's own state, inserts at the start.
        let viewport = crate::testing::viewport(160);
        view.cursor = 0;
        view.handle(
            &crate::ui::Event::Text("zero ".to_owned()),
            &viewport,
            &mut crate::testing::TestPlatform::default(),
        );
        assert_eq!(view.text.to_string(), "zero one\ntwo\n");
        // B comes back: its cursor moved with the insertion, A's is kept.
        view.swap_state(&mut b);
        assert_eq!(view.cursor, 9);
        view.swap_state(&mut b);
        assert_eq!(view.cursor, 5);
        // An undo in A moves B's cursor back.
        view.handle(
            &crate::ui::Event::Command(crate::ui::Command::Undo),
            &viewport,
            &mut crate::testing::TestPlatform::default(),
        );
        view.swap_state(&mut b);
        assert_eq!(view.cursor, 4);
        assert_eq!(b.cursor, 0);
    }

    /// A bracket around a selection comes in at its two ends, and a cursor that another
    /// window has in it stays between its letters.
    #[test]
    fn a_pair_around_a_selection_leaves_the_other_cursors_between_their_letters() {
        let mut view = TextView::new(Rope::from("a word b"));
        view.cursor = 4;
        let mut b = ViewState::default();
        view.swap_state(&mut b);
        (view.cursor, view.anchor) = (6, Some(2));
        view.handle(
            &crate::ui::Event::Text("(".to_owned()),
            &crate::testing::viewport(160),
            &mut crate::testing::TestPlatform::default(),
        );
        assert_eq!(view.text.to_string(), "a (word) b");
        assert_eq!((view.cursor, view.anchor), (7, Some(3)));
        view.swap_state(&mut b);
        assert_eq!(view.cursor, 5);
    }

    #[test]
    fn cursors_that_met_in_another_window_type_once() {
        let mut view = TextView::new(Rope::from("one\ntwo\nthree\nfour\n"));
        view.cursor = 5;
        view.add_cursor(9, None);
        let mut away = ViewState::default();
        view.swap_state(&mut away);
        // The other window takes out the lines of both.
        let viewport = crate::testing::viewport(160);
        let handle = |view: &mut TextView, event| {
            view.handle(
                &event,
                &viewport,
                &mut crate::testing::TestPlatform::default(),
            );
        };
        view.show_match(4..14, &viewport);
        handle(
            &mut view,
            crate::ui::Event::Command(crate::ui::Command::Cut),
        );
        assert_eq!(view.text.to_string(), "one\nfour\n");
        view.swap_state(&mut away);
        handle(&mut view, crate::ui::Event::Text("x".to_owned()));
        assert_eq!(view.text.to_string(), "one\nxfour\n");
    }

    /// Far behind, the places of a window that is away move along before it
    /// comes back. Cursors that met by that type once as well.
    #[test]
    fn cursors_that_met_long_ago_type_once() {
        let viewport = crate::testing::viewport(160);
        let handle = |view: &mut TextView, event| {
            let mut platform = crate::testing::TestPlatform::default();
            view.handle(&event, &viewport, &mut platform);
        };
        let text = |text: &str| crate::ui::Event::Text(text.to_owned());
        let mut view = TextView::new(Rope::from("\n\n"));
        view.add_cursor(1, None);
        view.add_cursor(2, None);
        let mut away = ViewState::default();
        view.swap_state(&mut away);
        view.show_match(0..2, &viewport);
        handle(&mut view, text("three"));
        while !view.changes.is_due(away.version) {
            handle(&mut view, text("a"));
        }
        view.keep_state(&mut away);
        assert_eq!(away.version, view.text_version());
        view.swap_state(&mut away);
        let before = view.text.len_bytes();
        let cursors = view.all_cursors().len();
        handle(&mut view, text("x"));
        assert_eq!(view.text.len_bytes(), before + cursors);
        let mut places: Vec<usize> = view.all_cursors().iter().map(|one| one.cursor).collect();
        places.dedup();
        assert_eq!(places.len(), cursors);
    }

    /// What Shrink Selection goes back to belongs to the window.
    #[test]
    fn another_window_leaves_the_steps_of_a_selection() {
        let viewport = crate::testing::viewport(160);
        let run = |view: &mut TextView, command| {
            let event = crate::ui::Event::Command(command);
            let mut platform = crate::testing::TestPlatform::default();
            view.handle(&event, &viewport, &mut platform);
        };
        let mut view = TextView::new(Rope::from("one (two three) four\n"));
        view.cursor = 6;
        for _ in 0..2 {
            run(&mut view, crate::ui::Command::ExtendSelection);
        }
        let longest = view.selected();
        let mut away = ViewState::default();
        view.swap_state(&mut away);
        view.cursor = 17;
        run(&mut view, crate::ui::Command::ExtendSelection);
        run(&mut view, crate::ui::Command::ShrinkSelection);
        run(&mut view, crate::ui::Command::ShrinkSelection);
        view.swap_state(&mut away);
        assert_eq!(view.selected(), longest);
        run(&mut view, crate::ui::Command::ShrinkSelection);
        assert_eq!(view.selected(), Some(5..8));
        run(&mut view, crate::ui::Command::ShrinkSelection);
        assert_eq!((view.selected(), view.cursor), (None, 6));
    }

    /// So does the mark that the key files of macOS set.
    #[test]
    fn each_window_has_a_mark_of_its_own() {
        let mut view = TextView::new(Rope::from("one two\n"));
        view.mark = Some(1..1);
        let mut away = ViewState::default();
        view.swap_state(&mut away);
        assert_eq!(view.mark, None);
        view.mark = Some(4..7);
        view.swap_state(&mut away);
        assert_eq!(view.mark, Some(1..1));
    }

    /// The steps of a window that was away belong to a text that is gone.
    #[test]
    fn a_change_in_another_window_ends_the_steps_of_a_selection() {
        let viewport = crate::testing::viewport(160);
        let send = |view: &mut TextView, event| {
            let mut platform = crate::testing::TestPlatform::default();
            view.handle(&event, &viewport, &mut platform)
        };
        let run = crate::ui::Event::Command;
        let mut view = TextView::new(Rope::from("one (two three) four\n"));
        view.cursor = 6;
        for _ in 0..2 {
            send(&mut view, run(crate::ui::Command::ExtendSelection));
        }
        let mut away = ViewState::default();
        view.swap_state(&mut away);
        view.cursor = 0;
        send(&mut view, crate::ui::Event::Text("zero ".to_owned()));
        view.swap_state(&mut away);
        let selected = view.selected();
        assert!(!send(&mut view, run(crate::ui::Command::ShrinkSelection)));
        assert_eq!(view.selected(), selected);
    }

    #[test]
    fn a_noted_place_follows_the_edits_and_else_keeps_its_line() {
        let viewport = crate::testing::viewport(160);
        let typed = |view: &mut TextView, at: usize, text: &str| {
            view.place_cursor(at, &viewport);
            view.handle(
                &crate::ui::Event::Text(text.to_owned()),
                &viewport,
                &mut crate::testing::TestPlatform::default(),
            );
        };
        let mut view = TextView::new(Rope::from("one\ntwo\nthree\n"));
        view.show_match(4..7, &viewport);
        let taken = view.spot();
        assert_eq!((taken.cursor, taken.anchor, taken.line()), (7, Some(4), 1));
        // What is typed before it moves it.
        typed(&mut view, 0, "zero ");
        let mut spot = taken;
        view.follow(&mut spot);
        assert_eq!((spot.cursor, spot.anchor, spot.line()), (12, Some(9), 1));
        assert_eq!(spot.version(), view.text_version());
        // The text of a file that closed and opened again knows nothing of
        // the place: it stays while it is on its line, and goes to the start
        // of the line otherwise.
        let mut spot = taken;
        let same = TextView::new(Rope::from("one\ntwo\nthree\n"));
        same.follow(&mut spot);
        assert_eq!((spot.cursor, spot.anchor, spot.line()), (7, Some(4), 1));
        for (text, cursor, line) in [
            // The line moved on in the bytes, or back.
            ("first line\ntwo\n", 11, 1),
            ("\ntwo and three\nfour\n", 7, 1),
            ("\n\n\n\n", 1, 1),
            // The text has no such line any more.
            ("one", 0, 0),
            ("", 0, 0),
        ] {
            let mut spot = taken;
            let other = TextView::new(Rope::from(text));
            other.follow(&mut spot);
            assert_eq!((spot.cursor, spot.line()), (cursor, line), "{text:?}");
        }
    }

    /// Another program takes a line away, and Undo brings it back: a place goes with its
    /// line, also with the last one of a text, which has no ending.
    #[test]
    fn a_place_goes_with_the_last_line_when_one_above_it_comes_back() {
        let run = |view: &mut TextView, command| {
            let event = crate::ui::Event::Command(command);
            let mut platform = crate::testing::TestPlatform::default();
            view.handle(&event, &crate::testing::viewport(160), &mut platform)
        };
        for ending in ["", "\n"] {
            let text = |lines: &str| Rope::from(format!("{lines}{ending}").as_str());
            let mut view = TextView::new(text("one\ntwo\nthree"));
            view.place_cursor(8, &crate::testing::viewport(160));
            let mut spot = view.spot();
            view.reload(crate::file::TextFile {
                text: text("one\nthree"),
                ..crate::file::TextFile::default()
            });
            view.follow(&mut spot);
            assert_eq!((spot.cursor, spot.line()), (4, 1), "{ending:?}");
            assert!(run(&mut view, crate::ui::Command::Undo));
            view.follow(&mut spot);
            assert_eq!((spot.cursor, spot.line()), (8, 2), "{ending:?}");
            assert!(run(&mut view, crate::ui::Command::Redo));
            view.follow(&mut spot);
            assert_eq!((spot.cursor, spot.line()), (4, 1), "{ending:?}");
        }
    }

    #[test]
    fn a_cursor_beyond_the_text_comes_back_inside_it() {
        let mut view = TextView::new(Rope::from("a\r\nb"));
        // A state from a session lands on places where a cursor may stand.
        let mut far = ViewState::at(2, Some(99), Scroll::at(7, 0));
        view.swap_state(&mut far);
        assert_eq!(
            (view.cursor, view.anchor, view.first_line()),
            (1, Some(4), 1)
        );
    }

    #[test]
    fn a_cursor_beside_a_character_of_several_bytes_stays_there() {
        // Before and behind ü and €, and inside them, as another program's
        // change of the file can leave a session's place.
        for (from, to) in [(1, 1), (2, 1), (3, 3), (4, 3), (5, 3), (6, 6), (7, 7)] {
            let mut view = TextView::new(Rope::from("f\u{FC}\u{20AC}r"));
            let mut state = ViewState::at(from, Some(from), Scroll::default());
            view.swap_state(&mut state);
            assert_eq!(view.cursor, to, "from {from}");
        }
    }
}
