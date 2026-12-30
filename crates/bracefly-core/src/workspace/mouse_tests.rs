//! Tests of what the mouse does beside the text: the scroll bars, the menus,
//! dragging, and the shape of the pointer.

use std::time::{Duration, Instant};

use super::Keys;
use super::driven::{Driven, PRESS, empty_window, folder, three_files, whole_window, window};
use super::fields::contains;
use super::lower::Lower;
use super::outside::Outside;
use super::searches::Kind;
use crate::frame::{Glyph, Rect, Viewport};
use crate::testing::{glyphs_of, quads_of, turn};
use crate::ui::{
    App, Command, Event, Key, Language, MenuEntry, Modifiers, MouseAction, PointerShape, SaveChoice,
};
use crate::workspace::sides::Side;

#[test]
fn rename_and_delete_from_the_text_mean_its_file_or_nothing() {
    let place = three_files("means-its-file");
    let outside = folder("means-its-file-outside", &[("other.txt", "other\n")]);
    let mut driven = Driven::new(&place);
    driven.choose_in_tree("readme.md");
    driven.open(&outside, "other.txt");
    assert!(!driven.run(Command::Rename));
    assert!(
        driven.workspace.field.is_none(),
        "another entry got a field"
    );
    assert!(!driven.run(Command::MoveToTrash));
    assert!(driven.platform.trashed.is_empty(), "another entry is gone");
    assert!(place.join("readme.md").exists());
}

