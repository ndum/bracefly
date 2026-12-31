//! Tests of the search in the file: the bar, searching as the
//! query is typed, the steps through the matches with the note at the end,
//! the options, In Selection, the marks and the clicks on the bar.

use std::ops::Range;

use super::super::document::Document;
use super::super::{Keys, Workspace, label};
use super::bar::{LARGE_TEXT, LIMIT, PAUSE};
use super::{Focus, Note};
use crate::frame::Viewport;
use crate::rope::Rope;
use crate::testing::{TestPlatform, quads_of, viewport};
use crate::ui::{App, Command, Event, Key, Language, Modifiers, MouseAction};
use crate::view::TextView;

const MATCH: crate::frame::Color = crate::theme::DARK.search_match;
const CURSOR: crate::frame::Color = crate::theme::DARK.cursor;
const SCOPE: crate::frame::Color = crate::theme::DARK.bracket_match;

/// The window of the tests: 400 by 160 pixels, cells of 8 by 16.
pub(super) fn window() -> Viewport {
    viewport(160)
}

/// A workspace with untitled tabs holding `texts`, the first one active.
pub(super) fn with_texts(texts: &[&str]) -> Workspace {
    let mut workspace = Workspace::new();
    for text in texts {
        workspace.add_new(Document::new(TextView::new(Rope::from(*text)), None));
    }
    workspace.activate(0);
    workspace
}

pub(super) fn run(workspace: &mut Workspace, command: Command) -> bool {
    workspace.handle(
        &Event::Command(command),
        &window(),
        &mut TestPlatform::default(),
    )
}

pub(super) fn press(workspace: &mut Workspace, key: Key, shift: bool, control: bool) -> bool {
    workspace.handle(
        &Event::Key {
            key,
            modifiers: Modifiers {
                shift,
                control,
                alt: false,
            },
        },
        &window(),
        &mut TestPlatform::default(),
    )
}

/// Types `text` a character at a time, as the keyboard does.
pub(super) fn typed(workspace: &mut Workspace, text: &str) {
    for character in text.chars() {
        workspace.handle(
            &Event::Text(character.to_string()),
            &window(),
            &mut TestPlatform::default(),
        );
    }
}

pub(super) fn click(workspace: &mut Workspace, x: f32, y: f32) -> bool {
    let mut platform = TestPlatform::default();
    let changed = workspace.handle(
        &Event::Mouse {
            action: MouseAction::Press { clicks: 1 },
            x,
            y,
            modifiers: Modifiers::default(),
        },
        &window(),
        &mut platform,
    );
    workspace.handle(
        &Event::Mouse {
            action: MouseAction::Release,
            x,
            y,
            modifiers: Modifiers::default(),
        },
        &window(),
        &mut platform,
    );
    changed
}

/// The selection of the active tab, or its cursor as an empty range.
pub(super) fn selection(workspace: &Workspace) -> Range<usize> {
    let view = workspace.active_view().expect("a tab");
    view.selected().unwrap_or(view.cursor..view.cursor)
}

/// Selects `range` in the active tab, as a drag of the mouse would.
pub(super) fn select(workspace: &Workspace, range: Range<usize>) {
    let tab = &workspace.tabs[workspace.tabs.active_index()];
    tab.doc_mut().view_of(tab.id).show_match(range, &window());
}

/// Puts the active tab's cursor at `at`.
pub(super) fn place(workspace: &Workspace, at: usize) {
    let tab = &workspace.tabs[workspace.tabs.active_index()];
    tab.doc_mut().view_of(tab.id).place_cursor(at, &window());
}

pub(super) fn text(workspace: &Workspace) -> String {
    workspace.active_view().expect("a tab").text.to_string()
}

