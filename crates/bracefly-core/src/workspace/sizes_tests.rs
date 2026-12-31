//! Tests of a text and an interface whose fonts have sizes of their own:
//! whatever size the one has, the other one looks and takes the pointer as
//! before.

use super::Workspace;
use super::driven::{Driven, PRESS, folder, whole_window};
use crate::frame::{FontMetrics, FontUse, Frame, Layer, Rect, Viewport};
use crate::settings::Settings;
use crate::testing::{Place, turn};
use crate::ui::{App, Command, Event, Key, Language, Modifiers, MouseAction, Wheel, WheelUnit};
use crate::workspace::sides::Side;

/// A font with cells of 12 by 24 pixels, where the other tests have 8 by 16.
const LARGE: FontMetrics = FontMetrics {
    size: 19.5,
    cell_width: 12.0,
    line_height: 24.0,
    ascent: 18.0,
    height: 22.5,
    widths: None,
    is_bold: false,
};

/// Two windows that get the same events and differ in the size of a font.
struct Two {
    driven: [Driven; 2],
    windows: [Viewport; 2],
}

impl Two {
    /// Two windows with the folder of `place`, the second one with `other`.
    /// They are two editors, and neither saves by itself: the other one would
    /// see a change from outside.
    fn new(place: &Place, other: Viewport) -> Self {
        let by_hand = |_| {
            let read = Settings::read("auto_save = false");
            read.expect("settings").0
        };
        let driven = [(); 2].map(|()| {
            let mut driven = Driven::new(place);
            let workspace = &driven.workspace;
            workspace.change_settings(by_hand, &mut driven.platform);
            driven
        });
        Self {
            driven,
            windows: [whole_window(), other],
        }
    }

    fn open(&mut self, place: &Place, names: &[&str]) {
        for driven in &mut self.driven {
            for name in names {
                driven.open(place, name);
            }
        }
    }

    fn send(&mut self, event: &Event) {
        for (driven, window) in self.driven.iter_mut().zip(&self.windows) {
            driven.send_in(event, window);
        }
    }

    fn run(&mut self, command: Command) {
        self.send(&Event::Command(command));
    }

    fn key(&mut self, key: Key) {
        self.held(key, Modifiers::default());
    }

    fn held(&mut self, key: Key, modifiers: Modifiers) {
        self.send(&Event::Key { key, modifiers });
    }

    fn typed(&mut self, text: &str) {
        for character in text.chars() {
            self.send(&Event::Text(character.to_string()));
        }
    }

    /// Presses and lets go of the main button at the same point of both.
    fn click(&mut self, x: f32, y: f32) {
        for action in [PRESS, MouseAction::Release] {
            self.send(&mouse(action, x, y));
        }
    }

    fn frames(&mut self) -> [Frame; 2] {
        let [one, two] = &mut self.driven;
        let [small, large] = &self.windows;
        [one.workspace.frame(small), two.workspace.frame(large)]
    }

    /// The room of the text in each window.
    fn areas(&self) -> [Rect; 2] {
        [0, 1].map(|index| {
            let workspace = &self.driven[index].workspace;
            let above = workspace.islands(&self.windows[index]);
            workspace.text_area(&above).expect("a text").0
        })
    }

    /// What the windows show beside their texts.
    fn interfaces(&mut self) -> [Frame; 2] {
        self.frames().map(|mut frame| {
            let is_interface = |layer: &Layer| layer.font == FontUse::INTERFACE;
            frame.layers.retain(is_interface);
            frame
        })
    }

    /// Both windows show the same interface when they are narrower, where
    /// parts of it give way; returns how many characters it has in each width.
    fn assert_same_interface_when_narrow(&mut self, step: &str) -> Vec<usize> {
        let whole = whole_window().width;
        let mut counts = Vec::new();
        for width in (300..whole).step_by(40).chain([whole]) {
            for window in &mut self.windows {
                window.width = width;
            }
            let [one, two] = self.interfaces();
            assert_eq!(one, two, "{step} in a width of {width}");
            counts.push(one.glyphs.len() + one.overlay.glyphs.len());
        }
        counts.dedup();
        counts
    }

