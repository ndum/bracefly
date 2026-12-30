//! The outline of the active file in the box at the top: its functions, types
//! and headings in the order of the text, the one with the cursor chosen. What
//! is typed leaves those that have it, the best first; Enter or a click goes
//! there.
//!
//! The outline is made on a thread, so that the box is there at once also for a
//! long text.

use super::Workspace;
use super::chooser::Kind;
use super::slot::Slot;
use crate::frame::Viewport;
use crate::outline::{self, Place, Style};
use crate::ui::{Event, Platform};

/// The outline for the open box.
#[derive(Debug)]
pub(super) struct Outlining {
    /// The tab and the version of the text that it is of.
    of: (u64, u64),
    /// What the thread finds, until the box has it.
    coming: Slot<Vec<Place>>,
}

impl Workspace {
    /// Whether the active text can have an outline.
    pub(super) fn has_outline(&self) -> bool {
        self.active_text().is_some_and(|tab| {
            let language = tab.doc().view.language();
            language.definition().outline != Style::None
        })
    }

    /// Opens the box for the outline (Ctrl+F12); returns whether the text can
    /// have one.
    pub(super) fn open_outline(
        &mut self,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let opens =
            self.has_outline() && self.open_chooser(Kind::Outline(None), viewport, platform);
        if opens {
            self.make_outline(platform);
        }
        opens
    }

    /// Has a thread make the outline of the active text.
    fn make_outline(&mut self, platform: &mut dyn Platform) {
        let limits = self.settings().for_files().limits;
        let text = { self.active_view() }.map(|view| (view.text.clone(), view.language()));
        let text = self.active_version().zip(text);
        self.outlining = text.map(|(of, (text, language))| Outlining {
            of,
            coming: Slot::of(Event::Gathered, platform, move || {
                outline::of(&text, language, limits)
            }),
        });
    }

