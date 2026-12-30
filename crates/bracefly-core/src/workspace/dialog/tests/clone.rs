//! Tests of the dialog for a clone.

use super::super::super::driven::{Driven, window};
use super::super::super::repository::accounts::Server;
use super::super::super::repository::accounts::played::{on_server, settle, signed_in, with_store};
use super::super::super::session::read_session;
use super::super::Target;
use super::{at_keys, let_go, listed, press, said, says};
use crate::frame::Viewport;
use crate::ui::{Command, Event, Key, MouseAction, Wheel, WheelUnit};

/// The path that stands in the field for the folder.
fn folder(driven: &mut Driven) -> String {
    let own = said(driven);
    let own = own.iter().find_map(|line| {
        let line = line.trim_start_matches('>');
        line.strip_prefix("Folder: ").map(str::to_owned)
    });
    own.expect("no field for a folder").replace('\\', "/")
}

/// Two projects at `github.com`, one of them of the user.
const PROJECTS: &str = r#"[
    {"full_name":"mara/tides","private":true,"pushed_at":"2020-02-03T10:00:00Z"},
    {"full_name":"sea/harbor","private":false}]"#;

#[test]
fn a_clone_lists_the_repositories_of_the_user() {
    let Some((trial, mut driven, played)) = signed_in("clone") else {
        return;
    };
    let server = on_server(&trial, "mara/tides");
    trial.act(&["push", &server, "main"]);
    played.says("api.github.com/user/repos", 200, PROJECTS);
    // They show as soon as the server says them, with their days by the clock of
    // the user, although the view of the changes has not been open yet.
    driven.platform.held = Some(Vec::new());
    driven.run(Command::Clone);
    assert_eq!(driven.workspace.changes.ahead(), 3600);
    assert_eq!(
        listed(&mut driven),
        ["= github.com mara", "(Loading\u{2026})"]
    );
    let beside = folder(&mut driven);
    assert!(beside.ends_with('/'), "{beside}");
    let_go(&mut driven);
    assert_eq!(
        listed(&mut driven),
        [
            "= github.com mara",
            "*mara/tides, private, February 3, 2020, github.com",
            "sea/harbor, public, github.com",
        ]
    );
    // The folder of the clone shows before anything begins: beside that of the window.
    assert_eq!(folder(&mut driven), format!("{beside}tides"));
    driven.key(Key::Down);
    assert_eq!(folder(&mut driven), format!("{beside}harbor"));
    assert_eq!(played.asked().len(), 1);
    // What is typed chooses among them, and a name with its owner leads to GitHub.
    driven.typed("mara/ti");
    assert_eq!(
        listed(&mut driven)[1..],
        [
            "*mara/tides, private, February 3, 2020, github.com",
            "https://github.com/mara/ti.git",
        ]
    );
    // Another folder has the clone under the same name.
    let into = trial.place.join("into");
    std::fs::create_dir_all(&into).expect("a folder");
    driven.platform.open = Some(into.clone());
    press(&mut driven, Target::Change);
    driven.key(Key::Enter);
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    assert!(driven.workspace.dialog.is_none());
    assert!(into.join("tides").join("a.txt").is_file());
    // The next one lies beside it, also after a start.
    driven.run(Command::Clone);
    let beside = into.to_string_lossy().replace('\\', "/");
    assert_eq!(folder(&mut driven), format!("{beside}/tides"));
    let session = driven.workspace.editor.borrow().session_text();
    let session = read_session(&session).expect("a session");
    assert_eq!(session.clones, Some(into));
}