    /// Both windows show the same interface, and the pointer has the same
    /// shape over each part of it.
    fn assert_same_interface(&mut self, step: &str) {
        let [one, two] = self.interfaces();
        assert!(!one.glyphs.is_empty(), "{step}");
        assert_eq!(one, two, "{step}");
        let [one, two] = &self.driven;
        let above = one.workspace.islands(&self.windows[0]);
        let text = one.workspace.text_area(&above).map(|(area, _)| area);
        for point in points(1000.0, 824.0) {
            let (x, y) = point;
            let is_text = text.is_some_and(|area| {
                (area.x..area.x + area.width).contains(&x)
                    && (area.y..area.y + area.height).contains(&y)
            });
            if !is_text {
                let shape = |driven: &Driven, window| driven.workspace.pointer_shape(x, y, window);
                let shapes = [shape(one, &self.windows[0]), shape(two, &self.windows[1])];
                assert_eq!(shapes[0], shapes[1], "{step} at {point:?}");
            }
        }
    }

    /// Sends both windows the event that `event` makes of the point `x`, `y`
    /// of the room of their text.
    fn in_text(&mut self, event: impl Fn(f32, f32) -> Event, x: f32, y: f32) {
        let areas = self.areas();
        for (index, area) in areas.into_iter().enumerate() {
            let event = event(area.x + x, area.y + y);
            self.driven[index].send_in(&event, &self.windows[index]);
        }
    }

    /// Gives the second window the size at which its text has as much room
    /// as that of the first one.
    fn fit(&mut self) {
        // The tree takes a part of every pixel that the window gains.
        for _ in 0..12 {
            let [one, two] = self.areas();
            let window = &mut self.windows[1];
            let fitted = |size: u32, missing: f32| {
                #[expect(clippy::cast_possible_truncation, reason = "whole pixels")]
                size.checked_add_signed(missing as i32).expect("a size")
            };
            window.width = fitted(window.width, one.width - two.width);
            window.height = fitted(window.height, one.height - two.height);
        }
        let [one, two] = self.areas();
        assert_eq!((one.width, one.height), (two.width, two.height));
        assert!(two.x > one.x && two.y > one.y, "the interface is larger");
    }

    /// Both windows show the same text in the room for it, with the same
    /// scroll bars, and the pointer has the same shape over it.
    fn assert_same_text(&mut self, step: &str) {
        let areas = self.areas();
        let mut frames = self.frames().into_iter();
        let shown = areas.map(|area| text_in(&frames.next().expect("two frames"), area));
        let [one, two] = shown;
        assert!(one[1].glyphs.len() > 20, "{step}");
        assert_eq!(one, two, "{step}");
        for (x, y) in points(areas[0].width, areas[0].height) {
            let [one, two] = [0, 1].map(|index| {
                let (area, window) = (areas[index], &self.windows[index]);
                let workspace: &Workspace = &self.driven[index].workspace;
                workspace.pointer_shape(area.x + x, area.y + y, window)
            });
            assert_eq!(one, two, "{step} at {x}, {y}");
        }
    }
}

/// The names of the open tabs.
fn tabs(driven: &Driven) -> Vec<String> {
    let names = driven.workspace.tabs.iter();
    names.map(|tab| tab.name(Language::English)).collect()
}

/// Points all over an area of this size.
fn points(width: f32, height: f32) -> impl Iterator<Item = (f32, f32)> {
    let along = |size: f32, step: f32| {
        std::iter::successors(Some(1.0), move |at| Some(at + step)).take_while(move |at| *at < size)
    };
    along(height, 8.0).flat_map(move |y| along(width, 25.0).map(move |x| (x, y)))
}

fn mouse(action: MouseAction, x: f32, y: f32) -> Event {
    Event::Mouse {
        action,
        x,
        y,
        modifiers: Modifiers::default(),
    }
}

