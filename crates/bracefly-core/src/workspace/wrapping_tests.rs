//! Tests of wrapping long lines over a whole window: the command, what the
//! session keeps, and windows that show one text. How a view shows wrapped
//! lines is tested in the view.

use std::rc::Rc;

use super::driven::{Driven, folder, window};
use super::naming::Field;
use super::reach::Reach;
use super::{Keys, Workspace};
use crate::testing::{Place, turn};
use crate::ui::{App, Command, Event, Key, Language};
use crate::view::{Scroll, TextView};

/// A window with the folder of the test `test`, in which the prose `a.md` and
/// the code `b.rs` have twenty lines, each longer than two rows of the
/// window; `a.md` is open.
fn long_lines(test: &str) -> (Place, Driven) {
    let line = "some words in a long line ".repeat(8) + "\n";
    let text = line.repeat(20);
    let place = folder(
        &format!("wrapping-{test}"),
        &[("a.md", &text), ("b.rs", &text)],
    );
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.md");
    (place, driven)
}

fn view(driven: &Driven) -> impl std::ops::Deref<Target = TextView> {
    driven.workspace.active_view().expect("a tab")
}

fn wraps(driven: &Driven) -> bool {
    view(driven).wraps()
}

#[test]
fn the_palette_wraps_the_active_file_or_no_longer() {
    let (place, mut driven) = long_lines("palette");
    assert!(wraps(&driven));
    driven.run(Command::CommandPalette);
    driven.typed("wrap");
    assert_eq!(driven.workspace.listed_names()[0], "Toggle Word Wrap");
    driven.key(Key::Enter);
    assert!(!wraps(&driven));
    // Another file has it for itself.
    driven.open(&place, "b.rs");
    assert!(!wraps(&driven));
    driven.platform.language = Language::German;
    driven.run(Command::CommandPalette);
    driven.typed("umbruch");
    assert_eq!(
        driven.workspace.listed_names()[0],
        "Zeilenumbruch umschalten"
    );
    driven.key(Key::Enter);
    assert!(wraps(&driven));
    // The command goes to the file wherever the keys are.
    driven.choose_in_tree("a.md");
    assert!(driven.run(Command::ToggleWrapping));
    assert!(!wraps(&driven) && matches!(driven.workspace.keys, Keys::Tree));
    driven.run(Command::Find);
    assert!(driven.run(Command::ToggleWrapping));
    assert!(wraps(&driven));
    // Without a file it has nothing to do.
    driven.run(Command::CloseAllTabs);
    assert!(!driven.run(Command::ToggleWrapping));
}

#[test]
fn a_change_of_the_language_wraps_the_lines_or_no_longer() {
    let (_place, mut driven) = long_lines("language");
    let choose = |driven: &mut Driven, name: &str| {
        driven.run(Command::ChangeLanguage);
        driven.typed(name);
        driven.key(Key::Enter);
    };
    // The cursor is in sight in the last row of the window, and stays so.
    choose(&mut driven, "rust");
    assert!(!wraps(&driven));
    for _ in 0..19 {
        driven.key(Key::Down);
    }
    assert_eq!(view(&driven).scrolled(), Scroll::at(0, 0));
    choose(&mut driven, "markdown");
    assert!(wraps(&driven));
    let below = {
        let tab = &driven.workspace.tabs[driven.workspace.tabs.active_index()];
        let (_, text) = driven.workspace.text_area(&window()).expect("a text");
        let mut doc = tab.doc_mut();
        let before = doc.view.scrolled();
        let below = doc.view_of(tab.id).below_cursor(&text);
        assert_eq!(doc.view.scrolled(), before);
        below.1
    };
    assert!(below <= 772.0, "{below}");
}

#[test]
fn the_keys_of_macos_for_a_line_go_to_the_ends_of_the_tree_and_of_a_name() {
    let (_place, mut driven) = long_lines("line-keys");
    driven.choose_in_tree("a.md");
    let chosen = |driven: &Driven| driven.workspace.tree.as_ref().map(|tree| tree.chosen);
    driven.key(Key::LineEnd);
    assert_eq!(chosen(&driven), Some(2));
    driven.key(Key::LineStart);
    assert_eq!(chosen(&driven), Some(0));
    driven.choose_in_tree("a.md");
    driven.run(Command::Rename);
    for (key, typed, name) in [
        (Key::LineEnd, "x", "a.mdx"),
        (Key::LineStart, "y", "ya.mdx"),
    ] {
        driven.key(key);
        driven.typed(typed);
        let field = driven.workspace.field.as_ref();
        assert_eq!(field.map(Field::text).as_deref(), Some(name));
    }
}

