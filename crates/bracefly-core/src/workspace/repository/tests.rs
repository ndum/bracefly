//! Tests of what a window shows of its repository, with the real `git` of the computer
//! and repositories made for them.

use std::rc::Rc;
use std::time::{Duration, Instant};

use super::super::driven::{Driven, rows_of, whole_window};
use super::super::slot::Slot;
use super::super::{Keys, Workspace};
use super::Versions;
use crate::frame::{Color, Frame, Rect};
use crate::git::Failure;
use crate::git::look::Look;
use crate::git::status::Kind;
use crate::testing::{Trial, environment_for_git, glyphs_of, quads_of, real_starter};
use crate::theme::DARK;
use crate::ui::{App, Command, Event, Key, Language, MenuEntry};
use crate::watch::Scope;

const OLD: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\n";

/// A window with the folder of `trial`, whose programs are those of the computer.
fn window_with(trial: &Trial) -> Driven {
    let mut driven = Driven::of(Workspace::new());
    driven.platform.environment = environment_for_git(&trial.place);
    driven.platform.real = Some(real_starter());
    driven.workspace.open_folder(&trial.root());
    driven.workspace.keys = Keys::Text;
    driven
}

/// The same with the file `name` in a tab, which has [`OLD`] in the only commit.
fn with_file(test: &str) -> Option<(Trial, Driven)> {
    let trial = Trial::new(test)?;
    trial.write("a.txt", OLD);
    trial.write("src/b.txt", "b\n");
    trial.commit("First");
    let mut driven = window_with(&trial);
    open(&trial, &mut driven, "a.txt");
    Some((trial, driven))
}

fn open(trial: &Trial, driven: &mut Driven, name: &str) {
    driven.open_path(trial.root().join(name));
    driven.send(&Event::Tick);
}

/// Something changed in the folder or in the repository; the pause after the last look
/// is over.
fn changes(driven: &mut Driven, event: &Event) {
    driven.workspace.versions.rests = None;
    driven.send(event);
}

/// Waits until what another program wrote into the active file is there.
fn renewed(driven: &mut Driven) {
    if let Some(tab) = driven.workspace.active_text() {
        let document = tab.doc();
        document
            .renewal
            .iter()
            .for_each(|renewal| renewal.wait(None));
    }
    driven.send(&Event::Tick);
}

fn frame(driven: &mut Driven) -> Frame {
    driven.workspace.frame(&whole_window())
}

/// What the status bar says.
fn status(driven: &mut Driven) -> String {
    let glyphs = glyphs_of(&frame(driven));
    let own = glyphs.iter().filter(|glyph| glyph.baseline > 804.0);
    rows_of(own).concat()
}

/// The colour of the name `name` in the tree.
fn color(driven: &mut Driven, name: &str) -> Color {
    let glyphs = glyphs_of(&frame(driven));
    let own: Vec<_> = glyphs.iter().filter(|glyph| glyph.x < 250.0).collect();
    let mut tops: Vec<f32> = own.iter().map(|glyph| glyph.baseline).collect();
    tops.sort_by(f32::total_cmp);
    tops.dedup();
    for top in tops {
        let mut row: Vec<_> = own.iter().filter(|glyph| glyph.baseline == top).collect();
        row.sort_by(|one, other| one.x.total_cmp(&other.x));
        let text: String = row.iter().map(|glyph| glyph.character).collect();
        if text == name {
            return row[0].color;
        }
    }
    panic!("no row {name}");
}

/// The bars beside the lines, as their first line, how many they have, and a letter for
/// the colour.
fn bars(driven: &mut Driven) -> Vec<(char, usize, usize)> {
    let kinds = [('n', DARK.added), ('m', DARK.modified), ('g', DARK.failed)];
    let quads = quads_of(&frame(driven));
    let own = quads.iter().filter_map(|quad| {
        let kind = kinds.iter().find(|(_, color)| *color == quad.color)?;
        let Rect { y, height, .. } = quad.rect;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "small"
        )]
        let line = |y: f32| ((y - 28.0) / 16.0).round() as usize;
        Some((kind.0, line(y), line(y + height) - line(y)))
    });
    own.collect()
}

