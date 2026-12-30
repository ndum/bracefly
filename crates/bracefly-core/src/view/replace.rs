//! Replacing many places of the text at once, for Replace and Replace All of
//! the search: one step of undo, with the cursors and the top of the window
//! moved along.

use super::TextView;
use super::cursors::Cursor;
use crate::history::EditKind;
use crate::replacements::Replacements;

impl TextView {
    /// Puts the new texts of `replacements` into their places as one step of
    /// undo. The cursors and selections move along, and the window keeps
    /// showing the line it began with.
    pub(crate) fn replace_ranges(&mut self, replacements: &Replacements) {
        let Some(first) = replacements.first() else {
            return;
        };
        let before = self.carets();
        let top = replacements.moved(self.top_byte());
        self.changes.begin_edit();
        let mut changes = Vec::new();
        // From the last to the first, so that the places before stay valid.
        for places in replacements.changes().into_iter().rev() {
            let change = replacements.change(places, &self.text);
            self.make(&change, false);
            changes.push(change);
        }
        // The text before the first place stayed.
        self.highlight.forget_from(self.text.byte_to_line(first));
        self.auto_closers.clear();
        self.drag = None;
        self.gesture = None;
        let mut current = self.current();
        self.move_with(&mut current, replacements);
        self.set_current(current);
        let mut others = std::mem::take(&mut self.others);
        for cursor in &mut others {
            self.move_with(cursor, replacements);
        }
        self.others = others;
        self.merge_cursors();
        self.keep_top(top);
        self.history.seal();
        self.history
            .record(EditKind::Other, changes, before, self.carets());
        self.update_modified();
    }

    /// Takes back or, with `undo` false, brings back the last step of the
    /// history, a replacing that changes the text as `replacements` do. The
    /// window keeps showing the line it began with.
    pub(crate) fn step_over(&mut self, undo: bool, replacements: &Replacements) {
        let top = replacements.moved(self.top_byte());
        self.step_history(undo);
        self.keep_top(top);
    }

    /// Has the window begin at the row with byte `top`, where that now lies
    /// which it began with.
    fn keep_top(&mut self, top: usize) {
        let top = top.min(self.text.len_bytes());
        self.scroll.follow(&self.text, top);
    }

    /// Takes back with `back` what a replacing had done to the text before it
    /// was opened here, as Undo does: Redo brings it back. Only while there is
    /// no other step to undo.
    pub(crate) fn undo_before_opening(&mut self, back: &Replacements) {
        debug_assert!(!self.can_undo(), "there is no other step");
        if back.is_empty() {
            return;
        }
        self.replace_ranges(back);
        self.history.begin_earlier();
    }

    /// Moves `cursor` along with `replacements`, made already, onto places
    /// where a cursor may stand.
    fn move_with(&self, cursor: &mut Cursor, replacements: &Replacements) {
        let settle = |at: usize| self.settled(at..at).start;
        let place = settle(replacements.moved(cursor.cursor));
        cursor.cursor = place;
        cursor.anchor = cursor
            .anchor
            .map(|anchor| settle(replacements.moved(anchor)))
            .filter(|&anchor| anchor != place);
        cursor.goal_column = None;
    }
}

#[cfg(test)]
mod tests {
    use crate::history::EditKind;
    use crate::replacements::tests::{random_places, replacements};
    use crate::replacements::{Replacements, SINGLE};
    use crate::rope::Rope;
    use crate::testing::{Random, TestPlatform, viewport};
    use crate::ui::{App, Command, Event};
    use crate::view::TextView;

    fn command(view: &mut TextView, command: Command) {
        view.handle(
            &Event::Command(command),
            &viewport(160),
            &mut TestPlatform::default(),
        );
    }

    #[test]
    fn all_places_change_in_one_step_of_undo() {
        let mut view = TextView::new(Rope::from("one two one\nthree one"));
        view.show_match(8..11, &viewport(160));
        view.replace_ranges(&replacements(&[
            (0..3, "1"),
            (8..11, "first"),
            (18..21, ""),
        ]));
        assert_eq!(view.text.to_string(), "1 two first\nthree ");
        // The selection stays on what took the place of the selected text.
        assert_eq!(view.selected(), Some(6..11));
        assert!(view.modified);
        command(&mut view, Command::Undo);
        assert_eq!(view.text.to_string(), "one two one\nthree one");
        assert_eq!(view.selected(), Some(8..11));
        assert!(!view.modified);
        command(&mut view, Command::Redo);
        assert_eq!(view.text.to_string(), "1 two first\nthree ");
        assert_eq!(view.selected(), Some(6..11));
    }

    #[test]
    fn a_cursor_never_ends_up_inside_a_line_ending_that_the_change_makes() {
        let mut view = TextView::new(Rope::from("a\rx\nb"));
        view.place_cursor(3, &viewport(160));
        view.replace_ranges(&replacements(&[(2..3, "")]));
        assert_eq!(view.text.to_string(), "a\r\nb");
        assert_eq!(view.cursor, 1);
    }

