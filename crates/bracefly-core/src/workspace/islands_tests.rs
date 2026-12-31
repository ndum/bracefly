//! The window with its islands: where they lie, and that everything answers
//! where it shows, on screens of every scale and with letters of their own
//! widths. The other tests of the window have it without these measures.

use super::driven::{Driven, PRESS, folder, three_files, whole_window};
use super::{Keys, Workspace};
use crate::frame::{Chrome, Fill, FontMetrics, Frame, Glyph, Layer, Quad, Rect, Viewport};
use crate::icons::Icon;
use crate::testing::{Place, uneven};
use crate::theme::Appearance;
use crate::ui::{App, Command, Event, Key, Modifiers, MouseAction, PointerShape};
use crate::workspace::sides::Side;

/// The scales of screens, and the height of the title bar that the editor
/// draws there; without one the system draws it.
pub(super) const SCREENS: [(f32, f32); 5] = [
    (1.0, 0.0),
    (1.0, 42.0),
    (1.25, 0.0),
    (1.5, 42.0),
    (2.0, 42.0),
];

/// A window of 1100 by 700 pixels at 100 % on a screen of the scale `scale`.
fn islands((scale, title): (f32, f32)) -> Viewport {
    let font = |size: f32, height: f32| FontMetrics {
        size: size * scale,
        cell_width: size * 0.6 * scale,
        line_height: (size * height * scale).round(),
        ascent: (size * (height + 0.7) / 2.0 * scale).round(),
        height: size * 1.2 * scale,
        widths: None,
        is_bold: false,
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the size of a window"
    )]
    let [width, height] = [1100.0, 700.0].map(|pixels: f32| (pixels * scale) as u32);
    Viewport {
        width,
        height,
        scale,
        text: font(14.0, 1.5),
        interface: FontMetrics {
            widths: Some(uneven()),
            ..font(13.0, 1.2)
        },
        chrome: Chrome::islands(scale, title),
        is_maximized: (title > 0.0).then_some(false),
        ..whole_window()
    }
}

/// A window with islands that gets its events where the user sees things.
pub(super) struct Seen {
    pub(super) driven: Driven,
    pub(super) window: Viewport,
}

/// Every glyph of `frame`, the ones that lie over the others last.
fn glyphs(frame: &Frame) -> Vec<Glyph> {
    let layers = frame.layers.iter().flat_map(|layer| &layer.glyphs);
    let all = layers.chain(&frame.glyphs).chain(&frame.overlay.glyphs);
    all.copied().collect()
}

impl Seen {
    pub(super) fn new(place: &Place, screen: (f32, f32)) -> Self {
        Self {
            driven: Driven::new(place),
            window: islands(screen),
        }
    }

    pub(super) fn frame(&mut self) -> Frame {
        self.driven.workspace.frame(&self.window)
    }

    pub(super) fn send(&mut self, event: &Event) -> bool {
        self.driven.send_in(event, &self.window)
    }

    pub(super) fn run(&mut self, command: Command) {
        self.send(&Event::Command(command));
    }

    pub(super) fn typed(&mut self, text: &str) {
        for character in text.chars() {
            self.send(&Event::Text(character.to_string()));
        }
    }

    /// The places of `text` in the window, each in the middle of its first
    /// letter: its letters stand on one line with nothing between them.
    fn places(&mut self, text: &str) -> Vec<(f32, f32)> {
        let glyphs = glyphs(&self.frame());
        let mut lines: Vec<(f32, Vec<Glyph>)> = Vec::new();
        for glyph in glyphs {
            match lines.iter_mut().find(|(line, _)| *line == glyph.baseline) {
                Some((_, line)) => line.push(glyph),
                None => lines.push((glyph.baseline, vec![glyph])),
            }
        }
        let letters: Vec<char> = text.chars().filter(|sign| !sign.is_whitespace()).collect();
        let size = self.window.interface.size;
        let mut places = Vec::new();
        for (_, line) in lines {
            let shown: Vec<char> = line.iter().map(|glyph| glyph.character).collect();
            let starts = shown.windows(letters.len()).enumerate();
            let starts = starts.filter(|(_, part)| *part == letters);
            places.extend(starts.map(|(start, _)| {
                let glyph = line[start];
                (glyph.x + size * 0.15, glyph.baseline - size * 0.25)
            }));
        }
        places
    }

