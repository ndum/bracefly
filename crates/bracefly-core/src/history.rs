//! The undo history of a text.
//!
//! Every change of a text is a replacement of a range by new text. The history
//! groups the changes into steps, which undo takes back and redo brings back as
//! a whole: typing merges within a word and the spaces after it, a run of
//! Backspace or of Delete is one step, and every other edit is a step of its
//! own; a move of the cursor ends the open step. The history belongs to the
//! text, lives while the editor runs and is limited only by memory. An edit at
//! several cursors is one step: its changes are recorded together, in the order
//! they were made.

use crate::rope::Rope;

/// The cursor and the anchor of the selection, which a step restores.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Caret {
    /// The cursor, a byte offset.
    pub cursor: usize,
    /// The other end of the selection, if any.
    pub anchor: Option<usize>,
}

/// The cursors of a text, as a step restores them: the primary cursor first,
/// then the others in the order of the text.
pub(crate) type Carets = Vec<Caret>;

/// The state of a text as the history sees it: a number that every edit gives
/// the text anew, also one that joins a step. Equal states mean equal texts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct State(u64);

/// The kind of edit a change comes from, which decides whether it joins the
/// open step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditKind {
    /// Typed text.
    Typing,
    /// Backspace.
    DeleteBackward,
    /// Delete.
    DeleteForward,
    /// Anything else, such as Enter, Tab, Paste or a command: a step of its
    /// own.
    Other,
}

/// A piece of a text that gave way which the new text has, too; both places
/// count from the start of the change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Piece {
    /// Where it was.
    pub old: usize,
    /// Where it is.
    pub new: usize,
    /// How many bytes it has.
    pub length: usize,
}

impl Piece {
    /// Adds it to `pieces`, whose last one it lengthens where it goes on in both
    /// texts.
    pub(crate) fn join(self, pieces: &mut Vec<Self>) {
        match pieces.last_mut() {
            Some(last)
                if (last.old + last.length, last.new + last.length) == (self.old, self.new) =>
            {
                last.length += self.length;
            }
            _ => pieces.push(self),
        }
    }

    /// The piece as the change has it that takes its own one back.
    #[must_use]
    pub(crate) const fn turned(self) -> Self {
        Self {
            old: self.new,
            new: self.old,
            length: self.length,
        }
    }
}

/// One change: at byte `at`, `removed` gave way to `inserted`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Change {
    /// Where the change starts, a byte offset in the text before it.
    pub at: usize,
    /// The text that was there.
    pub removed: String,
    /// The text that took its place.
    pub inserted: String,
    /// What stayed of the text that was there, in its order, when the change
    /// joins several places with the text between them.
    pub kept: Box<[Piece]>,
}

impl Change {
    /// The text that goes and the one that comes when the change is made or,
    /// with `undo`, taken back.
    #[must_use]
    pub(crate) fn texts(&self, undo: bool) -> (&str, &str) {
        if undo {
            (&self.inserted, &self.removed)
        } else {
            (&self.removed, &self.inserted)
        }
    }

    /// The change that takes this one back.
    fn turned(self) -> Self {
        Self {
            at: self.at,
            removed: self.inserted,
            inserted: self.removed,
            kept: self.kept.iter().map(|piece| piece.turned()).collect(),
        }
    }
}

/// One step of undo and redo.
#[derive(Clone, Debug)]
struct Step {
    /// The state of the text after the step.
    state: State,
    kind: EditKind,
    changes: Vec<Change>,
    /// How many of the changes, the last ones, tidied the text for its file:
    /// typing goes on past them.
    tidied: usize,
    before: Carets,
    after: Carets,
}

