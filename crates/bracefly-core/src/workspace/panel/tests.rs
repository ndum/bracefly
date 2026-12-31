//! Tests of the folder search in its panel: searching from the
//! panel's fields, the list of the results, opening them, the folder of the
//! tree, unsaved texts and the clicks.

use std::sync::Arc;
use std::time::Instant;

use super::Focus;
use super::draw::Places;
use super::results::{Results, Row};
use crate::folder_search::{FileMatches, LIMIT, Line, Portion, Query, Reason, Run, Skipped};
use crate::frame::{Frame, Viewport};
use crate::near::Followed;
use crate::testing::{Random, TestPlatform, glyphs_of, quads_of, turn, viewport};
use crate::ui::{App, Command, Event, Key, Language, MenuEntry, Modifiers, MouseAction};
use crate::workspace::driven::{Driven, folder, rows_of, three_files, whole_window, window};
use crate::workspace::lower::Lower;
use crate::workspace::searches::Kind;
use crate::workspace::{Keys, Workspace};

impl Workspace {
    /// Whether the query of the panel is a pattern.
    pub(in crate::workspace) const fn panel_uses_regex(&self) -> bool {
        self.panel.options.regex
    }
}

impl Driven {
    /// The line below the fields of the panel.
    pub(in crate::workspace) fn status(&self) -> String {
        self.workspace.panel_status().0
    }

    pub(super) fn places(&self) -> Places {
        self.workspace.panel_places(&window()).expect("a panel")
    }

    /// Clicks at `(x, y)` of the panel.
    pub(super) fn click_panel(&mut self, x: f32, y: f32) {
        let left = self.workspace.tree_width(&window());
        let top = self.places().top;
        self.click(left + x, top + y);
    }

    /// Clicks on the row `shown` of the list, counted from the first shown.
    fn click_row(&mut self, shown: usize) {
        let places = self.places();
        let mut y = 0.0;
        while places.row_at(y, &window()) != Some(shown) {
            y += 4.0;
        }
        self.click_panel(200.0, y + 2.0);
    }

    /// The rows of the list as text.
    pub(in crate::workspace) fn rows(&self) -> Vec<String> {
        let results = &self.workspace.panel.results;
        (0..results.len())
            .map(|index| match results.row(index).expect("a row") {
                Row::File(file) => results.file(file).path.clone(),
                Row::Line { file, line } => {
                    let line = &results.file(file).lines[line];
                    format!("{}: {}", line.number + 1, line.shown)
                }
                Row::NotSearched => "not searched".to_owned(),
                Row::Skipped(skipped) => results.skipped[skipped].path.clone(),
            })
            .collect()
    }

    /// Everything the panel shows as text, row by row.
    pub(super) fn shown(&mut self) -> Vec<String> {
        let left = self.workspace.tree_width(&window());
        let top = self.places().top;
        let frame = self.workspace.frame(&whole_window());
        rows_of(
            glyphs_of(&frame)
                .iter()
                .filter(|glyph| glyph.x >= left && glyph.baseline >= top),
        )
    }
}

#[test]
fn the_search_starts_after_the_typing_and_lists_lines_by_file() {
    let place = three_files("typing");
    let mut driven = Driven::new(&place);
    assert!(driven.run(Command::FindInFolder));
    assert!(driven.workspace.is_in(Lower::Search));
    driven.typed("one");
    // The search waits for the end of the typing.
    assert!(driven.rows().is_empty());
    let wait = driven.platform.wake.expect("a wake");
    assert!(wait <= super::PAUSE && !wait.is_zero());
    driven.workspace.panel.due = Some(Instant::now());
    assert!(driven.send(&Event::Tick));
    assert_eq!(
        driven.rows(),
        [
            "src/main.rs",
            "2: let one = 1;",
            "3: one();",
            "src/one.rs",
            "1: // one and One",
            "2: fn one() {}",
            "readme.md",
            "2: The one.",
        ]
    );
    let shown = driven.shown();
    assert!(shown[0].contains("one") && shown[0].contains("Cc W .*"));
    assert!(shown[1].starts_with("6 matches in 3 files"));
    assert_eq!(shown[2], "main.rs 2 src");
    assert_eq!(shown[3], "2 let one = 1;");
}

#[test]
fn enter_opens_the_chosen_result_and_find_next_goes_on_from_it() {
    let place = three_files("enter");
    let mut driven = Driven::new(&place);
    driven.run(Command::FindInFolder);
    driven.search("one");
    // The first line is chosen; Enter opens it at its match.
    driven.key(Key::Enter);
    assert_eq!(driven.selected(), ("main.rs".to_owned(), "one".to_owned()));
    assert_eq!((driven.line(), driven.workspace.keys), (2, Keys::Text));
    // The search in the file has the query: F3 goes to the next match.
    driven.run(Command::FindNext);
    assert_eq!(driven.line(), 3);
    // The results go on with Next Result, over the ends of the files.
    let mut places = Vec::new();
    while driven.run(Command::NextResult) {
        places.push((driven.selected().0, driven.line()));
    }
    let expected = [
        ("main.rs", 3),
        ("one.rs", 1),
        ("one.rs", 2),
        ("readme.md", 2),
    ];
    assert_eq!(places, expected.map(|(name, line)| (name.to_owned(), line)));
    driven.run(Command::PreviousResult);
    assert_eq!((driven.selected().0.as_str(), driven.line()), ("one.rs", 2));
}

