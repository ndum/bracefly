//! What the settings say of every text: what shows beside and behind it, where
//! it wraps, what typing adds, and what a save makes of it.

use std::path::PathBuf;

use super::beside::{Beside, PointState};
use super::tests::{command, press, typed, viewport};
use super::{Extras, TextView};
use crate::editorconfig::Properties;
use crate::file::{LineEnding, TextFile};
use crate::frame::{Color, Frame, Rect, Viewport};
use crate::lang::Language;
use crate::rope::Rope;
use crate::settings::{ForFiles, Where};
use crate::testing::{quads_of, turn};
use crate::theme::DARK;
use crate::ui::{App, Command, Key};
use crate::view::tests::TestPlatform;

/// What the settings say after `change` of what they say at the start.
fn with(change: impl FnOnce(&mut ForFiles)) -> Properties {
    let mut properties = Properties::default();
    change(&mut properties.settings);
    properties
}

/// `text` in Rust with these settings.
fn view(text: &str, properties: Properties) -> TextView {
    let file = TextFile::decode(text.as_bytes()).expect("text");
    let path = PathBuf::from("/a.rs");
    TextView::of_file(file, path, properties)
}

/// The characters of layer `layer` of `frame` in `color`, each with its place.
fn signs(frame: &Frame, layer: usize, color: Color) -> Vec<(char, f32)> {
    let glyphs = frame.layers[layer].glyphs.iter();
    let own = glyphs.filter(|glyph| glyph.color == color);
    own.map(|glyph| (glyph.character, glyph.x)).collect()
}

/// The shapes of `frame` in `color`.
fn shapes(frame: &Frame, color: Color) -> Vec<Rect> {
    let quads = quads_of(frame).into_iter();
    quads
        .filter(|quad| quad.color == color)
        .map(|quad| quad.rect)
        .collect()
}

#[test]
fn without_numbers_a_narrow_strip_stays_for_the_breakpoints() {
    let window = viewport(64);
    let text = "a\n".repeat(120);
    let mut usual = view(&text, Properties::default());
    let mut bare = view(&text, with(|settings| settings.numbers = false));
    // Three digits and two cells of room, and one digit and that room.
    assert_eq!(usual.text_left(&window) - bare.text_left(&window), 16.0);
    let numbers = |view: &mut TextView| {
        let frame = view.frame(&window);
        frame.layers[0].glyphs.len()
    };
    assert_eq!((numbers(&mut usual), numbers(&mut bare)), (4, 0));
    let beside = Beside {
        points: vec![(1, PointState::Set)],
        ..Beside::default()
    };
    let extras = Extras {
        beside: Some(&beside),
        ..Extras::default()
    };
    let frame = bare.frame_with(&window, extras, Vec::new());
    assert!(frame.layers[0].glyphs.is_empty());
    let point = shapes(&frame, DARK.point);
    assert_eq!(point.len(), 1);
    // All of it lies left of the text, where a press finds its line.
    let left = bare.text_left(&window);
    assert!(point[0].x >= 0.0 && point[0].x + point[0].width <= left);
    let (x, y) = (point[0].x + 1.0, point[0].y + 1.0);
    assert_eq!(bare.numbered_at((x, y), &window), Some(1));
    assert_eq!(bare.numbered_at((left, y), &window), None);
}

#[test]
fn the_line_of_the_cursor_has_no_ground_where_the_settings_want_none() {
    let window = viewport(64);
    let mut usual = view("a\nb", Properties::default());
    let mut bare = view("a\nb", with(|settings| settings.current_line = false));
    assert_eq!(shapes(&usual.frame(&window), DARK.current_line).len(), 1);
    let frame = bare.frame(&window);
    assert!(shapes(&frame, DARK.current_line).is_empty());
    // Its number is still that of the line with the cursor, and the line where a
    // program stands has its ground.
    let numbers = signs(&frame, 0, DARK.current_line_number);
    assert_eq!(
        numbers.iter().map(|(sign, _)| *sign).collect::<String>(),
        "1"
    );
    let beside = Beside {
        here: Some(1),
        ..Beside::default()
    };
    let extras = Extras {
        beside: Some(&beside),
        ..Extras::default()
    };
    let frame = bare.frame_with(&window, extras, Vec::new());
    assert_eq!(shapes(&frame, DARK.chosen).len(), 1);
}

