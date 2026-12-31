//! Tests of files that are open through a link: a save goes into the file
//! behind it, and what other programs do there counts.

use std::path::{Path, PathBuf};

use super::document::Tab;
#[cfg(windows)]
use super::driven::started;
use super::driven::{Driven, folder};
use super::editor;
#[cfg(windows)]
use super::outside::Outside;
#[cfg(windows)]
use super::reach::Reach;
use crate::testing::Place;
#[cfg(windows)]
use crate::ui::Language;
use crate::ui::{App, Command, Event, Key};
use crate::watch::{Scope, Watch};

/// A window with the folder `app`, in which `a.txt` is a link to
/// `other/real.txt`.
fn linked(test: &str) -> (Place, Driven) {
    let files = [("app/b.txt", "two\n"), ("other/real.txt", "one\n")];
    let place = folder(&format!("links-{test}"), &files);
    place.link_file("app/a.txt", &place.join("other/real.txt"));
    let mut driven = Driven::default();
    driven.workspace.open_folder(&place.join("app"));
    driven.open(&place, "app/a.txt");
    (place, driven)
}

/// The entry `name` of `place` as the system spells it.
fn real(place: &Place, name: &str) -> PathBuf {
    std::fs::canonicalize(place.join(name)).expect("an entry")
}

fn text(place: &Place, name: &str) -> String {
    std::fs::read_to_string(place.join(name)).expect("a file")
}

fn is_link(place: &Place, name: &str) -> bool {
    std::fs::symlink_metadata(place.join(name)).is_ok_and(|entry| entry.is_symlink())
}

#[test]
fn a_save_goes_into_the_file_behind_a_link() {
    let (place, mut driven) = linked("save");
    driven.typed("x");
    driven.a_second_passes();
    driven.typed("y");
    driven.run(Command::Save);
    assert_eq!(text(&place, "other/real.txt"), "xyone\n");
    assert!(is_link(&place, "app/a.txt"));
    assert_eq!(driven.notice(), "");
}

#[test]
fn a_change_of_the_file_behind_a_link_is_noticed() {
    let (place, mut driven) = linked("watch");
    let entries = |folder: PathBuf| Watch::new(folder, Scope::Entries);
    let tree = Watch::new(place.join("app"), Scope::Tree);
    driven.send(&Event::Focus(true));
    let other = entries(real(&place, "other"));
    assert_eq!(driven.platform.watches, [tree.clone(), other.clone()]);
    place.write("other/real.txt", "changed\n");
    assert!(driven.send(&Event::FilesChanged));
    assert_eq!(driven.whole_text(), "changed\n");
    // Under another name it is still a link; saved elsewhere it is none.
    driven.run(Command::Rename);
    driven.key(Key::Home);
    driven.search("z");
    assert!(is_link(&place, "app/za.txt"));
    assert_eq!(driven.platform.watches, [tree.clone(), other]);
    driven.workspace.keys = super::Keys::Text;
    driven.platform.save_as = Some(place.join("app/c.txt"));
    driven.run(Command::SaveAs);
    assert_eq!(text(&place, "app/c.txt"), "changed\n");
    assert_eq!(driven.platform.watches, [tree]);
    // A plain file next to it needs no watch of its own.
    driven.open(&place, "app/b.txt");
    driven.send(&Event::Focus(true));
    assert_eq!(driven.platform.watches.len(), 1);
}

#[test]
fn a_file_is_known_by_where_its_link_leads_now() {
    let (place, mut driven) = linked("elsewhere");
    let path = |name: &str| place.join(name);
    place.write("other/new.txt", "one\n");
    driven.open_path(path("other/real.txt"));
    assert_eq!(driven.workspace.tabs.len(), 1);
    // Another program lets the link lead to another file.
    std::fs::remove_file(path("app/a.txt")).expect("the link goes");
    place.link_file("app/a.txt", &path("other/new.txt"));
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(2);
    let file = std::fs::File::options()
        .write(true)
        .open(path("other/new.txt"));
    let set = file.and_then(|file| file.set_modified(later));
    set.expect("another time");
    driven.typed("x");
    driven.send(&Event::FilesChanged);
    assert_eq!(
        driven.notice(),
        "The file was changed by another program. Reload Keep My Version"
    );
    driven.open_path(path("other/new.txt"));
    assert_eq!(driven.workspace.tabs.len(), 1);
    driven.open_path(path("other/real.txt"));
    assert_eq!(driven.workspace.tabs.len(), 2);
}