#[test]
fn next_result_opens_the_chosen_one_first_and_goes_on_after_escape() {
    let place = three_files("next");
    let mut driven = Driven::new(&place);
    // Without results there is nothing to go to.
    assert!(!driven.run(Command::NextResult));
    driven.run(Command::FindInFolder);
    driven.search("one");
    driven.key(Key::Down);
    driven.key(Key::Escape);
    assert!(driven.workspace.panel_places(&window()).is_none());
    assert_eq!(driven.workspace.keys, Keys::Text);
    driven.run(Command::NextResult);
    assert_eq!(driven.line(), 3);
    driven.run(Command::NextResult);
    assert_eq!((driven.selected().0.as_str(), driven.line()), ("one.rs", 1));
    // Escape in the text leaves an open panel alone.
    driven.run(Command::FindInFolder);
    driven.workspace.keys = Keys::Text;
    driven.key(Key::Escape);
    assert!(driven.workspace.panel_places(&window()).is_some());
}

#[test]
fn the_arrows_choose_lines_and_the_heading_stays_at_the_top() {
    let text = "one\n".repeat(60);
    let place = folder("arrows", &[("a.txt", &text), ("b.txt", "one\n")]);
    let mut driven = Driven::new(&place);
    driven.run(Command::FindInFolder);
    driven.search("one");
    let rows = driven.places().rows;
    assert!(rows >= 5);
    assert!(!driven.key(Key::Up));
    for _ in 1..60 {
        assert!(driven.key(Key::Down));
    }
    let results = &driven.workspace.panel.results;
    assert_eq!((results.chosen, results.first), (Some(60), 61 - rows));
    // The row at the top is the file's heading, though lines are scrolled
    // past it.
    let shown = driven.shown();
    assert_eq!(shown[2], "a.txt 60");
    assert_eq!(shown.last().map(String::as_str), Some("60 one"));
    // Over the next heading to the next file, where the list ends.
    assert!(driven.key(Key::Down));
    assert_eq!(driven.workspace.panel.results.chosen, Some(62));
    assert!(!driven.key(Key::Down));
    assert!(driven.key(Key::Up));
    assert_eq!(driven.workspace.panel.results.chosen, Some(60));
    // Page Up as far as the first line, whose heading shows above it.
    while driven.key(Key::PageUp) {}
    let results = &driven.workspace.panel.results;
    assert_eq!((results.chosen, results.first), (Some(1), 0));
}

#[test]
fn the_folder_chosen_in_the_tree_is_where_the_search_stays() {
    let place = three_files("tree");
    let mut driven = Driven::new(&place);
    driven.choose_in_tree("src");
    driven.run(Command::FindInFolder);
    assert_eq!(driven.workspace.panel.patterns.text(), "/src/");
    driven.search("one");
    assert_eq!(driven.workspace.panel.results.file_count(), 2);
    // Another folder takes its place, and the other entries stay.
    driven.workspace.panel.patterns.set("/src/, *.md");
    driven.workspace.stay_in("lib");
    assert_eq!(driven.workspace.panel.patterns.text(), "/lib/, *.md");
    // The window's folder needs no entry.
    let tree = driven.workspace.tree.as_mut().expect("a tree");
    tree.choose(0, 20);
    driven.workspace.keys = Keys::Tree;
    driven.run(Command::FindInFolder);
    assert_eq!(driven.workspace.panel.patterns.text(), "*.md");
    assert_eq!(driven.workspace.panel.results.file_count(), 1);
    // The search from a file changes nothing.
    driven.choose_in_tree("readme.md");
    driven.workspace.panel.patterns.set("/src/");
    driven.run(Command::FindInFolder);
    assert_eq!(driven.workspace.panel.patterns.text(), "/src/");
}

#[test]
fn the_tree_offers_the_search_in_its_folders() {
    let place = three_files("menu");
    let mut driven = Driven::new(&place);
    let offered = |driven: &mut Driven, name: &str| {
        driven.choose_in_tree(name);
        driven.send(&Event::ContextMenu(None));
        let (entries, _) = driven.platform.menus.pop().expect("a menu");
        entries.iter().any(|entry| {
            matches!(
                entry,
                MenuEntry::Command {
                    command: Command::FindInFolder,
                    ..
                }
            )
        })
    };
    assert!(offered(&mut driven, "src"));
    assert!(!offered(&mut driven, "readme.md"));
}

#[test]
fn a_selection_becomes_the_query() {
    let place = three_files("selection");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    driven.select("one()");
    driven.run(Command::FindInFolder);
    assert_eq!(driven.workspace.panel.query.text(), "one()");
    assert_eq!(driven.workspace.panel.results.matches, 2);
    // With Regex on it is escaped, so that it finds itself.
    driven.run(Command::ToggleRegex);
    assert_eq!(driven.workspace.panel.results.matches, 6);
    driven.workspace.keys = Keys::Text;
    driven.run(Command::FindInFolder);
    assert_eq!(driven.workspace.panel.query.text(), "one\\(\\)");
    assert_eq!(driven.workspace.panel.results.matches, 2);
    // A match of the search in the file gives its query, not its text.
    driven.workspace.keys = Keys::Text;
    driven.workspace.search.options_mut().regex = true;
    driven.run(Command::Find);
    driven.run(Command::SelectAll);
    driven.typed("on.");
    driven.run(Command::FindInFolder);
    assert_eq!(driven.workspace.panel.query.text(), "on.");
    assert_eq!(driven.workspace.panel.results.matches, 6);
    // Without a selection the last query stays.
    driven.to_start();
    driven.workspace.keys = Keys::Text;
    driven.run(Command::FindInFolder);
    assert_eq!(driven.workspace.panel.query.text(), "on.");
    // It stays after a result was opened too, though the text of its match
    // is selected and no bar is open.
    driven.workspace.tabs.active_mut().expect("a tab").bar = None;
    driven.key(Key::Enter);
    assert_eq!(driven.workspace.keys, Keys::Text);
    assert_eq!(driven.selected().1, "one");
    driven.run(Command::FindInFolder);
    assert_eq!(driven.workspace.panel.query.text(), "on.");
    assert!(driven.workspace.panel.options.regex);
}

