//! Tests of Replace in the file: the row, Replace, Replace All
//! and Exclude, the replacement's syntax and errors, In Selection, undo from
//! the fields and the keys.

use super::super::bar::{LARGE_TEXT, LIMIT, PAUSE};
use super::super::tests::{
    bar_open, click, counter, note, place, press, quads, run, select, selection, text, typed,
    window, with_texts,
};
use super::super::{Focus, Note, compile};
use crate::regex::Haystack;
use crate::searching::counts;
use crate::testing::{Random, TestPlatform};
use crate::ui::{App, Command, Event, Key};
use crate::workspace::Workspace;

/// The active tab's bar.
fn focus(workspace: &Workspace) -> Focus {
    workspace.tabs[workspace.tabs.active_index()]
        .bar
        .as_ref()
        .map_or(Focus::Text, |bar| bar.focus)
}

/// A window with `content`, the row of Replace open and `query` typed.
fn replacing(content: &str, query: &str, replacement: &str) -> Workspace {
    let mut workspace = with_texts(&[content]);
    run(&mut workspace, Command::Replace);
    typed(&mut workspace, query);
    press(&mut workspace, Key::Tab, false, false);
    typed(&mut workspace, replacement);
    workspace
}

/// What the bar says when it is an error.
fn error(workspace: &Workspace) -> Option<String> {
    let tab = &workspace.tabs[workspace.tabs.active_index()];
    let doc = tab.doc();
    let bar = tab.bar.as_ref()?;
    bar.note_text(&doc.view, &workspace.search, workspace.language)
        .filter(|(_, error)| *error)
        .map(|(text, _)| text)
}

#[test]
fn replace_opens_a_second_row_and_tab_goes_between_the_fields() {
    let mut workspace = with_texts(&["one two one"]);
    run(&mut workspace, Command::Find);
    let one_row = workspace.search_height(&workspace.active_island(&window()));
    assert_eq!(one_row, 28.0);
    run(&mut workspace, Command::Replace);
    assert_eq!(focus(&workspace), Focus::Query);
    // The second row takes its field and the space above it.
    assert_eq!(
        workspace.search_height(&workspace.active_island(&window())),
        28.0 + 25.0
    );
    typed(&mut workspace, "one");
    press(&mut workspace, Key::Tab, false, false);
    assert_eq!(focus(&workspace), Focus::Replacement);
    typed(&mut workspace, "1");
    assert_eq!(workspace.search.input.text(), "one");
    assert_eq!(workspace.search.replacement.text(), "1");
    press(&mut workspace, Key::Tab, true, false);
    assert_eq!(focus(&workspace), Focus::Query);
    // A new line in the replacement makes its field grow.
    press(&mut workspace, Key::Tab, false, false);
    press(&mut workspace, Key::Enter, true, true);
    assert_eq!(workspace.search.replacement.text(), "1\n");
    assert_eq!(
        workspace.search_height(&workspace.active_island(&window())),
        28.0 + 25.0 + 16.0
    );
    // Find closes the row again; without it Tab does nothing.
    run(&mut workspace, Command::Find);
    assert_eq!(
        workspace.search_height(&workspace.active_island(&window())),
        28.0
    );
    press(&mut workspace, Key::Tab, false, false);
    assert_eq!(focus(&workspace), Focus::Query);
}

#[test]
fn a_field_without_a_text_says_what_goes_into_it() {
    let mut workspace = with_texts(&["one two one"]);
    run(&mut workspace, Command::Replace);
    // The letters of the bar in the order in which they were drawn.
    let shown = |workspace: &mut Workspace| {
        let glyphs = workspace.frame(&window()).glyphs;
        glyphs
            .iter()
            .map(|glyph| glyph.character)
            .collect::<String>()
    };
    let empty = shown(&mut workspace);
    let has = |text: &str, hint: &str| text.matches(hint).count() == 1;
    assert!(
        has(&empty, "Search") && has(&empty, "Replacewith"),
        "{empty}"
    );
    typed(&mut workspace, "two");
    let half = shown(&mut workspace);
    assert!(!has(&half, "Search") && has(&half, "Replacewith"), "{half}");
    press(&mut workspace, Key::Tab, false, false);
    typed(&mut workspace, "2");
    let full = shown(&mut workspace);
    assert!(
        !has(&full, "Search") && !has(&full, "Replacewith"),
        "{full}"
    );
}

#[test]
fn replace_takes_the_current_match_and_goes_to_the_next() {
    let mut workspace = replacing("one two one three one", "one", "1");
    assert_eq!(selection(&workspace), 0..3);
    press(&mut workspace, Key::Enter, false, false);
    assert_eq!(text(&workspace), "1 two one three one");
    assert_eq!(selection(&workspace), 6..9);
    assert_eq!(counter(&mut workspace), "1/2");
    run(&mut workspace, Command::ReplaceMatch);
    assert_eq!(text(&workspace), "1 two 1 three one");
    assert_eq!(selection(&workspace), 14..17);
    // Without a match selected it only goes to the next one.
    place(&mut workspace, 2);
    run(&mut workspace, Command::ReplaceMatch);
    assert_eq!(text(&workspace), "1 two 1 three one");
    assert_eq!(selection(&workspace), 14..17);
    run(&mut workspace, Command::ReplaceMatch);
    assert_eq!(text(&workspace), "1 two 1 three 1");
    assert_eq!(counter(&mut workspace), "No matches");
    // Nothing is left: no more changes.
    assert!(!run(&mut workspace, Command::ReplaceMatch));
    assert_eq!(text(&workspace), "1 two 1 three 1");
}

