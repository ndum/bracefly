//! Tests of the main button in the fields: of every kind of field, in windows with the
//! measures and the letters of real ones, at the letters that are drawn.

use super::super::driven::{folder, three_files};
use super::super::fields::contains;
use super::super::islands_tests::{SCREENS, Seen};
use super::super::origin;
use super::{Held, PACE};
use crate::frame::{Glyph, Quad};
use crate::testing::{Place, glyphs_of};
use crate::ui::{App, Command, Event, Key, Modifiers, MouseAction, PointerShape};
use std::time::Instant;

/// What is typed into the fields: the words begin at 0, 6 and 13, and a sign stands at 10.
const TEXT: &str = "alpha beta-2 gamma";

/// The fields of a window: the command that opens one, and how often Tab leads on.
const FIELDS: [(Command, usize); 9] = [
    (Command::Find, 0),
    (Command::Replace, 1),
    (Command::FindInFolder, 0),
    (Command::FindInFolder, 1),
    (Command::ReplaceInFolder, 1),
    (Command::CommandPalette, 0),
    (Command::Rename, 0),
    (Command::Settings, 0),
    (Command::SignIn, 0),
];

impl Seen {
    fn key(&mut self, key: Key, shift: bool) {
        let modifiers = Modifiers {
            shift,
            ..Modifiers::default()
        };
        self.send(&Event::Key { key, modifiers });
    }

    /// The main button at the point `(x, y)` of the window.
    fn button(&mut self, action: MouseAction, (x, y): (f32, f32), shift: bool) -> bool {
        let modifiers = Modifiers {
            shift,
            ..Modifiers::default()
        };
        self.send(&Event::Mouse {
            action,
            x,
            y,
            modifiers,
        })
    }

    /// So many clicks at one place.
    fn clicks(&mut self, count: u32, at: (f32, f32)) {
        for clicks in 1..=count {
            self.button(MouseAction::Press { clicks }, at, false);
            self.button(MouseAction::Release, at, false);
        }
    }

    /// The field that `command` opens, or the one so many `tabs` behind it, with `text`.
    fn field(place: &Place, screen: (f32, f32), (command, tabs): (Command, usize)) -> Self {
        let mut seen = Self::new(place, screen);
        seen.driven.open(place, "src/main.rs");
        seen.run(command);
        for _ in 0..tabs {
            seen.key(Key::Tab, false);
        }
        seen
    }

    /// Puts `text` in the place of what the field has.
    fn fill(&mut self, text: &str) {
        self.run(Command::SelectAll);
        self.driven.platform.clipboard = Some(text.to_owned());
        self.run(Command::Paste);
    }

    /// The letters that are drawn where the field with the keys says that its text is, from
    /// the left, each with its right edge.
    fn letters(&mut self) -> Vec<(Glyph, f32)> {
        let window = self.window;
        let inner = self.driven.workspace.islands(&window);
        let place = self.driven.workspace.place_of_the_keys(&inner);
        let place = place.expect("a field").moved(origin(&window));
        let font = window.interface;
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let bottom = place.top + place.lines as f32 * font.line_height;
        let frame = self.frame();
        let within = |glyphs: Vec<Glyph>| -> Vec<Glyph> {
            let is_there = |glyph: &Glyph| {
                (place.left - 0.5..place.right).contains(&glyph.x)
                    && (place.top..bottom).contains(&glyph.baseline)
            };
            glyphs.into_iter().filter(is_there).collect()
        };
        // The box at the top lies above everything else.
        let mut own = within(frame.overlay.glyphs.clone());
        if own.is_empty() {
            own = within(glyphs_of(&frame));
        }
        own.sort_by(|one, other| {
            let of = |glyph: &Glyph| (glyph.baseline, glyph.x);
            of(one).partial_cmp(&of(other)).expect("numbers")
        });
        let width = |glyph: &Glyph| font.taken(&glyph.character.to_string()) * font.cell_width;
        let with_edge = |glyph: Glyph| (glyph, glyph.x + width(&glyph));
        own.into_iter().map(with_edge).collect()
    }