/// One that was a link already when it was opened leads where it should.
#[test]
fn what_the_user_keeps_goes_through_a_link_that_was_there_before() {
    let (place, mut driven) = linked("keep");
    driven.typed("x");
    place.write("other/real.txt", "theirs, and longer\n");
    driven.send(&Event::FilesChanged);
    let outside = driven.workspace.tabs[0].doc().outside;
    assert_eq!(outside, Some(super::outside::Outside::Changed));
    driven.workspace.write_back(0, &mut driven.platform);
    driven.send(&Event::Tick);
    assert_eq!(driven.platform.questions, []);
    assert_eq!(text(&place, "other/real.txt"), "xone\n");
}

/// Whoever can write into the folder can put a link to any file of the user in the place of
/// one that is open.
#[test]
fn a_text_goes_through_a_new_link_only_when_the_user_agrees() {
    let files = [("app/a.txt", "one\n"), ("home/start", "mine\n")];
    let place = folder("links-planted", &files);
    let mut driven = Driven::default();
    driven.workspace.open_folder(&place.join("app"));
    driven.open(&place, "app/a.txt");
    driven.typed("x");
    std::fs::remove_file(place.join("app/a.txt")).expect("the file goes");
    place.link_file("app/a.txt", &place.join("home/start"));
    driven.send(&Event::FilesChanged);
    driven.platform.cancels = true;
    let keep = |driven: &mut Driven| {
        driven.workspace.write_back(0, &mut driven.platform);
        driven.send(&Event::Tick);
        let questions: Vec<_> = std::mem::take(&mut driven.platform.questions);
        questions
            .into_iter()
            .map(|(question, _)| question)
            .collect::<Vec<_>>()
    };
    let questions = keep(&mut driven);
    assert_eq!(questions.len(), 1);
    let start = "Write to the file that the link leads to?\n\na.txt has been replaced";
    assert!(questions[0].starts_with(start), "{questions:?}");
    let end = crate::near::readable(&real(&place, "home/start"));
    assert!(
        questions[0].ends_with(&format!(":\n{end}")),
        "{questions:?}"
    );
    assert!(!end.contains('?'));
    assert_eq!(text(&place, "home/start"), "mine\n");
    driven.platform.cancels = false;
    assert_eq!(keep(&mut driven).len(), 1);
    assert_eq!(text(&place, "home/start"), "xone\n");
    // Once is enough, as long as it leads there.
    driven.typed("y");
    assert_eq!(keep(&mut driven), [""; 0]);
    assert_eq!(text(&place, "home/start"), "xyone\n");
    assert!(is_link(&place, "app/a.txt"));
}

#[test]
fn a_file_that_opens_asks_the_system_only_about_itself() {
    let names: Vec<String> = (0..12).map(|index| format!("{index}.txt")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|name| (&**name, "x")).collect();
    let place = folder("links-asks", &files);
    let mut driven = Driven::new(&place);
    let asked: Vec<usize> = names
        .iter()
        .map(|name| {
            let before = crate::file::ASKED.get();
            driven.open_path(place.join(name));
            crate::file::ASKED.get() - before
        })
        .collect();
    assert_eq!(driven.workspace.tabs.len(), 12);
    // Without another file there is nothing to compare the first one with.
    let others = &asked[1..];
    assert!(others.iter().all(|times| *times == 3), "{asked:?}");
}

#[test]
fn a_folder_is_watched_once_for_all_of_its_files() {
    let files = [
        ("app/sub/real.txt", "one\n"),
        ("other/a.txt", "a\n"),
        ("other/b.txt", "b\n"),
    ];
    let place = folder("links-once", &files);
    place.link_file("app/a.txt", &place.join("app/sub/real.txt"));
    let mut driven = Driven::default();
    driven.workspace.open_folder(&place.join("app"));
    let watched = |driven: &mut Driven| -> Vec<PathBuf> {
        driven.send(&Event::Tick);
        let watches = driven.platform.watches.iter();
        watches.map(|watch| watch.folder.clone()).collect()
    };
    // The watch of the window's folder sees what its links lead to in it.
    driven.open(&place, "app/a.txt");
    assert_eq!(watched(&mut driven), [place.join("app")]);
    driven.open(&place, "other/a.txt");
    driven.open(&place, "other/b.txt");
    let both = [place.join("app"), place.join("other")];
    assert_eq!(watched(&mut driven), both);
}