/// The counter of the active tab's bar, after the frame found the matches.
pub(super) fn counter(workspace: &mut Workspace) -> String {
    workspace.frame(&window());
    let tab = &workspace.tabs[workspace.tabs.active_index()];
    let bar = tab.bar.as_ref().expect("an open bar");
    let doc = tab.doc();
    bar.counter(&doc.view, &workspace.search, workspace.language)
        .0
}

pub(super) fn note(workspace: &Workspace) -> Option<Note> {
    workspace.tabs[workspace.tabs.active_index()]
        .bar
        .as_ref()
        .and_then(|bar| bar.note.clone())
}

pub(super) fn bar_open(workspace: &Workspace) -> bool {
    workspace.tabs[workspace.tabs.active_index()].bar.is_some()
}

fn focused(workspace: &Workspace) -> bool {
    workspace.tabs[workspace.tabs.active_index()]
        .bar
        .as_ref()
        .is_some_and(|bar| bar.focus != Focus::Text)
}

/// The quads of the frame in `color`, with their places.
pub(super) fn quads(workspace: &mut Workspace, color: crate::frame::Color) -> Vec<(f32, f32, f32)> {
    quads_of(&workspace.frame(&window()))
        .iter()
        .filter(|quad| quad.color == color)
        .map(|quad| (quad.rect.x, quad.rect.y, quad.rect.width))
        .collect()
}

#[test]
fn find_opens_the_bar_and_searches_as_the_query_is_typed() {
    let mut workspace = with_texts(&["alpha beta Alpha gamma alpha"]);
    let before = workspace.text_top(&workspace.active_island(&window()));
    assert!(run(&mut workspace, Command::Find));
    assert!(bar_open(&workspace) && focused(&workspace));
    // The text moves down by the bar's height.
    assert_eq!(
        workspace.text_top(&workspace.active_island(&window())),
        before + 28.0
    );
    typed(&mut workspace, "alp");
    assert_eq!(selection(&workspace), 0..3);
    // Upper and lower case alike while Match Case is off.
    assert_eq!(counter(&mut workspace), "1/3");
    typed(&mut workspace, "ha");
    assert_eq!(selection(&workspace), 0..5);
    // The text is not typed into.
    assert_eq!(text(&workspace), "alpha beta Alpha gamma alpha");
    // A query without a match puts the cursor back where the search began.
    typed(&mut workspace, "x");
    assert_eq!(selection(&workspace), 0..0);
    assert_eq!(counter(&mut workspace), "No matches");
    press(&mut workspace, Key::Backspace, false, false);
    assert_eq!(selection(&workspace), 0..5);
    assert_eq!(counter(&mut workspace), "1/3");
}

#[test]
fn the_steps_stop_at_the_end_once_and_then_start_from_the_other_end() {
    let mut workspace = with_texts(&["one two one three one"]);
    run(&mut workspace, Command::Find);
    typed(&mut workspace, "one");
    assert_eq!(selection(&workspace), 0..3);
    press(&mut workspace, Key::Enter, false, false);
    assert_eq!(selection(&workspace), 8..11);
    assert!(run(&mut workspace, Command::FindNext));
    assert_eq!(selection(&workspace), 18..21);
    assert_eq!(counter(&mut workspace), "3/3");
    // At the last match the next press only says so.
    press(&mut workspace, Key::Enter, false, false);
    assert_eq!(selection(&workspace), 18..21);
    assert!(matches!(
        note(&workspace),
        Some(Note::End { forward: true, .. })
    ));
    // The press after it starts at the top.
    press(&mut workspace, Key::Enter, false, false);
    assert_eq!(selection(&workspace), 0..3);
    assert_eq!(note(&workspace), None);
    // Backwards the same, from the first match to the last.
    press(&mut workspace, Key::Enter, true, false);
    assert_eq!(selection(&workspace), 0..3);
    assert!(matches!(
        note(&workspace),
        Some(Note::End { forward: false, .. })
    ));
    assert!(run(&mut workspace, Command::FindPrevious));
    assert_eq!(selection(&workspace), 18..21);
    // Up and Down step too while the query has one line.
    press(&mut workspace, Key::Up, false, false);
    assert_eq!(selection(&workspace), 8..11);
    press(&mut workspace, Key::Down, false, false);
    assert_eq!(selection(&workspace), 18..21);
}

