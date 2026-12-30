//! Tests of the scroll bars.

use std::time::Instant;

use super::super::driven::{Driven, PRESS, folder, whole_window, window};
use super::super::{Keys, Workspace};
use super::{Bar, Bars, LINGER, Part};
use crate::frame::{Rect, Viewport};
use crate::testing::{Place, turn};
use crate::ui::{App, Command, Event, Key, Modifiers, MouseAction, Wheel, WheelUnit};
use crate::workspace::lower::Lower;
use crate::workspace::sides::Side;

/// A window with the folder of 80 files, of which `a.txt` with a hundred
/// lines, the first of them 300 cells wide and not wrapped, is open; the tree
/// is 256 pixels wide, and the text begins at 28.
fn long_text(test: &str) -> (Place, Driven) {
    let names: Vec<String> = (10..89).map(|number| format!("f{number}.txt")).collect();
    let text = format!("{}\n{}", "0123456789".repeat(30), "line\n".repeat(99));
    let mut files: Vec<_> = names.iter().map(|name| (name.as_str(), "one\n")).collect();
    files.push(("a.txt", &text));
    let place = folder(&format!("bars-{test}"), &files);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    assert!(driven.run(Command::ToggleWrapping));
    (place, driven)
}

/// The thumbs that show, each with whether it is held or under the pointer.
fn thumbs(driven: &mut Driven) -> Vec<(Rect, bool)> {
    let palette = window().palette();
    let frame = driven.workspace.frame(&whole_window());
    let quads = frame.overlay.quads.iter();
    quads
        .filter(|quad| [palette.thumb, palette.thumb_held].contains(&quad.color))
        .map(|quad| (quad.rect, quad.color == palette.thumb_held))
        .collect()
}

/// Moves the pointer to `x`, `y`; returns whether the window changed.
fn point(driven: &mut Driven, x: f32, y: f32) -> bool {
    driven.send(&Event::Pointer(Some((x, y))))
}

fn leave(driven: &mut Driven) -> bool {
    driven.send(&Event::Pointer(None))
}

/// How far the text is scrolled down and to the right.
fn place(driven: &Driven) -> (f64, f64) {
    let view = driven.workspace.active_view().expect("a tab");
    view.scrolled().places()
}

/// The first row of the tree that shows.
fn first(driven: &Driven) -> usize {
    driven.workspace.tree.as_ref().expect("a tree").first
}

/// The thumbs of the text at its start: 48.25 of 101 lines show, of which
/// the last one can be at the top, and 87 of 300 cells beside a margin and
/// five cells of numbers.
const DOWN: Rect = Rect {
    x: 991.0,
    y: 31.0,
    width: 6.0,
    height: 249.0,
};
const ACROSS: Rect = Rect {
    x: 307.0,
    y: 791.0,
    width: 194.0,
    height: 6.0,
};