#[test]
fn the_first_query_comes_with_the_options_of_the_search_in_the_file() {
    let place = three_files("options");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/one.rs");
    driven.run(Command::Find);
    driven.run(Command::ToggleMatchCase);
    driven.typed("fn");
    driven.key(Key::Escape);
    driven.select("One");
    driven.run(Command::FindInFolder);
    assert_eq!(driven.workspace.panel.query.text(), "One");
    assert_eq!(driven.workspace.panel.results.matches, 1);
    // Later ones keep the options that the panel has by then.
    driven.run(Command::ToggleMatchCase);
    driven.workspace.keys = Keys::Text;
    driven.select("one");
    driven.run(Command::FindInFolder);
    assert_eq!(driven.workspace.panel.results.matches, 6);
}

#[test]
fn unsaved_texts_are_searched_and_changed_texts_are_followed() {
    let place = three_files("unsaved");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/one.rs");
    driven.typed("// one more\n");
    driven.send(&Event::Key {
        key: Key::Enter,
        modifiers: Modifiers::default(),
    });
    driven.run(Command::FindInFolder);
    driven.search("one");
    let rows = driven.rows();
    assert!(rows.contains(&"1: // one more".to_owned()), "{rows:?}");
    assert!(rows.contains(&"3: fn one() {}".to_owned()), "{rows:?}");
    // The text changes after the search: the result is found where it is
    // now.
    let tab = driven.workspace.tabs[driven.workspace.tabs.active_index()].id;
    driven.to_start();
    driven.workspace.keys = Keys::Text;
    driven.key(Key::Enter);
    driven.key(Key::Enter);
    let row = rows
        .iter()
        .position(|row| row == "3: fn one() {}")
        .expect("the row");
    driven.workspace.panel.results.choose(row, 10);
    driven.run(Command::NextResult);
    assert_eq!(
        driven.workspace.tabs[driven.workspace.tabs.active_index()].id,
        tab
    );
    assert_eq!((driven.selected().1.as_str(), driven.line()), ("one", 5));
    // Only unsaved texts take the place of their files: the text left behind
    // is saved. A folder whose name goes on is another folder.
    place.write("src-old/main.rs", "old");
    driven.open(&place, "src-old/main.rs");
    driven.typed("x");
    let unsaved = |folder: &str| {
        let editor = driven.workspace.editor.borrow();
        let unsaved = editor.unsaved_below(&place.0.join(folder));
        unsaved.into_keys().collect::<Vec<_>>()
    };
    assert_eq!(unsaved(""), ["src-old/main.rs"]);
    assert_eq!(unsaved("src-old"), ["main.rs"]);
    assert!(unsaved("src").is_empty());
}

#[test]
fn a_new_search_drops_the_results_of_the_one_before() {
    let place = three_files("dropped");
    let mut driven = Driven::new(&place);
    driven.run(Command::FindInFolder);
    driven.typed("one");
    // The results of this search arrive after the next one started.
    let mut late = TestPlatform::default();
    driven.workspace.handle(
        &Event::Key {
            key: Key::Enter,
            modifiers: Modifiers::default(),
        },
        &whole_window(),
        &mut late,
    );
    let late = late.background.pop().expect("results");
    // While the next one runs, and once it is over.
    driven.typed("zzz");
    let mut waiting = TestPlatform::default();
    let enter = Event::Key {
        key: Key::Enter,
        modifiers: Modifiers::default(),
    };
    driven
        .workspace
        .handle(&enter, &whole_window(), &mut waiting);
    assert!(!driven.send(&late));
    assert!(driven.rows().is_empty());
    driven.send(&waiting.background.pop().expect("results"));
    assert!(!driven.send(&late));
    assert!(driven.rows().is_empty());
    assert_eq!(
        driven.shown()[1].split(" Ignored").next(),
        Some("No matches")
    );
}

#[test]
fn a_search_that_was_replaced_or_closed_does_no_more_work() {
    let place = three_files("stops");
    let ways: [fn(&mut Driven) -> bool; 2] = [
        |driven| driven.key(Key::Escape),
        // The terminals take the place of the panel.
        |driven| driven.run(Command::NewTerminal),
    ];
    for leave in ways {
        let mut driven = Driven::new(&place);
        driven.run(Command::FindInFolder);
        driven.platform.held = Some(Vec::new());
        driven.search("on");
        let mut tasks = driven.platform.held.replace(Vec::new()).expect("tasks");
        driven.search("e");
        assert_eq!(driven.workspace.panel.query.text(), "one");
        assert!(leave(&mut driven));
        tasks.append(driven.platform.held.as_mut().expect("tasks"));
        let events: Vec<Event> = tasks.into_iter().filter_map(|task| task()).collect();
        assert_eq!(events.len(), 2);
        for event in &events {
            let Event::Found { portion, .. } = event else {
                panic!("{event:?}");
            };
            assert!(portion.ended && portion.files.is_empty());
        }
    }
}

#[test]
fn a_search_stops_as_soon_as_something_else_is_typed() {
    let place = three_files("stops-typing");
    let mut driven = Driven::new(&place);
    driven.run(Command::FindInFolder);
    driven.platform.held = Some(Vec::new());
    driven.search("on");
    let tasks = driven.platform.held.replace(Vec::new()).expect("tasks");
    // The pause after the key still runs.
    driven.typed("e");
    assert_eq!(driven.status(), "Searching…");
    let events: Vec<Event> = tasks.into_iter().filter_map(|task| task()).collect();
    assert_eq!(events.len(), 1);
    assert!(!driven.send(&events[0]));
    assert!(driven.rows().is_empty());
    // What the search before found is not all that there is, either.
    driven.platform.held = None;
    driven.key(Key::Enter);
    assert_eq!(driven.status(), "6 matches in 3 files");
    driven.typed(" ");
    assert_eq!(driven.status(), "6 matches in 3 files so far");
    // Another replacement finds the same.
    driven.run(Command::ReplaceInFolder);
    driven.search("one");
    driven.key(Key::Tab);
    driven.typed("1");
    assert!(driven.status().ends_with("6 matches in 3 files"));
}