#[test]
fn escape_closes_the_bar_and_leaves_the_match_selected() {
    let mut workspace = with_texts(&["find the needle here"]);
    run(&mut workspace, Command::Find);
    typed(&mut workspace, "needle");
    assert_eq!(selection(&workspace), 9..15);
    assert!(press(&mut workspace, Key::Escape, false, false));
    assert!(!bar_open(&workspace));
    assert_eq!(selection(&workspace), 9..15);
    // The keys are the text's again.
    typed(&mut workspace, "pin");
    assert_eq!(text(&workspace), "find the pin here");
    // Escape in the text closes an open bar too.
    run(&mut workspace, Command::Find);
    click(&mut workspace, 300.0, 60.0);
    assert!(bar_open(&workspace) && !focused(&workspace));
    assert!(press(&mut workspace, Key::Escape, false, false));
    assert!(!bar_open(&workspace));
}

#[test]
fn a_selection_becomes_the_query_unless_it_is_a_match() {
    let mut workspace = with_texts(&["x a.b y a.b z"]);
    select(&workspace, 2..5);
    run(&mut workspace, Command::Find);
    assert_eq!(workspace.search.input.text(), "a.b");
    assert_eq!(workspace.search.input.selection(), (0, 3));
    assert_eq!(selection(&workspace), 2..5);
    assert_eq!(counter(&mut workspace), "1/2");
    // Find again on the selected match keeps the query.
    press(&mut workspace, Key::Enter, false, false);
    assert_eq!(selection(&workspace), 8..11);
    run(&mut workspace, Command::Find);
    assert_eq!(workspace.search.input.text(), "a.b");
    // With Regex on, a new selection becomes an escaped query.
    run(&mut workspace, Command::ToggleRegex);
    press(&mut workspace, Key::Escape, false, false);
    select(&workspace, 0..5);
    run(&mut workspace, Command::Find);
    assert_eq!(workspace.search.input.text(), "x a\\.b");
    assert_eq!(counter(&mut workspace), "1/1");
}

#[test]
fn the_options_change_the_matches() {
    let mut workspace = with_texts(&["Word word words sword WORD"]);
    run(&mut workspace, Command::Find);
    typed(&mut workspace, "word");
    assert_eq!(counter(&mut workspace), "1/5");
    run(&mut workspace, Command::ToggleMatchCase);
    assert_eq!(counter(&mut workspace), "1/3");
    assert_eq!(selection(&workspace), 5..9);
    run(&mut workspace, Command::ToggleWholeWords);
    assert_eq!(counter(&mut workspace), "1/1");
    run(&mut workspace, Command::ToggleMatchCase);
    assert_eq!(counter(&mut workspace), "2/3");
    run(&mut workspace, Command::ToggleWholeWords);
    // Regex: the query is a pattern now.
    press(&mut workspace, Key::Home, false, true);
    press(&mut workspace, Key::End, true, true);
    typed(&mut workspace, "w\\w+s");
    assert_eq!(counter(&mut workspace), "No matches");
    run(&mut workspace, Command::ToggleRegex);
    assert_eq!(counter(&mut workspace), "1/1");
    assert_eq!(selection(&workspace), 10..15);
    // A pattern with an error says why, and finds nothing.
    typed(&mut workspace, "(");
    workspace.frame(&window());
    let tab = &workspace.tabs[0];
    let bar = tab.bar.as_ref().expect("an open bar");
    let doc = tab.doc();
    let (message, error) = bar
        .note_text(&doc.view, &workspace.search, workspace.language)
        .expect("a message");
    assert!(error);
    assert!(message.contains(')'), "{message}");
}

