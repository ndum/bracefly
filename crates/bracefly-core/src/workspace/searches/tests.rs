//! Tests of the remembered searches: what is remembered and when,
//! the list at the fields, and the last search after a restart.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use super::{FOLDERS, KEPT, Kind, LONGEST, Searches, note, of_folder};
use crate::testing::{Place, turn};
use crate::ui::{App, Command, Event, Key, Modifiers, MouseAction};
use crate::workspace::Workspace;
use crate::workspace::driven::{Driven, rows_of, three_files, whole_window, window};
use crate::workspace::editor::{Editor, start};
use crate::workspace::lower::Lower;

impl Driven {
    /// What the window's folder remembers of `kind`.
    fn remembered(&self, kind: Kind) -> Vec<String> {
        of_folder(
            &self.workspace.editor.borrow().searches,
            self.workspace.search_folder(),
        )
        .map(|searches| searches.texts(kind).to_vec())
        .unwrap_or_default()
    }

    /// The rows of the open list and the one chosen; `None` while it is
    /// closed.
    fn list(&mut self) -> Option<(Vec<String>, usize)> {
        let choice = self.workspace.recall.as_ref()?.choice;
        let frame = self.workspace.frame(&whole_window());
        Some((
            rows_of(frame.overlay.glyphs.iter()),
            choice.chosen - choice.first,
        ))
    }
}

/// A window with a file open and the queries "one", "fn" and "main" used in
/// that order.
fn with_queries(place: &Place) -> Driven {
    let mut driven = Driven::new(place);
    driven.open(place, "src/main.rs");
    for query in ["one", "fn", "main"] {
        driven.run(Command::Find);
        driven.run(Command::SelectAll);
        driven.search(query);
        driven.to_start();
    }
    assert_eq!(driven.remembered(Kind::Query), ["main", "fn", "one"]);
    driven
}

#[test]
fn a_text_stands_once_with_the_one_used_last_first() {
    let mut searches = Searches::default();
    for text in ["a", "b", "", "a", "c", "c"] {
        searches.add(Kind::Query, text);
    }
    assert_eq!(searches.queries, ["c", "a", "b"]);
    assert!(searches.replacements.is_empty() && searches.patterns.is_empty());
    let longest = "ä".repeat(LONGEST);
    searches.add(Kind::Query, &longest);
    assert_eq!(searches.queries[0], longest);
    searches.add(Kind::Query, &format!("{longest}b"));
    assert_eq!(searches.queries[0], longest);
    for number in 0..KEPT + 5 {
        searches.add(Kind::Patterns, &number.to_string());
    }
    assert_eq!(searches.patterns.len(), KEPT);
    assert_eq!(searches.patterns[0], (KEPT + 4).to_string());
    assert_eq!(searches.patterns[KEPT - 1], "5");
}

#[test]
fn each_folder_has_its_searches_and_the_last_one_comes_first() {
    let mut all = Vec::new();
    let add = |all: &mut Vec<Searches>, folder: Option<&str>, text: &str| {
        note(all, folder.map(Path::new), |searches| {
            searches.add(Kind::Query, text);
        })
    };
    assert!(add(&mut all, Some("C:/One"), "a"));
    assert!(add(&mut all, None, "b"));
    // The same folder in other letters.
    assert!(add(&mut all, Some("c:/one"), "c"));
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].queries, ["c", "a"]);
    assert_eq!(of_folder(&all, None).expect("searches").queries, ["b"]);
    assert!(of_folder(&all, Some(Path::new("c:/two"))).is_none());
    // Nothing new, nothing to write.
    assert!(!add(&mut all, Some("C:/One"), "c"));
    for number in 0..FOLDERS {
        add(&mut all, Some(&number.to_string()), "a");
    }
    assert_eq!(all.len(), FOLDERS);
    assert!(of_folder(&all, None).is_none());
}