    /// The place of `text`, which shows once.
    fn place(&mut self, text: &str) -> (f32, f32) {
        let places = self.places(text);
        assert_eq!(places.len(), 1, "{text}: {places:?}");
        places[0]
    }

    fn click(&mut self, (x, y): (f32, f32)) -> bool {
        let press = |action| Event::Mouse {
            action,
            x,
            y,
            modifiers: Modifiers::default(),
        };
        let changed = self.send(&press(PRESS));
        self.send(&press(MouseAction::Release));
        changed
    }

    fn press(&mut self, text: &str) {
        let place = self.place(text);
        self.click(place);
    }

    /// Clicks on the middle of the icon `icon`, which shows once.
    fn press_icon(&mut self, icon: Icon) {
        let frame = self.frame();
        let layers = frame.layers.iter().flat_map(|layer| &layer.icons);
        let all = layers.chain(&frame.icons).chain(&frame.overlay.icons);
        let marks: Vec<_> = all.filter(|mark| mark.icon == icon).collect();
        assert_eq!(marks.len(), 1, "{icon:?}");
        let (x, y, half) = (marks[0].x, marks[0].y, marks[0].size / 2.0);
        self.click((x + half, y + half));
    }

    fn workspace(&self) -> &Workspace {
        &self.driven.workspace
    }
}

/// The grounds of the islands of `frame`.
fn grounds(frame: &Frame) -> Vec<Rect> {
    frame.layers[0].quads.iter().map(|quad| quad.rect).collect()
}

fn holds(outer: &Rect, inner: &Rect) -> bool {
    inner.x >= outer.x
        && inner.y >= outer.y
        && inner.x + inner.width <= outer.x + outer.width + 0.01
        && inner.y + inner.height <= outer.y + outer.height + 0.01
}

#[test]
fn the_islands_stand_apart_on_the_ground_of_the_window() {
    let place = three_files("islands-apart");
    for screen in SCREENS {
        let mut seen = Seen::new(&place, screen);
        seen.driven.open(&place, "src/main.rs");
        seen.run(Command::FindInFolder);
        let window = seen.window;
        let frame = seen.frame();
        let palette = window.palette();
        assert_eq!(frame.background, palette.frame);
        let [tree, panel, text] = grounds(&frame)[..] else {
            panic!("three islands");
        };
        let Chrome {
            title,
            rail,
            gap,
            radius,
            ..
        } = window.chrome;
        #[expect(clippy::cast_precision_loss, reason = "the size of a window")]
        let (width, height) = (window.width as f32, window.height as f32);
        // The rail, the tree, a gap and the rest up to a gap at the edge.
        let top = if title > 0.0 { title } else { gap };
        assert_eq!((tree.x, tree.y), (rail, top), "{screen:?}");
        assert_eq!(text.x, tree.x + tree.width + gap);
        assert_eq!((text.y, text.x + text.width), (top, width - gap));
        assert_eq!((panel.x, panel.width), (text.x, text.width));
        // The panel stands a gap below the text, and both end with the tree
        // above the status bar.
        assert!((panel.y - gap - text.y - text.height).abs() < 1.0);
        assert_eq!(panel.y + panel.height, tree.y + tree.height);
        let bar = height - tree.y - tree.height;
        assert!((bar - 28.0 * screen.0).abs() <= 1.0, "{screen:?}: {bar}");
        // The corners of each are taken off after everything else there.
        let corners: Vec<&Quad> = frame
            .quads
            .iter()
            .filter(|quad| quad.fill == Fill::Corners)
            .collect();
        assert_eq!(corners.len(), 3);
        for (quad, area) in corners.iter().zip([tree, panel, text]) {
            assert_eq!((quad.rect, quad.radius), (area, radius));
            assert_eq!(quad.color, palette.frame);
        }
        // Without its files and its search a window has one island.
        seen.run(Command::ToggleFileTree);
        seen.driven.workspace.hide_lower();
        let [text] = grounds(&seen.frame())[..] else {
            panic!("one island");
        };
        assert_eq!((text.x, text.y), (rail, top));
        assert_eq!(text.width, width - rail - gap);
    }
}