/// The gutter and the text of `frame` and the scroll bars above them, from the
/// top left corner of `area`, where they are.
fn text_in(frame: &Frame, area: Rect) -> [Layer; 3] {
    let is_text = |layer: &&Layer| layer.font == FontUse::TEXT;
    let mut layers: Vec<Layer> = frame.layers.iter().filter(is_text).cloned().collect();
    layers.push(Layer {
        quads: frame.overlay.quads.clone(),
        ..Layer::default()
    });
    for layer in &mut layers {
        let quads = layer.quads.iter_mut().map(|quad| &mut quad.rect);
        let caret = layer.caret.iter_mut().map(|caret| &mut caret.rect);
        for rect in quads.chain(&mut layer.clip).chain(caret) {
            rect.x -= area.x;
            rect.y -= area.y;
        }
        for glyph in &mut layer.glyphs {
            glyph.x -= area.x;
            glyph.baseline -= area.y;
        }
    }
    layers.try_into().expect("the gutter and the text")
}

/// A folder with more entries than a window has rows, texts and a file that is
/// none.
fn large_folder(test: &str) -> Place {
    let mut files = vec![
        (
            "src/deep/one.rs".to_owned(),
            "fn one() {}\n// one\n".to_owned(),
        ),
        ("a.txt".to_owned(), "one\ntwo ones\n".to_owned()),
        ("b.txt".to_owned(), "none\n".to_owned()),
    ];
    files.extend((10..90).map(|number| (format!("many/{number}.txt"), "one\n".repeat(3))));
    let files: Vec<_> = files
        .iter()
        .map(|(name, text)| (&**name, &**text))
        .collect();
    let place = folder(test, &files);
    place.write("data.bin", b"\x89PNG\r\n\x1A\n\0\0\0\rIHDR");
    place
}