#[test]
fn the_results_of_the_search_before_stay_until_the_first_new_ones() {
    let place = three_files("flicker");
    let mut driven = Driven::new(&place);
    driven.run(Command::FindInFolder);
    driven.search("one");
    assert_eq!(driven.workspace.panel.results.matches, 6);
    driven.typed("(");
    let mut waiting = TestPlatform::default();
    let enter = Event::Key {
        key: Key::Enter,
        modifiers: Modifiers::default(),
    };
    driven
        .workspace
        .handle(&enter, &whole_window(), &mut waiting);
    assert_eq!(driven.workspace.panel.results.matches, 6);
    // Enter opens none of them: they are not what was asked for.
    assert!(
        !driven
            .workspace
            .handle(&enter, &whole_window(), &mut waiting)
    );
    assert!(driven.workspace.tabs.is_empty());
    let results = waiting.background.remove(0);
    driven.send(&results);
    assert_eq!(driven.workspace.panel.results.matches, 2);
}

#[test]
fn a_search_run_again_keeps_the_chosen_line() {
    let place = three_files("again");
    let mut driven = Driven::new(&place);
    driven.run(Command::FindInFolder);
    driven.search("one");
    for _ in 0..3 {
        driven.key(Key::Down);
    }
    driven.key(Key::Enter);
    assert_eq!((driven.selected().0.as_str(), driven.line()), ("one.rs", 2));
    // A match more above it.
    place.write("src/main.rs", "one\none\none\n");
    driven.run(Command::FindInFolder);
    assert_eq!(driven.workspace.panel.results.matches, 7);
    let results = &driven.workspace.panel.results;
    let (file, line) = results
        .chosen
        .and_then(|row| results.line(row))
        .expect("a line");
    assert_eq!((file.path.as_str(), line.number), ("src/one.rs", 1));
    // It was opened already, so Next Result goes to the one after it.
    driven.run(Command::NextResult);
    assert_eq!(driven.selected().0, "readme.md");
    // Another query starts at the top, also when it finds the line.
    driven.run(Command::PreviousResult);
    assert_eq!(driven.selected().0, "one.rs");
    driven.run(Command::FindInFolder);
    driven.search("n");
    assert_eq!(driven.workspace.panel.results.chosen, Some(1));
}

#[test]
fn a_result_opened_while_the_search_runs_again_stays_the_chosen_one() {
    let place = three_files("meanwhile");
    let mut driven = Driven::new(&place);
    driven.run(Command::FindInFolder);
    driven.search("one");
    while driven.key(Key::Down) {}
    let files = driven.workspace.panel.results.files().to_vec();
    // The same search again, whose results come in two portions; the file of
    // the chosen line is in the second one.
    driven.platform.held = Some(Vec::new());
    driven.run(Command::FindInFolder);
    let number = driven.workspace.panel.number;
    let found = |files: &[Arc<FileMatches>], ended| Event::Found {
        number,
        portion: Portion {
            files: files.to_vec(),
            ended,
            ..Portion::default()
        },
    };
    driven.send(&found(&files[..1], false));
    driven.key(Key::Enter);
    assert_eq!(
        driven.selected().0,
        files[0].path.rsplit('/').next().unwrap()
    );
    driven.send(&found(&files[1..], true));
    assert_eq!(driven.workspace.panel.results.chosen, Some(1));
}

#[test]
fn toggles_search_at_once_and_errors_are_told() {
    let place = three_files("toggles");
    let mut driven = Driven::new(&place);
    driven.run(Command::FindInFolder);
    driven.search("one");
    assert_eq!(driven.workspace.panel.results.matches, 6);
    driven.run(Command::ToggleMatchCase);
    assert_eq!(driven.workspace.panel.results.matches, 5);
    let [case, _, regex] = driven.places().toggles.expect("the toggles");
    // A click on the toggle switches it back.
    driven.click_panel(case.x + 2.0, case.y + 2.0);
    assert_eq!(driven.workspace.panel.results.matches, 6);
    driven.click_panel(regex.x + 2.0, regex.y + 2.0);
    driven.search("(");
    assert!(driven.workspace.panel.error.is_some());
    assert!(driven.rows().is_empty());
    // The search in the file keeps its own options.
    assert!(!driven.workspace.search.options_mut().regex);
    // Commands of the text and of the bar wait while the panel has the
    // keys.
    assert!(!driven.run(Command::DuplicateLine));
    assert!(!driven.run(Command::ToggleInSelection));
}

#[test]
fn clicks_open_results_and_choose_fields() {
    let place = three_files("clicks");
    let mut driven = Driven::new(&place);
    driven.run(Command::FindInFolder);
    driven.search("one");
    let places = driven.places();
    driven.click_row(5);
    assert_eq!((driven.selected().0.as_str(), driven.line()), ("one.rs", 2));
    assert_eq!(driven.workspace.keys, Keys::Text);
    // A heading opens the first match of its file.
    driven.click_row(6);
    assert_eq!(
        (driven.selected().0.as_str(), driven.line()),
        ("readme.md", 2)
    );
    // The patterns' field takes the keys; Tab gives them to the query.
    let field = places.patterns.field;
    driven.click_panel(field.x + field.width / 2.0, field.y + 4.0);
    assert!(driven.workspace.is_in(Lower::Search));
    assert_eq!(driven.workspace.panel.focus, Focus::Patterns);
    driven.search("*.rs");
    assert_eq!(driven.workspace.panel.results.file_count(), 2);
    driven.key(Key::Tab);
    assert_eq!(driven.workspace.panel.focus, Focus::Query);
    // The cross closes the panel.
    let close = places.close;
    driven.click_panel(close.x + 4.0, close.y + 4.0);
    assert!(driven.workspace.panel_places(&window()).is_none());
    // Its press is over: with the panel open again, a drag over the text
    // selects there.
    driven.run(Command::FindInFolder);
    let left = driven.workspace.tree_width(&window());
    driven.drag((left + 60.0, 40.0), (left + 300.0, 40.0));
    assert_eq!(driven.selected().1, "hing.");
}

