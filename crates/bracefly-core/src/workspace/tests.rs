//! Tests of the workspace: tabs opened, switched, closed and
//! reopened, saving every tab, the tab bar, the text below it, and the
//! command palette over the window (moved here from the view).

use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::{Keys, Workspace};
use std::time::{Duration, Instant};

use super::chooser::tests::{OF_A_SEARCH, OF_UPDATES};
use super::document::Document;
use super::driven::close_at_once;
use super::naming::Field;
use super::outside::Outside;
use super::pause::Unsaved;
use crate::commands::PALETTE;
use crate::rope::Rope;
use crate::testing::{TestPlatform, glyphs_of, quads_of, turn, viewport};
use crate::ui::{
    App, Command, Event, Key, Language, MenuEntry, Modifiers, MouseAction, SaveChoice,
};
use crate::view::TextView;
use crate::watch::{Scope, Watch};
use crate::workspace::sides::Side;

/// The colours the tests look for, from the dark scheme that the test viewport
/// shows.
const DIM: crate::frame::Color = crate::theme::DARK.dim;
const SHORTCUT: crate::frame::Color = crate::theme::DARK.dim;
const CHOSEN: crate::frame::Color = crate::theme::DARK.chosen;
const NAME: crate::frame::Color = crate::theme::DARK.name;
const FAILED: crate::frame::Color = crate::theme::DARK.failed;
const NOTICE_TEXT: crate::frame::Color = crate::theme::DARK.notice_text;
const ENTRY: crate::frame::Color = crate::theme::DARK.name;
const ACTIVE_NAME: crate::frame::Color = crate::theme::DARK.name;
const TAB_NAME: crate::frame::Color = crate::theme::DARK.secondary;
const IGNORED_NAME: crate::frame::Color = crate::theme::DARK.dim;
const ROW_NAME: crate::frame::Color = crate::theme::DARK.name;