#[test]
fn the_new_text_is_not_searched_and_the_end_is_noted_before_the_start() {
    let mut workspace = replacing("ab ab", "ab", "abab");
    place(&mut workspace, 3);
    run(&mut workspace, Command::FindNext);
    assert_eq!(selection(&workspace), 3..5);
    run(&mut workspace, Command::ReplaceMatch);
    assert_eq!(text(&workspace), "ab abab");
    assert!(matches!(
        note(&workspace),
        Some(Note::End { forward: true, .. })
    ));
    assert_eq!(selection(&workspace), 7..7);
    // The next press starts at the top, the one after it replaces there.
    run(&mut workspace, Command::ReplaceMatch);
    assert_eq!(selection(&workspace), 0..2);
    run(&mut workspace, Command::ReplaceMatch);
    assert_eq!(text(&workspace), "abab abab");
    assert_eq!(selection(&workspace), 5..7);
}

#[test]
fn what_the_bar_says_is_over_with_a_click_into_the_text() {
    for secondary in [false, true] {
        let mut workspace = replacing("one two one", "one", "1");
        run(&mut workspace, Command::ReplaceAll);
        assert_eq!(note(&workspace), Some(Note::Replaced(2)));
        if secondary {
            let event = Event::ContextMenu(Some((200.0, 120.0)));
            workspace.handle(&event, &window(), &mut TestPlatform::default());
        } else {
            click(&mut workspace, 200.0, 120.0);
        }
        assert_eq!(note(&workspace), None, "{secondary}");
    }
}

#[test]
fn replace_all_is_one_step_of_undo_and_says_how_many() {
    let mut workspace = replacing("a-b-c\r\na-d", "-", "+\n");
    // The line feed of the field becomes the ending of the file.
    let tab = &workspace.tabs[0];
    tab.doc_mut().view.line_ending = crate::file::LineEnding::CrLf;
    workspace.search.replacement.set("+\n");
    run(&mut workspace, Command::ReplaceAll);
    assert_eq!(text(&workspace), "a+\r\nb+\r\nc\r\na+\r\nd");
    assert_eq!(note(&workspace), Some(Note::Replaced(3)));
    // Undo in the field takes the replacing back, not the field's typing,
    // and Redo brings it back.
    run(&mut workspace, Command::Undo);
    assert_eq!(text(&workspace), "a-b-c\r\na-d");
    assert_eq!(workspace.search.replacement.text(), "+\n");
    run(&mut workspace, Command::Redo);
    assert_eq!(text(&workspace), "a+\r\nb+\r\nc\r\na+\r\nd");
    run(&mut workspace, Command::Undo);
    // Nothing of the replacing is left to take back: the field's own undo.
    run(&mut workspace, Command::Undo);
    assert_eq!(text(&workspace), "a-b-c\r\na-d");
    assert_ne!(workspace.search.replacement.text(), "+\n");
}

#[test]
fn undo_after_typing_in_a_field_is_the_fields() {
    let mut workspace = replacing("x x", "x", "y");
    run(&mut workspace, Command::ReplaceMatch);
    run(&mut workspace, Command::ReplaceMatch);
    assert_eq!(text(&workspace), "y y");
    run(&mut workspace, Command::Undo);
    run(&mut workspace, Command::Undo);
    assert_eq!(text(&workspace), "x x");
    run(&mut workspace, Command::Redo);
    assert_eq!(text(&workspace), "y x");
    typed(&mut workspace, "z");
    run(&mut workspace, Command::Undo);
    assert_eq!(text(&workspace), "y x");
    assert_eq!(workspace.search.replacement.text(), "y");
}

#[test]
fn undo_in_a_field_leaves_other_edits_of_the_text_alone() {
    let mut workspace = replacing("x x", "x", "y");
    run(&mut workspace, Command::ReplaceAll);
    // Something typed in the text since: Undo in a field is the field's.
    workspace.leave_search();
    place(&mut workspace, 3);
    typed(&mut workspace, "z");
    assert_eq!(text(&workspace), "y yz");
    click(&mut workspace, 20.0, 65.0);
    assert_eq!(focus(&workspace), Focus::Replacement);
    run(&mut workspace, Command::Undo);
    assert_eq!(text(&workspace), "y yz");
    assert_eq!(workspace.search.replacement.text(), "");
}

