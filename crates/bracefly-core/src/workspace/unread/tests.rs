//! Tests of the files whose text is not there, or not yet: the page in its
//! place, the button that tries again, and what waits for the text.

use std::io::ErrorKind;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{GLANCES, glance};
use crate::reading::{Memory, Reader};
use crate::testing::Held;
use crate::ui::{App, Command, Event, Key, Language, Modifiers};
use crate::workspace::driven::{
    Driven, FILE, assert_files, folder, hold, holding, numbered, started, whole_window,
};
use crate::workspace::reach::Reach;
use crate::workspace::sides::Side;
use crate::workspace::{Keys, Workspace};

impl Driven {
    /// Whether the window looks again soon how far a read is, as its last
    /// event says.
    fn glances(&mut self) -> bool {
        let wake = self.platform.wake.take();
        wake.is_some_and(|wait| (GLANCES[0]..=GLANCES[1]).contains(&wait))
    }

    /// Clicks the button of the page.
    fn press_button(&mut self) {
        let (area, page) = self
            .workspace
            .area_below_bars(&self.workspace.active_island(&whole_window()));
        let layout = self.workspace.missing_layout(Side::Left, &page);
        let layout = layout.expect("a page");
        let (button, _) = layout.button.expect("a button");
        self.click(area.x + button.x + 3.0, area.y + button.y + 3.0);
    }
}

#[test]
fn a_page_tells_how_far_a_file_is_until_its_text_is_there() {
    let text = numbered(100_000);
    let place = folder("unread-page", &[("big.txt", &text)]);
    let percent = |read: u64| read * 100 / text.len() as u64;
    let (mut driven, mut held) = holding(&place);
    driven.open_path(place.join("big.txt"));
    assert_eq!(held.at(), 64 << 10);
    assert_eq!(driven.page(), ["Loading\u{2026} 0%"]);
    // The status bar tells of the file and of no text.
    let rows = driven.rows_shown();
    assert_eq!(rows.last().map(String::as_str), Some("big.txt"));
    held.go_on(Ok(()));
    assert_eq!(held.at(), 320 << 10);
    driven.platform.wake = None;
    assert!(driven.send(&Event::Tick));
    let page = format!("Loading\u{2026} {}%", percent(64 << 10));
    assert_eq!(driven.page(), [page]);
    // It looks again soon, and tells only what is new.
    assert!(driven.glances());
    assert!(!driven.send(&Event::Tick));
    assert!(driven.glances());
    driven.workspace.language = Language::SwissGerman;
    let page = format!("Wird geladen \u{2026} {} %", percent(64 << 10));
    assert_eq!(driven.page(), [page]);
    held.open();
    driven.arrives();
    assert!(driven.whole_text() == text);
    assert_eq!((driven.line(), &*driven.page()[0]), (1, "1 line 1"));
    // Nothing is left to look at.
    driven.send(&Event::Tick);
    assert!(!driven.glances());
}

#[test]
fn how_far_the_file_of_another_tab_is_draws_no_window() {
    let files = [("a.txt", "a\n"), ("big.txt", &numbered(100_000))];
    let place = folder("unread-behind", &files);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    let held = hold(&driven.workspace);
    driven.open_path(place.join("big.txt"));
    held.at();
    let goes_on = |driven: &mut Driven| {
        held.go_on(Ok(()));
        held.at();
        driven.send(&Event::Tick)
    };
    assert!(goes_on(&mut driven));
    // On the side without the keys its page shows.
    driven.run(Command::MoveTab);
    driven.run(Command::OtherSide);
    assert!(goes_on(&mut driven));
    driven.run(Command::MoveTab);
    assert!(!goes_on(&mut driven));
}

#[test]
fn a_window_looks_soon_at_a_short_reading_and_seldom_at_a_long_one() {
    let since = Instant::now();
    let waits = [0, 1, 5, 17, 30, 31, 5000].map(|gone| {
        let now = since + Duration::from_millis(gone);
        glance(since, now).as_millis()
    });
    assert_eq!(waits, [5, 5, 5, 17, 30, 30, 30]);
}

