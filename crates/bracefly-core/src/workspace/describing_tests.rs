//! Tests of what a window tells screen readers: all that shows is said, what can be
//! pressed has a name, and the keys are where the cursor is.
//!
//! With `BRACEFLY_TEST_DESCRIPTIONS` set every driven test looks at that after each event.
//! Two of them count on no frame coming in between and fail then: that of the row of tabs
//! that scrolls to both ends, and that of the two rows that scroll by themselves.

use std::collections::HashSet;
use std::fmt::Write as _;

use super::Workspace;
use super::describing::{joined, or_empty};
use super::driven::{Driven, folder, whole_window};
use super::preview::Mode;
use super::sides::Side;
use crate::access::{News, Node, Part, Role, Span, Unit, Window};
use crate::frame::{Chrome, Color, Frame, Glyph, Layer, Rect, Viewport};
use crate::testing::{Place, Random};
use crate::ui::{App, Command, Event, Key, Language, Modifiers};

/// The window as a screen reader learns of it, after a look whether everything that shows
/// is in it.
pub(super) fn described(workspace: &mut Workspace, window: &Viewport) -> Window {
    let window = &Viewport {
        describes: false,
        ..*window
    };
    let mut plain = workspace.frame(window);
    let told = Viewport {
        describes: true,
        ..*window
    };
    let mut frame = workspace.frame(&told);
    let own = Window::of(&mut frame, window.area(), None);
    if frame != plain {
        // Some things show only after a while.
        plain = workspace.frame(window);
    }
    assert_eq!(frame, plain, "a description changes what is drawn");
    // The values of a program that stopped are said in their list, and what is composed is
    // told by the input method.
    // In a window without room texts lie over each other.
    let is_small = window.width < 400 || window.height < 200;
    let has_more = is_small || workspace.sides_with_values() || workspace.composition.is_some();
    for word in shown_words(&frame, window) {
        let is_said = has_more || own.nodes().iter().any(|node| says(node, &word));
        assert!(is_said, "nobody says {word:?}: {}", outline(&own));
    }
    for node in own.nodes() {
        let part = &node.part;
        let has_name = !part.name.trim().is_empty();
        let needs_none = matches!(part.role, Role::Window | Role::Label | Role::Heading)
            || (part.role == Role::CheckBox && part.state.is_disabled);
        assert!(has_name || needs_none, "{part:?} has no name");
        // Whoever sees a button learns its name from it, or by resting the pointer there.
        let is_button = matches!(part.role, Role::Button | Role::Toggle);
        let is_named = !is_button || part.is_unnamed || has_more || shows_name(&frame, part);
        assert!(is_named, "{part:?} does not show its name and tells nobody");
    }
    let with_keys = own.nodes().iter().filter(|node| node.part.state.has_keys);
    let with_keys: Vec<&Node> = with_keys.collect();
    assert!(with_keys.len() <= 1, "{with_keys:?}");
    if let Some(caret) = frame
        .active_caret()
        .filter(|caret| caret.composed.is_none())
    {
        let node = with_keys.first();
        let text = node.and_then(|node| node.part.text.as_ref());
        // The cursor of a text shows also while a list or the tree has the keys.
        if let Some((text, cursor)) = text.and_then(|text| Some((text, text.cursor()?))) {
            let places = text.places(Span::at(cursor));
            // Behind the blank that ends a wrapped row it stands at the edge.
            let edge = text.rows.first().map_or(f32::INFINITY, |row| {
                row.rect.x + row.rect.width - caret.rect.width
            });
            let is_there = places.iter().any(|place| {
                // A block can stand on the second half of a wide character.
                let (x, width) = (caret.rect.x, caret.rect.width);
                let before = if width > 3.0 { width } else { 0.0 };
                let is_at = |own: f32| (own - 1.5..own + before + 1.5).contains(&x);
                (is_at(place.x) || is_at(place.x.min(edge))) && (place.y - caret.rect.y).abs() < 1.5
            });
            assert!(is_there, "{caret:?} is not at {places:?}");
        }
    }
    own
}

/// Whether `node` has `word` in one of its texts.
fn says(node: &Node, word: &str) -> bool {
    let part = &node.part;
    let said = [&part.name, &part.about, &part.value, &part.keys];
    said.iter().any(|said| said.contains(word))
        || (part.text.iter()).any(|text| {
            // As much of it as shows.
            let ends = text.rows.first().zip(text.rows.last());
            ends.is_some_and(|(first, last)| {
                let span = Span {
                    start: first.bytes.start,
                    end: last.end,
                };
                // One of these alone shows nothing, not even room.
                text.read(span, None).replace('\r', "").contains(word)
            })
        })
}