#[test]
fn links_move_with_their_folder() {
    let files = [
        ("app/sub/real.txt", "one\n"),
        ("other/b.txt", "two\n"),
        ("away/c.txt", "three\n"),
    ];
    let place = folder("links-folder", &files);
    // One leads to a file beside it, one to a file and one to a folder
    // elsewhere.
    place.link_file("app/sub/a.txt", Path::new("real.txt"));
    place.link_file("app/sub/b.txt", &place.join("other/b.txt"));
    place.link("app/sub/far", &place.join("away"));
    let mut driven = Driven::default();
    driven.workspace.open_folder(&place.join("app"));
    let names = ["a.txt", "b.txt", "far/c.txt"];
    for name in names {
        driven.open(&place, &format!("app/sub/{name}"));
    }
    let of_tabs = |driven: &Driven| -> Vec<(PathBuf, Option<PathBuf>)> {
        let tabs = driven.workspace.tabs.iter();
        let of_tab = |tab: &Tab| (tab.doc().view.path.clone(), tab.doc().behind.clone());
        tabs.map(of_tab)
            .map(|(path, behind)| (path.expect("a path"), behind))
            .collect()
    };
    let expected = |folder: &str| {
        let beside = real(&place, &format!("app/{folder}/real.txt"));
        let elsewhere = real(&place, "other/b.txt");
        let behind = [Some(beside), Some(elsewhere), None];
        let paths = names.map(|name| place.join("app").join(folder).join(name));
        Vec::from_iter(paths.into_iter().zip(behind))
    };
    assert_eq!(of_tabs(&driven), expected("sub"));
    driven.choose_in_tree("sub");
    driven.run(Command::Rename);
    driven.key(Key::Home);
    driven.search("z");
    assert_eq!(of_tabs(&driven), expected("zsub"));
    // With the folder they go to the trash, and only they.
    driven.choose_in_tree("zsub");
    driven.run(Command::MoveToTrash);
    assert_eq!(driven.workspace.tab_count(), 0);
    assert_eq!(text(&place, "other/b.txt"), "two\n");
    assert_eq!(text(&place, "away/c.txt"), "three\n");
}

#[test]
fn a_file_opened_through_a_link_follows_its_folder() {
    let place = folder("links-spelling", &[("app/sub/a.txt", "one\n")]);
    place.link("app/link", &place.join("app").join("sub"));
    let mut driven = Driven::default();
    driven.workspace.open_folder(&place.join("app"));
    driven.open(&place, "app/link/a.txt");
    driven.typed("x");
    // The link leads nowhere after that, so the file has only its own path.
    driven.choose_in_tree("sub");
    driven.run(Command::Rename);
    driven.key(Key::Home);
    driven.search("z");
    let path = driven.workspace.tabs[0].doc().view.path.clone();
    assert_eq!(path, Some(place.join("app/zsub").join("a.txt")));
    driven.a_second_passes();
    assert_eq!(text(&place, "app/zsub/a.txt"), "xone\n");
    assert_eq!(driven.errors(), [""; 0]);
}

#[test]
fn a_file_opened_through_a_link_has_its_row_in_the_tree() {
    let place = folder("links-row", &[("app/sub/a.txt", "one\n")]);
    place.link("away", &place.join("app").join("sub"));
    let mut driven = Driven::default();
    driven.workspace.open_folder(&place.join("app"));
    driven.open(&place, "away/a.txt");
    // From the text, Rename means the entry that the link leads to.
    driven.run(Command::Rename);
    driven.key(Key::Home);
    driven.search("z");
    assert_eq!(text(&place, "app/sub/za.txt"), "one\n");
    let path = driven.workspace.tabs[0].doc().view.path.clone();
    assert_eq!(path, Some(place.join("app").join("sub").join("za.txt")));
    assert_eq!(driven.errors(), [""; 0]);
}

