//! The key bindings of macOS in the text: what [`crate::bindings`] says is done
//! at every cursor, what is deleted as far as some place is kept for Yank
//! ([`crate::killed`]), and the text has a mark that belongs to the primary
//! cursor.

use std::ops::Range;
use std::rc::Rc;

use super::{TextView, to_line_feeds};
use crate::bindings::{Deed, Places, deed};
use crate::frame::Viewport;
use crate::history::EditKind;
use crate::ui::Binding;

/// The text of a view with its rows in a window.
struct Shown<'a> {
    view: &'a TextView,
    viewport: &'a Viewport,
}

impl Places for Shown<'_> {
    fn before(&self, at: usize) -> usize {
        self.view.previous_cluster(at)
    }

    fn after(&self, at: usize) -> usize {
        self.view.next_cluster(at)
    }

    fn row(&self, at: usize) -> (Range<usize>, usize) {
        let row = self.view.rows(self.viewport).at(at);
        (row.bytes, row.end)
    }

    fn line(&self, at: usize) -> (Range<usize>, usize) {
        let view = self.view;
        let line = view.text.byte_to_line(at);
        let content = view.text.line_to_byte(line)..view.content_end(line);
        (content, view.line_end_with_ending(line))
    }

    fn word(&self, at: usize) -> Option<Range<usize>> {
        self.view.word_at(at)
    }

    fn text(&self, range: Range<usize>) -> String {
        self.view.text.slice_to_string(range)
    }
}

impl TextView {
    /// Does what `binding` asks for; returns whether anything changed.
    pub(super) fn bind(&mut self, binding: Binding, viewport: &Viewport) -> bool {
        self.auto_closers.clear();
        match binding {
            Binding::Yank => self.yank(viewport),
            Binding::SetMark => {
                self.set_mark();
                false
            }
            Binding::SelectToMark => self.select_to_mark(viewport),
            Binding::DeleteToMark => {
                self.select_to_mark(viewport);
                let changed = self.at_every_cursor(binding, viewport);
                self.set_mark();
                changed
            }
            Binding::SwapWithMark => {
                let Some(mark) = self.marked() else {
                    return false;
                };
                self.set_mark();
                self.single_cursor() | self.put_selection((mark.start, mark.end), viewport)
            }
            Binding::ScrollRowUp => self.scroll_row(false, viewport),
            Binding::ScrollRowDown => self.scroll_row(true, viewport),
            Binding::Center => self.center(viewport),
            _ => self.at_every_cursor(binding, viewport),
        }
    }

    /// Selects from the place `anchor` to `cursor`; returns whether anything
    /// changed.
    pub(super) fn put_selection(
        &mut self,
        (anchor, cursor): (usize, usize),
        viewport: &Viewport,
    ) -> bool {
        let before = (self.anchor.unwrap_or(self.cursor), self.cursor);
        self.anchor = Some(anchor);
        self.move_cursor(cursor, viewport);
        before != (anchor, cursor)
    }

    /// Does `binding` at every cursor; returns whether anything changed.
    fn at_every_cursor(&mut self, binding: Binding, viewport: &Viewport) -> bool {
        let mut deleted = vec![String::new(); self.others.len() + 1];
        let changed = self.for_each_cursor(viewport, |view, index| {
            let selection = (view.anchor.unwrap_or(view.cursor), view.cursor);
            match deed(binding, &Shown { view, viewport }, selection) {
                Deed::Delete(range) if range.is_empty() => false,
                Deed::Delete(range) => {
                    deleted[index] = to_line_feeds(&view.text.slice_to_string(range.clone()));
                    view.replace(range, "", EditKind::Other, viewport);
                    true
                }
                Deed::Write(range, text) => {
                    view.replace(range, &text, EditKind::Other, viewport);
                    true
                }
                Deed::Select(anchor, cursor) => view.put_selection((anchor, cursor), viewport),
            }
        });
        if changed && binding.deletes_as_far() {
            let mut clip = self.clip.borrow_mut();
            clip.killed.keep(deleted, binding.deletes_before());
        }
        changed
    }

    /// Puts what was deleted last in place of the selections or at the
    /// cursors; returns whether the text changed.
    fn yank(&mut self, viewport: &Viewport) -> bool {
        let clip = Rc::clone(&self.clip);
        let clip = clip.borrow();
        let count = self.others.len() + 1;
        let ending = self.ending();
        self.for_each_cursor(viewport, |view, index| {
            let text = clip.killed.piece(index, count).replace('\n', ending);
            if text.is_empty() {
                return false;
            }
            view.replace(view.selection_or_cursor(), &text, EditKind::Other, viewport);
            true
        })
    }