#[test]
fn a_file_that_takes_long_to_open_holds_up_no_window() {
    let text = numbered(300);
    let place = folder("unread-opens", &[("a.txt", &text), ("b.txt", "b\n")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "b.txt");
    let mut held = Held::early();
    let reader = Reader::held(Memory::new(|_| None), &held);
    driven.workspace.editor.borrow_mut().reader = reader;
    driven.open_path(place.join("a.txt"));
    held.at();
    assert_eq!(driven.page(), ["Loading\u{2026} 0%"]);
    // One goes on in another tab.
    driven.run(Command::PreviousTab);
    driven.typed("x");
    assert_eq!(driven.whole_text(), "xb\n");
    driven.run(Command::NextTab);
    // Another program writes the file before it opens. That is no change of
    // what is read, and a save meets nobody there.
    let text = format!("{text}more\n");
    place.write("a.txt", &text);
    held.open();
    driven.arrives();
    assert!(driven.whole_text() == text);
    driven.typed("x");
    driven.a_second_passes();
    assert_eq!(driven.notice(), "");
    let saved = std::fs::read_to_string(place.join("a.txt"));
    assert!(saved.expect("a file") == format!("x{text}"));
}

/// What another program keeps to itself shows on the page, from where one tries
/// it again.
#[cfg(windows)]
#[test]
fn a_file_that_another_program_uses_alone_opens_once_it_lets_go() {
    use std::os::windows::fs::OpenOptionsExt;
    let place = folder("unread-used", &[("a.txt", "one\n")]);
    let path = place.join("a.txt");
    let mut options = std::fs::OpenOptions::new();
    let user = options.read(true).share_mode(0).open(&path);
    let mut driven = Driven::new(&place);
    driven.open_path(path);
    let reason = "The file could not be read: in use by another program.";
    assert_eq!(driven.page(), [reason, "Retry"]);
    assert_eq!(driven.errors(), [""; 0]);
    driven.press_button();
    assert_eq!(driven.page(), [reason, "Retry"]);
    // It says nothing when it lets go.
    drop(user.expect("nobody else uses it"));
    driven.press_button();
    assert_eq!(driven.whole_text(), "one\n");
}

#[test]
fn the_first_frame_waits_for_no_event() {
    let place = folder("unread-first", &[("a.txt", &numbered(20_000))]);
    let (mut driven, mut held) = holding(&place);
    let path = place.join("a.txt");
    assert!(driven.workspace.open_path(&path, &mut driven.platform));
    held.at();
    assert!(driven.is_reading());
    held.open();
    driven.wait();
    assert_eq!(driven.page()[0], "1 line 1");
}

#[test]
fn closing_its_last_tab_stops_the_read_of_a_file() {
    let place = folder("unread-stop", &[("a.txt", &numbered(100_000))]);
    let (mut driven, held) = holding(&place);
    driven.open_path(place.join("a.txt"));
    held.at();
    let mut other = driven.beside(&place, "a.txt");
    // Another window shows it still.
    driven.run(Command::CloseTab);
    assert!(driven.workspace.tabs.is_empty());
    held.go_on(Ok(()));
    held.at();
    other.run(Command::CloseTab);
    held.go_on(Ok(()));
    held.assert_end();
    // So does the end of its window.
    driven.open_path(place.join("a.txt"));
    held.at();
    driven.workspace.closed(&mut driven.platform);
    held.go_on(Ok(()));
    held.assert_end();
}

#[test]
fn a_read_that_fails_tells_why_and_is_tried_again() {
    let text = numbered(50_000);
    let place = folder("unread-failed", &[("a.txt", &text)]);
    let (mut driven, mut held) = holding(&place);
    driven.open_path(place.join("a.txt"));
    let fails = |driven: &mut Driven| {
        held.at();
        held.go_on(Err(ErrorKind::TimedOut.into()));
        driven.arrives();
    };
    fails(&mut driven);
    let page = driven.page();
    assert_eq!(
        page,
        [
            "The file could not be read: the network or the server is not reachable.",
            "Retry"
        ]
    );
    driven.workspace.language = Language::German;
    let page = driven.page();
    assert_eq!(
        page,
        [
            "Die Datei konnte nicht gelesen werden: Das Netzwerk oder der Server ist nicht",
            "erreichbar.",
            "Erneut versuchen"
        ]
    );
    // A click beside the button does nothing, and one on it reads again.
    driven.click(600.0, 700.0);
    assert!(!driven.is_reading());
    driven.press_button();
    assert!(driven.is_reading());
    fails(&mut driven);
    // Enter presses it as long as the page has the keys.
    driven.workspace.keys = Keys::Tree;
    driven.workspace.missing_event(&enter(), &whole_window());
    assert!(!driven.is_reading());
    driven.workspace.keys = Keys::Text;
    driven.key(Key::Down);
    assert!(!driven.is_reading());
    driven.key(Key::Enter);
    assert!(driven.is_reading());
    held.open();
    driven.arrives();
    assert!(driven.whole_text() == text);
    // A file that is gone by then says so at once.
    let (mut driven, mut held) = holding(&place);
    driven.open_path(place.join("a.txt"));
    held.at();
    held.go_on(Err(ErrorKind::TimedOut.into()));
    driven.arrives();
    std::fs::remove_file(place.join("a.txt")).expect("removed");
    driven.key(Key::Enter);
    assert!(!driven.is_reading());
    let page = driven.page();
    assert_eq!(page[0], "The file could not be read: not found.");
    // It is there again before the window hears of it, and no bar says that it
    // is gone once it is read.
    driven.send(&Event::FilesChanged);
    place.write("a.txt", &text);
    driven.key(Key::Enter);
    assert!(driven.is_reading());
    held.open();
    driven.arrives();
    assert!(driven.whole_text() == text);
    assert_eq!(driven.notice(), "");
}

/// Enter without another key.
fn enter() -> Event {
    Event::Key {
        key: Key::Enter,
        modifiers: Modifiers::default(),
    }
}

#[test]
fn a_file_that_needs_too_much_memory_shows_both_numbers() {
    let text = numbered(100_000);
    let place = folder("unread-memory", &[("big.log", &text), ("a.txt", "one\n")]);
    let mut driven = Driven::new(&place);
    // The rest of the editor keeps half of it.
    let left = Arc::new(Mutex::new(2_800_000));
    let shown = Arc::clone(&left);
    let memory = Memory::new(move |_| Some(*shown.lock().expect("no panic")));
    driven.workspace.editor.borrow_mut().reader = Reader::new(memory);
    driven.open_path(place.join("big.log"));
    let page = driven.page();
    assert_eq!(
        page,
        [
            "Opening big.log requires about 1.6 MB of memory, but only 1.4 MB are available.",
            "Retry"
        ]
    );
    driven.workspace.language = Language::SwissGerman;
    let page = driven.page();
    assert_eq!(
        page,
        [
            "Zum Öffnen von big.log werden etwa 1,6 MB Arbeitsspeicher benötigt, verfügbar sind nur",
            "1,4 MB.",
            "Erneut versuchen"
        ]
    );
    // Nothing else of the window suffers from it.
    driven.open_path(place.join("a.txt"));
    assert_eq!(driven.whole_text(), "one\n");
    driven.run(Command::PreviousTab);
    driven.key(Key::Enter);
    assert_eq!(driven.page().len(), 3);
    *left.lock().expect("no panic") = u64::MAX;
    driven.press_button();
    assert!(driven.whole_text() == text);
}

#[test]
fn a_tab_of_the_session_stands_where_it_did_once_its_text_is_there() {
    let text = numbered(50_000);
    let place = folder("unread-session", &[("a.txt", &text), ("b.txt", &text)]);
    let mut driven = Driven::new(&place);
    for (name, line) in [("a.txt", "line 30000"), ("b.txt", "line 20000")] {
        driven.open(&place, name);
        driven.select(line);
    }
    driven.run(Command::ToggleWrapping);
    let record = driven.workspace.record(&driven.platform);
    // The next start reads both side by side, and holds what the session
    // knows until then: a start that ends at once loses no place.
    let editor = Workspace::new().editor;
    let window = Workspace::with_editor(Rc::clone(&editor));
    let mut held = hold(&window);
    let mut again = Driven::of(Workspace::restore(&editor, &record, &Reach::default()));
    again.workspace.started(&mut again.platform);
    assert!(again.glances());
    assert!(
        again
            .workspace
            .tabs
            .iter()
            .all(|tab| tab.doc().is_being_read())
    );
    assert_eq!(again.workspace.record(&again.platform).tabs, record.tabs);
    held.open();
    again.arrives();
    assert_eq!(again.selected(), ("b.txt".into(), "line 20000".into()));
    let wraps = |driven: &Driven| driven.workspace.active_view().expect("a tab").wraps();
    assert_eq!(wraps(&again), wraps(&driven));
    again.run(Command::NextTab);
    if again.is_reading() {
        again.arrives();
    }
    assert_ne!(wraps(&again), wraps(&driven));
    assert_eq!(again.selected(), ("a.txt".into(), "line 30000".into()));
    assert_eq!(again.workspace.record(&again.platform).tabs, record.tabs);
}

#[test]
fn a_closed_tab_comes_back_to_its_place_and_to_its_steps_of_undo() {
    let text = numbered(50_000);
    let place = folder("unread-reopen", &[("a.txt", &text)]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.typed("x");
    driven.select("line 30000");
    driven.run(Command::CloseTab);
    let mut held = hold(&driven.workspace);
    // Closed again before the text was there, it keeps both.
    driven.run(Command::ReopenClosedTab);
    held.at();
    assert!(driven.is_reading() && !driven.run(Command::Undo));
    driven.run(Command::CloseTab);
    held.go_on(Ok(()));
    held.assert_end();
    driven.run(Command::ReopenClosedTab);
    held.open();
    driven.arrives();
    assert_eq!(driven.selected(), ("a.txt".into(), "line 30000".into()));
    assert!(driven.run(Command::Undo));
    assert!(driven.whole_text() == text);
}

#[test]
fn back_leads_to_its_place_in_a_file_that_is_read_again() {
    let text = numbered(50_000);
    let place = folder("unread-back", &[("a.txt", &text), ("b.txt", &text)]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.run(Command::SelectAll);
    driven.select("line 30000");
    driven.open_path(place.join("b.txt"));
    driven.go_to_file(&place, "a.txt");
    driven.select("line 40000");
    driven.go_to_file(&place, "b.txt");
    driven.run(Command::PreviousTab);
    driven.run(Command::CloseTab);
    let mut held = hold(&driven.workspace);
    assert!(driven.run(Command::Back));
    held.at();
    // The reading is no place, and going on from it is no jump.
    assert!(driven.is_reading());
    driven.click(600.0, 400.0);
    held.open();
    driven.arrives();
    assert_eq!(driven.at(), ("a.txt".into(), 40_000));
    assert_eq!(driven.selected().1, "line 40000");
    assert!(driven.run(Command::Forward));
    assert_eq!(driven.at(), ("b.txt".into(), 1));
    // A text that was not there when one left it is no place.
    let mut driven = Driven::new(&place);
    driven.open(&place, "b.txt");
    let held = hold(&driven.workspace);
    driven.open_path(place.join("a.txt"));
    held.at();
    driven.run(Command::PreviousTab);
    assert!(!driven.run(Command::Back));
    assert_eq!(driven.at(), ("b.txt".into(), 1));
}

#[test]
fn the_places_in_a_file_that_is_read_again_wait_for_its_text() {
    let text = numbered(50_000);
    let place = folder("unread-places", &[("a.txt", &text), ("b.txt", "b\n")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "b.txt");
    driven.open(&place, "a.txt");
    let modifiers = Modifiers {
        control: true,
        ..Modifiers::default()
    };
    for line in ["line 10000", "line 20000", "line 30000"] {
        driven.select(line);
        let key = Key::Home;
        driven.send(&Event::Key { key, modifiers });
    }
    driven.run(Command::CloseTab);
    let mut held = hold(&driven.workspace);
    assert!(driven.run(Command::Back));
    held.at();
    // Another window changes a text meanwhile, and one goes on to the place
    // before.
    driven.send(&Event::TextsChanged);
    assert!(driven.run(Command::Back));
    assert!(driven.is_reading());
    held.open();
    driven.arrives();
    assert_eq!(driven.at(), ("a.txt".into(), 30_000));
    assert!(driven.run(Command::Back));
    assert_eq!(driven.at(), ("a.txt".into(), 20_000));
}

#[test]
fn a_match_and_a_line_show_once_their_file_is_read() {
    let mut text = numbered(50_000);
    text.push_str("needle\nand another needle\n");
    let place = folder("unread-match", &[("sub/a.txt", &text)]);
    let (mut driven, mut held) = holding(&place);
    driven.run(Command::FindInFolder);
    driven.search("needle");
    driven.run(Command::NextResult);
    driven.run(Command::NextResult);
    held.at();
    assert!(driven.is_reading());
    held.open();
    driven.arrives();
    // The second one, on which the list stands meanwhile.
    assert_eq!(driven.selected(), ("a.txt".into(), "needle".into()));
    assert_eq!(driven.line(), 50_002);
    // A search finds in a file that is still read for its tab.
    let (mut driven, mut held) = holding(&place);
    driven.open_path(place.join("sub/a.txt"));
    held.at();
    driven.run(Command::FindInFolder);
    driven.search("another");
    driven.run(Command::NextResult);
    held.open();
    driven.arrives();
    assert_eq!(driven.selected(), ("a.txt".into(), "another".into()));
    // The bar about the settings file leads to a line of it.
    let mut settings = "# a comment\n".repeat(9_000);
    settings.push_str("wrap = 7\n");
    place.write(FILE, &settings);
    let mut windows = started(&place, None, &[], Language::English);
    let mut driven = windows.pop().expect("a window");
    let mut held = hold(&driven.workspace);
    driven.press_notice("Open");
    held.at();
    held.open();
    driven.arrives();
    assert_eq!(driven.line(), 9_001);
}

#[test]
fn two_windows_with_a_file_read_it_once_and_both_show_it() {
    let text = numbered(50_000);
    let place = folder("unread-windows", &[("a.txt", &text)]);
    let (mut first, mut held) = holding(&place);
    first.open_path(place.join("a.txt"));
    held.at();
    let mut second = first.beside(&place, "a.txt");
    assert_eq!(second.page(), ["Loading\u{2026} 0%"]);
    first.platform.posted.clear();
    held.open();
    first.arrives();
    // The one that takes the text tells the other.
    let told = [(second.workspace.id, Event::TextsChanged)];
    assert_eq!(first.platform.posted, told);
    second.send(&Event::TextsChanged);
    assert_eq!(second.page()[0], "1 line 1");
    assert!(second.whole_text() == text);
}

#[test]
fn a_change_during_the_first_read_is_looked_at_after_it() {
    let text = numbered(50_000);
    let place = folder("unread-changed", &[("a.txt", &text), ("b.txt", "b\n")]);
    let (mut driven, mut held) = holding(&place);
    driven.open_path(place.join("a.txt"));
    held.at();
    let new = format!("new\n{text}");
    place.write("a.txt", &new);
    driven.send(&Event::FilesChanged);
    assert!(driven.is_reading());
    held.open();
    driven.arrives();
    driven.is_renewed();
    assert!(driven.whole_text() == new);
    assert_eq!(driven.notice(), "");
    // One whose file goes away meanwhile keeps what was read, and the window
    // is drawn again, because its tab tells that also behind another one.
    for is_behind in [false, true] {
        place.write("a.txt", &new);
        let mut driven = Driven::new(&place);
        driven.open(&place, "b.txt");
        let mut held = hold(&driven.workspace);
        driven.open_path(place.join("a.txt"));
        held.at();
        std::fs::remove_file(place.join("a.txt")).expect("removed");
        driven.send(&Event::FilesChanged);
        if is_behind {
            driven.run(Command::PreviousTab);
        }
        held.open();
        driven.wait_for(1);
        assert!(driven.send(&Event::Tick));
        driven.workspace.activate(1);
        assert!(driven.whole_text() == new);
        let gone = "The file was deleted or moved by another program. Save";
        assert_eq!(driven.notice(), gone);
    }
}

#[test]
fn a_file_without_a_text_is_read_again_when_another_program_changes_it() {
    let text = numbered(20_000);
    let place = folder("unread-again", &[]);
    place.write("a.bin", [0_u8, 1, 2, 0xFF].repeat(40));
    let mut driven = Driven::new(&place);
    driven.open_path(place.join("a.bin"));
    let page = ["a.bin is not a text file (160 bytes)", "Open as Text"];
    assert_eq!(driven.page(), page);
    let held = hold(&driven.workspace);
    driven.workspace.tabs[0].doc_mut().reader = Reader::held(Memory::new(|_| None), &held);
    place.write("a.bin", &text);
    assert!(driven.send(&Event::FilesChanged));
    held.at();
    assert_eq!(driven.page(), ["Loading\u{2026} 0%"]);
    // That it was no text is over.
    assert_eq!(driven.workspace.tabs[0].doc().lock, None);
    held.go_on(Ok(()));
    held.at();
    held.go_on(Ok(()));
    driven.arrives();
    assert!(driven.whole_text() == text);
    // One that failed waits for the button as long as its file is the same.
    let held = hold(&driven.workspace);
    place.write("b.txt", &text);
    driven.open_path(place.join("b.txt"));
    held.at();
    held.go_on(Err(ErrorKind::TimedOut.into()));
    driven.arrives();
    driven.send(&Event::FilesChanged);
    assert!(!driven.is_reading() && driven.page()[1] == "Retry");
    place.write("b.txt", format!("{text}and more\n"));
    driven.send(&Event::FilesChanged);
    assert!(driven.is_reading());
}

#[test]
fn a_replacing_in_the_folder_waits_for_the_texts_of_its_open_files() {
    let lines = numbered(20_000);
    let [one, two] = ["one", "two"].map(|first| format!("{first} three\n{lines}"));
    let place = folder(
        "unread-replacing",
        &[("a.txt", &one), ("b.txt", "one one\n")],
    );
    let (mut driven, mut held) = holding(&place);
    driven.find_to_replace("one", "two");
    driven
        .workspace
        .open_document(&place.join("a.txt"), &mut driven.workspace.conventions())
        .expect("it opens");
    held.at();
    assert!(driven.is_reading());
    held.open();
    assert!(driven.run(Command::ReplaceAll));
    assert_eq!(driven.errors(), [""; 0]);
    assert!(driven.whole_text() == two);
    driven.a_second_passes();
    assert_files(&place, &[("a.txt", &two), ("b.txt", "two two\n")]);
    // One that could not be read is named, and stays.
    let held = hold(&driven.workspace);
    let text = "two more\n".repeat(10_000);
    place.write("c.txt", &text);
    driven.open_path(place.join("c.txt"));
    held.at();
    held.go_on(Err(ErrorKind::TimedOut.into()));
    driven.arrives();
    let left = "Nothing was replaced in 1 file:\n\
                \n\
                c.txt: the network or the server is not reachable";
    driven.find_to_replace("more", "less");
    driven.run(Command::ReplaceMatch);
    assert_eq!(driven.errors(), [left]);
    assert_eq!(driven.rows()[..2], ["c.txt", "1: two more"]);
    driven.find_to_replace("two", "one");
    driven.run(Command::ReplaceAll);
    assert_eq!(driven.errors(), [left]);
    driven.a_second_passes();
    let changed = [("c.txt", &*text), ("a.txt", &one), ("b.txt", "one one\n")];
    assert_files(&place, &changed);
}

#[test]
fn a_tool_waits_for_a_tab_whose_text_is_still_to_come() {
    let place = folder("unread-wait", &[("a.txt", &numbered(50_000))]);
    let (mut driven, held) = holding(&place);
    driven.send(&Event::OpenPaths {
        paths: vec![place.join("a.txt")],
        wait: Some(7),
        routed: true,
    });
    held.at();
    assert!(driven.is_reading() && driven.platform.released.is_empty());
    driven.run(Command::CloseTab);
    assert_eq!(driven.platform.released, [7]);
}

/// What the user calls a text, and is an archive.
const ARCHIVE: &[u8] = b"PK\x03\x04\x14\0\0\x08\0\xE9\x81\xFF SKILL.md\r\nsecond \xB5\nend";

/// The same with a character for each byte.
fn archive_text() -> String {
    let signs = ARCHIVE.iter().map(|&byte| char::from(byte));
    signs.collect()
}

/// A file that is no text, with an ending that nobody knows.
fn archive(test: &str) -> (crate::testing::Place, Driven) {
    let place = folder(test, &[("a.txt", "one\n")]);
    place.write("a.skill", ARCHIVE);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.skill");
    (place, driven)
}

impl Driven {
    /// Whether the active file shows as text though it is none.
    fn is_made_text(&self) -> bool {
        let tabs = &self.workspace.tabs;
        tabs[tabs.active_index()].doc().is_made_text()
    }
}

#[test]
fn a_file_that_is_no_text_opens_as_text_with_the_button_or_enter() {
    for by_mouse in [true, false] {
        let (place, mut driven) = archive("as-text");
        driven.workspace.language = Language::SwissGerman;
        let page = ["a.skill ist keine Textdatei (35 Bytes)", "Als Text öffnen"];
        assert_eq!(driven.page(), page);
        // Other keys do nothing.
        driven.typed("x ");
        driven.key(Key::Down);
        assert_eq!(driven.page(), page);
        if by_mouse {
            driven.press_button();
        } else {
            driven.key(Key::Enter);
        }
        assert_eq!(driven.whole_text(), archive_text());
        assert!(driven.is_made_text());
        // It is there to be read, searched and copied, and stays as it is.
        driven.run(Command::Find);
        driven.typed("skill");
        assert_eq!(driven.selected().1, "SKILL");
        driven.key(Key::Escape);
        for command in [
            Command::Copy,
            Command::Cut,
            Command::Paste,
            Command::DeleteLine,
        ] {
            driven.run(command);
        }
        assert_eq!(driven.platform.clipboard.as_deref(), Some("SKILL"));
        assert_eq!(
            driven.notice(),
            "Die Datei ist schreibgeschützt, weil sie keine Textdatei ist. ×"
        );
        driven.press_notice("\u{D7}");
        driven.typed("y");
        assert!(
            driven
                .notice()
                .starts_with("Die Datei ist schreibgeschützt")
        );
        driven.press_notice("\u{D7}");
        for command in [Command::Save, Command::SaveAs, Command::Format] {
            driven.run(command);
            driven.a_second_passes();
        }
        assert!(
            driven
                .notice()
                .starts_with("Die Datei ist schreibgeschützt")
        );
        assert!(driven.platform.suggested.is_empty());
        assert_eq!(driven.whole_text(), archive_text());
        assert_eq!(
            std::fs::read(place.join("a.skill")).expect("a file"),
            ARCHIVE
        );
        // Nobody is asked when it closes.
        driven.run(Command::CloseTab);
        assert!(driven.workspace.tabs.is_empty() && driven.platform.asked.is_empty());
    }
}

#[test]
fn a_file_that_opened_as_text_does_so_again() {
    let (place, mut driven) = archive("as-text-again");
    driven.key(Key::Enter);
    driven.key(Key::Down);
    driven.key(Key::End);
    let record = |driven: &Driven| {
        let tabs = &driven.workspace.tabs;
        tabs[tabs.active_index()].record().expect("a file")
    };
    let before = record(&driven);
    assert!(before.choices.as_text && before.cursor > 20);
    // Its tab comes back, and so does the file when it opens in another way.
    driven.run(Command::CloseTab);
    driven.run(Command::ReopenClosedTab);
    driven.workspace.follow_readings();
    assert_eq!(
        (driven.whole_text(), record(&driven)),
        (archive_text(), before.clone())
    );
    driven.run(Command::CloseTab);
    driven.open(&place, "a.skill");
    assert_eq!(driven.whole_text(), archive_text());
    // Another file is another choice.
    place.write("b.skill", ARCHIVE);
    driven.open(&place, "b.skill");
    assert_eq!(driven.page()[1], "Open as Text");
}

#[test]
fn the_session_brings_a_file_back_as_text() {
    let place = folder("as-text-session", &[("a.txt", "one\n")]);
    place.write("a.skill", ARCHIVE);
    place.write("b.skill", ARCHIVE);
    let session = Some(place.join("own/session.toml"));
    let paths = ["a.txt", "b.skill", "a.skill"].map(|name| place.join(name));
    let mut windows = started(&place, session.clone(), &paths, Language::English);
    let first = &mut windows[0];
    first.workspace.follow_readings();
    first.key(Key::Enter);
    first.key(Key::Down);
    assert_eq!((first.line(), first.is_made_text()), (2, true));
    let editor = Rc::clone(&first.workspace.editor);
    editor.borrow_mut().write_session_now(&first.platform);
    drop(windows);
    let mut windows = started(&place, session, &[], Language::English);
    let first = &mut windows[0];
    first.send(&Event::Tick);
    assert_eq!(first.row(), ["a.txt", "b.skill", "[a.skill]"]);
    assert_eq!((first.whole_text(), first.line()), (archive_text(), 2));
    assert!(first.is_made_text());
    first.go_to("b.skill");
    first.workspace.follow_readings();
    assert_eq!(first.page()[1], "Open as Text");
}

/// Another program goes on with the file: it shows what is there, and one that is text by then
/// is one like any other.
#[test]
fn a_file_that_opened_as_text_follows_other_programs() {
    let (place, mut driven) = archive("as-text-changes");
    driven.key(Key::Enter);
    let longer = [ARCHIVE, b"\0more\xE9"].concat();
    place.write("a.skill", &longer);
    driven.send(&Event::FilesChanged);
    let doc = Rc::clone(&driven.workspace.tabs[0].doc);
    driven.workspace.settle_text(&doc);
    assert!(driven.is_made_text());
    assert_eq!(
        driven.whole_text(),
        format!("{}\0more\u{E9}", archive_text())
    );
    assert_eq!(driven.notice(), "");
    // Now it is text: it can be changed and is saved in its own encoding.
    place.write("a.skill", "caf\u{E9}\n");
    doc.borrow_mut().rests = None;
    driven.send(&Event::FilesChanged);
    driven.workspace.settle_text(&doc);
    assert_eq!(
        (driven.whole_text(), driven.is_made_text()),
        ("caf\u{E9}\n".into(), false)
    );
    driven.to_start();
    driven.typed("x");
    driven.a_second_passes();
    assert_eq!(driven.notice(), "");
    let saved = std::fs::read_to_string(place.join("a.skill"));
    assert_eq!(saved.expect("a text"), "xcaf\u{E9}\n");
    // And none again: it shows as before, and no step of undo leads into it.
    place.write("a.skill", ARCHIVE);
    doc.borrow_mut().rests = None;
    driven.send(&Event::FilesChanged);
    driven.workspace.settle_text(&doc);
    assert!(driven.is_made_text());
    driven.run(Command::Undo);
    driven.a_second_passes();
    assert_eq!(driven.whole_text(), archive_text());
    assert_eq!(
        std::fs::read(place.join("a.skill")).expect("a file"),
        ARCHIVE
    );
}

/// The pages of the editor itself are no text either. Enter on them does what it did.
#[test]
fn a_page_of_the_editor_has_no_such_button() {
    let place = folder("as-text-pages", &[]);
    let mut driven = Driven::new(&place);
    for opens in [Command::Settings, Command::WhatIsNew, Command::About] {
        driven.run(opens);
        let before = driven.workspace.tabs.len();
        for _ in 0..2 {
            driven.key(Key::Enter);
        }
        assert_eq!(driven.workspace.tabs.len(), before, "{opens:?}");
        let island = driven.workspace.active_island(&whole_window());
        let (_, page) = driven.workspace.area_below_bars(&island);
        let layout = driven.workspace.missing_layout(Side::Left, &page);
        assert!(
            layout.is_none_or(|layout| layout.button.is_none()),
            "{opens:?}"
        );
        let tabs = &driven.workspace.tabs;
        assert!(
            !tabs[tabs.active_index()].doc().is_being_read(),
            "{opens:?}"
        );
    }
}

/// The search of the folder passes over such a file as before, open or not.
#[test]
fn the_folder_search_finds_nothing_in_a_file_that_shows_as_text() {
    let (_place, mut driven) = archive("as-text-search");
    driven.key(Key::Enter);
    assert!(driven.is_made_text());
    driven.run(Command::FindInFolder);
    for (query, told) in [("SKILL", "No matches"), ("one", "1 match")] {
        driven.run(Command::SelectAll);
        driven.search(query);
        let rows = driven.rows_shown();
        assert!(
            rows.iter().any(|row| row.starts_with(told)),
            "{query}: {rows:?}"
        );
    }
}