    /// The point that is as far as `part` over the letter that stands at `index` in [`TEXT`].
    fn point(&mut self, index: usize, part: f32) -> (f32, f32) {
        let letters = self.letters();
        let shown: String = letters.iter().map(|(glyph, _)| glyph.character).collect();
        assert_eq!(shown, TEXT.replace(' ', ""));
        let blanks = TEXT[..index].matches(' ').count();
        let (glyph, right) = letters[index - blanks];
        let across = (right - glyph.x) * part;
        (glyph.x + across, glyph.baseline - 3.0)
    }

    /// The caret and the other end of the selection in the field with the keys, and what is
    /// selected.
    fn chosen(&mut self) -> (usize, usize, String) {
        let field = self.driven.workspace.field_of_the_keys().expect("a field");
        let (anchor, caret) = field.ends();
        (anchor, caret, field.selected())
    }

    /// The letters of the field with the keys that show as selected.
    fn marked(&mut self) -> String {
        let palette = self.window.palette();
        let frame = self.frame();
        let layers = frame.layers.iter().chain([&frame.overlay]);
        let quads = layers.flat_map(|layer| &layer.quads).chain(&frame.quads);
        let is_marked = |quad: &&Quad| quad.color == palette.selection;
        let quads: Vec<&Quad> = quads.filter(is_marked).collect();
        let letters = self.letters().into_iter();
        let marked = letters.filter(|(glyph, right)| {
            let (x, y) = (f32::midpoint(glyph.x, *right), glyph.baseline - 3.0);
            quads.iter().any(|quad| contains(&quad.rect, x, y))
        });
        marked.map(|(glyph, _)| glyph.character).collect()
    }

    /// The text of the field with the keys.
    fn text(&mut self) -> String {
        let field = self.driven.workspace.field_of_the_keys();
        field.expect("a field").text()
    }
}

#[test]
fn the_main_button_selects_in_every_field_as_in_the_text() {
    let place = three_files("selecting-fields");
    for screen in [SCREENS[1], SCREENS[3]] {
        for kind in FIELDS {
            let told = format!("{kind:?} at {screen:?}");
            let mut seen = Seen::field(&place, screen, kind);
            let before = seen.driven.whole_text();
            seen.fill(TEXT);
            // A press puts the caret at the nearer edge of a letter, and a second one, over
            // the last letter as well, takes its word. A third one takes everything.
            for (index, part, caret) in [(6, 0.25, 6), (6, 0.75, 7), (9, 0.25, 9), (9, 0.75, 10)] {
                let at = seen.point(index, part);
                seen.clicks(1, at);
                assert_eq!(seen.chosen(), (caret, caret, String::new()), "{told}");
                seen.clicks(2, at);
                assert_eq!(seen.chosen(), (6, 10, "beta".into()), "{told}");
                seen.clicks(3, at);
                assert_eq!(seen.chosen(), (0, 18, TEXT.into()), "{told}");
            }
            let at = seen.point(10, 0.5);
            seen.clicks(2, at);
            assert_eq!(seen.chosen().2, "-", "{told}");
            // Behind the text it is the last word.
            let (_, y) = seen.point(17, 0.5);
            let behind = (seen.letters().last().expect("letters").1 + 12.0, y);
            seen.clicks(2, behind);
            assert_eq!(seen.chosen().2, "gamma", "{told}");

            // A drag goes both ways from the press, and keeps the pointer of a text.
            let [first, last, start] =
                [(6, 0.25), (15, 0.75), (0, 0.25)].map(|(index, part)| seen.point(index, part));
            seen.button(MouseAction::Press { clicks: 1 }, first, false);
            assert!(seen.button(MouseAction::Drag, last, false), "{told}");
            assert_eq!(seen.chosen(), (6, 16, "beta-2 gam".into()), "{told}");
            assert!(!seen.button(MouseAction::Drag, last, false), "{told}");
            let shape = seen.driven.workspace.pointer_shape(2.0, 2.0, &seen.window);
            assert_eq!(shape, PointerShape::Text, "{told}");
            assert!(seen.button(MouseAction::Drag, start, false), "{told}");
            assert_eq!(seen.chosen(), (6, 0, "alpha ".into()), "{told}");
            seen.button(MouseAction::Release, start, false);
            // After the release the pointer selects no more.
            seen.button(MouseAction::Drag, last, false);
            assert_eq!(seen.chosen(), (6, 0, "alpha ".into()), "{told}");

            // Shift selects from the other end up to the press, and a drag goes on from there.
            seen.button(MouseAction::Press { clicks: 1 }, last, true);
            assert_eq!(seen.chosen(), (6, 16, "beta-2 gam".into()), "{told}");
            seen.button(MouseAction::Drag, start, false);
            assert_eq!(seen.chosen(), (6, 0, "alpha ".into()), "{told}");
            seen.button(MouseAction::Release, start, false);

            // After a double click the drag goes by words, which stay whole.
            seen.clicks(1, first);
            seen.button(MouseAction::Press { clicks: 2 }, first, false);
            seen.button(MouseAction::Drag, last, false);
            assert_eq!(seen.chosen(), (6, 18, "beta-2 gamma".into()), "{told}");
            seen.button(MouseAction::Drag, start, false);
            assert_eq!(seen.chosen(), (10, 0, "alpha beta".into()), "{told}");
            seen.button(MouseAction::Release, start, false);

            // What is selected shows as such, and typing takes its place.
            assert_eq!(seen.marked(), "alphabeta", "{told}");
            seen.typed("x");
            assert_eq!(seen.text(), "x-2 gamma", "{told}");
            assert_eq!(seen.driven.whole_text(), before, "{told}");
        }
    }
}