#[test]
fn a_folder_behind_a_link_opens_in_the_tree_and_is_watched() {
    let files = [
        ("app/a.txt", "a"),
        ("away/deep/c.txt", "c"),
        ("away/b.txt", "b"),
    ];
    let place = folder("links-tree", &files);
    place.link("app/far", &place.join("away"));
    let mut driven = Driven::default();
    driven.workspace.open_folder(&place.join("app"));
    let rows = |driven: &Driven| -> Vec<(String, bool)> {
        let tree = driven.workspace.tree.as_ref().expect("a tree");
        let rows = tree.rows[1..].iter();
        rows.map(|row| (row.name.clone(), row.folder)).collect()
    };
    let named = |rows: &[(&str, bool)]| -> Vec<(String, bool)> {
        let rows = rows.iter();
        rows.map(|(name, folder)| ((*name).to_owned(), *folder))
            .collect()
    };
    // It stands among the folders.
    assert_eq!(rows(&driven), named(&[("far", true), ("a.txt", false)]));
    let tree = driven.workspace.tree.as_ref().expect("a tree");
    let followed = tree.followed.clone();
    let watch = |name: &str, scope: Scope| {
        let folder = place.join(name).components().collect();
        Watch::new(folder, scope).by(&followed)
    };
    driven.send(&Event::Tick);
    let tree = watch("app", Scope::Tree);
    assert_eq!(driven.platform.watches, std::slice::from_ref(&tree));
    for name in ["far", "deep"] {
        driven.choose_in_tree(name);
        driven.key(Key::Right);
    }
    let shown = [
        ("far", true),
        ("deep", true),
        ("c.txt", false),
        ("b.txt", false),
        ("a.txt", false),
    ];
    assert_eq!(rows(&driven), named(&shown));
    // The watch of the window's folder does not see what happens there.
    let far = watch("app/far", Scope::Entries);
    let deep = watch("app/far/deep", Scope::Entries);
    assert_eq!(driven.platform.watches, [tree.clone(), far.clone(), deep]);
    place.write("away/new.txt", "n");
    driven.send(&Event::FilesChanged);
    assert!(rows(&driven).contains(&("new.txt".to_owned(), false)));
    // A file from there opens and is watched once.
    driven.choose_in_tree("b.txt");
    driven.key(Key::Enter);
    assert_eq!(driven.whole_text(), "b");
    driven.choose_in_tree("far");
    driven.key(Key::Left);
    assert_eq!(driven.platform.watches, [tree, far]);
    place.write("away/b.txt", "changed");
    driven.send(&Event::FilesChanged);
    assert_eq!(driven.whole_text(), "changed");
}

#[test]
fn a_folder_that_is_a_link_itself_is_watched_once() {
    let place = folder("links-root", &[("away/sub/a.txt", "a")]);
    place.link("app", &place.join("away"));
    let mut driven = Driven::default();
    driven.workspace.open_folder(&place.join("app"));
    driven.open(&place, "app/sub/a.txt");
    // The same file by its own path is seen by that watch as well.
    drop(driven.workspace.tabs.take_all());
    driven.open(&place, "away/sub/a.txt");
    driven.send(&Event::Tick);
    let watch = Watch::new(place.join("app"), Scope::Tree);
    assert_eq!(driven.platform.watches, [watch]);
}

#[test]
fn a_link_that_goes_leaves_what_it_leads_to() {
    let place = folder("links-gone", &[("app/sub/a.txt", "one\n")]);
    place.link("app/link", &place.join("app").join("sub"));
    let mut driven = Driven::default();
    driven.workspace.open_folder(&place.join("app"));
    driven.open(&place, "app/sub/a.txt");
    let path = |driven: &Driven| driven.workspace.tabs[0].doc().view.path.clone();
    let own = path(&driven);
    driven.choose_in_tree("link");
    driven.run(Command::Rename);
    driven.key(Key::Home);
    driven.search("z");
    assert!(is_link(&place, "app/zlink"));
    assert_eq!(path(&driven), own);
    driven.choose_in_tree("zlink");
    driven.run(Command::MoveToTrash);
    assert_eq!(driven.platform.trashed, [place.join("app").join("zlink")]);
    assert_eq!((driven.workspace.tab_count(), path(&driven)), (1, own));
}

#[test]
fn the_session_is_kept_in_the_file_behind_a_link() {
    let files = [("app/a.txt", "one\n"), ("other/kept.toml", "")];
    let place = folder("links-session", &files);
    place.link_file("session.toml", &place.join("other/kept.toml"));
    let session = Some(place.join("session.toml"));
    let mut windows = editor::start(session, None, &[place.join("app")], |_| None).windows;
    let (window, _) = windows.pop().expect("a window");
    let mut driven = Driven::of(window);
    driven.workspace.started(&mut driven.platform);
    driven.workspace.closed(&mut driven.platform);
    assert!(is_link(&place, "session.toml"));
    let kept = text(&place, "other/kept.toml");
    assert!(kept.contains("[[window]]"), "{kept}");
}

