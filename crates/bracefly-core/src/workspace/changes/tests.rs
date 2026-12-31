//! Tests of the view of the changes, with the real `git` of the computer and
//! repositories made for them.

use std::path::Path;

use super::{Focus, Target};
use crate::frame::{Rect, Viewport};
use crate::git::State;
use crate::testing::{Trial, environment_for_git, glyphs_of, real_starter};
use crate::ui::{App, Command, Event, Key, Language, MenuEntry, Modifiers, MouseAction};
use crate::workspace::driven::{Driven, rows_of, started, whole_window};
use crate::workspace::reach::Reach;
use crate::workspace::{Keys, Workspace};

/// A window with the folder of `trial`, whose programs are those of the computer.
fn window_with(trial: &Trial) -> Driven {
    let mut driven = Driven::of(Workspace::new());
    driven.platform.environment = environment_for_git(&trial.place);
    driven.platform.real = Some(real_starter());
    driven.workspace.open_folder(&trial.root());
    driven.workspace.keys = Keys::Text;
    driven.send(&Event::Tick);
    driven
}

/// A repository with one commit and three changes: a file, one in a folder that is new,
/// and one that is gone.
fn with_changes(test: &str) -> Option<(Trial, Driven)> {
    let trial = Trial::new(&format!("view-{test}"))?;
    for name in ["a.txt", "b.txt", "gone.txt"] {
        trial.write(name, "one\ntwo\nthree\n");
    }
    trial.commit("First");
    trial.write("a.txt", "one\n2\nthree\n");
    trial.write("src/new.txt", "new\n");
    std::fs::remove_file(trial.root().join("gone.txt")).expect("removed");
    let driven = window_with(&trial);
    Some((trial, driven))
}

/// Something changed in the repository; the pause after the last look is over.
fn changes(driven: &mut Driven) {
    driven.workspace.versions.has_rested();
    driven.send(&Event::RepositoryChanged);
}

/// Goes on until nothing is done in the repository any more.
fn settle(driven: &mut Driven) {
    for _ in 0..20 {
        driven.workspace.versions.has_rested();
        driven.send(&Event::Tick);
        if !driven.workspace.is_acting() && driven.workspace.versions.is_settled() {
            return;
        }
    }
    panic!("it never ends: {:?}", driven.workspace.acting);
}

fn islands(driven: &Driven) -> Viewport {
    driven.workspace.islands(&whole_window())
}

/// Presses `target` with `clicks` in a row.
fn press(driven: &mut Driven, target: Target, clicks: u32) {
    let islands = islands(driven);
    let area = driven.workspace.tree_area(&islands).expect("the view");
    let mut found = None;
    // The middle of what is found when one goes over all points.
    for y in (0..whole_window().height).step_by(3) {
        for x in (0..256_u16).step_by(3) {
            let at = (f32::from(x), f32::from(u16::try_from(y).expect("small")));
            if at.0 < area.width && driven.workspace.changes_target_at(at, &islands) == Some(target)
            {
                found.get_or_insert(at);
            }
        }
    }
    let (x, y) = found.unwrap_or_else(|| panic!("no {target:?}"));
    driven.mouse(MouseAction::Press { clicks }, x + 2.0, y + 2.0);
    driven.mouse(MouseAction::Release, x + 2.0, y + 2.0);
}

/// The rows of text in the view.
fn shown(driven: &mut Driven) -> Vec<String> {
    let area = driven.workspace.tree_area(&islands(driven));
    let Rect { width, .. } = area.expect("the view");
    let glyphs = glyphs_of(&driven.workspace.frame(&whole_window()));
    let own = glyphs
        .iter()
        .filter(|glyph| glyph.x < width && glyph.baseline < 800.0);
    let mut rows = rows_of(own);
    // Without the number on the button in the strip, which has no room in the tests.
    rows.retain(|row| row.parse::<usize>().is_err());
    rows
}

/// What the last commit of `trial` says and has.
fn last(trial: &Trial) -> (String, Vec<String>) {
    let message = trial.act(&["log", "-1", "--format=%B"]).trim().to_owned();
    let files = trial.act(&["show", "--format=", "--name-only"]);
    (message, files.lines().map(str::to_owned).collect())
}

#[test]
fn the_view_lists_the_changes_in_the_place_of_the_tree() {
    let Some((_trial, mut driven)) = with_changes("list") else {
        return;
    };
    assert!(driven.run(Command::ToggleChanges));
    let rows = shown(&mut driven);
    let expected = [
        "Changes 3",
        "a.txt M",
        "gone.txt D",
        "new.txtsrc N",
        "Message Amend",
        "Commit Commit and Push",
        "History main",
        "just nowFirst",
    ];
    assert_eq!(rows, expected);
    // Hiding it leaves nothing at the left, and the tree comes back with its key.
    assert!(driven.run(Command::ToggleChanges));
    assert!(driven.workspace.tree_area(&islands(&driven)).is_none());
    driven.run(Command::ToggleFileTree);
    assert!(shown(&mut driven).iter().any(|row| row == "src"));
    // Showing the tree is another view in the same place.
    driven.run(Command::ToggleChanges);
    driven.run(Command::ToggleFileTree);
    assert!(!driven.workspace.changes.is_open && driven.workspace.shows_files());
}

#[test]
fn a_commit_has_the_ticked_files_and_what_the_message_says() {
    let Some((trial, mut driven)) = with_changes("commit") else {
        return;
    };
    // Commit brings the keys into the message, and nothing can be committed without.
    driven.run(Command::Commit);
    assert!(driven.workspace.is_in_message() && !driven.workspace.can_commit());
    assert!(!driven.workspace.can_run(Command::CommitAndPush));
    driven.typed("Second");
    driven.key(Key::Enter);
    driven.key(Key::Enter);
    driven.typed("With a body.");
    assert!(driven.workspace.can_commit());
    // The deleted file is left out.
    press(&mut driven, Target::Tick(1), 1);
    let control = Modifiers {
        control: true,
        ..Modifiers::default()
    };
    driven.send(&Event::Key {
        key: Key::Enter,
        modifiers: control,
    });
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    let (message, files) = last(&trial);
    assert_eq!(message, "Second\n\nWith a body.");
    assert_eq!(files, ["a.txt", "src/new.txt"]);
    let rows = shown(&mut driven);
    assert!(rows.contains(&"gone.txt D".to_owned()), "{rows:?}");
    assert!(rows.contains(&"just nowSecond".to_owned()), "{rows:?}");
    assert_eq!(driven.workspace.changes.text(), "");
    // With nothing ticked there is nothing to commit.
    driven.run(Command::Commit);
    driven.typed("Third");
    assert!(!driven.workspace.can_commit());
    press(&mut driven, Target::Tick(0), 1);
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    assert_eq!(last(&trial).1, ["gone.txt"]);
    assert!(shown(&mut driven).contains(&"No changes".to_owned()));
}

#[test]
fn the_texts_of_the_window_are_saved_before_a_commit() {
    let Some((trial, mut driven)) = with_changes("saved") else {
        return;
    };
    driven.open_path(trial.root().join("a.txt"));
    driven.select("2");
    driven.typed("second");
    driven.run(Command::Commit);
    driven.typed("Saved");
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    let text = trial.act(&["show", "HEAD:a.txt"]);
    assert_eq!(text, "one\nsecond\nthree\n");
    // One that cannot be saved holds the commit up.
    driven.go_to("a.txt");
    driven.typed("x");
    trial.write("a.txt", "another program\n");
    driven.send(&Event::FilesChanged);
    driven.workspace.versions.has_rested();
    driven.send(&Event::Tick);
    driven.run(Command::Commit);
    driven.typed("Not yet");
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    let errors = driven.errors();
    assert!(
        errors.len() == 1 && errors[0].contains("could not be saved"),
        "{errors:?}"
    );
    assert_eq!(last(&trial).0, "Saved");
    assert_eq!(driven.workspace.changes.text(), "Not yet");
    // One that another program took away is not put back for it.
    std::fs::remove_file(trial.root().join("a.txt")).expect("removed");
    driven.send(&Event::FilesChanged);
    settle(&mut driven);
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    assert_eq!(driven.errors().len(), 1);
    assert!(!trial.root().join("a.txt").exists());
}

/// What is typed is in its file before a commit begins, however long the disk takes.
#[test]
fn a_commit_waits_until_the_texts_are_written() {
    let Some((trial, mut driven)) = with_changes("waits") else {
        return;
    };
    driven.open_path(trial.root().join("a.txt"));
    driven.select("2");
    driven.typed("second");
    driven.run(Command::Commit);
    driven.typed("Saved");
    driven.platform.held = Some(Vec::new());
    press(&mut driven, Target::Commit, 1);
    driven.send(&Event::Tick);
    // The write is under way, and nothing else began.
    let held = |driven: &Driven| driven.platform.held.as_ref().map_or(0, Vec::len);
    assert_eq!(held(&driven), 1);
    assert!(driven.workspace.is_acting() && last(&trial).0 == "First");
    for task in driven.platform.held.take().expect("the tasks") {
        if let Some(event) = task() {
            driven.send(&event);
        }
    }
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(trial.act(&["show", "HEAD:a.txt"]), "one\nsecond\nthree\n");
}