/// So many words from "w000" on, with a blank behind each.
fn words(count: usize) -> String {
    (0..count).map(|word| format!("w{word:03} ")).collect()
}

impl Seen {
    /// The first and the last word that show whole in the field with the keys.
    fn words(&mut self) -> (String, String) {
        let shown: String = self
            .letters()
            .iter()
            .map(|(glyph, _)| glyph.character)
            .collect();
        let starts: Vec<usize> = shown.match_indices('w').map(|(at, _)| at).collect();
        let whole = |at: &usize| shown.get(*at..at + 4).map(str::to_owned);
        let mut words = starts.iter().filter_map(whole);
        let first = words.next().expect("a word");
        (first.clone(), words.next_back().unwrap_or(first))
    }

    /// The point over the first letter of `word`, nearer to its left edge.
    fn over(&mut self, word: &str) -> (f32, f32) {
        let letters = self.letters();
        let shown: String = letters.iter().map(|(glyph, _)| glyph.character).collect();
        let (glyph, right) = letters[shown.find(word).expect("the word shows")];
        ((3.0 * glyph.x + right) / 4.0, glyph.baseline - 3.0)
    }
}

#[test]
fn a_long_text_stays_where_it_is_while_the_caret_shows() {
    let place = three_files("selecting-long");
    for kind in FIELDS {
        let mut seen = Seen::field(&place, SCREENS[3], kind);
        seen.fill(&words(100));
        // The end shows, where it was typed.
        let (first, last) = seen.words();
        assert_eq!(last, "w099", "{kind:?}");
        assert_ne!(first, "w000", "{kind:?}");
        let before = seen.letters();
        // A click in it moves nothing, and the second one takes the word below the pointer.
        let number: usize = first[1..].parse().expect("a number");
        let word = format!("w{:03}", number + 1);
        let at = seen.over(&word);
        seen.clicks(1, at);
        assert_eq!(seen.letters(), before, "{kind:?}");
        seen.clicks(2, at);
        assert_eq!(
            (seen.chosen().2, seen.letters()),
            (word, before.clone()),
            "{kind:?}"
        );
        // With the keys the caret goes to the edge, and the text only follows it beyond that,
        // by a few signs, so that one sees what stands before the caret.
        seen.clicks(1, at);
        while seen.letters() == before {
            seen.key(Key::Left, false);
        }
        let (_, caret, _) = seen.chosen();
        let after = seen.letters();
        seen.key(Key::Left, false);
        assert_eq!(seen.chosen().1, caret - 1, "{kind:?}");
        assert_eq!(seen.letters(), after, "{kind:?}");
        // The start and the end.
        seen.key(Key::Home, false);
        assert_eq!(seen.words().0, "w000", "{kind:?}");
        seen.key(Key::End, false);
        assert_eq!(seen.words().1, "w099", "{kind:?}");
        // What is deleted at the end lets the text before it come in.
        for _ in 0..50 {
            seen.key(Key::Backspace, false);
        }
        assert_eq!(seen.words().1, "w089", "{kind:?}");
        let field = seen.letters();
        assert_eq!(field.len(), before.len(), "{kind:?}");
    }
}

