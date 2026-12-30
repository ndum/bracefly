//! Tests of several windows and of the command line tool that waits: when the
//! wait ends, which window comes to the front, and what a window does when
//! another one renames its folder.

use std::path::PathBuf;
use std::rc::Rc;

use super::Workspace;
use super::driven::{Driven, folder, saved, started};
use crate::testing::Place;
use crate::ui::{App, Command, Event, Key, Language, Placement};
use crate::watch::{Scope, Watch};

/// The request of the command line tool `wait` for the entries `names`.
fn request(place: &Place, names: &[&str], wait: u64) -> Event {
    Event::OpenPaths {
        paths: names.iter().map(|name| place.join(name)).collect(),
        wait: Some(wait),
        routed: false,
    }
}

/// Another window of the editor of `driven`, with the folder `name`.
fn with_folder(driven: &Driven, place: &Place, name: &str) -> Driven {
    let editor = Rc::clone(&driven.workspace.editor);
    let mut other = Driven::of(Workspace::with_editor(editor));
    other.workspace.open_folder(&place.join(name));
    other.workspace.update_record(&other.platform);
    other
}

/// The names in the tree of `driven`.
fn rows(driven: &Driven) -> Vec<&str> {
    let tree = driven.workspace.tree.as_ref().expect("a tree");
    tree.rows.iter().map(|row| row.name.as_str()).collect()
}

/// Renames the entry `name` of the tree to `new`, a name without a dot.
fn rename(driven: &mut Driven, name: &str, new: &str) {
    driven.choose_in_tree(name);
    driven.run(Command::Rename);
    driven.run(Command::SelectAll);
    driven.search(new);
    assert_eq!(driven.errors(), [""; 0]);
}

#[test]
fn a_line_copied_in_one_window_goes_above_the_line_in_another() {
    let files = [("a.txt", "one\ntwo\n"), ("b.txt", "three\nfour\n")];
    let place = folder("windows-clip", &files);
    let mut one = Driven::new(&place);
    one.open(&place, "a.txt");
    let mut two = one.beside(&place, "b.txt");
    two.key(Key::End);
    // Without a selection the whole line is copied.
    one.run(Command::Copy);
    two.platform.clipboard = one.platform.clipboard.clone();
    two.run(Command::Paste);
    assert_eq!(two.whole_text(), "one\nthree\nfour\n");
    // So does a text that has no file yet.
    let editor = Rc::clone(&one.workspace.editor);
    let mut new = Driven::of(Workspace::with_editor(editor));
    new.run(Command::NewFile);
    new.typed("five");
    new.platform.clipboard = one.platform.clipboard.clone();
    new.run(Command::Paste);
    assert_eq!(new.whole_text(), "one\nfive");
    // The same text from another program is a text like any other.
    one.select("one\n");
    one.run(Command::Copy);
    two.run(Command::Undo);
    two.run(Command::Paste);
    assert_eq!(two.whole_text(), "threeone\n\nfour\n");
}