#[test]
fn amend_brings_the_last_message_and_takes_the_place_of_that_commit() {
    let Some((trial, mut driven)) = with_changes("amend") else {
        return;
    };
    driven.run(Command::Commit);
    driven.typed("mine");
    assert!(driven.run(Command::AmendCommit));
    assert_eq!(driven.workspace.changes.text(), "First");
    assert!(
        shown(&mut driven)
            .iter()
            .any(|row| row.starts_with("Amend Commit"))
    );
    // Without it the message of before is there again.
    press(&mut driven, Target::Amend, 1);
    assert_eq!(driven.workspace.changes.text(), "mine");
    driven.run(Command::AmendCommit);
    driven.typed(", again");
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    assert_eq!(last(&trial).0, "First, again");
    assert_eq!(trial.act(&["rev-list", "--count", "HEAD"]).trim(), "1");
    assert!(!driven.workspace.amends() && driven.workspace.changes.text().is_empty());
}

#[test]
fn a_new_file_with_a_name_for_secrets_is_not_ticked_by_itself() {
    let Some((trial, mut driven)) = with_changes("secrets") else {
        return;
    };
    trial.write(".env", "KEY=1\n");
    changes(&mut driven);
    driven.run(Command::Commit);
    driven.typed("Second");
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    assert_eq!(last(&trial).1, ["a.txt", "gone.txt", "src/new.txt"]);
    // Who ticks it means it.
    driven.typed("The environment");
    press(&mut driven, Target::Tick(0), 1);
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    assert_eq!(last(&trial).1, [".env"]);
}

#[test]
fn the_keys_go_through_the_view() {
    let Some((_trial, mut driven)) = with_changes("keys") else {
        return;
    };
    driven.run(Command::ToggleChanges);
    let focus = |driven: &Driven| driven.workspace.changes.focus;
    assert_eq!(focus(&driven), Focus::Files);
    driven.key(Key::Down);
    driven.send(&Event::Text(" ".into()));
    assert_eq!(
        driven.workspace.changes.ticked.get("gone.txt"),
        Some(&false)
    );
    driven.key(Key::End);
    assert_eq!(driven.workspace.changes.files.chosen, 2);
    // All of them, and none.
    driven.run(Command::SelectAll);
    assert!(driven.workspace.changes.ticked.values().all(|own| *own));
    driven.run(Command::SelectAll);
    assert!(driven.workspace.changes.ticked.values().all(|own| !*own));
    for expected in [Focus::Message, Focus::Log, Focus::Files] {
        driven.key(Key::Tab);
        assert_eq!(focus(&driven), expected);
    }
    // What is typed in the list goes nowhere.
    driven.typed("x");
    assert_eq!(driven.workspace.changes.text(), "");
    driven.key(Key::Escape);
    assert_eq!(driven.workspace.keys, Keys::Text);
    assert!(driven.workspace.changes.is_open);
}

#[test]
fn the_message_is_a_text_with_undo_and_a_selection() {
    let Some((_trial, mut driven)) = with_changes("message") else {
        return;
    };
    driven.run(Command::Commit);
    driven.typed("One word");
    driven.run(Command::SelectAll);
    assert!(driven.workspace.has_message_selection() && driven.workspace.has_selection());
    driven.run(Command::Copy);
    assert_eq!(driven.platform.clipboard.as_deref(), Some("One word"));
    driven.typed("x");
    assert_eq!(driven.workspace.changes.text(), "x");
    driven.run(Command::Undo);
    assert_eq!(driven.workspace.changes.text(), "One word");
    // A press puts the cursor there, and a drag selects.
    let islands = islands(&driven);
    let layout = driven.workspace.changes_layout(&islands).expect("a layout");
    let y = layout.message.y + 4.0;
    let x = layout.message.x;
    driven.drag((x + 1.0, y), (x + 3.0 * 8.0, y));
    driven.run(Command::Cut);
    assert_eq!(driven.workspace.changes.text(), " word");
    // Two presses take the word below the pointer, over its last letter as well.
    for clicks in [1, 2] {
        driven.mouse(MouseAction::Press { clicks }, x + 4.8 * 8.0, y);
        driven.mouse(MouseAction::Release, x + 4.8 * 8.0, y);
    }
    driven.run(Command::Cut);
    assert_eq!(driven.workspace.changes.text(), " ");
    assert_eq!(driven.platform.clipboard.as_deref(), Some("word"));
    // A text without the keys takes nothing of it.
    assert!(driven.workspace.tabs.is_empty());
}

/// What an input method composes stands in the message, and not in the text beside
/// it.
#[test]
fn the_message_shows_what_is_composed_in_it() {
    let Some((trial, mut driven)) = with_changes("composing") else {
        return;
    };
    driven.open_path(trial.root().join("a.txt"));
    driven.run(Command::Commit);
    driven.typed("qj");
    driven.key(Key::Left);
    let window = whole_window();
    let before = driven.workspace.frame(&window);
    let composed = crate::composition::Composition::new("\u{65E5}", 0..0, 1);
    assert!(driven.send(&Event::Composition(composed)));
    let frame = driven.workspace.frame(&window);
    let glyphs = glyphs_of(&frame);
    let own: Vec<_> = { glyphs.iter() }
        .filter(|glyph| glyph.character == '\u{65E5}')
        .collect();
    assert_eq!(own.len(), 1);
    let beside = |character: char| {
        let row = |glyph: &&crate::frame::Glyph| glyph.baseline == own[0].baseline;
        let mut row = glyphs.iter().filter(row);
        row.find(|glyph| glyph.character == character)
            .expect("a letter")
            .x
    };
    assert!(beside('q') < own[0].x && own[0].x < beside('j'));
    let caret = frame.active_caret().expect("a cursor");
    assert!(caret.composed.is_some_and(|area| area.x < beside('j')));
    assert_eq!(driven.workspace.changes.text(), "qj");
    driven.send(&Event::Composition(None));
    assert_eq!(driven.workspace.frame(&window), before);
}

#[test]
fn two_clicks_show_a_change_beside_the_last_commit() {
    let Some((trial, mut driven)) = with_changes("compare") else {
        return;
    };
    driven.run(Command::ToggleChanges);
    press(&mut driven, Target::File(0), 2);
    driven.send(&Event::Tick);
    assert_eq!(driven.row(), ["[Changes]"]);
    let page = driven.page().join("\n");
    for text in ["1 difference", "one", "two", "Last commit"] {
        assert!(page.contains(text), "{text}:\n{page}");
    }
    // Another file shows on the same page, one that is gone beside nothing.
    press(&mut driven, Target::File(1), 2);
    driven.send(&Event::Tick);
    assert_eq!(driven.row(), ["[Changes]"]);
    let page = driven.page().join("\n");
    assert!(page.contains("three"), "{page}");
    // A new file opens by itself.
    press(&mut driven, Target::File(2), 2);
    assert_eq!(driven.row(), ["Changes", "[new.txt]"]);
    // F7 goes through all places, also into the next file.
    driven.go_to("Changes");
    driven.key(Key::Up);
    driven.send(&Event::Tick);
    let file = |driven: &Driven| {
        let path = driven.workspace.shown_path().expect("a file");
        path.file_name()
            .expect("a name")
            .to_string_lossy()
            .into_owned()
    };
    assert_eq!(file(&driven), "a.txt");
    driven.run(Command::NextDifference);
    driven.send(&Event::Tick);
    assert_eq!(file(&driven), "gone.txt");
    driven.run(Command::PreviousDifference);
    driven.send(&Event::Tick);
    assert_eq!(file(&driven), "a.txt");
    // Enter brings the place back: the file opens as a tab, which can undo it.
    driven.key(Key::Enter);
    assert_eq!(
        driven.row(),
        ["Changes", "a.txt", "new.txt"].map(|name| {
            if name == "Changes" {
                "[Changes]".to_owned()
            } else {
                name.to_owned()
            }
        })
    );
    driven.go_to("a.txt");
    assert_eq!(driven.whole_text(), "one\ntwo\nthree\n");
    driven.run(Command::Undo);
    assert_eq!(driven.whole_text(), "one\n2\nthree\n");
    let _ = trial;
}

#[test]
fn a_commit_shows_with_its_files_and_what_it_changed() {
    let Some((trial, mut driven)) = with_changes("page") else {
        return;
    };
    trial.commit("Second\n\nThe reasons for it.");
    changes(&mut driven);
    driven.run(Command::ToggleChanges);
    press(&mut driven, Target::Commits(0), 2);
    driven.send(&Event::Tick);
    let id = trial.act(&["rev-parse", "HEAD"]);
    assert_eq!(driven.row(), [format!("[Commit {}]", &id[..7])]);
    let page = driven.page().join("\n");
    for text in [
        "Second",
        "The reasons for it.",
        "A",
        "new.txt",
        "Before",
        "two",
    ] {
        assert!(page.contains(text), "{text}:\n{page}");
    }
    // Nothing of it can come back into a file.
    assert!(!page.contains("Bring Back"));
    driven.key(Key::Enter);
    let text = std::fs::read_to_string(trial.root().join("a.txt"));
    assert_eq!(text.expect("a file"), "one\n2\nthree\n");
    // Another commit takes its place, the first one, before which there was nothing.
    press(&mut driven, Target::Commits(1), 2);
    driven.send(&Event::Tick);
    assert_eq!(driven.workspace.tabs.len(), 1);
    let page = driven.page().join("\n");
    assert!(page.contains("First") && page.contains("b.txt"), "{page}");
}