/// A window of 1000 by 640 pixels has 752 for the text beside the tree. Each
/// note can be read whole there, in every language.
#[test]
fn a_small_window_has_room_for_every_note() {
    let mut workspace = with_texts(&["one"]);
    run(&mut workspace, Command::Find);
    let small = Viewport {
        width: 752,
        ..window()
    };
    let places = workspace
        .search_places(&workspace.active_island(&small))
        .expect("an open bar");
    let room = (places.close.x - places.note_left) / small.interface.cell_width;
    let end = |forward| Note::End { forward, key: None };
    let notes = [end(true), end(false), Note::NoSelection];
    for note in notes.into_iter().chain([Note::Replaced(LIMIT)]) {
        workspace.set_search_note(Some(note));
        let tab = &workspace.tabs[workspace.tabs.active_index()];
        let bar = tab.bar.as_ref().expect("an open bar");
        for language in [Language::English, Language::German, Language::SwissGerman] {
            let said = bar.note_text(&tab.doc().view, &workspace.search, language);
            let (text, _) = said.expect("a note");
            assert!(
                label::width(&window().interface, &text) <= room,
                "{room} cells for {text:?}"
            );
        }
    }
}

#[test]
fn in_selection_searches_the_selection_and_follows_the_edits() {
    let mut workspace = with_texts(&["ab ab ab ab"]);
    // Without a selection In Selection says what it needs.
    run(&mut workspace, Command::Find);
    run(&mut workspace, Command::ToggleInSelection);
    assert_eq!(note(&workspace), Some(Note::NoSelection));
    typed(&mut workspace, "ab");
    assert_eq!(selection(&workspace), 0..2);
    // The current match is no scope either.
    run(&mut workspace, Command::ToggleInSelection);
    assert_eq!(note(&workspace), Some(Note::NoSelection));
    // A selection made in the text is.
    click(&mut workspace, 300.0, 60.0);
    select(&workspace, 3..9);
    run(&mut workspace, Command::ToggleInSelection);
    assert_eq!(note(&workspace), None);
    assert_eq!(selection(&workspace), 3..5);
    assert_eq!(counter(&mut workspace), "1/2");
    // The scope is marked behind the matches.
    assert_eq!(quads(&mut workspace, SCOPE).len(), 1);
    // Typing before the scope moves it along.
    click(&mut workspace, 300.0, 60.0);
    place(&workspace, 0);
    typed(&mut workspace, "ab ");
    assert_eq!(text(&workspace), "ab ab ab ab ab");
    assert_eq!(counter(&mut workspace), "2 matches");
    run(&mut workspace, Command::FindNext);
    assert_eq!(selection(&workspace), 6..8);
    run(&mut workspace, Command::FindNext);
    assert_eq!(selection(&workspace), 9..11);
    // Off again: the whole text.
    run(&mut workspace, Command::ToggleInSelection);
    assert_eq!(counter(&mut workspace), "4/5");
}

#[test]
fn find_next_runs_without_the_bar_and_opens_it_only_at_the_end() {
    let mut workspace = with_texts(&["cat dog cat"]);
    // Without a query Find Next opens the bar.
    run(&mut workspace, Command::FindNext);
    assert!(bar_open(&workspace) && focused(&workspace));
    typed(&mut workspace, "cat");
    press(&mut workspace, Key::Escape, false, false);
    assert_eq!(selection(&workspace), 0..3);
    run(&mut workspace, Command::FindNext);
    assert_eq!(selection(&workspace), 8..11);
    assert!(!bar_open(&workspace));
    // At the end the bar opens with the note, the keys stay in the text.
    run(&mut workspace, Command::FindNext);
    assert_eq!(selection(&workspace), 8..11);
    assert!(bar_open(&workspace) && !focused(&workspace));
    assert!(matches!(
        note(&workspace),
        Some(Note::End { forward: true, .. })
    ));
    run(&mut workspace, Command::FindNext);
    assert_eq!(selection(&workspace), 0..3);
    // Any other key ends the note.
    press(&mut workspace, Key::Right, false, false);
    assert_eq!(note(&workspace), None);
}