#[test]
fn a_command_ends_a_step_of_undo_and_automatic_saving_does_not() {
    let place = folder("windows-steps", &[("a.txt", "")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    // Copy without a selection and Wrap Long Lines change no text and leave the
    // cursor where it is.
    for command in [
        Command::Save,
        Command::Copy,
        Command::ToggleWrapping,
        Command::ToggleFileTree,
    ] {
        driven.typed("one");
        driven.run(command);
        driven.workspace.keys = super::Keys::Text;
        driven.typed("two");
        assert_eq!(driven.whole_text(), "onetwo", "{command:?}");
        driven.run(Command::Undo);
        assert_eq!(driven.whole_text(), "one", "{command:?}");
        driven.run(Command::Undo);
        assert_eq!(driven.whole_text(), "", "{command:?}");
    }
    driven.typed("one");
    driven.a_second_passes();
    driven.typed("two");
    driven.run(Command::Undo);
    assert_eq!(driven.whole_text(), "");
}

#[test]
fn a_wait_ends_with_the_window_of_its_file() {
    let place = folder("wait-window", &[("a.txt", "a"), ("b.txt", "b")]);
    let mut one = Driven::new(&place);
    one.workspace.update_record(&one.platform);
    one.send(&request(&place, &["a.txt"], 5));
    // A second window shows the file, too: the first one alone ends nothing.
    let mut two = one.beside(&place, "a.txt");
    one.workspace.closed(&mut one.platform);
    assert_eq!(one.platform.released, [0; 0]);
    two.send(&Event::Tick);
    assert_eq!(two.platform.released, [0; 0]);
    two.workspace.closed(&mut two.platform);
    assert_eq!(two.platform.released, [5]);
}

#[test]
fn a_wait_goes_on_when_the_file_gets_another_name() {
    let place = folder("wait-name", &[("sub/a.txt", "a"), ("b.txt", "b")]);
    let mut driven = Driven::new(&place);
    driven.workspace.update_record(&driven.platform);
    driven.send(&request(&place, &["sub/a.txt"], 6));
    rename(&mut driven, "sub", "other");
    driven.platform.save_as = Some(place.join("c.txt"));
    driven.run(Command::SaveAs);
    assert_eq!(driven.platform.released, [0; 0]);
    driven.run(Command::CloseTab);
    assert_eq!(driven.platform.released, [6]);
}

#[test]
fn a_folder_from_outside_brings_its_window_to_the_front() {
    let place = folder("front", &[("one/a.txt", "a"), ("two/b.txt", "b")]);
    // A window without a folder takes it, and the next time it has it.
    let mut driven = Driven::of(Workspace::new());
    driven.workspace.update_record(&driven.platform);
    let own = driven.workspace.id;
    for count in 1..=2 {
        driven.send(&request(&place, &["one"], 7));
        assert_eq!(driven.platform.raised, vec![own; count]);
        assert_eq!(rows(&driven), ["one", "a.txt"]);
    }
    // Another folder opens in a new window, which comes by itself.
    driven.send(&request(&place, &["two"], 7));
    assert_eq!(driven.platform.windows.len(), 1);
    assert_eq!(driven.platform.raised.len(), 2);
}

#[test]
fn a_second_start_without_a_path_brings_the_window_to_the_front() {
    let place = folder("second-start", &[("a.txt", "a")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.workspace.update_record(&driven.platform);
    driven.send(&request(&place, &[], 8));
    assert_eq!(driven.platform.raised, [driven.workspace.id]);
    assert_eq!(driven.workspace.tabs.len(), 1);
    // A tool that waits for no file goes on at once.
    assert_eq!(driven.platform.released, [8]);
}

#[test]
fn a_window_follows_its_folder_that_another_window_renames() {
    let files = [
        ("app/sub/deep/a.txt", "word\n"),
        ("app/sub/b.txt", "word\n"),
        ("app/c.txt", "word\n"),
    ];
    for (folder_name, renamed, moved) in [
        ("app/sub", "sub", "app/new"),
        ("app/sub/deep", "sub", "app/new/deep"),
    ] {
        let place = folder("folder-moves", &files);
        let mut one = Driven::of(Workspace::new());
        one.workspace.open_folder(&place.join("app"));
        one.workspace.update_record(&one.platform);
        let mut two = with_folder(&one, &place, folder_name);
        two.run(Command::FindInFolder);
        two.search("word");
        let found = two.rows();
        assert!(found.contains(&"1: word".to_owned()));
        let file = if folder_name == "app/sub" {
            "b.txt"
        } else {
            "a.txt"
        };
        two.choose_in_tree(file);
        rename(&mut one, renamed, "new");
        let told = (two.workspace.id, Event::FilesChanged);
        assert!(one.platform.posted.contains(&told));
        let root: PathBuf = place.join(moved).components().collect();
        let queries = |window: &Driven| {
            let editor = window.workspace.editor.borrow();
            let searches = super::searches::of_folder(&editor.searches, Some(&root));
            searches.expect("searches").queries.clone()
        };
        assert_eq!(queries(&one), ["word"]);
        // What was found lies at the old path, so it is looked for again.
        two.platform.held = Some(Vec::new());
        assert!(two.send(&Event::FilesChanged));
        assert_eq!(two.rows(), [""; 0]);
        for task in two.platform.held.take().expect("the search") {
            two.platform.background.extend(task());
        }
        two.send(&Event::Tick);
        let tree = two.workspace.tree.as_ref().expect("a tree");
        assert_eq!(tree.root, root);
        // The chosen entry stays chosen, and everything works at its new
        // place.
        assert_eq!(tree.rows[tree.chosen].path, root.join(file));
        let name = root.file_name().expect("a name");
        assert_eq!(rows(&two)[0], name.to_str().expect("text"));
        let watch = Watch {
            folder: root.clone(),
            scope: Scope::Tree,
        };
        assert_eq!(two.platform.watches, [watch]);
        assert_eq!(two.rows(), found);
        two.run(Command::NextResult);
        assert_eq!(two.whole_text(), "word\n");
        two.run(Command::CloseTab);
        two.choose_in_tree(file);
        two.key(Key::Enter);
        assert_eq!(two.whole_text(), "word\n");
        assert_eq!(two.errors(), [""; 0]);
        let editor = two.workspace.editor.borrow();
        assert_eq!(editor.window_with_folder(&root), Some(two.workspace.id));
    }
}

#[test]
fn the_session_and_the_settings_are_written_when_the_system_ends_the_program() {
    let files = [("a/one.txt", "1"), ("b/two.txt", "2")];
    let place = folder("windows-sign-out", &files);
    let session = place.join("session.toml");
    let folders = [place.join("a"), place.join("b")];
    let mut windows = started(&place, Some(session.clone()), &folders, Language::English);
    assert_eq!(windows.len(), 2);
    for (window, (file, _)) in windows.iter_mut().zip(files) {
        window.open(&place, file);
        // The settings are on their way to the file.
        window.platform.held = Some(Vec::new());
        window.run(Command::LargerFont);
        // The query was typed and not used yet.
        window.run(Command::Find);
        window.typed(&file.replace('/', " "));
        assert!(window.workspace.close_requested(&mut window.platform));
        // No event tells the core where the window stands since.
        window.platform.placement = Some(Placement {
            x: 77,
            y: 0,
            width: 800,
            height: 600,
            maximized: false,
        });
    }
    // Nothing closes the windows any more after this.
    for window in &mut windows {
        window.workspace.session_ends(&mut window.platform);
    }
    let text = std::fs::read_to_string(&session).expect("a session");
    let count = |part: &str| text.matches(part).count();
    let places = count("placement = [77, 0, 800, 600]");
    assert_eq!((count("[[window]]"), places), (2, 2), "{text}");
    for part in ["one.txt", "two.txt", "a one.txt", "b two.txt"] {
        assert!(text.contains(part), "{part} in {text}");
    }
    assert!(saved(&place).contains("size = "));
    // An installer closes them one after the other, and each stays in the session.
    for window in &mut windows {
        window.workspace.closed(&mut window.platform);
        let text = std::fs::read_to_string(&session).expect("a session");
        assert_eq!(text.matches("[[window]]").count(), 2, "{text}");
    }
}