#[test]
fn a_selection_dragged_beyond_the_edge_goes_on_with_the_time() {
    let place = folder("beyond", &[("a.txt", &"line\n".repeat(100))]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    let first = |driven: &Driven| {
        let view = driven.workspace.active_view().expect("a tab");
        view.first_line()
    };
    // 48 lines and a part of one show.
    driven.mouse(PRESS, 320.0, 100.0);
    driven.platform.wake = None;
    assert!(driven.mouse(MouseAction::Drag, 320.0, 810.0));
    assert_eq!((first(&driven), driven.line()), (1, 49));
    let wait = driven.platform.wake.expect("a wait for the next step");
    assert!(wait <= Duration::from_millis(50), "{wait:?}");
    // A tick before the time leaves everything as it is.
    if !driven.send(&Event::Tick) {
        assert_eq!(first(&driven), 1);
        std::thread::sleep(wait);
        assert!(driven.send(&Event::Tick));
    }
    assert_eq!((first(&driven), driven.line()), (2, 50));
    // The bar of the text says how far it is.
    let palette = window().palette();
    let quads = &driven.workspace.frame(&whole_window()).overlay.quads;
    assert!(quads.iter().any(|quad| quad.color == palette.thumb));
    driven.mouse(MouseAction::Release, 320.0, 810.0);
    std::thread::sleep(Duration::from_millis(50));
    driven.send(&Event::Tick);
    assert_eq!(first(&driven), 2);
}

#[test]
fn a_selection_stops_with_the_button_whatever_has_the_mouse_then() {
    let text = "line\n".repeat(200);
    let place = folder("beyond-left", &[("a.txt", &text), ("b.txt", &text)]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "b.txt");
    driven.open(&place, "a.txt");
    let first = |driven: &Driven| {
        let view = driven.workspace.active_view().expect("a tab");
        view.first_line()
    };
    // The one or the other comes while the button is held, and goes after
    // its release.
    for come in [Command::NextTab, Command::CommandPalette] {
        driven.mouse(PRESS, 320.0, 100.0);
        assert!(driven.mouse(MouseAction::Drag, 320.0, 810.0));
        driven.run(come);
        driven.mouse(MouseAction::Release, 320.0, 810.0);
        if come == Command::NextTab {
            driven.run(Command::PreviousTab);
        } else {
            driven.key(Key::Escape);
        }
        assert_eq!(driven.selected().0, "a.txt");
        let there = first(&driven);
        let later = Instant::now() + Duration::from_secs(1);
        assert!(!driven.workspace.drag_on(later, &window()), "{come:?}");
        assert_eq!(first(&driven), there);
        assert_eq!(driven.workspace.drag_wait(later), None);
    }
}

#[test]
fn a_tick_does_not_end_the_repeating_of_a_command() {
    let place = folder("repeating", &[("a.txt", "one onetwo one")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    // The first press selects the word, the others add whole words.
    driven.run(Command::AddNextOccurrence);
    driven.send(&Event::Tick);
    driven.send(&Event::Pointer(Some((500.0, 500.0))));
    driven.run(Command::AddNextOccurrence);
    let view = driven.workspace.active_view().expect("a tab");
    assert_eq!(view.selected(), Some(11..14));
}

#[test]
fn the_pointer_has_the_shape_of_the_text_where_a_press_puts_a_cursor() {
    use PointerShape::{Arrow, Text};
    let text = "one line\n".repeat(100);
    let place = folder("shapes", &[("a.txt", &text), ("b.txt", "one")]);
    let mut driven = Driven::new(&place);
    let at =
        |driven: &Driven, x: f32, y: f32| driven.workspace.pointer_shape(x, y, &whole_window());
    // The page of a window without a file, and the tree.
    assert_eq!(at(&driven, 600.0, 400.0), Arrow);
    assert_eq!(at(&driven, 100.0, 24.0), Arrow);
    driven.open(&place, "a.txt");
    // The tabs, the line numbers, the text and its bar.
    let expected = [
        (300.0, 27.0, Arrow),
        (303.0, 100.0, Arrow),
        (304.0, 100.0, Text),
        (987.0, 100.0, Text),
        (988.0, 100.0, Arrow),
        (600.0, 799.0, Text),
    ];
    for (x, y, shape) in expected {
        assert_eq!(at(&driven, x, y), shape, "{x} {y}");
    }
    // A thumb in the hand keeps the arrow wherever the pointer goes.
    driven.mouse(PRESS, 994.0, 40.0);
    assert_eq!(at(&driven, 600.0, 400.0), Arrow);
    driven.mouse(MouseAction::Release, 994.0, 40.0);
    // Below a short text there is text as well, and no bar beside it.
    driven.open(&place, "b.txt");
    assert_eq!(at(&driven, 600.0, 700.0), Text);
    assert_eq!(at(&driven, 995.0, 100.0), Text);
    // The fields of the search bar and of the panel, without the buttons at
    // their left ends, and the toggles at the right end of the query.
    driven.run(Command::Replace);
    driven.run(Command::ReplaceInFolder);
    driven.search("one");
    let field = |driven: &Driven, kind: Kind, in_panel: bool| -> (Rect, Rect) {
        let places = if in_panel {
            driven.workspace.panel_field(kind, &window())
        } else {
            driven.workspace.bar_field(kind, &window())
        };
        places.expect("the field")
    };
    for in_panel in [false, true] {
        for kind in [Kind::Query, Kind::Replacement, Kind::Patterns] {
            if kind == Kind::Patterns && !in_panel {
                continue;
            }
            let (whole, button) = field(&driven, kind, in_panel);
            let y = whole.y + whole.height / 2.0;
            let end = whole.x + whole.width;
            let has_toggles = kind != Kind::Patterns;
            let expected = [
                (whole.x - 1.0, Arrow),
                (button.x + 1.0, Arrow),
                (button.x + button.width + 1.0, Text),
                (end - 6.0, if has_toggles { Arrow } else { Text }),
                (end + 1.0, Arrow),
            ];
            for (x, shape) in expected {
                assert_eq!(at(&driven, x, y), shape, "{kind:?} {in_panel} {x}");
            }
        }
    }
    // The list of the results, and the list of a field above its bar.
    assert_eq!(at(&driven, 600.0, 780.0), Arrow);
    driven.run(Command::Find);
    driven.run(Command::SelectAll);
    driven.typed("line");
    driven.alt_down();
    let list = driven.workspace.recall_area(&window()).expect("the list");
    let (x, y) = (list.x + 40.0, list.y + 10.0);
    assert_eq!(at(&driven, x, y), Arrow);
    // The box over the window: its field is a text, and everything else
    // waits behind it.
    driven.run(Command::CommandPalette);
    assert_eq!(at(&driven, 500.0, 16.0), Text);
    assert_eq!(at(&driven, 500.0, 40.0), Arrow);
    assert_eq!(at(&driven, 100.0, 16.0), Arrow);
    assert_eq!(at(&driven, 600.0, 400.0), Arrow);
    driven.key(Key::Escape);
    driven.run(Command::ToggleFileTree);
    let (whole, button) = field(&driven, Kind::Query, false);
    let (x, y) = (button.x + button.width + 1.0, whole.y + 10.0);
    assert_eq!(at(&driven, x, y), Text);
    driven.run(Command::CommandPalette);
    assert_eq!(driven.workspace.part_at(x, y, &window()), None);
    assert_eq!(at(&driven, x, y), Arrow);
}

/// The commands of a menu, with `None` for a line between them, and those of
/// a menu inside it in its place.
type Commands = Vec<Option<Command>>;

fn commands_of(entries: &[MenuEntry]) -> Commands {
    let commands = |entry: &MenuEntry| match entry {
        MenuEntry::Command { command, .. } => vec![Some(*command)],
        MenuEntry::Separator => vec![None],
        MenuEntry::Menu(_, entries) => commands_of(entries),
    };
    entries.iter().flat_map(commands).collect()
}

/// The menu that a right click at `x`, `y` opens there, if one does.
fn menu_at(driven: &mut Driven, x: f32, y: f32) -> Option<Commands> {
    driven.platform.menus.clear();
    driven.send(&Event::ContextMenu(Some((x, y))));
    let (entries, at) = driven.platform.menus.pop()?;
    assert_eq!(at, (x, y));
    Some(commands_of(&entries))
}

/// Where the menu asked for from the keyboard opens, and its commands.
fn menu_of_the_keys(driven: &mut Driven) -> Option<((f32, f32), Commands)> {
    driven.platform.menus.clear();
    driven.send(&Event::ContextMenu(None));
    let (entries, at) = driven.platform.menus.pop()?;
    Some((at, commands_of(&entries)))
}

const TEXT_MENU: [Option<Command>; 17] = [
    Some(Command::Cut),
    Some(Command::Copy),
    Some(Command::Paste),
    None,
    Some(Command::SelectAll),
    None,
    Some(Command::Find),
    Some(Command::Replace),
    Some(Command::GoToLine),
    None,
    Some(Command::ToggleWrapping),
    Some(Command::LargerFont),
    Some(Command::SmallerFont),
    Some(Command::ResetFontSize),
    None,
    Some(Command::CommandPalette),
    Some(Command::Settings),
];

/// What the menu of the window ends with, below its commands for files.
const WINDOW_MENU: [Option<Command>; 7] = [
    None,
    Some(Command::LargerFont),
    Some(Command::SmallerFont),
    Some(Command::ResetFontSize),
    None,
    Some(Command::CommandPalette),
    Some(Command::Settings),
];

/// The names of the open tabs, that of the active one in brackets.
fn tabs(driven: &Driven) -> Vec<String> {
    let workspace = &driven.workspace;
    let names = workspace.tabs.iter().enumerate();
    names
        .map(|(index, tab)| {
            let name = tab.name(Language::English);
            if index == workspace.tabs.active_index() {
                format!("[{name}]")
            } else {
                name
            }
        })
        .collect()
}

/// A window with the three files as tabs, the last one active: `main.rs`
/// from 256 to 344, `one.rs` to 424 and `readme.md` to 528.
fn three_tabs(test: &str) -> (crate::testing::Place, Driven) {
    let place = three_files(test);
    let mut driven = Driven::new(&place);
    for name in ["src/main.rs", "src/one.rs", "readme.md"] {
        driven.open(&place, name);
    }
    driven.workspace.frame(&whole_window());
    (place, driven)
}

#[test]
fn a_right_click_in_the_text_keeps_a_selection_or_moves_the_cursor() {
    let place = three_files("text-menu");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    driven.select("let one");
    // Over the selection, from its first to its last cell.
    for x in [329.0, 355.0, 383.0] {
        assert_eq!(
            menu_at(&mut driven, x, 52.0).as_deref(),
            Some(&TEXT_MENU[..])
        );
        assert_eq!(driven.selected().1, "let one", "{x}");
    }
    // Beside it, and with the keys elsewhere before.
    driven.workspace.keys = Keys::Tree;
    assert_eq!(
        menu_at(&mut driven, 409.0, 52.0).as_deref(),
        Some(&TEXT_MENU[..])
    );
    assert_eq!(driven.workspace.keys, Keys::Text);
    let view = driven.workspace.active_view().expect("a tab").clone();
    assert_eq!((view.selected(), view.cursor), (None, 12 + 14));
    // Below the text its last line, over the numbers the start of a line.
    assert!(menu_at(&mut driven, 600.0, 700.0).is_some());
    assert_eq!(driven.line(), 5);
    assert!(menu_at(&mut driven, 260.0, 68.0).is_some());
    assert_eq!(driven.workspace.active_view().expect("a tab").cursor, 29);
    // No drag is left over from it.
    assert!(!driven.mouse(MouseAction::Drag, 500.0, 30.0));
    assert_eq!(driven.selected().1, "");
}

#[test]
fn a_right_click_on_one_of_several_selections_keeps_them_all() {
    let place = three_files("text-menu-several");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    driven.select("one");
    driven.run(Command::SelectAllOccurrences);
    // The second one, in the third line.
    assert!(menu_at(&mut driven, 346.0, 68.0).is_some());
    driven.run(Command::Copy);
    assert_eq!(driven.platform.clipboard.as_deref(), Some("one\none"));
    assert!(menu_at(&mut driven, 600.0, 36.0).is_some());
    driven.typed("x");
    assert!(
        driven
            .whole_text()
            .starts_with("fn main() {x\n    let one = 1;")
    );
}

#[test]
fn a_right_click_on_the_list_of_a_field_only_closes_it() {
    let place = three_files("text-menu-list");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    driven.select("let one");
    driven.run(Command::Find);
    driven.alt_down();
    let list = driven.workspace.recall_area(&window()).expect("the list");
    let (x, y) = (list.x + 40.0, list.y + list.height - 4.0);
    let (text, _) = driven.workspace.text_area(&window()).expect("the text");
    assert!(y > text.y, "it covers the text");
    assert_eq!(menu_at(&mut driven, x, y), None);
    assert!(driven.workspace.recall.is_none());
    assert_eq!(driven.selected().1, "let one");
    // Beside it the menu opens as well.
    driven.alt_down();
    assert!(driven.workspace.recall.is_some());
    assert!(menu_at(&mut driven, list.x + list.width + 20.0, y).is_some());
    assert!(driven.workspace.recall.is_none());
    assert_eq!(driven.selected().1, "");
}

#[test]
fn a_right_click_gives_the_text_the_keys_of_a_field() {
    let place = three_files("text-menu-keys");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    driven.run(Command::Find);
    driven.typed("one");
    let (area, _) = driven.workspace.text_area(&window()).expect("the text");
    assert!(menu_at(&mut driven, 600.0, area.y + 4.0).is_some());
    driven.typed("x");
    assert!(driven.whole_text().starts_with("fn main() {x"));
    // Of the panel as well, and the menu of a tab does the same.
    driven.run(Command::FindInFolder);
    assert!(driven.workspace.is_in(Lower::Search));
    assert!(menu_at(&mut driven, 600.0, area.y + 4.0).is_some());
    assert_eq!(driven.workspace.keys, Keys::Text);
    driven.run(Command::Find);
    assert!(menu_at(&mut driven, 300.0, 10.0).is_some());
    driven.typed("y");
    assert!(driven.whole_text().contains('y'));
}

#[test]
fn below_the_last_whole_row_of_the_tree_nothing_is_chosen() {
    let names: Vec<String> = (0..80).map(|index| format!("{index:02}.txt")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "one")).collect();
    let place = folder("tree-rest", &files);
    let mut driven = Driven::new(&place);
    // Fifty rows and a half, with the status bar below them.
    let higher = Viewport {
        height: whole_window().height + 8,
        ..whole_window()
    };
    let press = |clicks, y| Event::Mouse {
        action: MouseAction::Press { clicks },
        x: 100.0,
        y,
        modifiers: Modifiers::default(),
    };
    let menu = |y| Event::ContextMenu(Some((100.0, y)));
    for (event, chosen) in [
        (press(1, 799.0), 49),
        (press(1, 100.0), 6),
        (press(1, 800.0), 6),
        (press(2, 807.0), 6),
        (menu(804.0), 6),
        (menu(799.0), 49),
    ] {
        driven.workspace.keys = Keys::Text;
        let platform = &mut driven.platform;
        driven.workspace.handle(&event, &higher, platform);
        let tree = driven.workspace.tree.as_ref().expect("a tree");
        assert_eq!((tree.first, tree.chosen), (0, chosen), "{event:?}");
        // The tree has the keys all the same.
        assert_eq!(driven.workspace.keys, Keys::Tree, "{event:?}");
        assert_eq!(driven.workspace.tab_count(), 0, "{event:?}");
    }
}

#[test]
fn a_right_click_on_a_tab_activates_it_and_offers_to_close() {
    let closing = [
        Some(Command::CloseTab),
        Some(Command::CloseOtherTabs),
        Some(Command::CloseAllTabs),
    ];
    let beside = [None, Some(Command::MoveTab), Some(Command::OpenBeside)];
    let of_its_file = [
        None,
        Some(Command::FileHistory),
        None,
        Some(Command::Rename),
        Some(Command::MoveToTrash),
    ];
    let (_place, mut driven) = three_tabs("tab-menu");
    let outside = folder("tab-menu-outside", &[("other.txt", "other")]);
    driven.workspace.keys = Keys::Tree;
    let whole = [&closing[..], &beside, &of_its_file].concat();
    // Over its cross, which a right click does not press.
    assert_eq!(menu_at(&mut driven, 415.0, 10.0), Some(whole.clone()));
    assert_eq!(tabs(&driven), ["main.rs", "[one.rs]", "readme.md"]);
    assert_eq!(driven.workspace.keys, Keys::Text);
    // Its file moves to the trash, whatever the tree has chosen.
    driven.choose_in_tree("readme.md");
    assert_eq!(menu_at(&mut driven, 350.0, 10.0), Some(whole));
    driven.run(Command::MoveToTrash);
    assert_eq!(driven.platform.trashed.len(), 1);
    assert!(driven.platform.trashed[0].ends_with("one.rs"));
    // A file outside of the folder is not the tree's.
    driven.open(&outside, "other.txt");
    let foreign = [&closing[..], &beside, &[None, Some(Command::FileHistory)]].concat();
    assert_eq!(menu_at(&mut driven, 450.0, 10.0), Some(foreign));
    // Alone there are no others.
    driven.run(Command::CloseOtherTabs);
    assert_eq!(tabs(&driven), ["[other.txt]"]);
    assert_eq!(
        menu_at(&mut driven, 300.0, 10.0),
        Some(vec![
            Some(Command::CloseTab),
            None,
            Some(Command::OpenBeside),
            None,
            Some(Command::FileHistory)
        ])
    );
}

#[test]
fn the_keyboard_opens_the_menu_at_the_cursor() {
    let text = "    line\n".repeat(100);
    let place = folder("keyboard-menu", &[("a.txt", &text)]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.select("line");
    // The cursor stands behind the word in the first line.
    let expected = Some(((304.0 + 64.0, 28.0 + 16.0), TEXT_MENU.to_vec()));
    assert_eq!(menu_of_the_keys(&mut driven), expected);
    assert_eq!(driven.selected().1, "line");
    // Out of sight it comes back.
    driven.send(&turn(60.5, 600.0, 400.0));
    assert_eq!(menu_of_the_keys(&mut driven), expected);
    // The fields and the results have no menu.
    driven.run(Command::Find);
    assert_eq!(menu_of_the_keys(&mut driven), None);
    driven.key(Key::Escape);
    driven.run(Command::FindInFolder);
    assert_eq!(menu_of_the_keys(&mut driven), None);
    // The tree has its own, below the chosen row.
    driven.choose_in_tree("a.txt");
    let (at, commands) = menu_of_the_keys(&mut driven).expect("a menu");
    assert_eq!(at, (16.0, 32.0));
    assert_eq!(commands[0], Some(Command::NewFile));
}

#[test]
fn over_a_scroll_bar_and_beside_an_open_box_a_right_click_opens_nothing() {
    let text = "line\n".repeat(100);
    let place = folder("no-menu", &[("a.txt", &text)]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.workspace.keys = Keys::Tree;
    assert_eq!(menu_at(&mut driven, 994.0, 400.0), None, "a scroll bar");
    assert_eq!(driven.workspace.keys, Keys::Tree);
    // An open box closes, and nothing else happens.
    driven.run(Command::CommandPalette);
    assert_eq!(menu_at(&mut driven, 100.0, 24.0), None);
    assert!(driven.workspace.chooser.is_none());
    assert!(menu_at(&mut driven, 100.0, 24.0).is_some());
}

/// The places in the fields that show, from the top.
fn places_in_fields(driven: &Driven) -> Vec<(f32, f32)> {
    let whole = whole_window();
    let text = driven.workspace.text_area(&window());
    let is_text = |x: f32, y: f32| text.is_some_and(|(area, _)| contains(&area, x, y));
    let rows = (1..206_u16).map(|row| f32::from(row) * 4.0);
    let places = rows.flat_map(|y| (1..125_u16).map(move |column| (f32::from(column) * 8.0, y)));
    let in_field = |&(x, y): &(f32, f32)| {
        driven.workspace.pointer_shape(x, y, &whole) == PointerShape::Text && !is_text(x, y)
    };
    places.filter(in_field).collect()
}

#[test]
fn a_right_click_in_a_field_offers_what_one_in_the_text_does() {
    let place = three_files("field-menu");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    let before = driven.whole_text();
    // What opens fields, with what closes them again.
    let field = |driven: &mut Driven, opens: Command| {
        driven.run(opens);
        driven.typed("12 ab");
        let places = places_in_fields(driven);
        assert!(!places.is_empty(), "{opens:?}");
        for (x, y) in [
            places[0],
            places[places.len() / 2],
            places[places.len() - 1],
        ] {
            assert_eq!(
                menu_at(driven, x, y).as_deref(),
                Some(&TEXT_MENU[..5]),
                "{opens:?}"
            );
            // The commands of the menu work in the field, and a selection in
            // it stays.
            driven.run(Command::SelectAll);
            driven.typed("one two");
            driven.run(Command::SelectAll);
            assert!(menu_at(driven, x, y).is_some());
            driven.platform.clipboard = None;
            driven.run(Command::Cut);
            assert_eq!(
                driven.platform.clipboard.as_deref(),
                Some("one two"),
                "{opens:?}"
            );
            driven.run(Command::Paste);
            driven.key(Key::End);
            // Without one the caret goes where a click puts it, which leaves
            // that of a name where it is.
            assert!(menu_at(driven, x, y).is_some());
            let field = driven.workspace.field_of_the_keys().expect("a field");
            if (x, y) == places[0] && opens != Command::Rename {
                assert!(field.caret() <= 1, "{opens:?}: {}", field.caret());
            }
        }
        assert_eq!(driven.whole_text(), before, "{opens:?}");
    };
    for opens in [
        Command::Find,
        Command::Replace,
        Command::FindInFolder,
        Command::ReplaceInFolder,
        Command::CommandPalette,
        Command::Rename,
    ] {
        field(&mut driven, opens);
        driven.key(Key::Escape);
        driven.key(Key::Escape);
        driven.workspace.keys = Keys::Text;
    }
    // Another field gets the keys with the menu.
    driven.run(Command::Replace);
    let places = places_in_fields(&driven);
    let fields = [(places[0], "query"), (places[places.len() - 1], "text")];
    for ((x, y), text) in fields {
        assert!(menu_at(&mut driven, x, y).is_some());
        driven.run(Command::SelectAll);
        driven.typed(text);
    }
    for ((x, y), text) in fields {
        assert!(menu_at(&mut driven, x, y).is_some());
        driven.run(Command::SelectAll);
        driven.run(Command::Copy);
        assert_eq!(driven.platform.clipboard.as_deref(), Some(text));
    }
}

#[test]
fn the_menu_bar_marks_what_is_on() {
    const OPTIONS: [Command; 5] = [
        Command::ToggleMatchCase,
        Command::ToggleWholeWords,
        Command::ToggleRegex,
        Command::ToggleInSelection,
        Command::TogglePreserveCase,
    ];
    let place = three_files("menu-marks");
    let mut driven = Driven::new(&place);
    let is_on = |driven: &Driven, command: Command| driven.workspace.is_on(command);
    let marked = |driven: &Driven| -> Vec<Command> {
        let options = OPTIONS.into_iter();
        options.filter(|command| is_on(driven, *command)).collect()
    };
    // The tree shows, and without a text nothing is wrapped.
    assert!(is_on(&driven, Command::ToggleFileTree));
    assert!(!is_on(&driven, Command::ToggleWrapping));
    driven.run(Command::ToggleFileTree);
    assert!(!is_on(&driven, Command::ToggleFileTree));
    driven.open(&place, "readme.md");
    assert!(is_on(&driven, Command::ToggleWrapping));
    driven.run(Command::ToggleWrapping);
    assert!(!is_on(&driven, Command::ToggleWrapping));
    driven.open(&place, "src/main.rs");
    // The options are those of the search that would take the command.
    driven.run(Command::Replace);
    driven.typed("one");
    for option in OPTIONS {
        assert_eq!(marked(&driven), []);
        driven.workspace.set_search_note(None);
        if option == Command::ToggleInSelection {
            driven.run(Command::SelectAll);
            driven.typed("nothing");
            driven.select("let one");
        }
        driven.run(option);
        assert_eq!(marked(&driven), [option]);
        driven.run(option);
    }
    driven.run(Command::ToggleRegex);
    driven.run(Command::TogglePreserveCase);
    assert_eq!(marked(&driven), [OPTIONS[2], OPTIONS[4]]);
    driven.run(Command::Find);
    assert_eq!(marked(&driven), [OPTIONS[2]], "no row of Replace");
    driven.run(Command::SelectAll);
    driven.key(Key::Delete);
    driven.run(Command::FindInFolder);
    assert_eq!(marked(&driven), []);
    driven.run(Command::ToggleWholeWords);
    assert_eq!(marked(&driven), [OPTIONS[1]]);
    driven.run(Command::ReplaceInFolder);
    assert_eq!(marked(&driven), [OPTIONS[1]], "not that of the bar");
    driven.run(Command::TogglePreserveCase);
    assert_eq!(marked(&driven), [OPTIONS[1], OPTIONS[4]]);
    driven.key(Key::Escape);
    assert_eq!(marked(&driven), [OPTIONS[2]], "those of the bar again");
    driven.run(Command::Find);
    driven.key(Key::Escape);
    assert_eq!(marked(&driven), [], "no search is open");
    // What switches nothing has no mark.
    assert!(!is_on(&driven, Command::Save) && !is_on(&driven, Command::ExcludeMatch));
}

#[test]
fn the_menus_speak_the_language_of_the_window() {
    let (_place, mut driven) = three_tabs("german-menu");
    driven.workspace.language = Language::German;
    let names = |driven: &mut Driven, x: f32, y: f32| -> Vec<String> {
        driven.send(&Event::ContextMenu(Some((x, y))));
        let (entries, _) = driven.platform.menus.pop().expect("a menu");
        let name = |entry: &MenuEntry| match entry {
            MenuEntry::Command { name, .. } | MenuEntry::Menu(name, _) => Some(name.clone()),
            MenuEntry::Separator => None,
        };
        entries.iter().filter_map(name).collect()
    };
    let of_a_tab = names(&mut driven, 300.0, 10.0);
    assert_eq!(
        of_a_tab[..3],
        [
            "Tab schlie\u{DF}en",
            "Andere Tabs schlie\u{DF}en",
            "Alle Tabs schlie\u{DF}en"
        ]
    );
    let of_the_text = names(&mut driven, 600.0, 400.0);
    assert_eq!(
        of_the_text[3..],
        [
            "Alles auswählen",
            "Suchen …",
            "Ersetzen …",
            "Gehe zu Zeile …",
            "Zeilenumbruch umschalten",
            "Zoom",
            "Befehlspalette",
            "Einstellungen …"
        ]
    );
    let beside_the_tabs = names(&mut driven, 700.0, 10.0);
    assert_eq!(
        beside_the_tabs,
        [
            "Neue Datei",
            "Öffnen …",
            "Datei öffnen …",
            "Dateibaum ein-/ausblenden",
            "Zoom",
            "Befehlspalette",
            "Einstellungen …"
        ]
    );
}

/// Where nothing has a menu of its own, a right click opens that of the window.
#[test]
fn a_right_click_beside_everything_opens_the_menu_of_the_window() {
    let whole = |files: &[Command]| -> Commands {
        let files = files.iter().map(|command| Some(*command));
        files.chain(WINDOW_MENU).collect()
    };
    let with_a_tree = |files: &[Command]| -> Commands {
        let mut commands = whole(files);
        commands.insert(files.len() + 1, Some(Command::ToggleFileTree));
        commands
    };
    let files = [Command::NewFile, Command::Open, Command::OpenFile];
    let (_place, mut driven) = three_tabs("window-menu");
    let below = f32::from(u16::try_from(whole_window().height).expect("a small window")) - 4.0;
    // Beside the tabs and over the status bar; the keys stay where they are.
    driven.workspace.keys = Keys::Tree;
    for (x, y) in [(700.0, 10.0), (400.0, below), (40.0, below)] {
        assert_eq!(menu_at(&mut driven, x, y), Some(with_a_tree(&files)));
        assert_eq!(driven.workspace.keys, Keys::Tree);
    }
    // Over the bar about a file, between the fields and buttons of the search
    // bar, over the panel of the folder search, and over the page of the
    // settings.
    driven.workspace.tabs[2].doc_mut().outside = Some(Outside::Gone);
    assert_eq!(menu_at(&mut driven, 600.0, 36.0), Some(with_a_tree(&files)));
    driven.workspace.tabs[2].doc_mut().outside = None;
    driven.run(Command::Find);
    driven.typed("one");
    assert_eq!(menu_at(&mut driven, 700.0, 36.0), Some(with_a_tree(&files)));
    driven.typed("x");
    assert_eq!(driven.workspace.bar_text(Kind::Query), "onex");
    driven.run(Command::FindInFolder);
    assert_eq!(
        menu_at(&mut driven, 600.0, 790.0),
        Some(with_a_tree(&files))
    );
    assert!(driven.workspace.is_in(Lower::Search));
    driven.run(Command::Settings);
    assert_eq!(
        menu_at(&mut driven, 600.0, 200.0),
        Some(with_a_tree(&files))
    );
    // With a tab to open again, and on the page without a file.
    driven.run(Command::CloseAllTabs);
    let more = [&files[..], &[Command::ReopenClosedTab]].concat();
    assert_eq!(menu_at(&mut driven, 600.0, 200.0), Some(with_a_tree(&more)));
    let ((x, y), commands) = menu_of_the_keys(&mut driven).expect("a menu");
    assert_eq!(commands, with_a_tree(&more));
    let (page, _) = driven
        .workspace
        .area_below_bars(&driven.workspace.active_island(&window()));
    assert!(x > page.x && y > page.y && y < page.y + 40.0);
    // A window without a folder has no tree, and on macOS Open is for files,
    // too.
    let place = folder("window-menu-empty", &[]);
    let mut driven = empty_window(&place, Language::English);
    assert_eq!(menu_at(&mut driven, 600.0, 200.0), Some(whole(&files)));
    driven.platform.mac_keys = true;
    assert_eq!(menu_at(&mut driven, 600.0, 200.0), Some(whole(&files[..2])));
}

#[test]
fn a_menu_marks_what_is_on() {
    let on = |driven: &mut Driven, x: f32, y: f32| -> Vec<Command> {
        driven.send(&Event::ContextMenu(Some((x, y))));
        let (entries, _) = driven.platform.menus.pop().expect("a menu");
        let is_on = |entry: &MenuEntry| match entry {
            MenuEntry::Command { command, is_on, .. } => is_on.then_some(*command),
            MenuEntry::Separator | MenuEntry::Menu(..) => None,
        };
        entries.iter().filter_map(is_on).collect()
    };
    let (_place, mut driven) = three_tabs("marked-menu");
    // Markdown wraps, and code does not.
    assert_eq!(on(&mut driven, 600.0, 400.0), [Command::ToggleWrapping]);
    driven.run(Command::ToggleWrapping);
    assert_eq!(on(&mut driven, 600.0, 400.0), []);
    assert_eq!(on(&mut driven, 700.0, 10.0), [Command::ToggleFileTree]);
    driven.run(Command::ToggleFileTree);
    assert_eq!(on(&mut driven, 700.0, 10.0), []);
}

#[test]
fn a_menu_names_what_it_holds_in_a_line() {
    let (_place, mut driven) = three_tabs("line-menu");
    driven.send(&Event::ContextMenu(Some((600.0, 400.0))));
    let (entries, _) = driven.platform.menus.pop().expect("a menu");
    let line = MenuEntry::in_a_line(&entries);
    let end = "Toggle Word Wrap (on) | Zoom [Increase Font Size | Decrease Font Size | Reset Font Size] | - | \
               Command Palette | Settings\u{2026}";
    assert!(line.starts_with("Cut | Copy | Paste | - | Select All | - | Find\u{2026}"));
    assert!(line.ends_with(end), "{line}");
}

#[test]
fn close_other_tabs_stops_at_a_cancelled_question() {
    let (_place, mut driven) = three_tabs("close-others");
    driven.workspace.choose_tab(1);
    assert!(driven.run(Command::CloseOtherTabs));
    assert_eq!(tabs(&driven), ["[one.rs]"]);
    assert!(!driven.run(Command::CloseOtherTabs));
    // They come back one after the other.
    assert!(driven.run(Command::ReopenClosedTab));
    assert_eq!(tabs(&driven), ["one.rs", "[main.rs]"]);
    driven.run(Command::ReopenClosedTab);
    // A text without a file asks before it goes; the tabs behind it are
    // closed by then.
    let (_place, mut driven) = three_tabs("close-others-asks");
    driven.workspace.tabs[1].doc_mut().view.path = None;
    driven.workspace.tabs[1].doc_mut().view.modified = true;
    driven.workspace.choose_tab(0);
    driven.platform.choice = Some(SaveChoice::Cancel);
    assert!(driven.run(Command::CloseOtherTabs));
    assert_eq!(driven.workspace.tabs.len(), 2);
    assert_eq!(driven.workspace.tabs.active_index(), 1);
    // Those before it stay as well.
    let (_place, mut driven) = three_tabs("close-others-before");
    driven.workspace.tabs[1].doc_mut().view.path = None;
    driven.workspace.tabs[1].doc_mut().view.modified = true;
    driven.platform.choice = Some(SaveChoice::Cancel);
    driven.run(Command::CloseOtherTabs);
    assert_eq!(driven.workspace.tabs.len(), 3);
    // Agreed to, they go, and the one that was active stays so.
    driven.workspace.choose_tab(0);
    driven.platform.choice = Some(SaveChoice::Discard);
    assert!(driven.run(Command::CloseOtherTabs));
    assert_eq!(tabs(&driven), ["[main.rs]"]);
}

/// Presses the middle button at `x`, `y`; returns whether the window
/// changed.
fn middle(driven: &mut Driven, x: f32, y: f32) -> bool {
    driven.send(&Event::MiddlePress { x, y })
}

#[test]
fn the_middle_button_closes_the_tab_it_points_at() {
    let (_place, mut driven) = three_tabs("middle");
    // Beside the tabs, in the text and in the tree it does nothing.
    for (x, y) in [(528.0, 10.0), (600.0, 400.0), (300.0, 28.0), (100.0, 10.0)] {
        assert!(!middle(&mut driven, x, y), "{x} {y}");
    }
    assert_eq!(tabs(&driven).len(), 3);
    // Another tab goes without becoming active, and the tree keeps the keys.
    driven.workspace.keys = Keys::Tree;
    assert!(middle(&mut driven, 256.0, 0.0));
    assert_eq!(tabs(&driven), ["one.rs", "[readme.md]"]);
    assert_eq!(driven.workspace.keys, Keys::Tree);
    // The active one goes to the one used before.
    assert!(middle(&mut driven, 400.0, 27.0));
    assert_eq!(tabs(&driven), ["[one.rs]"]);
    // An open box only closes.
    driven.run(Command::CommandPalette);
    assert!(middle(&mut driven, 300.0, 10.0));
    assert!(driven.workspace.chooser.is_none());
    assert_eq!(tabs(&driven), ["[one.rs]"]);
    // The last one leaves the page of a window without a file.
    assert!(middle(&mut driven, 300.0, 10.0));
    assert!(driven.workspace.tabs.is_empty());
}

/// A window with twenty tabs of 88 pixels each, from `f10.txt` to `f29.txt`,
/// the last one active.
fn twenty_tabs(test: &str) -> (crate::testing::Place, Driven) {
    let names: Vec<String> = (10..30).map(|number| format!("f{number}.txt")).collect();
    let files: Vec<_> = names.iter().map(|name| (name.as_str(), "one")).collect();
    let place = folder(test, &files);
    let mut driven = Driven::new(&place);
    for name in &names {
        driven.open(&place, name);
    }
    driven.workspace.frame(&whole_window());
    (place, driven)
}

#[test]
fn a_tab_that_is_partly_out_of_sight_ends_at_the_tree() {
    let (_place, mut driven) = twenty_tabs("row-ends");
    driven.workspace.choose_tab(0);
    driven.workspace.frame(&whole_window());
    driven.send(&turn(3.0, 600.0, 10.0));
    let frame = driven.workspace.frame(&whole_window());
    assert_eq!(driven.workspace.tabs.row(Side::Left).scroll, 48.0);
    // The active one goes from 208 to 296, the tree to 256.
    let ground = window().palette().tab;
    let lines: Vec<_> = quads_of(&frame)
        .into_iter()
        .filter(|quad| quad.color == ground)
        .map(|quad| (quad.rect.x, quad.rect.width))
        .collect();
    assert_eq!(lines, [(256.0, 40.0)]);
    // Of its name `f10.txt`, from 216 on, the last two letters show.
    let name = |glyph: &&Glyph| glyph.baseline == 18.0 && glyph.x < 296.0;
    let shown = glyphs_of(&frame);
    let shown: String = shown
        .iter()
        .filter(name)
        .map(|glyph| glyph.character)
        .collect();
    assert_eq!(shown, "xt\u{D7}");
}

#[test]
fn the_active_tab_stays_in_sight_when_its_bar_gets_narrower() {
    let (_place, mut driven) = twenty_tabs("row-narrower");
    // The last tab ends with the bar, which begins at 256.
    let row = 20.0 * 88.0;
    assert_eq!(driven.workspace.tabs.row(Side::Left).scroll, row - 744.0);
    driven.drag((256.0, 400.0), (356.0, 400.0));
    driven.workspace.frame(&whole_window());
    assert_eq!(driven.workspace.tabs.row(Side::Left).scroll, row - 644.0);
    // The same with a smaller window; without another width the row stays
    // where the wheel leaves it.
    let mut narrow = window();
    narrow.width -= 100;
    driven.workspace.frame(&narrow);
    assert_eq!(driven.workspace.tabs.row(Side::Left).scroll, row - 544.0);
    driven.workspace.frame(&whole_window());
    driven.send(&turn(-100.0, 600.0, 10.0));
    driven.workspace.frame(&whole_window());
    assert_eq!(driven.workspace.tabs.row(Side::Left).scroll, 0.0);
}

#[test]
fn the_row_of_tabs_stays_when_another_tab_closes() {
    let (_place, mut driven) = twenty_tabs("row-stays");
    // The last one is active, the first ones show.
    driven.send(&turn(-100.0, 600.0, 10.0));
    driven.workspace.frame(&whole_window());
    assert_eq!(driven.workspace.tabs.row(Side::Left).scroll, 0.0);
    // Two of them close at the same place, by the middle button and by the
    // cross.
    assert!(middle(&mut driven, 350.0, 10.0));
    driven.workspace.frame(&whole_window());
    assert!(driven.mouse(PRESS, 425.0, 10.0));
    driven.mouse(MouseAction::Release, 425.0, 10.0);
    driven.workspace.frame(&whole_window());
    assert_eq!(driven.workspace.tabs.row(Side::Left).scroll, 0.0);
    let left = tabs(&driven);
    assert_eq!(left[..2], ["f10.txt", "f13.txt"]);
    assert_eq!(left.last().map(String::as_str), Some("[f29.txt]"));
    // The next active one shows, as ever.
    driven.run(Command::CloseTab);
    driven.workspace.frame(&whole_window());
    assert!(driven.workspace.tabs.row(Side::Left).scroll > 0.0);
}

/// How the session keeps the order of the tabs.
fn kept(driven: &Driven) -> Vec<String> {
    let record = driven.workspace.record(&driven.platform);
    let name = |path: &std::path::Path| path.file_name().map(|name| name.display().to_string());
    let tabs = record.tabs.iter();
    tabs.filter_map(|tab| name(&tab.path)).collect()
}

#[test]
fn a_dragged_tab_changes_places_with_what_it_passes() {
    let (_place, mut driven) = three_tabs("drag-tab");
    driven.workspace.keys = Keys::Tree;
    assert!(driven.mouse(PRESS, 300.0, 10.0));
    assert_eq!(tabs(&driven), ["[main.rs]", "one.rs", "readme.md"]);
    // The middle of the next tab is at 384, and the pointer has to pass it.
    for x in [300.0, 350.0, 384.0] {
        assert!(!driven.mouse(MouseAction::Drag, x, 10.0), "{x}");
    }
    assert!(driven.mouse(MouseAction::Drag, 385.0, 10.0));
    assert_eq!(tabs(&driven), ["one.rs", "[main.rs]", "readme.md"]);
    // One that it has passed is at 256 to 336 now, its middle at 296, and
    // however high the pointer is does not matter.
    for x in [385.0, 384.0, 330.0, 296.0] {
        assert!(!driven.mouse(MouseAction::Drag, x, 500.0), "{x}");
    }
    assert!(driven.mouse(MouseAction::Drag, 295.0, 500.0));
    assert_eq!(tabs(&driven), ["[main.rs]", "one.rs", "readme.md"]);
    // A quick move passes several at once.
    assert!(driven.mouse(MouseAction::Drag, 700.0, 10.0));
    assert_eq!(tabs(&driven), ["one.rs", "readme.md", "[main.rs]"]);
    assert_eq!(kept(&driven), ["one.rs", "readme.md", "main.rs"]);
    assert_eq!(driven.selected().0, "main.rs");
    assert!(!driven.mouse(MouseAction::Release, 700.0, 10.0));
    // Let go, it stays there.
    assert!(!driven.mouse(MouseAction::Drag, 260.0, 10.0));
    assert_eq!(kept(&driven), ["one.rs", "readme.md", "main.rs"]);
    // The text took nothing of the drag.
    assert_eq!(driven.selected().1, "");
    assert_eq!(driven.line(), 1);
}

#[test]
fn a_narrow_tab_does_not_jump_back_over_a_wide_one() {
    let wide = "a-name-that-is-much-longer.txt";
    let place = folder("drag-wide", &[("a.txt", "a"), (wide, "b")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.open(&place, wide);
    // They are 72 and 272 pixels wide: the middle of the wide one is at 464.
    driven.mouse(PRESS, 270.0, 10.0);
    assert!(!driven.mouse(MouseAction::Drag, 464.0, 10.0));
    assert!(driven.mouse(MouseAction::Drag, 465.0, 10.0));
    assert_eq!(tabs(&driven), [wide, "[a.txt]"]);
    // The pointer is over the wide one still, which stays.
    for x in [465.0, 466.0, 470.0, 392.0] {
        assert!(!driven.mouse(MouseAction::Drag, x, 10.0), "{x}");
    }
    assert!(driven.mouse(MouseAction::Drag, 391.0, 10.0));
    assert_eq!(tabs(&driven), ["[a.txt]", wide]);
}

#[test]
fn a_tab_held_beyond_the_end_of_the_row_goes_on_with_the_time() {
    let (_place, mut driven) = twenty_tabs("drag-beyond");
    driven.workspace.choose_tab(0);
    driven.workspace.frame(&whole_window());
    let place_of = |driven: &Driven| driven.workspace.tabs.active_index();
    // Of twenty tabs of 88 pixels 744 show.
    driven.mouse(PRESS, 300.0, 10.0);
    driven.platform.wake = None;
    assert!(driven.mouse(MouseAction::Drag, 1010.0, 10.0));
    let first = place_of(&driven);
    assert!((7..=9).contains(&first), "{first}");
    let wait = driven.platform.wake.expect("a wait for the next place");
    let pace = Duration::from_millis(300);
    assert!(wait <= pace && wait > pace / 2, "{wait:?}");
    // Moves out there do not put it off, and a tick before the time leaves
    // it where it is.
    let now = Instant::now();
    assert!(!driven.mouse(MouseAction::Drag, 1020.0, 400.0));
    assert!(!driven.workspace.drag_on(now, &window()));
    assert!(driven.workspace.drag_wait(now).expect("a wait") <= pace);
    // Then it goes on by one place each time, and shows.
    let mut now = now + pace;
    for step in 1..=3 {
        assert!(driven.workspace.drag_on(now, &window()));
        assert_eq!(place_of(&driven), first + step);
        assert!(!driven.workspace.drag_on(now, &window()));
        assert_eq!(driven.workspace.drag_wait(now), Some(pace));
        driven.workspace.frame(&whole_window());
        let (left, right) = driven
            .workspace
            .tab_edges(&driven.workspace.active_island(&window()))[first + step];
        let scrolled = driven.workspace.tabs.row(Side::Left).scroll;
        assert!(left >= scrolled && right <= scrolled + 744.0);
        now += pace;
    }
    // Back over the row it waits no more.
    driven.mouse(MouseAction::Drag, 950.0, 10.0);
    assert_eq!(driven.workspace.drag_wait(now), None);
    let there = place_of(&driven);
    assert!(!driven.workspace.drag_on(now + pace, &window()));
    assert_eq!(place_of(&driven), there);
    // At the end of the row it stops. The outermost pixel of the window
    // counts as beyond.
    driven.mouse(MouseAction::Drag, 999.0, 10.0);
    let mut now = Instant::now() + pace;
    while driven.workspace.drag_on(now, &window()) {
        now += pace;
    }
    assert_eq!(place_of(&driven), 19);
    assert_eq!(driven.workspace.drag_wait(now), None);
    // To the left, over the tree, it goes the same way.
    assert!(driven.mouse(MouseAction::Drag, 100.0, 10.0));
    let there = place_of(&driven);
    assert!(there > 0 && there < 19);
    let mut now = Instant::now() + pace;
    assert!(driven.workspace.drag_on(now, &window()));
    assert_eq!(place_of(&driven), there - 1);
    while driven.workspace.drag_on(now, &window()) || driven.workspace.drag_wait(now).is_some() {
        now += pace;
    }
    assert_eq!(place_of(&driven), 0);
    driven.workspace.frame(&whole_window());
    assert_eq!(driven.workspace.tabs.row(Side::Left).scroll, 0.0);
    driven.mouse(MouseAction::Release, 100.0, 10.0);
    assert!(!driven.workspace.drag_on(now + pace, &window()));
    // Every tab is still there, the others in their order.
    let names = (11..30).map(|number| format!("f{number}.txt"));
    let expected: Vec<String> = std::iter::once("[f10.txt]".into()).chain(names).collect();
    assert_eq!(tabs(&driven), expected);
}

#[test]
fn a_tab_goes_on_from_the_first_pixel_of_the_window() {
    let (_place, mut driven) = twenty_tabs("drag-first-pixel");
    driven.run(Command::ToggleFileTree);
    driven.workspace.frame(&whole_window());
    driven.mouse(PRESS, 960.0, 10.0);
    driven.mouse(MouseAction::Drag, 1.0, 10.0);
    assert_eq!(driven.workspace.drag_wait(Instant::now()), None);
    driven.mouse(MouseAction::Drag, 0.0, 10.0);
    assert!(driven.workspace.drag_wait(Instant::now()).is_some());
}

#[test]
fn what_holds_no_tab_moves_none() {
    let (_place, mut driven) = three_tabs("drag-none");
    // Its cross closes the tab, and the drag after it moves nothing.
    driven.mouse(PRESS, 335.0, 10.0);
    assert_eq!(tabs(&driven), ["one.rs", "[readme.md]"]);
    assert!(!driven.mouse(MouseAction::Drag, 500.0, 10.0));
    driven.mouse(MouseAction::Release, 500.0, 10.0);
    // Beside the tabs there is none.
    assert!(!driven.mouse(PRESS, 900.0, 10.0));
    assert!(!driven.mouse(MouseAction::Drag, 260.0, 10.0));
    driven.mouse(MouseAction::Release, 260.0, 10.0);
    assert_eq!(kept(&driven), ["one.rs", "readme.md"]);
    // One that closed in the hand does not take another with it.
    driven.mouse(PRESS, 270.0, 10.0);
    driven.run(Command::CloseTab);
    assert!(!driven.mouse(MouseAction::Drag, 1010.0, 10.0));
    let later = Instant::now() + Duration::from_secs(1);
    assert!(!driven.workspace.drag_on(later, &window()));
    driven.mouse(MouseAction::Release, 1010.0, 10.0);
    assert_eq!(tabs(&driven), ["[readme.md]"]);
}

#[test]
fn a_tab_in_the_hand_moves_though_another_becomes_active() {
    let (_place, mut driven) = three_tabs("drag-other");
    driven.mouse(PRESS, 270.0, 10.0);
    driven.run(Command::NextTab);
    assert_eq!(tabs(&driven), ["main.rs", "[one.rs]", "readme.md"]);
    assert!(driven.mouse(MouseAction::Drag, 390.0, 10.0));
    assert_eq!(tabs(&driven), ["[one.rs]", "main.rs", "readme.md"]);
    assert!(driven.mouse(MouseAction::Drag, 520.0, 10.0));
    assert_eq!(tabs(&driven), ["[one.rs]", "readme.md", "main.rs"]);
}