impl Seen {
    /// The drag of the field that is held goes to the point `(x, y)` of the window at the
    /// time `now`, which is none of the clock.
    fn drag_at(&mut self, (x, y): (f32, f32), now: Instant) -> bool {
        let (left, top) = origin(&self.window);
        let inner = self.driven.workspace.islands(&self.window);
        let workspace = &mut self.driven.workspace;
        let Some(Held::Field(held)) = workspace.pointer.held else {
            panic!("no field is held");
        };
        let changed = workspace.drag_in_field(held, (x - left, y - top), now, &inner);
        workspace.follow_field(&inner);
        changed
    }

    /// The time `now` has come for a drag that goes on by itself.
    fn time_passes(&mut self, now: Instant) -> bool {
        let inner = self.driven.workspace.islands(&self.window);
        let changed = self.driven.workspace.drag_on(now, &inner);
        self.driven.workspace.follow_field(&inner);
        changed
    }
}

/// What is dragged beyond an edge goes on by itself, at its own pace, and only as long as the
/// pointer is there and the text goes on.
#[test]
fn a_drag_beyond_the_edge_of_a_field_goes_on_with_the_time() {
    let place = three_files("selecting-beyond");
    for kind in FIELDS {
        let mut seen = Seen::field(&place, SCREENS[1], kind);
        // Somewhat more than the widest of them shows.
        let whole = words(60);
        seen.fill(&whole);
        let (first, _) = seen.words();
        let at = seen.over(&first);
        let from = whole.find(&first).expect("the word");
        seen.button(MouseAction::Press { clicks: 1 }, at, false);
        // To the left it goes sign by sign.
        let mut now = Instant::now();
        assert!(seen.drag_at((0.0, at.1), now), "{kind:?}");
        let (anchor, mut caret, _) = seen.chosen();
        assert_eq!(anchor, from, "{kind:?}");
        assert!(caret < from, "{kind:?}");
        // More moves of the pointer do not make it faster, and neither does an early look.
        let soon = now + PACE / 2;
        assert!(!seen.drag_at((1.0, at.1), soon), "{kind:?}");
        assert!(!seen.time_passes(soon), "{kind:?}");
        assert_eq!(seen.chosen().1, caret, "{kind:?}");
        let wait = seen.driven.workspace.drag_wait(soon);
        assert_eq!(wait, Some(PACE / 2), "{kind:?}");
        let mut steps = 0;
        loop {
            now += PACE;
            if !seen.time_passes(now) {
                break;
            }
            let (_, next, _) = seen.chosen();
            assert_eq!(next, caret - 1, "{kind:?}");
            (caret, steps) = (next, steps + 1);
        }
        // Until the start shows, where nothing waits any more.
        assert!(steps > 10, "{kind:?}: {steps}");
        assert_eq!((caret, seen.words().0), (0, "w000".into()), "{kind:?}");
        assert_eq!(seen.driven.workspace.drag_wait(now), None, "{kind:?}");
        // Back over the text it follows at once, whatever the time.
        let word = seen.over("w001");
        assert!(seen.drag_at(word, now), "{kind:?}");
        assert_eq!(seen.chosen().1, 5, "{kind:?}");
        // And to the right up to the end.
        #[expect(clippy::cast_precision_loss, reason = "the size of a window")]
        let right = seen.window.width as f32 - 1.0;
        seen.drag_at((right, at.1), now);
        for _ in 0..whole.len() {
            if seen.driven.workspace.drag_wait(now).is_none() {
                break;
            }
            now += PACE;
            seen.time_passes(now);
        }
        let chosen = (from, whole.len(), whole[from..].to_owned());
        assert_eq!(seen.chosen(), chosen, "{kind:?}");
        assert_eq!(seen.words().1, "w059", "{kind:?}");
        assert_eq!(seen.driven.workspace.drag_wait(now), None, "{kind:?}");
        seen.button(MouseAction::Release, (right, at.1), false);
        assert!(!seen.time_passes(now + 9 * PACE), "{kind:?}");
    }
}