#[test]
fn the_status_bar_has_the_whole_width_of_the_window() {
    let place = three_files("islands-status");
    for screen in SCREENS {
        let mut seen = Seen::new(&place, screen);
        seen.driven.open(&place, "src/main.rs");
        let frame = seen.frame();
        let island = grounds(&frame)[0];
        let glyphs = frame.glyphs.iter();
        let places: Vec<f32> = glyphs
            .filter(|glyph| glyph.baseline > island.y + island.height)
            .map(|glyph| glyph.x)
            .collect();
        let first = places.iter().copied().fold(f32::MAX, f32::min);
        let last = places.iter().copied().fold(f32::MIN, f32::max);
        // The path begins below the buttons at the side, and the last part ends
        // as far from the other edge.
        let Chrome { rail, inset, .. } = seen.window.chrome;
        let cell = seen.window.interface.cell_width;
        #[expect(clippy::cast_precision_loss, reason = "the size of a window")]
        let width = seen.window.width as f32;
        assert!((inset..rail).contains(&first), "{screen:?} {first}");
        let end = width - inset;
        assert!((end - 3.0 * cell..end).contains(&last), "{screen:?} {last}");
    }
}

#[test]
fn everything_lies_on_its_island() {
    let place = three_files("islands-inside");
    for screen in SCREENS {
        let mut seen = Seen::new(&place, screen);
        for name in ["src/main.rs", "src/one.rs", "readme.md"] {
            seen.driven.open(&place, name);
        }
        seen.run(Command::ReplaceInFolder);
        seen.typed("one");
        seen.send(&Event::Key {
            key: Key::Enter,
            modifiers: Modifiers::default(),
        });
        seen.run(Command::Replace);
        let frame = seen.frame();
        let islands = grounds(&frame);
        let size = seen.window.interface.size;
        let is_inside = |rect: &Rect| islands.iter().any(|island| holds(island, rect));
        // The title bar, the rail and the status bar stand on the ground.
        let (above, below) = (islands[0].y, islands[0].y + islands[0].height);
        let rail = seen.window.chrome.rail;
        for quad in &frame.quads {
            assert!(quad.rect.x < rail || is_inside(&quad.rect), "{quad:?}");
        }
        for glyph in &frame.glyphs {
            let letter = Rect {
                x: glyph.x,
                y: glyph.baseline - size * 0.8,
                width: size * 0.2,
                height: size,
            };
            let is_beside = !(above..below).contains(&glyph.baseline);
            assert!(is_beside || is_inside(&letter), "{glyph:?}");
        }
        for mark in &frame.icons {
            let area = Rect {
                x: mark.x,
                y: mark.y,
                width: mark.size,
                height: mark.size,
            };
            let is_beside = mark.x < rail || mark.y < above;
            assert!(is_beside || is_inside(&area), "{mark:?}");
        }
        for clip in frame.layers.iter().filter_map(|layer| layer.clip) {
            assert!(is_inside(&clip), "{clip:?} {islands:?}");
        }
        let caret = frame.active_caret().expect("a caret");
        assert!(is_inside(&caret.rect), "{caret:?}");
    }
}