#[test]
fn the_query_belongs_to_the_window_and_the_bar_to_the_tab() {
    let mut workspace = with_texts(&["red green", "green blue green"]);
    run(&mut workspace, Command::Find);
    typed(&mut workspace, "green");
    workspace.activate(1);
    assert!(!bar_open(&workspace));
    assert_eq!(
        workspace.text_top(&workspace.active_island(&window())),
        28.0
    );
    run(&mut workspace, Command::Find);
    assert_eq!(workspace.search.input.text(), "green");
    assert_eq!(selection(&workspace), 0..5);
    assert_eq!(counter(&mut workspace), "1/2");
    workspace.activate(0);
    assert!(bar_open(&workspace));
    assert_eq!(counter(&mut workspace), "1/1");
}

#[test]
fn matches_are_marked_and_the_current_one_has_a_box() {
    let mut workspace = with_texts(&["ab\nxx ab ab\nab"]);
    run(&mut workspace, Command::Find);
    typed(&mut workspace, "ab");
    let marks = quads(&mut workspace, MATCH);
    assert_eq!(marks.len(), 4);
    // The marks sit in the cells of the matches, below the bars.
    let gutter_left = marks[0].0;
    assert_eq!(marks[1].0 - gutter_left, 3.0 * 8.0);
    assert_eq!(marks[0].1, 56.0);
    assert_eq!(marks[1].1, 72.0);
    assert_eq!(marks[3].1, 88.0);
    assert!(marks.iter().all(|mark| mark.2 == 16.0));
    // The current match has a box of four lines in the cursor's colour.
    let lines = quads(&mut workspace, CURSOR);
    let edges: Vec<_> = lines.iter().filter(|line| line.1 >= 56.0).collect();
    assert!(edges.len() >= 4, "{edges:?}");
    // Beyond the limit nothing is marked and the counter says so.
    let many = "a ".repeat(LIMIT + 1);
    let mut workspace = with_texts(&[&many]);
    run(&mut workspace, Command::Find);
    typed(&mut workspace, "a");
    assert_eq!(counter(&mut workspace), "10000+");
    assert!(quads(&mut workspace, MATCH).is_empty());
    // Stepping still works there: back from the first match, after the
    // note, to the last one and on before it.
    run(&mut workspace, Command::FindPrevious);
    assert_eq!(selection(&workspace), 0..1);
    run(&mut workspace, Command::FindPrevious);
    let last = 2 * LIMIT;
    assert_eq!(selection(&workspace), last..last + 1);
    run(&mut workspace, Command::FindPrevious);
    assert_eq!(selection(&workspace), last - 2..last - 1);
}

#[test]
fn a_new_line_in_the_query_grows_the_bar_and_matches_crlf() {
    let mut workspace = with_texts(&["end;\r\nnext\r\nend;\nnext"]);
    run(&mut workspace, Command::Find);
    typed(&mut workspace, "end;");
    press(&mut workspace, Key::Enter, true, true);
    typed(&mut workspace, "next");
    assert_eq!(workspace.search.input.text(), "end;\nnext");
    assert_eq!(
        workspace.search_height(&workspace.active_island(&window())),
        28.0 + 16.0
    );
    // A line feed in the query matches a CRLF too.
    assert_eq!(counter(&mut workspace), "1/2");
    assert_eq!(selection(&workspace), 0..10);
    // With several lines Up and Down move in the field.
    press(&mut workspace, Key::Up, false, false);
    assert_eq!(
        workspace
            .search
            .input
            .line_and_column(workspace.search.input.caret()),
        (0, 4)
    );
    assert_eq!(selection(&workspace), 0..10);
}