#[test]
fn a_clone_without_an_account_takes_an_address() {
    let Some((trial, mut driven, played)) = with_store("clone-first") else {
        return;
    };
    played.says("api.github.com/user/repos", 200, PROJECTS);
    driven.run(Command::Clone);
    let mut beside = trial.root();
    beside.pop();
    let beside = format!("Folder: {}", beside.join("").to_string_lossy());
    assert_eq!(
        said(&mut driven),
        [
            "Clone Repository",
            "After you sign in to GitHub or GitLab, your own repositories are listed here.",
            ">Address: ",
            &beside,
            "[Change]",
            "[Sign In to GitHub or GitLab]",
            "[Cancel]",
            "[Clone]",
        ]
    );
    // Without one it says what is missing, beside the field.
    driven.key(Key::Enter);
    assert!(says(
        &mut driven,
        "Choose a repository, or enter an address such as https://"
    ));
    driven.typed("https://github.com/sea/harbor.git");
    assert!(!says(&mut driven, "Choose a repository"));
    assert!(folder(&mut driven).ends_with("/harbor"));
    // The sign-in leads back to it, with what was typed.
    press(&mut driven, Target::Link);
    assert!(says(&mut driven, ">Server: github.com"));
    driven.key(Key::Enter);
    settle(&mut driven);
    assert_eq!(listed(&mut driven), ["*https://github.com/sea/harbor.git"]);
    driven.run(Command::SelectAll);
    driven.key(Key::Backspace);
    assert_eq!(listed(&mut driven).len(), 3);
}

#[test]
fn a_clone_says_what_is_wrong_with_the_folder() {
    let Some((trial, mut driven, played)) = signed_in("clone-folder") else {
        return;
    };
    played.says("api.github.com/user/repos", 200, PROJECTS);
    driven.run(Command::Clone);
    driven.send(&Event::Tick);
    let there = trial.place.join("tides");
    std::fs::create_dir_all(&there).expect("a folder");
    let typed = |driven: &mut Driven, path: &str| {
        press(driven, Target::Folder);
        driven.run(Command::SelectAll);
        driven.typed(path);
        driven.key(Key::Enter);
        let own = said(driven);
        let at = own.iter().position(|line| line.contains("Folder: "));
        own[at.expect("a folder") + 2].clone()
    };
    for (path, told) in [
        (&*there.to_string_lossy(), "A file or folder with this name"),
        ("tides", "Enter the full path of a new folder."),
        ("", "Enter the full path of a new folder."),
        ("/", "Enter the full path of a new folder."),
    ] {
        let own = typed(&mut driven, path);
        assert!(own.starts_with(told) && own.ends_with("(wrong)"), "{own}");
        assert!(at_keys(&mut driven).starts_with("Folder: "), "{path}");
    }
    assert!(!driven.workspace.is_cloning());
    // Typing takes it away.
    driven.typed("x");
    assert!(!says(&mut driven, "Enter the full path"));
}

/// The folder has the name of the repository until the user gives it another one.
#[test]
fn a_name_that_the_user_gave_the_folder_stays() {
    let Some((_trial, mut driven, played)) = signed_in("clone-name") else {
        return;
    };
    played.says("api.github.com/user/repos", 200, PROJECTS);
    driven.run(Command::Clone);
    driven.send(&Event::Tick);
    let beside = folder(&mut driven).replace("tides", "");
    press(&mut driven, Target::Folder);
    driven.key(Key::End);
    driven.typed("-2");
    press(&mut driven, Target::Row(2));
    assert_eq!(folder(&mut driven), format!("{beside}tides-2"));
    // Another folder keeps the name as well.
    driven.platform.open = Some("/other".into());
    press(&mut driven, Target::Change);
    assert_eq!(folder(&mut driven), "/other/tides-2");
    // The name of the repository goes with it again.
    press(&mut driven, Target::Folder);
    driven.run(Command::SelectAll);
    driven.typed("/other/tides");
    press(&mut driven, Target::Row(1));
    press(&mut driven, Target::Row(2));
    assert_eq!(folder(&mut driven), "/other/harbor");
}

#[test]
fn a_server_that_refuses_is_signed_in_to_again() {
    let Some((_trial, mut driven, played)) = signed_in("clone-again") else {
        return;
    };
    played.says("api.github.com/user/repos", 401, "{}");
    driven.run(Command::Clone);
    driven.send(&Event::Tick);
    assert_eq!(
        listed(&mut driven),
        ["= github.com mara", "*Sign In to github.com Again"]
    );
    press(&mut driven, Target::Row(1));
    assert!(says(&mut driven, ">Server: github.com"));
    played.says("api.github.com/user/repos", 200, PROJECTS);
    driven.key(Key::Enter);
    settle(&mut driven);
    assert_eq!(listed(&mut driven).len(), 3);
    // Whatever else is wrong stands there.
    driven.key(Key::Escape);
    played.says(
        "api.github.com/user/repos",
        500,
        r#"{"message":"No.\nReally"}"#,
    );
    driven.workspace.servers.projects_are_gone();
    driven.run(Command::Clone);
    driven.send(&Event::Tick);
    assert_eq!(listed(&mut driven)[1], "(github.com: No. Really)");
}