/// Whether the first letters of the name of `part` stand in its place in `frame`, or nothing
/// at all, as at the edge of a page that scrolls.
fn shows_name(frame: &Frame, part: &Part) -> bool {
    let rect = part.rect;
    let is_in = |x: f32, y: f32| {
        (rect.x..rect.x + rect.width).contains(&x)
            && (rect.y..rect.y + rect.height + 4.0).contains(&y)
    };
    let own = Layer {
        glyphs: frame.glyphs.clone(),
        icons: frame.icons.clone(),
        ..Layer::default()
    };
    let first: String = part.name.chars().take(3).collect();
    let first = first.replace(' ', "");
    let mut is_empty = true;
    for layer in frame.layers.iter().chain([&own, &frame.overlay]) {
        is_empty &= !layer.icons.iter().any(|icon| is_in(icon.x, icon.y));
        let glyphs = layer.glyphs.iter();
        let mut glyphs: Vec<&Glyph> = glyphs
            .filter(|glyph| is_in(glyph.x, glyph.baseline))
            .collect();
        is_empty &= glyphs.is_empty();
        glyphs.sort_by(|one, other| one.x.total_cmp(&other.x));
        let text: String = glyphs.iter().map(|glyph| glyph.character).collect();
        if text.replace(' ', "").contains(&first) {
            return true;
        }
    }
    is_empty
}

/// The words of more than two letters that `frame` shows, without the numbers of lines and
/// without what an ellipsis stands for.
fn shown_words(frame: &Frame, window: &Viewport) -> Vec<String> {
    let palette = window.palette();
    let numbers = [palette.line_number, palette.current_line_number];
    let own = Layer {
        glyphs: frame.glyphs.clone(),
        ..Layer::default()
    };
    // What lies behind a dialog waits, and only the dialog is told.
    let is_veil = |layer: &Layer| layer.quads.iter().any(|quad| quad.color == palette.veil);
    let behind = frame.layers.iter().rposition(is_veil);
    let behind = behind.map_or(0, |index| index + 1);
    let layers = frame.layers.iter().skip(behind);
    let layers = layers.chain([&own, &frame.overlay]);
    let mut words = Vec::new();
    for layer in layers {
        let font = window.metrics(layer.font);
        let font = layer.size.map_or(font, |size| font.at(size));
        let cell = font.cell_width;
        let is_seen = |glyph: &&Glyph| {
            let is_cut = |clip: Rect| {
                !(clip.x..clip.x + clip.width).contains(&glyph.x)
                    || !(clip.y..clip.y + clip.height).contains(&(glyph.baseline - 2.0))
            };
            !numbers.contains(&glyph.color) && !layer.clip.is_some_and(is_cut)
        };
        let mut glyphs: Vec<&Glyph> = layer.glyphs.iter().filter(is_seen).collect();
        glyphs.sort_by(|one, other| {
            let by_row = one.baseline.total_cmp(&other.baseline);
            by_row.then_with(|| one.x.total_cmp(&other.x))
        });
        let (mut word, mut end) = (String::new(), None);
        for glyph in glyphs {
            // What stands close beside each other in two colours are two texts.
            let is_next = end.is_some_and(|(baseline, end, color): (f32, f32, Color)| {
                (baseline - glyph.baseline).abs() < 0.1
                    && glyph.x < end + cell * 0.1
                    && glyph.color == color
            });
            let is_blank = " \u{B7}\u{2192}\u{2026}".contains(glyph.character);
            if !is_next || is_blank {
                words.push(std::mem::take(&mut word));
            }
            if !is_blank {
                word.push(glyph.character);
            }
            let width = font.taken(glyph.character.encode_utf8(&mut [0; 4])) * cell;
            end = Some((glyph.baseline, glyph.x + width, glyph.color));
        }
        words.push(word);
    }
    let words = words.into_iter().map(|word| {
        let own = word.trim_matches(|own: char| !own.is_alphanumeric());
        own.to_owned()
    });
    words.filter(|word| word.chars().count() > 2).collect()
}

