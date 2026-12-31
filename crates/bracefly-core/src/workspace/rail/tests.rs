//! The rail: its buttons, what they do, and when they are marked.

use crate::frame::{Chrome, Viewport};
use crate::icons::Icon;
use crate::testing::quads_of;
use crate::ui::{App, Event, Modifiers, MouseAction};
use crate::workspace::driven::{Driven, PRESS, three_files, whole_window};
use crate::workspace::lower::Lower;
use crate::workspace::{Keys, Workspace};

const WINDOW: Chrome = Chrome {
    title: 0.0,
    rail: 40.0,
    gap: 8.0,
    radius: 10.0,
    corner: 6.0,
    inset: 6.0,
    air: 10.0,
    head: 34.0,
    icon: 16.0,
};

fn window() -> Viewport {
    Viewport {
        chrome: WINDOW,
        ..whole_window()
    }
}

/// The buttons from the top, each with its middle and whether it is marked.
fn buttons(driven: &mut Driven) -> Vec<(Icon, (f32, f32), bool)> {
    let frame = driven.workspace.frame(&window());
    let palette = window().palette();
    // One of them is a layer of its own, because a number lies over it.
    let layers = frame.layers.iter().flat_map(|layer| &layer.icons);
    let icons = frame.icons.iter().chain(layers);
    let mut icons: Vec<_> = icons.filter(|mark| mark.x < 40.0).collect();
    icons.sort_by(|one, other| one.y.total_cmp(&other.y));
    let quads = quads_of(&frame);
    let buttons = icons.into_iter().map(|mark| {
        let middle = (mark.x + mark.size / 2.0, mark.y + mark.size / 2.0);
        let is_marked = quads.iter().any(|quad| {
            let rect = quad.rect;
            quad.color == palette.rail_on
                && (rect.x..rect.x + rect.width).contains(&middle.0)
                && (rect.y..rect.y + rect.height).contains(&middle.1)
        });
        assert_eq!(mark.color == palette.rail_mark, is_marked);
        (mark.icon, middle, is_marked)
    });
    buttons.collect()
}

/// Whether those of the files, the search, the changes, the program that runs, the
/// terminals and the settings are marked.
fn marked(driven: &mut Driven) -> [bool; 6] {
    let all = buttons(driven);
    let icons = [0, 1, 2, 3, 4, 5].map(|index| all[index].0);
    let expected = [
        Icon::Files,
        Icon::Find,
        Icon::Branch,
        Icon::Bug,
        Icon::Terminal,
        Icon::Settings,
    ];
    assert_eq!((icons, all.len()), (expected, 6));
    [0, 1, 2, 3, 4, 5].map(|index| all[index].2)
}

fn press(driven: &mut Driven, index: usize) -> bool {
    let (_, (x, y), _) = buttons(driven)[index];
    let event = |action| Event::Mouse {
        action,
        x,
        y,
        modifiers: Modifiers::default(),
    };
    let changed = driven.send_in(&event(PRESS), &window());
    driven.send_in(&event(MouseAction::Release), &window());
    changed
}