#[test]
fn changes_are_discarded_after_a_question() {
    let Some((trial, mut driven)) = with_changes("discard") else {
        return;
    };
    driven.run(Command::ToggleChanges);
    driven.platform.cancels = true;
    driven.key(Key::Delete);
    assert_eq!(driven.platform.questions.len(), 1);
    assert_eq!(driven.platform.cares, 1);
    settle(&mut driven);
    assert_eq!(driven.workspace.count_of_changes(), 3);
    driven.platform.cancels = false;
    driven.key(Key::Delete);
    settle(&mut driven);
    let text = std::fs::read_to_string(trial.root().join("a.txt"));
    assert_eq!(text.expect("a file"), "one\ntwo\nthree\n");
    // The file that is gone comes back, and a new one goes into the trash.
    driven.run(Command::DiscardChanges);
    settle(&mut driven);
    assert!(trial.root().join("gone.txt").is_file());
    driven.run(Command::DiscardChanges);
    settle(&mut driven);
    assert_eq!(
        driven.platform.trashed,
        [trial.root().join("src").join("new.txt")]
    );
    let last = driven.platform.questions.last().expect("a question");
    assert_eq!(last.1, "Move to Trash");
    assert_eq!(driven.workspace.count_of_changes(), 0);
}

/// The local history has what a file had before its changes were discarded.
#[test]
fn what_is_discarded_stays_in_the_history() {
    let Some((trial, driven)) = with_changes("kept") else {
        return;
    };
    drop(driven);
    let session = Some(trial.place.join("own/session.toml"));
    let mut windows = started(&trial.place, session, &[trial.root()], Language::English);
    let mut driven = windows.pop().expect("a window");
    driven.platform.environment = environment_for_git(&trial.place);
    driven.platform.real = Some(real_starter());
    settle(&mut driven);
    driven.run(Command::ToggleChanges);
    driven.key(Key::Delete);
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    driven.open_path(trial.root().join("a.txt"));
    assert_eq!(driven.whole_text(), "one\ntwo\nthree\n");
    driven.run(Command::FileHistory);
    for _ in 0..3 {
        driven.send(&Event::Tick);
    }
    let page = driven.page().join("\n");
    assert!(
        page.contains("1 difference") && page.contains('2'),
        "{page}"
    );
}

/// A message of one's own stays when Git has one for a merge.
#[test]
fn a_merge_does_not_take_the_place_of_a_message() {
    let Some((trial, mut driven)) = with_changes("prepared") else {
        return;
    };
    trial.act(&["stash", "--include-untracked"]);
    trial.act(&["switch", "-c", "other"]);
    trial.write("a.txt", "theirs\n");
    trial.commit("Theirs");
    trial.act(&["switch", "main"]);
    trial.write("a.txt", "ours\n");
    trial.commit("Ours");
    changes(&mut driven);
    settle(&mut driven);
    driven.run(Command::Commit);
    driven.typed("Mine");
    assert!(trial.try_to(&["merge", "other"]).is_err());
    changes(&mut driven);
    settle(&mut driven);
    assert_eq!(driven.workspace.state_of_repository(), State::Merge);
    assert_eq!(driven.workspace.changes.text(), "Mine");
}

/// Somebody commits another version of a file that differs all the same.
#[test]
fn the_page_goes_on_to_the_next_commit() {
    let Some((trial, mut driven)) = with_changes("next") else {
        return;
    };
    driven.run(Command::ToggleChanges);
    driven.key(Key::Enter);
    driven.send(&Event::Tick);
    let page = driven.page().join("\n");
    assert!(page.contains("two") && !page.contains("zwei"), "{page}");
    let now = std::fs::read_to_string(trial.root().join("a.txt")).expect("a file");
    trial.write("a.txt", "one\nzwei\nthree\n");
    trial.act(&["commit", "-m", "Second", "--", "a.txt"]);
    trial.write("a.txt", &now);
    changes(&mut driven);
    settle(&mut driven);
    let page = driven.page().join("\n");
    assert!(page.contains("zwei") && !page.contains("two"), "{page}");
}

/// Also one that somebody staged on the command line, with a commit and without one.
#[test]
fn a_new_file_that_is_staged_goes_into_the_trash_as_well() {
    for has_commit in [true, false] {
        let Some(trial) = Trial::new(&format!("view-staged-{has_commit}")) else {
            return;
        };
        if has_commit {
            trial.write("a.txt", "a\n");
            trial.commit("First");
        }
        trial.write("new.txt", "much work\n");
        trial.act(&["add", "new.txt"]);
        let mut driven = window_with(&trial);
        settle(&mut driven);
        driven.run(Command::ToggleChanges);
        driven.key(Key::Delete);
        settle(&mut driven);
        assert_eq!(driven.errors(), [""; 0]);
        assert_eq!(driven.platform.trashed, [trial.root().join("new.txt")]);
        assert_eq!(driven.workspace.count_of_changes(), 0);
        assert!(!trial.act(&["ls-files"]).contains("new.txt"));
    }
}

#[test]
fn a_merge_with_conflicts_is_ended_in_the_view() {
    let Some(trial) = Trial::new("view-merge") else {
        return;
    };
    trial.write("a.txt", "one\n");
    trial.commit("First");
    trial.act(&["switch", "-c", "other"]);
    trial.write("a.txt", "two\n");
    trial.write("b.txt", "two\n");
    trial.commit("Other");
    trial.act(&["switch", "main"]);
    trial.write("a.txt", "three\n");
    trial.commit("Second");
    let mut driven = window_with(&trial);
    driven.run(Command::MergeBranch);
    driven.typed("oth");
    driven.key(Key::Enter);
    settle(&mut driven);
    let errors = driven.errors();
    assert!(
        errors.len() == 1 && errors[0].contains("CONFLICT"),
        "{errors:?}"
    );
    // The view opens and says what goes on, with the message that is prepared.
    let rows = shown(&mut driven);
    assert!(
        rows.contains(&"Merge: 1 file in conflict".to_owned()),
        "{rows:?}"
    );
    assert!(rows.contains(&"a.txt !".to_owned()), "{rows:?}");
    assert!(
        driven
            .workspace
            .changes
            .text()
            .starts_with("Merge branch 'other'")
    );
    // What the merge brings is part of the commit, whatever one presses.
    press(&mut driven, Target::Tick(1), 1);
    assert!(driven.workspace.changes.ticked.is_empty());
    driven.platform.cancels = true;
    press(&mut driven, Target::Commit, 1);
    let (question, _) = driven
        .platform
        .questions
        .last()
        .expect("a question")
        .clone();
    assert!(
        question.contains("a.txt") && !driven.workspace.is_acting(),
        "{question}"
    );
    driven.platform.cancels = false;
    trial.write("a.txt", "both\n");
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(driven.workspace.state_of_repository(), State::Usual);
    assert_eq!(
        trial
            .act(&["rev-list", "--count", "--merges", "HEAD"])
            .trim(),
        "1"
    );
}

#[test]
fn a_merge_can_be_given_up() {
    let Some(trial) = Trial::new("view-abort") else {
        return;
    };
    trial.write("a.txt", "one\n");
    trial.commit("First");
    trial.act(&["switch", "-c", "other"]);
    trial.write("a.txt", "two\n");
    trial.commit("Other");
    trial.act(&["switch", "main"]);
    trial.write("a.txt", "three\n");
    trial.commit("Second");
    assert!(trial.try_to(&["merge", "other"]).is_err());
    let mut driven = window_with(&trial);
    driven.workspace.language = Language::SwissGerman;
    driven.run(Command::ToggleChanges);
    press(&mut driven, Target::Abort, 1);
    settle(&mut driven);
    let (question, action) = driven.platform.questions.last().expect("a question");
    assert!(question.starts_with("Merge abbrechen?") && action == "Abbrechen");
    assert_eq!(driven.platform.cares, 1);
    assert_eq!(driven.workspace.state_of_repository(), State::Usual);
    assert_eq!(driven.workspace.count_of_changes(), 0);
}

#[test]
fn programs_of_the_repository_run_only_once_the_user_agrees() {
    let Some((trial, mut driven)) = with_changes("hooks") else {
        return;
    };
    trial.write(".git/hooks/pre-commit", "#!/bin/sh\necho no way\nexit 1\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let hook = trial.root().join(".git/hooks/pre-commit");
        std::fs::set_permissions(hook, std::fs::Permissions::from_mode(0o755)).expect("a hook");
    }
    changes(&mut driven);
    driven.run(Command::Commit);
    driven.typed("Second");
    driven.platform.cancels = true;
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    let (question, action) = driven.platform.questions.pop().expect("a question");
    assert!(
        question.contains("Hooks in .git/hooks: pre-commit"),
        "{question}"
    );
    assert_eq!(
        (action.as_str(), last(&trial).0.as_str()),
        ("Allow", "First")
    );
    assert_eq!(driven.platform.cares, 1);
    // The hook says no, and the message stays.
    driven.platform.cancels = false;
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    let errors = driven.errors();
    assert!(
        errors.len() == 1 && errors[0].contains("no way"),
        "{errors:?}"
    );
    assert_eq!(driven.workspace.changes.text(), "Second");
    // Nobody is asked twice.
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    assert_eq!(driven.platform.questions.len(), 1);
}

/// What an act can run is found out when it begins: here nobody has looked since it came.
#[test]
fn an_act_goes_on_once_the_user_agrees_to_what_came_meanwhile() {
    let Some((trial, mut driven)) = with_changes("meanwhile") else {
        return;
    };
    driven.run(Command::Commit);
    driven.typed("Second");
    let lines: String = (0..30)
        .map(|number| format!("\ta{number} = !evil\n"))
        .collect();
    let path = trial.root().join(".git/config");
    let config = std::fs::read_to_string(&path).expect("settings") + "[alias]\n" + &lines;
    std::fs::write(&path, config).expect("written");
    driven.platform.cancels = true;
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    let (question, _) = driven.platform.questions.pop().expect("a question");
    assert!(
        question.contains("alias.a23 = !evil") && !question.contains("alias.a24"),
        "{question}"
    );
    assert!(
        question.contains("6 more are not shown here") && question.contains("the folder .git"),
        "{question}"
    );
    assert_eq!(last(&trial).0, "First");
    driven.platform.cancels = false;
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    assert_eq!(driven.platform.questions.len(), 1);
    assert_eq!(last(&trial).0, "Second");
}