#[test]
fn the_places_of_the_bar_survive_more_changes_than_the_record_keeps() {
    // Places so far apart that they stay changes of their own, more than
    // the 4,096 that the text remembers.
    let line = format!("ab{}", " ".repeat(520));
    let mut workspace = with_texts(&[&format!("{}q ab q", line.repeat(4200))]);
    run(&mut workspace, Command::Replace);
    typed(&mut workspace, "ab");
    assert_eq!(selection(&workspace), 0..2);
    run(&mut workspace, Command::ExcludeMatch);
    // The cursor goes to the last "q" and the keys back into the query.
    workspace.leave_search();
    let end = text(&workspace).len();
    place(&mut workspace, end - 1);
    click(&mut workspace, 20.0, 38.0);
    run(&mut workspace, Command::ReplaceAll);
    assert_eq!(note(&workspace), Some(Note::Replaced(4200)));
    // The first match is still excluded, and the search as you type still
    // starts at the last "q".
    assert!(!run(&mut workspace, Command::ReplaceAll));
    run(&mut workspace, Command::SelectAll);
    typed(&mut workspace, "q");
    let end = text(&workspace).len();
    assert_eq!(selection(&workspace), end - 1..end);
    assert!(text(&workspace).starts_with("ab "));
}

#[test]
fn a_regular_expression_puts_its_groups_into_the_replacement() {
    let mut workspace = replacing("a=1, bc=2", "", "");
    run(&mut workspace, Command::ToggleRegex);
    press(&mut workspace, Key::Tab, false, false);
    typed(&mut workspace, r"(\w+)=(\d)");
    press(&mut workspace, Key::Tab, false, false);
    typed(&mut workspace, r"$2:\U$1");
    assert_eq!(error(&workspace), None);
    run(&mut workspace, Command::ReplaceMatch);
    assert_eq!(text(&workspace), "1:A, bc=2");
    run(&mut workspace, Command::ReplaceAll);
    assert_eq!(text(&workspace), "1:A, 2:BC");
    // An error in the replacement is said, and nothing is replaced.
    run(&mut workspace, Command::Undo);
    typed(&mut workspace, "$9");
    let message = error(&workspace).expect("an error");
    assert!(message.contains('9'), "{message}");
    assert!(!run(&mut workspace, Command::ReplaceAll));
    assert!(!run(&mut workspace, Command::ReplaceMatch));
    assert_eq!(text(&workspace), "1:A, bc=2");
    // Without Regex the same text is taken as written.
    run(&mut workspace, Command::ToggleRegex);
    assert_eq!(error(&workspace), None);
}

#[test]
fn empty_matches_are_replaced_one_by_one_and_all_at_once() {
    let mut workspace = replacing("a\nb\n", "", "");
    run(&mut workspace, Command::ToggleRegex);
    press(&mut workspace, Key::Tab, false, false);
    typed(&mut workspace, "^");
    press(&mut workspace, Key::Tab, false, false);
    typed(&mut workspace, "// ");
    run(&mut workspace, Command::ReplaceMatch);
    assert_eq!(text(&workspace), "// a\nb\n");
    assert_eq!(selection(&workspace), 5..5);
    run(&mut workspace, Command::Undo);
    run(&mut workspace, Command::ReplaceAll);
    assert_eq!(text(&workspace), "// a\n// b\n// ");
    assert_eq!(note(&workspace), Some(Note::Replaced(3)));
}

/// The lines through excluded matches in the text of a window with two
/// rows in its bar.
fn struck(workspace: &mut Workspace) -> usize {
    quads(workspace, crate::theme::DARK.text)
        .iter()
        .filter(|quad| quad.1 >= 81.0)
        .count()
}

#[test]
fn excluded_matches_stay_and_are_struck_through() {
    let mut workspace = replacing("ab ab ab ab", "ab", "x");
    run(&mut workspace, Command::FindNext);
    assert_eq!(selection(&workspace), 3..5);
    // Exclude goes on to the next match, as in IntelliJ.
    run(&mut workspace, Command::ExcludeMatch);
    assert_eq!(selection(&workspace), 6..8);
    assert_eq!(struck(&mut workspace), 1);
    // Exclude again takes it in.
    select(&mut workspace, 3..5);
    run(&mut workspace, Command::ExcludeMatch);
    assert_eq!(struck(&mut workspace), 0);
    select(&mut workspace, 3..5);
    run(&mut workspace, Command::ExcludeMatch);
    // Replace passes an excluded match by; edits move it along.
    select(&mut workspace, 0..2);
    run(&mut workspace, Command::ReplaceMatch);
    assert_eq!(text(&workspace), "x ab ab ab");
    assert_eq!(selection(&workspace), 2..4);
    run(&mut workspace, Command::ReplaceMatch);
    assert_eq!(text(&workspace), "x ab ab ab");
    assert_eq!(selection(&workspace), 5..7);
    run(&mut workspace, Command::ReplaceAll);
    assert_eq!(text(&workspace), "x ab x x");
    assert_eq!(note(&workspace), Some(Note::Replaced(2)));
    assert!(!run(&mut workspace, Command::ReplaceAll));
    // Another query does not know it, the same one does again.
    press(&mut workspace, Key::Tab, false, false);
    press(&mut workspace, Key::Backspace, false, false);
    assert_eq!(counter(&mut workspace), "1/1");
    assert_eq!(struck(&mut workspace), 0);
    typed(&mut workspace, "b");
    assert_eq!(struck(&mut workspace), 1);
    assert!(!run(&mut workspace, Command::ReplaceAll));
    // The exclusion ends with the bar.
    press(&mut workspace, Key::Escape, false, false);
    run(&mut workspace, Command::Replace);
    assert_eq!(struck(&mut workspace), 0);
    run(&mut workspace, Command::ReplaceAll);
    assert_eq!(text(&workspace), "x x x x");
}