/// Windows signs in at another computer as soon as somebody asks for one of its files, so
/// nothing is asked for only because a link lies in a folder.
#[test]
#[cfg(windows)]
fn a_link_to_another_computer_is_followed_only_when_the_user_agrees() {
    const FAR: &str = "\\\\localhost\\bracefly-none";
    let files = [
        ("app/b.txt", "two\n"),
        ("app/README.md", "[a](far.txt)\n\n[b](far/x.txt)\n"),
    ];
    let place = folder("links-far", &files);
    place.link_file("app/far.txt", Path::new(&format!("{FAR}\\a.txt")));
    std::os::windows::fs::symlink_dir(FAR, place.join("app/far")).expect("a link");
    let mut driven = Driven::default();
    driven.workspace.open_folder(&place.join("app"));
    let rows = |driven: &Driven| {
        let tree = driven.workspace.tree.as_ref().expect("a tree");
        let rows = tree.rows.iter().skip(1);
        let rows = rows.map(|row| (row.name.clone(), row.folder));
        rows.collect::<Vec<_>>()
    };
    // The tree shows them as what they say that they are.
    let expected = [
        ("far", true),
        ("b.txt", false),
        ("far.txt", false),
        ("README.md", false),
    ];
    let expected = expected.map(|(name, folder)| (name.to_owned(), folder));
    assert_eq!(rows(&driven), expected);
    driven.platform.cancels = true;
    let ask = |driven: &mut Driven, name: &str, key: Key| {
        driven.choose_in_tree(name);
        driven.key(key);
        let questions: Vec<_> = std::mem::take(&mut driven.platform.questions);
        let [(question, action)] = &questions[..] else {
            panic!("{name}: {questions:?}");
        };
        assert_eq!(action, "Follow");
        question.clone()
    };
    let question = ask(&mut driven, "far.txt", Key::Enter);
    let expected = format!(
        "Follow the link far.txt to another computer?\n\
         \n\
         It leads to {FAR}\\a.txt. Windows signs in there with the current user account."
    );
    assert_eq!(question, expected);
    assert_eq!(
        (driven.workspace.tab_count(), driven.errors().len()),
        (0, 0)
    );
    for key in [Key::Enter, Key::Right] {
        assert!(ask(&mut driven, "far", key).contains("Follow the link far to"));
        assert_eq!(rows(&driven).len(), 4);
    }
    assert_eq!(driven.platform.cares, 3);
    // Nothing else goes there unasked either: no new entry and no terminal.
    for command in [
        Command::NewFile,
        Command::NewFolder,
        Command::OpenInTerminal,
    ] {
        driven.choose_in_tree("far");
        driven.run(command);
        let questions = std::mem::take(&mut driven.platform.questions);
        assert!(
            questions.len() == 1 && questions[0].0.contains("Follow the link far to"),
            "{command:?}: {questions:?}"
        );
        assert!(driven.workspace.field.is_none(), "{command:?}");
    }
    assert_eq!(driven.platform.programs.len(), 0);
    // The walks of quick open and of the search leave them out.
    let (mut found, _) = crate::walk::files(&place.join("app"), true, 99);
    found.sort();
    assert_eq!(found, ["README.md", "b.txt"]);
    // Neither does a link in a text lead there without a question.
    driven.open(&place, "app/README.md");
    let workspace = &mut driven.workspace;
    for path in ["app/far.txt", "app/far/x.txt"] {
        assert!(!workspace.may_follow(&place.join(path), &mut driven.platform));
    }
    assert!(workspace.may_follow(&place.join("app/b.txt"), &mut driven.platform));
    // A folder that is open was agreed to, and what lies in it with it.
    driven.platform.cancels = false;
    driven.choose_in_tree("far");
    driven.key(Key::Enter);
    driven.platform.questions.clear();
    let workspace = &mut driven.workspace;
    assert!(workspace.may_follow(&place.join("app/far/x.txt"), &mut driven.platform));
    assert_eq!(driven.platform.questions, []);
}