    /// The row at the top is known by its first byte, which can lie inside of a character
    /// once the line before it is another one.
    #[test]
    fn a_window_whose_first_line_changed_goes_with_a_replacing() {
        let window = viewport(160);
        let mut view = TextView::new(Rope::from("x".repeat(400).as_str()));
        view.set_wrapping(true);
        view.scroll = crate::view::Scroll::at(0, 101);
        view.replace(0..400, &"\u{20AC}".repeat(200), EditKind::Other, &window);
        view.scroll = crate::view::Scroll::at(0, 101);
        view.replace_ranges(&replacements(&[(0..3, "-")]));
        assert_eq!(view.text.len_bytes(), 598);
        // It shows the character that lay over that byte.
        assert_eq!(view.top_byte(), 97);
        command(&mut view, Command::Undo);
        assert_eq!(view.text.len_bytes(), 600);
    }

    #[test]
    fn what_was_replaced_before_the_opening_is_taken_back_as_a_step() {
        let all = replacements(&[(0..3, "1"), (8..11, "first")]);
        let mut view = TextView::new(Rope::from("1 two first\n"));
        view.place_cursor(11, &viewport(160));
        view.undo_before_opening(&all.reversed("one two one\n"));
        assert_eq!(view.text.to_string(), "one two one\n");
        assert_eq!(view.cursor, 11);
        // The file holds the text as it was opened.
        assert!(view.modified);
        assert!(!view.can_undo());
        command(&mut view, Command::Undo);
        assert_eq!(view.text.to_string(), "one two one\n");
        command(&mut view, Command::Redo);
        assert_eq!(view.text.to_string(), "1 two first\n");
        assert!(!view.modified);
        command(&mut view, Command::Undo);
        assert_eq!(view.text.to_string(), "one two one\n");
        assert!(view.modified);
        // Of very many places that become one change, what stands between
        // them stays where it is.
        let words = SINGLE + 10;
        let mut all = Replacements::default();
        for word in 0..words {
            all.push(3 * word..3 * word + 2, |out| out.push('x'));
        }
        let mut view = TextView::new(Rope::from("x ".repeat(words).as_str()));
        view.undo_before_opening(&all.reversed(&"ab ".repeat(words)));
        let since = view.text_version();
        command(&mut view, Command::Redo);
        assert_eq!(view.text.len_bytes(), 2 * words);
        assert_eq!(view.position_since(3002, since), Some(2001));
    }

    #[test]
    fn random_places_change_in_one_step_and_come_back() {
        let mut random = Random(0x7C7C_1234_5678_9ABC);
        for round in 0..300 {
            // Every tenth round has so many places that they join.
            let pieces = if round % 10 == 0 {
                4 * SINGLE
            } else {
                random.below(40)
            };
            let (text, all, expected) = random_places(&mut random, pieces);
            let boundaries: Vec<usize> = (0..=text.len())
                .filter(|&at| text.is_char_boundary(at))
                .collect();
            let mut view = TextView::new(Rope::from(text.as_str()));
            let at = boundaries[random.below(boundaries.len())];
            view.place_cursor(at, &viewport(160));
            let before = view.cursor;
            view.replace_ranges(&all);
            assert_eq!(view.text.to_string(), expected, "round {round}");
            assert!(view.cursor <= expected.len() && expected.is_char_boundary(view.cursor));
            assert_eq!(view.settled(view.cursor..view.cursor).start, view.cursor);
            command(&mut view, Command::Undo);
            assert_eq!(view.text.to_string(), text, "undo of round {round}");
            assert_eq!(view.cursor, before);
            command(&mut view, Command::Redo);
            assert_eq!(view.text.to_string(), expected, "redo of round {round}");
        }
    }

    #[test]
    fn the_places_of_other_windows_move_exactly_with_many_changes() {
        // As many places as stay changes of their own, more than a screen
        // of them and close together.
        let mut view = TextView::new(Rope::from("ab ".repeat(SINGLE).as_str()));
        let since = view.text_version();
        let mut all = Replacements::default();
        for word in 0..SINGLE {
            all.push(3 * word..3 * word + 2, |out| out.push('x'));
        }
        view.replace_ranges(&all);
        // The space behind the word 1,000 and the range from there on.
        assert_eq!(view.position_since(3002, since), Some(2001));
        assert_eq!(view.range_since(&(3002..3005), since), Some(2001..2003));
    }

    #[test]
    fn the_window_keeps_its_first_line() {
        let text = "a\n".repeat(100);
        let mut view = TextView::new(Rope::from(text.as_str()));
        view.scroll_to_line(50);
        let mut all = Replacements::default();
        for line in 0..100 {
            all.push(2 * line..2 * line + 1, |out| out.push_str("b\nc"));
        }
        view.replace_ranges(&all);
        // Fifty lines above became a hundred.
        assert_eq!(view.first_line(), 100);
        // So does Undo of it from another tab, and Redo.
        view.step_over(true, &all.reversed(&text));
        assert_eq!((view.first_line(), view.text.to_string()), (50, text));
        view.step_over(false, &all);
        assert_eq!(view.first_line(), 100);
        // The lines of the window may be gone altogether.
        view.scroll_to_line(199);
        let text = view.text.to_string();
        let whole = replacements(&[(0..text.len(), "")]);
        view.replace_ranges(&whole);
        assert_eq!(view.first_line(), 0);
        view.step_over(true, &whole.reversed(&text));
        view.scroll_to_line(199);
        view.step_over(false, &whole);
        assert_eq!(view.first_line(), 0);
    }
}