#[test]
fn the_bars_show_under_the_pointer_and_for_a_while_after() {
    let (_place, mut driven) = long_text("show");
    assert!(thumbs(&mut driven).is_empty());
    // Over the text both of its bars show, and moves over it change nothing.
    assert!(point(&mut driven, 600.0, 400.0));
    assert_eq!(thumbs(&mut driven), [(DOWN, false), (ACROSS, false)]);
    assert!(!point(&mut driven, 610.0, 410.0));
    // On a bar it looks as if one could take it.
    assert!(point(&mut driven, 988.0, 500.0));
    assert_eq!(thumbs(&mut driven), [(DOWN, true), (ACROSS, false)]);
    assert!(point(&mut driven, 600.0, 788.0));
    assert_eq!(thumbs(&mut driven), [(DOWN, false), (ACROSS, true)]);
    assert!(point(&mut driven, 987.0, 787.0));
    assert_eq!(thumbs(&mut driven), [(DOWN, false), (ACROSS, false)]);
    // Over the tree its bar shows, and those of the text for a while.
    // Nothing else waits: the session is written.
    let editor = std::rc::Rc::clone(&driven.workspace.editor);
    editor.borrow_mut().write_session_now(&driven.platform);
    driven.platform.wake = None;
    assert!(point(&mut driven, 100.0, 400.0));
    // 50 of 81 rows, one of them the folder.
    let tree = Rect {
        x: 247.0,
        y: 3.0,
        width: 6.0,
        height: 490.0,
    };
    assert_eq!(
        thumbs(&mut driven),
        [(DOWN, false), (ACROSS, false), (tree, false)]
    );
    // And nobody looks what the pointer rests on.
    driven.workspace.tip.hide(Instant::now());
    driven.platform.wake = None;
    assert!(!driven.send(&Event::Tick));
    let wait = driven.platform.wake.expect("a wait for the end");
    assert!(wait <= LINGER && wait > LINGER * 9 / 10);
    // A tick before the time changes nothing and waits for the rest.
    driven.platform.wake = None;
    assert!(!driven.send(&Event::Tick));
    assert!(driven.platform.wake.is_some());
    driven.workspace.bars.run_out();
    driven.platform.wake = None;
    assert!(driven.send(&Event::Tick));
    assert_eq!(thumbs(&mut driven), [(tree, false)]);
    assert_eq!(driven.platform.wake, None);
    // The edge of the tree lies over a part of its bar.
    assert!(point(&mut driven, 252.0, 400.0));
    assert_eq!(thumbs(&mut driven), [(tree, true)]);
    assert!(point(&mut driven, 253.0, 400.0));
    assert_eq!(thumbs(&mut driven), [(tree, false)]);
    assert!(leave(&mut driven));
    driven.workspace.bars.run_out();
    assert!(driven.send(&Event::Tick));
    assert!(thumbs(&mut driven).is_empty());
    // Over the row of the tabs nothing has a bar.
    assert!(!point(&mut driven, 600.0, 27.0));
}

#[test]
fn every_bar_goes_in_its_own_time() {
    let mut bars = Bars::default();
    let start = Instant::now();
    let at = |tenths: u32| start + LINGER * tenths / 10;
    let shown = |bars: &Bars| {
        [Bar::Tree, Bar::Down(Side::Left), Bar::Across(Side::Left)].map(|bar| bars.shows(bar))
    };
    assert!(bars.enter(Some(Part::Text(Side::Left)), None, start));
    assert_eq!(bars.wait(start), None);
    assert!(bars.enter(Some(Part::Tree), None, at(2)));
    assert_eq!(bars.wait(at(2)), Some(LINGER));
    assert!(bars.enter(None, None, at(5)));
    // The first one to go says how long to wait.
    assert_eq!(bars.wait(at(5)), Some(LINGER * 7 / 10));
    assert!(!bars.expire(at(11)));
    assert_eq!(shown(&bars), [true; 3]);
    assert!(bars.expire(at(12)));
    assert_eq!(shown(&bars), [true, false, false]);
    assert_eq!(bars.wait(at(12)), Some(LINGER * 3 / 10));
    assert!(bars.expire(at(15)));
    assert_eq!(shown(&bars), [false; 3]);
    assert_eq!(bars.wait(at(15)), None);
}

#[test]
fn a_bar_looks_the_same_at_every_scale() {
    let files = folder("bars-scale", &[("a.txt", &"line\n".repeat(20_000))]);
    let mut driven = Driven::new(&files);
    driven.open(&files, "a.txt");
    for (scale, gap) in [(1.0, 3.0), (1.5, 5.0), (2.0, 6.0)] {
        let window = Viewport { scale, ..window() };
        let track = driven
            .workspace
            .track(Bar::Down(Side::Left), &window)
            .expect("a bar");
        assert_eq!(track.strip.x, 1000.0 - 12.0 * scale);
        let thumb = track.thumb_rect();
        assert_eq!((thumb.width, thumb.height), (6.0 * scale, 24.0 * scale));
        assert_eq!(thumb.x + thumb.width, 1000.0 - gap);
        assert_eq!(thumb.y, 28.0 + gap);
    }
}

#[test]
fn the_lower_bar_has_the_whole_width_where_there_is_no_other() {
    let files = folder("bars-lower", &[("a.txt", &"0123456789".repeat(30))]);
    let mut driven = Driven::new(&files);
    driven.open(&files, "a.txt");
    // A wrapped text has no bar there.
    point(&mut driven, 995.0, 795.0);
    assert!(thumbs(&mut driven).is_empty());
    driven.run(Command::ToggleWrapping);
    let [(thumb, true)] = thumbs(&mut driven)[..] else {
        panic!("one thumb below the pointer");
    };
    assert_eq!((thumb.x, thumb.y), (299.0, 791.0));
    driven.mouse(PRESS, 995.0, 795.0);
    let (thumb, _) = thumbs(&mut driven)[0];
    assert_eq!(thumb.x + thumb.width, 997.0);
}