#[test]
fn the_window_shows_the_branch_and_what_became_of_the_files() {
    let Some((trial, mut driven)) = with_file("window") else {
        return;
    };
    assert!(status(&mut driven).starts_with("main a.txt"));
    for name in ["a.txt", "src"] {
        assert_eq!(color(&mut driven, name), DARK.name, "{name}");
    }
    // Another program changes files of the folder.
    trial.write("a.txt", "other\n");
    trial.write("new.txt", "");
    trial.write("ignored.log", "");
    trial.write(".gitignore", "*.log\n");
    changes(&mut driven, &Event::FilesChanged);
    for (name, expected) in [
        ("a.txt", DARK.modified),
        ("new.txt", DARK.added),
        (".gitignore", DARK.added),
        ("ignored.log", DARK.dim),
        ("src", DARK.name),
    ] {
        assert_eq!(color(&mut driven, name), expected, "{name}");
    }
    let kind = |driven: &Driven, name: &str| {
        let path = trial.root().join(name);
        driven.workspace.versions.kind_of(&path)
    };
    assert_eq!(kind(&driven, "new.txt"), Some(Kind::New));
    // A commit in a terminal changes the state of the repository only.
    trial.commit("Second");
    changes(&mut driven, &Event::RepositoryChanged);
    assert_eq!(color(&mut driven, "a.txt"), DARK.name);
    assert_eq!(kind(&driven, "new.txt"), None);
    trial.act(&["switch", "-c", "feature/x"]);
    changes(&mut driven, &Event::RepositoryChanged);
    assert!(status(&mut driven).starts_with("feature/x"));
    // The folder of the repository is watched beside that of the window.
    let watches = &driven.platform.watches;
    let own = watches
        .iter()
        .find(|watch| watch.scope == Scope::Repository);
    assert_eq!(own.expect("a watch").folder, trial.root().join(".git"));
}

#[test]
fn the_status_bar_says_how_far_the_server_is_and_what_goes_on() {
    let Some((trial, mut driven)) = with_file("server") else {
        return;
    };
    trial.act(&["init", "--bare", "../server.git"]);
    trial.act(&["remote", "add", "origin", "../server.git"]);
    trial.act(&["push", "--set-upstream", "origin", "main"]);
    for text in ["1", "2"] {
        trial.write("c.txt", text);
        trial.commit("More");
    }
    changes(&mut driven, &Event::RepositoryChanged);
    assert!(status(&mut driven).starts_with("main \u{2191}2 a.txt"));
    trial.act(&["push"]);
    trial.act(&["reset", "--hard", "HEAD~1"]);
    trial.write("c.txt", "3");
    trial.commit("Another");
    changes(&mut driven, &Event::RepositoryChanged);
    assert!(status(&mut driven).starts_with("main \u{2191}1 \u{2193}1 a.txt"));
    assert!(trial.try_to(&["merge", "origin/main"]).is_err());
    changes(&mut driven, &Event::RepositoryChanged);
    changes(&mut driven, &Event::FilesChanged);
    assert!(status(&mut driven).starts_with("main \u{2191}1 \u{2193}1 (Merge)"));
    assert_eq!(color(&mut driven, "c.txt"), DARK.failed);
    trial.act(&["merge", "--abort"]);
    let commit = trial.act(&["rev-parse", "HEAD"]);
    trial.act(&["switch", "--detach"]);
    changes(&mut driven, &Event::RepositoryChanged);
    assert!(status(&mut driven).starts_with(&commit[..7]));
}

#[test]
fn a_look_rests_after_the_last_one() {
    let Some((_trial, mut driven)) = with_file("rests") else {
        return;
    };
    // How long goes by what the look took, and by whether somebody works in the window.
    let found = Rc::clone(driven.workspace.versions.look().expect("a look"));
    let now = Instant::now();
    for (took, is_active, expected) in [
        (Duration::from_millis(10), true, super::PAUSE),
        (Duration::from_millis(10), false, super::LONG_PAUSE),
        (Duration::from_secs(3), true, Duration::from_secs(12)),
    ] {
        let versions = &mut driven.workspace.versions;
        versions.looking = Some(Slot::with((Ok(Look::clone(&found)), took)));
        versions.take(now, is_active);
        assert_eq!(versions.rests, Some(now + expected));
        // One that came to nothing is no faster than another one.
        versions.looking = Some(Slot::with((Err(Failure::Late), took)));
        versions.take(now, is_active);
        assert_eq!(versions.rests, Some(now + expected));
    }
    driven.workspace.versions.look = Some(Ok(found));
    // The next look waits until then, and the window is woken for it.
    let long = Duration::from_secs(3600);
    driven.workspace.versions.rests = Some(now + long);
    driven.platform.held = Some(Vec::new());
    driven.send(&Event::FilesChanged);
    assert!(driven.workspace.versions.is_stale);
    assert_eq!(driven.platform.held.as_ref().map(Vec::len), Some(0));
    let wait = driven.workspace.repository_wait(now);
    assert_eq!(wait, Some(long));
    // One look at a time, however often something changes.
    for _ in 0..3 {
        changes(&mut driven, &Event::FilesChanged);
    }
    assert_eq!(driven.platform.held.as_ref().map(Vec::len), Some(1));
    assert!(driven.workspace.versions.is_stale);
}

