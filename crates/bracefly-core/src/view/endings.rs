//! Giving every line of a text the same line ending, as one step of undo. Which
//! ending Enter inserts changes with it, and Undo and Redo of the step turn
//! that back too, as they do for a text that was loaded again with other line
//! endings. After a step that brought another indentation they look for that
//! anew.

use super::TextView;
use crate::file::{Endings, LineEnding};
use crate::history::State;
use crate::indentation::Indentation;
use crate::replacements::Replacements;
use crate::rope::Rope;

/// The state of a text, with the line ending and the indentation of its new
/// lines then.
type Moment = (State, LineEnding, Indentation);

/// A step of undo that changed one of these: where it came from and where it
/// led.
pub(super) type Turn = (Moment, Moment);

/// The places of `text` that change when every line ends with `ending`. All
/// the carriage returns right before a line feed belong to its line ending
/// when that becomes a line feed, so that none is left to form another CRLF.
fn places(text: &Rope, ending: LineEnding) -> Replacements {
    let mut places = Replacements::default();
    // The carriage returns right before the byte at `at`.
    let mut returns = 0;
    let bytes = text.chunks(0..text.len_bytes()).flat_map(str::bytes);
    for (at, byte) in bytes.enumerate() {
        match (byte, ending) {
            (b'\r', _) => {
                returns += 1;
                continue;
            }
            (b'\n', LineEnding::Lf) if returns > 0 => places.push(at - returns..at, |_| ()),
            (b'\n', LineEnding::CrLf) if returns == 0 => places.push(at..at, |out| out.push('\r')),
            _ => {}
        }
        returns = 0;
    }
    places
}

impl TextView {
    /// How many lines of the text end in each way.
    pub(crate) fn endings(&self) -> Endings {
        self.text.summary().into()
    }

    /// Gives every line of the text, and the new ones from now on, the line
    /// ending `ending`.
    pub(crate) fn turn_endings(&mut self, ending: LineEnding) {
        let before = self.moment();
        self.replace_ranges(&places(&self.text, ending));
        self.line_ending = ending;
        self.note_turn(before);
    }

    /// The state of the text and how its new lines end and begin.
    pub(super) fn moment(&self) -> Moment {
        (self.history.state(), self.line_ending, self.indentation)
    }

    /// Notes that a step of undo led from `before` to the present, when new
    /// lines end or begin otherwise since.
    pub(super) fn note_turn(&mut self, before: Moment) {
        let after = self.moment();
        if before.0 != after.0 && (before.1, before.2) != (after.1, after.2) {
            self.turns.push((before, after));
        }
    }

    /// The state `from` of the text is the present one now, because the step
    /// that led to it has grown.
    pub(super) fn rename_state(&mut self, from: State) {
        let now = self.history.state();
        for (before, after) in &mut self.turns {
            for moment in [before, after] {
                if moment.0 == from {
                    moment.0 = now;
                }
            }
        }
    }