/// A folder of its own for one test, with `files` of the given contents.
fn folder(test: &str, files: &[(&str, &str)]) -> (PathBuf, Vec<PathBuf>) {
    let folder = std::env::temp_dir().join(format!("bracefly-test-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a temporary folder");
    let paths = files
        .iter()
        .map(|(name, text)| {
            let path = folder.join(name);
            std::fs::write(&path, text).expect("the file is written");
            path
        })
        .collect();
    (folder, paths)
}

fn run(workspace: &mut Workspace, command: Command, platform: &mut TestPlatform) -> bool {
    workspace.handle(&Event::Command(command), &viewport(160), platform)
}

fn key(workspace: &mut Workspace, key: Key) -> bool {
    workspace.handle(
        &Event::Key {
            key,
            modifiers: Modifiers::default(),
        },
        &viewport(160),
        &mut TestPlatform::default(),
    )
}

fn typed(workspace: &mut Workspace, text: &str) {
    workspace.handle(
        &Event::Text(text.to_owned()),
        &viewport(160),
        &mut TestPlatform::default(),
    );
}

fn press_at(workspace: &mut Workspace, x: f32, y: f32) -> bool {
    let mut platform = TestPlatform::default();
    let mouse = |action| Event::Mouse {
        action,
        x,
        y,
        modifiers: Modifiers::default(),
    };
    let press = mouse(MouseAction::Press { clicks: 1 });
    let changed = workspace.handle(&press, &viewport(160), &mut platform);
    let release = mouse(MouseAction::Release);
    workspace.handle(&release, &viewport(160), &mut platform);
    deliver(workspace, &mut platform);
    changed
}

/// The names of the tabs, in the order of the bar.
fn names(workspace: &Workspace) -> Vec<String> {
    workspace
        .tabs
        .iter()
        .map(|tab| tab.name(Language::English))
        .collect()
}

fn active_name(workspace: &Workspace) -> String {
    workspace
        .active_view()
        .and_then(|view| view.file_name())
        .unwrap_or_default()
}

fn text(workspace: &Workspace) -> String {
    workspace
        .active_view()
        .map(|view| view.text.to_string())
        .unwrap_or_default()
}

/// A workspace with untitled tabs holding `texts`.
fn with_texts(texts: &[&str]) -> Workspace {
    let mut workspace = Workspace::new();
    for text in texts {
        workspace.add_new(Document::new(TextView::new(Rope::from(*text)), None));
    }
    workspace.activate(0);
    workspace
}

fn spelled_otherwise(path: &Path) -> PathBuf {
    let parent = path.parent().expect("a folder");
    parent.join(".").join(path.file_name().expect("a name"))
}

#[test]
fn tabs_open_switch_close_and_reopen() {
    let (folder, paths) = folder(
        "tabs",
        &[("a.txt", "alpha"), ("b.txt", "beta"), ("c.txt", "gamma")],
    );
    let mut workspace = Workspace::open(&paths[..2]).expect("the files open");
    assert_eq!(
        (names(&workspace), active_name(&workspace)),
        (vec!["a.txt".into(), "b.txt".into()], "a.txt".into())
    );
    // Open File puts the new tab right of the active one.
    let mut platform = TestPlatform {
        open: Some(paths[2].clone()),
        ..TestPlatform::default()
    };
    assert!(run(&mut workspace, Command::OpenFile, &mut platform));
    assert_eq!(names(&workspace), ["a.txt", "c.txt", "b.txt"]);
    assert_eq!(active_name(&workspace), "c.txt");
    // A file open already is not opened twice, under another spelling either.
    platform.open = Some(spelled_otherwise(&paths[0]));
    run(&mut workspace, Command::OpenFile, &mut platform);
    assert_eq!(
        (workspace.tab_count(), active_name(&workspace)),
        (3, "a.txt".into())
    );
    // Next and Previous Tab go round the row.
    run(&mut workspace, Command::NextTab, &mut platform);
    assert_eq!(active_name(&workspace), "c.txt");
    run(&mut workspace, Command::PreviousTab, &mut platform);
    run(&mut workspace, Command::PreviousTab, &mut platform);
    assert_eq!(active_name(&workspace), "b.txt");
    // Switch Tabs goes back to the tab used before, and back again.
    run(&mut workspace, Command::SwitchTab, &mut platform);
    assert_eq!(active_name(&workspace), "a.txt");
    run(&mut workspace, Command::SwitchTab, &mut platform);
    assert_eq!(active_name(&workspace), "b.txt");
    assert_eq!(workspace.title(), "b.txt - Bracefly");
    // Close Tab activates the tab used last of the others.
    assert!(run(&mut workspace, Command::CloseTab, &mut platform));
    assert_eq!(
        (names(&workspace), active_name(&workspace)),
        (vec!["a.txt".into(), "c.txt".into()], "a.txt".into())
    );
    assert!(run(&mut workspace, Command::ReopenClosedTab, &mut platform));
    assert_eq!(
        (workspace.tab_count(), active_name(&workspace)),
        (3, "b.txt".into())
    );
    assert!(run(&mut workspace, Command::CloseAllTabs, &mut platform));
    assert_eq!(
        (workspace.tab_count(), workspace.title()),
        (0, "Bracefly".into())
    );
    // Close Tab without tabs closes the window.
    assert!(!platform.closed_window);
    run(&mut workspace, Command::CloseTab, &mut platform);
    assert!(platform.closed_window);
    let _ = std::fs::remove_dir_all(&folder);
}

/// Hands the events of the tasks that ran in the background to the
/// workspace, as the platform does on the main thread.
fn deliver(workspace: &mut Workspace, platform: &mut TestPlatform) {
    for _ in 0..1000 {
        if platform.background.is_empty() {
            return;
        }
        for event in std::mem::take(&mut platform.background) {
            workspace.handle(&event, &viewport(160), platform);
        }
    }
    panic!("the tasks in the background never end");
}

/// Lets the pause of automatic saving pass for every tab.
pub(super) fn pause_passes(workspace: &mut Workspace) {
    for tab in workspace.tabs.iter_mut() {
        let mut doc = tab.doc_mut();
        if doc.unsaved.is_some() {
            doc.unsaved = Some(Unsaved::at_once(doc.unsaved, Instant::now()));
        }
        doc.copied.pause_passes();
    }
}

#[test]
fn a_change_undone_while_it_is_saved_does_not_stay_in_the_file() {
    for close_window in [false, true] {
        let (folder, paths) = folder("undone", &[("a.txt", "a")]);
        let mut workspace = Workspace::open(&paths).expect("the file opens");
        let mut platform = TestPlatform::default();
        workspace.handle(&Event::Text("x".into()), &viewport(160), &mut platform);
        platform.held = Some(Vec::new());
        pause_passes(&mut workspace);
        workspace.handle(&Event::Tick, &viewport(160), &mut platform);
        run(&mut workspace, Command::Undo, &mut platform);
        // The text is the one that was opened, but the write of the other
        // one ends only now.
        assert!(!workspace.tabs[0].doc().view.modified);
        for task in platform.held.take().expect("the write") {
            task();
        }
        if close_window {
            assert!(workspace.close_requested(&mut platform));
        } else {
            run(&mut workspace, Command::CloseTab, &mut platform);
        }
        assert_eq!(std::fs::read_to_string(&paths[0]).expect("a file"), "a");
        let _ = std::fs::remove_dir_all(&folder);
    }
}

#[test]
fn automatic_saving_waits_a_second_and_keeps_the_steps_of_undo() {
    let (folder, paths) = folder("auto", &[("a.txt", "a")]);
    let mut workspace = Workspace::open(&paths).expect("the file opens");
    let mut platform = TestPlatform::default();
    workspace.handle(&Event::Text("x".into()), &viewport(160), &mut platform);
    // Not due yet: the platform is asked to wake the editor in a second.
    let pause = Duration::from_secs(1);
    assert!(
        platform
            .wake
            .is_some_and(|wait| wait > pause / 2 && wait <= pause)
    );
    assert!(platform.background.is_empty());
    assert_eq!(workspace.title(), "*a.txt - Bracefly");
    // A second later the tick saves the file in the background.
    pause_passes(&mut workspace);
    workspace.handle(&Event::Tick, &viewport(160), &mut platform);
    deliver(&mut workspace, &mut platform);
    assert_eq!(std::fs::read_to_string(&paths[0]).expect("readable"), "xa");
    assert_eq!(workspace.title(), "a.txt - Bracefly");
    // Typing on after the save continues the word, which one undo takes
    // back, and the file then counts as changed again.
    workspace.handle(&Event::Text("y".into()), &viewport(160), &mut platform);
    run(&mut workspace, Command::Undo, &mut platform);
    assert_eq!(text(&workspace), "a");
    assert_eq!(workspace.title(), "*a.txt - Bracefly");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn save_and_a_lost_focus_save_every_tab_and_closing_saves_first() {
    let (folder, paths) = folder("save-all", &[("one.txt", "1"), ("two.txt", "2")]);
    let mut workspace = Workspace::open(&paths).expect("the files open");
    let mut platform = TestPlatform::default();
    typed(&mut workspace, "x");
    // The tab left behind loses the focus and is saved at once.
    run(&mut workspace, Command::NextTab, &mut platform);
    deliver(&mut workspace, &mut platform);
    assert_eq!(std::fs::read_to_string(&paths[0]).expect("readable"), "x1");
    // Save writes the changed tab in the background.
    typed(&mut workspace, "y");
    run(&mut workspace, Command::Save, &mut platform);
    deliver(&mut workspace, &mut platform);
    assert_eq!(std::fs::read_to_string(&paths[1]).expect("readable"), "y2");
    // So does a window that loses the focus.
    typed(&mut workspace, "z");
    workspace.handle(&Event::Focus(false), &viewport(160), &mut platform);
    deliver(&mut workspace, &mut platform);
    assert_eq!(std::fs::read_to_string(&paths[1]).expect("readable"), "yz2");
    // Closing a changed tab saves it without asking.
    typed(&mut workspace, "w");
    platform.choice = Some(SaveChoice::Cancel);
    assert!(run(&mut workspace, Command::CloseTab, &mut platform));
    assert_eq!(
        std::fs::read_to_string(&paths[1]).expect("readable"),
        "yzw2"
    );
    assert_eq!(workspace.tab_count(), 1);
    // A new text without a file asks.
    workspace.add_new(Document::default());
    typed(&mut workspace, "new");
    assert!(!workspace.close_requested(&mut platform));
    platform.choice = Some(SaveChoice::Discard);
    assert!(workspace.close_requested(&mut platform));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_failed_save_shows_its_bar_and_stops_automatic_saving() {
    let (place, paths) = folder("fail", &[("a.txt", "a")]);
    let mut workspace = Workspace::open(&paths).expect("the file opens");
    let mut platform = TestPlatform::default();
    let disk = platform.disk.clone();
    disk.set_full(true);
    typed(&mut workspace, "x");
    workspace.handle(&Event::Focus(false), &viewport(160), &mut platform);
    deliver(&mut workspace, &mut platform);
    assert!(workspace.tabs[0].doc().failure.is_some());
    // The bar lies below the tab bar, and the text below both. The message
    // of the system takes a row or two, and the buttons stand below it.
    let bar = workspace.notice_height(&workspace.active_island(&viewport(160)));
    assert!([48.0, 68.0, 88.0].contains(&bar), "{bar}");
    let buttons = 28.0 + bar - 14.0;
    let frame = workspace.frame(&viewport(160));
    assert!(
        glyphs_of(&frame)
            .iter()
            .any(|glyph| glyph.color == NOTICE_TEXT && glyph.baseline == 46.0)
    );
    assert!(glyphs_of(&frame).iter().any(|glyph| glyph.color == FAILED));
    assert!(
        glyphs_of(&frame)
            .iter()
            .any(|glyph| glyph.character == 'x' && glyph.baseline == 28.0 + bar + 12.0)
    );
    // Automatic saving waits for a save that succeeds.
    typed(&mut workspace, "y");
    workspace.handle(&Event::Focus(false), &viewport(160), &mut platform);
    assert!(platform.background.is_empty());
    // Retry writes again and fails again.
    assert!(press_at(&mut workspace, 260.0, buttons));
    deliver(&mut workspace, &mut platform);
    assert!(workspace.tabs[0].doc().failure.is_some());
    // Save As writes under the new name, and the bar goes.
    disk.set_full(false);
    let (other, _) = folder("fail-other", &[]);
    let path = other.join("b.txt");
    let mut platform = TestPlatform {
        save_as: Some(path.clone()),
        ..TestPlatform::default()
    };
    workspace.handle(
        &Event::Mouse {
            action: MouseAction::Press { clicks: 1 },
            x: 330.0,
            y: buttons,
            modifiers: Modifiers::default(),
        },
        &viewport(160),
        &mut platform,
    );
    assert!(workspace.tabs[0].doc().failure.is_none());
    assert_eq!(std::fs::read_to_string(&path).expect("readable"), "xya");
    assert_eq!(workspace.title(), "b.txt - Bracefly");
    let _ = std::fs::remove_dir_all(&other);
    let _ = std::fs::remove_dir_all(&place);
}

#[test]
fn the_tab_bar_is_drawn_and_clicked_and_the_text_sits_below_it() {
    let (folder, paths) = folder("bar", &[("a.txt", "alpha"), ("b.txt", "beta")]);
    let mut workspace = Workspace::open(&paths).expect("the files open");
    let frame = workspace.frame(&viewport(160));
    // The bar is 28 pixels high; its labels sit on the baseline 18, one
    // cell into each tab of (5 + 4) cells.
    let labels: Vec<(char, f32, bool)> = glyphs_of(&frame)
        .iter()
        .filter(|glyph| glyph.baseline == 18.0 && glyph.character.is_alphabetic())
        .map(|glyph| (glyph.character, glyph.x, glyph.color == ACTIVE_NAME))
        .collect();
    assert_eq!(labels[0], ('a', 8.0, true));
    assert!(labels.contains(&('b', 80.0, false)));
    assert!(
        glyphs_of(&frame)
            .iter()
            .any(|glyph| glyph.color == TAB_NAME)
    );
    // The text starts below the bar.
    assert!(
        glyphs_of(&frame)
            .iter()
            .any(|glyph| glyph.character == 'l' && glyph.baseline == 40.0)
    );
    // A click on the second tab activates it; a click into the text places
    // the cursor there.
    assert!(press_at(&mut workspace, 100.0, 10.0));
    assert_eq!(active_name(&workspace), "b.txt");
    press_at(&mut workspace, 40.0 + 2.0 * 8.0, 28.0 + 4.0);
    assert_eq!(workspace.active_view().map(|view| view.cursor), Some(2));
    // A click on the cross of the first tab closes it.
    assert!(press_at(&mut workspace, 60.0, 10.0));
    assert_eq!(names(&workspace), ["b.txt"]);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_wheel_scrolls_the_row_and_the_active_tab_stays_in_view() {
    // Eight tabs of "Untitled", each 12 cells of 8 pixels, in a window 400
    // pixels wide.
    let mut workspace = with_texts(&["1", "2", "3", "4", "5", "6", "7", "8"]);
    workspace.frame(&viewport(160));
    let scroll = |lines: f32, workspace: &mut Workspace| {
        workspace.handle(
            &turn(lines, 100.0, 10.0),
            &viewport(160),
            &mut TestPlatform::default(),
        )
    };
    // It goes as far as the text would: 16 pixels a line.
    assert!(scroll(1.5, &mut workspace));
    assert_eq!(workspace.tabs.row(Side::Left).scroll, 24.0);
    assert!(scroll(100.0, &mut workspace));
    assert_eq!(workspace.tabs.row(Side::Left).scroll, 8.0 * 96.0 - 400.0);
    assert!(scroll(-100.0, &mut workspace));
    assert_eq!(workspace.tabs.row(Side::Left).scroll, 0.0);
    // The last tab, once active, is scrolled into view.
    run(
        &mut workspace,
        Command::PreviousTab,
        &mut TestPlatform::default(),
    );
    workspace.frame(&viewport(160));
    assert_eq!(workspace.tabs.row(Side::Left).scroll, 8.0 * 96.0 - 400.0);
    // Below the bar the wheel scrolls the text.
    assert!(!workspace.handle(
        &turn(1.0, 100.0, 100.0),
        &viewport(160),
        &mut TestPlatform::default(),
    ));
}

#[test]
fn a_line_copied_in_one_tab_goes_above_the_line_in_another() {
    let mut workspace = with_texts(&["first", "second"]);
    let mut platform = TestPlatform::default();
    // Copy without a selection takes the whole line ...
    run(&mut workspace, Command::Copy, &mut platform);
    run(&mut workspace, Command::NextTab, &mut platform);
    // ... and Paste in another tab puts it above the cursor's line.
    run(&mut workspace, Command::Paste, &mut platform);
    assert_eq!(text(&workspace), "first\nsecond");
}

#[test]
fn the_palette_finds_runs_and_remembers_commands() {
    let mut workspace = with_texts(&["a\nb"]);
    let mut platform = TestPlatform::default();
    assert!(run(&mut workspace, Command::CommandPalette, &mut platform));
    let all = workspace.listed_names();
    // Without a folder there are no commands for it and its entries.
    let usual = PALETTE.len() - OF_A_SEARCH.len() - OF_UPDATES;
    assert_eq!(all.len(), usual - 4);
    assert_eq!(all[..2], ["About Bracefly", "Add Cursor Above"]);
    typed(&mut workspace, "dup");
    assert_eq!(workspace.listed_names(), ["Duplicate Line or Selection"]);
    key(&mut workspace, Key::Enter);
    assert!(workspace.chooser.is_none());
    assert_eq!(text(&workspace), "a\na\nb");
    // A command run from the palette comes first the next time.
    run(&mut workspace, Command::CommandPalette, &mut platform);
    assert_eq!(workspace.listed_names()[0], "Duplicate Line or Selection");
    // Keys work in the palette, not in the text, and Escape closes it.
    key(&mut workspace, Key::Right);
    key(&mut workspace, Key::Escape);
    assert!(workspace.chooser.is_none());
    assert_eq!(
        workspace
            .active_view()
            .map(|view| (view.text.to_string(), view.cursor)),
        Some(("a\na\nb".to_owned(), 2))
    );
}

/// A window that opens later has the language of the others from the start, so
/// that the menu bar of macOS does not change to English and back.
#[test]
fn a_window_opened_later_has_the_language_of_the_others() {
    let started = super::editor::start(None, None, &[], |_| None);
    let mut platform = TestPlatform {
        language: Language::German,
        ..TestPlatform::default()
    };
    let (mut first, _) = started.windows.into_iter().next().expect("a window");
    assert_eq!(first.language(), Language::English);
    first.started(&mut platform);
    assert_eq!(first.language(), Language::German);
    let later = (started.new_window)();
    assert_eq!(later.language(), Language::German);
}

/// A service of macOS gets what is selected in the text, and only while the
/// text has the keys, because Copy takes it from there.
#[test]
fn a_service_gets_the_selection_of_the_text_with_the_keys() {
    use super::driven::{Driven, three_files};
    let place = three_files("services");
    let mut driven = Driven::new(&place);
    let has_selection = |driven: &Driven| driven.workspace.has_selection();
    assert!(!has_selection(&driven), "no file is open");
    driven.open(&place, "readme.md");
    assert!(!has_selection(&driven), "nothing is selected");
    driven.run(Command::SelectAll);
    assert!(has_selection(&driven));
    // A box, the bar of the search, the panel and the tree have the keys.
    for command in [
        Command::CommandPalette,
        Command::Find,
        Command::FindInFolder,
    ] {
        driven.run(command);
        assert!(!has_selection(&driven), "{command:?}");
        driven.key(Key::Escape);
        assert!(has_selection(&driven), "after {command:?}");
    }
    driven.workspace.keys = Keys::Tree;
    assert!(!has_selection(&driven), "the tree has the keys");
    driven.workspace.keys = Keys::Text;
    driven.run(Command::Settings);
    assert!(!has_selection(&driven), "the page has no text");
}

/// The system shows its emoji next to the cursor that typing goes to: the
/// primary one of the text, or that of the field with the keys.
#[test]
fn a_frame_tells_where_typing_goes() {
    use super::driven::{Driven, folder, numbered, whole_window};
    use crate::frame::Rect;
    let place = folder("caret", &[("a.txt", &numbered(100))]);
    let mut driven = Driven::new(&place);
    let carets = |driven: &mut Driven| {
        let frame = driven.workspace.frame(&whole_window());
        let quads = quads_of(&frame)
            .into_iter()
            .chain(frame.overlay.quads.clone());
        let color = crate::theme::DARK.cursor;
        let all = quads.filter(|quad| quad.color == color);
        let all: Vec<Rect> = all.map(|quad| quad.rect).collect();
        (frame.active_caret().map(|caret| caret.rect), all)
    };
    assert_eq!(carets(&mut driven), (None, vec![]), "nothing to type into");
    driven.open(&place, "a.txt");
    let (first, all) = carets(&mut driven);
    assert_eq!(all, Vec::from_iter(first));
    let first = first.expect("the cursor of the text");
    // Of two cursors the one added last, here in the second line and two
    // characters on.
    driven.typed("ab");
    driven.run(Command::AddCursorBelow);
    let second = Rect {
        x: first.x + 16.0,
        y: first.y + 16.0,
        ..first
    };
    let above = Rect {
        y: first.y,
        ..second
    };
    assert_eq!(carets(&mut driven), (Some(second), vec![above, second]));
    // One added above is the first of the two.
    driven.key(Key::Escape);
    driven.key(Key::Down);
    driven.run(Command::AddCursorAbove);
    assert_eq!(carets(&mut driven), (Some(above), vec![above, second]));
    // The bar of the search, the field of the replacement, that of the
    // panel, a name in the tree and the palette, over the cursors of the text
    // behind them.
    driven.key(Key::Escape);
    let mut fields = Vec::new();
    for command in [
        Command::Find,
        Command::Replace,
        Command::FindInFolder,
        Command::Rename,
        Command::CommandPalette,
    ] {
        if command == Command::Rename {
            driven.choose_in_tree("a.txt");
        }
        driven.run(command);
        if command == Command::Replace {
            // From the query to the replacement.
            driven.key(Key::Tab);
        }
        driven.typed("x");
        let (caret, all) = carets(&mut driven);
        assert_eq!(caret, all.last().copied(), "{command:?}");
        assert_eq!(all.len(), 2, "{command:?}");
        fields.extend(caret);
        driven.key(Key::Escape);
    }
    fields.dedup();
    assert_eq!(fields.len(), 5, "{fields:?}");
    // And none when the text is scrolled away from it.
    driven.send(&turn(20.0, 500.0, 300.0));
    assert_eq!(carets(&mut driven), (None, vec![]));
}

/// A file from outside that does not open leaves the keys where they are, and is
/// none of the last ones.
#[test]
fn a_file_that_does_not_open_changes_nothing() {
    use super::driven::{Driven, folder};
    let place = folder("outside-fails", &[("a.txt", "a\n")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.choose_in_tree("a.txt");
    let recent = |driven: &Driven| driven.workspace.editor.borrow().recent_paths.clone();
    let before = recent(&driven);
    let mut outside = |path: PathBuf| {
        driven.send(&Event::OpenPaths {
            paths: vec![path],
            wait: None,
            routed: false,
        });
        (driven.workspace.keys, recent(&driven))
    };
    assert_eq!(outside(place.join("none/b.txt")), (Keys::Tree, before));
    let (keys, now) = outside(place.join("b.txt"));
    assert_eq!((keys, now.len()), (Keys::Text, 2));
}

/// Whatever a thread still has of the session, the one of the end stays.
#[test]
fn an_older_session_does_not_replace_a_later_one() {
    use super::driven::{folder, started};
    let place = folder("session-order", &[("a.txt", "a\n")]);
    let session = place.join("session.toml");
    let paths = [place.0.clone()];
    let mut windows = started(&place, Some(session.clone()), &paths, Language::English);
    let window = &mut windows[0];
    let editor = Rc::clone(&window.workspace.editor);
    window.platform.held = Some(Vec::new());
    editor.borrow_mut().note_command(Command::Find);
    editor.borrow_mut().session_due = Some(Instant::now());
    let wait = { editor.borrow_mut() }.write_session_when_due(&mut window.platform);
    assert_eq!(wait, None);
    editor.borrow_mut().note_command(Command::Replace);
    editor.borrow_mut().write_session_now(&window.platform);
    let text = || std::fs::read_to_string(&session).expect("the session");
    let last = text();
    assert!(last.contains("Replace"));
    let tasks = window.platform.held.take().expect("held tasks");
    assert_eq!(tasks.len(), 1);
    tasks.into_iter().for_each(|task| drop(task()));
    assert_eq!(text(), last);
}

/// The commands run from the palette come first in every window and after the
/// next start.
#[test]
fn the_windows_and_the_session_share_the_last_commands() {
    use super::driven::{Driven, folder, started};
    let german = |name: &str| {
        let entry = PALETTE.iter().find(|entry| entry.english == name);
        entry.expect("the command").german.to_owned()
    };
    let listed = |driven: &mut Driven| {
        driven.run(Command::CommandPalette);
        let names = driven.workspace.listed_names();
        driven.key(Key::Escape);
        names
    };
    let files = [("one/a.txt", "a\n"), ("two/b.txt", "b\n")];
    let place = folder("last-commands", &files);
    let session = || Some(place.join("session.toml"));
    let paths = [place.join("one"), place.join("two")];
    let mut windows = started(&place, session(), &paths, Language::German);
    // Twelve of them, and the third once more.
    let names = [
        "Back",
        "Forward",
        "Next Tab",
        "Previous Tab",
        "Copy",
        "Paste",
        "Undo",
        "Redo",
        "Toggle Word Wrap",
        "Extend Selection",
        "Shrink Selection",
        "Close Other Tabs",
        "Next Tab",
    ];
    // Whether the session will be written a little later.
    let is_due = |driven: &mut Driven| {
        driven.platform.wake = None;
        driven.send(&Event::Tick);
        driven.platform.wake.is_some()
    };
    for name in names {
        let window = &mut windows[0];
        let editor = Rc::clone(&window.workspace.editor);
        editor.borrow_mut().write_session_now(&window.platform);
        window.run(Command::CommandPalette);
        window.typed(name);
        let rows = window.workspace.listed_names();
        let row = rows.iter().position(|row| *row == german(name));
        for _ in 0..row.expect("the command") {
            window.key(Key::Down);
        }
        assert!(!is_due(window), "{name}");
        window.key(Key::Enter);
        assert!(is_due(window), "{name}");
    }
    // The other window has the last ten first, and then the rest by name.
    let last = names[3..].iter().rev().map(|name| german(name));
    let expected: Vec<String> = last.collect();
    let in_other = listed(&mut windows[1]);
    assert_eq!(in_other[..10], expected);
    assert_eq!(in_other[10], "Alle Haltepunkte entfernen");
    windows[0].run(Command::Quit);
    let mut again = started(&place, session(), &[], Language::German);
    assert_eq!(listed(&mut again[0]), in_other);
}

#[test]
fn the_mouse_runs_a_row_and_a_click_beside_closes() {
    let mut workspace = with_texts(&["one two"]);
    let mut platform = TestPlatform::default();
    run(&mut workspace, Command::CommandPalette, &mut platform);
    // Words match at word starts or inside names.
    typed(&mut workspace, "sel all");
    assert_eq!(
        workspace.listed_names(),
        ["Select All", "Select All Occurrences"]
    );
    // The list starts at y 32 in the test viewport, a row per 16 pixels.
    assert!(press_at(&mut workspace, 100.0, 40.0));
    assert!(workspace.chooser.is_none());
    assert_eq!(
        workspace.active_view().and_then(|view| view.selected()),
        Some(0..7)
    );
    run(&mut workspace, Command::CommandPalette, &mut platform);
    assert!(press_at(&mut workspace, 100.0, 150.0));
    assert!(workspace.chooser.is_none());
}

#[test]
fn the_palette_is_drawn_over_the_window_with_the_shortcuts() {
    let mut workspace = with_texts(&["text"]);
    let mut platform = TestPlatform::default();
    run(&mut workspace, Command::CommandPalette, &mut platform);
    platform.clipboard = Some("sav\nmore".to_owned());
    run(&mut workspace, Command::Paste, &mut platform);
    typed(&mut workspace, "e");
    assert_eq!(workspace.listed_names(), ["Save", "Save As\u{2026}"]);
    let frame = workspace.frame(&viewport(160));
    let overlay = &frame.overlay;
    assert!(overlay.quads.iter().any(|quad| quad.color == CHOSEN));
    let input: Vec<(char, f32)> = overlay
        .glyphs
        .iter()
        .filter(|glyph| glyph.baseline == 24.0)
        .map(|glyph| (glyph.character, glyph.x))
        .collect();
    assert_eq!(input, [('s', 20.0), ('a', 28.0), ('v', 36.0), ('e', 44.0)]);
    // The row shows the name at the left and the shortcut at the right, up to
    // the strip of twelve pixels for the scroll bar.
    let row: Vec<(char, f32, bool)> = overlay
        .glyphs
        .iter()
        .filter(|glyph| glyph.baseline == 44.0)
        .map(|glyph| (glyph.character, glyph.x, glyph.color == SHORTCUT))
        .collect();
    assert_eq!(row[0], ('C', 324.0, true));
    assert!(row.contains(&('S', 20.0, false)));
    assert!(overlay.glyphs.iter().any(|glyph| glyph.color == NAME));
}

#[test]
fn a_german_system_lists_german_names_and_english_words_still_match() {
    let mut workspace = with_texts(&["x"]);
    let mut platform = TestPlatform {
        language: crate::ui::Language::SwissGerman,
        ..TestPlatform::default()
    };
    run(&mut workspace, Command::CommandPalette, &mut platform);
    // Sorted by the German names, in the Swiss spelling.
    let all = workspace.listed_names();
    assert_eq!(
        all[..2],
        ["Alle Haltepunkte entfernen", "Alle Tabs schliessen"]
    );
    typed(&mut workspace, "vork");
    let occurrences = [
        "Alle Vorkommen auswählen",
        "Letztes Vorkommen entfernen",
        "Nächstes Vorkommen hinzufügen",
    ];
    assert_eq!(workspace.listed_names(), occurrences);
    // The English name finds the same commands.
    for _ in 0..4 {
        key(&mut workspace, Key::Backspace);
    }
    typed(&mut workspace, "occurrence");
    assert_eq!(workspace.listed_names(), occurrences);
}

#[test]
fn typed_words_match_substrings_and_word_starts() {
    use super::palette::{matches, word_starts, words};
    let query =
        |text: &str| -> Vec<String> { text.split_whitespace().map(str::to_lowercase).collect() };
    assert!(matches("Delete Line", &query("dele")));
    assert!(matches("Delete Line", &query("ete")));
    assert!(matches("Delete Line", &query("dl")));
    assert!(matches("Delete Line", &query("line DEL")));
    assert!(!matches("Delete Line", &query("ld")));
    assert!(!matches("Delete Line", &query("dele x")));
    // Word starts may pass words over and take longer pieces.
    assert!(matches("Select All Occurrences", &query("selocc")));
    assert!(matches("Select All Occurrences", &query("so")));
    assert!(matches("Open File…", &query("of")));
    let name = words("Add Selection for Next Occurrence");
    let typed: Vec<char> = "anoc".chars().collect();
    assert!(word_starts(&name, &typed));
}

/// The rows of the tree, each with its depth and name.
fn rows(workspace: &Workspace) -> Vec<(usize, String)> {
    workspace
        .tree
        .as_ref()
        .map(|tree| {
            tree.rows
                .iter()
                .map(|row| (row.depth, row.name.clone()))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn choosing_a_tab_gives_its_text_the_keys() {
    let (place, files) = folder("tab-keys", &[("a.txt", "a"), ("b.txt", "b")]);
    let mut workspace = Workspace::open(&[place.clone(), files[0].clone(), files[1].clone()])
        .expect("the folder opens");
    let mut platform = TestPlatform::default();
    for command in [
        Command::NextTab,
        Command::PreviousTab,
        Command::SwitchTab,
        Command::SwitchTabBack,
    ] {
        workspace.keys = Keys::Tree;
        let before = active_name(&workspace);
        run(&mut workspace, command, &mut platform);
        assert_ne!(active_name(&workspace), before);
        assert_eq!(workspace.keys, Keys::Text);
    }
    // So does a click on the tab that is active already.
    workspace.keys = Keys::Tree;
    let before = active_name(&workspace);
    let left = workspace.tree_width(&viewport(160));
    let edges = workspace.tab_edges(&workspace.active_island(&viewport(160)));
    let active = edges[workspace.tabs.active_index()].0 - workspace.tabs.row(Side::Left).scroll;
    press_at(&mut workspace, left + active + 12.0, 10.0);
    assert_eq!(active_name(&workspace), before);
    assert_eq!(workspace.keys, Keys::Text);
    let _ = std::fs::remove_dir_all(&place);
}

#[test]
fn a_folder_shows_its_tree_and_opens_files_from_it() {
    let (place, _) = folder("tree", &[("b.txt", "b"), ("a.txt", "a"), ("Zeta.md", "z")]);
    std::fs::create_dir_all(place.join("src")).expect("a folder");
    std::fs::write(place.join("src").join("main.rs"), "fn main() {}").expect("a file");
    std::fs::create_dir_all(place.join(".git")).expect("a folder");
    let mut workspace = Workspace::open(std::slice::from_ref(&place)).expect("the folder opens");
    // The root, then the folder before the files, by name; .git does not show.
    let expected: Vec<(usize, String)> = [(1, "src"), (1, "a.txt"), (1, "b.txt"), (1, "Zeta.md")]
        .iter()
        .map(|(depth, name)| (*depth, (*name).to_owned()))
        .collect();
    assert_eq!(rows(&workspace)[1..], expected);
    // The tree has the focus: Down, Right opens src, Down and Enter open
    // main.rs as a tab, and the focus goes to the text.
    for pressed in [Key::Down, Key::Right, Key::Down, Key::Enter] {
        key(&mut workspace, pressed);
    }
    assert_eq!(active_name(&workspace), "main.rs");
    assert_eq!(workspace.keys, Keys::Text);
    assert_eq!(rows(&workspace)[2], (2, "main.rs".to_owned()));
    // The tree is a third of the test window wide, 133 pixels; its names
    // start after the triangle, the tab bar right of it.
    let frame = workspace.frame(&viewport(160));
    assert!(
        glyphs_of(&frame)
            .iter()
            .any(|glyph| glyph.character == 'a' && glyph.x == 32.0 && glyph.color == ROW_NAME)
    );
    assert!(
        glyphs_of(&frame)
            .iter()
            .any(|glyph| glyph.character == 'm' && glyph.x == 141.0 && glyph.baseline == 18.0)
    );
    // A double click on a.txt, the fourth row, opens it.
    let mut platform = TestPlatform::default();
    workspace.handle(
        &Event::Mouse {
            action: MouseAction::Press { clicks: 2 },
            x: 50.0,
            y: 3.0 * 16.0 + 8.0,
            modifiers: Modifiers::default(),
        },
        &viewport(160),
        &mut platform,
    );
    assert_eq!(active_name(&workspace), "a.txt");
    // A click on src closes it.
    press_at(&mut workspace, 50.0, 16.0 + 8.0);
    assert_eq!(rows(&workspace).len(), 5);
    // Alt+1 hides the tree and shows it again, with the focus.
    run(&mut workspace, Command::ToggleFileTree, &mut platform);
    assert_eq!(workspace.tree_width(&viewport(160)), 0.0);
    run(&mut workspace, Command::ToggleFileTree, &mut platform);
    assert!(workspace.keys == Keys::Tree && workspace.tree_width(&viewport(160)) > 0.0);
    let _ = std::fs::remove_dir_all(&place);
}

#[test]
fn a_window_without_a_file_shows_the_page_of_recent_files() {
    let (place, paths) = folder("start", &[("one.txt", "1")]);
    let mut workspace = Workspace::open(&paths).expect("the file opens");
    let mut platform = TestPlatform::default();
    workspace.started(&mut platform);
    run(&mut workspace, Command::CloseTab, &mut platform);
    assert_eq!(workspace.tab_count(), 0);
    // Below the tab bar of 28 pixels, two lines down, four cells in.
    let frame = workspace.frame(&viewport(200));
    assert!(glyphs_of(&frame).iter().any(|glyph| glyph.character == 'o'
        && glyph.x == 32.0
        && glyph.baseline == 72.0
        && glyph.color == ENTRY));
    // The page names quick open and the palette.
    for first in ['G', 'C'] {
        assert!(
            glyphs_of(&frame)
                .iter()
                .any(|glyph| glyph.character == first && glyph.x == 32.0)
        );
    }
    // A click on the entry opens the file again.
    assert!(press_at(&mut workspace, 40.0, 28.0 + 32.0 + 8.0));
    assert_eq!(active_name(&workspace), "one.txt");
    let _ = std::fs::remove_dir_all(&place);
}

#[test]
fn new_folders_and_files_are_named_in_a_field_of_the_tree() {
    let (place, _) = folder("naming", &[("a.txt", "a")]);
    let mut workspace = Workspace::open(std::slice::from_ref(&place)).expect("the folder opens");
    let mut platform = TestPlatform::default();
    // The root is chosen; New Folder puts the field first in it.
    run(&mut workspace, Command::NewFolder, &mut platform);
    assert_eq!(rows(&workspace)[1], (1, String::new()));
    typed(&mut workspace, "src");
    key(&mut workspace, Key::Enter);
    assert!(place.join("src").is_dir());
    assert!(workspace.field.is_none());
    // The new folder is chosen; New File goes into it and opens.
    run(&mut workspace, Command::NewFile, &mut platform);
    typed(&mut workspace, "main.rs");
    key(&mut workspace, Key::Enter);
    assert!(place.join("src").join("main.rs").is_file());
    assert_eq!(active_name(&workspace), "main.rs");
    assert!(rows(&workspace).contains(&(2, "main.rs".to_owned())));
    // With the text focused, New File goes next to the active file. A name
    // that cannot be used stays in the field, red; Escape drops it.
    assert_eq!(workspace.keys, Keys::Text);
    run(&mut workspace, Command::NewFile, &mut platform);
    typed(&mut workspace, "main.rs");
    let field = workspace.field.as_ref().expect("a field");
    assert!(field.invalid && field.target == place.join("src"));
    let frame = workspace.frame(&viewport(160));
    assert!(
        glyphs_of(&frame)
            .iter()
            .any(|glyph| glyph.character == 'm' && glyph.color == FAILED)
    );
    key(&mut workspace, Key::Enter);
    assert!(workspace.field.is_some());
    key(&mut workspace, Key::Escape);
    assert!(workspace.field.is_none());
    assert_eq!(
        std::fs::read_dir(place.join("src"))
            .expect("the folder")
            .count(),
        1
    );
    // Without a folder, New File opens a new text.
    let mut empty = Workspace::new();
    run(&mut empty, Command::NewFile, &mut platform);
    assert_eq!(empty.tab_count(), 1);
    let _ = std::fs::remove_dir_all(&place);
}

#[test]
fn rename_saves_the_open_file_first_and_moves_its_tab_along() {
    let (place, paths) = folder("rename", &[("notes.txt", "old\n"), ("other.txt", "")]);
    let mut workspace =
        Workspace::open(&[place.clone(), paths[0].clone()]).expect("the folder and file open");
    workspace.keys = Keys::Text;
    typed(&mut workspace, "new ");
    assert!(workspace.tabs[0].doc().view.modified);
    // Rename with the text focused takes the active file; its name is
    // offered with the part before the extension selected.
    let mut platform = TestPlatform::default();
    run(&mut workspace, Command::Rename, &mut platform);
    assert_eq!(
        workspace.field.as_ref().map(Field::text).as_deref(),
        Some("notes.txt")
    );
    // The name of another entry cannot be used.
    typed(&mut workspace, "other");
    assert!(workspace.field.as_ref().is_some_and(|field| field.invalid));
    for _ in 0.."other".len() {
        key(&mut workspace, Key::Backspace);
    }
    typed(&mut workspace, "todo");
    key(&mut workspace, Key::Enter);
    let renamed = place.join("todo.txt");
    assert!(!paths[0].exists());
    assert_eq!(
        std::fs::read_to_string(&renamed).expect("the file"),
        "new old\n"
    );
    assert_eq!(
        workspace.tabs[0].doc().view.path.as_deref(),
        Some(renamed.as_path())
    );
    assert!(!workspace.tabs[0].doc().view.modified);
    assert_eq!(
        rows(&workspace)[1..],
        [(1, "other.txt".to_owned()), (1, "todo.txt".to_owned())]
    );
    assert_eq!(workspace.editor.borrow().recent_paths[0], renamed);
    let _ = std::fs::remove_dir_all(&place);
}

#[test]
fn the_end_of_a_write_counts_for_its_own_file() {
    let (place, paths) = folder("own-end", &[("a.txt", "a"), ("b.txt", "b")]);
    let mut workspace = Workspace::open(&paths).expect("the files open");
    let mut platform = TestPlatform {
        held: Some(Vec::new()),
        ..TestPlatform::default()
    };
    for index in 0..2 {
        workspace.activate(index);
        let event = Event::Text("x".into());
        workspace.handle(&event, &viewport(160), &mut platform);
    }
    run(&mut workspace, Command::Save, &mut platform);
    let writes = platform.held.take().expect("the writes");
    assert_eq!(writes.len(), 2);
    let unsaved = |workspace: &Workspace| {
        let docs = workspace.tabs.iter().map(|tab| tab.doc());
        docs.filter(|doc| doc.view.modified).count()
    };
    // The one that began last ends first.
    for (left, write) in writes.into_iter().rev().enumerate() {
        platform.background.extend(write());
        deliver(&mut workspace, &mut platform);
        assert_eq!(unsaved(&workspace), 1 - left);
        assert_eq!(workspace.tabs[0].doc().view.modified, left == 0);
    }
    let _ = std::fs::remove_dir_all(&place);
}

#[test]
fn a_running_write_does_not_bring_back_a_file_that_moved() {
    for command in [Command::Rename, Command::MoveToTrash] {
        let (place, paths) = folder("late-write", &[("a.txt", "a")]);
        let mut workspace =
            Workspace::open(&[place.clone(), paths[0].clone()]).expect("the folder and file open");
        workspace.keys = Keys::Text;
        let mut platform = TestPlatform {
            held: Some(Vec::new()),
            ..TestPlatform::default()
        };
        typed(&mut workspace, "x");
        pause_passes(&mut workspace);
        workspace.handle(&Event::Tick, &viewport(160), &mut platform);
        // The text is the saved one again while the other one is written.
        run(&mut workspace, Command::Undo, &mut platform);
        assert!(!workspace.tabs[0].doc().view.modified);
        workspace.keys = Keys::Tree;
        key(&mut workspace, Key::Down);
        // The window waits for it before the file moves.
        assert_eq!(platform.held.as_ref().map(Vec::len), Some(1));
        let writes = platform.go_on();
        run(&mut workspace, command, &mut platform);
        if command == Command::Rename {
            typed(&mut workspace, "b");
            key(&mut workspace, Key::Enter);
            let text = std::fs::read_to_string(place.join("b.txt"));
            assert_eq!(text.expect("the new name"), "a");
        }
        writes.join().expect("no panic");
        assert!(!paths[0].exists(), "{command:?}");
        let _ = std::fs::remove_dir_all(&place);
    }
}

#[test]
fn delete_moves_the_chosen_entry_to_the_trash_and_closes_its_tabs() {
    let (place, paths) = folder("trash", &[("a.txt", "a"), ("b.txt", "b")]);
    let mut workspace =
        Workspace::open(&[place.clone(), paths[0].clone()]).expect("the folder and file open");
    key(&mut workspace, Key::Down);
    // Delete Line, Ctrl+Y on Windows, does nothing in the tree, and the
    // text keeps its line.
    let mut platform = TestPlatform::default();
    run(&mut workspace, Command::DeleteLine, &mut platform);
    assert!(paths[0].exists());
    assert_eq!(text(&workspace), "a");
    // On macOS its key ⌘ ⌫ moves the chosen entry to the trash.
    platform.mac_keys = true;
    run(&mut workspace, Command::DeleteLine, &mut platform);
    assert_eq!(platform.trashed, [paths[0].clone()]);
    assert_eq!(workspace.tab_count(), 0);
    // What cannot go there stays in the tree, and the box says why.
    std::fs::remove_file(&paths[1]).expect("removed");
    workspace.language = Language::German;
    run(&mut workspace, Command::DeleteLine, &mut platform);
    assert_eq!(platform.trashed.len(), 1);
    let told = "Das Element konnte nicht in den Papierkorb verschoben werden: nicht gefunden.";
    assert_eq!(platform.errors, [told]);
    std::fs::write(&paths[1], "b").expect("written again");
    assert_eq!(rows(&workspace)[1..], [(1, "b.txt".to_owned())]);
    // The key Delete moves the next one; the root itself never goes.
    key(&mut workspace, Key::Delete);
    assert!(!paths[1].exists());
    key(&mut workspace, Key::Delete);
    assert!(place.is_dir());
    assert_eq!(rows(&workspace).len(), 1);
    let _ = std::fs::remove_dir_all(&place);
}

/// Where there is no trash, Windows asks before it deletes for good.
#[test]
fn an_entry_that_the_user_does_not_give_up_stays_with_its_tab() {
    let (place, paths) = folder("trash-no", &[("a.txt", "a"), ("b.txt", "b")]);
    let mut workspace =
        Workspace::open(&[place.clone(), paths[0].clone()]).expect("the folder and file open");
    key(&mut workspace, Key::Down);
    let mut platform = TestPlatform {
        cancels: true,
        ..TestPlatform::default()
    };
    let before = rows(&workspace);
    run(&mut workspace, Command::MoveToTrash, &mut platform);
    assert!(paths[0].exists());
    assert_eq!((workspace.tab_count(), text(&workspace).as_str()), (1, "a"));
    assert_eq!(rows(&workspace), before);
    assert!(platform.errors.is_empty(), "a no needs no message");
    platform.cancels = false;
    run(&mut workspace, Command::MoveToTrash, &mut platform);
    assert_eq!(platform.trashed, [paths[0].clone()]);
    assert_eq!(workspace.tab_count(), 0);
    let _ = std::fs::remove_dir_all(&place);
}

#[test]
fn the_context_menu_offers_the_tree_commands_and_a_click_keeps_a_name() {
    let (place, _) = folder("menu", &[("a.txt", "a")]);
    let mut workspace = Workspace::open(std::slice::from_ref(&place)).expect("the folder opens");
    workspace.keys = Keys::Text;
    let mut platform = TestPlatform::default();
    let menu = |workspace: &mut Workspace, at, platform: &mut TestPlatform| {
        workspace.handle(&Event::ContextMenu(at), &viewport(160), platform);
        platform.menus.last().cloned()
    };
    // A secondary click on a.txt, the second row, chooses it.
    let (entries, at) = menu(&mut workspace, Some((40.0, 24.0)), &mut platform).expect("a menu");
    assert_eq!(workspace.keys, Keys::Tree);
    assert_eq!(at, (40.0, 24.0));
    let commands: Vec<Command> = entries
        .iter()
        .filter_map(|entry| match entry {
            MenuEntry::Command { command, .. } => Some(*command),
            MenuEntry::Separator | MenuEntry::Menu(..) => None,
        })
        .collect();
    assert_eq!(
        commands,
        [
            Command::NewFile,
            Command::NewFolder,
            Command::OpenInTerminal,
            Command::FileHistory,
            Command::Rename,
            Command::MoveToTrash
        ]
    );
    let entry = |command, name: &str| MenuEntry::Command {
        command,
        name: name.to_owned(),
        is_on: false,
        can_run: true,
    };
    assert_eq!(entries[0], entry(Command::NewFile, "New File"));
    // On the root only the commands that make entries, the search in the folder, a
    // terminal there and what closes it; from the keyboard the menu shows below the
    // chosen row; beside the tree there is that of the window.
    let (entries, _) = menu(&mut workspace, Some((40.0, 8.0)), &mut platform).expect("a menu");
    assert_eq!(entries.len(), 9);
    assert_eq!(
        entries[3..],
        [
            entry(Command::FindInFolder, "Find in Folder…"),
            entry(Command::ReplaceInFolder, "Replace in Folder…"),
            MenuEntry::Separator,
            entry(Command::OpenInTerminal, "Open Folder in Terminal"),
            MenuEntry::Separator,
            entry(Command::CloseFolder, "Close Folder")
        ]
    );
    let (_, at) = menu(&mut workspace, None, &mut platform).expect("a menu");
    assert_eq!(at, (16.0, 16.0));
    let (entries, _) = menu(&mut workspace, Some((300.0, 50.0)), &mut platform).expect("a menu");
    assert_eq!(platform.menus.len(), 4);
    assert_eq!(entries.last(), Some(&entry(Command::Settings, "Settings…")));
    // The menu's Rename on a.txt; a click beside the tree keeps the name.
    menu(&mut workspace, Some((40.0, 24.0)), &mut platform);
    run(&mut workspace, Command::Rename, &mut platform);
    typed(&mut workspace, "b");
    press_at(&mut workspace, 300.0, 100.0);
    assert!(workspace.field.is_none());
    assert!(place.join("b.txt").is_file() && !place.join("a.txt").exists());
    let _ = std::fs::remove_dir_all(&place);
}

#[test]
fn quick_open_finds_the_files_of_the_folder_and_opens_one() {
    let (place, _) = folder(
        "quick",
        &[
            ("README.md", "r"),
            ("debug.log", "d"),
            (".gitignore", "*.log\n"),
        ],
    );
    for (name, text) in [
        ("src/main.rs", "m"),
        ("src/foo_bar.rs", "f"),
        ("node_modules/pkg/x.js", "x"),
        ("target/y.rs", "y"),
    ] {
        let path = place.join(name);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(&path, text).expect("a file");
    }
    let mut workspace = Workspace::open(std::slice::from_ref(&place)).expect("the folder opens");
    let mut platform = TestPlatform::default();
    assert!(run(&mut workspace, Command::QuickOpen, &mut platform));
    // The files come from the background, without the ignored file and the two
    // folders that quick open skips, the shorter paths first.
    assert!(workspace.listed_names().is_empty());
    deliver(&mut workspace, &mut platform);
    assert_eq!(
        workspace.listed_names(),
        ["README.md", ".gitignore", "src/main.rs", "src/foo_bar.rs"]
    );
    typed(&mut workspace, "fb");
    assert_eq!(workspace.listed_names(), ["src/foo_bar.rs"]);
    key(&mut workspace, Key::Enter);
    assert!(workspace.chooser.is_none());
    assert_eq!(active_name(&workspace), "foo_bar.rs");
    // Once main.rs is open as well, foo_bar.rs comes first as the file opened
    // before it, and the active main.rs among the others.
    run(&mut workspace, Command::QuickOpen, &mut platform);
    deliver(&mut workspace, &mut platform);
    typed(&mut workspace, "main");
    key(&mut workspace, Key::Enter);
    assert_eq!(active_name(&workspace), "main.rs");
    run(&mut workspace, Command::QuickOpen, &mut platform);
    deliver(&mut workspace, &mut platform);
    assert_eq!(
        workspace.listed_names(),
        ["src/foo_bar.rs", "README.md", ".gitignore", "src/main.rs"]
    );
    typed(&mut workspace, "rs");
    assert_eq!(workspace.listed_names(), ["src/foo_bar.rs", "src/main.rs"]);
    key(&mut workspace, Key::Escape);
    assert!(workspace.chooser.is_none());
    // Go to File pressed again in the box includes the ignored files, and
    // the box says so.
    run(&mut workspace, Command::QuickOpen, &mut platform);
    run(&mut workspace, Command::QuickOpen, &mut platform);
    deliver(&mut workspace, &mut platform);
    let all = workspace.listed_names();
    for file in ["debug.log", "node_modules/pkg/x.js", "target/y.rs"] {
        assert!(all.contains(&file.to_owned()), "{file} is listed");
    }
    let frame = workspace.frame(&viewport(160));
    assert!(
        frame
            .overlay
            .glyphs
            .iter()
            .any(|glyph| glyph.character == 'w'
                && glyph.x == 236.0
                && glyph.baseline == 24.0
                && glyph.color == DIM)
    );
    // The command of the palette leaves them out again.
    run(&mut workspace, Command::ToggleIgnoredFiles, &mut platform);
    deliver(&mut workspace, &mut platform);
    assert_eq!(workspace.listed_names().len(), 4);
    let _ = std::fs::remove_dir_all(&place);
}

#[test]
fn quick_open_without_a_folder_lists_the_files_opened_recently() {
    let (place, paths) = folder("recent", &[("alpha.txt", "a"), ("beta.txt", "b")]);
    let mut workspace = Workspace::open(&paths).expect("the files open");
    let mut platform = TestPlatform::default();
    assert_eq!(active_name(&workspace), "alpha.txt");
    run(&mut workspace, Command::QuickOpen, &mut platform);
    // Nothing is gathered without a folder; the active file is left out.
    assert!(platform.background.is_empty());
    let listed = workspace.listed_names();
    assert_eq!(listed.len(), 1);
    assert!(listed[0].ends_with("/beta.txt"));
    typed(&mut workspace, "bet");
    key(&mut workspace, Key::Enter);
    assert_eq!(active_name(&workspace), "beta.txt");
    let _ = std::fs::remove_dir_all(&place);
}

#[test]
fn the_tree_dims_what_git_ignores_and_the_heavy_folders() {
    let (place, _) = folder(
        "dim",
        &[
            (".gitignore", "*.log\n"),
            ("app.log", "x"),
            ("main.rs", "y"),
        ],
    );
    std::fs::create_dir_all(place.join("node_modules")).expect("a folder");
    std::fs::write(place.join("node_modules").join("pkg.json"), "{}").expect("a file");
    let mut workspace = Workspace::open(std::slice::from_ref(&place)).expect("the folder opens");
    let dimmed = |workspace: &Workspace| -> Vec<(String, bool)> {
        workspace
            .tree
            .as_ref()
            .map(|tree| {
                tree.rows
                    .iter()
                    .skip(1)
                    .map(|row| (row.name.clone(), row.ignored))
                    .collect()
            })
            .unwrap_or_default()
    };
    let expected: Vec<(String, bool)> = [
        ("node_modules", true),
        (".gitignore", false),
        ("app.log", true),
        ("main.rs", false),
    ]
    .iter()
    .map(|(name, ignored)| ((*name).to_owned(), *ignored))
    .collect();
    assert_eq!(dimmed(&workspace), expected);
    // What lies in a dimmed folder is dimmed too.
    if let Some(tree) = &mut workspace.tree {
        tree.toggle(1);
    }
    assert_eq!(dimmed(&workspace)[1], ("pkg.json".to_owned(), true));
    let frame = workspace.frame(&viewport(160));
    let color_at = |character: char, baseline: f32| {
        glyphs_of(&frame)
            .iter()
            .find(|glyph| {
                glyph.character == character && glyph.x == 32.0 && glyph.baseline == baseline
            })
            .map(|glyph| glyph.color)
    };
    assert_eq!(color_at('a', 76.0), Some(IGNORED_NAME));
    assert_eq!(color_at('m', 92.0), Some(ROW_NAME));
    let _ = std::fs::remove_dir_all(&place);
}

/// Hands the workspace the event of a change in the watched folders.
fn files_changed(workspace: &mut Workspace, platform: &mut TestPlatform) -> bool {
    workspace.handle(&Event::FilesChanged, &viewport(160), platform)
}

/// Lets the pause pass and hands on the saves that then run.
fn save_due(workspace: &mut Workspace, platform: &mut TestPlatform) {
    pause_passes(workspace);
    workspace.handle(&Event::Tick, &viewport(160), platform);
    deliver(workspace, platform);
}

#[test]
fn a_file_changed_outside_is_reloaded_and_the_editors_own_saves_are_not() {
    let (place, paths) = folder("outside", &[("a.txt", "one\ntwo\n")]);
    let mut workspace = Workspace::open(&paths).expect("the file opens");
    let mut platform = TestPlatform::default();
    // The file's folder is watched, without its subfolders.
    workspace.started(&mut platform);
    assert_eq!(
        platform.watches,
        [Watch {
            folder: place.clone(),
            scope: Scope::Entries,
        }]
    );
    typed(&mut workspace, "X");
    save_due(&mut workspace, &mut platform);
    assert_eq!(
        std::fs::read_to_string(&paths[0]).expect("readable"),
        "Xone\ntwo\n"
    );
    // The editor's own save changes nothing when it is reported.
    files_changed(&mut workspace, &mut platform);
    assert_eq!(text(&workspace), "Xone\ntwo\n");
    assert_eq!(workspace.tabs[0].doc().outside, None);
    // Another program's change is taken at once; the cursor, after the X,
    // stays where it was.
    std::fs::write(&paths[0], "Xone\nTWO and more\n").expect("written");
    assert!(files_changed(&mut workspace, &mut platform));
    assert_eq!(text(&workspace), "Xone\nTWO and more\n");
    assert_eq!(workspace.active_view().map(|view| view.cursor), Some(1));
    assert!(!workspace.active_view().is_some_and(|view| view.modified));
    let _ = std::fs::remove_dir_all(&place);
}

#[test]
fn unsaved_changes_and_a_change_outside_show_the_bar_with_its_two_buttons() {
    let (place, paths) = folder("conflict", &[("a.txt", "base\n")]);
    let mut workspace = Workspace::open(&paths).expect("the file opens");
    let mut platform = TestPlatform::default();
    typed(&mut workspace, "mine ");
    std::fs::write(&paths[0], "theirs, longer\n").expect("written");
    files_changed(&mut workspace, &mut platform);
    assert_eq!(workspace.tabs[0].doc().outside, Some(Outside::Changed));
    assert_eq!(text(&workspace), "mine base\n");
    // Automatic saving waits for the user.
    save_due(&mut workspace, &mut platform);
    assert_eq!(
        std::fs::read_to_string(&paths[0]).expect("readable"),
        "theirs, longer\n"
    );
    // The bar below the tab bar: in this narrow window its buttons have a
    // row of their own, Reload at x 232, Keep Mine at x 304. A press above
    // them does nothing.
    assert_eq!(
        workspace.notice_height(&workspace.active_island(&viewport(160))),
        48.0
    );
    press_at(&mut workspace, 310.0, 40.0);
    assert_eq!(workspace.tabs[0].doc().outside, Some(Outside::Changed));
    press_at(&mut workspace, 310.0, 60.0);
    assert_eq!(
        std::fs::read_to_string(&paths[0]).expect("readable"),
        "mine base\n"
    );
    assert_eq!(workspace.tabs[0].doc().outside, None);
    // Once more, and Reload takes their text; Undo brings back mine.
    typed(&mut workspace, "again ");
    std::fs::write(&paths[0], "theirs again\n").expect("written");
    files_changed(&mut workspace, &mut platform);
    assert_eq!(workspace.tabs[0].doc().outside, Some(Outside::Changed));
    press_at(&mut workspace, 240.0, 60.0);
    assert_eq!(text(&workspace), "theirs again\n");
    assert_eq!(workspace.tabs[0].doc().outside, None);
    run(&mut workspace, Command::Undo, &mut platform);
    assert!(text(&workspace).starts_with("mine "));
    let _ = std::fs::remove_dir_all(&place);
}

#[test]
fn a_file_removed_outside_stays_open_and_is_written_again_only_from_its_active_tab() {
    let (place, paths) = folder("gone", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    let mut workspace = Workspace::open(&paths).expect("the files open");
    let mut platform = TestPlatform::default();
    assert_eq!(active_name(&workspace), "a.txt");
    std::fs::remove_file(&paths[1]).expect("removed");
    assert!(files_changed(&mut workspace, &mut platform));
    assert_eq!(workspace.tabs[1].doc().outside, Some(Outside::Gone));
    assert_eq!(names(&workspace), ["a.txt", "b.txt"]);
    // Changes in its tab are neither saved automatically nor by Save while
    // another tab is active.
    run(&mut workspace, Command::NextTab, &mut platform);
    typed(&mut workspace, "B");
    save_due(&mut workspace, &mut platform);
    run(&mut workspace, Command::PreviousTab, &mut platform);
    run(&mut workspace, Command::Save, &mut platform);
    deliver(&mut workspace, &mut platform);
    assert!(!paths[1].exists());
    // Save in its own tab writes it again.
    run(&mut workspace, Command::NextTab, &mut platform);
    assert_eq!(
        workspace.notice_height(&workspace.active_island(&viewport(160))),
        48.0
    );
    run(&mut workspace, Command::Save, &mut platform);
    deliver(&mut workspace, &mut platform);
    assert_eq!(
        std::fs::read_to_string(&paths[1]).expect("readable"),
        "Bb\n"
    );
    assert_eq!(workspace.tabs[1].doc().outside, None);
    // A file that comes back is taken as it is.
    std::fs::remove_file(&paths[0]).expect("removed");
    files_changed(&mut workspace, &mut platform);
    assert_eq!(workspace.tabs[0].doc().outside, Some(Outside::Gone));
    std::fs::write(&paths[0], "back again\n").expect("written");
    files_changed(&mut workspace, &mut platform);
    assert_eq!(workspace.tabs[0].doc().outside, None);
    assert_eq!(
        workspace.tabs[0].doc().view.text.to_string(),
        "back again\n"
    );
    let _ = std::fs::remove_dir_all(&place);
}

#[test]
fn the_folder_is_watched_as_a_tree_and_its_tree_follows_changes() {
    let (place, _) = folder("watch", &[("main.rs", "fn main() {}")]);
    std::fs::create_dir_all(place.join("node_modules").join("pkg")).expect("a folder");
    let inside = place.join("node_modules").join("pkg").join("x.js");
    std::fs::write(&inside, "x").expect("a file");
    let (elsewhere, others) = folder("watch-elsewhere", &[("notes.txt", "n")]);
    let mut workspace = Workspace::open(&[
        place.clone(),
        place.join("main.rs"),
        inside.clone(),
        others[0].clone(),
    ])
    .expect("the folder and files open");
    let mut platform = TestPlatform::default();
    workspace.started(&mut platform);
    // The folder as a tree; a file in a folder the tree's watch skips, and
    // a file elsewhere, by their own folders.
    let watched: Vec<(PathBuf, bool)> = platform
        .watches
        .iter()
        .map(|watch| (watch.folder.clone(), watch.scope == Scope::Tree))
        .collect();
    let root = workspace
        .tree
        .as_ref()
        .map(|tree| tree.root.clone())
        .expect("a tree");
    assert_eq!(
        watched,
        [
            (root.clone(), true),
            (root.join("node_modules").join("pkg"), false),
            (elsewhere.clone(), false),
        ]
    );
    // A file made outside shows in the tree after the change is reported.
    std::fs::write(place.join("added.rs"), "").expect("a file");
    files_changed(&mut workspace, &mut platform);
    assert!(rows(&workspace).iter().any(|(_, name)| name == "added.rs"));
    let _ = std::fs::remove_dir_all(&place);
    let _ = std::fs::remove_dir_all(&elsewhere);
}

/// Opens the file at `path` in `workspace` as the lists do, and takes its text
/// as the end of their event does.
fn open_path(workspace: &mut Workspace, path: &Path, platform: &mut TestPlatform) {
    workspace.open_path(path.to_path_buf(), platform);
    workspace.follow_readings();
}

/// Two windows of one editor.
fn two_windows() -> (Workspace, Workspace) {
    let first = Workspace::new();
    let second = Workspace::with_editor(std::rc::Rc::clone(&first.editor));
    (first, second)
}

#[test]
fn a_file_open_in_two_windows_has_one_text_and_cursors_of_its_own() {
    let (place, paths) = folder("shared", &[("a.txt", "one\ntwo\n")]);
    let (mut first, mut second) = two_windows();
    let mut platform = TestPlatform::default();
    open_path(&mut first, &paths[0], &mut platform);
    open_path(&mut second, &paths[0], &mut platform);
    assert!(std::rc::Rc::ptr_eq(&first.tabs[0].doc, &second.tabs[0].doc));
    // The second window's cursor goes to "two"; the first types at the
    // start, and the second finds its cursor moved along.
    second.handle(
        &Event::Key {
            key: Key::Down,
            modifiers: Modifiers::default(),
        },
        &viewport(160),
        &mut platform,
    );
    typed(&mut first, "zero ");
    assert_eq!(text(&second), "zero one\ntwo\n");
    assert_eq!(second.active_view().map(|view| view.cursor), Some(9));
    assert_eq!(first.active_view().map(|view| view.cursor), Some(5));
    // One write for both: the second window sees the file saved.
    save_due(&mut first, &mut platform);
    assert_eq!(
        std::fs::read_to_string(&paths[0]).expect("readable"),
        "zero one\ntwo\n"
    );
    assert!(!second.tabs[0].doc().view.modified);
    let _ = std::fs::remove_dir_all(&place);
}

/// Two windows with a tab of the one file of `paths`, `x` typed into it in
/// the first one, whose write of it is held back.
fn two_windows_and_a_write(paths: &[PathBuf]) -> (Workspace, Workspace, TestPlatform) {
    let (mut first, mut second) = two_windows();
    let mut platform = TestPlatform::default();
    open_path(&mut first, &paths[0], &mut platform);
    open_path(&mut second, &paths[0], &mut platform);
    typed(&mut first, "x");
    platform.held = Some(Vec::new());
    first.handle(&Event::Focus(false), &viewport(160), &mut platform);
    assert_eq!(platform.held.as_ref().map(Vec::len), Some(1));
    (first, second, platform)
}

/// Whether the active text is saved, and is what its file at `path` holds.
fn is_saved(workspace: &Workspace, path: &Path) -> bool {
    let file = std::fs::read_to_string(path).expect("readable");
    !workspace.tabs[workspace.tabs.active_index()]
        .doc()
        .view
        .modified
        && file == text(workspace)
}

#[test]
fn a_window_that_closes_while_it_saves_leaves_the_file_to_the_others() {
    for (asked, late) in [(true, false), (false, false), (false, true)] {
        let (place, paths) = folder("closes-saving", &[("a.txt", "a")]);
        let (mut first, mut second, mut platform) = two_windows_and_a_write(&paths);
        if asked {
            let writes = platform.go_on();
            assert!(first.close_requested(&mut platform));
            assert!(is_saved(&second, &paths[0]));
            writes.join().expect("no panic");
        }
        // Without the question the text is not written once more.
        first.closed(&mut platform);
        // The other window shows by now whether the text is saved.
        let told = (second.id, Event::TextsChanged);
        assert!(platform.posted.contains(&told));
        drop(first);
        assert_eq!(second.tabs[0].doc().view.modified, !asked);
        // Its write ends, and nobody is told; when it comes too late, it
        // leaves the file to the newer one.
        let write = platform.held.take().and_then(|mut writes| writes.pop());
        assert_eq!(write.is_some(), !asked);
        let (before, after) = if late { (None, write) } else { (write, None) };
        drop(before.map(|write| write()));
        typed(&mut second, "z");
        save_due(&mut second, &mut platform);
        drop(after.map(|write| write()));
        assert!(is_saved(&second, &paths[0]));
        typed(&mut second, "y");
        save_due(&mut second, &mut platform);
        assert!(is_saved(&second, &paths[0]));
        let _ = std::fs::remove_dir_all(&place);
    }
}

#[test]
fn a_window_that_closes_after_a_failed_save_leaves_the_text_to_the_others() {
    let (place, paths) = folder("closes-failed", &[("a.txt", "a")]);
    let (mut first, mut second, mut platform) = two_windows_and_a_write(&paths);
    // The disk is full for a moment.
    platform.disk.set_full(true);
    platform.choice = Some(SaveChoice::Discard);
    let writes = platform.go_on();
    assert!(first.close_requested(&mut platform));
    assert_eq!(platform.asked.len(), 1);
    first.closed(&mut platform);
    drop(first);
    writes.join().expect("no panic");
    platform.disk.set_full(false);
    // The other window shows why, and saves when it is told to.
    let told = (second.id, Event::TextsChanged);
    assert!(platform.posted.contains(&told));
    assert!(second.tabs[0].doc().failure.is_some());
    run(&mut second, Command::Save, &mut platform);
    deliver(&mut second, &mut platform);
    assert!(is_saved(&second, &paths[0]));
    assert!(second.tabs[0].doc().failure.is_none());
    let _ = std::fs::remove_dir_all(&place);
}

#[test]
fn a_save_asked_for_during_a_write_follows_it_whoever_shows_the_file() {
    let (place, paths) = folder("follows", &[("a.txt", "a")]);
    let (mut first, mut second, mut platform) = two_windows_and_a_write(&paths);
    typed(&mut second, "y");
    run(&mut second, Command::Save, &mut platform);
    // The tab of the window that writes closes before its write has ended.
    close_at_once(&first);
    run(&mut first, Command::CloseTab, &mut platform);
    assert_eq!((first.tab_count(), platform.asked.len()), (0, 0));
    let writes = platform.held.take().expect("the write");
    assert_eq!(writes.len(), 1);
    for write in writes {
        platform.background.extend(write());
    }
    assert!(!is_saved(&second, &paths[0]));
    deliver(&mut first, &mut platform);
    assert!(is_saved(&second, &paths[0]));
    let _ = std::fs::remove_dir_all(&place);
}

#[test]
fn a_change_by_another_program_during_a_write_is_not_lost() {
    for closes in [false, true] {
        let (place, paths) = folder("meanwhile", &[("a.txt", "a")]);
        let (mut first, mut second, mut platform) = two_windows_and_a_write(&paths);
        // The file is written, and changed right after it. That is reported
        // before the window learns of the end of its write.
        for write in platform.held.take().expect("the write") {
            platform.background.extend(write());
        }
        std::fs::write(&paths[0], "another").expect("a file");
        files_changed(&mut second, &mut platform);
        assert_eq!(second.tabs[0].doc().outside, None);
        assert_eq!(text(&second), "xa");
        if closes {
            // It never learns of it, so the text counts as unsaved.
            first.closed(&mut platform);
            assert_eq!(second.tabs[0].doc().outside, Some(Outside::Changed));
            assert_eq!(text(&second), "xa");
        } else {
            deliver(&mut first, &mut platform);
            assert_eq!(second.tabs[0].doc().outside, None);
            assert_eq!(text(&second), "another");
        }
        let _ = std::fs::remove_dir_all(&place);
    }
}

#[test]
fn the_user_decides_also_where_a_write_ended_that_nobody_waits_for() {
    for outside in [Outside::Changed, Outside::Gone] {
        let (place, paths) = folder("unnoted", &[("a.txt", "a")]);
        let (mut first, mut second, mut platform) = two_windows_and_a_write(&paths);
        // The window of the write closes, and then the write ends.
        first.closed(&mut platform);
        drop(first);
        for write in platform.held.take().expect("the write") {
            write();
        }
        match outside {
            Outside::Changed => std::fs::write(&paths[0], "another").expect("a file"),
            Outside::Gone => std::fs::remove_file(&paths[0]).expect("removed"),
        }
        files_changed(&mut second, &mut platform);
        assert_eq!(second.tabs[0].doc().outside, Some(outside));
        run(&mut second, Command::Save, &mut platform);
        deliver(&mut second, &mut platform);
        assert_eq!(second.tabs[0].doc().outside, None, "{outside:?}");
        assert!(is_saved(&second, &paths[0]), "{outside:?}");
        let _ = std::fs::remove_dir_all(&place);
    }
}

#[test]
fn the_end_of_an_older_write_says_nothing_after_a_newer_one() {
    let (place, paths) = folder("older-write", &[("a.txt", "a")]);
    let (mut first, mut second, mut platform) = two_windows_and_a_write(&paths);
    let mut ended = Vec::new();
    for write in platform.held.take().expect("the write") {
        ended.extend(write());
    }
    // Closing the tab writes the text as it is by now.
    typed(&mut first, "y");
    run(&mut first, Command::CloseTab, &mut platform);
    assert!(is_saved(&second, &paths[0]));
    for event in ended {
        first.handle(&event, &viewport(160), &mut platform);
    }
    assert!(is_saved(&second, &paths[0]));
    // The editor knows the file as its own.
    files_changed(&mut second, &mut platform);
    assert!(second.tabs[0].doc().outside.is_none());
    assert!(!files_changed(&mut second, &mut platform));
    let _ = std::fs::remove_dir_all(&place);
}

#[test]
fn a_folder_opens_in_a_new_window_and_an_open_folder_comes_to_the_front() {
    let (one, _) = folder("windows-one", &[("a.txt", "a")]);
    let (two, _) = folder("windows-two", &[("b.txt", "b")]);
    let (mut first, mut second) = two_windows();
    let mut platform = TestPlatform {
        open: Some(one.clone()),
        ..TestPlatform::default()
    };
    // A window without a folder takes the folder itself.
    run(&mut first, Command::Open, &mut platform);
    assert!(first.tree.is_some() && platform.windows.is_empty());
    first.update_record(&platform);
    // A window with a folder opens another in a new window.
    platform.open = Some(two.clone());
    run(&mut first, Command::Open, &mut platform);
    assert_eq!(platform.windows.len(), 1);
    // The folder of the first window, opened from the second, brings the first
    // to the front.
    platform.open = Some(one.clone());
    run(&mut second, Command::Open, &mut platform);
    assert_eq!(platform.raised, [first.id]);
    assert!(second.tree.is_none());
    let _ = std::fs::remove_dir_all(&one);
    let _ = std::fs::remove_dir_all(&two);
}

#[test]
fn the_session_keeps_the_windows_and_the_start_restores_them() {
    let (place, paths) = folder("session", &[("a.txt", "alpha\nbeta\n"), ("b.txt", "b")]);
    std::fs::create_dir_all(place.join("sub")).expect("a folder");
    std::fs::write(place.join("sub").join("c.txt"), "c").expect("a file");
    let session = place.join("state").join("session.toml");
    let editor = std::rc::Rc::new(std::cell::RefCell::new(super::editor::Editor::new(Some(
        session.clone(),
    ))));
    let mut window = Workspace::with_editor(std::rc::Rc::clone(&editor));
    let mut platform = TestPlatform {
        placement: Some(crate::ui::Placement {
            x: 10,
            y: 20,
            width: 900,
            height: 700,
            maximized: false,
        }),
        ..TestPlatform::default()
    };
    window.open_folder(&place);
    if let Some(tree) = &mut window.tree {
        tree.open_folders(&[place.join("sub")]);
    }
    open_path(&mut window, &paths[0], &mut platform);
    run(&mut window, Command::SelectAll, &mut platform);
    open_path(&mut window, &paths[1], &mut platform);
    run(&mut window, Command::PreviousTab, &mut platform);
    // Closing the last window keeps it in the session.
    window.closed(&mut platform);
    let text = std::fs::read_to_string(&session).expect("the session is written");
    assert!(text.contains("[[window.tab]]"));
    // The start opens it again, with the cursors of the tabs.
    let mut windows = super::editor::start(Some(session.clone()), None, &[], |_| None).windows;
    assert_eq!(windows.len(), 1);
    let (restored, placement) = &mut windows[0];
    assert_eq!(
        placement.map(|place| (place.x, place.width)),
        Some((10, 900))
    );
    restored.follow_readings();
    assert_eq!(names(restored), ["a.txt", "b.txt"]);
    assert_eq!(active_name(restored), "a.txt");
    assert_eq!(
        restored.active_view().and_then(|view| view.selected()),
        Some(0..11)
    );
    assert!(
        restored
            .tree
            .as_ref()
            .is_some_and(|tree| tree.open_folder_list() == [place.join("sub")])
    );
    // A file named at the start opens in the window of its folder.
    let mut windows = super::editor::start(
        Some(session.clone()),
        None,
        &[place.join("sub").join("c.txt")],
        |_| None,
    )
    .windows;
    assert_eq!(windows.len(), 1);
    assert_eq!(active_name(&windows[0].0), "c.txt");
    assert_eq!(windows[0].0.tab_count(), 3);
    let _ = windows.pop();
    let _ = std::fs::remove_dir_all(&place);
}

#[test]
fn a_file_named_at_the_start_gets_the_keys() {
    let (place, paths) = folder("start-keys", &[("a.txt", "a")]);
    let start = |named: &[PathBuf]| {
        let mut windows = super::editor::start(None, None, named, |_| None).windows;
        let (window, _) = windows.pop().expect("a window");
        (window.keys, window.tab_count())
    };
    // The tree of a folder has them until a file is named as well.
    assert_eq!(start(std::slice::from_ref(&place)), (Keys::Tree, 0));
    let both = [place.clone(), paths[0].clone()];
    assert_eq!(start(&both), (Keys::Text, 1));
    // One that cannot be opened takes them from nobody.
    let missing = [place.clone(), place.join("no folder").join("b.txt")];
    assert_eq!(start(&missing), (Keys::Tree, 0));
    let _ = std::fs::remove_dir_all(&place);
}

#[test]
fn quit_keeps_every_window_and_a_window_closed_before_leaves_the_session() {
    let (place, _) = folder("quit", &[("a.txt", "a")]);
    let session = place.join("session.toml");
    let editor = std::rc::Rc::new(std::cell::RefCell::new(super::editor::Editor::new(Some(
        session.clone(),
    ))));
    let mut first = Workspace::with_editor(std::rc::Rc::clone(&editor));
    let mut second = Workspace::with_editor(std::rc::Rc::clone(&editor));
    let mut third = Workspace::with_editor(std::rc::Rc::clone(&editor));
    let mut platform = TestPlatform::default();
    for window in [&mut first, &mut second, &mut third] {
        window.open_folder(&place);
        window.update_record(&platform);
    }
    // A window closed while others stay leaves the session.
    third.closed(&mut platform);
    // Quit writes the session with both windows and keeps them while they
    // close.
    run(&mut first, Command::Quit, &mut platform);
    assert!(platform.quit);
    assert!(first.close_requested(&mut platform) && second.close_requested(&mut platform));
    first.closed(&mut platform);
    second.closed(&mut platform);
    let text = std::fs::read_to_string(&session).expect("the session is written");
    assert_eq!(text.matches("[[window]]").count(), 2);
    let _ = std::fs::remove_dir_all(&place);
}

#[test]
fn dropped_files_open_in_their_window_and_a_dropped_folder_in_a_new_one() {
    let (one, paths) = folder("dropped-one", &[("a.txt", "a")]);
    let (two, _) = folder("dropped-two", &[("b.txt", "b")]);
    let mut window = Workspace::new();
    let mut platform = TestPlatform::default();
    window.open_folder(&one);
    window.handle(
        &Event::Dropped(vec![paths[0].clone()]),
        &viewport(160),
        &mut platform,
    );
    assert_eq!(active_name(&window), "a.txt");
    window.handle(
        &Event::Dropped(vec![two.clone()]),
        &viewport(160),
        &mut platform,
    );
    assert_eq!(platform.windows.len(), 1);
    let _ = std::fs::remove_dir_all(&one);
    let _ = std::fs::remove_dir_all(&two);
}

#[test]
fn paths_from_outside_go_to_the_window_of_their_folder_and_a_wait_ends_with_the_tabs() {
    let (one, _) = folder("outside-one", &[("a.txt", "a")]);
    let (two, paths) = folder("outside-two", &[("b.txt", "b")]);
    let (mut first, mut second) = two_windows();
    let mut platform = TestPlatform::default();
    first.open_folder(&one);
    second.open_folder(&two);
    first.update_record(&platform);
    second.update_record(&platform);
    // The file of the second window's folder, handed to the first, goes on
    // to the second, which comes to the front.
    let open = Event::OpenPaths {
        paths: vec![paths[0].clone()],
        wait: Some(7),
        routed: false,
    };
    first.handle(&open, &viewport(160), &mut platform);
    assert_eq!(first.tab_count(), 0);
    assert_eq!(platform.raised, [second.id]);
    let (target, forwarded) = platform
        .posted
        .pop()
        .expect("an event for the second window");
    assert_eq!(target, second.id);
    second.handle(&forwarded, &viewport(160), &mut platform);
    assert_eq!(active_name(&second), "b.txt");
    assert!(platform.released.is_empty());
    // Closing its tab ends the wait.
    run(&mut second, Command::CloseTab, &mut platform);
    assert_eq!(platform.released, [7]);
    // A wait for folders only ends at once.
    let only_folder = Event::OpenPaths {
        paths: vec![two.clone()],
        wait: Some(8),
        routed: false,
    };
    first.handle(&only_folder, &viewport(160), &mut platform);
    assert_eq!(platform.released, [7, 8]);
    let _ = std::fs::remove_dir_all(&one);
    let _ = std::fs::remove_dir_all(&two);
}

#[test]
fn a_wait_for_a_file_that_cannot_be_opened_ends_at_once() {
    let (one, _) = folder("wait-missing", &[("a.txt", "a")]);
    let mut window = Workspace::new();
    let mut platform = TestPlatform::default();
    window.open_folder(&one);
    // A file in a folder that does not exist cannot open.
    let open = Event::OpenPaths {
        paths: vec![one.join("missing").join("a.txt")],
        wait: Some(3),
        routed: false,
    };
    window.handle(&open, &viewport(160), &mut platform);
    assert_eq!(platform.errors.len(), 1);
    assert!(platform.errors[0].contains("does not exist"));
    assert_eq!(platform.released, [3]);
    assert_eq!(window.tab_count(), 0);
    let _ = std::fs::remove_dir_all(&one);
}

#[test]
fn a_missing_file_from_outside_opens_empty_and_its_first_save_creates_it() {
    let (one, _) = folder("outside-new", &[("a.txt", "a")]);
    let mut window = Workspace::new();
    let mut platform = TestPlatform::default();
    window.open_folder(&one);
    let new = one.join("new.ts");
    let open = Event::OpenPaths {
        paths: vec![new.clone()],
        wait: Some(4),
        routed: false,
    };
    window.handle(&open, &viewport(160), &mut platform);
    // An empty tab with that name, in the language of the name.
    assert!(platform.errors.is_empty());
    assert_eq!(active_name(&window), "new.ts");
    assert_eq!(
        window.active_view().map(|view| view.language()),
        Some(crate::lang::Language::TypeScript)
    );
    assert!(!new.exists());
    // The same path again finds the tab, and the wait goes on.
    window.handle(&open, &viewport(160), &mut platform);
    assert_eq!(window.tab_count(), 1);
    assert!(platform.released.is_empty());
    // A change in the folder does not call the file gone.
    window.handle(&Event::FilesChanged, &viewport(160), &mut platform);
    assert_eq!(window.tabs[0].doc().outside, None);
    // Closing it unchanged creates nothing; saving a text creates the file.
    typed(&mut window, "let a = 1;");
    run(&mut window, Command::Save, &mut platform);
    deliver(&mut window, &mut platform);
    assert_eq!(
        std::fs::read_to_string(&new).expect("readable"),
        "let a = 1;"
    );
    run(&mut window, Command::CloseTab, &mut platform);
    assert_eq!(platform.released, [4]);
    let _ = std::fs::remove_dir_all(&one);
}

#[test]
fn register_and_unregister_ask_the_platform_and_say_what_changed() {
    let said = |language, open_with| {
        let mut window = Workspace::new();
        window.language = language;
        let mut platform = TestPlatform {
            open_with,
            ..TestPlatform::default()
        };
        run(&mut window, Command::Register, &mut platform);
        run(&mut window, Command::Unregister, &mut platform);
        assert_eq!(platform.registered, [true, false]);
        assert!(platform.errors.is_empty());
        platform.infos
    };
    for (language, starts, both, command) in [
        (
            Language::English,
            [
                "Bracefly has been registered. ",
                "The registration has been removed. ",
            ],
            "Open With",
            "command",
        ),
        (
            Language::German,
            [
                "Bracefly wurde registriert. ",
                "Die Registrierung wurde aufgehoben. ",
            ],
            "Öffnen mit",
            "in neuen Terminals",
        ),
    ] {
        for open_with in [true, false] {
            let said = said(language, open_with);
            assert_eq!(said.len(), 2);
            for (message, start) in said.iter().zip(starts) {
                assert!(message.starts_with(start), "{message}");
                assert_eq!(message.contains(both), open_with, "{message}");
                assert!(message.contains(command), "{message}");
            }
        }
    }
}

#[test]
fn change_language_lists_the_languages_and_gives_the_file_the_chosen_one() {
    let (folder, paths) = folder("language", &[("data.json", "{\"a\": 1}\n")]);
    let mut window = Workspace::new();
    let mut platform = TestPlatform::default();
    window.open_folder(&folder);
    window.handle(
        &Event::OpenPaths {
            paths: vec![paths[0].clone()],
            wait: None,
            routed: true,
        },
        &viewport(160),
        &mut platform,
    );
    assert_eq!(
        window.active_view().map(|view| view.language()),
        Some(crate::lang::Language::Json)
    );
    run(&mut window, Command::ChangeLanguage, &mut platform);
    assert_eq!(window.listed_names().len(), crate::lang::BUILT_IN.len());
    window.handle(
        &Event::Text("yaml".to_owned()),
        &viewport(160),
        &mut platform,
    );
    assert_eq!(window.listed_names(), ["YAML"]);
    window.handle(
        &Event::Key {
            key: Key::Enter,
            modifiers: Modifiers::default(),
        },
        &viewport(160),
        &mut platform,
    );
    assert!(window.chooser.is_none());
    assert_eq!(
        window.active_view().map(|view| view.language()),
        Some(crate::lang::Language::Yaml)
    );
    // The choice goes into the session.
    let record = window.record(&platform);
    assert_eq!(
        record.tabs[0].choices.language,
        Some(crate::lang::Language::Yaml)
    );
    let _ = std::fs::remove_dir_all(&folder);
}

/// The characters of the text go into the memory of the frame before, also
/// after a page without a file, and the frame is the same as without it.
#[test]
fn the_memory_of_a_frame_serves_the_next_one() {
    use super::driven::{Driven, folder, whole_window};
    let text = "some words in a line\n".repeat(60);
    let place = folder("the-memory-of-a-frame", &[("a.txt", text.as_str())]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    let window = whole_window();
    let longest = |frame: &crate::frame::Frame| {
        let lists = frame.layers.iter().map(|layer| &layer.glyphs);
        let list = lists.max_by_key(|list| list.capacity());
        list.map(|list| (list.as_ptr(), list.capacity()))
    };
    let first = driven.workspace.frame(&window);
    let (same, memory) = (first.clone(), longest(&first));
    assert!(memory.is_some_and(|(_, size)| size > 100));
    driven.workspace.reuse(first);
    let kept = &driven.workspace.spare[0];
    assert_eq!(Some((kept.as_ptr(), kept.capacity())), memory);
    let second = driven.workspace.frame(&window);
    assert_eq!(longest(&second), memory);
    assert!(driven.workspace.spare.is_empty(), "it is in use");
    assert_eq!(second, same);
    driven.workspace.reuse(second);
    // The page of the settings has shorter lists of its own.
    driven.run(Command::Settings);
    let page = driven.workspace.frame(&window);
    assert_ne!(longest(&page), memory);
    driven.workspace.reuse(page);
    driven.run(Command::CloseTab);
    let third = driven.workspace.frame(&window);
    assert_eq!(longest(&third), memory);
    assert_eq!(third, same);
}