#[test]
#[expect(clippy::too_many_lines, reason = "one state after the other")]
fn the_size_of_the_text_changes_nothing_of_the_interface() {
    let place = large_folder("text-size");
    let other = Viewport {
        text: LARGE,
        ..whole_window()
    };
    let mut two = Two::new(&place, other);
    two.assert_same_interface("an empty window");
    two.open(&place, &["b.txt", "a.txt"]);
    two.assert_same_interface("two tabs");
    let [one, large] = two.frames().map(|frame| frame.layers);
    assert_ne!(one, large, "the text has another size");
    // The tree: a row under the pointer, folders that open, the wheel, the
    // fingers, and a field for a name.
    two.send(&Event::Pointer(Some((60.0, 40.0))));
    two.assert_same_interface("the pointer over the tree");
    two.click(60.0, 24.0);
    for driven in &two.driven {
        let tree = driven.workspace.tree.as_ref().expect("a tree");
        assert!(tree.rows.len() > 80, "the folder with the most files");
    }
    two.assert_same_interface("a folder in the tree");
    two.send(&turn(5.0, 60.0, 300.0));
    let fingers = |x, y| Event::Scroll {
        wheel: Wheel {
            down: 30.0,
            right: 0.0,
            unit: WheelUnit::Pixels,
        },
        x,
        y,
    };
    two.send(&fingers(60.0, 300.0));
    two.assert_same_interface("the tree further down");
    two.click(60.0, 200.0);
    two.assert_same_interface("a file from the tree");
    two.send(&Event::ContextMenu(None));
    two.run(Command::Rename);
    two.typed("new");
    two.assert_same_interface("a field in the tree");
    two.assert_same_interface_when_narrow("a field in the tree");
    for driven in &two.driven {
        assert!(driven.workspace.field.is_some());
    }
    two.key(Key::Escape);
    two.send(&Event::ContextMenu(Some((60.0, 200.0))));
    let menus = two.driven.each_ref().map(|driven| {
        let points = driven.platform.menus.iter().map(|(_, point)| *point);
        points.collect::<Vec<_>>()
    });
    assert_eq!(menus[0], menus[1]);
    assert!(!menus[0].is_empty());
    // The tabs.
    two.send(&Event::Pointer(Some((420.0, 14.0))));
    two.assert_same_interface("the pointer over a tab");
    two.click(300.0, 14.0);
    two.assert_same_interface("another tab");
    // More of them than have room, and the wheel and the fingers over them.
    let many: [usize; 16] = std::array::from_fn(|number| 10 + number);
    let many = many.map(|number| format!("many/{number}.txt"));
    two.open(&place, &many.each_ref().map(String::as_str));
    two.assert_same_interface("many tabs");
    two.send(&turn(-3.0, 500.0, 14.0));
    let [scrolled, _] = two
        .driven
        .each_ref()
        .map(|it| it.workspace.tabs.row(Side::Left).scroll);
    assert!(scrolled > 0.0, "the start of the row is still out of sight");
    two.assert_same_interface("many tabs, scrolled back");
    two.send(&fingers(500.0, 14.0));
    two.assert_same_interface("many tabs, scrolled on");
    for _ in many {
        two.run(Command::CloseTab);
    }
    // The bar of the search and its row for the replacement.
    two.run(Command::Find);
    two.typed("one");
    two.assert_same_interface("the search");
    two.run(Command::Replace);
    two.typed("two");
    two.assert_same_interface("the replacement");
    two.assert_same_interface_when_narrow("the replacement");
    let alt = Modifiers {
        alt: true,
        ..Modifiers::default()
    };
    two.held(Key::Down, alt);
    two.assert_same_interface("a list without an entry");
    two.key(Key::Escape);
    two.key(Key::Escape);
    // The panel of the folder search.
    two.run(Command::FindInFolder);
    two.typed("one");
    two.key(Key::Enter);
    two.assert_same_interface("the panel");
    two.send(&turn(3.0, 700.0, 740.0));
    two.send(&fingers(700.0, 740.0));
    two.assert_same_interface("the results further down");
    two.click(700.0, 740.0);
    two.assert_same_interface("a result");
    two.run(Command::ReplaceInFolder);
    two.assert_same_interface("the panel with a replacement");
    two.assert_same_interface_when_narrow("the panel with a replacement");
    two.run(Command::FindInFolder);
    // More of the last searches than have room, below the field and above it.
    for number in 0..15 {
        two.run(Command::SelectAll);
        two.typed(&number.to_string());
        two.key(Key::Enter);
    }
    two.held(Key::Down, alt);
    two.assert_same_interface("the list of the last searches");
    let [before, _] = two.interfaces();
    let entry = &before.overlay.glyphs[0];
    two.send(&fingers(entry.x, entry.baseline));
    two.assert_same_interface("the list of the last searches, scrolled");
    let [after, _] = two.interfaces();
    assert_ne!(before.overlay.glyphs, after.overlay.glyphs);
    two.key(Key::Escape);
    two.key(Key::Escape);
    // The boxes.
    for (command, text) in [
        (Command::CommandPalette, "font"),
        (Command::QuickOpen, "1"),
        (Command::SearchEverywhere, "one"),
        (Command::RecentFiles, ""),
        (Command::ChangeLanguage, "r"),
        (Command::GoToLine, "1"),
    ] {
        two.run(command);
        two.typed(text);
        two.key(Key::Down);
        two.send(&turn(2.0, 500.0, 200.0));
        two.send(&fingers(500.0, 200.0));
        two.assert_same_interface(&format!("{command:?}"));
        // Once more, which takes the ignored files in, says so in the box.
        if command == Command::QuickOpen {
            two.run(command);
        }
        two.assert_same_interface_when_narrow(&format!("{command:?}"));
        two.key(Key::Escape);
        two.key(Key::Escape);
    }
    // A click on one of the files in the box opens it.
    two.run(Command::QuickOpen);
    two.typed("1");
    two.click(500.0, 200.0);
    two.assert_same_interface("a file from the box");
    let [one, large] = two.driven.each_ref().map(|driven| {
        let workspace = &driven.workspace;
        assert!(workspace.chooser.is_none(), "the click opened a file");
        (workspace.tabs.active_index(), tabs(driven))
    });
    assert_eq!(one, large);
    // Each part of the status bar.
    for x in [400.0, 600.0, 700.0, 800.0, 900.0, 980.0] {
        two.send(&Event::Pointer(Some((x, 812.0))));
        two.click(x, 812.0);
        two.assert_same_interface(&format!("the status bar at {x}"));
        two.key(Key::Escape);
    }
    // A page instead of a text, and a bar about a file that is gone.
    two.open(&place, &["data.bin"]);
    two.assert_same_interface("a file that is no text");
    for driven in &two.driven {
        assert!(
            !driven.workspace.tabs[driven.workspace.tabs.active_index()]
                .doc()
                .is_text()
        );
    }
    two.open(&place, &["a.txt"]);
    two.typed("x");
    std::fs::remove_file(place.join("a.txt")).expect("the file goes");
    two.send(&Event::FilesChanged);
    assert_ne!(two.driven[0].notice(), "");
    two.assert_same_interface("a bar about the file");
    two.assert_same_interface_when_narrow("a bar about the file");
}