#[test]
fn the_text_gets_the_keys_that_the_search_bar_had_before_the_panel() {
    let place = three_files("keys-back");
    let mut driven = Driven::new(&place);
    driven.open(&place, "readme.md");
    let types_into_the_text = |driven: &mut Driven| {
        assert_eq!(
            driven.selected(),
            ("readme.md".to_owned(), "one".to_owned())
        );
        driven.typed("x");
        assert_eq!(driven.workspace.bar_text(Kind::Query), "one");
        let text = driven
            .workspace
            .active_view()
            .map(|view| view.text.to_string());
        assert_eq!(text.as_deref(), Some("Nothing.\nThe x.\n"));
        driven.run(Command::Undo);
    };
    // Escape closes the panel.
    driven.run(Command::Find);
    driven.typed("one");
    driven.run(Command::FindInFolder);
    driven.key(Key::Escape);
    types_into_the_text(&mut driven);
    // A click on the panel took the keys from the bar.
    driven.run(Command::FindInFolder);
    driven.run(Command::Find);
    let field = driven.places().query.field;
    driven.click_panel(field.x + field.width / 2.0, field.y + 4.0);
    driven.key(Key::Escape);
    types_into_the_text(&mut driven);
    // A result opens in a tab whose bar has the keys.
    driven.run(Command::Find);
    driven.run(Command::NextResult);
    while driven.selected().0 != "readme.md" {
        assert!(driven.run(Command::NextResult));
    }
    types_into_the_text(&mut driven);
}

#[test]
fn a_small_window_leaves_out_what_has_no_room() {
    let place = folder(
        "small",
        &[
            (
                "src/main.rs",
                "fn main() {\n    let one = 1; // 漢字漢字 one one\n}\n",
            ),
            ("漢字漢字漢字漢字.md", "The one.\n漢字one漢字\n"),
            ("utf-16.txt", "\u{FEFF}"),
        ],
    );
    place.write("windows.txt", b"Gr\xF6sse one");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    driven.run(Command::FindInFolder);
    driven.search("one");
    driven.workspace.panel.replacement.set("two\n\u{6F22}");
    let mut seen = [false; 4];
    for (language, tree, replacing) in [
        (Language::English, true, false),
        (Language::German, true, false),
        (Language::German, false, false),
        (Language::English, true, true),
        (Language::German, false, true),
    ] {
        driven.workspace.language = language;
        driven.workspace.tree.as_mut().expect("a tree").visible = tree;
        driven.workspace.panel.replacing = replacing;
        for (width, height) in (0..700)
            .map(|width| (width, 600))
            .chain((0..400).map(|height| (1000, height)))
        {
            let window = Viewport {
                width,
                ..viewport(height)
            };
            let left = driven.workspace.tree_width(&window);
            // The whole window is drawn, too, however small it is.
            driven.workspace.frame(&window);
            let Some(places) = driven.workspace.panel_places(&window) else {
                seen[0] = true;
                assert!(places_nothing(&driven, &window), "{width} by {height}");
                continue;
            };
            seen[1] |= places.toggles.is_none();
            seen[2] |= places.ignored.is_none();
            seen[3] |= places.toggles.is_some() && places.ignored.is_some();
            // The tabs stay in sight above the panel.
            let right = driven.workspace.right_viewport(&window);
            assert!(places.top >= Workspace::bar_height(&right));
            #[expect(clippy::cast_precision_loss, reason = "a window's width")]
            let end = width as f32 - left;
            let mut frame = Frame::default();
            driven.workspace.draw_panel(&window, &mut frame);
            for quad in &frame.quads {
                let rect = quad.rect;
                assert!(
                    rect.x >= 0.0 && rect.width > 0.0 && rect.x + rect.width <= end + 0.6,
                    "{rect:?} at {width} by {height}"
                );
                assert!(rect.y >= places.top);
            }
            let mut glyphs = frame.glyphs;
            glyphs.sort_by(|one, next| {
                (one.baseline, one.x)
                    .partial_cmp(&(next.baseline, next.x))
                    .expect("numbers")
            });
            for glyph in &glyphs {
                assert!(
                    glyph.x >= 0.0 && glyph.x + 8.0 <= end + 0.6,
                    "{glyph:?} at {width} by {height}"
                );
            }
            for pair in glyphs.windows(2) {
                assert!(
                    pair[0].baseline < pair[1].baseline || pair[0].x + 7.0 <= pair[1].x,
                    "{pair:?} at {width} by {height}"
                );
            }
        }
    }
    assert_eq!(seen, [true; 4]);
}

/// Whether the panel neither draws nor takes room in `window`.
fn places_nothing(driven: &Driven, window: &Viewport) -> bool {
    let mut frame = Frame::default();
    driven.workspace.draw_panel(window, &mut frame);
    frame.quads.is_empty()
        && frame.glyphs.is_empty()
        && driven.workspace.lower_height(window) == 0.0
}

#[test]
fn a_field_shows_its_selection_while_it_has_the_keys() {
    let place = three_files("selection");
    let mut driven = Driven::new(&place);
    driven.run(Command::FindInFolder);
    driven.typed("one");
    driven.run(Command::SelectAll);
    let selected = |driven: &mut Driven| {
        let color = window().palette().selection;
        let quads = quads_of(&driven.workspace.frame(&whole_window()));
        quads.iter().filter(|quad| quad.color == color).count()
    };
    // Three characters.
    assert_eq!(selected(&mut driven), 3);
    driven.key(Key::Tab);
    assert_eq!(selected(&mut driven), 0);
}