#[test]
fn the_match_around_the_cursor_is_the_current_one() {
    let mut workspace = replacing("one two one", "one", "1");
    // A click into a match, here with the cursor in the second one.
    place(&mut workspace, 9);
    assert_eq!(counter(&mut workspace), "2/2");
    run(&mut workspace, Command::ReplaceMatch);
    assert_eq!(text(&workspace), "one two 1");
    // Right behind a match the cursor is no longer in it.
    place(&mut workspace, 3);
    assert_eq!(counter(&mut workspace), "1 match");
    place(&mut workspace, 0);
    assert_eq!(counter(&mut workspace), "1/1");
}

#[test]
fn preserve_case_gives_the_replacement_the_case_of_the_match() {
    let mut workspace = replacing("Total total TOTAL", "total", "sum");
    run(&mut workspace, Command::TogglePreserveCase);
    run(&mut workspace, Command::ReplaceAll);
    assert_eq!(text(&workspace), "Sum sum SUM");
}

#[test]
fn a_selection_over_several_lines_becomes_the_scope() {
    let mut workspace = with_texts(&["ab\nab\nab\nab"]);
    run(&mut workspace, Command::Find);
    typed(&mut workspace, "zz");
    press(&mut workspace, Key::Escape, false, false);
    select(&mut workspace, 3..8);
    run(&mut workspace, Command::Replace);
    assert_eq!(workspace.search.input.text(), "");
    typed(&mut workspace, "ab");
    assert_eq!(counter(&mut workspace), "1/2");
    press(&mut workspace, Key::Tab, false, false);
    typed(&mut workspace, "long");
    run(&mut workspace, Command::ReplaceAll);
    assert_eq!(text(&workspace), "ab\nlong\nlong\nab");
    // The scope grew with its text.
    press(&mut workspace, Key::Tab, false, false);
    run(&mut workspace, Command::SelectAll);
    typed(&mut workspace, "o");
    assert_eq!(counter(&mut workspace), "1/2");
    // The key of Replace switches In Selection while a field has the keys.
    run(&mut workspace, Command::Replace);
    run(&mut workspace, Command::SelectAll);
    typed(&mut workspace, "ab");
    assert_eq!(counter(&mut workspace), "2/2");
    assert_eq!(selection(&workspace), 13..15);
    // From the text it brings the keys back into the query.
    click(&mut workspace, 300.0, 90.0);
    assert_eq!(focus(&workspace), Focus::Text);
    run(&mut workspace, Command::Replace);
    assert_eq!(focus(&workspace), Focus::Query);
}

#[test]
fn the_search_goes_on_from_the_same_place_after_replace_all() {
    // The search as you type starts at the second "x", which moves to the
    // left as the words before it go.
    let mut workspace = with_texts(&["aaaa x aaaa x"]);
    place(&mut workspace, 12);
    run(&mut workspace, Command::Replace);
    typed(&mut workspace, "aaaa");
    run(&mut workspace, Command::ReplaceAll);
    assert_eq!(text(&workspace), " x  x");
    run(&mut workspace, Command::SelectAll);
    typed(&mut workspace, "x");
    assert_eq!(selection(&workspace), 4..5);
}

#[test]
fn the_commands_of_the_row_need_the_row() {
    let mut workspace = with_texts(&["ab ab"]);
    run(&mut workspace, Command::Find);
    typed(&mut workspace, "ab");
    for command in [
        Command::ReplaceMatch,
        Command::ReplaceAll,
        Command::ExcludeMatch,
        Command::TogglePreserveCase,
    ] {
        assert!(!run(&mut workspace, command), "{command:?}");
    }
    assert_eq!(text(&workspace), "ab ab");
    assert!(!workspace.search.preserve_case);
    // On macOS one key is In Selection in the search and Preserve Case in
    // the row of Replace.
    run(&mut workspace, Command::InSelectionOrPreserveCase);
    assert_eq!(note(&workspace), Some(Note::NoSelection));
    run(&mut workspace, Command::Replace);
    run(&mut workspace, Command::InSelectionOrPreserveCase);
    assert!(workspace.search.preserve_case);
    run(&mut workspace, Command::TogglePreserveCase);
    assert!(!workspace.search.preserve_case);
}

