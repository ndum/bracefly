//! Typing a number: it counts with Enter or when the user goes elsewhere, if
//! the setting takes it, and never with Escape.

use super::*;
use crate::testing::glyphs_of;
use crate::ui::{MouseAction, PointerShape};
use crate::workspace::driven::{FILE, PRESS, saved};

/// The page with the keys at the setting `name`.
fn at(test: &str, name: &str) -> (Place, Driven) {
    let place = folder(&format!("page-type-{test}"), &[("app/a.txt", "one\n")]);
    let mut driven = page(&place, Language::English);
    driven.go(name);
    (place, driven)
}

/// What is typed, with nothing of it selected.
#[expect(
    clippy::unnecessary_wraps,
    reason = "it is compared with what can be missing"
)]
fn plain(text: &str) -> Option<(String, String)> {
    Some((text.to_owned(), String::new()))
}

impl Driven {
    /// The left edge and the baseline of the first letter of the number of the
    /// setting `name` that is `sign`.
    fn letter(&mut self, name: &str, sign: char) -> (f32, f32) {
        let area = self.place_of(on(name, Part::Number));
        let glyphs = glyphs_of(&self.drawn());
        let is_it = |glyph: &&crate::frame::Glyph| {
            glyph.character == sign && contains(&area, glyph.x, glyph.baseline)
        };
        let glyph = glyphs.iter().find(is_it).expect("the letter");
        (glyph.x, glyph.baseline)
    }
}

#[test]
fn a_digit_begins_and_enter_takes_the_number() {
    let (place, mut driven) = at("digit", "font_size");
    // An input method may end with nothing.
    assert!(!driven.send(&Event::Text(String::new())));
    assert_eq!(driven.typed_number(), None);
    driven.typed("1");
    assert_eq!(driven.typed_number(), plain("1"));
    // One is no size yet: the edge says so, and the range below the name.
    let palette = window().palette();
    assert_eq!(driven.control("font_size"), "\u{2212} 1 +");
    assert_eq!(driven.about("font_size"), "6 to 72");
    assert_eq!(driven.edge("font_size"), palette.failed);
    assert!(!driven.key(Key::Enter));
    assert_eq!(driven.typed_number(), plain("1"));
    driven.typed("5.5");
    assert_eq!(driven.control("font_size"), "\u{2212} 15.5 +");
    assert_eq!(driven.edge("font_size"), palette.accent);
    // Nothing counts while it is typed.
    assert_eq!(driven.workspace.style().font_size, 14.0);
    assert!(!place.join(FILE).exists());
    assert!(driven.key(Key::Enter));
    assert_eq!(driven.typed_number(), None);
    assert_eq!(set(&place), ["font_size = 15.5"]);
    assert_eq!(driven.control("font_size"), format!("{BACK} {LESS} 15.5 +"));
    assert_eq!(driven.about("font_size"), "");
    assert_eq!(driven.edge("font_size"), palette.field_line);
    assert_eq!(driven.setting(), "font_size");
}

/// The keys of the ring are in the field while a number is typed.
#[test]
fn a_number_that_is_typed_has_no_ring() {
    let (_place, mut driven) = at("ring", "font_size");
    let palette = window().palette();
    let rings = |driven: &mut Driven| {
        let quads = quads_of(&driven.drawn());
        let is_ring =
            |quad: &&Quad| quad.color == palette.rail_mark && matches!(quad.fill, Fill::Edge(_));
        quads.iter().filter(is_ring).count()
    };
    assert_eq!(rings(&mut driven), 1);
    driven.typed("1");
    assert_eq!(rings(&mut driven), 0);
    driven.key(Key::Escape);
    assert_eq!(rings(&mut driven), 1);
}