    /// Undo or Redo of a step that led from the state `from` to the present
    /// one: new lines get the ending that they had there, and the indentation
    /// that the text shows now, unless the user chose one.
    pub(super) fn follow_turn(&mut self, from: State) {
        let now = self.history.state();
        let mut is_other = false;
        for (before, after) in &self.turns {
            let there = if (after.0, before.0) == (from, now) {
                before
            } else if (before.0, after.0) == (from, now) {
                after
            } else {
                continue;
            };
            self.line_ending = there.1;
            is_other |= before.2 != after.2;
        }
        if is_other {
            self.detect_indentation();
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::file::{LineEnding, TextFile};
    use crate::rope::Rope;
    use crate::testing::{Random, TestPlatform, viewport};
    use crate::ui::{App, Command, Event, Key, Modifiers};
    use crate::view::TextView;

    fn handle(view: &mut TextView, event: &Event) {
        view.handle(event, &viewport(160), &mut TestPlatform::default());
    }

    fn view(text: &str) -> TextView {
        let mut view = TextView::new(Rope::from(text));
        view.line_ending = view.endings().most();
        view
    }

    #[test]
    fn every_line_gets_the_chosen_ending_in_one_step_of_undo() {
        let mut view = view("a\r\nb\nc\r\n\nlast");
        assert_eq!(view.line_ending, LineEnding::Lf);
        assert!(view.endings().mixed());
        view.cursor = 5;
        view.turn_endings(LineEnding::CrLf);
        assert_eq!(view.text.to_string(), "a\r\nb\r\nc\r\n\r\nlast");
        assert_eq!((view.cursor, view.line_ending), (6, LineEnding::CrLf));
        assert!(!view.endings().mixed() && view.modified);
        view.turn_endings(LineEnding::Lf);
        assert_eq!(view.text.to_string(), "a\nb\nc\n\nlast");
        assert_eq!((view.cursor, view.line_ending), (4, LineEnding::Lf));
        // Enter inserts the ending that belongs to the text.
        handle(&mut view, &Event::Command(Command::Undo));
        assert_eq!(view.text.to_string(), "a\r\nb\r\nc\r\n\r\nlast");
        assert_eq!(view.line_ending, LineEnding::CrLf);
        handle(&mut view, &Event::Command(Command::Undo));
        assert_eq!(view.text.to_string(), "a\r\nb\nc\r\n\nlast");
        assert_eq!(view.line_ending, LineEnding::Lf);
        assert!(!view.modified);
        handle(&mut view, &Event::Command(Command::Redo));
        assert_eq!(view.line_ending, LineEnding::CrLf);
        let enter = Event::Key {
            key: Key::Enter,
            modifiers: Modifiers::default(),
        };
        handle(&mut view, &enter);
        assert_eq!(view.text.to_string(), "a\r\nb\r\n\r\nc\r\n\r\nlast");
        // Undo of a step that turned nothing over leaves the ending.
        handle(&mut view, &Event::Command(Command::Undo));
        assert_eq!(view.line_ending, LineEnding::CrLf);
    }

    #[test]
    fn a_text_whose_lines_end_so_already_changes_only_for_new_lines() {
        for text in ["", "no line break", "a\r"] {
            let mut view = view(text);
            view.turn_endings(LineEnding::CrLf);
            assert_eq!(view.text.to_string(), text);
            assert_eq!(view.line_ending, LineEnding::CrLf);
            assert!(!view.modified && !view.can_undo());
        }
        let mut view = view("a\r\nb\r\n");
        view.turn_endings(LineEnding::CrLf);
        assert!(!view.can_undo());
    }

    #[test]
    fn carriage_returns_before_a_line_feed_go_together_and_the_others_stay() {
        let mut view = view("a\r\r\nb\rc\r\n\r");
        view.turn_endings(LineEnding::Lf);
        assert_eq!(view.text.to_string(), "a\nb\rc\n\r");
        handle(&mut view, &Event::Command(Command::Undo));
        view.turn_endings(LineEnding::CrLf);
        assert_eq!(view.text.to_string(), "a\r\r\nb\rc\r\n\r");
    }

    #[test]
    fn a_text_loaded_again_takes_its_line_ending_back_with_undo() {
        let mut view = view("a\nb\n");
        view.reload(TextFile::decode(b"a\r\nb\r\nc\r\n").expect("text"));
        assert_eq!(view.line_ending, LineEnding::CrLf);
        handle(&mut view, &Event::Command(Command::Undo));
        assert_eq!(view.text.to_string(), "a\nb\n");
        assert_eq!(view.line_ending, LineEnding::Lf);
        handle(&mut view, &Event::Command(Command::Redo));
        assert_eq!(view.line_ending, LineEnding::CrLf);
    }

    #[test]
    fn random_texts_turn_over_as_a_plain_replace_does() {
        let mut random = Random(0x0E0E_1234_5678_9ABC);
        for round in 0..300 {
            let pieces = random.below(60);
            let text: String = (0..pieces)
                .map(|_| random.pick(&["a", "ä", "\n", "\r\n", "\r", "xy"]))
                .collect();
            let mut view = view(&text);
            let mut lf = text.clone();
            while lf.contains("\r\n") {
                lf = lf.replace("\r\n", "\n");
            }
            view.turn_endings(LineEnding::Lf);
            assert_eq!(view.text.to_string(), lf, "round {round}");
            if view.can_undo() {
                handle(&mut view, &Event::Command(Command::Undo));
            }
            assert_eq!(view.text.to_string(), text);
            // What stands before a line feed is one carriage return at
            // least.
            let mut crlf = String::new();
            for character in text.chars() {
                if character == '\n' && !crlf.ends_with('\r') {
                    crlf.push('\r');
                }
                crlf.push(character);
            }
            view.turn_endings(LineEnding::CrLf);
            assert_eq!(view.text.to_string(), crlf, "round {round}");
            assert!(!view.endings().mixed());
        }
    }
}
