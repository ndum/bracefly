//! Tests of the edges that the mouse moves.

use std::cell::RefCell;
use std::rc::Rc;

use super::super::driven::{Driven, PRESS, folder, three_files, whole_window, window};
use super::super::editor::{Editor, start};
use super::super::{Keys, Workspace};
use super::{Edge, Sizes};
use crate::frame::Viewport;
use crate::testing::TestPlatform;
use crate::ui::{App, Command, Event, Key, MouseAction, PointerShape};
use crate::workspace::lower::Lower;

const TWICE: MouseAction = MouseAction::Press { clicks: 2 };

fn tree(driven: &Driven) -> f32 {
    driven.workspace.tree_width(&window())
}

fn panel(driven: &Driven) -> f32 {
    driven.workspace.lower_height(&window())
}

fn shape(driven: &Driven, x: f32, y: f32) -> PointerShape {
    driven.workspace.pointer_shape(x, y, &whole_window())
}

#[test]
fn the_edge_of_the_tree_goes_with_the_pointer_that_took_it() {
    let place = three_files("edge-tree");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    assert_eq!(tree(&driven), 256.0);
    // Three pixels to each side of it, from the tabs to the bottom.
    for y in [0.0, 400.0, 799.0] {
        for (x, takes) in [(252.0, false), (253.0, true), (258.0, true), (259.0, false)] {
            let expected = takes.then_some(Edge::Tree);
            assert_eq!(driven.workspace.edge_at(x, y, &window()), expected, "{x}");
            let columns = shape(&driven, x, y) == PointerShape::Columns;
            assert_eq!(columns, takes, "{x} {y}");
        }
    }
    // It keeps its distance from the pointer, wherever that goes.
    let before = driven.selected();
    assert!(!driven.mouse(PRESS, 258.0, 10.0));
    assert!(!driven.mouse(MouseAction::Drag, 258.0, 40.0));
    assert!(driven.mouse(MouseAction::Drag, 310.0, 600.0));
    assert_eq!(tree(&driven), 308.0);
    assert_eq!(shape(&driven, 310.0, 600.0), PointerShape::Columns);
    assert_eq!(shape(&driven, 600.0, 400.0), PointerShape::Columns);
    assert!(driven.mouse(MouseAction::Drag, 200.0, 600.0));
    assert_eq!(tree(&driven), 198.0);
    driven.mouse(MouseAction::Release, 200.0, 600.0);
    assert_eq!(shape(&driven, 600.0, 400.0), PointerShape::Text);
    // Let go, it stays, and the text begins there.
    assert!(!driven.mouse(MouseAction::Drag, 400.0, 600.0));
    assert_eq!(tree(&driven), 198.0);
    let (area, _) = driven.workspace.text_area(&window()).expect("the text");
    assert_eq!((area.x, area.width), (198.0, 802.0));
    // Neither the tab below the pointer nor the text nor the keys had
    // anything of it.
    assert_eq!(driven.selected(), before);
    assert_eq!(driven.workspace.keys, Keys::Text);
}

#[test]
fn the_tree_leaves_the_text_some_room_and_keeps_some_for_itself() {
    let place = three_files("edge-limits");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    // Ten cells at least, and twenty for the text.
    driven.mouse(PRESS, 256.0, 400.0);
    assert!(driven.mouse(MouseAction::Drag, -50.0, 400.0));
    assert_eq!(tree(&driven), 80.0);
    assert!(!driven.mouse(MouseAction::Drag, -60.0, 400.0));
    assert!(!driven.mouse(MouseAction::Drag, 79.0, 400.0));
    assert!(driven.mouse(MouseAction::Drag, 990.0, 400.0));
    assert_eq!(tree(&driven), 840.0);
    driven.mouse(MouseAction::Release, 990.0, 400.0);
    // What there was no room for was not chosen.
    let sizes = Sizes {
        tree: Some(840),
        ..Sizes::default()
    };
    assert_eq!(driven.workspace.sizes, sizes);
    // A smaller window has less room, and the larger one has it again.
    let narrow = |width: u32| Viewport { width, ..window() };
    for (width, expected) in [(400, 240.0), (240, 80.0), (120, 40.0), (0, 0.0)] {
        assert_eq!(driven.workspace.tree_width(&narrow(width)), expected);
    }
    assert_eq!(tree(&driven), 840.0);
    // Taken there without room to move, the edge leaves the choice as it is.
    let small = narrow(400);
    let event = |action, x| Event::Mouse {
        action,
        x,
        y: 400.0,
        modifiers: crate::ui::Modifiers::default(),
    };
    for event in [
        event(PRESS, 241.0),
        event(MouseAction::Drag, 241.0),
        event(MouseAction::Drag, 390.0),
        event(MouseAction::Release, 390.0),
    ] {
        driven
            .workspace
            .handle(&event, &small, &mut driven.platform);
        assert_eq!(driven.workspace.tree_width(&small), 240.0);
    }
    assert_eq!(driven.workspace.sizes, sizes);
}