impl Step {
    /// Whether an edit of `kind` made of `changes`, from the cursors
    /// `before`, continues this step: the cursors are where the step left
    /// them, and the edit goes on typing or deleting as the step did.
    fn continues(&self, kind: EditKind, changes: &[Change], before: &Carets) -> bool {
        let Some(last) = self.changes.iter().rev().nth(self.tidied) else {
            return false;
        };
        if kind != self.kind || *before != self.after {
            return false;
        }
        match kind {
            EditKind::Typing => {
                // A new word after the spaces that ended the last one starts a
                // new step.
                let after_spaces = last.inserted.ends_with([' ', '\t']);
                let word_starts = changes
                    .first()
                    .and_then(|change| change.inserted.chars().next())
                    .is_some_and(|character| character != ' ' && character != '\t');
                changes.iter().all(|change| change.removed.is_empty())
                    && !(after_spaces && word_starts)
            }
            EditKind::DeleteBackward | EditKind::DeleteForward => {
                last.inserted.is_empty() && changes.iter().all(|change| change.inserted.is_empty())
            }
            EditKind::Other => false,
        }
    }
}

/// The steps that undo and redo walk through.
#[derive(Clone, Debug, Default)]
pub(crate) struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// Whether the last step may still grow.
    open: bool,
    /// The state of the text before the first step.
    start: State,
    /// The last state that an edit gave.
    last: State,
}

impl History {
    /// Records an edit of `kind`: `changes` in the order they were made,
    /// each counted in the text as the ones before it left it, with the
    /// cursors before and after the edit. The edit joins the open step when it
    /// continues it, and anything that could be redone is forgotten.
    pub(crate) fn record(
        &mut self,
        kind: EditKind,
        changes: Vec<Change>,
        before: Carets,
        after: Carets,
    ) {
        if changes.is_empty() {
            return;
        }
        self.redo.clear();
        self.last = State(self.last.0 + 1);
        match self.undo.last_mut() {
            Some(step) if self.open && step.continues(kind, &changes, &before) => {
                step.state = self.last;
                step.changes.extend(changes);
                step.tidied = 0;
                step.after = after;
            }
            _ => self.undo.push(Step {
                state: self.last,
                kind,
                changes,
                tidied: 0,
                before,
                after,
            }),
        }
        self.open = kind != EditKind::Other;
    }

    /// Adds `changes`, which tidied the text for its file, to the last step of
    /// undo: Undo takes them back together with it, and typing goes on with the
    /// step as if they were not there. What can be redone stays, and the next
    /// step to redo takes `changes` back first. `moved` tells where a place in
    /// the text before them lies after them.
    pub(crate) fn amend(&mut self, changes: Vec<Change>, moved: impl Fn(usize) -> usize) {
        if changes.is_empty() {
            return;
        }
        self.last = State(self.last.0 + 1);
        let follow = |carets: &mut Carets| {
            for caret in carets {
                caret.cursor = moved(caret.cursor);
                caret.anchor = caret.anchor.map(&moved);
            }
        };
        if let Some(step) = self.redo.last_mut() {
            let turned = changes.iter().rev().cloned().map(Change::turned);
            step.changes.splice(0..0, turned);
            follow(&mut step.before);
        }
        match self.undo.last_mut() {
            Some(step) => {
                step.state = self.last;
                step.tidied += changes.len();
                step.changes.extend(changes);
                follow(&mut step.after);
            }
            None => self.start = self.last,
        }
    }

    /// Ends the open step, so that the next change starts a new one: after a
    /// move of the cursor, a command or a save.
    pub(crate) const fn seal(&mut self) {
        self.open = false;
    }

    /// The state of the text as the history sees it: equal states mean equal
    /// texts, as long as the history is not forgotten.
    #[must_use]
    pub(crate) fn state(&self) -> State {
        self.undo.last().map_or(self.start, |step| step.state)
    }

    /// The state that redo would lead to; `None` when there is nothing to
    /// redo.
    #[must_use]
    pub(crate) fn redo_state(&self) -> Option<State> {
        self.redo.last().map(|step| step.state)
    }

