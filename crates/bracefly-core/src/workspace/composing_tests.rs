//! Tests of what an input method composes: it stands at the cursor that typing goes to,
//! whatever has the keys, and changes nothing before it is typed.

use super::Keys;
use super::driven::{Driven, folder, numbered, whole_window, window};
use crate::composition::Composition;
use crate::frame::{Frame, Glyph, Quad, Rect};
use crate::testing::{glyphs_of, quads_of};
use crate::theme::DARK;
use crate::ui::{App, Command, Event, Key, Modifiers, MouseAction, Wheel, WheelUnit};

/// Two signs, each two cells wide, of which the second one is chosen, with the cursor
/// between them.
const TEXT: &str = "\u{65E5}\u{672C}";

fn composed() -> Event {
    Event::Composition(Composition::new(TEXT, 1..2, 1))
}

/// The glyphs of the row in which the first sign of the composition stands, and those of
/// the frame that are of it.
fn row_of(frame: &Frame) -> (Vec<Glyph>, Vec<Glyph>) {
    let all = [glyphs_of(frame), frame.overlay.glyphs.clone()].concat();
    let own: Vec<Glyph> = { all.iter() }
        .filter(|glyph| TEXT.contains(glyph.character))
        .copied()
        .collect();
    let first = own.first().expect("the composition");
    let mut row: Vec<Glyph> = { all.iter() }
        .filter(|glyph| (glyph.baseline - first.baseline).abs() < 0.5)
        .copied()
        .collect();
    row.sort_by(|one, other| one.x.total_cmp(&other.x));
    (row, own)
}

/// The letters of `row` from the first one that is `from` on, so many of them.
fn letters(row: &[Glyph], from: char, count: usize) -> String {
    let own = row.iter().skip_while(|glyph| glyph.character != from);
    own.take(count).map(|glyph| glyph.character).collect()
}

#[test]
fn what_is_composed_stands_in_the_text_and_is_no_part_of_it() {
    let place = folder("composing-text", &[("a.txt", "wxyz\nnext\n")]);
    let mut driven = Driven::default();
    driven.open(&place, "a.txt");
    driven.key(Key::Right);
    driven.key(Key::Right);
    let window = whole_window();
    let before = driven.workspace.frame(&window);
    let caret = before.active_caret().expect("a cursor").rect;
    assert!(driven.send(&composed()));
    // The same once more is no news.
    assert!(!driven.send(&composed()));
    let frame = driven.workspace.frame(&window);
    let (row, own) = row_of(&frame);
    assert_eq!(letters(&row, 'w', 6), format!("wx{TEXT}yz"));
    let cell = window.text.cell_width;
    let at = |character: char| {
        let own = row.iter().find(|glyph| glyph.character == character);
        own.expect("a letter").x
    };
    assert_eq!(own.len(), 2);
    assert!((at('\u{65E5}') - (at('x') + cell)).abs() < 0.5);
    assert!((at('\u{672C}') - (at('\u{65E5}') + 2.0 * cell)).abs() < 0.5);
    assert!((at('y') - (at('\u{672C}') + 2.0 * cell)).abs() < 0.5);
    // Its own cursor stands between both signs, and the part that is chosen has a
    // thicker line.
    let shown = frame.active_caret().expect("a cursor");
    assert!((shown.rect.x - (caret.x + 2.0 * cell)).abs() < 1.0);
    let area = shown.composed.expect("a place");
    assert_eq!((area.x, area.y, area.width), (caret.x, caret.y, 4.0 * cell));
    let cursors = quads_of(&frame);
    let cursors = cursors.iter().filter(|quad| quad.color == DARK.cursor);
    assert_eq!(cursors.count(), 1);
    let lines: Vec<Rect> = { quads_of(&frame).into_iter() }
        .map(|quad| quad.rect)
        .filter(|rect| rect.height <= 2.0 && rect.width == 2.0 * cell)
        .filter(|rect| rect.y > caret.y && rect.y < caret.y + caret.height)
        .collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!((lines[0].height, lines[1].height), (1.0, 2.0));
    // The other rows stay, also what stands further right in them, and so does the text.
    let next = |frame: &Frame| -> Vec<Glyph> {
        let all = glyphs_of(frame);
        let first = all.iter().find(|glyph| glyph.character == 'n');
        let row = first.expect("the next line").baseline;
        { all.into_iter() }
            .filter(|glyph| (glyph.baseline - row).abs() < 0.5)
            .collect()
    };
    assert_eq!(next(&frame), next(&before));
    assert_eq!(driven.whole_text(), "wxyz\nnext\n");
    let doc = driven.workspace.tabs.active().expect("a tab").doc_mut();
    assert!(!doc.view.modified);
    drop(doc);
    // Over without a result everything is as it was.
    assert!(driven.send(&Event::Composition(None)));
    assert_eq!(driven.workspace.frame(&window), before);
    // What it comes to is typed, at every cursor.
    driven.run(Command::AddCursorBelow);
    driven.send(&composed());
    driven.send(&Event::Composition(None));
    driven.send(&Event::Text(TEXT.to_owned()));
    assert_eq!(driven.whole_text(), format!("wx{TEXT}yz\nne{TEXT}xt\n"));
    driven.run(Command::Undo);
    assert_eq!(driven.whole_text(), "wxyz\nnext\n");
}