#[test]
fn what_is_scrolled_shows_its_bar_for_a_while() {
    let (place, mut driven) = long_text("scrolled");
    driven.open(&place, "f10.txt");
    driven.run(Command::PreviousTab);
    assert!(thumbs(&mut driven).is_empty());
    let shown = |driven: &mut Driven, event: &Event, bars: &[bool]| {
        driven.platform.wake = None;
        driven.send(event);
        assert!(driven.platform.wake.is_some_and(|wait| !wait.is_zero()));
        let thumbs = thumbs(driven);
        // Which of them lie at the bottom.
        let across: Vec<bool> = thumbs.iter().map(|(thumb, _)| thumb.y == 791.0).collect();
        assert_eq!(across, bars, "{event:?}");
        driven.workspace.bars.run_out();
        assert!(driven.send(&Event::Tick));
    };
    // The wheel, a key and a command, down and to the right.
    shown(&mut driven, &turn(3.0, 600.0, 400.0), &[false]);
    let wheel = Wheel {
        down: 0.0,
        right: 3.0,
        unit: WheelUnit::Notches(1.0),
    };
    let (x, y) = (600.0, 400.0);
    driven.send(&turn(-3.0, x, y));
    driven.workspace.bars.run_out();
    driven.send(&Event::Tick);
    shown(&mut driven, &Event::Scroll { wheel, x, y }, &[true]);
    let end = Event::Key {
        key: Key::End,
        modifiers: Modifiers::default(),
    };
    shown(&mut driven, &end, &[true]);
    let control_end = Event::Command(Command::ScrollToEnd);
    shown(&mut driven, &control_end, &[false]);
    // The tree, over which the wheel turns.
    shown(&mut driven, &turn(2.0, 50.0, 400.0), &[false]);
    // Another tab stands elsewhere, but nothing was scrolled.
    driven.run(Command::NextTab);
    assert!(thumbs(&mut driven).is_empty());
    driven.run(Command::PreviousTab);
    assert!(thumbs(&mut driven).is_empty());
}