#[test]
fn a_double_click_puts_an_edge_back() {
    let place = three_files("edge-back");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    driven.run(Command::FindInFolder);
    let height = panel(&driven);
    driven.drag((256.0, 300.0), (500.0, 300.0));
    driven.drag((700.0, 800.0 - height), (700.0, 100.0));
    assert_eq!((tree(&driven), panel(&driven)), (500.0, 700.0));
    // The first press takes it, the second one lets it go back and holds
    // nothing.
    driven.click(501.0, 300.0);
    assert_eq!(tree(&driven), 500.0);
    assert!(driven.mouse(TWICE, 501.0, 300.0));
    assert_eq!((tree(&driven), panel(&driven)), (256.0, 700.0));
    assert_eq!(driven.workspace.pointer.held, None);
    assert!(!driven.mouse(MouseAction::Drag, 600.0, 300.0));
    driven.mouse(MouseAction::Release, 600.0, 300.0);
    assert!(driven.mouse(TWICE, 700.0, 99.0));
    assert_eq!((tree(&driven), panel(&driven)), (256.0, height));
    assert_eq!(driven.workspace.sizes, Sizes::default());
    driven.mouse(MouseAction::Release, 700.0, 99.0);
    // There it changes nothing.
    driven.mouse(TWICE, 256.0, 300.0);
    assert_eq!(driven.workspace.sizes, Sizes::default());
    assert_eq!(driven.selected().1, "");
}

