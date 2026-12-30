//! The key bindings of macOS in the fields, with the rules of
//! [`crate::bindings`]. In a field a binding only selects; what changes the
//! text goes on as typing or as Delete, so that whatever the field belongs to
//! follows it as it follows the keys.

use std::rc::Rc;

use super::Workspace;
use super::input::Input;
use crate::bindings::{Deed, deed};
use crate::frame::Viewport;
use crate::killed::Killed;
use crate::ui::{Binding, Command, Event, Key, Modifiers, Platform};

impl Input {
    /// Does what `binding` asks for as far as it only selects; returns the
    /// event that does the rest. What that one deletes as far as some place
    /// joins `killed`.
    fn bind(&mut self, binding: Binding, killed: &mut Killed) -> Option<Event> {
        match binding {
            Binding::Yank => {
                let text = killed.piece(0, 1);
                return (!text.is_empty()).then(|| Event::Text(text.into_owned()));
            }
            Binding::SetMark => {
                self.set_mark();
                return None;
            }
            Binding::SelectToMark => {
                self.select_to_mark();
                return None;
            }
            Binding::DeleteToMark => self.select_to_mark(),
            Binding::SwapWithMark => {
                if let Some((start, end)) = self.mark() {
                    self.set_mark();
                    self.select(start, end);
                }
                return None;
            }
            _ => {}
        }
        match deed(binding, self, (self.anchor(), self.caret())) {
            Deed::Delete(range) if range.is_empty() => None,
            Deed::Delete(range) => {
                self.select(range.start, range.end);
                if binding.deletes_as_far() {
                    killed.keep(vec![self.selected()], binding.deletes_before());
                }
                Some(Event::Key {
                    key: Key::Delete,
                    modifiers: Modifiers::default(),
                })
            }
            Deed::Write(range, text) => {
                self.select(range.start, range.end);
                Some(Event::Text(text))
            }
            Deed::Select(anchor, caret) => {
                self.select(anchor, caret);
                None
            }
        }
    }
}

impl Workspace {
    /// Does in the field that has the keys what `event`, a key binding of
    /// macOS, asks for; returns whether anything changed, and `None` for
    /// another event or without such a field.
    pub(super) fn binding_in_field(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let binding = match event {
            Event::Command(Command::Binding(binding)) => *binding,
            // ⌘ ⌫, which deletes a line in the text, deletes in a field as far
            // as the start of the line, as in every field of macOS.
            Event::Command(Command::DeleteLine) if platform.has_keys_of_macos() => {
                Binding::DeleteToRowStart
            }
            _ => return None,
        };
        let clip = Rc::clone(&self.editor.borrow().clip);
        let field = self.field_of_the_keys()?;
        let before = (field.anchor(), field.caret());
        let rest = field.bind(binding, &mut clip.borrow_mut().killed);
        let selected = before != (field.anchor(), field.caret());
        // Another key closes the list of what stood in the field before.
        self.recall = None;
        let changed = rest.is_some_and(|event| self.handle_event(&event, viewport, platform));
        Some(selected | changed)
    }