#[test]
fn a_query_is_remembered_once_it_is_used() {
    let place = three_files("used");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    driven.run(Command::Find);
    driven.typed("one");
    assert!(driven.remembered(Kind::Query).is_empty());
    driven.key(Key::Enter);
    assert_eq!(driven.remembered(Kind::Query), ["one"]);
    // Closing the bar uses what stands there.
    driven.run(Command::SelectAll);
    driven.typed("fn");
    driven.key(Key::Escape);
    assert_eq!(driven.remembered(Kind::Query), ["fn", "one"]);
    // So does F3 without the bar, also for another query of the window.
    driven.workspace.search.set_query("main");
    driven.run(Command::FindNext);
    assert_eq!(driven.remembered(Kind::Query), ["main", "fn", "one"]);
    // The folder search has the same queries.
    driven.run(Command::FindInFolder);
    driven.run(Command::SelectAll);
    driven.search("let");
    driven.key(Key::Tab);
    driven.search("*.rs");
    assert_eq!(driven.remembered(Kind::Query), ["let", "main", "fn", "one"]);
    assert_eq!(driven.remembered(Kind::Patterns), ["*.rs"]);
    driven.run(Command::SelectAll);
    driven.typed("src/");
    driven.key(Key::Escape);
    assert_eq!(driven.remembered(Kind::Patterns), ["src/", "*.rs"]);
}

#[test]
fn a_query_that_was_only_typed_is_remembered_when_its_tab_or_window_closes() {
    let place = three_files("typed");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/one.rs");
    driven.open(&place, "src/main.rs");
    driven.run(Command::Find);
    driven.typed("fn");
    driven.run(Command::CloseTab);
    assert_eq!(driven.remembered(Kind::Query), ["fn"]);
    // The bar stays open in a tab that is not the active one.
    driven.run(Command::Replace);
    driven.typed("main");
    driven.key(Key::Tab);
    driven.typed("start");
    driven.open(&place, "readme.md");
    assert_eq!(driven.remembered(Kind::Query), ["fn"]);
    driven.workspace.closed(&mut driven.platform);
    assert_eq!(driven.remembered(Kind::Query), ["main", "fn"]);
    assert_eq!(driven.remembered(Kind::Replacement), ["start"]);
}

#[test]
fn a_folder_opened_with_a_separator_at_its_end_is_the_same_folder() {
    let place = three_files("separator");
    let first = with_queries(&place);
    let editor = Rc::clone(&first.workspace.editor);
    let mut path = place.0.clone().into_os_string();
    path.push(std::path::MAIN_SEPARATOR_STR);
    let mut second = Driven::of(Workspace::with_editor(editor));
    second.workspace.open_folder(path.as_ref());
    assert_eq!(second.remembered(Kind::Query), ["main", "fn", "one"]);
    let root = second.workspace.tree.as_ref().map(|tree| tree.root.clone());
    let shown = root.map(|root| root.display().to_string());
    assert_eq!(shown, Some(place.0.display().to_string()));
}

#[test]
fn a_replacement_is_remembered_by_replacing_and_by_closing() {
    let place = three_files("replacement");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    driven.run(Command::Replace);
    driven.typed("one");
    driven.key(Key::Tab);
    driven.typed("two");
    driven.run(Command::ExcludeMatch);
    assert_eq!(driven.remembered(Kind::Query), ["one"]);
    assert!(driven.remembered(Kind::Replacement).is_empty());
    driven.run(Command::ReplaceAll);
    assert_eq!(driven.remembered(Kind::Replacement), ["two"]);
    driven.run(Command::SelectAll);
    driven.typed("three");
    driven.run(Command::TogglePreserveCase);
    driven.key(Key::Escape);
    assert_eq!(driven.remembered(Kind::Replacement), ["three", "two"]);
    assert!(driven.workspace.editor.borrow().searches[0].preserve_case);
    // Its list belongs to the field of the replacement.
    driven.run(Command::Replace);
    let query = driven.workspace.bar_text(Kind::Query);
    driven.key(Key::Tab);
    driven.alt_down();
    assert_eq!(
        driven.list(),
        Some((vec!["three".to_owned(), "two".to_owned()], 1))
    );
    driven.key(Key::Enter);
    assert_eq!(driven.workspace.bar_text(Kind::Replacement), "two");
    assert_eq!(driven.workspace.bar_text(Kind::Query), query);
}