#[test]
fn a_folder_without_a_repository_goes_by_the_active_file() {
    let Some(trial) = Trial::new("inner") else {
        return;
    };
    trial.write("a.txt", "a\n");
    trial.commit("First");
    trial.place.write("beside.txt", "b\n");
    let mut driven = window_with(&trial);
    driven.workspace.open_folder(&trial.place.0);
    driven.send(&Event::Tick);
    assert_eq!(driven.workspace.branch_text(), None);
    driven.open_path(trial.root().join("a.txt"));
    driven.send(&Event::Tick);
    assert_eq!(driven.workspace.branch_text().as_deref(), Some("main"));
    // The repository goes with the last file in it.
    driven.open_path(trial.place.join("beside.txt"));
    driven.send(&Event::Tick);
    assert_eq!(driven.workspace.branch_text(), None);
    driven.run(Command::CloseAllTabs);
    assert_eq!(driven.workspace.branch_text(), None);
}

#[test]
fn bars_stand_beside_the_lines_that_the_last_commit_has_otherwise() {
    let Some((trial, mut driven)) = with_file("bars") else {
        return;
    };
    assert_eq!(bars(&mut driven), []);
    // They come with the typing, before anything is saved.
    driven.select("two");
    driven.typed("2");
    assert_eq!(bars(&mut driven), [('m', 1, 1)]);
    driven.key(Key::End);
    driven.key(Key::Enter);
    driven.typed("more");
    assert_eq!(bars(&mut driven), [('m', 1, 2)]);
    driven.select("five\n");
    driven.key(Key::Delete);
    assert_eq!(bars(&mut driven), [('m', 1, 2), ('g', 5, 0)]);
    driven.select("eight");
    driven.key(Key::End);
    driven.key(Key::Enter);
    assert_eq!(bars(&mut driven), [('m', 1, 2), ('n', 8, 1), ('g', 5, 0)]);
    // A commit of the text takes them away.
    driven.run(Command::Save);
    trial.commit("Second");
    changes(&mut driven, &Event::RepositoryChanged);
    assert_eq!(bars(&mut driven), []);
    // A new file has none.
    trial.write("new.txt", "a\nb\n");
    changes(&mut driven, &Event::FilesChanged);
    open(&trial, &mut driven, "new.txt");
    assert_eq!(bars(&mut driven), []);
    driven.typed("x");
    assert_eq!(bars(&mut driven), []);
}

#[test]
fn a_text_that_changed_as_a_whole_is_held_against_the_commit_beside_the_window() {
    let Some((trial, mut driven)) = with_file("whole") else {
        return;
    };
    let long: String = (0..200).map(|line| format!("line {line}\n")).collect();
    trial.write("a.txt", &long);
    trial.commit("Long");
    changes(&mut driven, &Event::RepositoryChanged);
    changes(&mut driven, &Event::FilesChanged);
    renewed(&mut driven);
    assert_eq!(bars(&mut driven), []);
    // Another program writes all of it anew.
    trial.write("a.txt", &long.replace("line", "row"));
    driven.platform.held = Some(Vec::new());
    driven.send(&Event::FilesChanged);
    renewed(&mut driven);
    let held = driven.platform.held.take().expect("the tasks");
    assert!(!held.is_empty());
    for task in held {
        if let Some(event) = task() {
            driven.send(&event);
        }
    }
    assert!(bars(&mut driven)[0].2 > 40, "{:?}", bars(&mut driven));
}

#[test]
fn files_that_are_no_text_or_not_in_the_commit_have_no_bars() {
    let Some(trial) = Trial::new("odd") else {
        return;
    };
    let pointer = "version https://git-lfs.github.com/spec/v1\noid sha256:0\nsize 1\n";
    trial.write("lfs.txt", pointer);
    trial.write("long.txt", &"0123456789\n".repeat(500));
    trial.write("latin.txt", "x");
    std::fs::write(trial.root().join("latin.txt"), b"gr\xFC\xDFe\nzwei\n").expect("a file");
    std::fs::write(trial.root().join("binary.txt"), b"\0\xFF\xFE").expect("a file");
    trial.commit("First");
    trial.write("lfs.txt", "the text\n");
    trial.write("binary.txt", "a text by now\n");
    let mut driven = window_with(&trial);
    for name in ["lfs.txt", "long.txt", "binary.txt"] {
        open(&trial, &mut driven, name);
        driven.typed("x");
        assert_eq!(bars(&mut driven), [], "{name}");
    }
    // The commit is read in the encoding of the file.
    open(&trial, &mut driven, "latin.txt");
    assert_eq!(bars(&mut driven), []);
    driven.select("zwei");
    driven.typed("2");
    assert_eq!(bars(&mut driven), [('m', 1, 1)]);
}