#[test]
fn blanks_show_nowhere_in_a_selection_or_everywhere() {
    let window = viewport(64);
    // The blanks in each of the two colours, with the first two characters selected.
    let marked = |blanks: Where| {
        let mut view = view("a b\tc ", with(|settings| settings.blanks = blanks));
        view.set_carets(&[crate::history::Caret {
            cursor: 2,
            anchor: Some(0),
        }]);
        let frame = view.frame(&window);
        let signs = |color| {
            let signs = signs(&frame, 1, color).into_iter();
            signs.map(|(sign, _)| sign).collect::<String>()
        };
        (signs(DARK.whitespace), signs(DARK.blank))
    };
    let none = String::new;
    assert_eq!(marked(Where::Never), (none(), none()));
    assert_eq!(marked(Where::Usual), ("\u{B7}".to_owned(), none()));
    let others = "\u{2192}\u{B7}".to_owned();
    assert_eq!(marked(Where::Always), ("\u{B7}".to_owned(), others));
}

#[test]
fn a_thin_line_stands_after_the_column_of_the_settings() {
    let window = viewport(64);
    let long = "x".repeat(200);
    let mut usual = view(&long, Properties::default());
    assert!(shapes(&usual.frame(&window), DARK.border).is_empty());
    let mut view = view(&long, with(|settings| settings.ruler = 30));
    let left = view.text_left(&window);
    let line = |view: &mut TextView| shapes(&view.frame(&window), DARK.border);
    let whole = Rect {
        x: left + 30.0 * 8.0,
        y: 0.0,
        width: 1.0,
        height: 64.0,
    };
    assert_eq!(line(&mut view), [whole]);
    // It lies below everything else, and moves with the text.
    let frame = view.frame(&window);
    assert_eq!(frame.layers[1].quads[0].rect, whole);
    let mut platform = TestPlatform::default();
    let mut aside = turn(0.0, 100.0, 20.0);
    if let crate::ui::Event::Scroll { wheel, .. } = &mut aside {
        wheel.right = 5.0;
    }
    view.handle(&aside, &window, &mut platform);
    let moved = line(&mut view);
    assert!(moved[0].x < whole.x, "{moved:?}");
    // Out of sight it is not drawn over the numbers.
    for _ in 0..20 {
        view.handle(&aside, &window, &mut platform);
    }
    assert_eq!(line(&mut view), []);
}

#[test]
fn long_lines_wrap_nowhere_in_prose_or_everywhere() {
    let mut view = view("a", Properties::default());
    let wraps = |view: &mut TextView, settings: Where| {
        view.set_properties(with(|own| own.wraps = settings));
        let mut wraps = |language: Language| {
            view.choose_language(language);
            view.wraps()
        };
        (wraps(Language::Rust), wraps(Language::Markdown))
    };
    assert_eq!(wraps(&mut view, Where::Never), (false, false));
    assert_eq!(wraps(&mut view, Where::Usual), (false, true));
    assert_eq!(wraps(&mut view, Where::Always), (true, true));
    // What the user switched for the file goes before, and only what differs from
    // the settings is kept.
    view.set_properties(with(|own| own.wraps = Where::Always));
    let window = viewport(64);
    view.handle(
        &crate::ui::Event::Command(Command::ToggleWrapping),
        &window,
        &mut TestPlatform::default(),
    );
    assert_eq!((view.wraps(), view.wrapping()), (false, Some(false)));
    view.set_properties(with(|own| own.wraps = Where::Never));
    assert!(!view.wraps());
    view.set_wrapping(true);
    assert_eq!((view.wraps(), view.wrapping()), (true, Some(true)));
    view.set_wrapping(false);
    assert_eq!((view.wraps(), view.wrapping()), (false, None));
}

/// With another width of its rows, a cursor that went up or down keeps no column of
/// the ones before.
#[test]
fn a_change_of_the_wrapping_forgets_the_column_of_the_cursor() {
    let mut view = view("abcdef\nx\nabcdef", Properties::default());
    view.cursor = 5;
    press(&mut view, Key::Down);
    assert!(view.goal_column.is_some());
    view.set_properties(with(|own| own.ruler = 80));
    assert!(view.goal_column.is_some());
    view.set_properties(with(|own| own.wraps = Where::Always));
    assert!(view.goal_column.is_none());
}