#[test]
fn alt_down_lists_the_queries_and_enter_searches_for_one() {
    let place = three_files("list");
    let mut driven = with_queries(&place);
    driven.run(Command::Find);
    assert!(driven.alt_down());
    // The field has the first one already; the list starts at the next.
    let names = |names: [&str; 3]| names.map(str::to_owned).to_vec();
    assert_eq!(driven.list(), Some((names(["main", "fn", "one"]), 1)));
    // Up and Down choose there and leave the text alone.
    let before = driven.selected();
    driven.key(Key::Down);
    driven.key(Key::Down);
    assert_eq!(driven.list(), Some((names(["main", "fn", "one"]), 2)));
    assert_eq!(driven.selected(), before);
    driven.key(Key::Enter);
    assert_eq!(driven.list(), None);
    assert_eq!(driven.workspace.bar_text(Kind::Query), "one");
    assert_eq!(driven.selected().1, "one");
    // The field has the keys, all of its text selected.
    driven.typed("let");
    assert_eq!(driven.workspace.bar_text(Kind::Query), "let");
    // Escape and Alt+Down close only the list.
    for close in [Driven::alt_down, |driven: &mut Driven| {
        driven.key(Key::Escape)
    }] {
        driven.alt_down();
        assert!(driven.list().is_some());
        assert!(close(&mut driven));
        assert!(driven.list().is_none());
        assert_eq!(driven.workspace.bar_text(Kind::Query), "let");
        assert!(driven.workspace.bar_field(Kind::Query, &window()).is_some());
    }
    // Typing closes it and goes on in the field, and so does a command.
    driven.alt_down();
    driven.typed("x");
    assert!(driven.list().is_none());
    assert_eq!(driven.workspace.bar_text(Kind::Query), "letx");
    driven.alt_down();
    driven.run(Command::ToggleMatchCase);
    assert!(driven.list().is_none());
    assert!(driven.workspace.search.options_mut().case);
}

#[test]
fn on_macos_the_key_comes_as_shrink_selection() {
    let place = three_files("mac");
    let mut driven = with_queries(&place);
    driven.run(Command::Find);
    // Elsewhere the command waits for the text.
    assert!(!driven.run(Command::ShrinkSelection));
    assert!(driven.list().is_none());
    driven.platform.mac_keys = true;
    assert!(driven.run(Command::ShrinkSelection));
    assert!(driven.list().is_some());
    driven.run(Command::ScrollPageDown);
    assert_eq!(driven.list().expect("the list").1, 2);
    assert!(driven.run(Command::ShrinkSelection));
    assert!(driven.list().is_none());
    driven.run(Command::FindInFolder);
    assert!(driven.run(Command::ShrinkSelection));
    assert!(driven.list().is_some());
}

#[test]
fn the_button_opens_the_list_and_a_click_takes_a_text() {
    let place = three_files("button");
    let mut driven = with_queries(&place);
    driven.run(Command::Find);
    let (field, button) = driven
        .workspace
        .bar_field(Kind::Query, &window())
        .expect("a field");
    let (x, y) = (button.x + 4.0, button.y + 4.0);
    driven.click(x, y);
    assert!(driven.list().is_some());
    // The list starts right below the field, as wide as it.
    let (places, _) = driven.workspace.recall_places(&window()).expect("places");
    assert_eq!(
        (places.left, places.top, places.width, places.rows),
        (field.x, field.y + field.height, field.width, 3)
    );
    // The button closes it again.
    driven.click(x, y);
    assert!(driven.list().is_none());
    driven.click(x, y);
    driven.click(places.left + 20.0, places.row_top(2, &window()) + 4.0);
    assert!(driven.list().is_none());
    assert_eq!(driven.workspace.bar_text(Kind::Query), "one");
    assert_eq!(driven.selected().1, "one");
    // A click elsewhere closes it and does what it does.
    driven.click(x, y);
    driven.click(600.0, 300.0);
    assert!(driven.list().is_none());
    assert_eq!(driven.selected().1, "");
    // The button of a field without the keys gives them to it.
    driven.click(x, y);
    assert!(driven.list().is_some());
    driven.key(Key::Escape);
    driven.typed("main");
    assert_eq!(driven.workspace.bar_text(Kind::Query), "main");
}

#[test]
fn the_list_in_the_panel_searches_at_once_and_knows_the_patterns() {
    let place = three_files("panel-list");
    let mut driven = with_queries(&place);
    driven.run(Command::FindInFolder);
    driven.key(Key::Tab);
    driven.alt_down();
    // Nothing yet: the list says so, and Enter only closes it.
    assert_eq!(
        driven.list(),
        Some((vec!["No recent entries".to_owned()], 0))
    );
    driven.key(Key::Enter);
    assert!(driven.list().is_none());
    driven.search("*.md");
    driven.run(Command::SelectAll);
    driven.search("*.rs");
    driven.alt_down();
    driven.key(Key::Enter);
    assert_eq!(driven.workspace.panel_text(Kind::Patterns), "*.md");
    driven.key(Key::Tab);
    driven.alt_down();
    driven.key(Key::Down);
    driven.key(Key::Enter);
    assert_eq!(driven.workspace.panel_text(Kind::Query), "one");
    assert!(driven.workspace.is_in(Lower::Search));
    // The search ran: Enter opens its first result.
    driven.key(Key::Enter);
    assert_eq!(
        driven.selected(),
        ("readme.md".to_owned(), "one".to_owned())
    );
}