#[test]
fn commit_and_push_brings_it_to_the_server() {
    let Some((trial, mut driven)) = with_changes("push") else {
        return;
    };
    trial.act(&["init", "--bare", "../server.git"]);
    trial.act(&["remote", "add", "origin", "../server.git"]);
    changes(&mut driven);
    assert!(driven.run(Command::Push));
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(
        trial.act(&["rev-parse", "origin/main"]),
        trial.act(&["rev-parse", "main"])
    );
    driven.run(Command::Commit);
    driven.typed("Second");
    driven.run(Command::CommitAndPush);
    settle(&mut driven);
    assert_eq!(last(&trial).0, "Second");
    assert_eq!(
        trial.act(&["rev-parse", "origin/main"]),
        trial.act(&["rev-parse", "main"])
    );
}

#[test]
fn a_push_that_the_server_is_ahead_of_pulls_first() {
    let Some((trial, mut driven)) = with_changes("behind") else {
        return;
    };
    trial.act(&["init", "--bare", "../server.git"]);
    trial.act(&["remote", "add", "origin", "../server.git"]);
    trial.act(&["stash", "--include-untracked"]);
    trial.write("c.txt", "from elsewhere\n");
    trial.commit("Elsewhere");
    trial.act(&["push", "--set-upstream", "origin", "main"]);
    trial.act(&["reset", "--hard", "HEAD~1"]);
    trial.write("d.txt", "here\n");
    trial.commit("Here");
    trial.act(&["update-ref", "refs/remotes/origin/main", "HEAD~1"]);
    changes(&mut driven);
    driven.run(Command::Push);
    settle(&mut driven);
    let (question, action) = driven.platform.questions.last().expect("a question");
    assert!(question.contains("has newer commits"), "{question}");
    assert_eq!(action, "Pull and Push");
    assert_eq!(driven.errors(), [""; 0]);
    assert!(trial.root().join("c.txt").is_file());
    assert_eq!(
        trial.act(&["rev-parse", "origin/main"]),
        trial.act(&["rev-parse", "main"])
    );
}

#[test]
fn without_a_server_push_asks_for_its_address() {
    let Some((trial, mut driven)) = with_changes("address") else {
        return;
    };
    trial.act(&["init", "--bare", "../server.git"]);
    driven.run(Command::Push);
    settle(&mut driven);
    assert!(driven.workspace.dialog.is_some());
    let address = trial.place.join("server.git");
    driven.typed(&address.to_string_lossy());
    driven.key(Key::Enter);
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(
        trial.act(&["rev-parse", "origin/main"]),
        trial.act(&["rev-parse", "main"])
    );
}

/// Their days are those of the user, although the view of the changes has not been
/// open yet.
#[test]
fn the_branches_go_by_the_clock_of_the_user() {
    let Some((_trial, mut driven)) = with_changes("branches-clock") else {
        return;
    };
    assert_eq!(driven.workspace.changes.ahead(), 0);
    driven.run(Command::Branches);
    assert_eq!(driven.workspace.changes.ahead(), 3600);
}

#[test]
fn branches_are_switched_made_renamed_and_deleted_by_their_names() {
    let Some((trial, mut driven)) = with_changes("branches") else {
        return;
    };
    trial.commit("Second");
    trial.act(&["branch", "feature/a", "HEAD~1"]);
    changes(&mut driven);
    let branch = |driven: &Driven| driven.workspace.branch_text().expect("a branch");
    driven.run(Command::Branches);
    let listed = driven.workspace.frame(&whole_window()).overlay.glyphs;
    let rows = rows_of(listed.iter()).join("\n");
    assert!(
        rows.contains("feature/a") && rows.contains("current"),
        "{rows}"
    );
    driven.typed("feat");
    driven.key(Key::Enter);
    settle(&mut driven);
    assert_eq!(branch(&driven), "feature/a");
    assert!(!trial.root().join("src/new.txt").exists());
    // A name that there is none of begins one.
    driven.run(Command::Branches);
    driven.typed("fix/b");
    driven.key(Key::Enter);
    settle(&mut driven);
    assert_eq!(branch(&driven), "fix/b");
    driven.run(Command::RenameBranch);
    driven.typed("fix/c");
    driven.key(Key::Enter);
    settle(&mut driven);
    assert_eq!(branch(&driven), "fix/c");
    // One that is no name does nothing, and the box stays.
    driven.run(Command::NewBranch);
    driven.typed("a..b");
    driven.key(Key::Enter);
    assert!(driven.workspace.lists_branches());
    driven.key(Key::Escape);
    // The one that is checked out cannot be merged into itself.
    driven.run(Command::MergeBranch);
    let listed = driven.workspace.frame(&whole_window()).overlay.glyphs;
    let rows = rows_of(listed.iter()).join("\n");
    assert!(rows.contains("main") && !rows.contains("fix/c"), "{rows}");
    driven.key(Key::Escape);
    // Nor can it be deleted, and one with commits of its own only after a question.
    driven.run(Command::DeleteBranch);
    driven.typed("fix/c");
    driven.key(Key::Enter);
    assert!(driven.workspace.lists_branches());
    driven.key(Key::Escape);
    driven.run(Command::DeleteBranch);
    driven.typed("main");
    driven.key(Key::Enter);
    settle(&mut driven);
    let (question, action) = driven.platform.questions.last().expect("a question");
    assert!(
        question.contains("is not fully merged") && action == "Delete",
        "{question}"
    );
    assert_eq!(driven.platform.cares, 1);
    let left = trial.act(&["for-each-ref", "--format=%(refname:short)", "refs/heads"]);
    assert_eq!(left.lines().collect::<Vec<_>>(), ["feature/a", "fix/c"]);
    assert_eq!(driven.errors(), [""; 0]);
}

/// The list shows at once what was known of the branches, and there can be more of them once
/// they are read again. The chosen one stays the chosen one.
#[test]
fn the_chosen_branch_stays_chosen_when_the_list_is_read_again() {
    let Some((trial, mut driven)) = with_changes("chosen") else {
        return;
    };
    for name in ["one", "two"] {
        trial.act(&["branch", name]);
    }
    driven.run(Command::DeleteBranch);
    settle(&mut driven);
    driven.key(Key::Escape);
    driven.platform.held = Some(Vec::new());
    driven.run(Command::DeleteBranch);
    driven.key(Key::Down);
    trial.act(&["branch", "another"]);
    for task in driven.platform.held.take().expect("the reading") {
        driven.platform.background.extend(task());
    }
    driven.send(&Event::Tick);
    driven.key(Key::Enter);
    settle(&mut driven);
    let left = trial.act(&["for-each-ref", "--format=%(refname:short)", "refs/heads"]);
    assert_eq!(left.lines().collect::<Vec<_>>(), ["another", "main", "one"]);
}

#[test]
fn the_pages_of_the_server_open_in_the_browser() {
    let Some((trial, mut driven)) = with_changes("server") else {
        return;
    };
    trial.act(&["init", "--bare", "../server.git"]);
    trial.act(&["remote", "add", "origin", "../server.git"]);
    trial.act(&["push", "--set-upstream", "origin", "main"]);
    // From here on the address is one of GitHub.
    trial.act(&["remote", "set-url", "origin", "git@github.com:a/tides.git"]);
    changes(&mut driven);
    driven.run(Command::Branches);
    driven.key(Key::Escape);
    driven.open_path(trial.root().join("a.txt"));
    driven.select("2\nthree");
    driven.run(Command::OpenOnServer);
    driven.run(Command::NewRequest);
    assert_eq!(
        driven.platform.addresses,
        [
            "https://github.com/a/tides/blob/main/a.txt#L2-L3",
            "https://github.com/a/tides/compare/main?expand=1"
        ]
    );
    driven.run(Command::ToggleChanges);
    press(&mut driven, Target::Commits(0), 1);
    driven.run(Command::OpenOnServer);
    let id = trial.act(&["rev-parse", "HEAD"]);
    let page = format!("https://github.com/a/tides/commit/{}", id.trim());
    assert_eq!(driven.platform.addresses.last(), Some(&page));
}

#[test]
fn a_folder_without_a_repository_can_get_one() {
    let Some(trial) = Trial::new("view-none") else {
        return;
    };
    let folder = trial.place.join("plain");
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::write(folder.join("a.txt"), "a\n").expect("a file");
    let mut driven = window_with(&trial);
    driven.workspace.open_folder(&folder);
    driven.send(&Event::Tick);
    driven.run(Command::ToggleChanges);
    let rows = shown(&mut driven).join("\n");
    assert!(rows.contains("not part of a Git"), "{rows}");
    press(&mut driven, Target::Create, 1);
    settle(&mut driven);
    assert_eq!(driven.workspace.branch_text().as_deref(), Some("main"));
    let rows = shown(&mut driven);
    assert!(rows.contains(&"a.txt N".to_owned()), "{rows:?}");
    assert!(rows.contains(&"No commits yet".to_owned()), "{rows:?}");
    driven.run(Command::Commit);
    driven.typed("First");
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    assert!(shown(&mut driven).contains(&"just nowFirst".to_owned()));
}

/// Fills in the dialog for a clone of `address` into the new folder `folder`, and presses
/// Enter.
fn begin_clone(driven: &mut Driven, address: &str, folder: &Path) {
    driven.run(Command::Clone);
    driven.typed(address);
    driven.key(Key::Tab);
    driven.run(Command::SelectAll);
    driven.typed(&folder.to_string_lossy());
    driven.key(Key::Enter);
}