/// The cells of a font are seldom whole pixels wide, but the cursor stands on one.
#[test]
fn a_composition_moves_what_stands_behind_the_cursor_for_every_width_of_a_cell() {
    let place = folder("composing-cells", &[("a.txt", "wxyzuv\nwxyzuv\n")]);
    let mut driven = Driven::default();
    driven.open(&place, "a.txt");
    for steps in 0..6 {
        for tenths in [70_u8, 73, 75, 78] {
            let mut window = whole_window();
            window.text.cell_width = f32::from(tenths) / 10.0;
            let wide = 4.0 * window.text.cell_width;
            let places = |frame: &Frame| -> Vec<f32> {
                let all = glyphs_of(frame);
                let first = all.iter().find(|glyph| glyph.character == 'w');
                let row = first.expect("the line").baseline;
                let own = all
                    .iter()
                    .filter(|glyph| "wxyzuv".contains(glyph.character));
                let mut own: Vec<f32> = { own }
                    .filter(|glyph| (glyph.baseline - row).abs() < 0.5)
                    .map(|glyph| glyph.x)
                    .collect();
                own.sort_by(f32::total_cmp);
                own
            };
            let before = places(&driven.workspace.frame(&window));
            driven.send(&composed());
            let after = places(&driven.workspace.frame(&window));
            driven.send(&Event::Composition(None));
            for (index, (from, to)) in before.iter().zip(&after).enumerate() {
                let moved = if index < steps { 0.0 } else { wide };
                assert!(
                    (to - from - moved).abs() < 0.1,
                    "{steps} {tenths} {index}: {from} {to}"
                );
            }
        }
        driven.key(Key::Right);
    }
}

/// The cursors that were there before stay where they are in the text, so one behind the
/// composition moves with its letter and one in the next row does not.
#[test]
fn other_cursors_move_with_their_letters() {
    let place = folder("composing-cursors", &[("a.txt", "wxyzuv\nwxyzuv\n")]);
    let mut driven = Driven::default();
    driven.open(&place, "a.txt");
    let window = whole_window();
    let frame = driven.workspace.frame(&window);
    let first = frame.active_caret().expect("a cursor").rect;
    let cell = window.text.cell_width;
    let at = |line: f32, column: f32| {
        (
            first.x + column * cell,
            first.y + (line + 0.5) * first.height,
        )
    };
    let press = |driven: &mut Driven, (x, y): (f32, f32), alt| {
        for action in [MouseAction::Press { clicks: 1 }, MouseAction::Release] {
            let modifiers = Modifiers {
                alt,
                shift: alt,
                ..Modifiers::default()
            };
            driven.send(&Event::Mouse {
                action,
                x,
                y,
                modifiers,
            });
        }
    };
    press(&mut driven, at(0.0, 4.0), false);
    press(&mut driven, at(1.0, 5.0), true);
    press(&mut driven, at(0.0, 2.0), true);
    let cursors = |driven: &mut Driven| {
        let quads = quads_of(&driven.workspace.frame(&window));
        let own = quads.iter().filter(|quad| quad.color == DARK.cursor);
        let column = |x: f32| ((x - first.x) / cell).round();
        let row = |y: f32| ((y - first.y) / first.height).round();
        let mut own: Vec<(f32, f32)> = own
            .map(|quad| (row(quad.rect.y), column(quad.rect.x)))
            .collect();
        own.sort_by(|one, other| one.partial_cmp(other).expect("numbers"));
        own
    };
    assert_eq!(cursors(&mut driven), [(0.0, 2.0), (0.0, 4.0), (1.0, 5.0)]);
    driven.send(&composed());
    // Between the two signs, behind both of them, and as it was.
    assert_eq!(cursors(&mut driven), [(0.0, 4.0), (0.0, 8.0), (1.0, 5.0)]);
}