/// The keys go through what can be taken, over all servers.
#[test]
fn the_keys_pass_over_the_names_of_the_servers() {
    let Some((_trial, mut driven, played)) = signed_in("clone-keys") else {
        return;
    };
    let own = Server::read("GitLab git.example.org mara").expect("a server");
    driven.workspace.editor.borrow_mut().signed_in(own);
    played.says("api.github.com/user/repos", 200, PROJECTS);
    driven.run(Command::Clone);
    driven.send(&Event::Tick);
    // The second one has no sign-in in the store of Git.
    let all = [
        "= github.com mara",
        "mara/tides, private, February 3, 2020, github.com",
        "sea/harbor, public, github.com",
        "= git.example.org mara",
        "Sign In to git.example.org Again",
    ];
    let mut chosen = |key: Key| {
        driven.key(key);
        let own = listed(&mut driven);
        let at = own.iter().position(|row| row.starts_with('*'));
        let plain: Vec<&str> = own.iter().map(|row| row.trim_start_matches('*')).collect();
        assert_eq!(plain, all);
        at.expect("one is chosen")
    };
    let keys = [Key::Down, Key::Down, Key::Down, Key::Up, Key::Up, Key::Up];
    assert_eq!(keys.map(&mut chosen), [2, 4, 4, 2, 1, 1]);
    assert_eq!([Key::PageDown, Key::PageUp].map(&mut chosen), [4, 1]);
    // A press chooses, and the second one of a double click clones. The name of a server
    // is only there to be read.
    let list = driven.workspace.dialog_list(&window()).expect("a list");
    driven.click(list.rows.x + 30.0, list.rows.y + 5.0);
    assert!(listed(&mut driven)[1].starts_with('*'));
    press(&mut driven, Target::Row(2));
    assert!(folder(&mut driven).ends_with("/harbor"));
    assert_eq!(at_keys(&mut driven), "Name or address: ");
    let place = driven.workspace.dialog_place(Target::Row(2), &window());
    let place = place.expect("a row");
    driven.platform.held = Some(Vec::new());
    driven.mouse(
        MouseAction::Press { clicks: 2 },
        place.x + 30.0,
        place.y + 5.0,
    );
    assert!(driven.workspace.dialog.is_none() && driven.workspace.is_cloning());
}