#[test]
fn the_buttons_of_the_panel_open_the_list_of_their_field() {
    let place = three_files("panel-button");
    let mut driven = with_queries(&place);
    driven.run(Command::FindInFolder);
    for (kind, rows) in [(Kind::Query, 3), (Kind::Patterns, 1)] {
        let (_, button) = driven
            .workspace
            .panel_field(kind, &window())
            .expect("a field");
        let (x, y) = (button.x + 4.0, button.y + 4.0);
        driven.click(x, y);
        assert_eq!(driven.list().expect("the list").0.len(), rows);
        driven.click(x, y);
        assert!(driven.list().is_none());
    }
}

#[test]
fn a_long_list_scrolls_and_keeps_to_the_window() {
    let place = three_files("long");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    for number in 0..30 {
        note(
            &mut driven.workspace.editor.borrow_mut().searches,
            Some(&place.0),
            |searches| searches.add(Kind::Query, &format!("a\nquery {number}")),
        );
    }
    driven.run(Command::Find);
    driven.alt_down();
    // The last query came back, so the one before it is chosen.
    let (rows, chosen) = driven.list().expect("the list");
    assert_eq!((rows.len(), chosen), (crate::workspace::overlay::ROWS, 1));
    // A line feed shows as a sign.
    assert_eq!(rows[0], "a\u{23CE}query 29");
    driven.key(Key::Up);
    driven.key(Key::PageDown);
    driven.key(Key::PageDown);
    let (rows, chosen) = driven.list().expect("the list");
    assert_eq!(
        (rows[crate::workspace::overlay::ROWS - 1].as_str(), chosen),
        ("a\u{23CE}query 7", 11)
    );
    // The wheel over the list scrolls it, elsewhere the text.
    let (places, _) = driven.workspace.recall_places(&window()).expect("places");
    driven.send(&turn(-3.0, places.left + 5.0, places.top + 20.0));
    let first = driven
        .workspace
        .recall
        .as_ref()
        .expect("the list")
        .choice
        .first;
    assert_eq!(first, 8);
    driven.send(&turn(3.0, 600.0, 400.0));
    assert!(driven.list().is_some());
    driven.key(Key::Enter);
    assert_eq!(driven.workspace.bar_text(Kind::Query), "a\nquery 7");
    // The panel is at the bottom: its list opens upwards where the rows
    // below do not suffice.
    driven.run(Command::FindInFolder);
    driven.alt_down();
    let small = crate::frame::Viewport {
        height: 300,
        ..window()
    };
    let (places, _) = driven.workspace.recall_places(&small).expect("places");
    let (field, _) = driven
        .workspace
        .panel_field(Kind::Query, &small)
        .expect("a field");
    assert!((places.top + places.height - field.y).abs() < 0.5);
    assert!(places.top >= 0.0 && places.rows >= 5);
}

#[test]
fn the_last_page_of_the_list_stays_full() {
    let place = three_files("full");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    for number in 0..30 {
        note(
            &mut driven.workspace.editor.borrow_mut().searches,
            Some(&place.0),
            |searches| searches.add(Kind::Query, &format!("query {number}")),
        );
    }
    driven.run(Command::Find);
    driven.alt_down();
    // To the end in a low window, which then becomes higher.
    let low = crate::frame::Viewport {
        height: 130,
        ..window()
    };
    for _ in 0..30 {
        let down = Event::Key {
            key: Key::PageDown,
            modifiers: Modifiers::default(),
        };
        driven.workspace.handle(&down, &low, &mut driven.platform);
    }
    let glyphs = driven.workspace.frame(&whole_window()).overlay.glyphs;
    let rows = rows_of(glyphs.iter());
    assert_eq!(rows.len(), crate::workspace::overlay::ROWS, "{rows:?}");
    assert_eq!(rows[crate::workspace::overlay::ROWS - 1], "query 0");
    // A click takes the row that shows there.
    let (places, _) = driven.workspace.recall_places(&window()).expect("places");
    driven.click(places.left + 20.0, places.row_top(2, &window()) + 4.0);
    assert_eq!(driven.workspace.bar_text(Kind::Query), rows[2]);
}

