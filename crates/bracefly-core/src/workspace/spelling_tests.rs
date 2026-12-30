//! Tests of files whose names other programs of macOS wrote, with the accents apart
//! ([`crate::spelling`]).

use super::driven::{Driven, folder};
use super::{Keys, Workspace};
use crate::git::status::Kind;
use crate::testing::{Place, Trial, environment_for_git, real_starter};
use crate::ui::{Command, Event, Key, Language};

/// `größe.txt` and `Übung.md` as the Finder writes them.
const SIZE: &str = "gro\u{308}ße.txt";
const TASK: &str = "U\u{308}bung.md";

/// A window with such files in its folder.
fn window_with(test: &str) -> (Place, Driven) {
    let files = [
        (SIZE, "one\n"),
        (TASK, "# one\n"),
        ("A\u{308}rger/a.txt", "one\n"),
        ("a\u{308}.log", "one\n"),
        (".git/HEAD", "ref: refs/heads/main\n"),
        (".gitignore", "ä.log\nÄrger/\n"),
        ("a.txt", "one\n"),
    ];
    let place = folder(&format!("spelling-{test}"), &files);
    let driven = Driven::new(&place);
    (place, driven)
}

/// The names in the folder of `place` as the disk has them.
fn names(place: &Place) -> Vec<String> {
    let entries = std::fs::read_dir(place.join("")).expect("a folder");
    let mut names: Vec<String> = entries
        .map(|entry| entry.expect("an entry").file_name())
        .map(|name| name.into_string().expect("a name"))
        .collect();
    names.sort();
    names
}

#[test]
fn such_files_are_found_by_what_somebody_types() {
    let (place, mut driven) = window_with("found");
    for (typed, name) in [("größe", SIZE), ("übung", TASK)] {
        driven.run(Command::QuickOpen);
        driven.typed(typed);
        driven.key(Key::Enter);
        // The path is that of the disk, so that the tree knows the file again.
        assert_eq!(driven.workspace.active_path(), Some(place.join(name)));
        let tree = driven.workspace.tree.as_ref().expect("a tree");
        assert!(tree.rows.iter().any(|row| row.path == place.join(name)));
    }
    // One tab for the file, however its name comes.
    driven.go_to_file(&place, "größe.txt");
    assert_eq!(driven.workspace.tabs.iter().count(), 2);
    assert_eq!(driven.workspace.active_path(), Some(place.join(SIZE)));
    // A list that has it already does not show it once more.
    driven.run(Command::QuickOpen);
    let shown = driven.workspace.files("größe", &[], 9);
    assert_eq!(shown.len(), 1);
    driven.key(Key::Escape);
    // The ignored ones are neither in the lists nor searched.
    let shown: Vec<String> = { driven.workspace.files("", &[], 99).into_iter() }
        .map(|file| file.shown)
        .collect();
    assert_eq!(shown, ["a.txt", "Übung.md", ".gitignore", "größe.txt"]);
}

#[test]
fn a_name_stays_as_it_is_unless_somebody_changes_it() {
    let (place, mut driven) = window_with("renamed");
    let before = names(&place);
    driven.choose_in_tree("größe.txt");
    driven.run(Command::Rename);
    assert!(!driven.workspace.field.as_ref().expect("a field").invalid);
    driven.key(Key::Enter);
    assert_eq!((names(&place), driven.errors()), (before, Vec::new()));
    // That of another file is taken, however it is spelled.
    driven.choose_in_tree("a.txt");
    driven.run(Command::Rename);
    driven.typed("Größe");
    assert!(driven.workspace.field.as_ref().expect("a field").invalid);
    driven.key(Key::Escape);
    driven.rename("größe.txt", "Größe");
    assert!(names(&place).contains(&"Größe.txt".to_owned()));
    assert!(!names(&place).contains(&SIZE.to_owned()));
}

#[test]
fn git_and_the_tree_mean_the_same_file() {
    let Some(trial) = Trial::new("spelling-window") else {
        return;
    };
    trial.write(SIZE, "one\ntwo\n");
    trial.commit("First");
    let mut driven = Driven::of(Workspace::new());
    driven.platform.environment = environment_for_git(&trial.place);
    driven.platform.real = Some(real_starter());
    driven.workspace.open_folder(&trial.root());
    driven.workspace.keys = Keys::Text;
    driven.open_path(trial.root().join(SIZE));
    driven.send(&Event::Tick);
    let kind = |driven: &Driven| {
        let path = trial.root().join(SIZE);
        driven.workspace.versions.kind_of(&path)
    };
    assert_eq!(kind(&driven), None);
    trial.write(SIZE, "one\nother\n");
    driven.workspace.versions.has_rested();
    driven.send(&Event::FilesChanged);
    assert_eq!(kind(&driven), Some(Kind::Modified));
    let document = driven.workspace.active_text().expect("a tab").doc();
    let origin = driven.workspace.origin_of(&document);
    assert!(origin.is_ok_and(|origin| origin.is_some()));
    drop(document);
    // And the change in the list leads to the tab that is open.
    driven.open_path(trial.root().join("größe.txt"));
    let tabs: Vec<String> = { driven.workspace.tabs.iter() }
        .map(|tab| tab.name(Language::English))
        .collect();
    assert_eq!(tabs.len(), 1);
}
