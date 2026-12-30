//! Tests of the settings of the automatic saving: another pause, and none at
//! all, when nothing is saved by itself and closing asks.

use std::time::Duration;

use super::bytes;
use crate::testing::Place;
use crate::ui::{App, Command, Event, Key, SaveChoice};
use crate::workspace::driven::{Driven, folder};
use crate::workspace::{Keys, editor};

/// A window with the folder of the test `test`, whose settings file has the
/// text `settings`; the file `a.txt` is open, `b.txt` is not.
fn with_settings(test: &str, settings: &str) -> (Place, Driven) {
    let files = [
        ("a.txt", "one\n"),
        ("b.txt", "two\n"),
        ("own/set.toml", settings),
    ];
    let place = folder(&format!("saving-{test}"), &files);
    let path = Some(place.join("own/set.toml"));
    let mut started = editor::start(None, path, &[place.to_path_buf()], |_| None);
    let (window, _) = started.windows.pop().expect("a window");
    let mut driven = Driven::of(window);
    driven.workspace.started(&mut driven.platform);
    driven.open(&place, "a.txt");
    (place, driven)
}

/// How long the window waits until it saves by itself, if it does.
fn wait(driven: &mut Driven) -> Option<Duration> {
    driven.workspace.schedule_saves(&mut driven.platform).1
}

/// The same with the automatic saving switched off.
fn by_hand(test: &str) -> (Place, Driven) {
    with_settings(test, "auto_save = false\n")
}

#[test]
fn the_pause_is_that_of_the_settings() {
    let (place, mut driven) = with_settings("pause", "auto_save_delay = 30\n");
    driven.typed("x");
    let first = wait(&mut driven).expect("a save to come");
    assert!(first > Duration::from_secs(25) && first <= Duration::from_secs(30));
    driven.send(&Event::Tick);
    assert_eq!(bytes(&place, "a.txt"), b"one\n");
    // A shorter one counts for what waits already.
    place.write("own/set.toml", "auto_save_delay = 0.1\n");
    driven.send(&Event::SettingsChanged);
    let next = wait(&mut driven).unwrap_or_default();
    assert!(next <= Duration::from_millis(100), "{next:?}");
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"xone\n");
    assert!(!driven.file_state().1);
    // The loss of the focus does not wait for it.
    place.write("own/set.toml", "auto_save_delay = 60\n");
    driven.send(&Event::SettingsChanged);
    driven.typed("y");
    driven.send(&Event::Focus(false));
    assert_eq!(bytes(&place, "a.txt"), b"xyone\n");
}

#[cfg(windows)]
#[test]
fn a_save_that_fails_tells_so_in_the_chosen_language() {
    let (place, mut driven) = with_settings("language", "language = \"de\"\n");
    driven.typed("x");
    place.deny_writing("a.txt", true);
    driven.a_second_passes();
    place.deny_writing("a.txt", false);
    let bar = driven.notice();
    assert!(bar.starts_with("Keine Schreibberechtigung"), "{bar}");
}

#[test]
fn nothing_is_saved_by_itself_when_that_is_off() {
    let (place, mut driven) = by_hand("off");
    driven.typed("x");
    assert_eq!(wait(&mut driven), None);
    driven.a_second_passes();
    driven.send(&Event::Focus(false));
    driven.send(&Event::Tick);
    driven.send(&Event::Focus(true));
    // Neither when another tab comes to the front.
    driven.open(&place, "b.txt");
    driven.send(&Event::Tick);
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"one\n");
    driven.workspace.activate(0);
    assert!(driven.file_state().1);
    driven.run(Command::Save);
    assert_eq!(bytes(&place, "a.txt"), b"xone\n");
    assert!(!driven.file_state().1);
    // Switched on again, what waits is saved.
    driven.typed("y");
    place.write("own/set.toml", "");
    driven.send(&Event::SettingsChanged);
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"xyone\n");
    assert_eq!(driven.platform.asked, [""; 0]);
}