    /// Puts the outline into the box once it is there, and has it made again
    /// when somebody else changed the text; returns whether the box changed.
    pub(super) fn follow_outline(
        &mut self,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let Some(outlining) = &self.outlining else {
            return false;
        };
        if !self.lists_outline() {
            self.outlining = None;
            return false;
        }
        if self.active_version() != Some(outlining.of) {
            self.make_outline(platform);
            return false;
        }
        let Some(places) = outlining.coming.take() else {
            return false;
        };
        // Wherever it stands in its line, the cursor is in what that begins.
        let at = self.active_view().map_or(0, |view| {
            let line = view.text.byte_to_line(view.cursor);
            view.text.line_range(line).end
        });
        self.fill_outline(places, at, viewport);
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::Place;
    use crate::ui::{App as _, Command, Event, Key, Language};
    use crate::workspace::driven::{Driven, empty_window, folder, whole_window};

    const TIDE: &str = "use std::fmt;\n\nstruct Tide;\n\nimpl Tide {\n    fn high(&self) {\n    }\n\n    \
                        fn low(&self) {\n    }\n}\n\nfn main() {\n}\n";

    /// A window with this file in front.
    fn open(test: &str, name: &str, text: &str) -> (Place, Driven) {
        let place = folder(&format!("outline-{test}"), &[(name, text)]);
        let mut driven = Driven::new(&place);
        driven.open(&place, name);
        (place, driven)
    }

    /// The rows of the box below its field.
    fn rows(driven: &mut Driven) -> Vec<String> {
        let mut rows = driven.box_rows();
        rows.remove(0);
        rows
    }

    #[test]
    fn the_box_has_the_places_of_the_file_and_leads_there() {
        let (_place, mut driven) = open("go", "tide.rs", TIDE);
        for _ in 0..8 {
            driven.key(Key::Down);
        }
        assert!(driven.run(Command::Outline));
        assert_eq!(
            rows(&mut driven),
            ["Tide struct", "Tide impl", "high", "low", "main"]
        );
        // The one with the cursor is chosen, which stands above it.
        driven.key(Key::Enter);
        assert_eq!(driven.line(), 9);
        let place = driven.selected().1;
        assert_eq!(place, "");
        driven.run(Command::Outline);
        driven.key(Key::Down);
        driven.key(Key::Enter);
        assert_eq!(driven.line(), 13);
        // It is a jump, from which Back returns.
        driven.run(Command::Back);
        assert_eq!(driven.line(), 9);
        // What is typed finds a name by its start before one that only has it.
        driven.run(Command::Outline);
        driven.typed("i");
        assert_eq!(
            rows(&mut driven),
            ["Tide struct", "Tide impl", "high", "main"]
        );
        driven.typed("g");
        assert_eq!(rows(&mut driven), ["high"]);
        driven.key(Key::Enter);
        assert_eq!(driven.line(), 6);
        // The same key closes it.
        driven.run(Command::Outline);
        driven.run(Command::Outline);
        assert!(driven.is_closed());
    }

    /// Where the first letters of the rows below the field stand.
    fn lefts(driven: &mut Driven) -> Vec<f32> {
        let frame = driven.workspace.frame(&whole_window());
        let mut rows: Vec<(f32, f32)> = Vec::new();
        for glyph in &frame.overlay.glyphs {
            match rows.iter_mut().find(|(row, _)| *row == glyph.baseline) {
                Some((_, left)) => *left = left.min(glyph.x),
                None => rows.push((glyph.baseline, glyph.x)),
            }
        }
        rows.sort_by(|one, other| one.0.total_cmp(&other.0));
        rows.into_iter().skip(1).map(|(_, left)| left).collect()
    }

    #[test]
    fn what_lies_in_something_is_indented_until_one_types() {
        let (_place, mut driven) = open("indent", "tide.rs", TIDE);
        driven.run(Command::Outline);
        let cell = whole_window().interface.cell_width;
        let rows = lefts(&mut driven);
        let left = rows[0];
        let expected = [0.0, 0.0, 2.0, 2.0, 0.0].map(|cells| left + cells * cell);
        assert_eq!(rows, expected);
        // The names that are left stand below each other.
        driven.typed("i");
        assert!(lefts(&mut driven).iter().all(|own| *own == left));
    }

    #[test]
    fn a_name_that_begins_as_typed_comes_first() {
        let text = "fn the_tide() {}\nfn tide() {}\nfn at_tide() {}\nfn tidal() {}\n";
        let (_place, mut driven) = open("first", "tide.rs", text);
        driven.run(Command::Outline);
        driven.typed("tide");
        assert_eq!(rows(&mut driven), ["tide", "the_tide", "at_tide"]);
        // Each word has to be in it.
        driven.typed(" a");
        assert_eq!(rows(&mut driven), ["at_tide"]);
    }

    #[test]
    fn the_box_follows_a_text_that_another_window_changes() {
        let (place, mut driven) = open("follow", "tide.rs", TIDE);
        let mut other = driven.beside(&place, "tide.rs");
        driven.run(Command::Outline);
        driven.typed("main");
        other.run(Command::SelectAll);
        other.typed("fn ebb() {}");
        // The function is gone and the text ends before its place.
        driven.key(Key::Enter);
        assert!(driven.is_closed());
        driven.typed(" ");
        assert_eq!(driven.whole_text(), "fn ebb() {} ");
        driven.run(Command::Outline);
        assert_eq!(rows(&mut driven), ["ebb"]);
        other.key(Key::Enter);
        other.typed("fn flow() {}");
        driven.send(&Event::TextsChanged);
        assert_eq!(rows(&mut driven), ["ebb", "flow"]);
    }

    #[test]
    fn a_text_without_an_outline_has_no_box() {
        let (_place, mut driven) = open("none", "tide.txt", "fn high() {}\n");
        assert!(!driven.run(Command::Outline));
        assert!(!driven.workspace.can_run(Command::Outline));
        // One in which nothing is defined has an empty one.
        let (_place, mut driven) = open("empty", "tide.rs", "// nothing\n");
        assert!(driven.run(Command::Outline));
        assert!(rows(&mut driven).is_empty());
        driven.key(Key::Enter);
        assert!(!driven.is_closed());
        driven.key(Key::Escape);
        assert!(driven.is_closed());
        // Neither has a window without a text.
        let place = folder("outline-window", &[]);
        let mut empty = empty_window(&place, Language::English);
        assert!(!empty.run(Command::Outline));
        empty.run(Command::Settings);
        assert!(!empty.run(Command::Outline));
    }
}