#[test]
fn a_field_with_several_lines_takes_the_line_and_goes_on_above_and_below() {
    let place = three_files("selecting-lines");
    let lines: Vec<String> = (1..=8).map(|line| format!("w{line:03}")).collect();
    for kind in [(Command::Find, 0), (Command::FindInFolder, 0)] {
        let mut seen = Seen::field(&place, SCREENS[3], kind);
        seen.fill(&lines.join("\n"));
        assert_eq!(seen.words(), ("w004".into(), "w008".into()), "{kind:?}");
        // A press leaves the lines where they are, and three of them take one with its end.
        let at = seen.over("w005");
        seen.clicks(3, at);
        assert_eq!(seen.chosen().2, "w005\n", "{kind:?}");
        assert_eq!(seen.words(), ("w004".into(), "w008".into()), "{kind:?}");
        // A press on the edge of the field, above its first line, is one on that line.
        let first = seen.over("w004");
        seen.clicks(1, (first.0, first.1 - 14.0 * seen.window.scale));
        assert_eq!(seen.chosen().1 / 5, 3, "{kind:?}");
        assert_eq!(seen.words(), ("w004".into(), "w008".into()), "{kind:?}");
        // Above the field the drag goes on line by line, and so it does below it.
        let mut now = Instant::now();
        seen.button(MouseAction::Press { clicks: 1 }, at, false);
        for (y, end) in [
            (at.1 - 80.0, ("w001", "w005")),
            (at.1 + 180.0, ("w004", "w008")),
        ] {
            seen.drag_at((at.0, y), now);
            for _ in 0..9 {
                now += PACE;
                seen.time_passes(now);
            }
            assert_eq!(seen.words(), (end.0.into(), end.1.into()), "{kind:?}");
            assert_eq!(seen.driven.workspace.drag_wait(now), None, "{kind:?}");
        }
        let (anchor, caret, _) = seen.chosen();
        assert_eq!((anchor / 5, caret / 5), (4, 7), "{kind:?}");
    }
}

#[test]
fn a_drag_ends_with_what_is_typed_and_with_the_keys_of_its_field() {
    let place = three_files("selecting-ends");
    let mut seen = Seen::new(&place, SCREENS[1]);
    seen.driven.open(&place, "src/one.rs");
    seen.run(Command::Find);
    seen.fill(TEXT);
    seen.driven.open(&place, "src/main.rs");
    seen.run(Command::Replace);
    seen.key(Key::Tab, false);
    seen.fill(TEXT);
    let [first, last] = [6, 17].map(|index| seen.point(index, 0.25));
    let is_held = |seen: &Seen| matches!(seen.driven.workspace.pointer.held, Some(Held::Field(_)));
    seen.button(MouseAction::Press { clicks: 1 }, first, false);
    assert!(is_held(&seen));
    seen.typed("x");
    assert!(!is_held(&seen));
    seen.button(MouseAction::Drag, last, false);
    assert_eq!(
        (seen.text(), seen.chosen().2),
        ("alpha xbeta-2 gamma".into(), String::new())
    );
    // A text that got shorter by itself has no place for the old one.
    seen.fill(TEXT);
    seen.button(MouseAction::Press { clicks: 1 }, last, false);
    let field = seen.driven.workspace.field_of_the_keys();
    field.expect("a field").set("abc");
    seen.button(MouseAction::Drag, first, false);
    assert_eq!(seen.chosen(), (3, 3, String::new()));
    seen.button(MouseAction::Release, first, false);
    // Another program opens a file. Its text has the keys then, or the search in its bar, and
    // nothing is selected there.
    for (name, text) in [("readme.md", None), ("src/one.rs", Some(TEXT))] {
        seen.driven.go_to("main.rs");
        seen.run(Command::Replace);
        seen.key(Key::Tab, false);
        seen.fill(TEXT);
        seen.button(MouseAction::Press { clicks: 1 }, first, false);
        assert!(is_held(&seen), "{name}");
        seen.send(&Event::OpenPaths {
            paths: vec![place.join(name)],
            wait: None,
            routed: false,
        });
        let field = seen.driven.workspace.field_of_the_keys();
        let before = field.map(|field| (field.text(), field.ends()));
        assert_eq!(before.as_ref().map(|(own, _)| own.as_str()), text, "{name}");
        assert!(is_held(&seen), "{name}");
        seen.button(MouseAction::Drag, last, false);
        assert!(!is_held(&seen), "{name}");
        let field = seen.driven.workspace.field_of_the_keys();
        let after = field.map(|field| (field.text(), field.ends()));
        assert_eq!(after, before, "{name}");
        let selected = seen.driven.selected().1;
        assert_eq!(selected, "", "{name}");
    }
}