/// A pull can put a link in the place of an open folder, and so can everybody who may write
/// there. This one counts as one to another computer and leads back to the test, so whoever
/// follows it finds something.
#[test]
#[cfg(windows)]
fn a_link_that_comes_later_is_followed_only_when_the_user_agrees() {
    let files = [
        ("app/sub/a.txt", "one\n"),
        ("app/b.txt", "two\n"),
        ("home/a.txt", "far\n"),
        ("home/.editorconfig", "root = true\n[*]\nindent_size = 7\n"),
    ];
    let place = folder("links-later", &files);
    let mut driven = Driven::default();
    driven.workspace.open_folder(&place.join("app"));
    driven.open(&place, "app/b.txt");
    driven.open(&place, "app/sub/a.txt");
    driven.choose_in_tree("sub");
    let rows = |driven: &Driven| {
        let tree = driven.workspace.tree.as_ref().expect("a tree");
        let rows = tree.rows.iter().skip(1).map(|row| row.name.clone());
        rows.collect::<Vec<_>>()
    };
    if rows(&driven).len() == 2 {
        driven.key(Key::Enter);
    }
    assert_eq!(rows(&driven), ["sub", "a.txt", "b.txt"]);
    driven.workspace.keys = crate::workspace::Keys::Text;
    driven.typed("x");
    let index = driven.workspace.tabs.active_index();
    let before = *driven.workspace.tabs[index].doc().view.properties();
    std::fs::remove_dir_all(place.join("app/sub")).expect("it goes");
    if !place.link_away("app/sub", "home") {
        return;
    }
    assert_eq!(text(&place, "app/sub/a.txt"), "far\n");
    // The word of the system can come after the pause of automatic saving.
    driven.workspace.start_save(index, &mut driven.platform);
    let outside = |driven: &Driven| driven.workspace.tabs[index].doc().outside;
    assert_eq!(outside(&driven), Some(Outside::Gone));
    driven.workspace.tabs[index].doc_mut().outside = None;
    driven.send(&Event::FilesChanged);
    assert_eq!(rows(&driven), ["sub", "b.txt"]);
    assert_eq!(outside(&driven), Some(Outside::Gone));
    assert_eq!(driven.whole_text(), "xone\n");
    {
        // Neither does a check that had to wait, nor the look where the path leads.
        let mut doc = driven.workspace.tabs[index].doc_mut();
        (doc.outside, doc.recheck) = (None, true);
        assert!(super::outside::check_again(&mut doc));
        assert_eq!(doc.outside, Some(Outside::Gone));
        doc.look_behind();
        assert_eq!((doc.key(), doc.behind.clone()), (None, None));
        doc.view.path = Some(place.join("app/b.txt"));
        doc.look_behind();
        assert!(doc.key().is_some());
        doc.view.path = Some(place.join("app/sub/a.txt"));
        doc.look_behind();
    }
    let properties = *driven.workspace.tabs[index].doc().view.properties();
    assert_eq!(properties, before, "it takes no conventions from there");
    assert_eq!(driven.platform.questions, []);
    // Neither does Save lead there, nor what goes back to a file, without a question.
    driven.platform.cancels = true;
    let path = place.join("app/sub/a.txt");
    driven.workspace.write_back(index, &mut driven.platform);
    let questions = std::mem::take(&mut driven.platform.questions);
    assert!(
        questions.len() == 1 && questions[0].0.starts_with("Follow the link sub to"),
        "{questions:?}"
    );
    assert!(
        driven
            .workspace
            .show_path(&place.join("app/sub/.editorconfig"))
            .is_err()
    );
    // The disk would say how the name is spelled.
    let typed = place.join("app/sub/A.TXT");
    assert!(typed.is_file());
    let as_typed = driven.workspace.spelled(&typed);
    assert!(as_typed.ends_with("A.TXT"), "{as_typed:?}");
    assert_eq!(text(&place, "home/a.txt"), "far\n");
    // With the word of the user it is a folder like any other, in this window and in the next
    // one, as long as it leads there.
    driven.platform.cancels = false;
    driven.choose_in_tree("sub");
    driven.key(Key::Enter);
    assert_eq!(rows(&driven), ["sub", ".editorconfig", "a.txt", "b.txt"]);
    assert_eq!(driven.platform.questions.len(), 1);
    assert!(!driven.workspace.leads_away(&path));
    let agreed = driven.workspace.editor.borrow().approved.clone();
    assert_eq!(agreed.len(), 1);
    let mut next = Driven::default();
    for word in agreed {
        next.workspace.editor.borrow_mut().approve(word);
    }
    next.workspace.open_folder(&place.join("app"));
    assert!(!next.workspace.leads_away(&path));
    place.write("other/a.txt", "other\n");
    std::fs::remove_dir(place.join("app/sub")).expect("the link goes");
    assert!(place.link_away("app/sub", "other"));
    assert!(next.workspace.leads_away(&path) && driven.workspace.leads_away(&path));
}