#[test]
fn ignored_files_are_searched_on_request() {
    let place = three_files("ignored");
    place.write(".gitignore", "*.md\n");
    std::fs::create_dir_all(place.0.join(".git")).expect("a repository");
    let mut driven = Driven::new(&place);
    driven.run(Command::FindInFolder);
    driven.search("one");
    assert_eq!(driven.workspace.panel.results.file_count(), 2);
    let ignored = driven.places().ignored.expect("the toggle");
    driven.click_panel(ignored.x + 4.0, ignored.y + 4.0);
    assert_eq!(driven.workspace.panel.results.file_count(), 3);
    driven.run(Command::ToggleIgnoredFiles);
    assert_eq!(driven.workspace.panel.results.file_count(), 2);
}

#[test]
fn a_click_on_what_was_not_searched_opens_a_file_but_no_folder() {
    let place = three_files("not-searched");
    let mut driven = Driven::new(&place);
    driven.run(Command::FindInFolder);
    driven.search("nowhere");
    driven.workspace.panel.results.skipped = ["src/", "readme.md"]
        .map(|path| Skipped {
            path: path.to_owned(),
            reason: Reason::Unreadable,
        })
        .to_vec();
    assert_eq!(driven.rows(), ["not searched", "src/", "readme.md"]);
    let shown = driven.shown();
    assert!(
        shown[1].starts_with("No matches; 2 not searched"),
        "{shown:?}"
    );
    assert!(shown[3].starts_with("src/ cannot be read"), "{shown:?}");
    driven.click_row(1);
    assert_eq!(driven.workspace.tab_count(), 0);
    driven.click_row(2);
    assert_eq!(driven.selected().0, "readme.md");
    assert!(driven.platform.errors.is_empty());
}

#[test]
fn a_window_without_a_folder_says_so_and_searches_the_one_that_opens() {
    let place = three_files("no-folder");
    let mut driven = Driven::default();
    driven.run(Command::FindInFolder);
    driven.search("one");
    assert!(driven.shown()[1].starts_with("Open a folder to search in its files."));
    assert!(driven.platform.background.is_empty());
    driven.send(&Event::Dropped(vec![place.0.clone()]));
    assert_eq!(driven.workspace.panel.results.matches, 6);
}