/// The tree with what each part says, for a test that fails.
fn outline(window: &Window) -> String {
    let mut text = String::new();
    for node in window.nodes() {
        let mut depth = 0;
        let mut above = window.parent_of(node);
        while let Some(parent) = above {
            depth += 1;
            above = window.parent_of(parent);
        }
        let part = &node.part;
        let _ = write!(
            text,
            "\n{}{:?} {:?} {:?} {:?}",
            "  ".repeat(depth),
            part.role,
            part.name,
            part.about,
            part.value
        );
        if let Some(own) = &part.text {
            let _ = write!(text, " with {} bytes", own.content.len_bytes());
        }
    }
    text
}

/// The parts of `window` with the role `role`, each with its name.
fn all(window: &Window, role: Role) -> Vec<&Node> {
    let nodes = window.nodes().iter();
    nodes.filter(|node| node.part.role == role).collect()
}

fn names(window: &Window, role: Role) -> Vec<&str> {
    let nodes = all(window, role).into_iter();
    nodes.map(|node| node.part.name.as_str()).collect()
}

/// The part with this role and this name.
fn one<'a>(window: &'a Window, role: Role, name: &str) -> &'a Part {
    let nodes = all(window, role).into_iter();
    let own: Vec<&Node> = nodes.filter(|node| node.part.name == name).collect();
    assert_eq!(own.len(), 1, "{role:?} {name:?}: {}", outline(window));
    &own[0].part
}

impl Driven {
    fn heard(&mut self) -> Window {
        described(&mut self.workspace, &whole_window())
    }

    /// The same as after `before`.
    fn heard_after(&mut self, before: &Window) -> Window {
        let window = Viewport {
            describes: true,
            ..whole_window()
        };
        let mut frame = self.workspace.frame(&window);
        Window::of(&mut frame, window.area(), Some(before))
    }
}

/// A folder with two files, of which the first one is open.
fn opened(test: &str) -> (Place, Driven) {
    let files = [
        ("a.txt", "one two\nthree\n"),
        ("src/main.rs", "fn main() {}\n"),
    ];
    let place = folder(&format!("describing-{test}"), &files);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    (place, driven)
}

#[test]
fn the_tree_and_the_tabs_say_what_shows_by_colours_and_signs() {
    let (place, mut driven) = opened("tree");
    driven.open(&place, "src/main.rs");
    driven.typed("x");
    let own = driven.heard();
    // The folder of the window, what lies in it, and what that is.
    let root = place.0.file_name().expect("a name").to_string_lossy();
    assert_eq!(names(&own, Role::TreeItem), [&*root, "src", "a.txt"]);
    let row = |name: &str| one(&own, Role::TreeItem, name);
    assert_eq!(
        (row("src").state.is_open, row("src").level),
        (Some(false), Some(2))
    );
    assert_eq!(
        (row("a.txt").state.is_open, row("a.txt").place),
        (None, Some((2, 2)))
    );
    let tab = |name: &str| one(&own, Role::Tab, name);
    let (first, second) = (tab("a.txt"), tab("main.rs"));
    assert_eq!((first.state.is_selected, &*first.about), (Some(false), ""));
    assert_eq!(
        (second.state.is_selected, &*second.spoken()),
        (Some(true), "main.rs, unsaved")
    );
    assert_eq!((first.place, second.place), (Some((1, 2)), Some((2, 2))));
    // Each has its cross, and the text has the keys.
    let crosses = all(&own, Role::Button).into_iter();
    let crosses = crosses.filter(|node| node.part.name == "Close");
    let parents = crosses.map(|node| own.parent_of(node).expect("a tab").part.role);
    assert_eq!(parents.collect::<Vec<_>>(), [Role::Tab, Role::Tab]);
    assert_eq!(
        (own.focus().part.role, &*own.focus().part.name),
        (Role::Field, "main.rs")
    );
    // The keys go to the row that is chosen in the tree.
    driven.choose_in_tree("src");
    let own = driven.heard();
    assert_eq!(
        (own.focus().part.role, &*own.focus().part.name),
        (Role::TreeItem, "src")
    );
    driven.key(Key::Right);
    let next = driven.heard_after(&own);
    assert_eq!(one(&next, Role::TreeItem, "main.rs").level, Some(3));
    let id = own.focus().id;
    assert!(next.since(&own).contains(&News::Open(id)));
    // A new name is typed into a field of its own.
    driven.run(Command::Rename);
    let own = driven.heard();
    let field = own.focus();
    assert_eq!((field.part.role, &*field.part.name), (Role::Field, "Name"));
    let text = field.part.text.as_ref().expect("a text");
    assert_eq!(text.content.to_string(), "src");
}