#[test]
fn the_field_has_its_own_clipboard_select_all_and_undo() {
    let mut workspace = with_texts(&["copy me, copy"]);
    let mut platform = TestPlatform::default();
    run(&mut workspace, Command::Find);
    typed(&mut workspace, "copy");
    workspace.handle(
        &Event::Command(Command::SelectAll),
        &window(),
        &mut platform,
    );
    workspace.handle(&Event::Command(Command::Copy), &window(), &mut platform);
    assert_eq!(platform.clipboard.as_deref(), Some("copy"));
    workspace.handle(&Event::Command(Command::Cut), &window(), &mut platform);
    assert!(workspace.search.input.is_empty());
    platform.clipboard = Some("me".to_owned());
    workspace.handle(&Event::Command(Command::Paste), &window(), &mut platform);
    assert_eq!(workspace.search.input.text(), "me");
    assert_eq!(selection(&workspace), 5..7);
    workspace.handle(&Event::Command(Command::Undo), &window(), &mut platform);
    assert!(workspace.search.input.is_empty());
    workspace.handle(&Event::Command(Command::Undo), &window(), &mut platform);
    assert_eq!(workspace.search.input.text(), "copy");
    // The text's own commands wait while the field has the keys.
    assert!(!workspace.handle(
        &Event::Command(Command::DuplicateLine),
        &window(),
        &mut platform
    ));
    assert_eq!(text(&workspace), "copy me, copy");
}

#[test]
fn the_bar_answers_clicks() {
    let mut workspace = with_texts(&["Tab tab TAB"]);
    run(&mut workspace, Command::Find);
    typed(&mut workspace, "tab");
    assert_eq!(counter(&mut workspace), "1/3");
    // The bar starts below the tab bar, 28 pixels down; its toggles sit in
    // the field: Match Case at 124, In Selection at 188.
    assert!(click(&mut workspace, 130.0, 38.0));
    assert!(workspace.search.options.case);
    // The search starts again from the current match: "Tab" no longer
    // matches, the next match does.
    assert_eq!(counter(&mut workspace), "1/1");
    assert_eq!(selection(&workspace), 4..7);
    assert!(click(&mut workspace, 130.0, 38.0));
    assert_eq!(counter(&mut workspace), "2/3");
    // The arrows step.
    click(&mut workspace, 350.0, 38.0);
    assert_eq!(selection(&workspace), 8..11);
    click(&mut workspace, 330.0, 38.0);
    assert_eq!(selection(&workspace), 4..7);
    // A click in the text takes the keys from the field, a click in the
    // field gives them back with the caret at the click.
    click(&mut workspace, 300.0, 60.0);
    assert!(!focused(&workspace));
    typed(&mut workspace, "!");
    assert_eq!(workspace.search.input.text(), "tab");
    // The text starts at 24, after the button of the history.
    click(&mut workspace, 34.0, 38.0);
    assert!(focused(&workspace));
    assert_eq!(workspace.search.input.caret(), 1);
    // The cross closes the bar.
    assert!(click(&mut workspace, 380.0, 38.0));
    assert!(!bar_open(&workspace));
    // The release after it reaches nothing.
    assert_eq!(workspace.pointer.held, None);
}

#[test]
fn edits_of_the_text_find_the_matches_again() {
    let mut workspace = with_texts(&["one"]);
    run(&mut workspace, Command::Find);
    typed(&mut workspace, "o");
    assert_eq!(counter(&mut workspace), "1/1");
    click(&mut workspace, 300.0, 60.0);
    press(&mut workspace, Key::End, false, true);
    typed(&mut workspace, " two");
    assert_eq!(text(&workspace), "one two");
    assert_eq!(counter(&mut workspace), "2 matches");
    assert_eq!(quads(&mut workspace, MATCH).len(), 2);
}

