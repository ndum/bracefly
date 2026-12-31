//! Tests of files that another program changed or removed before the system
//! told the window of it: a save, a new name or the trash comes first.

mod renewing;

use super::Outside;
use crate::testing::Place;
use crate::ui::{Command, Event, Key, SaveChoice};
use crate::workspace::Keys;
use crate::workspace::driven::{Driven, folder};

/// A window with a folder of the files `a.txt` and `sub/b.txt`, the file
/// `name` open with "mine " typed at its start, which is not saved yet.
fn typed_in(test: &str, name: &str) -> (Place, Driven) {
    let files = [("a.txt", "a\n"), ("sub/b.txt", "b\n")];
    let place = folder(&format!("outside-{test}"), &files);
    let mut driven = Driven::new(&place);
    driven.open(&place, name);
    driven.typed("mine ");
    (place, driven)
}

/// What the file `name` holds; `None` where there is none.
fn content(place: &Place, name: &str) -> Option<String> {
    std::fs::read_to_string(place.join(name)).ok()
}

/// What another program did to the file of the active tab.
fn outside(driven: &Driven) -> Option<Outside> {
    driven.workspace.tabs[driven.workspace.tabs.active_index()]
        .doc()
        .outside
}

/// Something can change between the look at a file and the beginning of the watch on its
/// folder, of which no system tells.
#[test]
fn what_came_before_the_watch_began_is_looked_for() {
    let files = [("a.txt", "a\n"), ("sub/b.txt", "b\n")];
    let place = folder("outside-watched", &files);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    assert!(!driven.send(&Event::Watched));
    place.write("a.txt", "theirs\n");
    assert!(driven.send(&Event::Watched));
    assert_eq!(driven.whole_text(), "theirs\n");
    assert!(!driven.send(&Event::Watched));
    place.write("c.txt", "c\n");
    assert!(driven.send(&Event::Watched));
    assert!(driven.rows_shown().iter().any(|row| row.contains("c.txt")));
}

#[test]
fn a_save_leaves_alone_what_another_program_wrote_since() {
    let (place, mut driven) = typed_in("unseen", "a.txt");
    place.write("a.txt", "theirs\n");
    // The pause passes before the system has told of the change.
    driven.a_second_passes();
    assert_eq!(content(&place, "a.txt").as_deref(), Some("theirs\n"));
    assert_eq!(outside(&driven), Some(Outside::Changed));
    assert!(driven.notice().contains("Keep My Version"));
    assert_eq!(driven.whole_text(), "mine a\n");
    // The user decides, and the next saves go on as ever.
    driven.press_notice("Keep My Version");
    assert_eq!(content(&place, "a.txt").as_deref(), Some("mine a\n"));
    assert_eq!(outside(&driven), None);
    driven.typed("and more ");
    driven.a_second_passes();
    let saved = content(&place, "a.txt");
    assert_eq!(saved.as_deref(), Some("mine and more a\n"));
    // Save by hand asks no less.
    driven.typed("x");
    place.write("a.txt", "theirs again\n");
    driven.run(Command::Save);
    assert_eq!(content(&place, "a.txt").as_deref(), Some("theirs again\n"));
    assert_eq!(outside(&driven), Some(Outside::Changed));
}

#[test]
fn a_save_does_not_bring_back_a_file_that_is_gone() {
    let (place, mut driven) = typed_in("unseen-gone", "a.txt");
    std::fs::remove_file(place.join("a.txt")).expect("removed");
    driven.a_second_passes();
    assert_eq!(content(&place, "a.txt"), None);
    assert_eq!(outside(&driven), Some(Outside::Gone));
    // Only the user does.
    driven.run(Command::Save);
    assert_eq!(content(&place, "a.txt").as_deref(), Some("mine a\n"));
    assert_eq!(outside(&driven), None);
}