/// The window is read part by part, whatever lies higher in it.
#[test]
fn the_parts_are_read_as_the_window_is_divided() {
    let (place, mut driven) = opened("order");
    driven.open(&place, "src/main.rs");
    driven.run(Command::OpenBeside);
    driven.run(Command::Find);
    driven.run(Command::ToggleTerminal);
    let with_title = Viewport {
        chrome: Chrome::islands(1.0, 42.0),
        ..whole_window()
    };
    let own = described(&mut driven.workspace, &with_title);
    let top = &own.nodes()[0];
    let parts: Vec<(Role, &str)> = { own.parts_of(top) }
        .map(|node| (node.part.role, node.part.name.as_str()))
        .collect();
    let at = |role: Role, name: &str| {
        let mut own = parts.iter();
        let place = own.position(|part| *part == (role, name));
        place.unwrap_or_else(|| panic!("{role:?} {name:?} in {parts:?}"))
    };
    // The title comes first.
    assert!(parts[0].1.ends_with("Bracefly"), "{parts:?}");
    let order = [
        at(Role::Toolbar, "Views"),
        at(Role::Tree, "Files"),
        at(Role::TabList, "Open Files"),
        at(Role::Field, "main.rs"),
        at(Role::TabList, "Terminals"),
        at(Role::StatusBar, "Status Bar"),
    ];
    assert!(order.is_sorted(), "{order:?} in {parts:?}");
    // The two halves come one after the other, each with its tabs before its text.
    let tabs = parts.iter().enumerate();
    let tabs = tabs.filter(|(_, part)| **part == (Role::TabList, "Open Files"));
    let tabs: Vec<usize> = tabs.map(|(place, _)| place).collect();
    let texts = parts.iter().enumerate();
    let texts = texts.filter(|(_, part)| **part == (Role::Field, "main.rs"));
    let texts: Vec<usize> = texts.map(|(place, _)| place).collect();
    assert_eq!((tabs.len(), texts.len()), (2, 2), "{parts:?}");
    assert!(tabs[0] < texts[0] && texts[0] < tabs[1] && tabs[1] < texts[1]);
}

#[test]
fn the_bars_say_what_was_found_and_what_is_switched_on() {
    let (_place, mut driven) = opened("find");
    driven.run(Command::Find);
    driven.typed("t");
    let own = driven.heard();
    assert_eq!(own.focus().part.name, "Search");
    let toggle = |own: &Window, name: &str| one(own, Role::Toggle, name).state.is_on;
    assert_eq!(toggle(&own, "Match Case"), Some(false));
    let counter = |own: &Window| -> (String, String) {
        let mut labels = all(own, Role::Label).into_iter();
        let is_counter = |node: &&Node| node.part.state.is_live;
        let part = &labels.find(is_counter).expect("the counter").part;
        (part.name.clone(), part.about.clone())
    };
    assert_eq!(counter(&own), ("1/2".to_owned(), "one two".to_owned()));
    driven.run(Command::FindNext);
    let next = driven.heard_after(&own);
    let said = News::Said("2/2, three".to_owned());
    assert!(next.since(&own).contains(&said), "{:?}", next.since(&own));
    driven.run(Command::ToggleMatchCase);
    let own = driven.heard_after(&next);
    assert_eq!(toggle(&own, "Match Case"), Some(true));
    let id = {
        let mut toggles = all(&own, Role::Toggle).into_iter();
        toggles
            .find(|node| node.part.name == "Match Case")
            .expect("it")
            .id
    };
    assert!(own.since(&next).contains(&News::On(id)));
    // The status bar has the place of the cursor.
    let place = one(&own, Role::Button, "Line and Column");
    assert_eq!(place.value, "2:2 (1 character)");
}