    /// Whether there is a step to undo.
    #[must_use]
    pub(crate) const fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Whether there is a step to undo or to redo.
    #[must_use]
    pub(crate) const fn has_steps(&self) -> bool {
        self.can_undo() || !self.redo.is_empty()
    }

    /// Goes back or forth in `text` to its state `state`; returns whether
    /// there is a way to it, without which nothing changes.
    pub(crate) fn go_to(&mut self, state: State, text: &mut Rope) -> bool {
        let leads_there = |steps: &[Step]| steps.iter().any(|step| step.state == state);
        let is_before = self.start == state || leads_there(&self.undo);
        if !is_before && !leads_there(&self.redo) {
            return false;
        }
        while self.state() != state {
            self.step(is_before, text, |_, _| ());
        }
        self.seal();
        true
    }

    /// Forgets every step: the history begins with the text as it is now, in
    /// a state of its own, so that no state noted before is one of it.
    pub(crate) fn forget(&mut self) {
        let start = State(self.last.0 + 1);
        *self = Self {
            start,
            last: start,
            ..Self::default()
        };
    }

    /// Lets the history begin earlier, where its only step led: the step took
    /// back what had been done to the text before the history began, so that it
    /// is no step to undo but one to redo.
    pub(crate) fn begin_earlier(&mut self) {
        debug_assert_eq!(self.undo.len(), 1, "the step is the only one");
        let Some(step) = self.undo.pop() else {
            return;
        };
        let state = std::mem::replace(&mut self.start, step.state);
        self.redo.push(Step {
            state,
            kind: step.kind,
            changes: step.changes.into_iter().rev().map(Change::turned).collect(),
            tidied: 0,
            before: step.after,
            after: step.before,
        });
    }

    /// Takes back the last step in `text`, or with `undo` false brings back
    /// the last one that was taken back; returns the cursors where it leads,
    /// or `None` when there is no such step. `made` gets each change with the
    /// text right after it.
    pub(crate) fn step(
        &mut self,
        undo: bool,
        text: &mut Rope,
        mut made: impl FnMut(&Change, &Rope),
    ) -> Option<Carets> {
        let (from, to) = if undo {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        let step = from.pop()?;
        let count = step.changes.len();
        for index in 0..count {
            let change = &step.changes[if undo { count - 1 - index } else { index }];
            let (removed, inserted) = change.texts(undo);
            text.remove(change.at..change.at + removed.len());
            text.insert(change.at, inserted);
            made(change, text);
        }
        let carets = if undo { &step.before } else { &step.after };
        let carets = carets.clone();
        to.push(step);
        self.open = false;
        Some(carets)
    }
}

#[cfg(test)]
mod tests {
    use super::{Caret, Carets, Change, EditKind, History};
    use crate::rope::Rope;

    impl History {
        fn undo(&mut self, text: &mut Rope) -> Option<Carets> {
            self.step(true, text, |_, _| ())
        }

        fn redo(&mut self, text: &mut Rope) -> Option<Carets> {
            self.step(false, text, |_, _| ())
        }
    }

    /// Types `text` one character at a time at the end of `rope`.
    fn type_text(history: &mut History, rope: &mut Rope, text: &str) {
        for character in text.chars() {
            let at = rope.len_bytes();
            let inserted = character.to_string();
            rope.insert(at, &inserted);
            history.record(
                EditKind::Typing,
                vec![change(at, "", &inserted)],
                caret(at),
                caret(at + inserted.len()),
            );
        }
    }

    fn caret(cursor: usize) -> Carets {
        vec![Caret {
            cursor,
            anchor: None,
        }]
    }

    fn change(at: usize, removed: &str, inserted: &str) -> Change {
        Change {
            at,
            removed: removed.to_owned(),
            inserted: inserted.to_owned(),
            ..Change::default()
        }
    }