#[test]
fn a_large_text_finds_its_matches_again_once_the_typing_pauses() {
    // Just over a megabyte, with a match at each end.
    let filler = "x".repeat(LARGE_TEXT);
    let start = format!("ab {filler} ab");
    let mut workspace = with_texts(&[&start]);
    run(&mut workspace, Command::Find);
    typed(&mut workspace, "ab");
    assert_eq!(counter(&mut workspace), "1/2");
    assert_eq!(workspace.search_wait(), None);
    // Typing in the text moves the matches along with it at once ...
    click(&mut workspace, 300.0, 60.0);
    typed(&mut workspace, "ab ");
    let last = text(&workspace).len() - 2;
    assert_eq!(counter(&mut workspace), "2 matches");
    let tab = &workspace.tabs[0];
    let list = tab.bar.as_ref().and_then(|bar| bar.list.as_ref());
    assert_eq!(list.expect("a list").matches, [0..2, last..last + 2]);
    // ... and finds them again once the typing has paused.
    let wait = workspace.search_wait().expect("a wake");
    assert!(wait <= PAUSE && wait > PAUSE / 2);
    if let Some(bar) = workspace.tabs[0].bar.as_mut() {
        bar.due = Some(
            std::time::Instant::now()
                .checked_sub(std::time::Duration::from_millis(1))
                .unwrap(),
        );
    }
    assert!(workspace.handle(&Event::Tick, &window(), &mut TestPlatform::default()));
    assert_eq!(counter(&mut workspace), "3 matches");
    assert_eq!(workspace.search_wait(), None);
}

#[test]
fn a_match_that_ends_inside_a_crlf_is_selected_over_it() {
    let mut workspace = with_texts(&["a\r\nb\r\nc"]);
    // The toggles act on an open bar only, as IntelliJ's mnemonics.
    run(&mut workspace, Command::ToggleRegex);
    assert!(!workspace.search.options.regex);
    run(&mut workspace, Command::Find);
    run(&mut workspace, Command::ToggleRegex);
    // `\r` matches the carriage return alone; the cursor may not stand
    // between it and its line feed, so the selection takes both.
    typed(&mut workspace, "\\r");
    assert_eq!(selection(&workspace), 1..3);
    assert_eq!(counter(&mut workspace), "1/2");
    press(&mut workspace, Key::Enter, false, false);
    assert_eq!(selection(&workspace), 4..6);
    assert_eq!(counter(&mut workspace), "2/2");
    // Empty matches are stepped to and leave no selection; the search as
    // you type starts at the match the steps reached.
    press(&mut workspace, Key::Home, false, true);
    press(&mut workspace, Key::End, true, true);
    typed(&mut workspace, "^");
    assert_eq!(selection(&workspace), 6..6);
    assert_eq!(counter(&mut workspace), "3/3");
    press(&mut workspace, Key::Enter, false, false);
    assert_eq!(selection(&workspace), 6..6);
    assert!(matches!(
        note(&workspace),
        Some(Note::End { forward: true, .. })
    ));
    press(&mut workspace, Key::Enter, false, false);
    assert_eq!(selection(&workspace), 0..0);
    press(&mut workspace, Key::Enter, false, false);
    assert_eq!(selection(&workspace), 3..3);
    assert_eq!(counter(&mut workspace), "2/3");
    press(&mut workspace, Key::Enter, true, false);
    assert_eq!(selection(&workspace), 0..0);
}

