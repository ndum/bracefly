//! How the panel looks with the row of Replace and with fields of several
//! lines: the room that its parts leave each other, the lines that
//! are struck out and the line below the fields.

use super::{KEPT_ROWS, running_text};
use crate::fonts::{CASCADIA_CODE, DesignMetrics};
use crate::frame::{Rect, Viewport};
use crate::testing::{quads_of, viewport};
use crate::ui::{App, Command, Event, Key, Language, Modifiers, MouseAction, Style};
use crate::workspace::closing::Goes;
use crate::workspace::driven::{Driven, folder, window};
use crate::workspace::replacings::Action;

/// Files that list as `sub/c.txt`, `a.txt` and `b.txt`.
const FILES: [(&str, &str); 3] = [
    ("a.txt", "one\nand one\n"),
    ("b.txt", "one\r\nmore\r\n"),
    ("sub/c.txt", "no\none, one"),
];

#[test]
fn the_row_has_room_in_every_window() {
    let place = folder("room", &FILES);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("one", "1");
    driven.workspace.tree.as_mut().expect("a tree").visible = false;
    let mut seen = [false; 4];
    for language in [Language::English, Language::German, Language::SwissGerman] {
        driven.workspace.language = language;
        for width in 0..1200 {
            let window = Viewport {
                width,
                ..viewport(600)
            };
            let Some(places) = driven.workspace.panel_places(&window) else {
                continue;
            };
            let row = places.replace.as_ref().expect("the row of Replace");
            seen[row.buttons.len()] = true;
            // The field stands below that of the query, the buttons below
            // that of the patterns, one after the other.
            let (query, field) = (places.query.field, row.field.field);
            assert_eq!((query.x, query.width), (field.x, field.width));
            assert!(query.y + query.height < field.y);
            let mut left = places.patterns.field.x;
            for (_, rect) in &row.buttons {
                assert!(rect.x >= left && rect.y > query.y + query.height);
                left = rect.x + rect.width;
            }
            #[expect(clippy::cast_precision_loss, reason = "a window's width")]
            let end = width as f32;
            assert!(left <= end);
        }
    }
    assert_eq!(seen, [true; 4]);
}

/// A window of `width` by 700 points at `scale` with the font that the
/// editor has.
fn real_window(width: u16, scale: f32) -> Viewport {
    let font = DesignMetrics::read(CASCADIA_CODE).expect("a font");
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the size of a window"
    )]
    let scaled = |points: u16| (f32::from(points) * scale) as u32;
    Viewport {
        width: scaled(width),
        height: scaled(700),
        scale,
        interface: font.of_interface(&Style::default(), scale, None),
        ..window()
    }
}

#[test]
fn all_buttons_have_room_beside_the_tree_from_1000_points_on() {
    let place = folder("buttons", &FILES);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("one", "1");
    for language in [Language::English, Language::German, Language::SwissGerman] {
        driven.workspace.language = language;
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for width in 1000..1600 {
                let window = real_window(width, scale);
                let places = driven.workspace.panel_places(&window).expect("a panel");
                let row = places.replace.expect("the row of Replace");
                assert_eq!(row.buttons.len(), 3, "{language:?} {width} at {scale}");
                assert!(row.preserve.is_some());
                // The field of the patterns has room as well.
                let cells = places.patterns.field.width / window.interface.cell_width;
                assert!(cells >= 24.0, "{language:?} {width} at {scale}: {cells}");
            }
        }
    }
}