#[test]
fn closing_asks_for_every_text_that_is_not_saved() {
    for choice in [SaveChoice::Cancel, SaveChoice::Discard, SaveChoice::Save] {
        let (place, mut driven) = by_hand("close");
        driven.platform.choice = Some(choice);
        // Without a change nobody asks.
        driven.open(&place, "b.txt");
        driven.run(Command::CloseTab);
        assert_eq!(driven.platform.asked, [""; 0]);
        driven.typed("x");
        driven.run(Command::CloseTab);
        assert_eq!(driven.platform.asked, ["Save the changes to a.txt?"]);
        let is_open = choice == SaveChoice::Cancel;
        assert_eq!(driven.workspace.tab_count(), usize::from(is_open));
        let text: &[u8] = if choice == SaveChoice::Save {
            b"xone\n"
        } else {
            b"one\n"
        };
        assert_eq!(bytes(&place, "a.txt"), text);
        // A window asks the same.
        let (place, mut driven) = by_hand("close-window");
        driven.platform.choice = Some(choice);
        driven.typed("x");
        let closes = driven.workspace.close_requested(&mut driven.platform);
        assert_eq!(closes, !is_open, "{choice:?}");
        assert_eq!(driven.platform.asked, ["Save the changes to a.txt?"]);
        assert_eq!(bytes(&place, "a.txt"), text);
    }
}

#[test]
fn a_text_that_is_being_saved_as_it_stands_is_not_asked_for() {
    let (place, mut driven) = by_hand("close-running");
    driven.platform.held = Some(Vec::new());
    driven.typed("x");
    driven.run(Command::Save);
    let writes = driven.platform.go_on();
    assert!(driven.workspace.close_requested(&mut driven.platform));
    assert_eq!(driven.platform.asked, [""; 0]);
    assert_eq!(bytes(&place, "a.txt"), b"xone\n");
    writes.join().expect("no panic");
    // What was typed since is not in that save, unless Save asked for it, too.
    for asks_again in [false, true] {
        let (place, mut driven) = by_hand("close-typed");
        driven.platform.choice = Some(SaveChoice::Cancel);
        driven.platform.held = Some(Vec::new());
        driven.typed("x");
        driven.run(Command::Save);
        driven.typed("y");
        if asks_again {
            driven.run(Command::Save);
        }
        let writes = driven.platform.go_on();
        let closes = driven.workspace.close_requested(&mut driven.platform);
        assert_eq!(closes, asks_again);
        let asked = driven.platform.asked.len();
        assert_eq!(asked, usize::from(!asks_again));
        writes.join().expect("no panic");
        let written: &[u8] = if asks_again { b"xyone\n" } else { b"xone\n" };
        assert_eq!(bytes(&place, "a.txt"), written);
    }
}

#[cfg(windows)]
#[test]
fn a_text_that_cannot_be_written_keeps_its_file_out_of_the_trash() {
    let (place, mut driven) = by_hand("trash-denied");
    driven.typed("x");
    place.deny_writing("a.txt", true);
    driven.choose_in_tree("a.txt");
    driven.run(Command::MoveToTrash);
    place.deny_writing("a.txt", false);
    assert_eq!(driven.errors().len(), 1);
    assert!(driven.platform.trashed.is_empty());
    assert_eq!(driven.workspace.tab_count(), 1);
}

#[test]
fn a_file_goes_with_its_text_to_the_trash_and_without_it_to_another_name() {
    // The tab closes with the file, so the trash gets the text.
    let (place, mut driven) = by_hand("trash");
    driven.typed("x");
    driven.choose_in_tree("a.txt");
    driven.run(Command::MoveToTrash);
    assert_eq!(driven.platform.trashed, [place.join("a.txt")]);
    assert_eq!(driven.workspace.tab_count(), 0);
    assert_eq!(driven.platform.asked, [""; 0]);
    // A new name saves nothing, and the tab keeps its text.
    let (place, mut driven) = by_hand("rename");
    driven.typed("x");
    driven.choose_in_tree("a.txt");
    driven.run(Command::Rename);
    driven.key(Key::Home);
    driven.search("z");
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(bytes(&place, "za.txt"), b"one\n");
    assert_eq!(driven.file_state(), ("za.txt".to_owned(), true));
    driven.workspace.keys = Keys::Text;
    driven.run(Command::Save);
    assert_eq!(bytes(&place, "za.txt"), b"xone\n");
}