#[test]
fn enter_space_and_a_press_begin_with_the_number_selected() {
    let (place, mut driven) = at("begin", "line_height");
    let all = Some(("1.5".to_owned(), "1.5".to_owned()));
    driven.key(Key::Enter);
    assert_eq!(driven.typed_number(), all);
    driven.key(Key::Escape);
    assert_eq!(driven.typed_number(), None);
    driven.typed(" ");
    assert_eq!(driven.typed_number(), all);
    driven.key(Key::Escape);
    driven.press_on("line_height", Part::Number);
    assert_eq!(driven.typed_number(), all);
    // The second press of a double click leaves it so.
    let (x, y) = middle(driven.place_of(on("line_height", Part::Number)));
    let second = MouseAction::Press { clicks: 2 };
    driven.mouse(second, x, y);
    assert_eq!(driven.typed_number(), all);
    // What is typed takes the place of what is selected.
    driven.typed("2");
    assert_eq!(driven.typed_number(), plain("2"));
    driven.key(Key::Enter);
    assert_eq!(set(&place), ["line_height = 2"]);
}

#[test]
fn a_number_stays_where_it_is_when_its_typing_begins() {
    let (_place, mut driven) = at("stays", "font");
    for (name, first) in [("font_size", '1'), ("line_height", '1'), ("tab_width", '4')] {
        driven.go(name);
        let before = driven.letter(name, first);
        driven.key(Key::Enter);
        assert_eq!(driven.letter(name, first), before, "{name}");
        driven.key(Key::Escape);
    }
}

/// It comes to the front, so the user is elsewhere then.
#[test]
fn a_file_from_outside_takes_the_number_that_was_typed() {
    let (place, mut driven) = at("outside", "font_size");
    driven.typed("17");
    driven.send(&Event::OpenPaths {
        paths: vec![place.join("app/a.txt")],
        wait: None,
        routed: false,
    });
    assert_eq!(driven.selected().0, "a.txt");
    assert_eq!(set(&place), ["font_size = 17"]);
}

#[test]
fn escape_drops_what_was_typed() {
    let (place, mut driven) = at("escape", "font_size");
    // A bar above the page keeps until the next Escape.
    driven.others_write(&place, "font_size = 15\nsize = 1\n");
    let is_told = |driven: &mut Driven| {
        let rows = driven.rows_shown();
        rows.iter()
            .any(|row| row.starts_with("settings.toml, line 2"))
    };
    assert!(is_told(&mut driven));
    driven.typed("20");
    assert!(driven.key(Key::Escape));
    assert_eq!(driven.typed_number(), None);
    assert_eq!(driven.control("font_size"), format!("{BACK} {LESS} 15 +"));
    assert!(is_told(&mut driven));
    assert!(driven.key(Key::Escape));
    assert!(!is_told(&mut driven));
}

#[test]
fn a_number_is_typed_with_a_point_or_a_comma() {
    let (place, mut driven) = at("comma", "line_height");
    driven.typed("1,75");
    driven.key(Key::Enter);
    assert_eq!(set(&place), ["line_height = 1.75"]);
    assert_eq!(
        driven.control("line_height"),
        format!("{BACK} {LESS} 1.75 +")
    );
    driven.others_write(&place, "language = \"de\"\n");
    driven.typed("1.7");
    assert_eq!(driven.about("line_height"), "1 bis 3");
    driven.key(Key::Enter);
    assert_eq!(set(&place), ["language = \"de\"", "line_height = 1.7"]);
    assert_eq!(
        driven.control("line_height"),
        format!("{BACK} {LESS} 1,7 +")
    );
    // A point begins a number, too.
    driven.go("auto_save_delay");
    driven.typed(",");
    assert_eq!(driven.typed_number(), plain(","));
    driven.typed("25");
    assert_eq!(driven.about("auto_save_delay"), "0,1 bis 60");
    driven.key(Key::Enter);
    assert_eq!(set(&place)[2], "auto_save_delay = 0.25");
}

/// A way to leave the field.
type Leave = fn(&mut Driven);

