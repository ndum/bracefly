//! Tests of the name field of the tree: the keys of macOS in it, and names that
//! another program or another tab took while they were typed.

use crate::testing::Place;
use crate::ui::{Command, Event, Key, Language};
use crate::workspace::Keys;
use crate::workspace::driven::{Driven, folder};

/// A window with a folder of three files and an empty folder, with the keys
/// of macOS.
fn on_a_mac(test: &str) -> (Place, Driven) {
    let files = [("a.txt", "a"), ("b.txt", "b"), ("sub/c.txt", "c")];
    let place = folder(&format!("naming-{test}"), &files);
    let mut driven = Driven::new(&place);
    driven.platform.mac_keys = true;
    (place, driven)
}

/// The names in the folder of `place`, sorted.
fn names(place: &Place) -> Vec<String> {
    let entries = std::fs::read_dir(place.join("")).expect("a folder");
    let mut names: Vec<String> = entries
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .into_string()
                .expect("a name")
        })
        .collect();
    names.sort();
    names
}

/// What the open field holds; `None` without one.
fn typed(driven: &Driven) -> Option<String> {
    driven.workspace.field.as_ref().map(super::Field::text)
}

#[test]
fn command_backspace_deletes_in_the_field_and_no_entry() {
    let (place, mut driven) = on_a_mac("backspace");
    let before = names(&place);
    driven.choose_in_tree("a.txt");
    driven.run(Command::Rename);
    // The name without its extension is selected and goes first.
    assert!(driven.run(Command::DeleteLine));
    assert_eq!(typed(&driven).as_deref(), Some(".txt"));
    driven.key(Key::End);
    assert!(driven.run(Command::DeleteLine));
    assert_eq!(typed(&driven).as_deref(), Some(""));
    assert!(!driven.run(Command::DeleteLine));
    // It is a change of the field like any other.
    driven.run(Command::Undo);
    assert_eq!(typed(&driven).as_deref(), Some(".txt"));
    assert_eq!(driven.platform.trashed.len(), 0);
    assert_eq!(names(&place), before);
    // A new entry whose name is empty or taken leaves its folder alone.
    for name in ["", "c.txt"] {
        driven.key(Key::Escape);
        driven.choose_in_tree("sub");
        driven.run(Command::NewFile);
        driven.typed(name);
        driven.run(Command::DeleteLine);
        assert_eq!(typed(&driven).as_deref(), Some(""));
        assert!(place.join("sub/c.txt").exists());
        assert_eq!(driven.platform.trashed.len(), 0);
    }
    // Without a field it deletes the chosen entry.
    driven.key(Key::Escape);
    driven.choose_in_tree("a.txt");
    driven.run(Command::DeleteLine);
    assert_eq!(names(&place), ["b.txt", "sub"]);
}

#[test]
fn keys_that_scroll_and_commands_of_the_text_leave_a_name_alone() {
    let (place, mut driven) = on_a_mac("scroll");
    let before = names(&place);
    driven.choose_in_tree("a.txt");
    driven.run(Command::Rename);
    driven.typed("new");
    for command in [
        Command::ScrollToStart,
        Command::ScrollToEnd,
        Command::ScrollPageUp,
        Command::ScrollPageDown,
        Command::DuplicateLine,
        Command::ShrinkSelection,
        Command::AddNextOccurrence,
    ] {
        assert!(!driven.run(command), "{command:?}");
        assert_eq!(typed(&driven).as_deref(), Some("new.txt"), "{command:?}");
    }
    // On Windows Ctrl+Y is one of them.
    driven.platform.mac_keys = false;
    driven.run(Command::DeleteLine);
    assert_eq!(typed(&driven).as_deref(), Some("new.txt"));
    assert_eq!(names(&place), before);
    driven.key(Key::Enter);
    assert_eq!(names(&place), ["b.txt", "new.txt", "sub"]);
}

#[test]
fn the_page_keys_of_macos_choose_in_the_tree_as_those_of_windows() {
    let names: Vec<String> = (10..99).map(|number| format!("{number}.txt")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "")).collect();
    let place = folder("naming-tree", &files);
    let mut driven = Driven::new(&place);
    driven.choose_in_tree("10.txt");
    for (command, key) in [
        (Command::ScrollPageDown, Key::PageDown),
        (Command::ScrollToEnd, Key::End),
        (Command::ScrollPageUp, Key::PageUp),
        (Command::ScrollToStart, Key::Home),
    ] {
        let chosen = |driven: &Driven| driven.workspace.tree.as_ref().expect("a tree").chosen;
        let before = chosen(&driven);
        assert!(driven.run(command));
        let after = chosen(&driven);
        assert_ne!(after, before, "{command:?}");
        // The key of Windows goes to the same row.
        driven
            .workspace
            .tree
            .as_mut()
            .expect("a tree")
            .choose(before, 20);
        assert!(driven.key(key));
        assert_eq!(chosen(&driven), after, "{command:?}");
    }
    assert_eq!(driven.workspace.keys, Keys::Tree);
}