    #[test]
    fn typing_is_undone_by_word_with_the_spaces_after_it() {
        let (mut history, mut rope) = (History::default(), Rope::new());
        type_text(&mut history, &mut rope, "abc  def gh");
        assert_eq!(history.undo(&mut rope), Some(caret(9)));
        assert_eq!(rope.to_string(), "abc  def ");
        assert_eq!(history.undo(&mut rope), Some(caret(5)));
        assert_eq!(rope.to_string(), "abc  ");
        assert_eq!(history.undo(&mut rope), Some(caret(0)));
        assert_eq!(
            (rope.to_string().as_str(), history.undo(&mut rope)),
            ("", None)
        );
        // Redo brings the words back one by one.
        assert_eq!(history.redo(&mut rope), Some(caret(5)));
        assert_eq!(history.redo(&mut rope), Some(caret(9)));
        assert_eq!(history.redo(&mut rope), Some(caret(11)));
        assert_eq!(
            (rope.to_string().as_str(), history.redo(&mut rope)),
            ("abc  def gh", None)
        );
    }

    #[test]
    fn what_is_typed_after_going_to_a_state_is_a_step_of_its_own() {
        let (mut history, mut rope) = (History::default(), Rope::new());
        type_text(&mut history, &mut rope, "ab");
        // The way there has no step, and the last one is still open.
        let here = history.state();
        assert!(history.go_to(here, &mut rope));
        type_text(&mut history, &mut rope, "c");
        history.undo(&mut rope);
        assert_eq!(rope.to_string(), "ab");
    }

    #[test]
    fn a_run_of_backspace_is_one_step_and_a_seal_ends_a_step() {
        let (mut history, mut rope) = (History::default(), Rope::new());
        type_text(&mut history, &mut rope, "hello");
        for at in [4, 3, 2] {
            let removed = rope.slice_to_string(at..at + 1);
            rope.remove(at..at + 1);
            history.record(
                EditKind::DeleteBackward,
                vec![change(at, &removed, "")],
                caret(at + 1),
                caret(at),
            );
        }
        assert_eq!(rope.to_string(), "he");
        history.seal();
        type_text(&mut history, &mut rope, "y");
        assert_eq!(history.undo(&mut rope), Some(caret(2)));
        assert_eq!(history.undo(&mut rope), Some(caret(5)));
        assert_eq!(rope.to_string(), "hello");
        // A new change forgets what could be redone.
        type_text(&mut history, &mut rope, "!");
        assert_eq!(history.redo(&mut rope), None);
    }

    #[test]
    fn an_edit_at_several_cursors_is_one_step_and_typing_there_merges() {
        let (mut history, mut rope) = (History::default(), Rope::from("a\nb\n"));
        let carets = |first: usize, second: usize| -> Carets {
            vec![
                Caret {
                    cursor: first,
                    anchor: None,
                },
                Caret {
                    cursor: second,
                    anchor: None,
                },
            ]
        };
        // "x" typed after "a" and after "b", the later place first.
        rope.insert(3, "x");
        rope.insert(1, "x");
        history.record(
            EditKind::Typing,
            vec![change(3, "", "x"), change(1, "", "x")],
            carets(1, 3),
            carets(2, 5),
        );
        // A second "x" at both cursors goes on with the word.
        rope.insert(5, "x");
        rope.insert(2, "x");
        history.record(
            EditKind::Typing,
            vec![change(5, "", "x"), change(2, "", "x")],
            carets(2, 5),
            carets(3, 7),
        );
        assert_eq!(rope.to_string(), "axx\nbxx\n");
        // Both letters at both places are one word, taken back at once.
        assert_eq!(history.undo(&mut rope), Some(carets(1, 3)));
        assert_eq!(rope.to_string(), "a\nb\n");
        assert_eq!(history.redo(&mut rope), Some(carets(3, 7)));
        assert_eq!(rope.to_string(), "axx\nbxx\n");
    }