#[test]
fn the_text_ends_above_the_panel() {
    let place = folder("above", &[("a.txt", &"line\n".repeat(200))]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.run(Command::FindInFolder);
    let top = driven.places().top;
    let left = driven.workspace.tree_width(&window());
    let frame = driven.workspace.frame(&whole_window());
    let lowest = glyphs_of(&frame)
        .iter()
        .filter(|glyph| glyph.x > left && glyph.character == 'l' && glyph.baseline < top)
        .map(|glyph| glyph.baseline)
        .fold(0.0, f32::max);
    // The last line shown reaches the panel at least in part.
    assert!(lowest - 12.0 < top && lowest + 4.0 + 16.0 > top);
    // The text is cut off where the panel begins, whatever the window's
    // height.
    for height in 780..800 {
        let whole = Viewport { height, ..window() };
        let window = driven.workspace.islands(&whole);
        let top = driven.workspace.panel_places(&window).expect("a panel").top;
        // The numbers and the text; the grounds below them are the first
        // layer, and the tabs above them the last one.
        let layers = driven.workspace.frame(&whole).layers;
        for layer in &layers[1..3] {
            let clip = layer.clip.expect("an edge");
            assert!(clip.x >= left);
            assert!(
                (clip.y + clip.height - top).abs() <= 1.0,
                "{clip:?} at {top}"
            );
        }
    }
    // A press above the panel goes to the text.
    driven.click(left + 200.0, top - 40.0);
    assert_eq!(driven.workspace.keys, Keys::Text);
}

/// A result of `lines` lines in the file `path`.
fn file(path: &str, lines: usize) -> Arc<FileMatches> {
    Arc::new(FileMatches {
        path: path.to_owned(),
        lines: (0..lines)
            .map(|number| {
                let found = number..number + 1;
                Line {
                    number,
                    matches: vec![found],
                    shown: "x".to_owned(),
                    from: number,
                    cut: false,
                }
            })
            .collect(),
    })
}

#[test]
fn rows_are_counted_over_files_and_the_files_not_searched() {
    let mut results = Results::default();
    assert_eq!((results.len(), results.row(0)), (0, None));
    results.add(
        &Portion {
            files: vec![file("a", 2), file("b", 1)],
            ..Portion::default()
        },
        10,
    );
    results.add(
        &Portion {
            files: vec![file("c", 3)],
            skipped: vec![Skipped {
                path: "big".to_owned(),
                reason: Reason::TooLarge,
            }],
            ended: true,
            more: true,
        },
        10,
    );
    let rows: Vec<Option<Row>> = (0..=11).map(|index| results.row(index)).collect();
    let line = |file, line| Some(Row::Line { file, line });
    assert_eq!(
        rows,
        [
            Some(Row::File(0)),
            line(0, 0),
            line(0, 1),
            Some(Row::File(1)),
            line(1, 0),
            Some(Row::File(2)),
            line(2, 0),
            line(2, 1),
            line(2, 2),
            Some(Row::NotSearched),
            Some(Row::Skipped(0)),
            None,
        ]
    );
    assert_eq!((results.len(), results.matches), (11, 6));
    assert!(results.more && LIMIT == 10_000);
    // The choice skips the headings in both directions and stops at the
    // last line, before the files that were not searched.
    let mut forward = vec![results.chosen];
    while let Some(row) = results.neighbour(true, 1) {
        results.choose(row, 4);
        forward.push(results.chosen);
    }
    assert_eq!(forward, [1, 2, 4, 6, 7, 8].map(Some));
    assert_eq!(results.neighbour(false, 3), Some(6));
    assert_eq!(results.neighbour(false, 4), Some(4));
    assert_eq!(results.neighbour(false, 100), Some(1));
    results.choose(1, 4);
    assert_eq!(results.neighbour(true, 2), Some(4));
    assert_eq!(results.neighbour(true, 100), Some(8));
    // The wheel stops where the last row shows.
    assert!(results.scroll(100.0, 4));
    assert_eq!(results.first, 7);
    assert!(!results.scroll(1.0, 4));
}

#[test]
fn a_file_that_went_is_told_and_leaves_the_active_tab_alone() {
    let place = three_files("gone");
    let mut driven = Driven::new(&place);
    driven.open(&place, "readme.md");
    driven.run(Command::FindInFolder);
    driven.search("one");
    let _ = std::fs::remove_file(place.0.join("src/main.rs"));
    driven.key(Key::Enter);
    assert_eq!(driven.platform.errors.len(), 1);
    assert_eq!(driven.selected().0, "readme.md");
    // Next Result gets past its lines.
    driven.run(Command::NextResult);
    driven.run(Command::NextResult);
    assert_eq!(driven.platform.errors.len(), 2);
    assert_eq!((driven.selected().0.as_str(), driven.line()), ("one.rs", 1));
}

#[test]
fn control_characters_leave_their_cells_empty() {
    let place = folder("controls", &[("a.txt", "\u{1}one\ttwo\u{7F}three\n")]);
    let mut driven = Driven::new(&place);
    driven.run(Command::FindInFolder);
    driven.search("two");
    let shown = driven.shown();
    assert_eq!(shown.last().map(String::as_str), Some("1 one two three"));
}

#[test]
fn wide_characters_take_two_cells_everywhere() {
    let place = folder(
        "wide",
        &[("\u{65E5}\u{672C}.txt", "\u{65E5}\u{672C} one\n")],
    );
    let mut driven = Driven::new(&place);
    driven.open(&place, "\u{65E5}\u{672C}.txt");
    driven.run(Command::FindInFolder);
    driven.search("one");
    let frame = driven.workspace.frame(&whole_window());
    // Neither the tree, the tabs, the text nor the results draw one
    // character over another.
    let mut glyphs = glyphs_of(&frame);
    glyphs.sort_by(|a, b| {
        (a.baseline, a.x)
            .partial_cmp(&(b.baseline, b.x))
            .expect("numbers")
    });
    for pair in glyphs.windows(2) {
        let (this, next) = (pair[0], pair[1]);
        let width = if this.character > '\u{3000}' {
            16.0
        } else {
            8.0
        };
        assert!(
            next.baseline != this.baseline || next.x >= this.x + width - 0.5,
            "{:?} over {:?} at {}",
            next.character,
            this.character,
            this.baseline
        );
    }
    // The mark in the list lies behind the match.
    let top = driven.places().top;
    let quads = quads_of(&frame);
    let mark = quads
        .iter()
        .find(|quad| quad.color == window().palette().search_match && quad.rect.y > top)
        .expect("a mark");
    let under: String = glyphs
        .iter()
        .filter(|glyph| {
            (mark.rect.y..mark.rect.y + mark.rect.height).contains(&glyph.baseline)
                && (mark.rect.x..mark.rect.x + mark.rect.width).contains(&glyph.x)
        })
        .map(|glyph| glyph.character)
        .collect();
    assert_eq!(under, "one");
}

/// What holds after every step: the counts and the choice fit the list, no
/// search is left over, the window draws, and nothing in the panel stands
/// outside of it. After a step that searched, the list is that of a fresh
/// search.
fn check(driven: &mut Driven, window: &Viewport, searched: bool, history: &[String]) {
    let above = driven.workspace.islands(window);
    let panel = &driven.workspace.panel;
    let results = &panel.results;
    let files = results.file_count();
    let count: usize = (0..files).map(|file| results.file(file).count()).sum();
    assert_eq!(count, results.matches, "{history:?}");
    assert_eq!(results.chosen.is_some(), files > 0, "{history:?}");
    if let Some(chosen) = results.chosen {
        assert!(results.line(chosen).is_some(), "{history:?}");
    }
    assert!(
        results.first == 0 || results.first < results.len(),
        "{history:?}"
    );
    assert!(panel.running.is_none(), "{history:?}");
    if searched && let Some(asked) = &results.asked {
        let query = asked.run.query();
        // A line may have been replaced since, so the texts count as they
        // are now.
        let unsaved = driven.workspace.editor.borrow().unsaved_below(&query.root);
        let run = Run::new(Query {
            root: query.root.clone(),
            followed: Followed::default(),
            regex: super::compile(&asked.text, asked.options).expect("a pattern"),
            patterns: query.patterns.clone(),
            include_ignored: query.include_ignored,
            unsaved,
        });
        run.work();
        let fresh = run.next();
        assert_eq!(fresh.files, results.files(), "{history:?}");
    }
    let left = driven.workspace.tree_width(window);
    let places = driven.workspace.panel_places(&above);
    let top = places.map(|places| places.top);
    let frame = driven.workspace.frame(window);
    #[expect(clippy::cast_precision_loss, reason = "a window's width")]
    let width = window.width as f32;
    // What has no room at all in a very narrow one lies beside it, where nobody sees it.
    if let Some(top) = top.filter(|_| width - left >= 400.0) {
        for glyph in &glyphs_of(&frame) {
            let is_in_panel = glyph.x >= left && glyph.baseline >= top;
            assert!(!is_in_panel || glyph.x < width, "{glyph:?}: {history:?}");
        }
    }
}

/// Random things done with the window while the panel, the search bar and
/// their lists are used, from `seed`.
fn random_use(seed: u64) {
    const TEXTS: &[&str] = &[
        "a", "b", "ab", " ", "\n", "A", "\u{E4}", "(", "^", "$", ".*", "x*", "\\w", "/", "*.rs",
        "!", ",", "/src/", "zz",
    ];
    const KEYS: &[Key] = &[
        Key::Enter,
        Key::Enter,
        Key::Tab,
        Key::Up,
        Key::Down,
        Key::Down,
        Key::PageUp,
        Key::PageDown,
        Key::Home,
        Key::End,
        Key::Escape,
    ];
    const COMMANDS: &[Command] = &[
        Command::FindInFolder,
        Command::FindInFolder,
        Command::FindInFolder,
        Command::NextResult,
        Command::NextResult,
        Command::PreviousResult,
        Command::ToggleMatchCase,
        Command::ToggleWholeWords,
        Command::ToggleRegex,
        Command::ToggleIgnoredFiles,
        Command::Find,
        Command::Replace,
        Command::ReplaceAll,
        Command::ReplaceInFolder,
        Command::ReplaceInFolder,
        Command::ReplaceMatch,
        Command::ReplaceAll,
        Command::ExcludeMatch,
        Command::ExcludeMatch,
        Command::TogglePreserveCase,
        Command::FindNext,
        Command::SelectAll,
        Command::Undo,
        Command::Undo,
        Command::Redo,
        Command::NextTab,
        Command::CloseTab,
        Command::ToggleFileTree,
        Command::CommandPalette,
        Command::QuickOpen,
    ];
    const FILES: &[&str] = &["a.txt", "src/b.rs", "src/deep/c.rs", "out/d.txt"];
    let mut random = Random(seed);
    for _ in 0..12 {
        // The rule stands where no replacing gets at it.
        let place = folder("random", &[(".git/info/exclude", "out\n")]);
        for file in FILES {
            let text: String = (0..random.below(30)).map(|_| random.pick(TEXTS)).collect();
            place.write(file, text);
        }
        let mut driven = Driven::new(&place);
        let mut history = Vec::new();
        for _ in 0..40 {
            let window = Viewport {
                width: 200 + 400 * u32::try_from(random.below(4)).expect("small"),
                height: 100 + 233 * u32::try_from(random.below(4)).expect("small"),
                ..window()
            };
            #[expect(clippy::cast_precision_loss, reason = "a point of a window")]
            let mut point = || {
                let x = random.below(window.width as usize) as f32;
                (x, random.below(window.height as usize) as f32)
            };
            let at = point();
            let to = point();
            let mouse = |action, (x, y): (f32, f32)| Event::Mouse {
                action,
                x,
                y,
                modifiers: Modifiers::default(),
            };
            let key = |key, alt| Event::Key {
                key,
                modifiers: Modifiers {
                    alt,
                    ..Modifiers::default()
                },
            };
            let events = match random.below(16) {
                0..3 => vec![Event::Command(random.pick(COMMANDS))],
                3..5 => vec![Event::Text(random.pick(TEXTS).to_owned())],
                5 => vec![
                    Event::Command(Command::FindInFolder),
                    Event::Text(random.pick(&TEXTS[..6]).to_owned()),
                    key(Key::Enter, false),
                ],
                6..8 => vec![key(random.pick(KEYS), false)],
                8 => vec![key(Key::Down, true)],
                9..11 => vec![
                    mouse(MouseAction::Press { clicks: 1 }, at),
                    mouse(MouseAction::Release, at),
                ],
                11 => vec![
                    mouse(MouseAction::Press { clicks: 1 }, at),
                    mouse(MouseAction::Drag, to),
                    mouse(MouseAction::Release, to),
                ],
                12 => vec![turn(random.pick(&[7.0, -7.0]), at.0, at.1)],
                13..15 => vec![
                    Event::Command(Command::ReplaceInFolder),
                    Event::Text(random.pick(&TEXTS[..6]).to_owned()),
                    key(Key::Enter, false),
                    key(Key::Tab, false),
                    Event::Text(random.pick(&TEXTS[..6]).to_owned()),
                    Event::Command(random.pick(&[
                        Command::ReplaceMatch,
                        Command::ReplaceAll,
                        Command::ExcludeMatch,
                    ])),
                ],
                _ => {
                    let text: String = (0..random.below(9)).map(|_| random.pick(TEXTS)).collect();
                    place.write(random.pick(FILES), text);
                    vec![Event::FilesChanged]
                }
            };
            history.push(format!("{}x{}: {events:?}", window.width, window.height));
            let before = driven.workspace.panel.number;
            for event in &events {
                driven
                    .workspace
                    .handle(event, &window, &mut driven.platform);
                while let Some(event) = driven.platform.background.pop() {
                    driven
                        .workspace
                        .handle(&event, &window, &mut driven.platform);
                }
            }
            let searched = driven.workspace.panel.number != before;
            check(&mut driven, &window, searched, &history);
        }
    }
}

#[test]
fn whatever_one_does_the_panel_stays_sound() {
    random_use(0x0123_4567_89AB_CDEF);
}

#[test]
fn whatever_one_does_the_panel_stays_sound_second_part() {
    random_use(0x7D7D_7D7D_0000_0002);
}

#[test]
fn a_window_without_room_for_the_panel_types_into_no_file() {
    let place = three_files("panel-low");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    driven.run(Command::FindInFolder);
    let low = Viewport {
        height: 100,
        ..window()
    };
    let before = driven.whole_text();
    driven
        .workspace
        .handle(&Event::Text("one".to_owned()), &low, &mut driven.platform);
    assert_eq!(driven.whole_text(), before);
    assert_eq!(driven.workspace.panel.query.text(), "one");
}