#[test]
fn fields_of_several_lines_leave_the_list_its_rows() {
    let place = folder("several", &FILES);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("one", "1");
    let line = window().interface.line_height;
    for replacing in [false, true] {
        driven.workspace.panel.replacing = replacing;
        for height in 0..1300_u16 {
            let window = Viewport {
                width: 1000,
                ..viewport(height.into())
            };
            let half = f32::from(height) / 2.0;
            let mut single = None;
            for lines in 1..=6 {
                let text = vec!["x"; lines].join("\n");
                driven.workspace.panel.query.set(&text);
                driven.workspace.panel.replacement.set(&text);
                let places = driven.workspace.panel_places(&window);
                let shows = places.is_some();
                // Whether the panel shows does not depend on its fields.
                assert_eq!(shows, *single.get_or_insert(shows), "{height}");
                let Some(places) = places else {
                    continue;
                };
                #[expect(clippy::cast_precision_loss, reason = "a few rows")]
                let list_end = places.list_top + places.rows as f32 * line;
                assert!(list_end <= places.height + 0.5, "{lines} at {height}");
                let inside = |field: &Rect| field.height - 2.0 * (places.query.text.top - field.y);
                let mut shown = vec![inside(&places.query.field)];
                shown.extend(places.replace.as_ref().map(|row| {
                    let field = &row.field;
                    field.field.height - 2.0 * (field.text.top - field.field.y)
                }));
                let shown: Vec<f32> = shown.iter().map(|height| height / line).collect();
                let most = shown.iter().copied().fold(0.0, f32::max);
                let least = shown.iter().copied().fold(f32::MAX, f32::min);
                assert!(least >= 1.0 && most - least <= 1.0, "{shown:?} at {height}");
                // Several lines only show with some rows left.
                assert!(
                    most <= 1.0 || places.rows >= KEPT_ROWS,
                    "{shown:?} {height}"
                );
                assert!(most <= 1.0 || places.height <= half, "{shown:?} {height}");
                // In a high window all lines show, five at most.
                let full = f32::from(u16::try_from(lines.min(5)).expect("a few"));
                assert!(height < 700 || least >= full, "{shown:?} at {height}");
            }
        }
    }
}

#[test]
fn a_chosen_height_leaves_the_list_and_the_text_their_room() {
    let place = folder("chosen", &FILES);
    let mut driven = Driven::new(&place);
    driven.run(Command::ReplaceInFolder);
    let line = window().interface.line_height;
    for chosen in [0, 100, 163, 300, 700, 5000, u32::MAX] {
        for height in (0..1300_u16).step_by(3) {
            let window = Viewport {
                height: height.into(),
                ..window()
            };
            for lines in 1..=6 {
                let text = vec!["x"; lines].join("\n");
                driven.workspace.panel.query.set(&text);
                driven.workspace.panel.replacement.set(&text);
                driven.workspace.sizes.lower = None;
                let shows = driven.workspace.panel_places(&window).is_some();
                driven.workspace.sizes.lower = Some(chosen);
                let Some(places) = driven.workspace.panel_places(&window) else {
                    // Then the height that it takes by itself has none.
                    assert!(!shows, "{chosen} at {height}");
                    continue;
                };
                assert!(places.top >= 28.0, "{chosen} at {height}");
                #[expect(clippy::cast_precision_loss, reason = "a few rows")]
                let rest = places.height - places.list_top - places.rows as f32 * line;
                assert!((-0.5..line).contains(&rest), "{chosen} at {height}: {rest}");
                // A high window has room for all of it.
                let least = if height < 700 { 1 } else { KEPT_ROWS };
                assert!(places.rows >= least, "{chosen} at {height}");
            }
        }
    }
}