#[test]
fn a_renamed_file_is_held_against_the_one_before() {
    let Some((trial, mut driven)) = with_file("renamed") else {
        return;
    };
    trial.act(&["mv", "a.txt", "z.txt"]);
    changes(&mut driven, &Event::FilesChanged);
    open(&trial, &mut driven, "z.txt");
    assert_eq!(bars(&mut driven), []);
    driven.select("two");
    driven.typed("2");
    assert_eq!(bars(&mut driven), [('m', 1, 1)]);
    assert_eq!(color(&mut driven, "z.txt"), DARK.modified);
}

#[test]
fn the_keys_go_from_change_to_change_and_take_one_back() {
    let Some((_trial, mut driven)) = with_file("keys") else {
        return;
    };
    driven.workspace.language = Language::German;
    assert!(!driven.run(Command::NextChange) && !driven.run(Command::RevertChange));
    for word in ["two", "five", "eight"] {
        driven.select(word);
        driven.typed("x");
    }
    driven.to_start();
    let mut lines = Vec::new();
    for _ in 0..4 {
        assert!(driven.run(Command::NextChange));
        lines.push(driven.line());
    }
    assert_eq!(lines, [2, 5, 8, 2]);
    lines.clear();
    for _ in 0..3 {
        assert!(driven.run(Command::PreviousChange));
        lines.push(driven.line());
    }
    assert_eq!(lines, [8, 5, 2]);
    // Back returns from there, as after every jump.
    driven.run(Command::Back);
    assert_ne!(driven.line(), 2);
    while driven.line() != 5 {
        driven.run(Command::NextChange);
    }
    assert!(driven.run(Command::RevertChange));
    let expected = OLD.replace("two", "x").replace("eight", "x");
    assert_eq!(driven.whole_text(), expected);
    assert_eq!(bars(&mut driven), [('m', 1, 1), ('m', 7, 1)]);
    // Where nothing differs there is nothing to take back.
    assert!(!driven.run(Command::RevertChange));
    assert_eq!(driven.whole_text(), expected);
    // One step of Undo brings the change back.
    driven.run(Command::Undo);
    assert_eq!(bars(&mut driven).len(), 3);
    // All that is selected goes back at once.
    driven.run(Command::SelectAll);
    driven.run(Command::RevertChange);
    assert_eq!(driven.whole_text(), OLD);
}

#[test]
fn lines_that_went_come_back_from_beside_them() {
    let Some((_trial, mut driven)) = with_file("gone") else {
        return;
    };
    driven.select("three\nfour\n");
    driven.key(Key::Delete);
    assert_eq!(bars(&mut driven), [('g', 2, 0)]);
    for line in ["two", "five"] {
        driven.select(line);
        assert!(driven.run(Command::RevertChange), "{line}");
        assert_eq!(driven.whole_text(), OLD);
        driven.run(Command::Undo);
    }
    driven.select("six");
    assert!(!driven.run(Command::RevertChange));
}

/// The names of the commands in the menu that opened last.
fn menu(driven: &mut Driven) -> Vec<String> {
    driven.send(&Event::ContextMenu(None));
    let (entries, _) = driven.platform.menus.pop().expect("a menu");
    let name = |entry: &MenuEntry| match entry {
        MenuEntry::Command { name, .. } => Some(name.clone()),
        _ => None,
    };
    entries.iter().filter_map(name).collect()
}

#[test]
fn the_menu_of_the_text_offers_it_where_something_differs() {
    let Some((_trial, mut driven)) = with_file("menu") else {
        return;
    };
    driven.select("two");
    driven.typed("x");
    assert!(menu(&mut driven).contains(&"Revert Change".to_owned()));
    driven.select("five");
    assert!(!menu(&mut driven).contains(&"Revert Change".to_owned()));
}