    /// The next deletion begins a text of its own for Yank, unless `event`
    /// is one that joins the last.
    pub(super) fn end_deletions(&self, event: &Event) {
        let joins = match event {
            Event::Command(Command::Binding(binding)) => binding.deletes_as_far(),
            _ => !event.is_input(),
        };
        if !joins {
            self.editor.borrow().clip.borrow_mut().killed.end();
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::Place;
    use crate::ui::Binding::{self, *};
    use crate::ui::{Command, Event, Key};
    use crate::workspace::Keys;
    use crate::workspace::driven::{Driven, folder};

    /// A window with the keys of macOS and the file `a.txt` with `text`.
    fn on_a_mac(test: &str, text: &str) -> (Place, Driven) {
        let place = folder(&format!("bindings-{test}"), &[("a.txt", text)]);
        let mut driven = Driven::new(&place);
        driven.platform.mac_keys = true;
        driven.open(&place, "a.txt");
        (place, driven)
    }

    fn bind(driven: &mut Driven, binding: Binding) -> bool {
        driven.run(Command::Binding(binding))
    }

    /// What stands in the field that has the keys, and what of it is
    /// selected.
    fn field(driven: &mut Driven) -> (String, String) {
        let field = driven.workspace.field_of_the_keys().expect("a field");
        (field.text(), field.selected())
    }

    #[test]
    fn every_field_knows_the_bindings() {
        let (_place, mut driven) = on_a_mac("fields", "text\n");
        for opens in [
            Command::Find,
            Command::Replace,
            Command::FindInFolder,
            Command::CommandPalette,
            Command::Rename,
            Command::GoToLine,
        ] {
            driven.run(opens);
            driven.run(Command::SelectAll);
            driven.typed("one two");
            let holds = |driven: &mut Driven, text: &str, selected: &str| {
                let expected = (text.to_owned(), selected.to_owned());
                assert_eq!(field(driven), expected, "{opens:?}");
            };
            assert!(bind(&mut driven, SelectWord), "{opens:?}");
            holds(&mut driven, "one two", "two");
            assert!(bind(&mut driven, Uppercase), "{opens:?}");
            holds(&mut driven, "one TWO", "");
            assert!(bind(&mut driven, Transpose), "{opens:?}");
            holds(&mut driven, "one TOW", "");
            for _ in 0..4 {
                driven.key(Key::Left);
            }
            assert!(bind(&mut driven, DeleteToLineEnd), "{opens:?}");
            holds(&mut driven, "one", "");
            assert!(!bind(&mut driven, DeleteToLineEnd), "{opens:?}");
            driven.key(Key::Home);
            assert!(bind(&mut driven, Yank), "{opens:?}");
            holds(&mut driven, " TOWone", "");
            // ⌘ ⌫ deletes as far as the start, which can be put in again too.
            assert!(driven.run(Command::DeleteLine), "{opens:?}");
            holds(&mut driven, "one", "");
            assert!(!driven.run(Command::DeleteLine), "{opens:?}");
            driven.key(Key::End);
            bind(&mut driven, Yank);
            holds(&mut driven, "one TOW", "");
            // Each change is a step of undo, which selects what comes back.
            driven.run(Command::Undo);
            driven.run(Command::Undo);
            holds(&mut driven, " TOWone", " TOW");
            // The mark is where the caret was.
            driven.key(Key::Right);
            bind(&mut driven, SetMark);
            assert!(!bind(&mut driven, SwapWithMark), "{opens:?}");
            driven.key(Key::End);
            assert!(bind(&mut driven, SelectToMark), "{opens:?}");
            holds(&mut driven, " TOWone", "one");
            assert!(bind(&mut driven, DeleteToMark), "{opens:?}");
            holds(&mut driven, " TOW", "");
            // Nothing scrolls, and nothing happens to the text of the file.
            assert!(!bind(&mut driven, Center), "{opens:?}");
            assert!(!bind(&mut driven, ScrollRowDown), "{opens:?}");
            driven.run(Command::SelectAll);
            driven.key(Key::Delete);
            driven.key(Key::Escape);
            driven.key(Key::Escape);
            driven.workspace.keys = Keys::Text;
            assert_eq!(driven.whole_text(), "text\n", "{opens:?}");
        }
    }

    #[test]
    fn a_field_with_several_lines_has_each_of_them() {
        let (_place, mut driven) = on_a_mac("lines", "text\n");
        driven.run(Command::Find);
        let new_line = Event::Key {
            key: Key::Enter,
            modifiers: crate::ui::Modifiers {
                shift: true,
                control: true,
                alt: false,
            },
        };
        driven.typed("one");
        driven.send(&new_line);
        driven.typed("two");
        driven.send(&new_line);
        driven.typed("three");
        driven.key(Key::Up);
        for (binding, text, selected) in [
            (SelectLine, "one\ntwo\nthree", "two\n"),
            (SelectToLineEnd, "one\ntwo\nthree", "two\nthree"),
        ] {
            assert!(bind(&mut driven, binding));
            assert_eq!(field(&mut driven), (text.to_owned(), selected.to_owned()));
        }
        driven.key(Key::Left);
        for (binding, text) in [
            (DeleteToRowEnd, "one\n\nthree"),
            (DeleteToRowEnd, "one\nthree"),
            (DeleteToRowStart, "onethree"),
            (DeleteToRowStart, "three"),
            (Yank, "one\ntwo\nthree"),
        ] {
            assert!(bind(&mut driven, binding));
            assert_eq!(field(&mut driven).0, text, "{binding:?}");
        }
        // The caret and the mark change places, there and back.
        let caret = |driven: &mut Driven| {
            let field = driven.workspace.field_of_the_keys();
            field.expect("a field").caret()
        };
        assert_eq!(caret(&mut driven), "one\ntwo\n".len());
        bind(&mut driven, SetMark);
        driven.key(Key::Up);
        driven.key(Key::Up);
        for at in [8, 0, 8] {
            assert!(bind(&mut driven, SwapWithMark));
            assert_eq!(caret(&mut driven), at);
        }
    }

    #[test]
    fn what_a_field_belongs_to_follows_a_binding() {
        // The search in the file finds what is left in the field.
        let (_place, mut driven) = on_a_mac("follow", "one two\none\n");
        driven.run(Command::Find);
        driven.typed("one two");
        assert_eq!(driven.selected().1, "one two");
        for _ in 0..4 {
            driven.key(Key::Left);
        }
        bind(&mut driven, DeleteToLineEnd);
        assert_eq!(driven.selected().1, "one");
        // The palette lists what is left, and Enter runs it.
        driven.run(Command::CommandPalette);
        driven.typed("save as nothing");
        for _ in 0.." nothing".len() {
            driven.key(Key::Left);
        }
        bind(&mut driven, DeleteToLineEnd);
        assert_eq!(field(&mut driven).0, "save as");
        driven.key(Key::Enter);
        assert_eq!(driven.platform.suggested.len(), 1);
        // The number of a setting goes on being typed.
        driven.run(Command::Settings);
        driven.key(Key::Down);
        driven.typed("1");
        driven.typed("9");
        assert!(bind(&mut driven, Transpose));
        assert_eq!(field(&mut driven).0, "91");
        driven.run(Command::DeleteLine);
        assert_eq!(field(&mut driven).0, "");
        driven.key(Key::Escape);
    }

    #[test]
    fn the_text_gets_what_a_field_deleted_and_the_other_way_round() {
        let (_place, mut driven) = on_a_mac("both", "one two\nthree\n");
        driven.run(Command::Find);
        driven.typed("four");
        assert!(bind(&mut driven, DeleteToLineStart));
        driven.key(Key::Escape);
        assert!(bind(&mut driven, Yank));
        assert_eq!(driven.whole_text(), "fourone two\nthree\n");
        assert!(bind(&mut driven, DeleteToLineEnd));
        driven.run(Command::Find);
        assert!(bind(&mut driven, Yank));
        assert_eq!(field(&mut driven).0, "one two");
        // What deletes no more than the selection keeps nothing.
        bind(&mut driven, SelectWord);
        assert!(bind(&mut driven, DeleteSelection));
        assert_eq!(field(&mut driven).0, "one ");
        bind(&mut driven, Yank);
        assert_eq!(field(&mut driven).0, "one one two");
    }

    #[test]
    fn deletions_join_only_in_a_row() {
        let (_place, mut driven) = on_a_mac("row", "one\ntwo\nthree\nfour\n");
        bind(&mut driven, DeleteToLineEnd);
        // What the window does by itself is nothing in between.
        driven.send(&Event::Tick);
        driven.send(&Event::Focus(true));
        bind(&mut driven, DeleteToLineEnd);
        assert_eq!(driven.whole_text(), "two\nthree\nfour\n");
        bind(&mut driven, Yank);
        assert_eq!(driven.whole_text(), "one\ntwo\nthree\nfour\n");
        driven.run(Command::Undo);
        driven.key(Key::Down);
        bind(&mut driven, DeleteToLineEnd);
        assert_eq!(driven.whole_text(), "two\n\nfour\n");
        bind(&mut driven, Yank);
        assert_eq!(driven.whole_text(), "two\nthree\nfour\n");
        // A binding that deletes nothing for Yank ends the row as well.
        bind(&mut driven, SelectLine);
        bind(&mut driven, DeleteToLineEnd);
        bind(&mut driven, SelectWord);
        bind(&mut driven, DeleteToLineEnd);
        bind(&mut driven, Yank);
        assert_eq!(driven.whole_text(), "two\nfour\n");
        // One that finds nothing to delete leaves what is kept.
        driven.key(Key::Down);
        assert!(!bind(&mut driven, DeleteToLineEnd));
        bind(&mut driven, Yank);
        assert_eq!(driven.whole_text(), "two\nfour\nfour");
    }

    #[test]
    fn the_keys_of_the_tree_leave_the_text_alone() {
        let (_place, mut driven) = on_a_mac("tree", "one two\n");
        driven.run(Command::Find);
        driven.typed("one");
        driven.choose_in_tree("a.txt");
        // The bar lets go of the keys first.
        bind(&mut driven, SelectWord);
        for binding in [DeleteToLineEnd, Yank, Uppercase, SelectWord] {
            assert!(!bind(&mut driven, binding), "{binding:?}");
        }
        assert_eq!(driven.whole_text(), "one two\n");
        assert_eq!(driven.workspace.search.query().0, "one");
    }

    #[test]
    fn the_list_of_a_field_closes_and_the_binding_counts() {
        let (_place, mut driven) = on_a_mac("list", "one two\n");
        driven.run(Command::Find);
        driven.typed("one");
        driven.key(Key::Enter);
        driven.run(Command::ShrinkSelection);
        assert!(driven.workspace.recall.is_some());
        assert!(bind(&mut driven, SelectWord));
        assert!(driven.workspace.recall.is_none());
        assert_eq!(field(&mut driven).1, "one");
        driven.run(Command::ShrinkSelection);
        assert!(bind(&mut driven, Center), "the list goes");
        assert!(driven.workspace.recall.is_none());
    }

    #[test]
    fn a_protected_text_stays_and_back_returns_from_the_mark() {
        let lines: String = (0..200).map(|line| format!("{line}\n")).collect();
        let (place, mut driven) = on_a_mac("jump", &lines);
        bind(&mut driven, SetMark);
        driven.send(&Event::Key {
            key: Key::End,
            modifiers: crate::ui::Modifiers {
                control: true,
                ..crate::ui::Modifiers::default()
            },
        });
        assert_eq!(driven.line(), 201);
        assert!(bind(&mut driven, SwapWithMark));
        assert_eq!(driven.line(), 1);
        driven.run(Command::Back);
        assert_eq!(driven.line(), 201);
        driven.run(Command::Forward);
        let path = place.join("a.txt");
        let mut permissions = std::fs::metadata(&path).expect("a file").permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&path, permissions.clone()).expect("a mark");
        driven.send(&Event::FilesChanged);
        assert!(bind(&mut driven, DeleteToLineEnd), "the bar comes");
        assert_eq!(driven.whole_text(), lines);
        assert!(!driven.notice().is_empty());
        assert!(bind(&mut driven, SelectLine));
        assert_eq!(driven.selected().1, "0\n");
        #[expect(
            clippy::permissions_set_readonly_false,
            reason = "the folder is deleted after the test"
        )]
        permissions.set_readonly(false);
        std::fs::set_permissions(&path, permissions).expect("no mark");
    }
}