/// A folder of its own for one test with one file, opened in a window
/// with the file as its tab.
fn folder_window(test: &str, text: &str) -> (std::path::PathBuf, Workspace) {
    let folder =
        std::env::temp_dir().join(format!("bracefly-search-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a temporary folder");
    let file = folder.join("notes.txt");
    std::fs::write(&file, text).expect("the file is written");
    let workspace = Workspace::open(&[folder.clone(), file]).expect("the window opens");
    (folder, workspace)
}

#[test]
fn an_empty_match_inside_a_crlf_is_no_match() {
    // `\w*` finds an empty match between the carriage return and the line
    // feed, where no cursor may stand; the text counts as the same text
    // with line feeds does.
    for (text, second) in [("ab\r\ncd", 4..6), ("ab\ncd", 3..5)] {
        let mut workspace = with_texts(&[text]);
        run(&mut workspace, Command::Find);
        run(&mut workspace, Command::ToggleRegex);
        typed(&mut workspace, "\\w*");
        assert_eq!(selection(&workspace), 0..2);
        assert_eq!(counter(&mut workspace), "1/2");
        press(&mut workspace, Key::Enter, false, false);
        assert_eq!(selection(&workspace), second);
        assert_eq!(counter(&mut workspace), "2/2");
    }
}

#[test]
fn the_tree_keeps_its_keys_while_the_bar_is_open() {
    let (folder, mut workspace) = folder_window("tree", "foo bar foo");
    run(&mut workspace, Command::Find);
    typed(&mut workspace, "foo");
    assert_eq!(selection(&workspace), 0..3);
    // The tree takes the keys, by a click, a key or its menu: typing and
    // the arrows are no longer the field's.
    workspace.keys = Keys::Tree;
    typed(&mut workspace, "x");
    press(&mut workspace, Key::Down, false, false);
    assert_eq!(workspace.search.input.text(), "foo");
    assert_eq!(selection(&workspace), 0..3);
    assert!(!focused(&workspace));
    // Escape in the tree is the tree's: it gives the keys back to the text
    // and leaves the bar open; the next Escape closes the bar.
    press(&mut workspace, Key::Escape, false, false);
    assert!(bar_open(&workspace));
    assert_eq!(workspace.keys, Keys::Text);
    press(&mut workspace, Key::Escape, false, false);
    assert!(!bar_open(&workspace));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_single_edit_of_a_large_text_asks_for_the_wake() {
    let filler = "x".repeat(LARGE_TEXT);
    let mut workspace = with_texts(&[&format!("ab {filler}")]);
    run(&mut workspace, Command::Find);
    typed(&mut workspace, "ab");
    workspace.frame(&window());
    click(&mut workspace, 300.0, 60.0);
    // One key in the text, then nothing: the platform is asked to wake the
    // window when the pause is over.
    let mut platform = TestPlatform::default();
    workspace.handle(&Event::Text("y".to_owned()), &window(), &mut platform);
    let wake = platform.wake.expect("a wake");
    assert!(wake <= PAUSE && wake > PAUSE / 2);
}

#[test]
fn a_bar_opened_by_find_next_searches_from_the_cursor() {
    let mut workspace = with_texts(&["bar foo bar"]);
    run(&mut workspace, Command::Find);
    typed(&mut workspace, "foo");
    press(&mut workspace, Key::Escape, false, false);
    place(&workspace, 8);
    // No "foo" after the cursor: the bar opens with the note only.
    run(&mut workspace, Command::FindNext);
    assert!(bar_open(&workspace) && !focused(&workspace));
    assert_eq!(selection(&workspace), 8..8);
    let bar = workspace.tabs[0].bar.as_ref().expect("an open bar");
    assert_eq!(bar.origin.0, 8);
    // A click gives the field the keys; a new query is searched from the
    // cursor, not from the top.
    click(&mut workspace, 20.0, 38.0);
    assert!(focused(&workspace));
    run(&mut workspace, Command::SelectAll);
    typed(&mut workspace, "bar");
    assert_eq!(selection(&workspace), 8..11);
    // The same after the cursor moved in the text while the bar was open:
    // from the start of the text the first "bar" is the one at 0.
    click(&mut workspace, 300.0, 60.0);
    place(&workspace, 0);
    click(&mut workspace, 20.0, 38.0);
    run(&mut workspace, Command::SelectAll);
    typed(&mut workspace, "bar");
    assert_eq!(selection(&workspace), 0..3);
}