#[test]
fn a_field_takes_the_pointer_and_the_toggles_in_the_size_of_the_interface() {
    let place = large_folder("text-size-fields");
    let other = Viewport {
        text: LARGE,
        ..whole_window()
    };
    let mut two = Two::new(&place, other);
    two.open(&place, &["a.txt"]);
    two.run(Command::Find);
    let text = "abcdefghijklmnop";
    two.typed(text);
    // The place of the letter `k` in the field.
    let [frame, _] = two.frames();
    let glyphs = frame.layers.iter().flat_map(|layer| &layer.glyphs);
    let mut glyphs = glyphs.chain(&frame.glyphs).chain(&frame.overlay.glyphs);
    let k = glyphs.find(|glyph| glyph.character == 'k').expect("a k");
    two.click(k.x, k.baseline - 4.0);
    two.typed("X");
    two.assert_same_interface("a click in the field");
    for driven in &two.driven {
        assert_eq!(driven.workspace.search.query().0, "abcdefghijXklmnop");
    }
    // In a narrow field the toggles give way to the text.
    two.run(Command::FindInFolder);
    two.typed(text);
    let counts = two.assert_same_interface_when_narrow("the panel");
    assert!(counts.len() > 10, "{counts:?}");
}

#[test]
fn the_page_of_an_empty_window_has_the_size_of_the_interface() {
    let window = whole_window();
    let frame = |window: &Viewport| {
        let mut driven = Driven::of(Workspace::new());
        driven.send_in(&Event::Focus(true), window);
        driven.workspace.frame(window)
    };
    let start = frame(&window);
    assert!(start.glyphs.len() > 20);
    // Also where a low window leaves no room for some of its rows.
    for height in (0..200).step_by(8).chain([window.height]) {
        let window = Viewport { height, ..window };
        let text = LARGE;
        assert_eq!(
            frame(&Viewport { text, ..window }),
            frame(&window),
            "{height}"
        );
    }
    // A click on one of the files opened last.
    let place = folder("start-size", &[("a", ""), ("b", ""), ("c", ""), ("d", "")]);
    let text = LARGE;
    for window in [window, Viewport { text, ..window }] {
        let mut driven = Driven::of(Workspace::new());
        let paths = ["a", "b", "c", "d"].map(|name| place.join(name));
        driven.workspace.editor.borrow_mut().recent_paths = paths.to_vec();
        // The tab bar, two empty rows and two files.
        let y = 28.0 + 4.0 * 16.0 + 8.0;
        driven.send_in(&mouse(PRESS, 60.0, y), &window);
        assert_eq!(tabs(&driven), ["c"]);
    }
    let interface = LARGE;
    let larger = frame(&Viewport {
        interface,
        ..window
    });
    assert_eq!(larger.glyphs.len(), start.glyphs.len());
    assert_ne!(larger.glyphs, start.glyphs);
}