#[test]
fn a_press_on_a_bar_shows_both_texts_at_that_place() {
    let Some((trial, mut driven)) = with_file("press") else {
        return;
    };
    for word in ["two", "eight"] {
        driven.select(word);
        driven.typed("x");
    }
    // The bar of line 8: three cells of numbers, and a little more than one behind.
    let island = driven
        .workspace
        .active_island(&driven.workspace.islands(&whole_window()));
    let x = island.left + 24.0 + 1.2 * 8.0;
    let y = 28.0 + 7.0 * 16.0 + 8.0;
    driven.send(&Event::Pointer(Some((x, y))));
    assert_eq!(
        driven
            .workspace
            .pointer
            .change_on(super::super::sides::Side::Left),
        Some(1)
    );
    driven.click(x, y);
    assert_eq!(driven.row(), ["a.txt", "[Commits: a.txt]"]);
    let page = driven.page().join("\n");
    for text in ["2 differences", "Last commit", "First", "two", "eight"] {
        assert!(page.contains(text), "{text}:\n{page}");
    }
    // Enter brings back the place that the bar was of.
    driven.key(Key::Enter);
    driven.go_to("a.txt");
    assert_eq!(driven.whole_text(), OLD.replace("two", "x"));
    // The list has every commit of the file.
    trial.write("a.txt", "another text\n");
    trial.commit("Second");
    changes(&mut driven, &Event::RepositoryChanged);
    driven.run(Command::CompareWithCommit);
    let page = driven.page().join("\n");
    assert!(
        page.contains("Second") && page.contains("another text"),
        "{page}"
    );
    // The older one stands two rows lower.
    driven.key(Key::Down);
    driven.key(Key::Down);
    let page = driven.page().join("\n");
    assert!(
        page.contains("1 difference") && page.contains("two"),
        "{page}"
    );
}

/// Git says only which option it does not know, and the user hears which version has it.
#[test]
fn a_git_that_is_too_old_is_told_by_the_option_that_it_lacks() {
    let said = |option: &str, language| {
        let text = format!("unknown option `{option}'\nusage: git fetch [<options>]");
        super::told(&crate::git::Failure::Said(129, text), language)
    };
    assert_eq!(
        said("no-write-fetch-head", Language::English),
        "Git 2.29 or later is required."
    );
    assert_eq!(
        said("show-scope", Language::German),
        "Git 2.26 oder neuer ist erforderlich."
    );
    assert!(said("other", Language::English).starts_with("unknown option `other'"));
}

/// The lines that could hold a password are left out, and nothing can be left.
#[test]
fn an_error_without_words_says_its_number() {
    let said = |text: &str, language| {
        let failure = crate::git::Failure::Said(128, text.to_owned());
        super::told(&failure, language)
    };
    assert_eq!(said("fatal: a\n", Language::English), "fatal: a\n");
    let expected = "Git ended with exit code 128 and without a message.";
    assert_eq!(said(" \n", Language::English), expected);
    let expected = "Git wurde mit dem Exitcode 128 und ohne Meldung beendet.";
    assert_eq!(said("", Language::German), expected);
}

#[test]
fn what_an_empty_page_says_goes_with_its_reason() {
    let Some((trial, mut driven)) = with_file("comes") else {
        return;
    };
    trial.write("new.txt", "a\n");
    changes(&mut driven, &Event::FilesChanged);
    open(&trial, &mut driven, "new.txt");
    driven.workspace.language = Language::English;
    assert!(driven.run(Command::CompareWithCommit));
    let page = driven.page().join(" ");
    assert!(
        page.contains("This file has not been committed yet."),
        "{page}"
    );
    let had = std::mem::take(&mut driven.platform.environment);
    driven.workspace.versions = Versions::default();
    changes(&mut driven, &Event::Tick);
    changes(&mut driven, &Event::Tick);
    let page = driven.page().join(" ");
    assert!(page.contains("Git was not found"), "{page}");
    driven.platform.environment = had;
    driven.click(400.0, 400.0);
    changes(&mut driven, &Event::Tick);
    changes(&mut driven, &Event::Tick);
    let page = driven.page().join(" ");
    assert!(
        page.contains("This file has not been committed yet."),
        "{page}"
    );
}

#[test]
fn a_file_without_a_commit_says_so() {
    let Some((trial, mut driven)) = with_file("without") else {
        return;
    };
    trial.write("new.txt", "a\n");
    changes(&mut driven, &Event::FilesChanged);
    open(&trial, &mut driven, "new.txt");
    driven.workspace.language = Language::English;
    assert!(driven.run(Command::CompareWithCommit));
    let page = driven.page().join(" ");
    assert!(
        page.contains("This file has not been committed yet."),
        "{page}"
    );
    // A file outside of the repository has nothing to compare.
    trial.place.write("other.txt", "a\n");
    driven.open_path(trial.place.join("other.txt"));
    assert!(!driven.workspace.can_run(Command::CompareWithCommit));
    assert!(!driven.run(Command::CompareWithCommit));
}
