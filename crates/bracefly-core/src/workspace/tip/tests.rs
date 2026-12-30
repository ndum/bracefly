//! Tests of the box that names what the pointer rests on: when it comes and goes, what it
//! says, and where it lies. That every button without its name on it has one is part of what
//! is asked of every window (`describing_tests`).

use std::time::{Duration, Instant};

use super::super::describing_tests::described;
use super::{REST, Told};
use crate::access::Part;
use crate::frame::{Chrome, Rect, Viewport};
use crate::testing::Place;
use crate::ui::{App, Command, Event, Key, Modifiers, MouseAction};
use crate::workspace::driven::{Driven, folder, whole_window};

/// A window with a title bar of its own, the strip at its left and a button for each part.
fn window() -> Viewport {
    Viewport {
        chrome: Chrome::islands(1.0, 42.0),
        is_maximized: Some(false),
        ..whole_window()
    }
}

fn driven(test: &str) -> (Place, Driven) {
    let place = folder(test, &[("a.txt", "one two\n"), ("b.txt", "one\n")]);
    let mut driven = Driven::new(&place);
    driven.window = Some(window());
    driven.open(&place, "a.txt");
    (place, driven)
}

/// The middle of `area`.
fn middle(area: &Rect) -> (f32, f32) {
    (area.x + area.width / 2.0, area.y + area.height / 2.0)
}

impl Driven {
    /// Moves the pointer to a point of the window.
    fn point_at(&mut self, at: (f32, f32)) -> bool {
        self.send(&Event::Pointer(Some(at)))
    }

    /// A tick, as if so much time had gone by before it.
    fn after(&mut self, time: Duration) -> bool {
        let earlier = |at: Option<Instant>| at.and_then(|at| at.checked_sub(time));
        let tip = &mut self.workspace.tip;
        (tip.moved, tip.gone) = (earlier(tip.moved), earlier(tip.gone));
        self.send(&Event::Tick)
    }

    /// The name and the keys in the box.
    fn tip(&self) -> Option<(&str, &str)> {
        let told = self.workspace.tip.told.as_ref()?;
        Some((told.name.as_str(), told.keys.as_str()))
    }

    /// The parts of the window that do not show their names.
    fn unnamed(&mut self) -> Vec<Part> {
        let window = self.window.expect("a window");
        self.workspace.learn_keys(&self.platform);
        let told = described(&mut self.workspace, &window);
        let parts = told.nodes().iter().map(|node| node.part.clone());
        parts.filter(|part| part.is_unnamed).collect()
    }

    /// Where the pointer is over the part `name`.
    fn on(&mut self, name: &str) -> (f32, f32) {
        let parts = self.unnamed();
        let part = parts.iter().find(|part| part.name == name);
        middle(&part.unwrap_or_else(|| panic!("no {name}")).rect)
    }

    /// What lies over the window, and where the box in it is.
    fn over(&mut self) -> (String, Option<Rect>) {
        let window = self.window.expect("a window");
        let overlay = self.workspace.frame(&window).overlay;
        let text = overlay.glyphs.iter().map(|glyph| glyph.character);
        let panel = window.palette().panel;
        let mut grounds = overlay.quads.iter().filter(|quad| quad.color == panel);
        (text.collect(), grounds.next().map(|quad| quad.rect))
    }
}