    #[test]
    fn states_tell_equal_texts() {
        let (mut history, mut rope) = (History::default(), Rope::from("x"));
        let original = history.state();
        type_text(&mut history, &mut rope, "ab");
        let typed = history.state();
        assert_ne!(typed, original);
        assert_eq!(history.redo_state(), None);
        history.undo(&mut rope);
        assert_eq!(history.state(), original);
        assert_eq!(history.redo_state(), Some(typed));
        history.redo(&mut rope);
        assert_eq!(history.state(), typed);
        // Typing that joins the step gives a state of its own, and so does a
        // step in the place of one taken back.
        type_text(&mut history, &mut rope, "c");
        let longer = history.state();
        assert_ne!(longer, typed);
        while history.undo(&mut rope).is_some() {}
        assert_eq!((history.state(), history.can_undo()), (original, false));
        type_text(&mut history, &mut rope, "ab");
        assert!(![original, typed, longer].contains(&history.state()));
    }

    /// Makes `changes` in `rope` and adds them to the last step, as a save
    /// does that tidies the text.
    fn tidy(history: &mut History, rope: &mut Rope, changes: Vec<Change>) {
        for change in &changes {
            let end = change.at + change.removed.len();
            rope.replace(change.at..end, &change.inserted);
        }
        let (at, removed) = (changes[0].at, changes[0].removed.len());
        history.amend(changes, |place| match place {
            _ if place <= at => place,
            _ => place.saturating_sub(removed).max(at),
        });
    }

    #[test]
    fn what_a_save_tidies_belongs_to_the_last_step() {
        let (mut history, mut rope) = (History::default(), Rope::from("a  \nb"));
        let opened = history.state();
        type_text(&mut history, &mut rope, "cd");
        let typed = history.state();
        let trims = vec![change(1, "  ", ""), change(5, "", "\n")];
        tidy(&mut history, &mut rope, trims);
        assert_eq!(rope.to_string(), "a\nbcd\n");
        assert!(![opened, typed].contains(&history.state()));
        // Typing goes on with the word, from where the cursor is now.
        let word = history.state();
        rope.insert(5, "e");
        history.record(
            EditKind::Typing,
            vec![change(5, "", "e")],
            caret(5),
            caret(6),
        );
        assert_ne!(history.state(), word);
        assert_eq!(history.undo(&mut rope), Some(caret(5)));
        assert_eq!(rope.to_string(), "a  \nb");
        assert_eq!((history.state(), history.can_undo()), (opened, false));
        assert_eq!(history.redo(&mut rope), Some(caret(6)));
        assert_eq!(rope.to_string(), "a\nbcde\n");
        // A second one goes back with the step, too, and a word after spaces
        // begins a new step past it.
        type_text(&mut history, &mut rope, "f ");
        tidy(&mut history, &mut rope, vec![change(9, "", "\n")]);
        rope.insert(9, "g");
        history.record(
            EditKind::Typing,
            vec![change(9, "", "g")],
            caret(9),
            caret(10),
        );
        assert_eq!(rope.to_string(), "a\nbcde\nf g\n");
        history.undo(&mut rope);
        assert_eq!(rope.to_string(), "a\nbcde\nf \n");
        history.undo(&mut rope);
        assert_eq!(rope.to_string(), "a\nbcde\n");
    }

    #[test]
    fn a_word_after_blanks_begins_a_step_whatever_was_tidied() {
        let start = "a  \nb  \n";
        for (first, second) in [("c ", ""), ("c", " ")] {
            let (mut history, mut rope) = (History::default(), Rope::from(start));
            type_text(&mut history, &mut rope, first);
            tidy(&mut history, &mut rope, vec![change(1, "  ", "")]);
            tidy(&mut history, &mut rope, vec![change(3, "  ", "")]);
            type_text(&mut history, &mut rope, second);
            type_text(&mut history, &mut rope, "d");
            for text in ["a\nb\nc d", "a\nb\nc ", start] {
                assert_eq!(rope.to_string(), text, "after {first:?}");
                history.undo(&mut rope);
            }
            assert!(!history.can_undo());
        }
    }