#[test]
fn the_size_of_the_interface_changes_nothing_of_the_text() {
    let long = "a long line with words that can wrap ".repeat(12);
    let text = format!("{long}\nfn one() {{ (two) }}\n{}", "short\n".repeat(200));
    let place = folder("interface-size", &[("a.rs", &text)]);
    let other = Viewport {
        interface: LARGE,
        ..whole_window()
    };
    let mut two = Two::new(&place, other);
    two.open(&place, &["a.rs"]);
    two.fit();
    two.assert_same_text("the text");
    // The keys and their pages.
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    for (key, modifiers) in [
        (Key::Down, Modifiers::default()),
        (Key::End, Modifiers::default()),
        (Key::Right, shift),
        (Key::PageDown, Modifiers::default()),
        (Key::PageDown, shift),
        (Key::Up, Modifiers::default()),
    ] {
        two.held(key, modifiers);
        two.assert_same_text(&format!("{key:?}"));
    }
    // The pointer: a click, a drag, the wheel, the fingers and the bar.
    let press = |x, y| mouse(PRESS, x, y);
    let drag = |x, y| mouse(MouseAction::Drag, x, y);
    let release = |x, y| mouse(MouseAction::Release, x, y);
    two.run(Command::ScrollToStart);
    two.in_text(press, 131.0, 70.0);
    two.assert_same_text("a click");
    two.in_text(drag, 260.0, 41.0);
    two.in_text(release, 260.0, 41.0);
    two.assert_same_text("a drag");
    two.in_text(|x, y| turn(2.5, x, y), 200.0, 300.0);
    two.assert_same_text("the wheel");
    let fingers = Wheel {
        down: 37.0,
        right: 0.0,
        unit: WheelUnit::Pixels,
    };
    let moved = |x, y| Event::Scroll {
        wheel: fingers,
        x,
        y,
    };
    two.in_text(moved, 200.0, 300.0);
    two.assert_same_text("the fingers");
    let edge = two.areas()[0].width - 3.0;
    two.in_text(|x, y| Event::Pointer(Some((x, y))), edge, 300.0);
    two.in_text(press, edge, 300.0);
    two.in_text(drag, edge, 200.0);
    two.assert_same_text("the scroll bar");
    two.in_text(release, edge, 200.0);
    // The menu of the text opens at its cursor.
    two.run(Command::ScrollToStart);
    two.in_text(press, 131.0, 70.0);
    two.in_text(release, 131.0, 70.0);
    two.send(&Event::ContextMenu(None));
    let areas = two.areas();
    let [one, large] = [0, 1].map(|index| {
        let (_, (x, y)) = two.driven[index].platform.menus.last().expect("a menu");
        (x - areas[index].x, y - areas[index].y)
    });
    assert_eq!(one, large);
    // Typing, more cursors and lines that go beyond the edge.
    two.typed("new");
    two.run(Command::AddCursorBelow);
    two.typed("(");
    two.assert_same_text("typing");
    two.run(Command::ToggleWrapping);
    two.key(Key::End);
    two.assert_same_text("wrapped lines");
    two.run(Command::ToggleWrapping);
    two.run(Command::ScrollToStart);
    two.in_text(press, 131.0, 8.0);
    two.in_text(release, 131.0, 8.0);
    let characters = |[frame, _]: [Frame; 2]| {
        let of_text = |layer: &Layer| layer.font == FontUse::TEXT;
        let layers = frame.layers.into_iter().filter(of_text);
        layers.flat_map(|layer| layer.glyphs).collect::<Vec<_>>()
    };
    let start = characters(two.frames());
    two.key(Key::End);
    assert_ne!(characters(two.frames()), start, "the text moves sideways");
    two.assert_same_text("the end of a long line");
}