#[test]
fn a_part_whose_whole_content_shows_has_no_bar() {
    let place = folder("bars-none", &[("a.txt", &"line\n".repeat(47))]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    point(&mut driven, 600.0, 400.0);
    assert!(thumbs(&mut driven).is_empty());
    // Where its bar would be, a press goes to the text.
    driven.mouse(PRESS, 995.0, 400.0);
    driven.mouse(MouseAction::Release, 995.0, 400.0);
    assert_eq!(driven.line(), 24);
    // The wheel brings the last line to the top, and then there is one.
    driven.send(&turn(1.0, 600.0, 400.0));
    assert_eq!(thumbs(&mut driven).len(), 1);
    driven.send(&turn(-1.0, 600.0, 400.0));
    assert!(thumbs(&mut driven).is_empty());
    // One more line does not fit.
    driven.typed("x");
    driven.key(Key::Enter);
    driven.key(Key::Enter);
    assert_eq!(thumbs(&mut driven).len(), 1);
    // Without a tab there is none.
    driven.run(Command::Undo);
    driven.workspace.remove(0, false);
    point(&mut driven, 601.0, 400.0);
    assert!(thumbs(&mut driven).is_empty());
}

#[test]
fn a_thumb_follows_the_pointer_that_holds_it() {
    let (_place, mut driven) = long_text("drag");
    driven.workspace.keys = Keys::Tree;
    // The way of the thumb is 766 pixels less its length, for 100 lines.
    let line = 100.0 / (766.0 - 249.0);
    assert!(driven.mouse(PRESS, 994.0, 100.0));
    assert_eq!(place(&driven), (0.0, 0.0));
    assert!(driven.mouse(MouseAction::Drag, 994.0, 151.0));
    let (down, _) = place(&driven);
    assert!((down - 51.0 * line).abs() < 1e-4, "{down}");
    let (thumb, held) = thumbs(&mut driven)[0];
    assert_eq!((thumb.y, thumb.height, held), (82.0, 249.0, true));
    // However far the pointer is from the bar, and beyond the window.
    assert!(driven.mouse(MouseAction::Drag, -500.0, 5000.0));
    assert_eq!(place(&driven).0, 100.0);
    assert_eq!(thumbs(&mut driven)[0].0.y, 797.0 - 249.0);
    assert!(driven.mouse(MouseAction::Drag, 300.0, 101.0));
    assert!((place(&driven).0 - line).abs() < 1e-4);
    assert!(driven.mouse(MouseAction::Drag, 300.0, -40.0));
    assert_eq!(place(&driven).0, 0.0);
    assert!(!driven.mouse(MouseAction::Drag, 300.0, -41.0));
    // The end of the press leaves the pointer over the text.
    driven.mouse(MouseAction::Release, 400.0, 300.0);
    assert_eq!(thumbs(&mut driven)[0], (DOWN, false));
    assert!(!point(&mut driven, 401.0, 300.0));
    assert!(!driven.mouse(MouseAction::Drag, 400.0, 500.0));
    assert_eq!(place(&driven).0, 0.0);
    // Taken on its way, it stays below the pointer.
    driven.drag((994.0, 100.0), (994.0, 200.0));
    let there = place(&driven);
    driven.mouse(PRESS, 994.0, 140.0);
    assert_eq!(place(&driven), there);
    driven.mouse(MouseAction::Drag, 994.0, 40.0);
    assert_eq!(place(&driven).0, 0.0);
    driven.mouse(MouseAction::Release, 994.0, 40.0);
    // Neither the keys nor the cursor went anywhere.
    assert_eq!(driven.workspace.keys, Keys::Tree);
    assert_eq!(driven.selected(), ("a.txt".to_owned(), String::new()));
    assert_eq!(driven.line(), 1);
}

#[test]
fn a_press_beside_the_thumb_brings_its_middle_there() {
    let (_place, mut driven) = long_text("beside");
    let line = 100.0 / (766.0 - 249.0);
    assert!(driven.mouse(PRESS, 990.0, 500.0));
    let (down, _) = place(&driven);
    assert!((down - (500.0 - 31.0 - 124.5) * line).abs() < 1e-4);
    let (thumb, _) = thumbs(&mut driven)[0];
    assert!((thumb.y + 124.5 - 500.0).abs() <= 1.0, "{thumb:?}");
    // And the pointer holds it there.
    assert!(driven.mouse(MouseAction::Drag, 990.0, 490.0));
    assert!((place(&driven).0 - (down - 10.0 * line)).abs() < 1e-4);
    driven.mouse(MouseAction::Release, 990.0, 490.0);
    // Near an end the thumb stops there.
    assert!(driven.mouse(PRESS, 990.0, 780.0));
    assert_eq!(place(&driven).0, 100.0);
    driven.mouse(MouseAction::Release, 990.0, 780.0);
    assert!(driven.mouse(PRESS, 990.0, 29.0));
    assert_eq!(place(&driven).0, 0.0);
    driven.mouse(MouseAction::Release, 990.0, 29.0);
    // The lower bar: 300 cells and four more, less the 87 that show.
    let cell = (300.0 + 4.0 - 87.0) / (678.0 - 194.0);
    assert!(driven.mouse(PRESS, 400.0, 795.0));
    assert!(driven.mouse(MouseAction::Drag, 500.0, 300.0));
    let (down, across) = place(&driven);
    assert_eq!(down, 0.0);
    assert!((across - 100.0 * cell).abs() < 1e-4, "{across}");
    let thumb = thumbs(&mut driven)[1];
    let moved = Rect { x: 407.0, ..ACROSS };
    assert_eq!(thumb, (moved, true));
    assert!(driven.mouse(MouseAction::Drag, 5000.0, 300.0));
    assert_eq!(place(&driven), (0.0, 217.0));
    let (thumb, _) = thumbs(&mut driven)[1];
    assert_eq!(thumb.x + thumb.width, 1000.0 - 12.0 - 3.0);
}

#[test]
fn the_lists_go_by_whole_rows_and_their_thumbs_by_pixels() {
    let (_place, mut driven) = long_text("lists");
    // The tree: 31 rows are out of sight on a way of 304 pixels.
    let row = 304.0 / 31.0;
    assert!(driven.mouse(PRESS, 250.0, 10.0));
    for (way, expected) in [(4.0, 0), (6.0, 1), (row * 7.4, 7), (row * 7.6, 8)] {
        assert!(driven.mouse(MouseAction::Drag, 250.0, 10.0 + way));
        assert_eq!(first(&driven), expected, "{way}");
        let (thumb, held) = *thumbs(&mut driven).last().expect("the thumb of the tree");
        assert_eq!((thumb.y, held), ((3.0 + way).round(), true));
    }
    // It lands on the row when it is let go, and the tree keeps its choice.
    driven.mouse(MouseAction::Release, 250.0, 100.0);
    let (thumb, _) = *thumbs(&mut driven).last().expect("the thumb of the tree");
    assert_eq!(thumb.y, (3.0 + 8.0 * row).round());
    assert_eq!(driven.workspace.tree.as_ref().expect("a tree").chosen, 0);
    assert_eq!(driven.workspace.keys, Keys::Text);
    // The results: two rows for each of 79 files.
    driven.run(Command::FindInFolder);
    driven.search("one");
    let top = 800.0 - driven.workspace.lower_height(&window());
    let results = |driven: &Driven| driven.workspace.panel_first();
    assert!(driven.mouse(PRESS, 995.0, 792.0));
    let shown = driven
        .workspace
        .panel_list(&window())
        .and_then(|list| list.extent)
        .expect("a bar")
        .shown;
    assert_eq!(
        f64::from(u32::try_from(results(&driven)).unwrap()),
        158.0 - shown
    );
    assert!(driven.mouse(MouseAction::Drag, 995.0, 0.0));
    assert_eq!(results(&driven), 0);
    driven.mouse(MouseAction::Release, 995.0, 0.0);
    assert!(driven.workspace.is_in(Lower::Search));
    // Beside the fields of the panel lies nothing of the bar.
    assert_eq!(driven.workspace.bar_at(995.0, top + 5.0, &window()), None);
    // The box: twelve of the 80 files show.
    driven.run(Command::QuickOpen);
    driven.typed("txt");
    let chosen = driven.workspace.chooser_first();
    assert_eq!(chosen, Some(0));
    let right = 500.0 + 288.0;
    assert!(driven.mouse(PRESS, right - 5.0, 215.0));
    assert_eq!(driven.workspace.chooser_first(), Some(68));
    driven.mouse(MouseAction::Release, right - 5.0, 215.0);
    // A second press soon after goes to the bar as well.
    let again = MouseAction::Press { clicks: 2 };
    assert!(driven.mouse(again, right - 5.0, 45.0));
    assert_eq!(driven.workspace.chooser_first(), Some(0));
    driven.mouse(MouseAction::Release, right - 5.0, 45.0);
    assert!(driven.workspace.chooser.is_some());
}

#[test]
fn the_list_of_a_field_has_a_bar_above_what_it_covers() {
    let (_place, mut driven) = long_text("recall");
    driven.run(Command::FindInFolder);
    for number in 10..30 {
        driven.run(Command::SelectAll);
        driven.search(&format!("q{number}"));
    }
    driven.run(Command::SelectAll);
    driven.search("one");
    driven.alt_down();
    let area = driven.workspace.recall_area(&window()).expect("the list");
    let x = area.x + area.width - 4.0;
    assert!(point(&mut driven, x, area.y + 20.0));
    assert_eq!(
        driven.workspace.part_at(x, area.y + 20.0, &window()),
        Some(super::Part::Recall)
    );
    let extent = driven
        .workspace
        .recall_list(&window())
        .and_then(|list| list.extent)
        .expect("a bar");
    assert_eq!(extent.shown + extent.last, 21.0);
    assert!(driven.mouse(PRESS, x, area.y + area.height - 6.0));
    assert_eq!(
        driven.workspace.recall_first().map(|first| first as f64),
        Some(extent.last)
    );
    // The press closed nothing.
    driven.mouse(MouseAction::Release, x, area.y + 20.0);
    assert!(driven.workspace.recall.is_some());
    // Its thumb is the last that is drawn, above the list.
    let (thumb, held) = *thumbs(&mut driven).last().expect("a thumb");
    assert!(held && thumb.x + thumb.width == area.x + area.width - 3.0);
    let frame = driven.workspace.frame(&whole_window());
    assert_eq!(
        frame.overlay.quads.last().map(|quad| quad.rect),
        Some(thumb)
    );
}

#[test]
fn what_the_button_holds_says_which_bars_show() {
    let (_place, mut driven) = long_text("holds");
    let settled = |driven: &mut Driven| {
        driven.workspace.bars.run_out();
        driven.send(&Event::Tick);
        thumbs(driven)
    };
    // An edge that moves has none of what lay below the pointer.
    driven.mouse(PRESS, 256.0, 400.0);
    assert!(settled(&mut driven).is_empty());
    driven.mouse(MouseAction::Drag, 300.0, 400.0);
    assert!(settled(&mut driven).is_empty());
    driven.mouse(MouseAction::Release, 300.0, 400.0);
    assert!(!settled(&mut driven).is_empty());
    // A thumb stays though the panel opens where it was taken.
    driven.mouse(PRESS, 994.0, 700.0);
    driven.run(Command::FindInFolder);
    assert!(driven.workspace.lower_height(&window()) > 100.0);
    let shown = settled(&mut driven);
    assert!(shown.iter().any(|(thumb, held)| *held && thumb.x == 991.0));
    // Without its release a press elsewhere takes nothing of it along.
    driven.to_start();
    let there = place(&driven);
    driven.mouse(PRESS, 400.0, 36.0);
    driven.mouse(MouseAction::Drag, 440.0, 36.0);
    assert_eq!((driven.selected().1.len(), place(&driven)), (5, there));
}

#[test]
fn the_open_box_has_the_only_bar() {
    let (_place, mut driven) = long_text("box");
    point(&mut driven, 994.0, 500.0);
    assert_eq!(thumbs(&mut driven)[0], (DOWN, true));
    // What lies below the pointer changed without a move of it.
    assert!(driven.run(Command::CommandPalette));
    assert_eq!(thumbs(&mut driven)[0], (DOWN, false));
    driven.workspace.bars.run_out();
    driven.send(&Event::Tick);
    assert!(thumbs(&mut driven).is_empty());
    assert!(!point(&mut driven, 100.0, 500.0));
    assert!(point(&mut driven, 500.0, 60.0));
    assert_eq!(thumbs(&mut driven).len(), 1);
    // A press beside the box closes it, also where a bar was, and the bar
    // is there again.
    assert!(driven.mouse(PRESS, 994.0, 500.0));
    assert!(driven.workspace.chooser.is_none());
    assert_eq!(place(&driven), (0.0, 0.0));
    assert_eq!(thumbs(&mut driven)[0], (DOWN, true));
}

#[test]
fn a_thumb_stays_with_the_pointer_while_its_list_grows() {
    let (place, mut driven) = long_text("grows");
    assert!(driven.mouse(PRESS, 250.0, 10.0));
    assert!(driven.mouse(MouseAction::Drag, 250.0, 110.0));
    let before = *thumbs(&mut driven).last().expect("a thumb");
    for number in 10..99 {
        place.write(&format!("new{number}.txt"), "");
    }
    driven.send(&Event::FilesChanged);
    assert_eq!(first(&driven), 10);
    let (thumb, held) = *thumbs(&mut driven).last().expect("a thumb");
    assert!(held && thumb.y == before.0.y, "{thumb:?} {before:?}");
    // Let go, it shows how far the longer list goes.
    driven.mouse(MouseAction::Release, 250.0, 110.0);
    let (thumb, _) = *thumbs(&mut driven).last().expect("a thumb");
    assert!(thumb.y < before.0.y && thumb.height < before.0.height);
}

#[test]
fn a_long_text_goes_by_whole_lines() {
    let files = folder("bars-long", &[("a.txt", &"line\n".repeat(20_000))]);
    let mut driven = Driven::new(&files);
    driven.open(&files, "a.txt");
    assert!(driven.mouse(PRESS, 994.0, 35.0));
    for y in [36.0, 50.0, 333.0] {
        assert!(driven.mouse(MouseAction::Drag, 994.0, y));
        let (down, _) = place(&driven);
        assert!(down > 20.0 && down.fract() == 0.0, "{down}");
    }
    // The least thumb is 24 pixels long.
    assert_eq!(thumbs(&mut driven)[0].0.height, 24.0);
    assert_eq!(Workspace::tree_rows(&window()), 50);
}