    #[test]
    fn a_selection_after_a_step_moves_with_what_a_save_tidies() {
        let selected = |anchor: usize, cursor: usize| -> Carets {
            vec![Caret {
                cursor,
                anchor: Some(anchor),
            }]
        };
        let (mut history, mut rope) = (History::default(), Rope::from("a  \n"));
        rope.insert(4, "b");
        let changes = vec![change(4, "", "b")];
        history.record(EditKind::Other, changes, caret(4), selected(4, 5));
        tidy(&mut history, &mut rope, vec![change(1, "  ", "")]);
        history.undo(&mut rope);
        assert_eq!(history.redo(&mut rope), Some(selected(2, 3)));
    }

    #[test]
    fn what_a_save_tidies_leaves_redo_alone() {
        let (mut history, mut rope) = (History::default(), Rope::from("a  \nb"));
        type_text(&mut history, &mut rope, "c d");
        assert_eq!(history.undo(&mut rope), Some(caret(7)));
        let (state, redone) = (history.state(), history.redo_state());
        // The text is "a  \nbc " now.
        tidy(&mut history, &mut rope, vec![change(1, "  ", "")]);
        assert_eq!(rope.to_string(), "a\nbc ");
        assert_ne!(history.state(), state);
        assert_eq!(history.redo_state(), redone);
        let tidied = history.state();
        // The step to redo gives the text that it gave before, and to take
        // it back leads to the tidy text with its cursor in place.
        assert_eq!(history.redo(&mut rope), Some(caret(8)));
        assert_eq!(rope.to_string(), "a  \nbc d");
        assert_eq!(Some(history.state()), redone);
        assert_eq!(history.undo(&mut rope), Some(caret(5)));
        assert_eq!(rope.to_string(), "a\nbc ");
        assert_eq!(history.state(), tidied);
        // Without a step to undo the history begins with the tidy text.
        assert_eq!(history.undo(&mut rope), Some(caret(5)));
        let start = history.state();
        tidy(&mut history, &mut rope, vec![change(5, "", "\n")]);
        assert_eq!(rope.to_string(), "a  \nb\n");
        assert_ne!(history.state(), start);
        assert!(!history.can_undo());
        assert_eq!(history.redo(&mut rope), Some(caret(5)));
        assert_eq!(rope.to_string(), "a\nbc ");
        assert_eq!(history.state(), tidied);
        assert_eq!(history.undo(&mut rope), Some(caret(5)));
        assert_eq!(rope.to_string(), "a  \nb\n");
        // No change is no new state.
        let state = history.state();
        history.amend(Vec::new(), |at| at + 1);
        assert_eq!(history.state(), state);
    }

    #[test]
    fn a_history_can_begin_with_what_was_done_before_it() {
        // Something put "12" and "3" into the text before the history began.
        let (mut history, mut rope) = (History::default(), Rope::from("a12b3"));
        let opened = history.state();
        for (range, text) in [(4..5, "z"), (1..3, "xy")] {
            rope.replace(range, text);
        }
        let changes = vec![change(4, "3", "z"), change(1, "12", "xy")];
        history.record(EditKind::Other, changes, caret(5), caret(4));
        history.begin_earlier();
        assert_eq!(rope.to_string(), "axybz");
        // There is nothing to undo, and redo leads to the text as it was
        // opened, in the state that it had then.
        let earlier = history.state();
        assert_ne!(earlier, opened);
        assert_eq!(history.undo(&mut rope), None);
        assert_eq!(history.redo_state(), Some(opened));
        assert_eq!(history.redo(&mut rope), Some(caret(5)));
        assert_eq!(rope.to_string(), "a12b3");
        assert_eq!(history.state(), opened);
        assert_eq!(history.undo(&mut rope), Some(caret(4)));
        assert_eq!(rope.to_string(), "axybz");
        assert_eq!(history.state(), earlier);
    }
}