#[test]
fn going_elsewhere_takes_a_number_that_counts_and_drops_another() {
    let away: [(&str, Leave); 14] = [
        ("down", |driven| {
            driven.key(Key::Down);
            assert_eq!(driven.setting(), "line_height");
        }),
        ("up", |driven| {
            driven.key(Key::Up);
            assert_eq!(driven.setting(), "font");
        }),
        ("tab", |driven| {
            driven.key(Key::Tab);
            assert_eq!(driven.setting(), "line_height");
        }),
        ("back", |driven| {
            driven.with_shift(Key::Tab);
            assert_eq!(driven.setting(), "font");
        }),
        ("name", |driven| {
            driven.press_name("ligatures");
            assert_eq!(driven.setting(), "ligatures");
        }),
        ("beside", |driven| {
            driven.press_name("font_size");
            assert_eq!(driven.setting(), "font_size");
        }),
        ("section", |driven| {
            driven.press_target(Target::Section(Section::Look));
            assert_eq!(driven.the_page().focus, Focus::Sections);
        }),
        ("search", |driven| {
            driven.press_target(Target::Find);
            assert_eq!(driven.the_page().focus, Focus::Find);
        }),
        ("command", |driven| {
            driven.run(Command::CommandPalette);
            assert!(!driven.is_closed());
        }),
        ("bar", |driven| {
            driven.click(700.0, 10.0);
        }),
        ("middle", |driven| {
            driven.send(&Event::MiddlePress { x: 700.0, y: 900.0 });
        }),
        ("menu", |driven| {
            driven.send(&Event::ContextMenu(Some((700.0, 900.0))));
        }),
        ("dropped", |driven| {
            driven.send(&Event::Dropped(Vec::new()));
        }),
        ("paths", |driven| {
            driven.send(&Event::OpenPaths {
                paths: Vec::new(),
                wait: None,
                routed: false,
            });
        }),
    ];
    for (name, go) in away {
        let (place, mut driven) = at(name, "font_size");
        driven.typed("20");
        go(&mut driven);
        assert_eq!(driven.typed_number(), None, "{name}");
        assert_eq!(set(&place), ["font_size = 20"], "{name}");
        let (place, mut driven) = at(name, "font_size");
        driven.typed("2");
        go(&mut driven);
        assert_eq!(driven.typed_number(), None, "{name}");
        assert!(!place.join(FILE).exists(), "{name}");
    }
}

#[test]
fn a_press_on_another_control_takes_the_number_and_acts() {
    let (place, mut driven) = at("another", "font_size");
    driven.typed("20");
    driven.press_on("ligatures", Part::Main);
    assert_eq!(set(&place), ["font_size = 20", "ligatures = true"]);
    assert_eq!(driven.setting(), "ligatures");
    // The buttons beside the field go on from the number that was typed.
    driven.press_on("font_size", Part::Number);
    driven.typed("30");
    driven.press_on("font_size", Part::More);
    assert_eq!(set(&place)[0], "font_size = 31");
    assert_eq!(driven.typed_number(), None);
    // From one number to the next.
    driven.press_on("font_size", Part::Number);
    driven.typed("40");
    driven.press_on("line_height", Part::Number);
    assert_eq!(set(&place)[0], "font_size = 40");
    let all = Some(("1.5".to_owned(), "1.5".to_owned()));
    assert_eq!(driven.typed_number(), all);
}

#[test]
fn closing_takes_the_number() {
    // The tab, another tab, and the window.
    let ways: [Leave; 3] = [
        |driven| {
            driven.run(Command::CloseTab);
            assert!(driven.workspace.tabs.is_empty());
        },
        |driven| {
            driven.run(Command::NewFile);
            assert!(driven.workspace.page().is_none());
        },
        |driven| {
            let Driven {
                workspace,
                platform,
                ..
            } = driven;
            assert!(workspace.close_requested(platform));
        },
    ];
    for (number, close) in ways.into_iter().enumerate() {
        let (place, mut driven) = at(&format!("close-{number}"), "font_size");
        driven.typed("20");
        close(&mut driven);
        assert_eq!(set(&place), ["font_size = 20"], "{number}");
    }
}