#[test]
fn a_replaced_text_is_noted_for_saving() {
    let mut workspace = replacing("ab", "ab", "c");
    assert!(workspace.tabs[0].doc().unsaved.is_none());
    run(&mut workspace, Command::ReplaceAll);
    assert!(workspace.tabs[0].doc().unsaved.is_some());
    assert!(workspace.tabs[0].doc().view.modified);
    assert!(bar_open(&workspace));
}

#[test]
fn replacing_in_a_large_text_finds_the_rest_again_after_the_pause() {
    let filler = "x".repeat(LARGE_TEXT);
    let mut workspace = replacing(&format!("ab ab {filler} ab"), "ab", "c");
    let mut platform = TestPlatform::default();
    workspace.handle(
        &Event::Command(Command::ReplaceMatch),
        &window(),
        &mut platform,
    );
    // The list moved along without the replaced match, and the platform
    // wakes the window for the search after the pause.
    assert_eq!(selection(&workspace), 2..4);
    assert_eq!(counter(&mut workspace), "1/2");
    let is_pause = |wait| wait <= PAUSE && wait > PAUSE / 2;
    assert!(workspace.search_wait().is_some_and(is_pause));
    assert!(platform.wake.is_some());
    // Replace All does not wait.
    run(&mut workspace, Command::ReplaceAll);
    assert_eq!(counter(&mut workspace), "No matches");
    assert_eq!(text(&workspace), format!("c c {filler} c"));
}

#[test]
fn a_match_changed_a_moment_ago_in_a_large_text_is_not_replaced() {
    let filler = "x".repeat(LARGE_TEXT);
    let mut workspace = replacing(&format!("abc {filler} abc"), "abc", "!");
    // The list still holds the first match, moved along with the typing,
    // when Replace comes within the pause.
    place(&mut workspace, 1);
    workspace.leave_search();
    typed(&mut workspace, "-");
    // However long the frames of this test take, the pause is not over.
    if let Some(bar) = workspace.tabs[0].bar.as_mut() {
        bar.due = Some(std::time::Instant::now() + std::time::Duration::from_secs(600));
    }
    assert_eq!(counter(&mut workspace), "1/2");
    run(&mut workspace, Command::ReplaceMatch);
    let end = text(&workspace).len();
    assert_eq!(&text(&workspace)[..5], "a-bc ");
    // It goes to the match that is one.
    assert_eq!(selection(&workspace), end - 3..end);
    run(&mut workspace, Command::ReplaceMatch);
    assert_eq!(text(&workspace), format!("a-bc {filler} !"));
}

#[test]
fn exclude_goes_on_from_the_match_the_cursor_is_in() {
    let mut workspace = replacing("ab ab", "ab", "x");
    // The cursor at the start of the first match, nothing selected.
    place(&mut workspace, 0);
    run(&mut workspace, Command::ExcludeMatch);
    assert_eq!(selection(&workspace), 3..5);
    run(&mut workspace, Command::ReplaceAll);
    assert_eq!(text(&workspace), "ab x");
}

#[test]
fn the_buttons_of_the_row_answer_clicks() {
    let mut workspace = replacing("ab ab ab", "ab", "x");
    // The row's fields are narrower in this window, and only the buttons
    // that fit are there.
    let places = workspace
        .search_places(&workspace.active_island(&window()))
        .expect("an open bar");
    let row = places.replace.expect("the row of Replace");
    let middle = |rect: crate::frame::Rect| (rect.x + 4.0, 28.0 + rect.y + 4.0);
    let (command, button) = row.buttons[0];
    assert_eq!(command, Command::ReplaceMatch);
    let (x, y) = middle(button);
    click(&mut workspace, x, y);
    assert_eq!(text(&workspace), "x ab ab");
    let (x, y) = middle(row.preserve.expect("the toggle"));
    click(&mut workspace, x, y);
    assert!(workspace.search.preserve_case);
    // The fields are clicked in their text, right of their buttons.
    let (_, y) = middle(places.query.field);
    click(&mut workspace, places.query.text.left, y);
    assert_eq!(focus(&workspace), Focus::Query);
    let (_, y) = middle(row.field.field);
    click(&mut workspace, row.field.text.left, y);
    assert_eq!(focus(&workspace), Focus::Replacement);
}

/// A window with `content` and Replace open with a regular expression.
fn replacing_regex(content: &str, query: &str, replacement: &str) -> Workspace {
    let mut workspace = with_texts(&[content]);
    run(&mut workspace, Command::Replace);
    run(&mut workspace, Command::ToggleRegex);
    typed(&mut workspace, query);
    press(&mut workspace, Key::Tab, false, false);
    typed(&mut workspace, replacement);
    workspace
}