/// The first letter brings the cursor back into the window, as a typed one does.
#[test]
fn a_composition_shows_where_it_goes() {
    let place = folder("composing-far", &[("a.txt", numbered(300).as_str())]);
    let mut driven = Driven::default();
    driven.open(&place, "a.txt");
    let window = whole_window();
    let wheel = Wheel {
        down: 40.0,
        right: 0.0,
        unit: WheelUnit::Notches(3.0),
    };
    driven.send(&Event::Scroll {
        wheel,
        x: 600.0,
        y: 300.0,
    });
    let shows = |driven: &mut Driven| {
        let frame = driven.workspace.frame(&window);
        let all = glyphs_of(&frame);
        all.iter()
            .filter(|glyph| TEXT.contains(glyph.character))
            .count()
    };
    let caret = driven.workspace.frame(&window).active_caret();
    let bottom = f32::from(u16::try_from(window.height).expect("small"));
    assert!(caret.is_none_or(|caret| caret.rect.y < 0.0 || caret.rect.y > bottom));
    driven.send(&composed());
    assert_eq!(shows(&mut driven), 2);
    let caret = driven.workspace.frame(&window).active_caret();
    let rect = caret.expect("a cursor").rect;
    assert!(rect.y > 0.0 && rect.y < bottom, "{rect:?}");
}

/// A line that ends at the edge, or a composition longer than the window.
#[test]
fn a_composition_without_room_lies_over_the_text() {
    let line = "a".repeat(300);
    let place = folder("composing-edge", &[("a.txt", line.as_str())]);
    let mut driven = Driven::default();
    driven.open(&place, "a.txt");
    driven.key(Key::End);
    let window = window();
    let cell = window.text.cell_width;
    let right = f32::from(u16::try_from(window.width).expect("small"));
    for (count, cursor) in [(2, 2), (400, 400), (400, 0)] {
        let text = "\u{65E5}".repeat(count);
        driven.send(&Event::Composition(Composition::new(&text, 0..0, cursor)));
        let frame = driven.workspace.frame(&window);
        let caret = frame.active_caret().expect("a cursor").rect;
        assert!(
            caret.x >= 0.0 && caret.x + caret.width <= right + cell,
            "{count} {cursor}: {caret:?}"
        );
        // Nothing of the line shows through it.
        let (row, own) = row_of(&frame);
        let from = own.iter().map(|glyph| glyph.x);
        let from = from.fold(f32::INFINITY, f32::min);
        let letters = row.iter().filter(|glyph| glyph.character == 'a');
        assert!(letters.clone().all(|glyph| glyph.x < from), "{count}");
        assert_eq!(letters.count() > 0, count == 2, "{count} {cursor}");
        let area = frame.active_caret().and_then(|caret| caret.composed);
        let area = area.expect("a place");
        let grounds = quads_of(&frame);
        // Of one that is longer than the window only what shows of it.
        let is_ground = |quad: &Quad| {
            let rect = quad.rect;
            let covers = rect.x <= area.x.max(from) && rect.x + rect.width >= caret.x;
            (rect.y, rect.height) == (area.y, area.height)
                && quad.color == DARK.background
                && covers
        };
        assert!(grounds.iter().any(is_ground), "{count} {cursor}");
    }
}