#[test]
fn the_session_keeps_the_row_at_the_top_and_the_switch() {
    let (place, mut driven) = long_lines("session");
    driven.open(&place, "b.rs");
    driven.run(Command::ToggleWrapping);
    driven.send(&turn(7.5, 600.0, 400.0));
    let record = driven.workspace.record(&driven.platform);
    let kept: Vec<_> = record
        .tabs
        .iter()
        .map(|tab| (tab.first_line, tab.first_row > 0, tab.choices.wrap))
        .collect();
    assert_eq!(kept, [(0, false, None), (2, true, Some(true))]);
    let row = view(&driven).scrolled().first_row();
    let restored = |record| {
        let mut window = Workspace::restore(&Workspace::new().editor, record, &Reach::default());
        window.follow_readings();
        window
    };
    let again = Driven::of(restored(&record));
    assert!(wraps(&again));
    assert_eq!(view(&again).scrolled(), Scroll::at(2, row));
    assert_eq!(again.workspace.record(&again.platform).tabs, record.tabs);
    // Without wrapping the window stands at a line.
    driven.run(Command::ToggleWrapping);
    let record = driven.workspace.record(&driven.platform);
    let tab = &record.tabs[1];
    assert_eq!(
        (tab.first_line, tab.first_row, tab.choices.wrap),
        (2, 0, None)
    );
    let again = Driven::of(restored(&record));
    assert_eq!(view(&again).scrolled(), Scroll::at(2, 0));
    // A language chosen by hand has a say in it before the place.
    driven.run(Command::ChangeLanguage);
    driven.typed("markdown");
    driven.key(Key::Enter);
    assert!(wraps(&driven));
    let record = driven.workspace.record(&driven.platform);
    assert_eq!(
        (record.tabs[1].first_row, record.tabs[1].choices.wrap),
        (row, None)
    );
    let again = Driven::of(restored(&record));
    assert_eq!(view(&again).scrolled(), Scroll::at(2, row));
}

#[test]
fn a_switch_reaches_the_other_windows_of_the_file() {
    let (place, mut first) = long_lines("windows");
    first.send(&Event::Tick);
    let editor = Rc::clone(&first.workspace.editor);
    let mut second = Driven::of(Workspace::with_editor(editor));
    second.workspace.open_folder(&place.0);
    second.open(&place, "a.md");
    second.send(&turn(16.0, 600.0, 400.0));
    first.send(&Event::Tick);
    assert!(first.platform.posted.is_empty() && second.platform.posted.is_empty());
    let there = view(&second).scrolled();
    assert!(there.first_row() > 0);
    let told = [(second.workspace.id, Event::TextsChanged)];
    // The other window draws its text anew, and says nothing back.
    first.run(Command::ToggleWrapping);
    assert_eq!(first.platform.posted, told);
    assert!(second.send(&Event::TextsChanged));
    assert!(!wraps(&second) && second.platform.posted.is_empty());
    assert_eq!(view(&second).first_line(), there.first_line());
    // The change of the language does the same.
    first.platform.posted.clear();
    first.run(Command::ChangeLanguage);
    first.typed("rust");
    first.key(Key::Enter);
    assert_eq!(first.platform.posted, told);
    // Wrapped again each window stands where it stood.
    first.run(Command::ToggleWrapping);
    second.send(&Event::TextsChanged);
    assert!(wraps(&second));
    assert_eq!(view(&second).scrolled(), there);
    assert_eq!(view(&first).scrolled(), Scroll::at(0, 0));
    // A narrower window has rows of its own.
    let narrow = crate::frame::Viewport {
        width: 600,
        ..window()
    };
    let rows = |driven: &mut Driven, viewport| {
        let frame = driven.workspace.frame(viewport);
        let glyphs = frame.layers.iter().flat_map(|layer| &layer.glyphs);
        let ends = glyphs.map(|glyph| glyph.x + 8.0);
        ends.fold(0.0, f32::max)
    };
    assert!(rows(&mut second, &narrow) <= 600.0);
    let wide = rows(&mut first, &window());
    assert!(wide > 900.0 && wide <= 1000.0, "{wide}");
}