/// Shift extends the selection of the field that has the keys, and in another one a press is
/// one like any other. Each side of the text has a bar of its own.
#[test]
fn a_press_in_another_field_only_puts_the_caret_there() {
    let place = three_files("selecting-another");
    let mut seen = Seen::field(&place, SCREENS[1], (Command::Replace, 0));
    seen.fill(TEXT);
    let query = seen.point(6, 0.25);
    seen.key(Key::Tab, false);
    seen.fill(TEXT);
    let replacement = seen.point(13, 0.25);
    assert!(replacement.1 > query.1 + 10.0);
    seen.button(MouseAction::Press { clicks: 1 }, query, true);
    seen.button(MouseAction::Release, query, false);
    assert_eq!(seen.chosen(), (6, 6, String::new()));
    seen.button(MouseAction::Press { clicks: 1 }, replacement, true);
    seen.button(MouseAction::Release, replacement, false);
    assert_eq!(seen.chosen(), (13, 13, String::new()));
    // The text beside the bar has the keys, and a double click brings them back.
    seen.key(Key::Escape, false);
    seen.run(Command::Replace);
    seen.driven.workspace.leave_search();
    assert!(seen.driven.workspace.field_of_the_keys().is_none());
    seen.clicks(2, query);
    assert_eq!(seen.chosen().2, "beta");
}

/// The press that opens a box counts once, so that a double click does not do anything in it.
/// In the field of a box the second press counts.
#[test]
fn only_a_double_click_that_began_in_the_field_of_a_box_selects() {
    let place = three_files("selecting-box");
    let mut seen = Seen::field(&place, SCREENS[1], (Command::QuickOpen, 0));
    seen.fill("alpha beta");
    let at = seen.over("beta");
    // As if the first press had opened the box here.
    seen.driven.workspace.pressed_in_box = true;
    for clicks in [2, 3] {
        seen.button(MouseAction::Press { clicks }, at, false);
        assert_eq!(seen.chosen().2, "", "{clicks}");
    }
    seen.clicks(2, at);
    assert_eq!(seen.chosen().2, "beta");
    seen.clicks(3, at);
    assert_eq!(seen.chosen().2, "alpha beta");
    assert!(seen.driven.workspace.chooser.is_some());
}

/// A token shows as points, and a double click takes all of it: where its words end is for
/// nobody to see.
#[test]
fn a_double_click_selects_the_whole_token() {
    let place = three_files("selecting-token");
    let mut seen = Seen::field(&place, SCREENS[3], (Command::SignIn, 1));
    seen.key(Key::Enter, false);
    // Its letters are narrower than the points that stand for them.
    seen.fill("il-il il");
    let letters = seen.letters();
    let shown: String = letters.iter().map(|(glyph, _)| glyph.character).collect();
    assert_eq!(shown, "\u{2022}".repeat(8));
    let at = (letters[2].0.x + 1.0, letters[2].0.baseline - 3.0);
    seen.clicks(1, at);
    assert_eq!(seen.chosen(), (2, 2, String::new()));
    seen.clicks(2, at);
    assert_eq!(seen.chosen(), (0, 8, "il-il il".into()));
    // A drag selects sign by sign all the same.
    seen.button(MouseAction::Press { clicks: 1 }, at, false);
    let to = (letters[5].0.x + 1.0, at.1);
    seen.button(MouseAction::Drag, to, false);
    assert_eq!(seen.chosen(), (2, 5, "-il".into()));
}