#[test]
fn the_field_works_like_every_other_one() {
    let (place, mut driven) = at("field", "highlight_line_limit");
    let limit = "highlight_line_limit";
    driven.typed("12345");
    driven.key(Key::Left);
    driven.key(Key::Backspace);
    assert_eq!(driven.typed_number(), plain("1235"));
    driven.run(Command::Undo);
    assert_eq!(driven.typed_number(), plain("12345"));
    driven.run(Command::SelectAll);
    driven.run(Command::Copy);
    assert_eq!(driven.platform.clipboard.as_deref(), Some("12345"));
    driven.key(Key::End);
    driven.with_shift(Key::Left);
    let last = Some(("12345".to_owned(), "5".to_owned()));
    assert_eq!(driven.typed_number(), last);
    driven.run(Command::Cut);
    assert_eq!(driven.typed_number(), plain("1234"));
    driven.key(Key::Home);
    driven.run(Command::Paste);
    assert_eq!(driven.typed_number(), plain("51234"));
    driven.key(Key::Delete);
    assert_eq!(driven.typed_number(), plain("5234"));
    // A press puts the caret between the signs, with Shift it selects.
    let (x, y) = driven.letter(limit, '3');
    driven.click(x + 1.0, y - 4.0);
    driven.typed("0");
    assert_eq!(driven.typed_number(), plain("52034"));
    let (x, y) = driven.letter(limit, '4');
    let press = Event::Mouse {
        action: PRESS,
        x: x + 7.0,
        y: y - 4.0,
        modifiers: Modifiers {
            shift: true,
            ..Modifiers::default()
        },
    };
    driven.send(&press);
    let selected = Some(("52034".to_owned(), "34".to_owned()));
    assert_eq!(driven.typed_number(), selected);
    driven.key(Key::Left);
    // It keeps to its number: neither of these goes anywhere else.
    driven.run(Command::ScrollToEnd);
    driven.run(Command::DuplicateLine);
    assert_eq!(driven.typed_number(), plain("52034"));
    assert_eq!(driven.setting(), limit);
    driven.typed("x");
    driven.key(Key::Enter);
    assert_eq!(driven.typed_number(), plain("520x34"));
    driven.key(Key::Backspace);
    driven.key(Key::Enter);
    assert_eq!(set(&place), ["highlight_line_limit = 52034"]);
}

#[test]
fn the_pointer_is_that_of_a_text_over_the_field_only() {
    let (_place, mut driven) = at("pointer", "font_size");
    let shape = |driven: &mut Driven, name: &str, part: Part| {
        let (x, y) = middle(driven.place_of(on(name, part)));
        driven.workspace.pointer_shape(x, y, &whole_window())
    };
    let (own, number) = ("font_size", Part::Number);
    assert_eq!(shape(&mut driven, own, number), PointerShape::Arrow);
    driven.key(Key::Enter);
    assert_eq!(shape(&mut driven, own, number), PointerShape::Text);
    assert_eq!(shape(&mut driven, own, Part::More), PointerShape::Arrow);
    assert_eq!(shape(&mut driven, own, Part::Itself), PointerShape::Arrow);
    let other = "line_height";
    assert_eq!(shape(&mut driven, other, number), PointerShape::Arrow);
}

#[test]
fn a_change_from_outside_leaves_the_field_alone() {
    let (place, mut driven) = at("others", "font_size");
    driven.typed("2");
    driven.others_write(&place, "font_size = 30\nligatures = true\n");
    assert_eq!(driven.typed_number(), plain("2"));
    driven.send(&Event::Focus(false));
    driven.send(&Event::Focus(true));
    driven.typed("4");
    driven.key(Key::Enter);
    assert_eq!(saved(&place), "font_size = 24\nligatures = true\n");
    // The other events of the main button change nothing.
    driven.send(&Event::Pointer(Some((500.0, 700.0))));
    assert!(!driven.mouse(MouseAction::Release, 500.0, 700.0));
    assert!(!driven.mouse(MouseAction::Drag, 500.0, 700.0));
}

#[test]
fn a_long_number_scrolls_in_its_field() {
    let (_place, mut driven) = at("long", "font_size");
    driven.typed("123456789012");
    // Its end shows with the caret, inside of the field.
    assert_eq!(driven.control("font_size"), "\u{2212} 9012 +");
    let area = driven.place_of(on("font_size", Part::Number));
    assert_eq!(driven.letter("font_size", '9').0, area.x + 5.0);
}