#[test]
fn a_clone_opens_in_a_window_of_its_own() {
    let Some((trial, mut driven)) = with_changes("clone") else {
        return;
    };
    // The folder around it is new as well.
    let into = trial.place.join("into");
    let address = trial.root().to_string_lossy().into_owned();
    begin_clone(&mut driven, &address, &into.join("work"));
    for _ in 0..5 {
        driven.send(&Event::Tick);
    }
    assert_eq!(driven.errors(), [""; 0]);
    assert!(into.join("work").join("b.txt").is_file());
    assert_eq!(driven.platform.windows.len(), 1);
}

#[test]
fn a_computer_without_git_says_so() {
    let Some((trial, mut driven)) = with_changes("missing") else {
        return;
    };
    driven.platform.environment = crate::programs::Environment::default();
    driven.workspace.versions = super::super::repository::Versions::default();
    driven.send(&Event::Tick);
    driven.run(Command::ToggleChanges);
    let rows = shown(&mut driven).join("\n");
    assert!(rows.contains("Git was not found"), "{rows}");
    assert!(!driven.workspace.can_run(Command::Push));
    // A button leads to what installs it, or to the page where it is.
    press(&mut driven, Target::Install, 1);
    let info = driven.platform.infos.pop().expect("a box");
    assert!(
        info.starts_with("Git was not found") && info.contains("https://git-scm.com/downloads"),
        "{info}"
    );
    // A new repository and a clone say the same.
    let into = trial.place.join("into");
    begin_clone(&mut driven, "https://example.org/a/tides.git", &into);
    driven.send(&Event::Tick);
    assert_eq!(driven.platform.infos.len(), 1);
    assert_eq!(driven.errors(), [""; 0]);
    // Once it is installed, the next press finds it.
    settle(&mut driven);
    driven.platform.environment = environment_for_git(&trial.place);
    settle(&mut driven);
    assert_eq!(driven.workspace.branch_text(), None);
    driven.click(400.0, 400.0);
    settle(&mut driven);
    assert_eq!(driven.workspace.branch_text().as_deref(), Some("main"));
}

#[test]
fn a_clone_that_lacks_a_sign_in_goes_into_the_terminal() {
    let Some((trial, mut driven)) = with_changes("sign-in") else {
        return;
    };
    // What ssh says is played, so that nothing is asked of a server.
    let ssh = "f() { echo 'a@b: Permission denied (publickey).' >&2; exit 255; }; f";
    let own = ("GIT_SSH_COMMAND".to_owned(), ssh.to_owned());
    driven.platform.environment.variables.push(own);
    let into = trial.place.join("into");
    let address = "git@example.org:a/tides.git";
    begin_clone(&mut driven, address, &into.join("tides"));
    for _ in 0..5 {
        driven.send(&Event::Tick);
    }
    let (question, action) = driven.platform.questions.pop().expect("a question");
    assert!(
        question.contains("\n\nClone failed\n\n") && question.contains("Permission denied"),
        "{question}"
    );
    assert_eq!(action, "Insert into Terminal");
    let shell = driven.platform.programs.last_mut().expect("a terminal");
    assert_eq!(shell.folder, Some(into));
    let typed = shell.exchange("");
    assert!(
        typed.starts_with("git clone -- git@example.org:a/tides.git tides"),
        "{typed}"
    );
}

#[test]
fn a_clone_that_goes_on_can_be_stopped() {
    let Some((trial, mut driven)) = with_changes("stop") else {
        return;
    };
    let into = trial.place.join("into");
    driven.platform.held = Some(Vec::new());
    let address = trial.root().to_string_lossy().into_owned();
    begin_clone(&mut driven, &address, &into.join("work"));
    // The window looks from time to time how far it is, and no other one begins.
    let text = driven.workspace.branch_text().expect("a text");
    assert!(text.starts_with("Cloning work"), "{text}");
    assert!(
        driven
            .platform
            .wake
            .is_some_and(|wait| wait.as_millis() <= 150)
    );
    assert!(!driven.workspace.can_run(Command::Clone));
    // The place of the branch asks whether it is to be stopped.
    driven.platform.cancels = true;
    driven.run(Command::Branches);
    let (question, action) = driven.platform.questions.pop().expect("a question");
    assert_eq!(
        (question.as_str(), action.as_str()),
        ("Stop \u{201C}Clone\u{201D}?", "Stop")
    );
    assert!(driven.workspace.is_cloning());
    driven.platform.cancels = false;
    driven.run(Command::Branches);
    for task in driven.platform.held.take().expect("the tasks") {
        if let Some(event) = task() {
            driven.send(&event);
        }
    }
    driven.send(&Event::Tick);
    assert!(!driven.workspace.is_cloning());
    assert_eq!(driven.errors(), [""; 0]);
    assert!(!into.join("work").exists() && driven.platform.windows.is_empty());
}

#[test]
fn the_message_that_is_not_committed_yet_stays_in_the_session() {
    let Some((trial, mut driven)) = with_changes("draft") else {
        return;
    };
    driven.run(Command::Commit);
    driven.typed("Half a");
    driven.key(Key::Enter);
    driven.typed("message");
    let record = driven.workspace.record(&driven.platform);
    assert_eq!(record.message, "Half a\nmessage");
    // The message of the last commit is none of one's own.
    driven.run(Command::AmendCommit);
    assert_eq!(driven.workspace.changes.text(), "First");
    let record = driven.workspace.record(&driven.platform);
    assert_eq!(record.message, "Half a\nmessage");
    let again = {
        let editor = std::rc::Rc::clone(&driven.workspace.editor);
        Workspace::restore(&editor, &record, &Reach::default())
    };
    let mut driven = Driven::of(again);
    driven.platform.environment = environment_for_git(&trial.place);
    driven.platform.real = Some(real_starter());
    driven.send(&Event::Tick);
    assert_eq!(driven.workspace.changes.text(), "Half a\nmessage");
}

/// The settings can switch all of it off.
#[test]
fn without_git_in_the_settings_nothing_of_it_shows() {
    let Some((trial, driven)) = with_changes("off") else {
        return;
    };
    drop(driven);
    let root = trial.root();
    let mut windows = started(&trial.place, None, &[root], Language::English);
    let mut driven = windows.pop().expect("a window");
    driven.platform.environment = environment_for_git(&trial.place);
    driven.platform.real = Some(real_starter());
    driven.send(&Event::Tick);
    driven.run(Command::Commit);
    assert_eq!(driven.workspace.branch_text().as_deref(), Some("main"));
    let window = Viewport {
        chrome: crate::frame::Chrome::islands(1.0, 42.0),
        ..whole_window()
    };
    let has_button = |driven: &Driven| {
        let islands = driven.workspace.islands(&window);
        let mut points = (0..200_u8).map(|y| (-20.0, f32::from(y)));
        points.any(|(x, y)| {
            let button = driven.workspace.rail_button_at(x, y, &islands);
            button == Some(crate::workspace::rail::Button::Changes)
        })
    };
    assert!(has_button(&driven));
    driven.others_write(&trial.place, "git = false\n");
    driven.send(&Event::Tick);
    // The files are back in the place of the view.
    assert!(!driven.workspace.changes.is_open && driven.workspace.keys == Keys::Text);
    assert!(shown(&mut driven).iter().any(|row| row == "a.txt"));
    assert_eq!(driven.workspace.branch_text(), None);
    assert_eq!(driven.workspace.count_of_changes(), 0);
    assert!(!has_button(&driven));
    for command in [
        Command::Commit,
        Command::ToggleChanges,
        Command::Clone,
        Command::CreateRepository,
        Command::Push,
    ] {
        assert!(!driven.workspace.can_run(command), "{command:?}");
        driven.run(command);
    }
    assert!(!driven.workspace.changes.is_open && !driven.workspace.lists_branches());
    assert!(driven.workspace.repository_watches().is_empty());
    driven.others_write(&trial.place, "git = true\n");
    settle(&mut driven);
    assert_eq!(driven.workspace.branch_text().as_deref(), Some("main"));
}

#[test]
fn more_commits_come_when_the_list_is_scrolled() {
    let Some((trial, mut driven)) = with_changes("log") else {
        return;
    };
    for number in 0..10 {
        trial.act(&["commit", "--allow-empty", "-m", &format!("Commit {number}")]);
    }
    changes(&mut driven);
    driven.run(Command::ToggleChanges);
    // As many as show are there, and the rest follows with the scrolling.
    for _ in 0..4 {
        driven.send(&Event::Tick);
    }
    let read = driven.workspace.changes.log.commits.len();
    assert_eq!(read, 11);
    assert_eq!(driven.workspace.changes.log.commits[10].subject, "First");
}

#[test]
fn the_menu_of_a_row_is_about_that_row() {
    let Some((_trial, mut driven)) = with_changes("menu") else {
        return;
    };
    driven.run(Command::ToggleChanges);
    let islands = islands(&driven);
    let layout = driven.workspace.changes_layout(&islands).expect("a layout");
    let names = |driven: &mut Driven, y: f32| {
        let (left, top) = super::super::origin(&whole_window());
        let at = (layout.files.x + 60.0 + left, y + top);
        driven.send(&Event::ContextMenu(Some(at)));
        let (entries, _) = driven.platform.menus.pop().expect("a menu");
        let name = |entry: &MenuEntry| match entry {
            MenuEntry::Command { name, .. } => Some(name.clone()),
            _ => None,
        };
        entries.iter().filter_map(name).collect::<Vec<_>>()
    };
    let of_file = names(&mut driven, layout.files.y + layout.row * 1.5);
    assert_eq!(driven.workspace.changes.files.chosen, 1);
    assert_eq!(of_file[0], "Compare with Last Commit");
    let of_message = names(&mut driven, layout.message.y + 4.0);
    assert_eq!(of_message, ["Cut", "Copy", "Paste", "Select All"]);
    let of_commit = names(&mut driven, layout.log.y + 4.0);
    assert_eq!(of_commit[0], "Show Commit");
}