#[test]
fn the_name_shows_once_the_pointer_has_rested() {
    let (_place, mut driven) = driven("tip-rests");
    let files = driven.on("Files");
    // The keys are learned with the first look.
    driven.workspace.tip.forget_keys();
    driven.platform.wake = None;
    driven.point_at(files);
    // The window asks to be woken when it is time, and only for the first move.
    assert!(driven.platform.wake.take().is_some_and(|wait| wait <= REST));
    driven.point_at((files.0 + 1.0, files.1));
    assert_eq!(driven.platform.wake, None);
    let little = Duration::from_millis(100);
    assert!(!driven.after(REST.saturating_sub(little)));
    assert_eq!(driven.tip(), None);
    assert!(driven.after(2 * little));
    assert_eq!(driven.tip(), Some(("Files", "Alt+1")));
    assert_eq!(driven.over().0, "FilesAlt+1");
    // It stays while the pointer is on the button, and nobody waits for anything.
    driven.platform.wake = None;
    assert!(!driven.point_at((files.0, files.1 + 1.0)));
    driven.after(REST);
    assert!(driven.tip().is_some());
    assert!(driven.platform.wake.is_none_or(|wait| wait > REST));
    // From there the next one says its name at once, and one without keys only that.
    let search = driven.on("Search in Folder");
    assert!(driven.point_at(search));
    assert_eq!(driven.tip(), Some(("Search in Folder", "")));
    // Beside the buttons there is nothing to say, and nobody looks a second time.
    assert!(driven.point_at((400.0, 300.0)));
    assert_eq!(driven.tip(), None);
    assert!(!driven.after(2 * REST));
    assert!(driven.workspace.tip.moved.is_none());
    // After a while the next one waits again.
    driven.point_at(files);
    assert_eq!(driven.tip(), None);
    // So does a part that shows nothing else under the pointer.
    let encoding = driven.on("File Encoding");
    driven.point_at((encoding.0 - 300.0, encoding.1));
    driven.after(2 * REST);
    driven.platform.wake = None;
    assert!(!driven.point_at(encoding));
    assert_eq!(driven.tip(), None);
    assert!(driven.platform.wake.is_some_and(|wait| wait <= REST));
}

/// A screen reader hears the keys as well, without a pointer.
#[test]
fn whoever_describes_the_window_learns_the_keys() {
    let (_place, mut driven) = driven("tip-keys");
    driven.send(&Event::Tick);
    assert_eq!(driven.workspace.keys_of(Command::ToggleFileTree), "");
    let told = Viewport {
        describes: true,
        ..window()
    };
    driven.send_in(&Event::Tick, &told);
    assert_eq!(driven.workspace.keys_of(Command::ToggleFileTree), "Alt+1");
}

/// Whoever does something knows where they are; the box comes back with the next move.
#[test]
fn it_goes_with_whatever_else_happens() {
    let (_place, mut driven) = driven("tip-goes");
    let files = driven.on("Files");
    let press = |action| Event::Mouse {
        action,
        x: files.0,
        y: files.1,
        modifiers: Modifiers::default(),
    };
    let events = [
        Event::Key {
            key: Key::Down,
            modifiers: Modifiers::default(),
        },
        Event::Text("x".to_owned()),
        press(MouseAction::Press { clicks: 1 }),
        Event::Command(Command::SelectAll),
        Event::Focus(false),
        Event::Pointer(None),
    ];
    for event in events {
        driven.point_at(files);
        driven.after(REST);
        assert!(driven.tip().is_some(), "{event:?}");
        assert!(driven.send(&event), "{event:?}");
        assert_eq!(driven.tip(), None, "{event:?}");
        driven.after(2 * REST);
        assert_eq!(driven.tip(), None, "{event:?}");
    }
}

/// The signs of a search, such as "Cc", have a name and a shortcut each.
#[test]
fn the_signs_of_a_search_are_named_with_their_keys() {
    let (_place, mut driven) = driven("tip-search");
    for command in [Command::Replace, Command::ReplaceInFolder] {
        driven.run(command);
        let parts = driven.unnamed();
        for (name, keys) in [("Match Case", "Alt+C"), ("Preserve Case", "")] {
            let part = parts.iter().find(|part| part.name == name);
            assert_eq!(part.expect("a toggle").keys, keys, "{name}");
        }
    }
}