#[test]
fn everything_answers_where_it_shows() {
    for screen in SCREENS {
        let place = three_files("islands-answer");
        let mut seen = Seen::new(&place, screen);
        // A folder of the tree opens, and a file with a double click.
        seen.press("src");
        let twice = seen.place("one.rs");
        seen.click(twice);
        seen.send(&Event::Mouse {
            action: MouseAction::Press { clicks: 2 },
            x: twice.0,
            y: twice.1,
            modifiers: Modifiers::default(),
        });
        seen.driven.workspace.follow_readings();
        assert_eq!(seen.driven.row(), ["[one.rs]"], "{screen:?}");
        seen.driven.open(&place, "readme.md");
        // On the tab of the name that also stands in the tree and in the
        // status bar.
        let tab = |seen: &mut Seen, name: &str| {
            let left = seen.workspace().beside_tree(&seen.window);
            let islands = seen.window.chrome.rail + left;
            let bar = seen.window.chrome.title + 60.0 * screen.0;
            let mut places = seen.places(name).into_iter();
            let place = places.find(|(x, y)| *x > islands && *y < bar);
            place.expect("the tab")
        };
        let one = tab(&mut seen, "one.rs");
        assert!(seen.click(one));
        assert_eq!(seen.driven.row(), ["[one.rs]", "readme.md"]);
        // A place in the text gets the cursor.
        let place_in_text = seen.place("fnone");
        seen.click(place_in_text);
        assert_eq!(seen.driven.line(), 2, "{screen:?}");
        assert_eq!(seen.workspace().keys, Keys::Text);
        // The parts of the status bar open their lists, whose rows answer.
        seen.press("UTF-8");
        assert!(seen.workspace().chooser.is_some());
        seen.press("UTF-16 LE");
        assert!(seen.workspace().chooser.is_none());
        assert_eq!(seen.places("UTF-16 LE").len(), 1, "{screen:?}");
        // The search opens from the rail; a result opens its file.
        seen.press_icon(Icon::Find);
        seen.typed("Nothing");
        seen.send(&Event::Key {
            key: Key::Enter,
            modifiers: Modifiers::default(),
        });
        seen.press("Nothing.");
        assert_eq!(seen.driven.row(), ["one.rs", "[readme.md]"], "{screen:?}");
        seen.press("Cc");
        assert!(seen.workspace().panel.options().case);
        // The settings open from the rail, and a control answers, as do the
        // sections beside it.
        seen.press_icon(Icon::Find);
        seen.press_icon(Icon::Settings);
        assert_eq!(seen.workspace().tabs.len(), 3);
        seen.press("Dark");
        let appearance = seen.workspace().style().appearance;
        assert_eq!(appearance, Some(Appearance::Dark), "{screen:?}");
        seen.press_icon(Icon::Keyboard);
        assert_eq!(
            seen.places("Suggestions while typing").len(),
            1,
            "{screen:?}"
        );
    }
}

#[test]
fn both_sides_of_the_text_answer_where_they_show() {
    let files = [
        ("a.txt", "alpha\nbeta\ngamma\n"),
        ("b.txt", "one\ntwo\nthree\n"),
    ];
    let place = folder("islands-sides", &files);
    for screen in SCREENS {
        let mut seen = Seen::new(&place, screen);
        for (name, _) in files {
            seen.driven.open(&place, name);
        }
        seen.send(&Event::Command(Command::MoveTab));
        let (window, chrome) = (seen.window, seen.window.chrome);
        // The two islands lie a gap apart, and the right one ends where the
        // text does with one side.
        let island = |seen: &Seen, side| {
            let viewport = seen.workspace().islands(&window);
            seen.workspace().island(side, &viewport).area()
        };
        let [left, right] = [Side::Left, Side::Right].map(|side| island(&seen, side));
        assert_eq!(left.x + left.width + chrome.gap, right.x, "{screen:?}");
        let ground = window.palette().background;
        let drawn = seen.frame().layers.swap_remove(0).quads.into_iter();
        let drawn = drawn
            .filter(|quad| quad.color == ground)
            .map(|quad| quad.rect);
        let origin = chrome.rail;
        for area in [left, right] {
            let is_drawn = |rect: Rect| rect.x == origin + area.x && rect.width == area.width;
            assert!(drawn.clone().any(is_drawn), "{screen:?}");
        }
        assert!(right.x + right.width <= window.area().width - origin - chrome.gap);
        // What stands on each answers there.
        let text = seen.place("gamma");
        seen.click(text);
        assert_eq!(
            (seen.driven.selected().0.as_str(), seen.driven.line()),
            ("a.txt", 3)
        );
        let text = seen.place("two");
        seen.click(text);
        assert_eq!(
            (seen.driven.selected().0.as_str(), seen.driven.line()),
            ("b.txt", 2)
        );
        // All of the gap moves, with the pointer in its middle.
        let y = text.1 + 100.0;
        let from = origin + left.x + left.width;
        for part in [0.0, 0.5, 0.95] {
            let shape = seen
                .workspace()
                .pointer_shape(from + part * chrome.gap, y, &window);
            assert_eq!(shape, PointerShape::Columns, "{screen:?} {part}");
        }
        let from = from + chrome.gap / 2.0;
        for (action, x) in [
            (PRESS, from),
            (MouseAction::Drag, from - 90.0),
            (MouseAction::Release, from - 90.0),
        ] {
            seen.send(&Event::Mouse {
                action,
                x,
                y,
                modifiers: Modifiers::default(),
            });
        }
        assert_eq!(
            island(&seen, Side::Left).width,
            left.width - 90.0,
            "{screen:?}"
        );
        assert_eq!(island(&seen, Side::Right).x, right.x - 90.0);
        assert_eq!(island(&seen, Side::Right).width, right.width + 90.0);
    }
}