#[test]
fn the_edge_of_the_panel_moves_as_the_pointer_does() {
    let text = "one\n".repeat(60);
    let place = folder("edge-panel", &[("a.txt", &text)]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    // Closed, it has no edge.
    let top = 800.0 - 255.0;
    assert_eq!(driven.workspace.edge_at(700.0, top, &window()), None);
    driven.run(Command::FindInFolder);
    driven.search("one");
    assert_eq!(panel(&driven), 255.0);
    let rows = |driven: &Driven| {
        let list = driven.workspace.panel_list(&window()).expect("a list");
        list.extent.expect("more rows than show").shown
    };
    let before = rows(&driven);
    for (y, takes) in [(-4.0, false), (-3.0, true), (2.0, true), (3.0, false)] {
        let expected = takes.then_some(Edge::Lower);
        let at = |x| driven.workspace.edge_at(x, top + y, &window());
        assert_eq!((at(259.0), at(999.0)), (expected, expected), "{y}");
        assert_ne!(at(100.0), Some(Edge::Lower), "{y}");
        let is_rows = shape(&driven, 700.0, top + y) == PointerShape::Rows;
        assert_eq!(is_rows, takes, "{y}");
    }
    // Where both meet, the tree's goes.
    let corner = driven.workspace.edge_at(256.0, top, &window());
    assert_eq!(corner, Some(Edge::Tree));
    // It moves by pixels, and its list by whole rows.
    driven.mouse(PRESS, 700.0, top + 2.0);
    assert!(driven.workspace.is_in(Lower::Search));
    for (way, more) in [(7.0, 0.0), (15.0, 0.0), (16.0, 1.0), (100.0, 6.0)] {
        assert!(driven.mouse(MouseAction::Drag, 20.0, top + 2.0 - way));
        assert_eq!(panel(&driven), 255.0 + way);
        assert_eq!(rows(&driven), before + more, "{way}");
    }
    // Three rows at least, and three lines of the text.
    assert!(driven.mouse(MouseAction::Drag, 700.0, 5000.0));
    assert_eq!(rows(&driven), 3.0);
    let given = f64::from(255.0 - panel(&driven));
    assert_eq!(given, 16.0 * (before - 3.0));
    assert!(driven.mouse(MouseAction::Drag, 700.0, -5000.0));
    assert_eq!(panel(&driven), 800.0 - 28.0 - 48.0);
    let (area, _) = driven.workspace.text_area(&window()).expect("the text");
    assert_eq!((area.y, area.height), (28.0, 48.0));
    driven.mouse(MouseAction::Release, 700.0, 0.0);
    // The last rows show at its bottom, and the wheel goes no further.
    driven.send(&crate::testing::turn(500.0, 700.0, 700.0));
    let list = driven.workspace.panel_list(&window()).expect("a list");
    let extent = list.extent.expect("more rows than show");
    assert_eq!(extent.place, extent.last);
    // A smaller window keeps what was chosen for a larger one.
    let low = Viewport {
        height: 500,
        ..window()
    };
    assert_eq!(driven.workspace.lower_height(&low), 500.0 - 28.0 - 48.0);
    assert_eq!(panel(&driven), 724.0);
}

#[test]
fn a_box_or_a_list_over_an_edge_keeps_the_mouse() {
    let place = three_files("edge-covered");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    driven.run(Command::FindInFolder);
    for number in 10..20 {
        driven.run(Command::SelectAll);
        driven.search(&format!("q{number}"));
    }
    // In a low panel the list of the field opens upwards, over its edge.
    driven.drag((700.0, 800.0 - panel(&driven)), (700.0, 799.0));
    driven.alt_down();
    let area = driven.workspace.recall_area(&window()).expect("the list");
    let top = 800.0 - panel(&driven);
    assert!(area.y < top && top < area.y + area.height, "{area:?}");
    assert_eq!(driven.workspace.edge_at(area.x + 4.0, top, &window()), None);
    let beside = area.x + area.width + 4.0;
    let edge = driven.workspace.edge_at(beside, top, &window());
    assert_eq!(edge, Some(Edge::Lower));
    driven.key(Key::Escape);
    // Everything waits behind an open box, and a press beside it closes it.
    driven.run(Command::CommandPalette);
    assert_eq!(driven.workspace.edge_at(256.0, 700.0, &window()), None);
    assert_eq!(shape(&driven, 256.0, 700.0), PointerShape::Arrow);
    assert!(driven.mouse(PRESS, 256.0, 700.0));
    assert!(driven.workspace.chooser.is_none());
    driven.mouse(MouseAction::Release, 256.0, 700.0);
    // A name that is typed in the tree stays while its edge moves.
    driven.choose_in_tree("readme.md");
    driven.run(Command::Rename);
    driven.drag((256.0, 300.0), (400.0, 300.0));
    assert!(driven.workspace.field.is_some());
    assert_eq!(tree(&driven), 400.0);
    driven.key(Key::Escape);
    // A hidden tree has no edge and comes back as wide as it was.
    driven.run(Command::ToggleFileTree);
    for x in [0.0, 256.0, 400.0] {
        assert_eq!(driven.workspace.edge_at(x, 300.0, &window()), None);
    }
    driven.run(Command::ToggleFileTree);
    assert_eq!(tree(&driven), 400.0);
}

#[test]
fn a_size_looks_the_same_at_every_scale() {
    let place = three_files("edge-scale");
    let mut driven = Driven::new(&place);
    let at = |scale: f32| Viewport {
        width: 2000,
        height: 1600,
        scale,
        ..window()
    };
    let event = |action, x| Event::Mouse {
        action,
        x,
        y: 300.0,
        modifiers: crate::ui::Modifiers::default(),
    };
    for event in [
        event(PRESS, 256.0),
        event(MouseAction::Drag, 451.0),
        event(MouseAction::Release, 451.0),
    ] {
        driven
            .workspace
            .handle(&event, &at(1.5), &mut driven.platform);
    }
    assert_eq!(driven.workspace.sizes.tree, Some(301));
    for (scale, width) in [(1.0, 301.0), (1.5, 452.0), (2.0, 602.0)] {
        assert_eq!(driven.workspace.tree_width(&at(scale)), width);
        // The pointer takes the edge from as far away.
        let reach = (3.0 * scale).round();
        let edge = |x| driven.workspace.edge_at(x, 300.0, &at(scale));
        assert_eq!(edge(width - reach), Some(Edge::Tree));
        assert_eq!(edge(width - reach - 1.0), None);
        assert_eq!(edge(width + reach), None);
    }
}

#[test]
fn the_session_and_new_windows_keep_the_sizes() {
    let place = three_files("edge-session");
    let session = place.join("state").join("session.toml");
    let editor = Rc::new(RefCell::new(Editor::new(Some(session.clone()))));
    let mut driven = Driven::of(Workspace::with_editor(Rc::clone(&editor)));
    driven.workspace.open_folder(&place.join("src"));
    driven.run(Command::FindInFolder);
    driven.drag((256.0, 300.0), (300.0, 300.0));
    let top = 800.0 - panel(&driven);
    driven.drag((700.0, top), (700.0, 400.0));
    let sizes = Sizes {
        tree: Some(300),
        lower: Some(400),
        left: None,
    };
    assert_eq!(driven.workspace.sizes, sizes);
    // A new window begins with them, for a folder or without one, and then
    // has its own.
    let mut other = Driven::of(Workspace::with_editor(Rc::clone(&editor)));
    assert_eq!(other.workspace.sizes, sizes);
    other.workspace.open_folder(&place);
    other.mouse(TWICE, 300.0, 300.0);
    assert_eq!(other.workspace.sizes.tree, None);
    assert_eq!(driven.workspace.sizes, sizes);
    other.workspace.closed(&mut other.platform);
    // Closing the last window keeps it in the session.
    driven.workspace.closed(&mut driven.platform);
    let kept = Workspace::with_editor(editor);
    assert_eq!(kept.sizes, sizes);
    let text = std::fs::read_to_string(&session).expect("the session is written");
    assert!(
        text.contains("tree_width = 300\npanel_height = 400\n"),
        "{text}"
    );
    let mut windows = start(Some(session.clone()), None, &[], |_| None).windows;
    let (restored, _) = windows.pop().expect("a window");
    assert_eq!(restored.tree_width(&window()), 300.0);
    assert_eq!(restored.sizes, sizes);
    // Without a choice nothing is written, as before there were sizes.
    let mut plain = Driven::of(restored);
    plain.mouse(TWICE, 300.0, 300.0);
    plain.workspace.sizes.lower = None;
    let mut platform = TestPlatform::default();
    plain.workspace.closed(&mut platform);
    let text = std::fs::read_to_string(&session).expect("the session is written");
    assert!(!text.contains("tree_width") && !text.contains("panel_height"));
    // What is no size counts as none.
    let folder = place.join("src").display().to_string();
    for (written, tree) in [
        ("-5", None),
        ("99999999999", None),
        ("\"wide\"", None),
        ("0", Some(0)),
    ] {
        let text =
            format!("version = 1\n\n[[window]]\nfolder = '{folder}'\ntree_width = {written}\n");
        std::fs::write(&session, text).expect("a session");
        let mut windows = start(Some(session.clone()), None, &[], |_| None).windows;
        let (restored, _) = windows.pop().expect("a window");
        assert_eq!(restored.sizes.tree, tree, "{written}");
        let width = if tree.is_some() { 80.0 } else { 256.0 };
        assert_eq!(restored.tree_width(&window()), width, "{written}");
    }
}