/// The list at the left and the page beside it are about one file, whichever of them
/// goes to another one.
#[test]
fn the_list_and_the_page_go_together() {
    let Some((_trial, mut driven)) = with_changes("together") else {
        return;
    };
    driven.run(Command::ToggleChanges);
    driven.key(Key::Enter);
    driven.send(&Event::Tick);
    let shown = |driven: &Driven| {
        let on_page = driven.workspace.change_on_page().expect("a page");
        let index = driven.workspace.changes.files.chosen;
        let in_list = driven.workspace.changed_files()[index].path.clone();
        assert_eq!(on_page, in_list);
        on_page
    };
    assert_eq!(shown(&driven), "a.txt");
    // The page has the keys now, and its Down goes to the next file.
    driven.key(Key::Down);
    driven.send(&Event::Tick);
    assert_eq!(shown(&driven), "gone.txt");
    driven.run(Command::Commit);
    driven.key(Key::Tab);
    driven.key(Key::Tab);
    driven.key(Key::Home);
    driven.send(&Event::Tick);
    assert_eq!(shown(&driven), "a.txt");
    let page = driven.page().join("\n");
    assert!(
        page.contains("two") && page.contains("Last commit"),
        "{page}"
    );
    // The page has the list itself where the view does not show it.
    assert!(!page.contains("gone.txt"), "{page}");
    driven.run(Command::ToggleChanges);
    let page = driven.page().join("\n");
    assert!(page.contains("gone.txt"), "{page}");
}

#[test]
fn the_button_says_how_many_files_differ() {
    let Some((trial, mut driven)) = with_changes("count") else {
        return;
    };
    let window = Viewport {
        chrome: crate::frame::Chrome::islands(1.0, 42.0),
        ..whole_window()
    };
    let number = |driven: &mut Driven| {
        let frame = driven.workspace.frame(&window);
        let glyphs = glyphs_of(&frame);
        let own = glyphs
            .iter()
            .filter(|glyph| glyph.x < 46.0 && (42.0..780.0).contains(&glyph.baseline));
        rows_of(own).concat()
    };
    assert_eq!(number(&mut driven), "3");
    driven.run(Command::ToggleChanges);
    assert_eq!(number(&mut driven), "3");
    for index in 0..120 {
        trial.write(&format!("many/{index}.txt"), "");
    }
    changes(&mut driven);
    assert_eq!(number(&mut driven), "99+");
    trial.commit("All of them");
    changes(&mut driven);
    assert_eq!(number(&mut driven), "");
}

/// No button lies over another one or over a row, however wide the view is.
#[test]
fn the_parts_have_room_in_a_narrow_view() {
    let Some((trial, mut driven)) = with_changes("narrow") else {
        return;
    };
    trial.act(&["stash", "--include-untracked"]);
    trial.act(&["switch", "-c", "other"]);
    trial.write("a.txt", "theirs\n");
    trial.commit("Theirs");
    trial.act(&["switch", "main"]);
    trial.write("a.txt", "ours\n");
    trial.commit("Ours");
    assert!(trial.try_to(&["merge", "other"]).is_err());
    changes(&mut driven);
    settle(&mut driven);
    driven.run(Command::Commit);
    let mut stacked = Vec::new();
    for width in [130, 180, 230, 280, 420] {
        driven.workspace.sizes.tree = Some(width);
        let islands = islands(&driven);
        let layout = driven.workspace.changes_layout(&islands).expect("a view");
        let buttons = driven.workspace.changes_buttons(&layout, &islands);
        let mut areas: Vec<Rect> = buttons.iter().map(|(area, ..)| *area).collect();
        areas.extend([layout.files, layout.field, layout.log_head]);
        for (index, one) in areas.iter().enumerate() {
            assert!(one.width > 0.0 && one.height > 0.0, "{width}: {one:?}");
            for other in &areas[..index] {
                let is_apart = one.x >= other.x + other.width
                    || other.x >= one.x + one.width
                    || one.y >= other.y + other.height
                    || other.y >= one.y + one.height;
                assert!(is_apart, "{width}: {one:?} {other:?}");
            }
        }
        let place = |wanted: Target| {
            let own = buttons.iter().find(|(_, _, target, _)| *target == wanted);
            own.expect("a button").0
        };
        let (commit, push) = (place(Target::Commit), place(Target::CommitAndPush));
        stacked.push(push.y > commit.y);
        // The one that ends the merge has room above the files.
        let abort = place(Target::Abort);
        assert!(abort.y + abort.height < layout.files.y);
        press(&mut driven, Target::File(0), 1);
    }
    assert_eq!(stacked, [true, true, false, false, false]);
}

/// Hands on what the tasks that a test holds back find out.
fn release(driven: &mut Driven) {
    for task in driven.platform.held.take().unwrap_or_default() {
        if let Some(event) = task() {
            driven.send(&event);
        }
    }
}

/// A repository whose configuration can have Git run something is read only once the user
/// agrees.
#[test]
fn a_repository_that_can_run_programs_waits_for_the_word_of_the_user() {
    let Some((trial, mut driven)) = with_changes("trust") else {
        return;
    };
    trial.act(&["config", "filter.a.clean", "cat"]);
    changes(&mut driven);
    settle(&mut driven);
    assert_eq!(
        driven.workspace.branch_text().as_deref(),
        Some("Git: permission required")
    );
    assert_eq!(driven.workspace.count_of_changes(), 0);
    driven.run(Command::ToggleChanges);
    let rows = shown(&mut driven).join(" ");
    assert!(rows.contains("can make Git run programs"), "{rows}");
    assert!(driven.platform.questions.is_empty());
    driven.platform.cancels = true;
    press(&mut driven, Target::Trust, 1);
    let (question, action) = driven.platform.questions.pop().expect("a question");
    assert!(question.contains("filter.a.clean = cat"), "{question}");
    assert_eq!(action, "Allow");
    settle(&mut driven);
    assert_eq!(driven.workspace.count_of_changes(), 0);
    // The place of the branch asks as well.
    driven.platform.cancels = false;
    assert!(driven.workspace.can_run(Command::Branches));
    driven.run(Command::Branches);
    settle(&mut driven);
    assert_eq!(driven.workspace.branch_text().as_deref(), Some("main"));
    assert_eq!(driven.workspace.count_of_changes(), 3);
    // One word is enough for all that it names, and another program needs another one.
    driven.platform.questions.clear();
    driven.run(Command::Commit);
    driven.typed("Second");
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    assert_eq!(last(&trial).0, "Second");
    assert!(driven.platform.questions.is_empty());
    trial.act(&["config", "filter.b.clean", "cat"]);
    changes(&mut driven);
    settle(&mut driven);
    assert!(driven.workspace.needs_trust());
}

/// Nobody has pushed the branch yet, and nobody has opened the box of the branches.
#[test]
fn commit_and_push_brings_a_new_branch_to_the_server() {
    let Some((trial, mut driven)) = with_changes("push-new") else {
        return;
    };
    trial.act(&["init", "--bare", "../server.git"]);
    trial.act(&["remote", "add", "origin", "../server.git"]);
    trial.act(&["switch", "-c", "feature/a"]);
    changes(&mut driven);
    settle(&mut driven);
    // The pages of a server are known at once as well; this one has none.
    assert!(!driven.workspace.can_run(Command::OpenOnServer));
    driven.run(Command::Commit);
    driven.typed("Second");
    press(&mut driven, Target::CommitAndPush, 1);
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    let there = trial.act(&["ls-remote", "origin"]);
    assert!(there.contains("refs/heads/feature/a"), "{there}");
}

#[test]
fn commit_and_push_without_a_server_asks_for_its_address_afterwards() {
    let Some((trial, mut driven)) = with_changes("push-none") else {
        return;
    };
    driven.run(Command::Commit);
    driven.typed("Second");
    press(&mut driven, Target::CommitAndPush, 1);
    settle(&mut driven);
    assert_eq!(last(&trial).0, "Second");
    assert!(driven.workspace.dialog.is_some());
}

/// A folder can hold several repositories, and the window shows that of the active file.
#[test]
fn what_goes_on_belongs_to_the_repository_in_which_it_began() {
    let Some((trial, mut driven)) = with_changes("two") else {
        return;
    };
    trial.act(&["init", "--bare", "../server.git"]);
    trial.act(&["remote", "add", "origin", "../server.git"]);
    trial.act(&["init", "../other"]);
    let other = trial.place.join("other");
    std::fs::write(other.join("o.txt"), "o\n").expect("a file");
    driven.workspace.open_folder(&trial.place.0);
    driven.open_path(trial.root().join("b.txt"));
    settle(&mut driven);
    driven.run(Command::Commit);
    driven.typed("Second");
    driven.platform.held = Some(Vec::new());
    press(&mut driven, Target::CommitAndPush, 1);
    assert!(driven.workspace.is_acting());
    // Meanwhile the user goes to a file of the other one, whose message is its own.
    let held = driven.platform.held.take();
    driven.open_path(other.join("o.txt"));
    driven.workspace.versions.has_rested();
    driven.send(&Event::Tick);
    driven.send(&Event::Tick);
    assert_eq!(driven.workspace.changes.text(), "");
    driven.run(Command::Commit);
    driven.typed("Another");
    driven.platform.held = held;
    release(&mut driven);
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(last(&trial).0, "Second");
    let there = trial.act(&["ls-remote", "origin"]);
    assert!(there.contains("refs/heads/main"), "{there}");
    assert!(!other.join(".git/refs/heads/main").exists());
    // Each has its message, and that of the commit is gone.
    assert_eq!(driven.workspace.changes.text(), "Another");
    driven.go_to("b.txt");
    settle(&mut driven);
    assert_eq!(driven.workspace.changes.text(), "");
    driven.go_to("o.txt");
    settle(&mut driven);
    assert_eq!(driven.workspace.changes.text(), "Another");
}