#[test]
fn an_empty_match_is_replaced_once_and_the_next_press_starts_over() {
    let mut workspace = replacing_regex("a\nb", "$", ";");
    run(&mut workspace, Command::ReplaceMatch);
    run(&mut workspace, Command::ReplaceMatch);
    assert_eq!(text(&workspace), "a;\nb;");
    assert!(matches!(note(&workspace), Some(Note::End { .. })));
    // The end of the text still matches, but it is done: the next press
    // goes to the top and changes nothing.
    run(&mut workspace, Command::ReplaceMatch);
    assert_eq!(text(&workspace), "a;\nb;");
    assert_eq!(selection(&workspace), 2..2);
    let mut workspace = replacing_regex("a\nb", ".*", "\"$0\"");
    for _ in 0..3 {
        run(&mut workspace, Command::ReplaceMatch);
    }
    assert_eq!(text(&workspace), "\"a\"\n\"b\"");
    // At the end of a line whose text is one match there is no other.
    let mut workspace = replacing_regex("a\nb", ".*", "\"$0\"");
    place(&mut workspace, 1);
    run(&mut workspace, Command::ReplaceMatch);
    assert_eq!(text(&workspace), "a\nb");
    assert_eq!(selection(&workspace), 2..3);
}

#[test]
fn a_scope_of_whole_lines_leaves_the_next_line_alone() {
    for (query, first, replacement, expected) in [
        ("^", 0, "// ", "// a\n// b\nc\nd"),
        (".*", 0, "<$0>", "<a>\n<b>\nc\nd"),
        ("$", 1, ";", "a;\nb;\nc\nd"),
    ] {
        // Two lines selected with Shift and Down end where c starts.
        let mut workspace = with_texts(&["a\nb\nc\nd"]);
        select(&mut workspace, 0..4);
        run(&mut workspace, Command::Replace);
        run(&mut workspace, Command::ToggleRegex);
        typed(&mut workspace, query);
        press(&mut workspace, Key::Tab, false, false);
        typed(&mut workspace, replacement);
        run(&mut workspace, Command::ReplaceAll);
        assert_eq!(text(&workspace), expected, "all of {query}");
        // One by one the same, and no press beyond the scope changes more.
        run(&mut workspace, Command::Undo);
        place(&mut workspace, first);
        run(&mut workspace, Command::ReplaceMatch);
        run(&mut workspace, Command::ReplaceMatch);
        assert!(matches!(note(&workspace), Some(Note::End { .. })));
        run(&mut workspace, Command::ReplaceMatch);
        assert_eq!(text(&workspace), expected, "one by one {query}");
    }
}

#[test]
fn undo_brings_the_scope_and_the_exclusions_back() {
    // Without a replacement the matches leave nothing to move along.
    let mut workspace = with_texts(&["ab\nab\nab\nab"]);
    select(&mut workspace, 3..8);
    run(&mut workspace, Command::Replace);
    typed(&mut workspace, "ab");
    for undo_in_text in [false, true] {
        run(&mut workspace, Command::ReplaceAll);
        assert_eq!(text(&workspace), "ab\n\n\nab");
        if undo_in_text {
            workspace.leave_search();
        }
        run(&mut workspace, Command::Undo);
        assert_eq!(text(&workspace), "ab\nab\nab\nab");
        assert!(counter(&mut workspace).ends_with("/2"));
    }
    let mut workspace = replacing("abab", "ab", "");
    select(&mut workspace, 2..4);
    run(&mut workspace, Command::ExcludeMatch);
    for _ in 0..2 {
        run(&mut workspace, Command::ReplaceAll);
        assert_eq!(text(&workspace), "ab");
        run(&mut workspace, Command::Undo);
        assert_eq!(text(&workspace), "abab");
    }
    // Redo knows them too.
    run(&mut workspace, Command::Redo);
    assert!(!run(&mut workspace, Command::ReplaceAll));
    assert_eq!(text(&workspace), "ab");
}

#[test]
fn undo_brings_the_exclusions_back_among_very_many_matches() {
    let mut workspace = replacing(&"ab ".repeat(6000), "ab", "x");
    run(&mut workspace, Command::FindNext);
    run(&mut workspace, Command::ExcludeMatch);
    for _ in 0..2 {
        run(&mut workspace, Command::ReplaceAll);
        assert_eq!(note(&workspace), Some(Note::Replaced(5999)));
        assert!(text(&workspace).starts_with("x ab x"));
        run(&mut workspace, Command::Undo);
    }
    run(&mut workspace, Command::Redo);
    assert!(text(&workspace).starts_with("x ab x"));
    assert!(!run(&mut workspace, Command::ReplaceAll));
}