    /// Sets the mark at the selection or the cursor. It keeps its place in the
    /// text, counted in characters from the start, whatever comes in before
    /// it: the key files of users move the cursor by as many characters as
    /// they typed meanwhile.
    fn set_mark(&mut self) {
        let range = self.selection_or_cursor();
        self.mark = Some(self.text.byte_to_char(range.start)..self.text.byte_to_char(range.end));
    }

    /// Where the mark stands in the text, between whole clusters.
    fn marked(&self) -> Option<Range<usize>> {
        let mark = self.mark.as_ref()?;
        let place = |character: usize| {
            let at = character.min(self.text.len_chars());
            let at = self.text.char_to_byte(at);
            if at == self.text.len_bytes() {
                at
            } else {
                self.previous_cluster(self.next_cluster(at))
            }
        };
        Some(place(mark.start)..place(mark.end))
    }

    /// Selects from the mark to the cursor, or the mark and the selection
    /// with all between them, for the primary cursor alone; returns whether
    /// anything changed.
    fn select_to_mark(&mut self, viewport: &Viewport) -> bool {
        let Some(mark) = self.marked() else {
            return false;
        };
        let range = self.selection_or_cursor();
        let whole = (mark.start.min(range.start), mark.end.max(range.end));
        self.single_cursor() | self.put_selection(whole, viewport)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{command, press, press_with, typed};
    use super::TextView;
    use crate::file::LineEnding;
    use crate::rope::Rope;
    use crate::testing::Random;
    use crate::ui::Binding::{self, *};
    use crate::ui::{Command, Key};

    /// A view of `text`, in which `|` stands for the cursor and `^` for the
    /// other end of its selection.
    fn view_of(text: &str) -> TextView {
        let is_sign = |character: char| matches!(character, '|' | '^');
        let place = |sign: char| {
            let at = text.find(sign)?;
            Some(text[..at].replace(is_sign, "").len())
        };
        let mut view = TextView::new(Rope::from(text.replace(is_sign, "").as_str()));
        view.cursor = place('|').expect("a cursor");
        view.anchor = place('^');
        view
    }

    /// The text of `view` with the same signs.
    fn shown(view: &TextView) -> String {
        let selected = view.selected();
        let anchor = selected.map(|range| range.start + range.end - view.cursor);
        let mut places = vec![(view.cursor, '|')];
        places.extend(anchor.map(|anchor| (anchor, '^')));
        places.sort_unstable();
        let mut text = view.text.to_string();
        for (place, sign) in places.into_iter().rev() {
            text.insert(place, sign);
        }
        text
    }

    /// Does `binding`; returns whether the view asks to be drawn again.
    fn bind(view: &mut TextView, binding: Binding) -> bool {
        command(view, Command::Binding(binding))
    }

    /// Every binding, one after the other.
    fn every_binding() -> Vec<Binding> {
        let mut all = vec![DeleteToRowStart];
        // A binding that is new is missing here before it can be forgotten.
        let next = |binding: Binding| match binding {
            DeleteToRowStart => Some(DeleteToRowEnd),
            DeleteToRowEnd => Some(DeleteToLineStart),
            DeleteToLineStart => Some(DeleteToLineEnd),
            DeleteToLineEnd => Some(DeleteToMark),
            DeleteToMark => Some(DeleteSelection),
            DeleteSelection => Some(Yank),
            Yank => Some(Transpose),
            Transpose => Some(Uppercase),
            Uppercase => Some(Lowercase),
            Lowercase => Some(Capitalize),
            Capitalize => Some(SelectWord),
            SelectWord => Some(SelectRow),
            SelectRow => Some(SelectLine),
            SelectLine => Some(SelectToLineStart),
            SelectToLineStart => Some(SelectToLineEnd),
            SelectToLineEnd => Some(SetMark),
            SetMark => Some(SelectToMark),
            SelectToMark => Some(SwapWithMark),
            SwapWithMark => Some(ScrollRowUp),
            ScrollRowUp => Some(ScrollRowDown),
            ScrollRowDown => Some(Center),
            Center => None,
        };
        while let Some(binding) = all.last().copied().and_then(next) {
            all.push(binding);
        }
        all
    }

    #[test]
    fn a_binding_takes_the_selection_or_what_is_at_the_cursor() {
        let cases = [
            // As far as the edge of the line, and from there over what lies
            // behind it.
            (DeleteToLineEnd, "one| two\r\nthree", "one|\r\nthree"),
            (DeleteToLineEnd, "one|\r\nthree", "one|three"),
            (DeleteToLineEnd, "one|", "one|"),
            (DeleteToLineEnd, "^one| two", "| two"),
            (DeleteToLineStart, "one\r\n  two| three", "one\r\n| three"),
            (DeleteToLineStart, "one\r\n|two", "one|two"),
            (DeleteToLineStart, "|one", "|one"),
            (DeleteToLineStart, "o|n^e", "o|e"),
            // Without wrapping a row is a line.
            (DeleteToRowEnd, "one| two\nthree", "one|\nthree"),
            (DeleteToRowEnd, "one|\nthree", "one|three"),
            (DeleteToRowStart, "one\ntwo| three", "one\n| three"),
            (DeleteToRowStart, "one\n|two", "one|two"),
            (DeleteSelection, "o|n^e", "o|e"),
            (DeleteSelection, "o|ne", "o|ne"),
            (Transpose, "a|bc", "ba|c"),
            (Transpose, "abc|\r\nd", "acb|\r\nd"),
            (Transpose, "one\r\n|two", "one\r\n|two"),
            (Transpose, "one\r\nt|", "one\r\nt|"),
            (Transpose, "one\r\n|\r\ntwo", "one\r\n|\r\ntwo"),
            (Transpose, "|one", "|one"),
            (Transpose, "o^n|e", "o^n|e"),
            (Transpose, "a|e\u{301}b", "e\u{301}a|b"),
            (Transpose, "a|ab", "aa|b"),
            // The word at the cursor or the one that ends there, and all of a
            // word that a selection has a part of.
            (SelectWord, "one tw|o.", "one ^two|."),
            (SelectWord, "one| two", "^one| two"),
            (SelectWord, "one |  two", "one |  two"),
            (SelectWord, "o^ne, t|wo.", "^one, two|."),
            (SelectWord, "one|, tw^o", "one^, two|"),
            (SelectWord, "o^ne |two", "^one |two"),
            (SelectLine, "one\r\ntw|o\r\nthree", "one\r\n^two\r\n|three"),
            (SelectLine, "o^ne\r\n|two", "^one\r\n|two"),
            (SelectLine, "o^ne\r\nt|wo\r\nthree", "^one\r\ntwo\r\n|three"),
            (SelectLine, "one\r\ntw|o", "one\r\n^two|"),
            (SelectRow, "one\ntw|o\nthree", "one\n^two\n|three"),
            (SelectToLineStart, "one\r\ntw|o", "one\r\n|tw^o"),
            (SelectToLineStart, "one\r\n|two", "|one\r\n^two"),
            (SelectToLineStart, "one\r\n|tw^o", "|one\r\ntw^o"),
            (SelectToLineStart, "|one", "|one"),
            (SelectToLineEnd, "o|ne\r\ntwo\r\n", "o^ne|\r\ntwo\r\n"),
            (SelectToLineEnd, "one|\r\ntwo\r\n", "one^\r\ntwo|\r\n"),
            (SelectToLineEnd, "one|", "one|"),
            // The cursor goes behind a word also when it has that case.
            (Uppercase, "one tw|o x", "one TWO| x"),
            (Uppercase, "O|NE two", "ONE| two"),
            (Uppercase, "ONE| two", "ONE| two"),
            (Lowercase, "O^NE, T|WO", "one, two|"),
            (Capitalize, "one| two", "One| two"),
            (Capitalize, " | ", " | "),
        ];
        for (binding, before, after) in cases {
            let mut view = view_of(before);
            let changed = bind(&mut view, binding);
            assert_eq!(shown(&view), after, "{binding:?} in {before:?}");
            assert_eq!(changed, before != after, "{binding:?} in {before:?}");
            if view.modified {
                command(&mut view, Command::Undo);
            }
            assert!(!view.modified, "{binding:?} is one step of undo");
        }
    }

    #[test]
    fn what_is_deleted_as_far_as_some_place_can_be_put_in_again() {
        let mut view = view_of("one| two\r\nthree\r\nfour");
        view.line_ending = LineEnding::CrLf;
        // Nothing was deleted yet.
        assert!(!bind(&mut view, Yank));
        for _ in 0..3 {
            assert!(bind(&mut view, DeleteToLineEnd));
        }
        assert_eq!(shown(&view), "one|\r\nfour");
        assert!(bind(&mut view, DeleteToLineStart));
        press(&mut view, Key::Down);
        press_with(&mut view, Key::End, true);
        // It takes the place of a selection, in the line endings of the file.
        assert!(bind(&mut view, Yank));
        assert_eq!(shown(&view), "\r\none two\r\nthree|");
        assert!(bind(&mut view, Yank));
        assert_eq!(shown(&view), "\r\none two\r\nthreeone two\r\nthree|");
        // What deletes only the selection is not kept, and neither is what a
        // key deletes.
        let mut view = view_of("^one| two");
        bind(&mut view, DeleteSelection);
        press(&mut view, Key::Delete);
        assert!(!bind(&mut view, Yank));
        assert_eq!(shown(&view), "|two");
    }

    #[test]
    fn every_cursor_deletes_and_gets_its_own() {
        let mut view = view_of("one two|\nthree four");
        view.add_cursor(3, None);
        view.add_cursor(13, None);
        // Two cursors delete, and the one at the end of its line takes the
        // line ending.
        assert!(bind(&mut view, DeleteToLineStart));
        assert_eq!(view.text.to_string(), "\n four");
        assert_eq!(view.all_cursors().len(), 2);
        command(&mut view, Command::Undo);
        assert_eq!(view.text.to_string(), "one two\nthree four");
        assert_eq!(view.all_cursors().len(), 3);
        let mut view = view_of("one| two\nthree four");
        view.add_cursor(13, None);
        assert!(bind(&mut view, DeleteToLineEnd));
        assert_eq!(view.text.to_string(), "one\nthree");
        assert!(bind(&mut view, Yank));
        assert_eq!(view.text.to_string(), "one two\nthree four");
        // Another number of cursors gets all of it.
        press(&mut view, Key::Escape);
        press(&mut view, Key::Home);
        assert!(bind(&mut view, Yank));
        assert_eq!(shown(&view), " two\n four|one two\nthree four");
        // The words at all cursors change in one step.
        let mut view = view_of("one| two");
        view.add_cursor(7, None);
        assert!(bind(&mut view, Uppercase));
        assert_eq!(view.text.to_string(), "ONE TWO");
        command(&mut view, Command::Undo);
        assert_eq!(view.text.to_string(), "one two");
    }

    #[test]
    fn the_mark_keeps_its_place_in_the_text() {
        // As the key files of users have it: a sign at the start of the line,
        // then back to the mark and as many characters to the right.
        let mut view = view_of("gr\u{F6}\u{DF}er| als");
        assert!(!bind(&mut view, SetMark));
        press(&mut view, Key::Home);
        typed(&mut view, "// ");
        assert!(bind(&mut view, SwapWithMark));
        for _ in 0..3 {
            press(&mut view, Key::Right);
        }
        assert_eq!(shown(&view), "// gr\u{F6}\u{DF}er| als");
        // The mark went where the cursor was.
        bind(&mut view, SwapWithMark);
        assert_eq!(shown(&view), "// |gr\u{F6}\u{DF}er als");
        // A selection can be the mark, and it comes back as one.
        let mut view = view_of("^one| two three");
        bind(&mut view, SetMark);
        press(&mut view, Key::End);
        assert!(bind(&mut view, SwapWithMark));
        assert_eq!(shown(&view), "^one| two three");
        // In a text that became shorter it is at the end, and never inside a
        // cluster.
        bind(&mut view, SwapWithMark);
        press_with(&mut view, Key::Home, true);
        typed(&mut view, "o");
        press(&mut view, Key::Home);
        assert!(bind(&mut view, SwapWithMark));
        assert_eq!(shown(&view), "^o|");
        let mut view = view_of("ae|b");
        bind(&mut view, SetMark);
        press(&mut view, Key::Home);
        typed(&mut view, "e\u{301}");
        bind(&mut view, SwapWithMark);
        assert_eq!(shown(&view), "e\u{301}|aeb");
        press(&mut view, Key::Home);
        bind(&mut view, SetMark);
        press(&mut view, Key::Right);
        view.mark = Some(1..1);
        bind(&mut view, SwapWithMark);
        assert_eq!(shown(&view), "|e\u{301}aeb");
    }

    #[test]
    fn from_the_mark_to_the_cursor_it_selects_and_deletes() {
        // Without a mark there is only the selection.
        for binding in [SelectToMark, SwapWithMark, DeleteToMark] {
            let mut view = view_of("one| two");
            assert!(!bind(&mut view, binding), "{binding:?}");
            assert_eq!(shown(&view), "one| two");
        }
        let mut view = view_of("^one| two");
        assert!(bind(&mut view, DeleteToMark));
        assert_eq!(shown(&view), "| two");
        // It has set the mark where the text was.
        press(&mut view, Key::End);
        assert!(bind(&mut view, SelectToMark));
        assert_eq!(shown(&view), "^ two|");
        assert!(!bind(&mut view, SelectToMark));
        // Forward and back, and with a selection on the way.
        let mut view = view_of("one two| three");
        bind(&mut view, SetMark);
        press(&mut view, Key::Home);
        assert!(bind(&mut view, SelectToMark));
        assert_eq!(shown(&view), "^one two| three");
        press(&mut view, Key::End);
        press_with(&mut view, Key::Left, true);
        view.add_cursor(0, None);
        view.add_cursor(12, Some(13));
        assert!(bind(&mut view, DeleteToMark));
        assert_eq!(shown(&view), "one two|");
        assert_eq!(view.all_cursors().len(), 1);
        assert!(bind(&mut view, Yank));
        assert_eq!(shown(&view), "one two three|");
    }

    /// Whatever the bindings do at several cursors, those stay in the order of
    /// the text and between whole clusters, and undo leads back.
    #[test]
    fn random_bindings_leave_the_cursors_in_order_and_can_be_undone() {
        const WORDS: [&str; 9] = [
            "one ",
            "Two",
            "\u{E4}\u{DF}",
            "e\u{301}",
            "\u{1F468}\u{200D}\u{1F469}",
            "'s ",
            "\r\n",
            "\r\n\r\n",
            "\t(",
        ];
        const KEYS: [Key; 6] = [
            Key::Left,
            Key::Right,
            Key::Up,
            Key::Down,
            Key::Home,
            Key::End,
        ];
        let bindings = every_binding();
        let mut random = Random(0x9D_0B1D);
        let mut most = 0;
        for round in 0..200 {
            let count = 2 + random.below(40);
            let text: String = (0..count).map(|_| random.pick(&WORDS)).collect();
            let mut view = TextView::new(Rope::from(text.as_str()));
            view.line_ending = LineEnding::CrLf;
            for _ in 0..30 {
                let before = shown(&view);
                let action = match random.below(12) {
                    0 => {
                        command(&mut view, Command::AddCursorBelow);
                        "a cursor below".to_owned()
                    }
                    1 => {
                        typed(&mut view, "x");
                        "x".to_owned()
                    }
                    2..5 => {
                        let (key, shift) = (random.pick(&KEYS), random.below(2) == 0);
                        press_with(&mut view, key, shift);
                        format!("{key:?}, {shift}")
                    }
                    _ => {
                        let binding = random.pick(&bindings);
                        bind(&mut view, binding);
                        format!("{binding:?}")
                    }
                };
                let all = view.all_cursors();
                most = most.max(all.len());
                let clusters: Vec<usize> = crate::unicode::boundaries(&view.text.to_string());
                for pair in all.windows(2) {
                    assert!(pair[0].end() <= pair[1].start(), "{action} in {before:?}");
                }
                for cursor in &all {
                    let ends = [cursor.start(), cursor.end()];
                    assert!(
                        ends.iter()
                            .all(|end| *end == 0 || clusters.binary_search(end).is_ok()),
                        "{action} in {before:?} gives {:?} in round {round}",
                        shown(&view)
                    );
                }
            }
            while command(&mut view, Command::Redo) {}
            let end = view.text.to_string();
            while command(&mut view, Command::Undo) {}
            assert_eq!(view.text.to_string(), text, "round {round}");
            while command(&mut view, Command::Redo) {}
            assert_eq!(view.text.to_string(), end, "round {round}");
        }
        assert!(most > 3, "at most {most} cursors");
    }

    /// As after the keys that move the cursor.
    #[test]
    fn a_closing_bracket_is_typed_again_after_a_binding() {
        let mut view = view_of("|");
        typed(&mut view, "(");
        assert_eq!(shown(&view), "(|)");
        typed(&mut view, ")");
        assert_eq!(shown(&view), "()|");
        typed(&mut view, "(");
        bind(&mut view, SetMark);
        bind(&mut view, SelectToLineStart);
        bind(&mut view, SwapWithMark);
        assert_eq!(shown(&view), "()(|)");
        typed(&mut view, ")");
        assert_eq!(shown(&view), "()()|)");
    }

    #[test]
    fn a_binding_that_changes_the_text_says_so() {
        for binding in every_binding() {
            let mut view = view_of("oNe| tWo\nthree");
            bind(&mut view, SetMark);
            view.clip
                .borrow_mut()
                .killed
                .keep(vec!["four".to_owned()], false);
            press_with(&mut view, Key::Right, true);
            press_with(&mut view, Key::Right, true);
            let mut with_a_cursor = view_of("oNe| tWo\nthree");
            bind(&mut with_a_cursor, binding);
            bind(&mut view, binding);
            let changed = view.modified || with_a_cursor.modified;
            assert_eq!(binding.changes_text(), changed, "{binding:?}");
        }
    }
}