#[test]
fn a_bracket_gets_its_partner_only_where_the_settings_say_so() {
    let open = |closes: bool| view("", with(|settings| settings.closes_brackets = closes));
    let after = |mut view: TextView, text: &str| {
        // One key after the other.
        for character in text.chars() {
            typed(&mut view, &character.to_string());
        }
        view.text.to_string()
    };
    assert_eq!(after(open(true), "f(\""), "f(\"\")");
    assert_eq!(after(open(false), "f(\""), "f(\"");
    assert_eq!(after(open(false), "f(\"a\")"), "f(\"a\")");
    // Over a selection both still go around it.
    let mut own = open(false);
    typed(&mut own, "ab");
    command(&mut own, Command::SelectAll);
    assert_eq!(after(own, "("), "(ab)");
}

/// The text after a save of a changed one, with `properties`.
fn saved(properties: Properties) -> String {
    let mut view = view("a  \nb", properties);
    command(&mut view, Command::SelectAll);
    press(&mut view, Key::Right);
    typed(&mut view, " ");
    press(&mut view, Key::Enter);
    typed(&mut view, "c ");
    view.cursor = 0;
    view.tidy(Vec::new());
    view.text.to_string()
}

#[test]
fn a_save_tidies_where_the_settings_say_so_and_editorconfig_goes_first() {
    let both = |settings: &mut ForFiles| (settings.trims, settings.ends_with_break) = (true, true);
    assert_eq!(saved(Properties::default()), "a  \nb \nc ");
    // The first line had its blanks before.
    assert_eq!(saved(with(both)), "a  \nb\nc\n");
    assert_eq!(saved(with(|own| own.trims = true)), "a  \nb\nc");
    assert_eq!(
        saved(with(|own| own.ends_with_break = true)),
        "a  \nb \nc \n"
    );
    let mut other =
        Properties::of_pairs("trim_trailing_whitespace = false\ninsert_final_newline = false\n");
    both(&mut other.settings);
    assert_eq!(saved(other), "a  \nb \nc ");
}

#[test]
fn a_new_file_has_the_line_ending_of_the_settings_and_editorconfig_goes_first() {
    use LineEnding::{CrLf, Lf};
    let crlf = || with(|own| own.line_ending = CrLf);
    assert_eq!(view("", crlf()).line_ending, CrLf);
    // One line says nothing of the next one, two do.
    assert_eq!(view("a", crlf()).line_ending, CrLf);
    assert_eq!(view("a\nb", crlf()).line_ending, Lf);
    let mut other = Properties::of_pairs("end_of_line = lf\n");
    other.settings.line_ending = CrLf;
    assert_eq!(view("", other).line_ending, Lf);
    // An empty text follows the settings, one with several lines does not.
    let mut new = TextView::without_file(crlf());
    assert_eq!(new.line_ending, CrLf);
    new.set_properties(Properties::default());
    assert_eq!(new.line_ending, Lf);
    new.set_properties(crlf());
    typed(&mut new, "a");
    press(&mut new, Key::Enter);
    typed(&mut new, "b");
    assert_eq!(new.text.to_string(), "a\r\nb");
    new.set_properties(Properties::default());
    assert_eq!(new.line_ending, CrLf);
    // With its file it gets what that asks for, unless the user chose another one.
    let mut new = TextView::without_file(crlf());
    new.text = Rope::from("a\r\nb");
    let there = |view: &TextView, properties: Properties| {
        let file = view.as_file(PathBuf::from("/a.rs"), properties, |_| Vec::new());
        (file.line_ending, file.text.to_string())
    };
    assert_eq!(there(&new, other), (Lf, "a\nb".to_owned()));
    assert_eq!(there(&new, crlf()), (CrLf, "a\r\nb".to_owned()));
    let mut chosen = TextView::without_file(Properties::default());
    chosen.text = Rope::from("a\nb");
    chosen.turn_endings(CrLf);
    assert_eq!(there(&chosen, other).0, CrLf);
}

/// The window of a text that got other settings shows them at once.
#[test]
fn a_text_follows_its_settings() {
    let window: Viewport = viewport(64);
    let mut view = view("a b", Properties::default());
    let before = view.frame(&window);
    view.set_properties(with(|own| own.blanks = Where::Always));
    assert_ne!(view.frame(&window), before);
    view.set_properties(Properties::default());
    assert_eq!(view.frame(&window), before);
}