#[test]
fn a_name_that_was_taken_while_it_was_typed_is_not_written_over() {
    for command in [Command::Rename, Command::NewFile, Command::NewFolder] {
        let (place, mut driven) = on_a_mac("taken");
        driven.choose_in_tree("a.txt");
        driven.run(command);
        driven.run(Command::SelectAll);
        driven.typed("late.txt");
        place.write("late.txt", "theirs");
        // Enter looks again and marks the name.
        assert!(driven.key(Key::Enter), "{command:?}");
        assert!(
            driven
                .workspace
                .field
                .as_ref()
                .is_some_and(|field| field.invalid)
        );
        assert!(!driven.key(Key::Enter), "{command:?}");
        // A click elsewhere drops it.
        driven.click(600.0, 300.0);
        assert_eq!(typed(&driven), None);
        let content = std::fs::read_to_string(place.join("late.txt"));
        assert_eq!(content.expect("there"), "theirs");
        assert_eq!(names(&place), ["a.txt", "b.txt", "late.txt", "sub"]);
        assert_eq!(driven.errors(), [""; 0]);
    }
    // Without the look of Enter, too.
    let (place, mut driven) = on_a_mac("taken-click");
    driven.choose_in_tree("a.txt");
    driven.run(Command::Rename);
    driven.typed("late");
    place.write("late.txt", "theirs");
    driven.click(600.0, 300.0);
    assert_eq!(names(&place), ["a.txt", "b.txt", "late.txt", "sub"]);
    let content = std::fs::read_to_string(place.join("late.txt"));
    assert_eq!(content.expect("there"), "theirs");
}

#[test]
fn another_case_of_the_own_name_is_free_unless_the_folder_has_both() {
    let (place, mut driven) = on_a_mac("case");
    // The tab that has the name is that of the file itself.
    driven.open(&place, "a.txt");
    driven.rename("a.txt", "A");
    assert_eq!(names(&place), ["A.txt", "b.txt", "sub"]);
    assert_eq!(driven.selected().0, "A.txt");
    if !place.folder_with_case("both") {
        return;
    }
    place.write("both/r.txt", "r.txt");
    place.write("both/R.txt", "R.txt");
    driven.send(&Event::FilesChanged);
    driven.choose_in_tree("both");
    driven.key(Key::Right);
    driven.choose_in_tree("r.txt");
    driven.run(Command::Rename);
    driven.typed("R");
    assert!(
        driven
            .workspace
            .field
            .as_ref()
            .is_some_and(|field| field.invalid)
    );
    driven.key(Key::Enter);
    driven.key(Key::Escape);
    let content = |name| std::fs::read_to_string(place.join("both").join(name));
    assert_eq!(content("r.txt").expect("there"), "r.txt");
    assert_eq!(content("R.txt").expect("there"), "R.txt");
}

/// Windows leaves out the points and the blanks at the end of a name, so whoever opens,
/// renames or deletes such an entry would get the one beside it. They come from other
/// systems.
#[test]
#[cfg(windows)]
fn an_entry_whose_name_means_another_one_is_left_alone() {
    let place = folder("naming-point", &[("a.txt", "mine")]);
    std::fs::write(place.exact("a.txt."), "other").expect("a file");
    let mut driven = Driven::new(&place);
    assert_eq!(names(&place), ["a.txt", "a.txt."]);
    let expected = "is invalid or too long";
    driven.choose_in_tree("a.txt.");
    driven.key(Key::Enter);
    assert_eq!(driven.workspace.tab_count(), 0);
    let errors = driven.errors();
    assert!(
        errors.len() == 1 && errors[0].contains(expected),
        "{errors:?}"
    );
    driven.choose_in_tree("a.txt.");
    driven.run(Command::Rename);
    driven.run(Command::SelectAll);
    driven.typed("b.txt");
    driven.key(Key::Enter);
    let errors = driven.errors();
    assert!(
        errors.len() == 1 && errors[0].contains(expected),
        "{errors:?}"
    );
    driven.key(Key::Escape);
    driven.choose_in_tree("a.txt.");
    driven.key(Key::Delete);
    let errors = driven.errors();
    assert!(
        errors.len() == 1 && errors[0].contains(expected),
        "{errors:?}"
    );
    assert_eq!(names(&place), ["a.txt", "a.txt."]);
    assert!(driven.platform.trashed.is_empty());
    let content = std::fs::read_to_string(place.join("a.txt"));
    assert_eq!(content.expect("there"), "mine");
    // A folder with such a name does not show what is in the one beside it.
    place.write("sub/b.txt", "");
    std::fs::create_dir(place.exact("sub.")).expect("a folder");
    driven.send(&Event::FilesChanged);
    driven.choose_in_tree("sub.");
    driven.key(Key::Enter);
    let tree = driven.workspace.tree.as_ref().expect("a tree");
    let rows: Vec<&str> = tree.rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(rows[1..], ["sub", "sub.", "a.txt", "a.txt."]);
}

#[test]
fn a_name_that_another_tab_has_without_a_file_is_refused() {
    let (place, mut driven) = on_a_mac("tab");
    driven.workspace.language = Language::German;
    driven.open(&place, "b.txt");
    std::fs::remove_file(place.join("b.txt")).expect("removed");
    driven.send(&Event::FilesChanged);
    driven.choose_in_tree("a.txt");
    driven.run(Command::Rename);
    driven.search("b");
    let told = driven.errors();
    assert_eq!(told.len(), 1);
    assert!(told[0].contains("in einem anderen Tab"), "{told:?}");
    assert_eq!(names(&place), ["a.txt", "sub"]);
    assert_eq!(driven.whole_text(), "b");
}
