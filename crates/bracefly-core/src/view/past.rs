//! What stays of a view while no tab shows its file: the steps of undo and
//! redo, which live as long as the editor runs, and what the user chose for the
//! file by hand. The steps fit the text that they lead away from and no other,
//! so they come with a number that tells it apart. Of a large text that number
//! is made beside the windows, and a large text is freed there, so that its tab
//! closes at once.

use super::TextView;
use super::endings::Turn;
use crate::history::History;
use crate::indentation::Level;
use crate::lang::Language;
use crate::rope::Rope;
use crate::work::{self, Work};

/// What the user chose for a file by hand; `None` where it is as the file
/// and the settings have it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Choices {
    /// The language.
    pub(crate) language: Option<Language>,
    /// Whether long lines are wrapped.
    pub(crate) wrap: Option<bool>,
    /// One level of indentation.
    pub(crate) indentation: Option<Level>,
    /// Whether the file shows as text even when it is none.
    pub(crate) as_text: bool,
}

/// The steps of undo and redo of a text whose file is closed.
#[derive(Debug)]
pub(crate) struct Past {
    history: History,
    /// Those that changed the line ending of new lines.
    turns: Vec<Turn>,
    /// How long the text is that they lead away from.
    length: usize,
    /// Its digest.
    digest: Work<u64>,
}

/// The digest of `text`.
fn digest_of(text: Rope) -> Work<u64> {
    if text.len_bytes() > work::LARGE {
        Work::begin(0, move |_| text.digest())
    } else {
        Work::done(text.digest())
    }
}

impl TextView {
    /// What the user chose for the file by hand.
    pub(crate) fn choices(&self) -> Choices {
        Choices {
            language: self.language_chosen().then(|| self.language()),
            wrap: self.wrapping(),
            indentation: self.chosen_level(),
            as_text: self.as_text,
        }
    }

    /// Takes what is chosen in `choices` for the file.
    pub(crate) fn choose(&mut self, choices: Choices) {
        if let Some(language) = choices.language {
            self.choose_language(language);
        }
        if let Some(wrap) = choices.wrap {
            self.set_wrapping(wrap);
        }
        if let Some(level) = choices.indentation {
            self.choose_level(level);
        }
        self.as_text |= choices.as_text;
    }

    /// Takes the steps of undo and redo out of the view, whose file closes,
    /// as they lead away from what the file holds: changes that were not
    /// saved are steps to redo then. `None` without a step, or when none
    /// leads to what the file holds.
    pub(crate) fn take_past(&mut self) -> Option<Past> {
        let mut history = std::mem::take(&mut self.history);
        let mut text = self.text.clone();
        let is_known = history.go_to(self.saved.state, &mut text);
        (is_known && history.has_steps()).then(|| Past {
            history,
            turns: std::mem::take(&mut self.turns),
            length: text.len_bytes(),
            digest: digest_of(text),
        })
    }

    /// Lets go of the text of a view whose file closes.
    pub(crate) fn free(&mut self) {
        let length = self.text.len_bytes();
        let text = std::mem::take(&mut self.text);
        work::free_when_large((text, std::mem::take(&mut self.original)), length);
    }

    /// Gives the view, whose file was read just now, the steps of `past`,
    /// when they lead away from its text; returns whether they do. `digest` is
    /// that of the text, when it is known already.
    pub(crate) fn resume(&mut self, past: Past, digest: Option<u64>) -> bool {
        let digest = || digest.unwrap_or_else(|| self.text.digest());
        let is_same = self.text.len_bytes() == past.length && {
            past.digest.wait(None);
            past.digest.end().is_ok_and(|known| known == digest())
        };
        if is_same {
            self.history = past.history;
            self.turns = past.turns;
            self.mark_saved(self.version());
        }
        is_same
    }
}

#[cfg(test)]
mod tests {
    use crate::editorconfig::Properties;
    use crate::file::{LineEnding, TextFile};
    use crate::ui::{Command, Key};
    use crate::view::TextView;
    use crate::view::tests::{command, press, typed};
    use std::path::PathBuf;