#[test]
fn every_field_shows_what_is_composed_in_it() {
    type Open = fn(&mut Driven);
    let open: [(&str, Open); 6] = [
        ("the palette", |driven| {
            driven.run(Command::CommandPalette);
        }),
        ("the search bar", |driven| {
            driven.run(Command::Find);
        }),
        ("the replacement", |driven| {
            driven.run(Command::Replace);
            driven.key(Key::Tab);
        }),
        ("the search in the folder", |driven| {
            driven.run(Command::FindInFolder);
        }),
        ("a new name", |driven| {
            driven.choose_in_tree("a.txt");
            driven.run(Command::NewFile);
        }),
        ("the settings", |driven| {
            driven.run(Command::Settings);
        }),
    ];
    for (name, open) in open {
        let place = folder("composing-field", &[("a.txt", "one\n")]);
        let mut driven = Driven::new(&place);
        driven.open(&place, "a.txt");
        open(&mut driven);
        driven.typed("qj");
        driven.key(Key::Left);
        let window = whole_window();
        let before = driven.workspace.frame(&window);
        assert!(driven.send(&composed()), "{name}");
        let frame = driven.workspace.frame(&window);
        let (row, own) = row_of(&frame);
        assert_eq!(own.len(), 2, "{name}");
        assert_eq!(letters(&row, 'q', 4), format!("q{TEXT}j"), "{name}");
        let caret = frame.active_caret().expect(name);
        let area = caret.composed.expect(name);
        assert!((area.x - own[0].x).abs() < 1.0, "{name}");
        // It is underlined, the part that is chosen with a thicker line, and nothing in
        // the field looks selected.
        let quads = [quads_of(&frame), frame.overlay.quads.clone()].concat();
        let in_area = |rect: &Rect| {
            rect.y > area.y && rect.y + rect.height <= area.y + area.height && rect.height <= 2.0
        };
        let lines: Vec<Rect> = { quads.iter() }
            .filter(|quad| quad.color == window.palette().name && in_area(&quad.rect))
            .map(|quad| quad.rect)
            .collect();
        assert_eq!(lines.len(), 2, "{name}: {lines:?}");
        assert_eq!((lines[0].height, lines[1].height), (1.0, 2.0), "{name}");
        assert!((lines[0].x - own[0].x).abs() < 1.0, "{name}");
        assert!((lines[1].x - own[1].x).abs() < 1.0, "{name}");
        let end = lines[1].x + lines[1].width;
        assert!((area.x + area.width - end).abs() < 0.5, "{name}");
        let is_selected = |quad: &&Quad| {
            let middle = quad.rect.y + quad.rect.height / 2.0;
            quad.color == window.palette().selection
                && middle > area.y
                && middle < area.y + area.height
                && quad.rect.x <= area.x
                && quad.rect.x + quad.rect.width >= area.x - 1.0
        };
        assert_eq!(quads.iter().filter(is_selected).count(), 0, "{name}");
        assert!(
            caret.rect.x > own[0].x && caret.rect.x <= own[1].x + 1.0,
            "{name}: {caret:?} {own:?}"
        );
        let field = driven.workspace.field_of_the_keys().expect(name);
        assert_eq!((field.text().as_str(), field.caret()), ("qj", 1), "{name}");
        // The text behind the field does not show it as well.
        driven.send(&Event::Composition(None));
        assert_eq!(driven.workspace.frame(&window), before, "{name}");
        driven.send(&Event::Text(TEXT.to_owned()));
        let field = driven.workspace.field_of_the_keys().expect(name);
        assert_eq!(field.text(), format!("q{TEXT}j"), "{name}");
    }
}

/// Where nothing can be typed nothing shows either.
#[test]
fn the_tree_and_a_list_show_no_composition() {
    let place = folder("composing-tree", &[("a.txt", "one\n")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.choose_in_tree("a.txt");
    assert_eq!(driven.workspace.keys, Keys::Tree);
    let window = whole_window();
    let before = driven.workspace.frame(&window);
    driven.send(&composed());
    assert_eq!(driven.workspace.frame(&window), before);
}