#[test]
fn the_box_says_the_row_that_enter_takes() {
    let (_place, mut driven) = opened("box");
    driven.run(Command::CommandPalette);
    let first = driven.heard();
    assert_eq!(first.focus().part.name, "Command Palette");
    driven.typed("toggle word");
    let typed = driven.heard_after(&first);
    assert_eq!(typed.focus().part.role, Role::Field);
    let row = typed.active().expect("a row").part.clone();
    assert_eq!((row.place, &*row.name), (Some((1, 1)), "Toggle Word Wrap"));
    assert_eq!(row.state.is_selected, Some(true));
    // The keys of a command are said behind its name.
    driven.key(Key::Escape);
    driven.run(Command::CommandPalette);
    driven.typed("find");
    let own = driven.heard_after(&typed);
    driven.key(Key::Down);
    let below = driven.heard_after(&own);
    let focus = below.focus();
    assert_eq!(
        (focus.part.role, focus.part.place.map(|own| own.0)),
        (Role::ListItem, Some(2))
    );
    assert!(below.since(&own).contains(&News::Focus(focus.id)));
    // What lies below the box does not count as having the keys.
    let with_keys = below.nodes().iter().filter(|node| node.part.state.has_keys);
    assert_eq!(with_keys.count(), 1);
}

#[test]
fn the_settings_say_what_a_row_is_for() {
    let (_place, mut driven) = opened("settings");
    driven.run(Command::Settings);
    driven.typed("brackets");
    let own = driven.heard();
    assert_eq!(own.focus().part.name, "Search");
    driven.key(Key::Down);
    let own = driven.heard_after(&own);
    let row = own.focus();
    assert_eq!(
        (row.part.role, row.part.state.is_on),
        (Role::Switch, Some(true))
    );
    assert!(!row.part.name.is_empty() && !row.part.about.is_empty());
    let id = row.id;
    driven.typed(" ");
    let next = driven.heard_after(&own);
    assert_eq!(next.focus().part.state.is_on, Some(false));
    let news = next.since(&own);
    assert!(news.contains(&News::On(id)), "{news:?}");
    // The arrow that puts the default back has a name.
    one(&next, Role::Button, "Reset to Default");
    // The sections are tabs of which one is chosen.
    driven.key(Key::Escape);
    driven.run(Command::Settings);
    let own = driven.heard();
    let sections = names(&own, Role::Tab);
    assert!(
        sections.contains(&"Editor") && sections.contains(&"Git"),
        "{sections:?}"
    );
}