#[test]
fn the_caret_stays_in_a_field_that_shows_fewer_lines_than_it_has() {
    let place = folder("caret", &FILES);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("one", "1\n2\n3\n4\n5\n6\n7");
    let key = |key| Event::Key {
        key,
        modifiers: Modifiers::default(),
    };
    for height in [260, 330, 400, 800] {
        let whole = Viewport {
            width: 1000,
            ..viewport(height)
        };
        for direction in [Key::Up, Key::Down] {
            for _ in 0..6 {
                driven
                    .workspace
                    .handle(&key(direction), &whole, &mut driven.platform);
                let window = driven.workspace.islands(&whole);
                let places = driven.workspace.panel_places(&window).expect("a panel");
                let row = places.replace.expect("the row of Replace");
                let (field, _) = row
                    .field
                    .in_window(driven.workspace.tree_width(&window), places.top);
                let quads = quads_of(&driven.workspace.frame(&whole));
                let color = window.palette().cursor;
                let carets: Vec<Rect> = quads
                    .iter()
                    .filter(|quad| quad.color == color)
                    .map(|quad| quad.rect)
                    .collect();
                let [caret] = carets[..] else {
                    panic!("{carets:?} at {height}");
                };
                assert!(caret.y >= field.y, "{caret:?} at {height}");
                assert!(caret.y + caret.height <= field.y + field.height);
                // A click there leaves it where it is.
                let before = driven.workspace.panel.replacement.caret();
                for action in [MouseAction::Press { clicks: 1 }, MouseAction::Release] {
                    let click = Event::Mouse {
                        action,
                        x: caret.x,
                        y: caret.y + 8.0,
                        modifiers: Modifiers::default(),
                    };
                    driven
                        .workspace
                        .handle(&click, &whole, &mut driven.platform);
                }
                assert_eq!(driven.workspace.panel.replacement.caret(), before);
            }
        }
    }
}

#[test]
fn a_line_left_out_is_struck_out_without_a_match_to_be_seen() {
    // The matches are empty, and the second line is as well.
    let place = folder("struck", &[("a.txt", "a\n\nb")]);
    let mut driven = Driven::new(&place);
    driven.run(Command::ReplaceInFolder);
    driven.run(Command::ToggleRegex);
    driven.search("$");
    for count in 1..=3 {
        driven.run(Command::ExcludeMatch);
        assert_eq!(driven.struck(), count);
    }
}

#[test]
fn a_status_that_does_not_fit_ends_with_an_ellipsis() {
    let place = folder("fits", &FILES);
    let mut driven = Driven::new(&place);
    driven.find_to_replace("one", "1");
    let toggle = "Ignored Files";
    assert_eq!(driven.shown()[2], format!("5 matches in 3 files {toggle}"));
    place.write("sub/c.txt", "one");
    driven.run(Command::ReplaceMatch);
    let status = driven.status();
    let shown = driven.shown().swap_remove(2);
    let (text, rest) = shown.split_once('\u{2026}').expect("an ellipsis");
    assert!(status.starts_with(text) && status.len() > text.len());
    assert_eq!(rest, format!(" {toggle}"));
}

/// What waits to close says so first, because the line can be short.
#[test]
fn the_line_says_what_runs_and_what_closes_after_it() {
    let texts = [
        (
            Action::Replace,
            None,
            None,
            "Replacing\u{2026}",
            "Wird ersetzt \u{2026}",
        ),
        (
            Action::Redo,
            Some(40),
            None,
            "Replacing\u{2026} 40%",
            "Wird ersetzt \u{2026} 40 %",
        ),
        (
            Action::Undo,
            Some(5),
            None,
            "Undoing the replacement\u{2026} 5%",
            "Ersetzen wird rückgängig gemacht \u{2026} 5 %",
        ),
        (
            Action::Redo,
            None,
            Some(Goes::Window),
            "The window will close after the replacement\u{2026}",
            "Fenster wird nach dem Ersetzen geschlossen \u{2026}",
        ),
        (
            Action::Undo,
            Some(100),
            Some(Goes::Window),
            "The window will close after the undo\u{2026} 100%",
            "Fenster wird nach dem Rückgängigmachen geschlossen \u{2026} 100 %",
        ),
        (
            Action::Replace,
            None,
            Some(Goes::Folder),
            "The folder will close after the replacement\u{2026}",
            "Ordner wird nach dem Ersetzen geschlossen \u{2026}",
        ),
    ];
    for (action, percent, closes, english, german) in texts {
        let text = |language| running_text(action, percent, closes, language);
        assert_eq!(text(Language::English), english);
        assert_eq!(text(Language::German), german);
        assert_eq!(text(Language::SwissGerman), german.replace('ß', "ss"));
    }
}