/// What was changed before a merge is no part of it, unless the user says so.
#[test]
fn a_merge_leaves_the_changes_from_before_it_alone() {
    let Some((trial, mut driven)) = with_changes("merge-own") else {
        return;
    };
    trial.act(&["stash", "--include-untracked"]);
    trial.act(&["switch", "-c", "other"]);
    trial.write("a.txt", "theirs\n");
    trial.commit("Theirs");
    trial.act(&["switch", "main"]);
    trial.write("a.txt", "ours\n");
    trial.commit("Ours");
    trial.write("b.txt", "my own work\n");
    trial.write("new.txt", "and more\n");
    assert!(trial.try_to(&["merge", "other"]).is_err());
    changes(&mut driven);
    settle(&mut driven);
    trial.write("a.txt", "both\n");
    changes(&mut driven);
    settle(&mut driven);
    driven.run(Command::Commit);
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(driven.workspace.state_of_repository(), State::Usual);
    let merged = trial.act(&["show", "HEAD:b.txt"]);
    assert_eq!(merged, "one\ntwo\nthree\n");
    assert!(trial.try_to(&["show", "HEAD:new.txt"]).is_err());
    let text = std::fs::read_to_string(trial.root().join("b.txt"));
    assert_eq!(text.expect("a file"), "my own work\n");
}

/// Changes that come back out of the stash can be in conflict without a merge.
#[test]
fn a_file_in_conflict_is_committed_only_with_the_word_of_the_user() {
    let Some((trial, mut driven)) = with_changes("stash") else {
        return;
    };
    trial.act(&["stash"]);
    trial.write("a.txt", "one\nzwei\nthree\n");
    trial.act(&["commit", "-am", "Second"]);
    assert!(trial.try_to(&["stash", "pop"]).is_err());
    changes(&mut driven);
    settle(&mut driven);
    assert_eq!(driven.workspace.state_of_repository(), State::Usual);
    driven.run(Command::Commit);
    driven.typed("Third");
    driven.platform.cancels = true;
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    let (question, _) = driven.platform.questions.pop().expect("a question");
    assert!(
        question.contains("still contain conflicts") && question.contains("a.txt"),
        "{question}"
    );
    assert_eq!(last(&trial).0, "Second");
    // Without the marks of Git somebody has resolved it.
    trial.write("a.txt", "one\n2 zwei\nthree\n");
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    assert_eq!(last(&trial).0, "Third");
    assert!(driven.platform.questions.is_empty());
}

/// The file in its place would be read to look for the marks, and it can be a link to
/// another computer. This one leads back to a file with marks.
#[test]
#[cfg(windows)]
fn a_link_in_the_place_of_a_file_in_conflict_is_not_followed() {
    let Some((trial, mut driven)) = with_changes("conflict-away") else {
        return;
    };
    trial.act(&["stash"]);
    trial.write("a.txt", "one\nzwei\nthree\n");
    trial.act(&["commit", "-am", "Second"]);
    assert!(trial.try_to(&["stash", "pop"]).is_err());
    let marks = std::fs::read(trial.root().join("a.txt")).expect("a text");
    trial.place.write("home/a.txt", marks);
    std::fs::remove_file(trial.root().join("a.txt")).expect("it goes");
    if !trial.place.link_away("work/a.txt", "home/a.txt") {
        return;
    }
    changes(&mut driven);
    settle(&mut driven);
    driven.run(Command::Commit);
    driven.typed("Third");
    driven.platform.cancels = true;
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    assert_eq!(driven.platform.questions, []);
}

/// A pull can put a link to another computer in the place of a folder. This one leads back
/// to a folder with a file of the same name, whose text shows nowhere.
#[test]
#[cfg(windows)]
fn the_changes_show_nothing_from_behind_a_link_to_another_computer() {
    let Some((trial, mut driven)) = with_changes("page-away") else {
        return;
    };
    trial.write("sub/a.txt", "one\n");
    trial.commit("Second");
    trial.place.write("home/a.txt", "far\n");
    std::fs::remove_dir_all(trial.root().join("sub")).expect("it goes");
    if !trial.place.link_away("work/sub", "home") {
        return;
    }
    changes(&mut driven);
    settle(&mut driven);
    driven.run(Command::ToggleChanges);
    let place = |driven: &Driven| {
        let mut files = driven.workspace.changed_files().iter();
        files.position(|change| change.path == "sub/a.txt")
    };
    // `git` would go there, so nobody asks it before the user agrees.
    assert_eq!(place(&driven), None);
    driven.platform.cancels = true;
    press(&mut driven, Target::Trust, 1);
    settle(&mut driven);
    let questions = std::mem::take(&mut driven.platform.questions);
    let [(question, action)] = &questions[..] else {
        panic!("{questions:?}");
    };
    let far = trial.place.away("home");
    let shown = question.lines().find_map(|line| line.strip_prefix("sub: "));
    // A long one lacks its middle.
    let is_it = shown.is_some_and(|shown| match shown.split_once(" … ") {
        Some((start, end)) => far.starts_with(start) && far.ends_with(end),
        None => shown == far,
    });
    assert!(is_it && action == "Allow", "{question}");
    assert_eq!(place(&driven), None);
    driven.platform.cancels = false;
    press(&mut driven, Target::Trust, 1);
    settle(&mut driven);
    // The editor itself does not go there even now.
    let index = place(&driven).expect("a file that is gone");
    press(&mut driven, Target::File(index), 2);
    settle(&mut driven);
    let page = driven.page().join("\n");
    assert!(page.contains("one") && !page.contains("far"), "{page}");
}

/// What a link in the place of a file leads to is none of the user's texts, and the local
/// history does not get it.
#[test]
#[cfg(windows)]
fn what_a_link_to_another_computer_leads_to_does_not_go_into_the_history() {
    let Some((trial, driven)) = with_changes("history-away") else {
        return;
    };
    drop(driven);
    trial.place.write("home/a.txt", "far\n");
    std::fs::remove_file(trial.root().join("a.txt")).expect("it goes");
    if !trial.place.link_away("work/a.txt", "home/a.txt") {
        return;
    }
    let session = Some(trial.place.join("own/session.toml"));
    let mut windows = started(&trial.place, session, &[trial.root()], Language::English);
    let mut driven = windows.pop().expect("a window");
    driven.platform.environment = environment_for_git(&trial.place);
    driven.platform.real = Some(real_starter());
    settle(&mut driven);
    driven.run(Command::ToggleChanges);
    let chosen = driven.workspace.chosen_change().expect("a change");
    assert!(chosen.ends_with("a.txt"), "{chosen:?}");
    driven.key(Key::Delete);
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    let file = trial.root().join("a.txt");
    let text = std::fs::read_to_string(&file).expect("a text");
    assert_eq!(text, "one\ntwo\nthree\n");
    let states = driven.workspace.editor.borrow().chronicle.states(&file);
    assert_eq!(states.len(), 0);
}

/// Git puts no marks into a file that only one side still has, so its text says nothing.
#[test]
fn a_file_that_one_side_deleted_is_committed_only_with_the_word_of_the_user() {
    let Some((trial, mut driven)) = with_changes("one-sided") else {
        return;
    };
    trial.act(&["stash"]);
    trial.act(&["rm", "a.txt"]);
    trial.act(&["commit", "-m", "Second"]);
    assert!(trial.try_to(&["stash", "pop"]).is_err());
    changes(&mut driven);
    settle(&mut driven);
    driven.run(Command::Commit);
    driven.typed("Third");
    driven.platform.cancels = true;
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    let (question, _) = driven.platform.questions.pop().expect("a question");
    assert!(
        question.contains("still contain conflicts") && question.contains("a.txt"),
        "{question}"
    );
    assert_eq!(last(&trial).0, "Second");
    driven.platform.cancels = false;
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    assert_eq!(last(&trial).0, "Third");
}

#[test]
fn a_file_taken_out_of_the_index_goes_only_with_all_that_is_staged() {
    let Some((trial, mut driven)) = with_changes("index") else {
        return;
    };
    trial.commit("Second");
    trial.act(&["rm", "--cached", "b.txt"]);
    trial.write(".gitignore", "b.txt\n");
    trial.write("a.txt", "staged\n");
    trial.act(&["add", "a.txt"]);
    changes(&mut driven);
    settle(&mut driven);
    driven.run(Command::Commit);
    driven.typed("Third");
    // The first file is .gitignore, the second one a.txt.
    press(&mut driven, Target::Tick(1), 1);
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    let errors = driven.errors();
    assert!(
        errors.len() == 1 && errors[0].contains("a.txt is staged as well"),
        "{errors:?}"
    );
    press(&mut driven, Target::Tick(1), 1);
    press(&mut driven, Target::Commit, 1);
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(last(&trial).1, [".gitignore", "a.txt", "b.txt"]);
    assert!(trial.root().join("b.txt").exists());
}