#[test]
fn a_tab_closes_on_its_cross_and_the_row_scrolls_to_both_ends() {
    let names: Vec<String> = (10..30).map(|number| format!("f{number}.txt")).collect();
    let files: Vec<_> = names.iter().map(|name| (name.as_str(), "one")).collect();
    let place = folder("islands-tabs", &files);
    for screen in SCREENS {
        let mut seen = Seen::new(&place, screen);
        for name in &names {
            seen.driven.open(&place, name);
        }
        let layer = |frame: &Frame| -> Layer {
            let mut layers = frame.layers.iter();
            let tabs = layers.rfind(|layer| layer.icons.len() > 1);
            tabs.expect("the tabs").clone()
        };
        // The last tab is active: it ends a gap before the edge.
        let gap = seen.window.chrome.gap;
        let shown = layer(&seen.frame());
        let clip = shown.clip.expect("the edges of the row");
        let ground = seen.window.palette().tab;
        let active = |layer: &Layer| {
            let mut quads = layer.quads.iter().filter(|quad| quad.color == ground);
            quads.next().expect("the active tab").rect
        };
        let last = active(&shown);
        assert!((last.x + last.width + gap - clip.x - clip.width).abs() < 0.01);
        // As many crosses as tabs, and the last one closes the last tab.
        let crosses = shown
            .glyphs
            .iter()
            .filter(|glyph| glyph.character == '\u{D7}');
        let cross = crosses.max_by(|one, other| one.x.total_cmp(&other.x));
        let cross = *cross.expect("a cross");
        seen.click((cross.x + 2.0, cross.baseline - 2.0));
        assert_eq!(seen.workspace().tab_count(), 19, "{screen:?}");
        assert!(seen.driven.row().iter().all(|name| !name.contains("f29")));
        // The first one begins a gap after the other edge.
        seen.driven.workspace.choose_tab(0);
        let first = active(&layer(&seen.frame()));
        assert!((first.x - clip.x - gap).abs() < 0.01, "{first:?} {clip:?}");
        // A press between two tabs hits none.
        let between = (
            first.x + first.width + gap / 4.0,
            first.y + first.height / 2.0,
        );
        assert!(!seen.click(between));
        assert_eq!(seen.workspace().tabs.active_index(), 0);
    }
}

#[test]
fn what_lies_under_the_pointer_shows_it() {
    let place = three_files("islands-pointer");
    for screen in SCREENS {
        let mut seen = Seen::new(&place, screen);
        seen.driven.open(&place, "src/main.rs");
        seen.driven.open(&place, "readme.md");
        let palette = seen.window.palette();
        let point = |seen: &mut Seen, at| seen.send(&Event::Pointer(at));
        let tab = seen.places("main.rs");
        let tab = tab
            .into_iter()
            .find(|(x, y)| *y < 70.0 * screen.0 && *x > 100.0);
        let icons = seen.frame().icons;
        let button = icons.iter().find(|mark| mark.icon == Icon::Find);
        let button = button.map(|mark| (mark.x + 2.0, mark.y + 2.0));
        for (at, color) in [
            (seen.place("src"), palette.hover),
            (tab.expect("the tab"), palette.hover),
            (button.expect("the button"), palette.frame_hover),
        ] {
            let without = seen.frame();
            assert!(point(&mut seen, Some(at)), "{screen:?} {at:?}");
            let with = seen.frame();
            let count = |frame: &Frame| {
                let layers = frame.layers.iter().flat_map(|layer| &layer.quads);
                let quads = layers.chain(&frame.quads);
                quads
                    .filter(|quad| quad.color == color && holds_point(&quad.rect, at))
                    .count()
            };
            assert_eq!((count(&without), count(&with)), (0, 1), "{screen:?} {at:?}");
            // A move there changes nothing.
            assert!(!point(&mut seen, Some((at.0 + 1.0, at.1))));
            assert!(point(&mut seen, None));
        }
        // An open box covers all of it.
        let folder = seen.place("src");
        seen.run(Command::CommandPalette);
        point(&mut seen, Some(folder));
        let frame = seen.frame();
        assert!(frame.quads.iter().all(|quad| quad.color != palette.hover));
    }
}