/// What was open there waits for the word of the user, with its text.
#[test]
#[cfg(windows)]
fn a_session_does_not_go_where_a_link_leads_away() {
    let files = [
        ("app/sub/a.txt", "one\n"),
        ("app/sub/deep/c.txt", "three\n"),
        ("app/b.txt", "two\n"),
        ("home/a.txt", "far\n"),
        ("home/deep/c.txt", "far\n"),
    ];
    let place = folder("links-session", &files);
    let mut driven = Driven::default();
    driven.workspace.open_folder(&place.join("app"));
    driven.open(&place, "app/b.txt");
    driven.open(&place, "app/sub/a.txt");
    let tree = driven.workspace.tree.as_mut().expect("a tree");
    let sub = place.join("app").join("sub");
    tree.open_folders(&[sub.clone(), sub.join("deep")]);
    assert_eq!(tree.open_folder_list().len(), 2);
    let record = driven.workspace.record(&driven.platform);
    assert_eq!((record.tabs.len(), record.open_folders.len()), (2, 2));
    std::fs::remove_dir_all(place.join("app/sub")).expect("it goes");
    if !place.link_away("app/sub", "home") {
        return;
    }
    let mut next = Driven::default();
    let editor = std::rc::Rc::clone(&next.workspace.editor);
    next.workspace = crate::workspace::Workspace::restore(&editor, &record, &Reach::default());
    assert_eq!(next.workspace.tab_count(), 1);
    assert!(
        next.workspace
            .tree
            .as_ref()
            .expect("a tree")
            .open_folder_list()
            .is_empty()
    );
    // It stays in the session for the next time.
    let kept = next.workspace.record(&next.platform);
    assert_eq!(kept.unreached.tabs.len(), 1);
}

/// The folder of a window can lie in one of somebody else, and a pull there can put a link to
/// another computer in its place.
#[test]
#[cfg(windows)]
fn the_folder_of_a_window_can_become_a_link_to_another_computer() {
    let files = [
        ("repo/sub/a.txt", "one\n"),
        ("repo/sub/deep/b.txt", "two\n"),
        ("home/a.txt", "far\n"),
        ("home/c.txt", "far\n"),
    ];
    let place = folder("links-root", &files);
    let session = place.join("own/session.toml");
    let begin = |paths: &[PathBuf]| {
        let session = Some(session.clone());
        let mut windows = started(&place, session, paths, Language::English);
        assert_eq!(windows.len(), 1);
        windows.pop().expect("a window")
    };
    let rows = |driven: &Driven| {
        let tree = driven.workspace.tree.as_ref().expect("a tree");
        let rows = tree.rows.iter().map(|row| row.name.clone());
        rows.collect::<Vec<_>>()
    };
    let mut driven = begin(&[place.join("repo/sub"), place.join("repo/sub/a.txt")]);
    assert_eq!(rows(&driven), ["sub", "deep", "a.txt"]);
    driven.typed("x");
    std::fs::rename(place.join("repo/sub"), place.join("kept")).expect("it goes");
    if !place.link_away("repo/sub", "home") {
        return;
    }
    driven.send(&Event::FilesChanged);
    assert_eq!(rows(&driven), ["sub"]);
    let outside = |driven: &Driven| driven.workspace.tabs[0].doc().outside;
    assert_eq!(outside(&driven), Some(Outside::Gone));
    assert_eq!(driven.workspace.folder(), None);
    assert_eq!(driven.whole_text(), "xone\n");
    driven.a_second_passes();
    driven.run(Command::QuickOpen);
    driven.typed("c.txt");
    assert_eq!(driven.workspace.gathered.count(), 0);
    driven.key(Key::Escape);
    assert_eq!(text(&place, "home/a.txt"), "far\n");
    // Neither does the next start go there.
    driven.workspace.closed(&mut driven.platform);
    let mut next = begin(&[]);
    assert!(next.workspace.tree.is_none());
    assert_eq!((next.workspace.tab_count(), next.errors().len()), (0, 0));
    assert_eq!(driven.platform.questions, []);
    // It stays in the session for as long as that, and comes back with its place.
    next.workspace.closed(&mut next.platform);
    std::fs::remove_dir(place.join("repo/sub")).expect("the link goes");
    std::fs::rename(place.join("kept"), place.join("repo/sub")).expect("it comes back");
    let mut next = begin(&[]);
    assert_eq!(rows(&next), ["sub", "deep", "a.txt"]);
    assert_eq!(next.row(), ["[a.txt]"]);
    // With the word of the user it is a folder like any other.
    std::fs::rename(place.join("repo/sub"), place.join("kept")).expect("it goes");
    assert!(place.link_away("repo/sub", "home"));
    next.send(&Event::FilesChanged);
    assert_eq!(rows(&next), ["sub"]);
    next.platform.cancels = true;
    next.choose_in_tree("sub");
    next.key(Key::Enter);
    assert_eq!((rows(&next).len(), next.platform.questions.len()), (1, 1));
    next.platform.cancels = false;
    next.key(Key::Enter);
    assert_eq!(rows(&next), ["sub", "a.txt", "c.txt"]);
    next.workspace.closed(&mut next.platform);
    let next = begin(&[]);
    assert_eq!(rows(&next), ["sub", "a.txt", "c.txt"]);
}