#[test]
fn a_button_shows_and_hides_its_part() {
    let place = three_files("rail-parts");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    assert_eq!(
        marked(&mut driven),
        [true, false, false, false, false, false]
    );
    // The files go and come without the keys leaving the text.
    assert!(press(&mut driven, 0));
    assert_eq!(marked(&mut driven), [false; 6]);
    assert!(press(&mut driven, 0));
    assert_eq!(
        marked(&mut driven),
        [true, false, false, false, false, false]
    );
    assert_eq!(driven.workspace.keys, Keys::Text);
    // With the keys in the tree they go to the text with it.
    driven.choose_in_tree("readme.md");
    press(&mut driven, 0);
    assert_eq!(driven.workspace.keys, Keys::Text);
    // The search opens with the keys in its field.
    assert!(press(&mut driven, 1));
    assert_eq!(
        marked(&mut driven),
        [false, true, false, false, false, false]
    );
    assert!(driven.workspace.is_in(Lower::Search));
    // A terminal takes its place, with the keys, and gives it back.
    assert!(press(&mut driven, 4));
    assert_eq!(
        marked(&mut driven),
        [false, false, false, false, true, false]
    );
    assert!(driven.workspace.is_in(Lower::Terminals));
    assert!(press(&mut driven, 1));
    assert_eq!(
        marked(&mut driven),
        [false, true, false, false, false, false]
    );
    assert!(press(&mut driven, 1));
    assert_eq!(marked(&mut driven), [false; 6]);
    // The terminal goes on meanwhile. Hidden from the text it leaves the keys
    // there.
    assert!(press(&mut driven, 4));
    driven.workspace.keys = Keys::Text;
    assert_eq!(
        marked(&mut driven),
        [false, false, false, false, true, false]
    );
    assert!(press(&mut driven, 4));
    assert_eq!(marked(&mut driven), [false; 6]);
    assert_eq!(driven.workspace.keys, Keys::Text);
    assert_eq!(driven.platform.programs.len(), 1);
    // What runs takes the same place, also before anything did.
    assert!(press(&mut driven, 3));
    assert_eq!(
        marked(&mut driven),
        [false, false, false, true, false, false]
    );
    assert!(driven.workspace.is_in(Lower::Run));
    assert!(press(&mut driven, 3));
    assert_eq!(marked(&mut driven), [false; 6]);
    // The settings are a tab, which the second press closes.
    assert!(press(&mut driven, 5));
    assert_eq!(
        marked(&mut driven),
        [false, false, false, false, false, true]
    );
    assert_eq!(driven.workspace.tab_count(), 2);
    press(&mut driven, 5);
    assert_eq!(marked(&mut driven), [false; 6]);
    assert_eq!(driven.row(), ["[main.rs]"]);
}

#[test]
fn without_a_folder_the_first_button_opens_one() {
    let place = three_files("rail-open");
    let mut driven = Driven::of(Workspace::new());
    assert_eq!(marked(&mut driven), [false; 6]);
    driven.platform.open = Some(place.0.clone());
    press(&mut driven, 0);
    assert_eq!(
        marked(&mut driven),
        [true, false, false, false, false, false]
    );
    assert!(driven.workspace.tree.is_some());
}

/// Whoever closes the view of the changes, which had the keys, has the text get them.
#[test]
fn the_tree_that_takes_the_place_of_the_changes_leaves_the_keys_to_the_text() {
    let place = three_files("rail-changes");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    let before = driven.whole_text();
    press(&mut driven, 2);
    assert_eq!(driven.workspace.keys, Keys::Changes);
    press(&mut driven, 0);
    assert_eq!(driven.workspace.keys, Keys::Text);
    driven.typed("x");
    assert_eq!(driven.whole_text(), format!("x{before}"));
}

/// A folder that opens shows its tree, also where the view of the changes was open before.
#[test]
fn a_folder_that_opens_takes_the_place_of_the_changes() {
    let place = three_files("rail-behind");
    let mut driven = Driven::of(Workspace::new());
    press(&mut driven, 2);
    assert!(!driven.workspace.shows_files());
    driven.platform.open = Some(place.0.clone());
    driven.run(crate::ui::Command::Open);
    assert!(driven.workspace.shows_files());
    assert_eq!(driven.workspace.keys, Keys::Tree);
    assert_eq!(
        marked(&mut driven),
        [true, false, false, false, false, false]
    );
}

#[test]
fn a_press_beside_the_buttons_does_nothing() {
    let place = three_files("rail-beside");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    // The first event looks for what can be started, which shows beside the
    // tabs.
    driven.send_in(&Event::Tick, &window());
    let before = driven.workspace.frame(&window());
    for y in [2.0, 400.0, 600.0] {
        for action in [PRESS, MouseAction::Release] {
            let event = Event::Mouse {
                action,
                x: 20.0,
                y,
                modifiers: Modifiers::default(),
            };
            assert!(!driven.send_in(&event, &window()), "{y}");
        }
    }
    assert_eq!(driven.workspace.frame(&window()), before);
    // In a low window the last button stays below the others.
    let low = Viewport {
        height: 120,
        ..window()
    };
    let frame = driven.workspace.frame(&low);
    let mut places = frame.icons.iter().filter(|mark| mark.x < 40.0);
    let mut last = 0.0;
    assert!(places.all(|mark| mark.y >= std::mem::replace(&mut last, mark.y + mark.size)));
}