    /// The view of a file that holds `text`.
    fn opened(text: &str) -> TextView {
        let file = TextFile::decode(text.as_bytes()).expect("text");
        TextView::of_file(file, PathBuf::from("a.txt"), Properties::default())
    }

    /// The text of `view` after each step of undo, or of redo, from here.
    fn steps(view: &mut TextView, step: Command) -> Vec<String> {
        let mut texts = Vec::new();
        while command(view, step) {
            texts.push(view.text.to_string());
        }
        texts
    }

    #[test]
    fn the_steps_go_on_where_the_file_was_closed() {
        let mut view = opened("one\n");
        typed(&mut view, "two ");
        typed(&mut view, "three ");
        command(&mut view, Command::Undo);
        view.mark_saved(view.version());
        let past = view.take_past().expect("steps");
        let mut again = opened("two one\n");
        assert!(again.resume(past, None));
        assert!(!again.modified && again.can_undo());
        assert_eq!(steps(&mut again, Command::Redo), ["two three one\n"]);
        assert!(again.modified);
        assert_eq!(steps(&mut again, Command::Undo), ["two one\n", "one\n"]);
        // What is typed now joins no step of before.
        let mut view = opened("");
        typed(&mut view, "one");
        view.mark_saved(view.version());
        let mut again = opened("one");
        assert!(again.resume(view.take_past().expect("a step"), None));
        press(&mut again, Key::End);
        typed(&mut again, "s");
        assert_eq!(steps(&mut again, Command::Undo), ["one", ""]);
    }

    #[test]
    fn changes_that_were_not_saved_are_steps_to_redo() {
        let mut view = opened("");
        typed(&mut view, "one ");
        view.mark_saved(view.version());
        typed(&mut view, "two ");
        typed(&mut view, "three");
        let mut again = opened("one ");
        assert!(again.resume(view.take_past().expect("steps"), None));
        assert!(!again.modified);
        assert_eq!(
            steps(&mut again, Command::Redo),
            ["one two ", "one two three"]
        );
        // The same when Undo had gone back behind what was saved.
        let mut view = opened("");
        typed(&mut view, "one ");
        typed(&mut view, "two ");
        view.mark_saved(view.version());
        while command(&mut view, Command::Undo) {}
        let mut again = opened("one two ");
        assert!(again.resume(view.take_past().expect("steps"), None));
        assert!(!again.modified);
        assert_eq!(steps(&mut again, Command::Undo), ["one ", ""]);
    }

    #[test]
    fn no_step_goes_to_another_text() {
        let past = || {
            let mut view = opened("one\n");
            typed(&mut view, "two ");
            view.mark_saved(view.version());
            view.take_past().expect("a step")
        };
        for other in ["two one", "two  one\n", "two onE\n"] {
            let mut view = opened(other);
            // Whoever makes the digest of the text.
            for digest in [None, Some(view.text.digest())] {
                assert!(!view.resume(past(), digest), "{other:?}");
                assert!(!view.can_undo() && !view.modified);
            }
        }
        let mut view = opened("two one\n");
        let digest = view.text.digest();
        assert!(!view.resume(past(), Some(digest ^ 1)));
        assert!(view.resume(past(), Some(digest)) && view.can_undo());
        // None leads to what was saved: that step was typed over.
        let mut view = opened("");
        typed(&mut view, "one");
        view.mark_saved(view.version());
        command(&mut view, Command::Undo);
        typed(&mut view, "two");
        assert!(view.take_past().is_none());
        // And there is nothing to keep of a text that nobody changed.
        assert!(opened("one\n").take_past().is_none());
    }

    #[test]
    fn a_step_turns_the_line_ending_of_new_lines_back_after_the_file_was_closed() {
        let mut view = opened("one\ntwo\n");
        view.turn_endings(LineEnding::CrLf);
        view.mark_saved(view.version());
        let mut again = opened("one\r\ntwo\r\n");
        assert!(again.resume(view.take_past().expect("a step"), None));
        assert_eq!(again.line_ending, LineEnding::CrLf);
        assert!(command(&mut again, Command::Undo));
        assert_eq!(again.text.to_string(), "one\ntwo\n");
        assert_eq!(again.line_ending, LineEnding::Lf);
    }
}
