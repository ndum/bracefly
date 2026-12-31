//! Tests of the wheel and the fingers over a window: what each part of it
//! scrolls, that small steps add up everywhere, and that the text is cut off at
//! the edges of the room it has.

use super::Workspace;
use super::document::Document;
use super::driven::{Driven, folder, whole_window, window};
use super::overlay::Choice;
use crate::frame::{Frame, Rect, Viewport};
use crate::rope::Rope;
use crate::testing::{glyphs_of, quads_of, turn, viewport};
use crate::ui::{App, Command, Event, Key, Modifiers, MouseAction, Wheel, WheelUnit};
use crate::view::TextView;
use crate::workspace::sides::Side;

/// A turn of the wheel by `lines` lines to the right over `x`, `y`.
fn sideways(lines: f32, x: f32, y: f32) -> Event {
    let wheel = Wheel {
        down: 0.0,
        right: lines,
        unit: WheelUnit::Notches(1.0),
    };
    Event::Scroll { wheel, x, y }
}

/// The rectangles that cut off the gutter and the text.
fn clips(frame: &Frame) -> [Rect; 2] {
    let clips: Vec<Rect> = frame.layers.iter().filter_map(|layer| layer.clip).collect();
    let [gutter, text, _tabs] = clips.try_into().expect("three layers with an edge");
    [gutter, text]
}