/// A list over the window says more than a name.
#[test]
fn nothing_is_said_behind_a_list() {
    let (_place, mut driven) = driven("tip-list");
    let files = driven.on("Files");
    driven.run(Command::CommandPalette);
    driven.point_at(files);
    driven.after(REST);
    assert_eq!(driven.tip(), None);
    driven.key(Key::Escape);
    let cross = driven.on("Close");
    driven.point_at(cross);
    driven.after(REST);
    assert_eq!(driven.tip().map(|(name, _)| name), Some("Close"));
}

/// The box lies in the window and not on what it names, at every edge and in both languages.
#[test]
fn it_lies_beside_what_it_names() {
    let (_place, mut driven) = driven("tip-places");
    driven.run(Command::Find);
    for (width, height) in [(1400, 900), (640, 420)] {
        let window = Viewport {
            width,
            height,
            ..window()
        };
        driven.window = Some(window);
        let parts = driven.unnamed();
        assert!(parts.len() > 12, "{}", parts.len());
        for part in parts {
            // Somewhere between two buttons first, so that each has a box of its own.
            driven.point_at((400.0, 200.0));
            driven.after(REST);
            driven.point_at(middle(&part.rect));
            driven.after(REST);
            let (text, area) = driven.over();
            assert_eq!(text, part.name.replace(' ', "") + &part.keys, "{part:?}");
            let own = area.expect("a box");
            let (right, bottom) = (own.x + own.width, own.y + own.height);
            let is_inside = own.x >= 0.0 && own.y >= 0.0;
            let area = window.area();
            assert!(is_inside && right <= area.width, "{part:?}: {own:?}");
            assert!(bottom <= area.height + 24.0, "{part:?}: {own:?}");
            let button = part.rect;
            let is_beside = right <= button.x
                || own.x >= button.x + button.width
                || bottom <= button.y
                || own.y >= button.y + button.height;
            assert!(is_beside, "{part:?}: {own:?}");
            // Below a button at the side stands the next one.
            assert!(button.x > 40.0 || own.x >= button.x + button.width);
        }
    }
}

/// A button that does nothing at the moment says why instead of its keys.
#[test]
fn a_faded_button_says_why() {
    let place = folder(
        "tip-why",
        &[("a.lua", "print(1)\n"), ("b.py", "print(1)\n")],
    );
    let mut driven = Driven::new(&place);
    driven.window = Some(window());
    let why = "No debugger is available for this language";
    for (name, about, expected) in [("a.lua", why, why), ("b.py", "", "Shift+F9")] {
        driven.point_at((400.0, 300.0));
        driven.after(REST);
        driven.open(&place, name);
        driven.send(&Event::Tick);
        let debug = driven.on("Debug");
        driven.point_at(debug);
        driven.after(REST);
        assert_eq!(driven.tip(), Some(("Debug", expected)), "{name}");
        // A screen reader hears it as well.
        let parts = driven.unnamed();
        let part = parts.iter().find(|part| part.name == "Debug");
        assert_eq!(part.expect("the button").about, about, "{name}");
    }
}

/// A long name of a part at the left edge has its beginning in the window, too.
#[test]
fn a_long_name_begins_in_the_window() {
    let (_place, mut driven) = driven("tip-left");
    let chrome = window().chrome;
    driven.workspace.tip.told = Some(Told {
        part: Rect {
            x: 2.0 - chrome.rail,
            y: -30.0,
            width: 20.0,
            height: 20.0,
        },
        name: "A name that is longer than the button".to_owned(),
        keys: String::new(),
    });
    let area = driven.over().1.expect("a box");
    assert!(area.x >= 0.0 && area.x < 8.0, "{area:?}");
}

/// Another language has other names, and for some keys as well.
#[test]
fn a_change_of_the_language_changes_it() {
    let (_place, mut driven) = driven("tip-language");
    let files = driven.on("Files");
    driven.point_at(files);
    driven.after(REST);
    assert_eq!(driven.workspace.keys_of(Command::ToggleFileTree), "Alt+1");
    driven.workspace.take_settings(&driven.platform);
    assert_eq!(driven.workspace.keys_of(Command::ToggleFileTree), "");
}