#[test]
fn the_steps_never_take_a_part_of_a_match() {
    let mut workspace = replacing_regex("foo bar baz", r"\w+", "X");
    select(&mut workspace, 0..3);
    run(&mut workspace, Command::ExcludeMatch);
    // The cursor inside the excluded word: on to the next word, not to the
    // rest of this one.
    place(&mut workspace, 1);
    run(&mut workspace, Command::ReplaceMatch);
    assert_eq!(selection(&workspace), 4..7);
    place(&mut workspace, 5);
    run(&mut workspace, Command::FindNext);
    assert_eq!(selection(&workspace), 8..11);
    // Beyond the matches that the bar lists the same.
    let words = "word ".repeat(LIMIT + 10);
    let mut workspace = replacing_regex(&words, r"\w+", "X");
    let at = 5 * (LIMIT + 5);
    place(&mut workspace, at + 2);
    run(&mut workspace, Command::ReplaceMatch);
    assert_eq!(text(&workspace), words);
    assert_eq!(selection(&workspace), at + 5..at + 9);
    run(&mut workspace, Command::ReplaceMatch);
    assert_eq!(&text(&workspace)[at..at + 13], "word X word w");
    run(&mut workspace, Command::FindPrevious);
    run(&mut workspace, Command::FindPrevious);
    assert_eq!(selection(&workspace), at..at + 4);
}

#[test]
fn text_typed_right_beside_an_excluded_match_leaves_it_excluded() {
    let mut workspace = replacing("ab ab ab", "ab", "x");
    select(&mut workspace, 3..5);
    run(&mut workspace, Command::ExcludeMatch);
    workspace.leave_search();
    for (at, character) in [(3, "("), (6, ")")] {
        place(&mut workspace, at);
        typed(&mut workspace, character);
    }
    assert_eq!(text(&workspace), "ab (ab) ab");
    run(&mut workspace, Command::ReplaceAll);
    assert_eq!(text(&workspace), "x (ab) x");
}

#[test]
fn replacing_keeps_the_line_endings_of_a_crlf_file() {
    for (query, replacement, expected) in [
        (r";[^;\n]*", "", "a\r\nc\r\n"),
        (r"[^\S\n]+$", "", "a;b\r\nc;d\r\n"),
        (r";(.*)\s", "/$1 ", "a/b c/d "),
        ("(?s);.*$", "!", "a!"),
    ] {
        let mut workspace = replacing_regex("a;b\r\nc;d\r\n", query, replacement);
        run(&mut workspace, Command::ReplaceAll);
        assert_eq!(text(&workspace), expected, "{query}");
    }
}

#[test]
fn undo_in_a_field_minds_what_was_typed_in_another_tab() {
    let mut workspace = with_texts(&["x", "x"]);
    run(&mut workspace, Command::Replace);
    typed(&mut workspace, "x");
    press(&mut workspace, Key::Tab, false, false);
    typed(&mut workspace, "y");
    run(&mut workspace, Command::ReplaceAll);
    workspace.activate(1);
    run(&mut workspace, Command::Replace);
    press(&mut workspace, Key::Tab, false, false);
    typed(&mut workspace, "z");
    workspace.activate(0);
    // The last thing done was to type: that is taken back.
    run(&mut workspace, Command::Undo);
    assert_eq!(text(&workspace), "y");
}

#[test]
fn the_fields_stay_readable_in_a_narrow_window() {
    let mut workspace = with_texts(&["ab"]);
    run(&mut workspace, Command::Replace);
    for (language, cells, count) in [
        (crate::ui::Language::English, 60, 2),
        (crate::ui::Language::German, 60, 2),
        (crate::ui::Language::German, 120, 3),
    ] {
        workspace.language = language;
        let narrow = crate::frame::Viewport {
            width: 8 * cells,
            ..window()
        };
        let places = workspace
            .search_places(&workspace.active_island(&narrow))
            .expect("an open bar");
        let row = places.replace.expect("the row of Replace");
        assert!(
            places.query.field.width >= 32.0 * 8.0,
            "{language:?} {cells}"
        );
        assert_eq!(row.buttons.len(), count, "{language:?} {cells}");
    }
}

#[test]
fn within_the_pause_the_steps_go_only_to_matches() {
    let filler = "x".repeat(LARGE_TEXT);
    let mut workspace = replacing(&format!("abc {filler} abc abc"), "abc", "!");
    let end = text(&workspace).len();
    // The match before the last one is changed, and the list has only moved
    // along: the step back passes it by.
    workspace.leave_search();
    place(&mut workspace, end - 5);
    typed(&mut workspace, "-");
    if let Some(bar) = workspace.tabs[0].bar.as_mut() {
        bar.due = Some(std::time::Instant::now() + std::time::Duration::from_secs(600));
    }
    place(&mut workspace, end - 2);
    run(&mut workspace, Command::FindPrevious);
    assert_eq!(selection(&workspace), 0..3);
}