#[test]
fn the_text_is_read_in_the_rows_in_which_it_shows() {
    let long = "word ".repeat(60);
    let place = folder("describing-rows", &[("a.md", long.as_str())]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.md");
    driven.key(Key::End);
    let own = driven.heard();
    let text = own.focus().part.text.clone().expect("a text");
    assert!(text.rows.len() > 1 && text.has_lines && !text.is_fixed);
    let cursor = text.cursor().expect("a cursor");
    let row = text.unit_at(cursor, Unit::Row);
    assert!(
        row.end < long.len() && row.start < cursor,
        "{row:?} {cursor}"
    );
    // A screen reader puts the cursor somewhere, and selects.
    let (one, two) = (Span::at(7), Span { start: 5, end: 9 });
    driven.send(&Event::Select(one));
    assert_eq!(
        driven
            .heard()
            .focus()
            .part
            .text
            .as_ref()
            .and_then(|own| own.cursor()),
        Some(7)
    );
    driven.send(&Event::Select(two));
    let own = driven.heard();
    let text = own.focus().part.text.as_ref().expect("a text");
    assert_eq!(text.selected, [(5, 9)]);
    assert_eq!(text.read(two, None), "word");
    // A place that is gone is the end of the text.
    driven.send(&Event::Select(Span::at(90_000)));
    let own = driven.heard();
    let text = own.focus().part.text.as_ref().expect("a text");
    assert_eq!(text.cursor(), Some(long.len()));
}

#[test]
fn a_screen_reader_selects_in_the_field_that_has_the_keys() {
    let (_place, mut driven) = opened("select");
    driven.run(Command::Find);
    driven.typed("t\u{E9}a");
    driven.send(&Event::Select(Span { start: 1, end: 3 }));
    let field = driven.workspace.field_of_the_keys().expect("the field");
    assert_eq!(field.selected(), "\u{E9}");
    // The text behind it stays as it is.
    assert_eq!(
        driven.workspace.active_view().expect("a tab").selected(),
        None
    );
}

/// How long a frame takes with and without a description, with an arrow before each.
#[test]
#[ignore = "a measurement, run by hand in a release build"]
fn measure_the_description() {
    let source = include_str!("mod.rs").repeat(20);
    let files = [("src/a.rs", source.as_str()), ("b.txt", "one\n")];
    let place = folder("describing-measure", &files);
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/a.rs");
    let plain = Viewport {
        width: 1920,
        height: 1080,
        ..whole_window()
    };
    let told = Viewport {
        describes: true,
        ..plain
    };
    let mut before = Window::of(&mut driven.workspace.frame(&told), plain.area(), None);
    let mut times = [const { Vec::new() }; 4];
    for _ in 0..2000 {
        driven.send_in(
            &Event::Key {
                key: Key::Down,
                modifiers: Modifiers::default(),
            },
            &plain,
        );
        for (viewport, own) in [(&plain, 0), (&told, 1)] {
            let start = std::time::Instant::now();
            let mut frame = driven.workspace.frame(viewport);
            times[own].push(start.elapsed());
            if own == 1 {
                let start = std::time::Instant::now();
                let next = Window::of(&mut frame, plain.area(), Some(&before));
                times[2].push(start.elapsed());
                let start = std::time::Instant::now();
                let news = next.since(&before);
                times[3].push(start.elapsed());
                assert!(!news.is_empty());
                before = next;
            }
            driven.workspace.reuse(frame);
        }
    }
    let names = ["a frame", "one that is described", "its tree", "the news"];
    for (name, mut own) in names.into_iter().zip(times) {
        own.sort_unstable();
        println!("{name}: {:?}, {:?} at the 95th", own[1000], own[1900]);
    }
    println!("{} parts", before.nodes().len());
}

/// Another file in the place of the one before is another text, and the keys go to it.
#[test]
fn another_tab_is_another_text() {
    let (place, mut driven) = opened("tabs");
    let first = driven.heard();
    driven.open(&place, "src/main.rs");
    let second = driven.heard_after(&first);
    let id = second.focus().id;
    assert_eq!(second.focus().part.name, "main.rs");
    assert!(second.since(&first).contains(&News::Focus(id)));
    driven.run(Command::PreviousTab);
    let back = driven.heard_after(&second);
    assert_eq!(back.focus().id, first.focus().id);
}

/// Without the keys a text keeps its cursor, and none stands within the end of a line.
#[test]
fn a_screen_reader_selects_only_where_the_keys_are() {
    let place = folder("describing-keys", &[("a.txt", "one\r\ntwo\r\n")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    let cursor = |driven: &Driven| driven.workspace.active_view().expect("a tab").cursor;
    driven.send(&Event::Select(Span::at(4)));
    assert_eq!(cursor(&driven), 3);
    driven.choose_in_tree("a.txt");
    assert!(!driven.send(&Event::Select(Span::at(6))));
    assert_eq!(cursor(&driven), 3);
}

/// A text with bytes that are none in its encoding can be read and not changed.
#[test]
fn a_text_that_cannot_be_changed_says_so() {
    let (place, mut driven) = opened("locked");
    let is_fixed = |driven: &mut Driven| {
        let own = driven.heard();
        let text = own.focus().part.text.as_ref().expect("a text");
        text.is_fixed
    };
    assert!(!is_fixed(&mut driven));
    // Half a surrogate pair.
    place.write("old.txt", b"\xFF\xFEa\x00\x00\xD8b\x00");
    driven.open(&place, "old.txt");
    assert!(is_fixed(&mut driven));
}

#[test]
fn what_says_nothing_is_left_out() {
    assert_eq!(joined(["one", "", "two"]), "one, two");
    assert_eq!(joined(["", ""]), "");
    assert_eq!(or_empty("  x ", Language::English), "x");
    assert_eq!(or_empty(" \t", Language::English), "empty line");
    assert_eq!(or_empty("", Language::German), "leere Zeile");
}

/// A file that opens from outside takes the front, but not the keys from a name that is being
/// typed in the tree: one part has them, and that is the field.
#[test]
fn a_page_behind_an_open_field_does_not_say_that_it_has_the_keys() {
    let files = [("a.txt", "one\n"), ("b.md", "# Title\n")];
    let place = folder("describing-field", &files);
    let mut driven = Driven::new(&place);
    driven.go_to_file(&place, "b.md");
    while driven.workspace.mode_on(Side::Left) != Mode::Preview {
        driven.run(Command::SwitchPreview);
    }
    driven.run(Command::NewFile);
    assert!(driven.workspace.field.is_some());
    driven.go_to_file(&place, "a.txt");
    driven.go_to_file(&place, "b.md");
    let own = driven.heard();
    let with_keys = own.nodes().iter().filter(|node| node.part.state.has_keys);
    let names: Vec<&str> = with_keys.map(|node| &*node.part.name).collect();
    assert_eq!(names, ["Name"]);
}

/// Whatever one does, everything that shows is said, everything that can be pressed has a
/// name, and the keys are where the cursor is.
#[test]
fn whatever_shows_is_said_after_any_steps() {
    let commands = [
        Command::OpenBeside,
        Command::OtherSide,
        Command::NextTab,
        Command::CloseTab,
        Command::ReopenClosedTab,
        Command::Find,
        Command::Replace,
        Command::FindNext,
        Command::ReplaceMatch,
        Command::FindInFolder,
        Command::ReplaceInFolder,
        Command::ToggleFileTree,
        Command::Rename,
        Command::NewFile,
        Command::Settings,
        Command::About,
        Command::Undo,
        Command::SelectAll,
        Command::GoToLine,
        Command::Outline,
        Command::CommandPalette,
        Command::SearchEverywhere,
        Command::RecentFiles,
        Command::ChangeEncoding,
        Command::ChangeLanguage,
        Command::ToggleTerminal,
        Command::NewTerminal,
        Command::ToggleDebugger,
        Command::ToggleBreakpoint,
        Command::SwitchPreview,
        Command::FileHistory,
        Command::CompleteWord,
        Command::AddCursorBelow,
        Command::WhatIsNew,
        Command::Licenses,
    ];
    let files = [
        ("a.txt", "one two\nthree\n"),
        (
            "b.md",
            "# Title\n\nA *text* with a [link](a.txt).\n\n- [x] done\n",
        ),
        ("src/main.rs", "fn main() {\n    let value = 1;\n}\n"),
        ("src/empty.json", ""),
    ];
    let place = folder("describing-random", &files);
    let mut random = Random(0x14B_5EED);
    for (round, language) in [Language::English, Language::German]
        .into_iter()
        .enumerate()
    {
        let mut driven = Driven::new(&place);
        driven.platform.language = language;
        let mut before: Option<Window> = None;
        for step in 0..250 {
            let event = match random.below(10) {
                0..=3 => Event::Command(random.pick(&commands)),
                4 => {
                    let name = random.pick(&["a.txt", "b.md", "src/main.rs", "src/empty.json"]);
                    Event::OpenPaths {
                        paths: vec![place.join(name)],
                        wait: None,
                        routed: true,
                    }
                }
                5 => Event::Text(random.pick(&["x", "t", " ", "ma"]).to_owned()),
                _ => Event::Key {
                    key: random.pick(&[
                        Key::Escape,
                        Key::Enter,
                        Key::Down,
                        Key::Up,
                        Key::Right,
                        Key::Tab,
                        Key::End,
                    ]),
                    modifiers: Modifiers::default(),
                },
            };
            driven.send(&event);
            let own = driven.heard();
            let ids: HashSet<u64> = own.nodes().iter().map(|node| node.id).collect();
            assert_eq!(ids.len(), own.nodes().len(), "{round} {step} {event:?}");
            // What is new is of parts that are there.
            let after = driven.heard_after(before.as_ref().unwrap_or(&own));
            if let Some(before) = &before {
                for news in after.since(before) {
                    let (News::Parts(id)
                    | News::Focus(id)
                    | News::Text(id)
                    | News::Cursor(id)
                    | News::Chosen(id)
                    | News::Name(id)
                    | News::Value(id)
                    | News::On(id)
                    | News::Open(id)) = news
                    else {
                        continue;
                    };
                    assert!(after.node(id).is_some(), "{round} {step} {news:?}");
                }
            }
            before = Some(after);
        }
    }
}

#[test]
fn a_window_with_a_folder_and_a_file_says_all_that_shows() {
    let files = [
        ("src/main.rs", "fn main() {}\n"),
        ("a.txt", "one two\nthree\n"),
    ];
    let place = folder("describing", &files);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    let window = whole_window();
    let own = described(&mut driven.workspace, &window);
    assert_eq!(
        (own.focus().part.role, &*own.focus().part.name),
        (Role::Field, "a.txt")
    );
    for command in [
        Command::Find,
        Command::Replace,
        Command::CommandPalette,
        Command::QuickOpen,
        Command::FindInFolder,
        Command::Settings,
        Command::About,
    ] {
        driven.run(command);
        driven.typed("one");
        described(&mut driven.workspace, &window);
        driven.key(Key::Down);
        described(&mut driven.workspace, &window);
    }
}