/// The same for a file that is open without a folder, and what the user names themself is
/// opened without a question.
#[test]
#[cfg(windows)]
fn a_link_above_a_single_file_is_followed_only_when_the_user_names_it() {
    let files = [("repo/sub/a.txt", "one\n"), ("home/a.txt", "far\n")];
    let place = folder("links-single", &files);
    let file = place.join("repo/sub/a.txt");
    let mut driven = Driven::default();
    driven.open(&place, "repo/sub/a.txt");
    driven.typed("x");
    std::fs::remove_dir_all(place.join("repo/sub")).expect("it goes");
    if !place.link_away("repo/sub", "home") {
        return;
    }
    driven.workspace.start_save(0, &mut driven.platform);
    driven.send(&Event::FilesChanged);
    let outside = driven.workspace.tabs[0].doc().outside;
    assert_eq!(outside, Some(Outside::Gone));
    assert_eq!(text(&place, "home/a.txt"), "far\n");
    // Not even the name is asked for.
    assert!(driven.workspace.show_path(&file).is_err());
    // From the list of what was open last it takes the word of the user.
    let mut other = Driven::default();
    other.platform.cancels = true;
    assert!(!other.workspace.open_path(&file, &mut other.platform));
    assert_eq!(other.platform.questions.len(), 1);
    // Whoever names the path on the command line, drops it or chooses it agrees by that.
    let open = |paths: &[PathBuf]| Event::OpenPaths {
        paths: paths.to_vec(),
        wait: None,
        routed: false,
    };
    let mut named = Driven::default();
    named.send(&open(std::slice::from_ref(&file)));
    let mut dropped = Driven::default();
    dropped.send(&Event::Dropped(vec![file.clone()]));
    let mut chosen = Driven::default();
    chosen.platform.open = Some(file);
    chosen.run(Command::OpenFile);
    for driven in [named, dropped, chosen] {
        assert_eq!(driven.whole_text(), "far\n");
        assert_eq!(driven.platform.questions, []);
        assert_eq!(driven.workspace.editor.borrow().approved.len(), 1);
    }
}

/// Whoever renames a link or puts it into the trash asks for nothing behind it.
#[test]
#[cfg(windows)]
fn a_link_to_another_computer_is_renamed_itself() {
    let files = [("app/b.txt", "two\n"), ("home/a.txt", "far\n")];
    let place = folder("links-rename", &files);
    if !place.link_away("app/away", "home") {
        return;
    }
    let mut driven = Driven::default();
    driven.workspace.open_folder(&place.join("app"));
    driven.rename("away", "other");
    assert_eq!(driven.errors(), [""; 0]);
    assert!(is_link(&place, "app/other") && !is_link(&place, "app/away"));
    driven.key(Key::Delete);
    assert_eq!(driven.platform.trashed, [place.join("app").join("other")]);
    assert_eq!(driven.platform.questions, []);
    assert_eq!(text(&place, "home/a.txt"), "far\n");
}