/// What must hold for the bar and its text after every event.
fn check(workspace: &mut Workspace, history: &[String]) {
    workspace.frame(&window());
    let tab = &workspace.tabs[0];
    let doc = tab.doc();
    let view = &doc.view;
    let text = view.text.to_string();
    let place = |at: usize| {
        assert!(text.is_char_boundary(at), "{at} in {text:?}: {history:?}");
    };
    for at in [view.cursor, view.selected().map_or(0, |range| range.start)] {
        place(at);
        assert_eq!(view.settled(at..at), at..at, "{text:?}: {history:?}");
    }
    let Some(bar) = &tab.bar else {
        return;
    };
    let range = bar.range(view);
    place(range.start);
    place(range.end);
    let mut last = 0;
    let matches = &bar.list.as_ref().expect("a list").matches;
    for found in matches {
        assert!(found.start >= last, "{matches:?}: {history:?}");
        assert!(range.start <= found.start && found.end <= range.end);
        assert!(
            bar.is_match(view, found),
            "{found:?} in {text:?}: {history:?}"
        );
        last = found.end;
    }
    // The list is what the engine finds in the same place in one go.
    let (query, options) = workspace.search.query();
    let mut fresh = Vec::new();
    if let Ok(regex) = compile(&query, options)
        && !query.is_empty()
    {
        let whole = Haystack::new(&text);
        let mut cache = regex.cache();
        let found = regex.find_iter_in(&mut cache, &whole, range.clone());
        fresh.extend(found.filter(|found| counts(&view.text, found, &range)));
    }
    assert_eq!(*matches, fresh, "{text:?}: {history:?}");
    for excluded in &bar.excluded.0 {
        place(excluded.start);
        place(excluded.end);
    }
    if let Some(found) = bar.current_match(view) {
        assert!(bar.is_match(view, &found), "{found:?}: {history:?}");
    }
}

/// Random things done with the bar, from `seed`.
fn random_use(seed: u64) {
    const PIECES: &[&str] = &[
        "a",
        "ab",
        " ",
        "\r\n",
        "\u{E4}",
        "\u{1F600}",
        "b",
        "ab ",
        "\n",
    ];
    const QUERIES: &[&str] = &[
        "a", "ab", "b", " ", "^", "$", ".*", "\\w*", "[^\\n]", "\\s", "a|", "(a)(b)?", "\\b", "x*",
        "(", "\u{E4}", "\\B",
    ];
    const NEW: &[&str] = &[
        "", "b", "aa", "\u{F6}", "$0", "\\n", "$1", "<$0>", "\\U$0", "a b",
    ];
    const COMMANDS: &[Command] = &[
        Command::ReplaceMatch,
        Command::ReplaceMatch,
        Command::ReplaceAll,
        Command::ExcludeMatch,
        Command::FindNext,
        Command::FindPrevious,
        Command::ToggleRegex,
        Command::ToggleMatchCase,
        Command::ToggleWholeWords,
        Command::ToggleInSelection,
        Command::TogglePreserveCase,
        Command::Undo,
        Command::Redo,
        Command::Replace,
        Command::Find,
    ];
    let mut random = Random(seed);
    for _ in 0..250 {
        let start: String = (0..random.below(9)).map(|_| random.pick(PIECES)).collect();
        let mut workspace = with_texts(&[&start]);
        let mut history = vec![format!("{start:?}")];
        run(&mut workspace, Command::Replace);
        for _ in 0..random.below(25) {
            let boundaries: Vec<usize> = {
                let text = text(&workspace);
                (0..=text.len())
                    .filter(|&at| text.is_char_boundary(at))
                    .collect()
            };
            match random.below(8) {
                0 => {
                    let query = random.pick(QUERIES);
                    history.push(format!("query {query:?}"));
                    click(&mut workspace, 20.0, 38.0);
                    run(&mut workspace, Command::SelectAll);
                    typed(&mut workspace, query);
                }
                1 => {
                    let new = random.pick(NEW);
                    history.push(format!("replacement {new:?}"));
                    click(&mut workspace, 20.0, 65.0);
                    run(&mut workspace, Command::SelectAll);
                    typed(&mut workspace, new);
                }
                2 => {
                    let at = boundaries[random.below(boundaries.len())];
                    let end = boundaries[random.below(boundaries.len())].max(at);
                    history.push(format!("select {at}..{end}"));
                    workspace.leave_search();
                    select(&mut workspace, at..end);
                }
                3 => {
                    let new = random.pick(PIECES);
                    history.push(format!("type {new:?}"));
                    workspace.leave_search();
                    typed(&mut workspace, new);
                }
                _ => {
                    let command = COMMANDS[random.below(COMMANDS.len())];
                    history.push(format!("{command:?}"));
                    run(&mut workspace, command);
                }
            }
            check(&mut workspace, &history);
        }
        // Undo in the text takes every change back.
        workspace.leave_search();
        for _ in 0..200 {
            run(&mut workspace, Command::Undo);
        }
        assert_eq!(text(&workspace), start, "{history:?}");
        check(&mut workspace, &history);
    }
}

#[test]
fn whatever_one_does_the_bar_and_its_text_stay_sound() {
    random_use(0x0123_4567_89AB_CDEF);
}

#[test]
fn whatever_one_does_the_bar_and_its_text_stay_sound_second_part() {
    random_use(0x7C7C_7C7C_0000_0002);
}

#[test]
fn whatever_one_does_the_bar_and_its_text_stay_sound_third_part() {
    random_use(0x7C7C_7C7C_0000_0003);
}

#[test]
fn whatever_one_does_the_bar_and_its_text_stay_sound_fourth_part() {
    random_use(0x7C7C_7C7C_0000_0004);
}