#[test]
fn a_double_click_on_a_text_of_the_list_counts_once() {
    let place = three_files("double");
    let mut driven = with_queries(&place);
    driven.run(Command::Find);
    driven.alt_down();
    let (places, _) = driven.workspace.recall_places(&window()).expect("places");
    // The list hangs over the text, whose words a double click selects.
    let (x, y) = (places.left + 20.0, places.row_top(2, &window()) + 4.0);
    let mut state = Vec::new();
    for clicks in [1, 2] {
        for action in [MouseAction::Press { clicks }, MouseAction::Release] {
            let modifiers = Modifiers::default();
            driven.send(&Event::Mouse {
                action,
                x,
                y,
                modifiers,
            });
        }
        assert!(driven.workspace.recall.is_none());
        state.push((driven.selected(), driven.line()));
    }
    assert_eq!(state[0], state[1]);
}

#[test]
fn the_list_goes_with_its_field() {
    let place = three_files("gone-field");
    let mut driven = with_queries(&place);
    driven.run(Command::Find);
    driven.alt_down();
    // The bar closes by its cross, without a key.
    driven.workspace.tabs.active_mut().expect("a tab").bar = None;
    assert!(driven.workspace.recall_places(&window()).is_none());
    assert!(
        driven
            .workspace
            .frame(&whole_window())
            .overlay
            .glyphs
            .is_empty()
    );
    driven.typed("x");
    assert!(driven.workspace.recall.is_none());
    let view = driven.workspace.active_view().expect("a tab");
    assert!(view.text.to_string().contains('x'));
}

#[test]
fn the_last_search_of_the_folder_comes_back_after_a_restart() {
    let place = three_files("restart");
    let session = place.0.join("session.toml");
    {
        let editor = Rc::new(RefCell::new(Editor::new(Some(session.clone()))));
        let mut driven = Driven::of(Workspace::with_editor(editor));
        driven.workspace.open_folder(&place.0);
        driven.open(&place, "src/main.rs");
        driven.run(Command::Find);
        driven.run(Command::ToggleMatchCase);
        driven.run(Command::ToggleRegex);
        // The query is only typed; the window closes with the bar open.
        driven.typed("on.");
        driven.workspace.closed(&mut driven.platform);
    }
    let started = start(Some(session.clone()), None, &[], |_| None);
    let (workspace, _) = started.windows.into_iter().next_back().expect("a window");
    let mut driven = Driven::of(workspace);
    assert_eq!(driven.remembered(Kind::Query), ["on."]);
    // F3 goes on with it before anything is typed.
    driven.to_start();
    driven.run(Command::FindNext);
    assert_eq!(driven.selected().1, "one");
    let (query, options) = driven.workspace.search.query();
    assert!(options.case && options.regex && !options.words);
    assert_eq!(query, "on.");
    // So does the folder search in another window with the folder.
    let beside = || Driven::of(Workspace::with_editor(Rc::clone(&driven.workspace.editor)));
    let mut other = beside();
    other.workspace.open_folder(&place.0);
    other.run(Command::FindInFolder);
    assert_eq!(other.workspace.panel_text(Kind::Query), "on.");
    // A window that searched already keeps its query when a folder opens.
    let mut third = beside();
    third.workspace.search.set_query("mine");
    third.workspace.open_folder(&place.0);
    third.run(Command::FindInFolder);
    assert_eq!(third.workspace.panel_text(Kind::Query), "mine");
}

#[test]
fn quit_keeps_the_searches_of_every_window() {
    let place = three_files("quit");
    let session = place.0.join("session.toml");
    let editor = Rc::new(RefCell::new(Editor::new(Some(session.clone()))));
    let mut windows = [(); 2].map(|()| Driven::of(Workspace::with_editor(Rc::clone(&editor))));
    windows[0].workspace.open_folder(&place.0);
    windows[0].open(&place, "src/main.rs");
    windows[0].run(Command::Find);
    windows[0].typed("first");
    windows[1].workspace.open_folder(&place.0.join("src"));
    windows[1].run(Command::FindInFolder);
    windows[1].typed("second");
    windows[1].run(Command::Quit);
    for window in &mut windows {
        window.workspace.closed(&mut window.platform);
    }
    let text = std::fs::read_to_string(&session).expect("the session");
    assert!(text.contains("\"first\"") && text.contains("\"second\""));
}