fn holds_point(rect: &Rect, (x, y): (f32, f32)) -> bool {
    (rect.x..rect.x + rect.width).contains(&x) && (rect.y..rect.y + rect.height).contains(&y)
}

#[test]
fn the_gap_between_two_islands_moves_their_edge() {
    let place = three_files("islands-edges");
    for screen in SCREENS {
        let mut seen = Seen::new(&place, screen);
        seen.driven.open(&place, "src/main.rs");
        seen.run(Command::FindInFolder);
        let [tree, panel, text] = grounds(&seen.frame())[..] else {
            panic!("three islands");
        };
        let shape = |seen: &Seen, x, y| seen.workspace().pointer_shape(x, y, &seen.window);
        let middle = (tree.x + tree.width + text.x) / 2.0;
        assert_eq!(shape(&seen, middle, text.y + 200.0), PointerShape::Columns);
        let above = panel.y - seen.window.chrome.gap / 2.0;
        assert_eq!(shape(&seen, text.x + 300.0, above), PointerShape::Rows);
        // The edge follows the pointer, wherever in the gap it was taken.
        for (action, x) in [
            (PRESS, middle),
            (MouseAction::Drag, middle + 40.0),
            (MouseAction::Release, middle + 40.0),
        ] {
            seen.send(&Event::Mouse {
                action,
                x,
                y: text.y + 200.0,
                modifiers: Modifiers::default(),
            });
        }
        let wider = grounds(&seen.frame());
        assert!(
            (wider[0].width - tree.width - 40.0).abs() <= 1.0,
            "{screen:?}"
        );
        assert_eq!(
            wider[2].x,
            wider[0].x + wider[0].width + seen.window.chrome.gap
        );
    }
}

#[test]
fn a_menu_opens_at_the_pointer() {
    let place = three_files("islands-menu");
    for screen in SCREENS {
        let mut seen = Seen::new(&place, screen);
        seen.driven.open(&place, "src/main.rs");
        for text in ["readme.md", "letone", "UTF-8"] {
            let at = seen.place(text);
            seen.send(&Event::ContextMenu(Some(at)));
            let (_, shown) = seen.driven.platform.menus.pop().expect("a menu");
            let near = |one: f32, other: f32| (one - other).abs() < 0.01;
            assert!(
                near(shown.0, at.0) && near(shown.1, at.1),
                "{text} {screen:?}"
            );
        }
        // From the keyboard it is that of the chosen row of the tree, below it.
        seen.press("readme.md");
        let (x, y) = seen.place("readme.md");
        seen.send(&Event::ContextMenu(None));
        let (_, shown) = seen.driven.platform.menus.pop().expect("a menu");
        assert!(
            shown.1 > y && shown.1 < y + 26.0 * screen.0,
            "{shown:?} {y}"
        );
        assert!(shown.0 > seen.window.chrome.rail && shown.0 < x + 100.0);
    }
}

#[test]
fn a_small_window_keeps_to_its_edges() {
    let place = three_files("islands-small");
    let screen = SCREENS[1];
    let mut seen = Seen::new(&place, screen);
    seen.driven.open(&place, "src/main.rs");
    seen.run(Command::FindInFolder);
    for (width, height) in (0..400)
        .step_by(13)
        .flat_map(|width| [(width, 300), (300, width)])
    {
        seen.window.width = width;
        seen.window.height = height;
        // Nothing of it goes wrong, whatever is left of the islands.
        let frame = seen.frame();
        for area in grounds(&frame) {
            assert!(area.width >= 0.0 && area.height >= 0.0, "{width} {height}");
        }
        seen.click((20.0, 20.0));
        seen.click((150.0, 100.0));
        seen.send(&Event::Pointer(Some((100.0, 60.0))));
    }
}