#[test]
fn the_text_is_cut_off_at_the_edges_of_its_room() {
    let line = "0123456789".repeat(30) + "\n";
    let place = folder("edges", &[("a.txt", &line.repeat(100))]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.run(Command::ToggleWrapping);
    let left = driven.workspace.tree_width(&window());
    let room = |x: f32, y: f32, bottom: f32| Rect {
        x,
        y,
        width: 1000.0 - x,
        height: bottom - y,
    };
    // At the start of the text nothing is cut off beside the gutter.
    let frame = driven.workspace.frame(&whole_window());
    assert_eq!(clips(&frame), [room(left, 28.0, 800.0); 2]);
    // Four pixels down and two cells to the right.
    let scroll = |driven: &mut Driven| {
        assert!(driven.send(&turn(0.25, 600.0, 400.0)));
        assert!(driven.send(&sideways(1.0, 600.0, 400.0)));
        driven.workspace.frame(&whole_window())
    };
    let frame = scroll(&mut driven);
    // The gutter of five cells and the margin of one stay where they are.
    let edges = [room(left, 28.0, 800.0), room(left + 48.0, 28.0, 800.0)];
    assert_eq!(clips(&frame), edges);
    let glyphs = glyphs_of(&frame);
    let baseline = 28.0 - 4.0 + 12.0;
    let row: String = glyphs
        .iter()
        .filter(|glyph| glyph.x >= left && glyph.baseline == baseline)
        .take(5)
        .map(|glyph| glyph.character)
        .collect();
    assert_eq!(row, "12345");
    let two = glyphs
        .iter()
        .find(|glyph| glyph.character == '2' && glyph.baseline == baseline);
    assert_eq!(two.map(|glyph| glyph.x), Some(left + 48.0));
    // The bars above and the panel below take room from it; the search goes
    // back to the cursor first.
    driven.run(Command::Find);
    driven.run(Command::FindInFolder);
    let top = driven
        .workspace
        .text_top(&driven.workspace.active_island(&window()));
    let bottom = 800.0 - driven.workspace.lower_height(&window());
    assert!(top > 28.0 && bottom < 800.0);
    let frame = scroll(&mut driven);
    for (clip, edge) in clips(&frame).iter().zip(edges) {
        assert_eq!((clip.x, clip.width), (edge.x, edge.width));
        assert!((clip.y - top).abs() <= 0.5, "{clip:?} below {top}");
        let end = clip.y + clip.height;
        assert!(
            end <= bottom && end > bottom - 1.0,
            "{clip:?} above {bottom}"
        );
    }
    // The text reaches down to that edge, its last row cut off there.
    let lowest = frame.layers[1]
        .glyphs
        .iter()
        .map(|glyph| glyph.baseline + 4.0)
        .fold(0.0, f32::max);
    assert!(
        lowest >= bottom && lowest < bottom + 16.0,
        "{lowest} at {bottom}"
    );
    // The bright line of the cursor ends at the edges too.
    let ground = quads_of(&frame)
        .into_iter()
        .find(|quad| quad.color == window().palette().current_line)
        .expect("the line of the cursor");
    assert_eq!((ground.rect.x, ground.rect.y), (left, top.round()));
    assert_eq!(ground.rect.height, 12.0);
}

#[test]
fn a_step_of_a_pixel_asks_for_a_new_frame() {
    let place = folder("step", &[("a.txt", &"line\n".repeat(100))]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    let step = 1.0 / 16.0;
    assert!(!driven.send(&turn(-step, 600.0, 400.0)));
    for _ in 0..16 {
        assert!(driven.send(&turn(step, 600.0, 400.0)));
    }
    let view = driven.workspace.active_view().expect("a tab");
    assert_eq!(view.first_line(), 1);
}

#[test]
fn a_list_gathers_the_parts_of_its_rows() {
    let names: Vec<String> = (10..99)
        .map(|number| format!("file {number}.txt"))
        .collect();
    let files: Vec<_> = names.iter().map(|name| (name.as_str(), "one\n")).collect();
    let place = folder("gathers", &files);
    let mut driven = Driven::new(&place);
    // Whether each of eight steps of a quarter of a row moves the list, and
    // whether two rows sideways do.
    let steps = |driven: &mut Driven, x: f32, y: f32| {
        let moved: Vec<bool> = (0..8).map(|_| driven.send(&turn(0.25, x, y))).collect();
        assert!(!driven.send(&sideways(2.0, x, y)));
        moved
    };
    // The first row that is left more than half changes.
    let expected = [false, true, false, false, false, true, false, false];
    assert_eq!(steps(&mut driven, 50.0, 400.0), expected);
    assert_eq!(
        driven.workspace.tree.as_ref().map(|tree| tree.first),
        Some(2)
    );
    // The results of a search in the folder: a row for each file and line.
    driven.run(Command::FindInFolder);
    driven.search("one");
    let top = 800.0 - driven.workspace.lower_height(&window());
    assert_eq!(steps(&mut driven, 600.0, top + 100.0), expected);
    // The files of quick open.
    driven.run(Command::QuickOpen);
    driven.typed("file");
    assert_eq!(steps(&mut driven, 500.0, 200.0), expected);
    driven.key(Key::Escape);
    // A turn past the end keeps the last page full and nothing more: the
    // way back begins at once.
    let first = |driven: &Driven| driven.workspace.tree.as_ref().unwrap().first;
    let rows = driven.workspace.tree.as_ref().unwrap().rows.len();
    let last = rows - Workspace::tree_rows(&window());
    driven.send(&turn(500.0, 50.0, 400.0));
    assert_eq!(first(&driven), last);
    assert!(!driven.send(&turn(0.25, 50.0, 400.0)));
    assert!(driven.send(&turn(-0.75, 50.0, 400.0)));
    assert_eq!(first(&driven), last - 1);
    // So does the list of a box, and one that shows whole stays.
    let mut choice = Choice::of(0);
    assert!(choice.scroll(500.0, 30, 12));
    assert_eq!(choice.first, 18);
    assert!(!Choice::of(0).scroll(500.0, 12, 12));
}

#[test]
fn the_row_of_tabs_scrolls_both_ways_on_whole_pixels() {
    let mut workspace = Workspace::new();
    for _ in 0..8 {
        workspace.add_new(Document::new(TextView::new(Rope::from("x")), None));
    }
    workspace.activate(0);
    let mut driven = Driven::of(workspace);
    // Eight tabs of 96 pixels in a window of 400.
    let send = |driven: &mut Driven, event: &Event| {
        let platform = &mut driven.platform;
        driven.workspace.handle(event, &viewport(160), platform)
    };
    // The left edge of the first tab's name.
    let name = |driven: &mut Driven, viewport: &Viewport| {
        glyphs_of(&driven.workspace.frame(viewport))
            .iter()
            .find(|glyph| glyph.character == 'U')
            .map(|glyph| glyph.x)
    };
    assert_eq!(name(&mut driven, &viewport(160)), Some(8.0));
    // A third of a pixel does not show, but it counts.
    for expected in [8.0, 7.0, 7.0, 7.0] {
        assert!(send(&mut driven, &sideways(1.0 / 48.0, 100.0, 10.0)));
        assert_eq!(name(&mut driven, &viewport(160)), Some(expected));
    }
    assert!(send(&mut driven, &sideways(-9.0, 100.0, 10.0)));
    assert_eq!(name(&mut driven, &viewport(160)), Some(8.0));
    assert!(send(&mut driven, &sideways(2.0, 100.0, 10.0)));
    assert!(send(&mut driven, &turn(1.0, 100.0, 10.0)));
    assert_eq!(driven.workspace.tabs.row(Side::Left).scroll, 48.0);
    // A click finds the tab where it is drawn: the second one begins at 48.
    for (x, expected) in [(20.0, 0), (48.0, 1)] {
        let press = Event::Mouse {
            action: MouseAction::Press { clicks: 1 },
            x,
            y: 10.0,
            modifiers: Modifiers::default(),
        };
        send(&mut driven, &press);
        assert_eq!(driven.workspace.tabs.active_index(), expected);
    }
}

/// Rows can go while the tree is scrolled down, as those of a folder that somebody deletes.
/// What is left shows.
#[test]
fn the_tree_keeps_its_last_page_full_when_rows_go() {
    let names: Vec<String> = (0..80)
        .map(|number| format!("many/{number:02}.txt"))
        .collect();
    let mut files: Vec<(&str, &str)> = names.iter().map(|name| (&**name, "")).collect();
    files.push(("one.txt", ""));
    let place = folder("tree-shorter", &files);
    let mut driven = Driven::new(&place);
    driven.choose_in_tree("many");
    driven.key(Key::Right);
    driven.send(&turn(200.0, 20.0, 100.0));
    let first = |driven: &Driven| driven.workspace.tree.as_ref().expect("a tree").first;
    assert!(first(&driven) > 20);
    std::fs::remove_dir_all(place.join("many")).expect("the folder goes");
    driven.send(&Event::FilesChanged);
    assert_eq!(first(&driven), 0);
    assert!(
        driven
            .rows_shown()
            .iter()
            .any(|row| row.contains("one.txt"))
    );
}