#[test]
fn save_leaves_a_file_that_came_back_with_another_text() {
    let place = folder("back-other", &[("a.txt", "a\n")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    std::fs::remove_file(place.join("a.txt")).expect("removed");
    driven.send(&Event::FilesChanged);
    assert_eq!(outside(&driven), Some(Outside::Gone));
    // The window has not heard of it yet. Its own text has no changes, so it
    // takes the new one, and nothing is written.
    place.write("a.txt", "theirs\n");
    driven.platform.held = Some(Vec::new());
    driven.run(Command::Save);
    let writes = driven.platform.held.take();
    assert_eq!(writes.map(|writes| writes.len()), Some(0));
    assert_eq!(outside(&driven), None);
    assert_eq!(driven.whole_text(), "theirs\n");
    assert_eq!(content(&place, "a.txt").as_deref(), Some("theirs\n"));
}

#[test]
fn a_file_that_came_back_as_it_was_is_saved_after_the_next_pause() {
    let (place, mut driven) = typed_in("unseen-back", "a.txt");
    std::fs::rename(place.join("a.txt"), place.join("away.txt")).expect("moved");
    driven.platform.held = Some(Vec::new());
    driven.a_second_passes();
    let mut tasks = driven.platform.held.take().expect("the write");
    let told = tasks.pop().expect("one")().expect("its end");
    // It is back before the window hears that the write found nothing.
    std::fs::rename(place.join("away.txt"), place.join("a.txt")).expect("moved back");
    driven.send(&told);
    assert_eq!(outside(&driven), None);
    assert_eq!(content(&place, "a.txt").as_deref(), Some("a\n"));
    driven.a_second_passes();
    assert_eq!(content(&place, "a.txt").as_deref(), Some("mine a\n"));
}

#[test]
fn closing_a_tab_asks_instead_of_writing_over_another_program() {
    let (place, mut driven) = typed_in("unseen-close", "a.txt");
    place.write("a.txt", "theirs\n");
    driven.run(Command::CloseTab);
    assert_eq!(driven.platform.asked.len(), 1);
    assert_eq!(driven.workspace.tab_count(), 1);
    assert_eq!(content(&place, "a.txt").as_deref(), Some("theirs\n"));
    // The window knows of it by now and does not even try to write.
    driven.platform.held = Some(Vec::new());
    driven.run(Command::CloseTab);
    assert_eq!(driven.platform.asked.len(), 2);
    let writes = driven.platform.held.take();
    assert_eq!(writes.map(|writes| writes.len()), Some(0));
    // The answer decides.
    driven.platform.choice = Some(SaveChoice::Save);
    driven.run(Command::CloseTab);
    assert_eq!(driven.workspace.tab_count(), 0);
    assert_eq!(content(&place, "a.txt").as_deref(), Some("mine a\n"));
}

#[test]
fn a_new_name_moves_the_file_of_another_program_and_the_bar_still_asks() {
    for is_seen in [true, false] {
        let (place, mut driven) = typed_in(&format!("rename-{is_seen}"), "a.txt");
        place.write("a.txt", "theirs\n");
        if is_seen {
            driven.send(&Event::FilesChanged);
        }
        driven.choose_in_tree("a.txt");
        driven.run(Command::Rename);
        // The field has the name without its extension selected.
        driven.search("c");
        assert_eq!(driven.errors(), [""; 0]);
        assert_eq!(content(&place, "a.txt"), None);
        assert_eq!(content(&place, "c.txt").as_deref(), Some("theirs\n"));
        assert_eq!(driven.whole_text(), "mine a\n");
        assert_eq!(outside(&driven), Some(Outside::Changed));
        driven.press_notice("Keep My Version");
        assert_eq!(content(&place, "c.txt").as_deref(), Some("mine a\n"));
        assert_eq!(content(&place, "a.txt"), None);
    }
}

#[test]
fn a_new_name_for_the_folder_does_not_bring_back_a_file_that_is_gone() {
    let (place, mut driven) = typed_in("rename-gone", "sub/b.txt");
    std::fs::remove_file(place.join("sub/b.txt")).expect("removed");
    driven.send(&Event::FilesChanged);
    driven.choose_in_tree("sub");
    driven.run(Command::Rename);
    driven.search("other");
    assert_eq!(driven.errors(), [""; 0]);
    assert!(place.join("other").is_dir());
    assert_eq!(content(&place, "other/b.txt"), None);
    assert_eq!(outside(&driven), Some(Outside::Gone));
    // Save writes it, where its folder is now.
    driven.workspace.keys = Keys::Text;
    driven.run(Command::Save);
    assert_eq!(content(&place, "other/b.txt").as_deref(), Some("mine b\n"));
}

#[test]
fn the_trash_gets_what_the_file_holds_and_the_tab_keeps_the_only_copy() {
    for is_seen in [true, false] {
        let (place, mut driven) = typed_in(&format!("trash-{is_seen}"), "a.txt");
        driven.open(&place, "sub/b.txt");
        place.write("a.txt", "theirs\n");
        if is_seen {
            driven.send(&Event::FilesChanged);
        }
        driven.choose_in_tree("a.txt");
        driven.key(Key::Delete);
        assert_eq!(driven.platform.trashed, [place.join("a.txt")]);
        let tabs = &driven.workspace.tabs;
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[0].doc().view.text.to_string(), "mine a\n");
        assert_eq!(tabs[0].doc().outside, Some(Outside::Gone));
        // A file that nobody else touched takes its tab along.
        driven.choose_in_tree("sub");
        driven.key(Key::Delete);
        assert_eq!(driven.workspace.tab_count(), 1);
        assert!(!place.join("sub").exists());
    }
}