/// Whoever changes a commit that the server has already is asked first.
#[test]
fn a_commit_that_is_on_the_server_is_changed_only_after_a_question() {
    let Some((trial, mut driven)) = with_changes("amend-pushed") else {
        return;
    };
    trial.act(&["init", "--bare", "../server.git"]);
    trial.act(&["remote", "add", "origin", "../server.git"]);
    trial.act(&["push", "--set-upstream", "origin", "main"]);
    changes(&mut driven);
    driven.platform.cancels = true;
    driven.run(Command::AmendCommit);
    let (question, action) = driven.platform.questions.pop().expect("a question");
    assert!(question.contains("already been pushed"), "{question}");
    assert_eq!(action, "Amend");
    assert!(!driven.workspace.amends());
    driven.platform.cancels = false;
    driven.run(Command::AmendCommit);
    assert!(driven.workspace.amends());
    // One that is only here is changed without a word.
    driven.run(Command::AmendCommit);
    trial.write("c.txt", "c\n");
    trial.act(&["add", "c.txt"]);
    trial.act(&["commit", "-m", "Second"]);
    changes(&mut driven);
    settle(&mut driven);
    driven.platform.questions.clear();
    driven.run(Command::AmendCommit);
    assert!(driven.workspace.amends() && driven.platform.questions.is_empty());
}

/// The rest of a rebase can have commands in it, which came with the repository.
#[test]
fn the_commands_of_a_rebase_are_asked_for_before_it_goes_on() {
    let Some((trial, mut driven)) = with_changes("rebase") else {
        return;
    };
    trial.act(&["stash", "--include-untracked"]);
    trial.act(&["switch", "-c", "other"]);
    trial.write("a.txt", "theirs\n");
    trial.commit("Theirs");
    trial.act(&["switch", "main"]);
    trial.write("a.txt", "ours\n");
    trial.commit("Ours");
    assert!(trial.try_to(&["rebase", "other"]).is_err());
    let list = trial.root().join(".git/rebase-merge/git-rebase-todo");
    let mut text = std::fs::read_to_string(&list).expect("a list");
    text.push_str("exec echo ran > ran.txt\n");
    std::fs::write(&list, text).expect("a list");
    trial.write("a.txt", "both\n");
    changes(&mut driven);
    settle(&mut driven);
    assert_eq!(driven.workspace.state_of_repository(), State::Rebase);
    driven.run(Command::ToggleChanges);
    driven.platform.cancels = true;
    press(&mut driven, Target::Continue, 1);
    settle(&mut driven);
    let (question, _) = driven.platform.questions.pop().expect("a question");
    assert!(question.contains("Rebase: exec echo ran"), "{question}");
    assert!(!trial.root().join("ran.txt").exists());
    driven.platform.cancels = false;
    press(&mut driven, Target::Continue, 1);
    settle(&mut driven);
    assert_eq!(driven.workspace.state_of_repository(), State::Usual);
    assert!(trial.root().join("ran.txt").exists());
}

#[test]
fn a_window_does_not_close_over_what_git_does_without_a_question() {
    let Some((trial, mut driven)) = with_changes("closing") else {
        return;
    };
    driven.run(Command::Commit);
    driven.typed("Second");
    driven.platform.held = Some(Vec::new());
    press(&mut driven, Target::Commit, 1);
    driven.platform.cancels = true;
    assert!(
        !driven
            .workspace
            .may_close_window(true, &mut driven.platform)
    );
    let (question, action) = driven.platform.questions.pop().expect("a question");
    assert!(
        question.ends_with("\n\nCommit will be cancelled."),
        "{question}"
    );
    assert_eq!(action, "Close");
    assert!(driven.workspace.is_acting());
    // It ends with the window: what had not begun by then does nothing any more.
    driven.platform.cancels = false;
    let tasks = driven.platform.held.take().expect("the tasks");
    assert!(
        driven
            .workspace
            .may_close_window(true, &mut driven.platform)
    );
    for task in tasks {
        task();
    }
    assert_eq!(last(&trial).0, "First");
}

/// Nor does its folder, which takes along what the window knows of the repository. The
/// message waits for the case that it comes back.
#[test]
fn the_folder_does_not_close_over_what_git_does_without_a_question() {
    let Some((trial, mut driven)) = with_changes("folder") else {
        return;
    };
    driven.run(Command::Commit);
    driven.typed("Second");
    driven.platform.held = Some(Vec::new());
    press(&mut driven, Target::Commit, 1);
    driven.platform.cancels = true;
    driven.run(Command::CloseFolder);
    let (question, action) = driven.platform.questions.pop().expect("a question");
    let expected = "Close the folder while a Git operation is running?\n\
                    \n\
                    Commit will be cancelled.";
    assert_eq!((&*question, &*action), (expected, "Close"));
    assert!(driven.workspace.is_acting() && driven.workspace.tree.is_some());
    driven.platform.cancels = false;
    let tasks = driven.platform.held.take().expect("the tasks");
    assert!(driven.run(Command::CloseFolder));
    assert!(!driven.workspace.is_acting() && driven.workspace.tree.is_none());
    assert!(!driven.workspace.has_repository() && !driven.workspace.changes.is_open);
    assert_eq!(driven.workspace.branch_text(), None);
    for task in tasks {
        if let Some(event) = task() {
            driven.send(&event);
        }
    }
    assert_eq!(last(&trial).0, "First");
    // Another repository has a message of its own.
    trial.act(&["init", "../other"]);
    driven.workspace.open_folder(&trial.place.join("other"));
    settle(&mut driven);
    assert_eq!(driven.workspace.changes.text(), "");
    driven.run(Command::CloseFolder);
    driven.workspace.open_folder(&trial.root());
    settle(&mut driven);
    assert!(driven.workspace.has_repository());
    assert_eq!(driven.workspace.changes.text(), "Second");
    assert_eq!(driven.errors(), [""; 0]);
}

/// The clone goes into another folder. It opens in the window that has none any more.
#[test]
fn a_clone_goes_on_when_the_folder_closes() {
    let Some((trial, mut driven)) = with_changes("folder-clone") else {
        return;
    };
    let into = trial.place.join("into");
    driven.platform.held = Some(Vec::new());
    let address = trial.root().to_string_lossy().into_owned();
    begin_clone(&mut driven, &address, &into.join("work"));
    assert!(driven.run(Command::CloseFolder));
    assert_eq!(driven.platform.questions, []);
    assert!(driven.workspace.tree.is_none() && driven.workspace.is_cloning());
    let text = driven.workspace.branch_text().expect("a text");
    assert!(text.starts_with("Cloning work"), "{text}");
    release(&mut driven);
    driven.send(&Event::Tick);
    assert_eq!(driven.errors(), [""; 0]);
    let tree = driven.workspace.tree.as_ref().expect("a tree");
    assert_eq!(tree.root, into.join("work"));
    assert!(driven.platform.windows.is_empty());
}

#[test]
fn the_pages_of_the_repository_go_with_the_folder() {
    let Some((trial, mut driven)) = with_changes("folder-pages") else {
        return;
    };
    trial.commit("Second");
    changes(&mut driven);
    driven.run(Command::ToggleChanges);
    press(&mut driven, Target::Commits(0), 2);
    driven.send(&Event::Tick);
    assert_eq!(driven.workspace.tab_count(), 1);
    driven.run(Command::CloseFolder);
    assert_eq!(driven.workspace.tab_count(), 0);
    // It is no file that could come back.
    assert!(!driven.workspace.can_run(Command::ReopenClosedTab));
}

/// The repository of a file from elsewhere has nothing to do with the folder.
#[test]
fn the_repository_of_a_file_from_elsewhere_stays_when_the_folder_closes() {
    let Some((trial, mut driven)) = with_changes("folder-elsewhere") else {
        return;
    };
    let plain = trial.place.join("plain");
    std::fs::create_dir(&plain).expect("a folder");
    std::fs::write(plain.join("p.txt"), "p\n").expect("a file");
    driven.run(Command::CloseFolder);
    driven.workspace.open_folder(&plain);
    driven.open_path(plain.join("p.txt"));
    driven.open_path(trial.root().join("b.txt"));
    settle(&mut driven);
    driven.run(Command::Commit);
    driven.typed("Half");
    driven.platform.held = Some(Vec::new());
    press(&mut driven, Target::Commit, 1);
    assert!(driven.workspace.is_acting());
    driven.run(Command::CloseFolder);
    assert_eq!(driven.platform.questions, []);
    assert_eq!(driven.row(), ["[b.txt]"]);
    assert!(driven.workspace.tree.is_none() && driven.workspace.is_acting());
    release(&mut driven);
    settle(&mut driven);
    assert!(driven.workspace.has_repository());
    assert_eq!(last(&trial).0, "Half");
}

/// After an edit of a long stretch the places are those of the text before, until a
/// thread has looked at it.
#[test]
fn no_lines_are_brought_back_at_places_that_are_out_of_date() {
    let Some((trial, mut driven)) = with_changes("late") else {
        return;
    };
    let old: String = (0..60).map(|line| format!("line {line}\n")).collect();
    trial.write("long.txt", &old);
    trial.commit("Long");
    changes(&mut driven);
    driven.open_path(trial.root().join("long.txt"));
    settle(&mut driven);
    driven.select("line 5\n");
    driven.typed("x\n");
    driven.platform.held = Some(Vec::new());
    // All of it is another text now, and the place of before lies in its sixth line.
    let new: String = (0..60).map(|line| format!("row {line}\n")).collect();
    driven.run(Command::SelectAll);
    driven.platform.clipboard = Some(new.clone());
    driven.run(Command::Paste);
    driven.select("row 5\n");
    assert!(driven.workspace.has_change_at_cursor());
    driven.run(Command::RevertChange);
    assert_eq!(driven.whole_text(), new);
    release(&mut driven);
    settle(&mut driven);
    driven.run(Command::SelectAll);
    assert!(driven.run(Command::RevertChange));
    assert_eq!(driven.whole_text(), old);
}