/// A GitLab looks for what is typed, one time after the other, and what it finds stands
/// among the others.
#[test]
fn a_gitlab_is_asked_for_what_is_typed() {
    let Some((trial, mut driven, played)) = with_store("clone-search") else {
        return;
    };
    let host = "git.example.org";
    trial
        .place
        .write("store", format!("https://mara:own@{host}\n"));
    let own = Server::read(&format!("GitLab {host} mara")).expect("a server");
    driven.workspace.editor.borrow_mut().signed_in(own);
    let found =
        |path: &str| format!(r#"[{{"path_with_namespace":"{path}","visibility":"internal"}}]"#);
    played.says(
        &format!("{host}/api/v4/projects?search=tid&"),
        200,
        r#"[{"path_with_namespace":"mara/tidy"},{"path_with_namespace":"sea/north/tides"}]"#,
    );
    played.says(
        &format!("{host}/api/v4/projects?search=tidings&"),
        200,
        &found("press/tidings"),
    );
    played.says(
        &format!("{host}/api/v4/projects?membership"),
        200,
        &found("mara/tidy"),
    );
    played.says(&format!("{host}/api/v4/projects?search=tidxyz&"), 200, "[]");
    driven.run(Command::Clone);
    driven.send(&Event::Tick);
    assert_eq!(played.asked().len(), 1);
    // Two letters are in half of all names, and an address is none of its projects.
    for typed in ["ti", "https://a.ch/tid.git"] {
        driven.run(Command::SelectAll);
        driven.typed(typed);
        assert_eq!(played.asked(), [""; 0], "{typed}");
    }
    driven.run(Command::SelectAll);
    driven.platform.held = Some(Vec::new());
    driven.typed("tid");
    assert_eq!(listed(&mut driven).len(), 2);
    // While it looks for that, more is typed: that comes next, and nothing in between.
    for letter in ["i", "n", "g", "s"] {
        driven.typed(letter);
    }
    assert_eq!(driven.platform.held.as_ref().map(Vec::len), Some(1));
    assert_eq!(listed(&mut driven)[1], "(Loading\u{2026})");
    let first = driven.platform.held.take().expect("a task");
    driven.platform.held = Some(Vec::new());
    for task in first {
        driven.send(&task().expect("an event"));
    }
    assert_eq!(driven.platform.held.as_ref().map(Vec::len), Some(1));
    let_go(&mut driven);
    let asked = played.asked();
    assert_eq!(asked.len(), 2);
    assert!(asked[1].contains("search=tidings&"), "{asked:?}");
    assert_eq!(
        listed(&mut driven),
        [
            "= git.example.org mara",
            "*press/tidings, internal, git.example.org"
        ]
    );
    // Fewer letters bring its own ones back, and what it found besides them. In between
    // nothing holds the sign-in.
    assert!(driven.workspace.projects()[0].has_account());
    driven.key(Key::Escape);
    assert!(!driven.workspace.projects()[0].has_account());
    driven.run(Command::Clone);
    driven.send(&Event::Tick);
    assert_eq!(listed(&mut driven).len(), 2);
    driven.typed("tid");
    driven.send(&Event::Tick);
    let own = listed(&mut driven);
    assert_eq!(own.len(), 3, "{own:?}");
    assert!(own[2].starts_with("sea/north/tides"), "{own:?}");
    driven.typed("xyz");
    driven.send(&Event::Tick);
    assert_eq!(listed(&mut driven), ["(No matches)"]);
}

#[test]
fn a_long_list_scrolls_and_gives_way_in_a_low_window() {
    let Some((_trial, mut driven, played)) = signed_in("clone-long") else {
        return;
    };
    let all: Vec<String> = (10..40)
        .map(|number| format!(r#"{{"full_name":"mara/p-{number}"}}"#))
        .collect();
    let all = format!("[{}]", all.join(","));
    played.says("api.github.com/user/repos", 200, &all);
    driven.run(Command::Clone);
    driven.send(&Event::Tick);
    let shown = listed(&mut driven);
    assert_eq!(shown.len(), 9);
    for _ in 0..12 {
        driven.key(Key::Down);
    }
    let shown = listed(&mut driven);
    assert!(shown[8].starts_with("*mara/p-22"), "{shown:?}");
    // The wheel scrolls it and leaves the choice where it is, and so does the bar.
    let place = driven.workspace.dialog_place(Target::Row(12), &window());
    let place = place.expect("a row");
    let wheel = Wheel {
        down: 1.0,
        right: 0.0,
        unit: WheelUnit::Notches(3.0),
    };
    driven.send(&Event::Scroll {
        wheel,
        x: place.x,
        y: place.y,
    });
    let shown = listed(&mut driven);
    assert!(shown[5].starts_with("*mara/p-22"), "{shown:?}");
    let list = driven.workspace.dialog_list(&window()).expect("a list");
    assert!(list.extent.is_some());
    let edge = list.rows.x + list.rows.width - 4.0;
    driven.click(edge, list.rows.y + list.rows.height - 6.0);
    let shown = listed(&mut driven);
    assert!(shown[8].starts_with("mara/p-39"), "{shown:?}");
    assert!(driven.workspace.dialog.is_some());
    // In a low window it has fewer rows, and in one that is too low what has the keys
    // shows.
    let mut low = Viewport {
        height: 420,
        ..window()
    };
    let rows = |driven: &Driven, low: &Viewport| {
        let list = driven.workspace.dialog_list(low).expect("a list");
        (list.rows.height / 30.0).round()
    };
    assert!((3.0..9.0).contains(&rows(&driven, &low)));
    let bottom = |driven: &Driven, low: &Viewport, target: Target| {
        let place = driven.workspace.dialog_place(target, low).expect("a part");
        place.y + place.height
    };
    assert!(bottom(&driven, &low, Target::Main) < 420.0);
    low.height = 240;
    assert!((rows(&driven, &low) - 3.0).abs() < 0.1);
    assert!(bottom(&driven, &low, Target::Find) < 240.0);
    driven.key(Key::Tab);
    assert!(bottom(&driven, &low, Target::Folder) < 240.0);
}