/// The number of a setting is a field while it is typed: it stands in the middle between its
/// buttons, and its text begins where that leaves it.
#[test]
fn a_number_on_the_page_of_the_settings_is_such_a_field() {
    let place = three_files("selecting-number");
    for screen in [SCREENS[1], SCREENS[3]] {
        let mut seen = Seen::field(&place, screen, (Command::Settings, 0));
        seen.fill("font size");
        // A digit begins the number of the first row that is found.
        seen.key(Key::Down, false);
        seen.typed("1");
        assert!(seen.driven.workspace.is_typing_number(), "{screen:?}");
        seen.fill("123");
        let letters = seen.letters();
        let shown: String = letters.iter().map(|(glyph, _)| glyph.character).collect();
        assert_eq!(shown, "123", "{screen:?}");
        let over = |index: usize| (letters[index].0.x + 1.0, letters[index].0.baseline - 3.0);
        seen.button(MouseAction::Press { clicks: 1 }, over(1), false);
        seen.button(MouseAction::Drag, over(2), false);
        seen.button(MouseAction::Release, over(2), false);
        assert_eq!(seen.chosen(), (1, 2, "2".into()), "{screen:?}");
        seen.clicks(2, over(0));
        assert_eq!(seen.chosen(), (0, 3, "123".into()), "{screen:?}");
    }
}

/// The name is typed in its row, wherever the tree is scrolled to and however deep the row is.
#[test]
fn a_name_in_a_scrolled_tree_is_selected_where_it_shows() {
    let names: Vec<String> = (10..99).map(|n| format!("src/inner/f{n}.txt")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "one\n")).collect();
    let place = folder("selecting-scrolled", &files);
    let mut seen = Seen::new(&place, SCREENS[3]);
    seen.driven.open(&place, "src/inner/f90.txt");
    seen.run(Command::Rename);
    assert!(seen.driven.workspace.tree.as_ref().expect("a tree").first > 20);
    let shown = |seen: &mut Seen| -> String {
        let letters = seen.letters();
        letters.iter().map(|(glyph, _)| glyph.character).collect()
    };
    assert_eq!(shown(&mut seen), "f90.txt");
    let letters = seen.letters();
    let over = (letters[5].0.x + 1.0, letters[5].0.baseline - 3.0);
    seen.clicks(2, over);
    assert_eq!(seen.chosen(), (4, 7, "txt".into()));
    seen.typed("md");
    seen.key(Key::Enter, false);
    assert!(place.join("src/inner/f90.md").exists());
}

/// Each side of the text has a bar of its own, and a press in one gives it the keys.
#[test]
fn the_bar_of_the_other_side_takes_the_press_as_well() {
    let place = three_files("selecting-sides");
    let mut seen = Seen::field(&place, SCREENS[1], (Command::Find, 0));
    seen.window.width = 1900;
    seen.fill(TEXT);
    seen.driven.open(&place, "src/one.rs");
    seen.run(Command::MoveTab);
    seen.run(Command::Find);
    let right = seen.point(6, 0.25);
    seen.run(Command::OtherSide);
    seen.run(Command::Find);
    let left = seen.point(6, 0.25);
    assert!(right.0 > left.0 + 100.0, "{left:?} {right:?}");
    for at in [left, right, left] {
        seen.clicks(2, at);
        assert_eq!(seen.chosen(), (6, 10, "beta".into()));
        assert_eq!(seen.marked(), "beta");
        let shown = seen.letters()[5].0.x;
        assert!((shown - at.0).abs() < 8.0, "{shown} {at:?}");
    }
}
