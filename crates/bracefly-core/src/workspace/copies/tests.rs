//! Tests of the copies of texts that are not saved: when they are made and go,
//! and what the start brings back after an end without a goodbye.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, UNIX_EPOCH};

use super::{Head, LINE, Left};
use crate::encoding::Encoding;
use crate::file::LineEnding;
use crate::indentation::Level;
use crate::save::FileStamp;
use crate::testing::{Held, Place};
use crate::ui::{App, Command, Event, Key, Language, SaveChoice};
use crate::view::Choices;
use crate::workspace::driven::{Driven, FILE, crash, folder, hold, numbered, started};
use crate::workspace::outside::Outside;
use crate::workspace::preview::Mode;
use crate::workspace::session::TabRecord;
use crate::workspace::sides::Side;
use crate::workspace::unread::Unread;

/// The windows of an editor whose session and settings lie in `place`, with
/// `names` named at the start.
fn begin(place: &Place, names: &[&str]) -> Vec<Driven> {
    let paths: Vec<PathBuf> = names.iter().map(|name| place.join(name)).collect();
    let session = place.join("own/session.toml");
    let mut windows = started(place, Some(session), &paths, Language::English);
    for driven in &mut windows {
        driven.send(&Event::Tick);
    }
    windows
}

/// Its only window.
fn alone(place: &Place, names: &[&str]) -> Driven {
    let mut windows = begin(place, names);
    assert_eq!(windows.len(), 1);
    windows.pop().expect("a window")
}

/// The texts of the copies in `place`, in the order of their numbers.
fn copies(place: &Place) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(place.join("own/unsaved")) else {
        return Vec::new();
    };
    let names = entries.map(|entry| entry.expect("an entry").file_name());
    let mut names: Vec<String> = names
        .map(|name| name.into_string().expect("a name"))
        .filter(|name| name != "lock")
        .collect();
    names.sort();
    let text = |name: &String| {
        let text = std::fs::read_to_string(place.join("own/unsaved").join(name));
        let text = text.expect("a copy");
        let (_, text) = text.split_once(&format!("\n{LINE}")).expect("a head");
        text.to_owned()
    };
    names.iter().map(text).collect()
}

/// The names of the tabs, each with whether it has unsaved changes.
fn tabs(driven: &Driven) -> Vec<(String, bool)> {
    let tabs = driven.workspace.tabs.iter();
    tabs.map(|tab| (tab.name(Language::English), tab.doc().view.modified))
        .collect()
}

fn text(driven: &Driven) -> String {
    let view = driven.workspace.active_view().expect("a tab");
    view.text.chunks(0..view.text.len_bytes()).collect()
}

/// A place whose settings are `settings`.
fn with_settings(test: &str, settings: &str, files: &[(&str, &str)]) -> Place {
    let place = folder(&format!("copies-{test}"), files);
    place.write(FILE, settings);
    place
}

#[test]
fn a_text_without_a_file_comes_back() {
    let place = with_settings("new", "", &[]);
    let mut driven = alone(&place, &[]);
    driven.run(Command::NewFile);
    assert_eq!(copies(&place), [""; 0]);
    driven.typed("one");
    // It waits for the pause.
    assert_eq!(copies(&place), [""; 0]);
    let wait = driven.platform.wake.expect("a wait for the copy");
    assert!(wait <= Duration::from_secs(1) && wait > Duration::from_millis(500));
    driven.a_second_passes();
    assert_eq!(copies(&place), ["one"]);
    // The next one comes with the next change.
    let next = driven.workspace.schedule_copies(&mut driven.platform);
    assert_eq!(next, None);
    driven.typed(" two");
    driven.a_second_passes();
    let next = driven.workspace.schedule_copies(&mut driven.platform);
    assert_eq!(next, None);
    // What was typed after the last pause is lost.
    driven.typed(" three");
    assert_eq!(copies(&place), ["one two"]);
    crash(vec![driven]);
    let mut driven = alone(&place, &[]);
    assert_eq!(tabs(&driven), [("Untitled".to_owned(), true)]);
    assert_eq!(text(&driven), "one two");
    // The cursor stands where it was, and there is nothing to undo.
    assert!(!driven.run(Command::Undo));
    driven.typed("!");
    assert_eq!(text(&driven), "one two!");
    // The copy that it comes from is its copy again, also after another end.
    assert_eq!(copies(&place), ["one two"]);
    crash(vec![driven]);
    let mut driven = alone(&place, &[]);
    assert_eq!(text(&driven), "one two");
    driven.platform.save_as = Some(place.join("a.txt"));
    assert!(driven.run(Command::Save));
    assert_eq!(tabs(&driven), [("a.txt".to_owned(), false)]);
    assert_eq!(copies(&place), [""; 0]);
}

/// Where the settings want no windows of the last time, what nobody saved comes
/// back all the same, and what is saved stays closed.
#[test]
fn an_unsaved_text_comes_back_without_the_windows_of_the_last_time() {
    let settings = "restore_windows = false\n";
    let place = with_settings("no-windows", settings, &[("a.txt", "a\n")]);
    let mut driven = alone(&place, &["a.txt"]);
    driven.run(Command::Quit);
    drop(driven);
    let mut driven = alone(&place, &[]);
    assert_eq!(tabs(&driven), []);
    // The files opened last are known still.
    driven.run(Command::RecentFiles);
    assert!(driven.names().iter().any(|name| name.contains("a.txt")));
    driven.key(Key::Escape);
    driven.run(Command::NewFile);
    driven.typed("one");
    driven.a_second_passes();
    crash(vec![driven]);
    let mut driven = alone(&place, &["a.txt"]);
    let names = [("Untitled".to_owned(), true), ("a.txt".to_owned(), false)];
    assert_eq!(tabs(&driven), names);
    // The windows do come back once the settings want them.
    driven.platform.choice = Some(SaveChoice::Discard);
    driven.run(Command::Quit);
    drop(driven);
    place.write(FILE, "");
    let driven = alone(&place, &[]);
    assert_eq!(tabs(&driven), [("a.txt".to_owned(), false)]);
}

#[test]
fn a_text_without_a_file_comes_back_on_its_side() {
    let place = with_settings("side", "", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    let rows = |driven: &Driven| {
        let tabs = &driven.workspace.tabs;
        let name = |index: usize| tabs[index].name(Language::English);
        let row = |side| tabs.of(side).map(name).collect::<Vec<_>>().join(" ");
        let active = tabs.active().map(|tab| tab.name(Language::English));
        ([Side::Left, Side::Right].map(row), active)
    };
    let expect = |left: &str, right: &str| {
        let active = Some("Untitled".to_owned());
        ([left, right].map(str::to_owned), active)
    };
    let mut driven = alone(&place, &["a.txt", "b.txt"]);
    driven.workspace.choose_tab(1);
    driven.run(Command::MoveTab);
    driven.run(Command::NewFile);
    driven.typed("one");
    driven.a_second_passes();
    assert_eq!(rows(&driven), expect("a.txt", "b.txt Untitled"));
    crash(vec![driven]);
    let mut driven = alone(&place, &[]);
    assert_eq!(rows(&driven), expect("a.txt", "b.txt Untitled"));
    // As the only one of its side it brings that back.
    driven.run(Command::CloseOtherTabs);
    driven.typed("x");
    driven.a_second_passes();
    crash(vec![driven]);
    let mut driven = alone(&place, &[]);
    assert_eq!(rows(&driven), expect("a.txt", "Untitled"));
    // The copy goes along to the other side, without a change of the text.
    driven.open(&place, "b.txt");
    driven.go_to("Untitled");
    driven.run(Command::MoveTab);
    driven.a_second_passes();
    driven.go_to("a.txt");
    driven.run(Command::CloseTab);
    driven.go_to("Untitled");
    assert_eq!(rows(&driven), expect("Untitled", "b.txt"));
    // Alone at the left it brings that side back, which no file has.
    crash(vec![driven]);
    let mut driven = alone(&place, &[]);
    assert_eq!(rows(&driven), expect("Untitled", "b.txt"));
    // Further ones follow on both sides.
    driven.go_to("b.txt");
    driven.run(Command::NewFile);
    driven.typed("two");
    driven.go_to("Untitled");
    driven.a_second_passes();
    assert_eq!(rows(&driven), expect("Untitled", "b.txt Untitled"));
    crash(vec![driven]);
    let mut driven = alone(&place, &[]);
    assert_eq!(rows(&driven), expect("Untitled", "b.txt Untitled"));
    // Where the files at the left are gone and no text comes back there, the
    // right side is the only one, in its order.
    driven.open(&place, "a.txt");
    driven.go_to("Untitled");
    driven.platform.choice = Some(SaveChoice::Discard);
    driven.run(Command::CloseTab);
    driven.a_second_passes();
    std::fs::remove_file(place.join("a.txt")).expect("the file goes");
    crash(vec![driven]);
    let driven = alone(&place, &[]);
    assert_eq!(
        rows(&driven).0,
        ["b.txt Untitled".to_owned(), String::new()]
    );
}

/// A text on both sides has one copy, which no change of the keys writes again.
#[test]
fn a_text_on_both_sides_has_one_copy() {
    let place = with_settings("both", "auto_save = false\n", &[("a.txt", "a\n")]);
    let mut driven = alone(&place, &["a.txt"]);
    driven.typed("x");
    driven.run(Command::OpenBeside);
    driven.a_second_passes();
    assert_eq!(copies(&place).len(), 1);
    let next_write = |driven: &Driven| driven.workspace.editor.borrow_mut().next_write();
    let before = next_write(&driven);
    for _ in 0..2 {
        driven.run(Command::OtherSide);
        driven.a_second_passes();
    }
    assert_eq!(next_write(&driven), before + 1);
    crash(vec![driven]);
    let driven = alone(&place, &[]);
    assert_eq!(driven.workspace.tabs.sides().len(), 2);
    assert_eq!(driven.whole_text(), "xa\n");
    // Of one without a file the tab with the keys comes back, whose copy needs
    // no other one then.
    let place = with_settings("both-new", "", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    let mut driven = alone(&place, &["a.txt", "b.txt"]);
    driven.workspace.choose_tab(1);
    driven.run(Command::MoveTab);
    driven.run(Command::NewFile);
    driven.typed("one");
    driven.run(Command::OpenBeside);
    driven.run(Command::OtherSide);
    driven.a_second_passes();
    let counts = |driven: &Driven| {
        let tabs = &driven.workspace.tabs;
        [Side::Left, Side::Right].map(|side| tabs.of(side).len())
    };
    assert_eq!(counts(&driven), [2, 2]);
    crash(vec![driven]);
    let mut driven = alone(&place, &[]);
    driven.workspace.follow_readings();
    assert_eq!(counts(&driven), [1, 2]);
    let before = next_write(&driven);
    driven.a_second_passes();
    assert_eq!(next_write(&driven), before + 1);
    assert_eq!(copies(&place), ["one"]);
}

#[test]
fn a_copy_goes_when_its_text_needs_none() {
    let place = with_settings("goes", "auto_save = false\n", &[("a.txt", "a\n")]);
    let mut driven = alone(&place, &["a.txt"]);
    let copied = |driven: &mut Driven| {
        driven.typed("x");
        driven.a_second_passes();
        assert_eq!(copies(&place).len(), 1);
    };
    copied(&mut driven);
    // The text is that of the file again.
    driven.run(Command::Undo);
    assert_eq!(copies(&place), [""; 0]);
    copied(&mut driven);
    driven.run(Command::Save);
    assert_eq!(copies(&place), [""; 0]);
    copied(&mut driven);
    // Nobody closes the tab, so the copy stays.
    driven.run(Command::CloseTab);
    assert_eq!(copies(&place).len(), 1);
    driven.platform.choice = Some(SaveChoice::Discard);
    driven.run(Command::CloseTab);
    assert_eq!(driven.workspace.tab_count(), 0);
    assert_eq!(copies(&place), [""; 0]);
}

/// An orderly end asks as before, and the next start has what the user
/// decided.
#[test]
fn an_orderly_end_leaves_no_copy() {
    for ends in ["closed", "quit", "quit from outside", "signed out"] {
        let place = with_settings("orderly", "auto_save = false\n", &[("a.txt", "a\n")]);
        let mut driven = alone(&place, &["a.txt"]);
        driven.typed("x");
        driven.a_second_passes();
        assert_eq!(copies(&place), ["xa\n"]);
        driven.platform.choice = Some(SaveChoice::Discard);
        match ends {
            "signed out" => {
                assert!(driven.workspace.may_session_end(&mut driven.platform));
                driven.workspace.session_ends(&mut driven.platform);
            }
            "quit from outside" => {
                assert!(driven.workspace.may_quit(&mut driven.platform));
                driven.workspace.closed(&mut driven.platform);
            }
            _ => {
                if ends == "quit" {
                    driven.run(Command::Quit);
                }
                assert!(driven.workspace.close_requested(&mut driven.platform));
                driven.workspace.closed(&mut driven.platform);
            }
        }
        assert_eq!(driven.platform.asked.len(), 1, "{ends}");
        assert_eq!(copies(&place), [""; 0], "{ends}");
        crash(vec![driven]);
        let driven = alone(&place, &[]);
        assert_eq!(tabs(&driven), [("a.txt".to_owned(), false)], "{ends}");
        assert_eq!(text(&driven), "a\n");
    }
}

/// The system can end the session against the user's word, or without asking
/// for it.
#[test]
fn a_session_that_ends_by_force_leaves_the_copies() {
    for cancels in [true, false] {
        let place = with_settings("forced", "auto_save = false\n", &[("a.txt", "a\n")]);
        let mut driven = alone(&place, &["a.txt"]);
        driven.typed("x");
        driven.a_second_passes();
        if cancels {
            assert!(!driven.workspace.may_session_end(&mut driven.platform));
        } else {
            // The user agreed, but another program kept the session, and the
            // work went on.
            driven.platform.choice = Some(SaveChoice::Discard);
            assert!(driven.workspace.may_session_end(&mut driven.platform));
            driven.typed("y");
            driven.a_second_passes();
        }
        driven.workspace.session_ends(&mut driven.platform);
        let expected = if cancels { "xa\n" } else { "xya\n" };
        assert_eq!(copies(&place), [expected]);
        crash(vec![driven]);
        let driven = alone(&place, &[]);
        assert_eq!(tabs(&driven), [("a.txt".to_owned(), true)]);
        assert_eq!(text(&driven), expected);
    }
}

/// While the question is open the system can end the program, and nobody hears of that.
#[test]
fn what_brings_the_texts_back_is_written_before_the_question() {
    for settings in ["auto_save = false\n", ""] {
        let files = [("a.txt", "a\n"), ("b.txt", "b\n")];
        let place = with_settings("asked", settings, &files);
        let mut driven = alone(&place, &["a.txt"]);
        driven.typed("x");
        driven.run(Command::NewFile);
        driven.typed("new");
        assert_eq!(copies(&place), [""; 0]);
        // The answer is that the window stays, and no other one comes after it.
        assert!(!driven.workspace.may_session_end(&mut driven.platform));
        assert!(copies(&place).contains(&"new".to_owned()), "{settings}");
        let session = std::fs::read_to_string(place.join("own/session.toml"));
        assert!(session.expect("a session").contains("a.txt"));
        crash(vec![driven]);
        let driven = alone(&place, &[]);
        assert_eq!(tabs(&driven).len(), 2, "{settings}");
        assert_eq!(text(&driven), "new");
    }
}

/// Automatic saving writes a text a pause after its last change, so it needs a
/// copy only where that fails.
#[test]
fn a_text_that_is_saved_by_itself_has_no_copy() {
    let place = with_settings("automatic", "", &[("a.txt", "a\n")]);
    let mut driven = alone(&place, &["a.txt"]);
    driven.typed("x");
    let next = driven.workspace.schedule_copies(&mut driven.platform);
    assert_eq!(next, None);
    driven.a_second_passes();
    assert_eq!(tabs(&driven), [("a.txt".to_owned(), false)]);
    assert_eq!(copies(&place), [""; 0]);
    // The disk has no room for the file any more, and then again.
    driven.platform.disk.set_full(true);
    driven.typed("y");
    driven.a_second_passes();
    let notice = driven.notice();
    assert!(notice.contains("could not be saved"), "{notice}");
    assert_eq!(copies(&place), [""; 0]);
    driven.platform.disk.set_full(false);
    driven.typed("z");
    driven.a_second_passes();
    assert_eq!(copies(&place), ["xyza\n"]);
    crash(vec![driven]);
    // After the start nothing is in the way of the save, which comes by
    // itself.
    let mut driven = alone(&place, &[]);
    assert_eq!(text(&driven), "xyza\n");
    assert_eq!(tabs(&driven), [("a.txt".to_owned(), true)]);
    driven.a_second_passes();
    assert_eq!(tabs(&driven), [("a.txt".to_owned(), false)]);
    let saved = std::fs::read_to_string(place.join("a.txt"));
    assert_eq!(saved.expect("a file"), "xyza\n");
    assert_eq!(copies(&place), [""; 0]);
}

/// Another program was at the file, before the end or after it: the bar asks.
#[test]
fn a_file_that_changed_since_is_not_written() {
    for (gone, before) in [(false, true), (false, false), (true, true), (true, false)] {
        let settings = if before { "" } else { "auto_save = false\n" };
        let place = with_settings("since", settings, &[("a.txt", "a\n")]);
        let mut driven = alone(&place, &["a.txt"]);
        let others = |place: &Place| {
            if gone {
                std::fs::remove_file(place.join("a.txt")).expect("a file");
            } else {
                place.write("a.txt", "theirs\n");
            }
        };
        driven.typed("x");
        if before {
            others(&place);
            driven.send(&Event::FilesChanged);
        }
        driven.a_second_passes();
        assert_eq!(copies(&place), ["xa\n"], "{gone} {before}");
        crash(vec![driven]);
        if !before {
            others(&place);
        }
        let mut driven = alone(&place, &[]);
        assert_eq!(tabs(&driven), [("a.txt".to_owned(), true)]);
        assert_eq!(text(&driven), "xa\n");
        let outside = driven.workspace.tabs[0].doc().outside;
        let expected = if gone {
            Outside::Gone
        } else {
            Outside::Changed
        };
        assert_eq!(outside, Some(expected));
        driven.a_second_passes();
        assert_eq!(tabs(&driven), [("a.txt".to_owned(), true)]);
        if gone {
            assert!(!place.join("a.txt").exists());
        } else {
            driven.press_notice("Reload");
            assert_eq!(text(&driven), "theirs\n");
            assert_eq!(copies(&place), [""; 0]);
        }
    }
}

/// Everything about the text comes back with it, in its window and at its
/// place in the row.
#[test]
fn a_text_comes_back_with_all_that_was_known_of_it() {
    let files = [
        ("one/a.txt", "a\r\nb\r\n"),
        ("one/b.txt", "b\n"),
        ("two/c.txt", "c\n"),
        ("two/d.txt", "d\n"),
    ];
    let place = with_settings("all", "auto_save = false\n", &files);
    let mut windows = begin(&place, &["one", "two", "one/a.txt", "one/b.txt"]);
    assert_eq!(windows.len(), 2);
    // The window with the first folder is in front, which is the last.
    let front = windows.last_mut().expect("a window");
    front.go_to("a.txt");
    {
        let mut doc = front.workspace.tabs[0].doc_mut();
        doc.view.set_encoding(Encoding::Utf16Le);
        doc.view.choose(Choices {
            language: Some(crate::lang::Language::Rust),
            wrap: Some(true),
            indentation: Some(Level::Tab(3)),
            as_text: false,
        });
    }
    front.typed("\u{20AC}");
    front.a_second_passes();
    let back = &mut windows[0];
    // Without a file, between two others.
    back.open_path(place.join("two/c.txt"));
    let new = crate::workspace::document::Document::default();
    back.workspace.add_new(new);
    back.open_path(place.join("two/d.txt"));
    back.workspace.activate(1);
    back.workspace.set_line_ending(LineEnding::CrLf);
    back.typed("n");
    back.a_second_passes();
    back.workspace.activate(2);
    back.send(&Event::Tick);
    assert_eq!(copies(&place), ["\u{20AC}a\r\nb\r\n", "n"]);
    crash(windows);
    let windows = begin(&place, &[]);
    let [back, front] = &windows[..] else {
        panic!("two windows");
    };
    let named = |name: &str, modified| (name.to_owned(), modified);
    assert_eq!(tabs(front), [named("a.txt", true), named("b.txt", false)]);
    assert_eq!(
        tabs(back),
        [
            named("c.txt", false),
            named("Untitled", true),
            named("d.txt", false)
        ]
    );
    assert_eq!(text(front), "\u{20AC}a\r\nb\r\n");
    let doc = front.workspace.tabs[0].doc();
    assert_eq!(doc.view.encoding, Encoding::Utf16Le);
    assert_eq!(doc.view.line_ending, LineEnding::CrLf);
    let choices = doc.view.choices();
    assert_eq!(choices.language, Some(crate::lang::Language::Rust));
    assert_eq!(choices.indentation, Some(Level::Tab(3)));
    assert_eq!(doc.place_of(front.workspace.tabs[0].id).0, 3);
    drop(doc);
    let doc = back.workspace.tabs[1].doc();
    assert_eq!(doc.view.line_ending, LineEnding::CrLf);
    // The tab that was the active one when the text was copied.
    assert_eq!(back.workspace.tabs.active_index(), 1);
}

/// What the editor knows of a text can change while its text stays.
#[test]
fn a_copy_is_made_anew_when_more_than_the_text_changed() {
    // A text of one line gets another line ending without a change.
    let place = with_settings("ending", "", &[]);
    let mut driven = alone(&place, &[]);
    driven.run(Command::NewFile);
    driven.typed("one");
    driven.a_second_passes();
    driven.workspace.set_line_ending(LineEnding::CrLf);
    driven.send(&Event::Tick);
    driven.a_second_passes();
    crash(vec![driven]);
    let driven = alone(&place, &[]);
    assert_eq!(text(&driven), "one");
    let view = driven.workspace.active_view().expect("a tab");
    assert_eq!(view.line_ending, LineEnding::CrLf);
    drop(view);
    // A file gets another name while its bar is asking.
    let place = with_settings("name", "", &[("sub/a.txt", "a\n")]);
    let mut driven = alone(&place, &["sub"]);
    driven.open_path(place.join("sub/a.txt"));
    driven.typed("x");
    place.write("sub/a.txt", "theirs\n");
    driven.send(&Event::FilesChanged);
    driven.a_second_passes();
    assert_eq!(copies(&place), ["xa\n"]);
    driven.rename("a.txt", "b");
    driven.send(&Event::Tick);
    driven.a_second_passes();
    assert_eq!(tabs(&driven), [("b.txt".to_owned(), true)]);
    crash(vec![driven]);
    std::fs::remove_file(place.join("own/session.toml")).expect("a session");
    let driven = alone(&place, &[]);
    assert_eq!(tabs(&driven), [("b.txt".to_owned(), true)]);
    assert_eq!(text(&driven), "xa\n");
}

/// The user kept their text and not that of another program, but the file
/// cannot hold it. The next start does not ask a second time.
#[test]
fn a_copy_follows_the_state_of_its_file() {
    let place = with_settings("state", "", &[("a.txt", "")]);
    // An umlaut in Windows-1252, which has no arrows.
    std::fs::write(place.join("a.txt"), b"\xE4\n").expect("a file");
    let mut driven = alone(&place, &["a.txt"]);
    driven.typed("\u{2192}");
    driven.a_second_passes();
    assert_eq!(copies(&place), ["\u{2192}\u{E4}\n"]);
    std::fs::write(place.join("a.txt"), b"theirs \xE4\n").expect("a file");
    driven.send(&Event::FilesChanged);
    let outside = |driven: &Driven| driven.workspace.tabs[0].doc().outside;
    assert_eq!(outside(&driven), Some(Outside::Changed));
    driven.press_notice("Keep My Version");
    driven.a_second_passes();
    assert_eq!(outside(&driven), None);
    crash(vec![driven]);
    let driven = alone(&place, &[]);
    assert_eq!(text(&driven), "\u{2192}\u{E4}\n");
    assert_eq!(outside(&driven), None);
}

#[test]
fn a_text_that_is_being_saved_needs_no_copy() {
    let place = with_settings("saving", "auto_save = false\n", &[("a.txt", "a\n")]);
    let mut driven = alone(&place, &["a.txt"]);
    driven.typed("x");
    driven.platform.held = Some(Vec::new());
    driven.run(Command::Save);
    driven.a_second_passes();
    let tasks = driven.platform.held.take().expect("the save");
    assert_eq!(tasks.len(), 1, "a copy is written, too");
}

#[test]
fn the_window_waits_for_the_copy_that_is_due_first() {
    let place = with_settings("first", "", &[]);
    let mut driven = alone(&place, &[]);
    driven.run(Command::NewFile);
    driven.typed("one");
    std::thread::sleep(Duration::from_millis(300));
    driven.run(Command::NewFile);
    driven.typed("two");
    let wait = driven.workspace.schedule_copies(&mut driven.platform);
    let wait = wait.expect("two waits");
    assert!(wait <= Duration::from_millis(700), "{wait:?}");
    // The pause begins anew with every change of the text.
    driven.workspace.activate(0);
    driven.typed("!");
    driven.platform.choice = Some(SaveChoice::Discard);
    driven.run(Command::CloseOtherTabs);
    assert_eq!(text(&driven), "one!");
    let alone = driven.workspace.schedule_copies(&mut driven.platform);
    let alone = alone.expect("a wait");
    assert!(alone > Duration::from_millis(750), "{alone:?}");
}

#[test]
fn a_copy_that_is_read_slowly_comes_back_whole() {
    let place = with_settings("slow", "", &[]);
    let mut driven = alone(&place, &[]);
    let mut held = hold(&driven.workspace);
    let written = numbered(20_000);
    let mut head = Head::default();
    head.tab.path = place.join("a.txt");
    place.write("a.txt", "a");
    place.write("own/left.txt", &(head.text() + LINE + &written));
    let left = Left::of(place.join("own/left.txt")).expect("a copy");
    let mut conventions = driven.workspace.conventions();
    driven.workspace.bring_back_copy(left, &mut conventions);
    held.at();
    // Meanwhile another program writes the file, which waits for the text.
    place.write("a.txt", "theirs");
    driven.send(&Event::FilesChanged);
    driven.send(&Event::Tick);
    let unread = |driven: &Driven| -> Option<bool> {
        let doc = driven.workspace.tabs[0].doc();
        let unread = doc.unread.as_ref();
        unread.map(|unread| matches!(unread, Unread::Failed(_)))
    };
    assert_eq!(unread(&driven), Some(false));
    let until = |driven: &mut Driven, state: Option<bool>| {
        let deadline = Instant::now() + Duration::from_secs(20);
        while unread(driven) != state {
            assert!(Instant::now() < deadline, "never {state:?}");
            std::thread::yield_now();
            driven.send(&Event::Tick);
        }
    };
    // The disk fails, and the page has a button to try it again.
    held.go_on(Err(std::io::Error::other("a bad sector")));
    until(&mut driven, Some(true));
    driven.key(Key::Enter);
    held.at();
    held.open();
    until(&mut driven, None);
    assert!(text(&driven) == written);
    assert_eq!(tabs(&driven), [("a.txt".to_owned(), true)]);
    let outside = driven.workspace.tabs[0].doc().outside;
    assert_eq!(outside, Some(Outside::Changed));
}

/// A very large text waits longer, as it does for a save.
#[test]
fn a_text_above_twenty_megabytes_is_copied_later() {
    let line = "a line of forty characters and its end.\n";
    let large = line.repeat(20_000_000 / line.len());
    let place = with_settings("large", "auto_save = false\n", &[("a.txt", &large)]);
    let mut driven = alone(&place, &["a.txt"]);
    driven.typed("x");
    let wait = driven.workspace.schedule_copies(&mut driven.platform);
    let wait = wait.expect("a wait");
    assert!(wait > Duration::from_secs(1), "{wait:?}");
}

/// A text without a file, which no session knows, keeps what was chosen for it,
/// and the tab that was the active one stays that.
#[test]
fn a_text_behind_the_active_tab_comes_back_behind_it() {
    let place = with_settings("behind", "", &[("b.txt", "b\n")]);
    let mut driven = alone(&place, &[]);
    driven.run(Command::NewFile);
    driven.typed("one");
    let rust = Choices {
        language: Some(crate::lang::Language::Rust),
        ..Choices::default()
    };
    driven.workspace.tabs[0].doc_mut().view.choose(rust);
    driven.open_path(place.join("b.txt"));
    driven.a_second_passes();
    driven.workspace.update_record(&driven.platform);
    assert_eq!(copies(&place), ["one"]);
    crash(vec![driven]);
    let driven = alone(&place, &[]);
    assert_eq!(driven.row(), ["Untitled", "[b.txt]"]);
    assert_eq!(driven.workspace.tabs[0].doc().view.choices(), rust);
}

/// The copies have the numbers in which they were made. Neither that order nor
/// the one from the last to the first would put the tabs into their places.
#[test]
fn several_texts_come_back_in_the_order_of_their_tabs() {
    let place = with_settings("order", "", &[]);
    let mut driven = alone(&place, &[]);
    for _ in 0..5 {
        driven.run(Command::NewFile);
    }
    for index in [2, 1, 0, 3, 4] {
        driven.workspace.activate(index);
        driven.typed(&index.to_string());
        driven.a_second_passes();
    }
    assert_eq!(copies(&place), ["2", "1", "0", "3", "4"]);
    crash(vec![driven]);
    let mut driven = alone(&place, &[]);
    for index in 0..5 {
        driven.workspace.activate(index);
        assert_eq!(text(&driven), index.to_string());
    }
}

/// The place of a tab is the one in the session, which is newer than its
/// copy, also when its file is gone.
#[test]
fn a_tab_that_moved_comes_back_where_it_went() {
    for is_gone in [false, true] {
        let files = [("a.txt", "a\n"), ("b.txt", "b\n"), ("c.txt", "c\n")];
        let place = with_settings("moved", "auto_save = false\n", &files);
        let mut driven = alone(&place, &["a.txt", "b.txt", "c.txt"]);
        driven.go_to("a.txt");
        driven.typed("x");
        driven.a_second_passes();
        driven.workspace.tabs.rotate_left(1);
        driven.workspace.activate(2);
        driven.workspace.update_record(&driven.platform);
        crash(vec![driven]);
        if is_gone {
            std::fs::remove_file(place.join("a.txt")).expect("a file");
        }
        let driven = alone(&place, &[]);
        let names: Vec<String> = tabs(&driven).into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["b.txt", "c.txt", "a.txt"], "{is_gone}");
        assert_eq!(text(&driven), "xa\n");
    }
}

/// A text whose file no tab of the session has, and a folder that no window
/// has any more.
#[test]
fn a_copy_that_the_session_does_not_know_comes_back_too() {
    let place = with_settings("orphan", "auto_save = false\n", &[("a.txt", "a\n")]);
    let mut driven = alone(&place, &["a.txt"]);
    driven.typed("x");
    driven.a_second_passes();
    crash(vec![driven]);
    std::fs::remove_file(place.join("own/session.toml")).expect("a session");
    let driven = alone(&place, &[]);
    assert_eq!(tabs(&driven), [("a.txt".to_owned(), true)]);
    assert_eq!(text(&driven), "xa\n");
}

/// A pull can put a link to another computer in the place of a folder while no editor runs.
/// What was not saved there waits until the user agrees to the link, or it is gone again.
#[test]
#[cfg(windows)]
fn a_copy_waits_while_its_file_lies_on_another_computer() {
    let files = [("app/sub/a.txt", "a\n"), ("home/a.txt", "far\n")];
    for knows_tab in [true, false] {
        let settings = "auto_save = false\n";
        let place = with_settings(&format!("away-{knows_tab}"), settings, &files);
        let mut driven = alone(&place, &["app"]);
        driven.open(&place, "app/sub/a.txt");
        driven.typed("x");
        driven.a_second_passes();
        assert_eq!(copies(&place), ["xa\n"]);
        crash(vec![driven]);
        if !knows_tab {
            std::fs::remove_file(place.join("own/session.toml")).expect("a session");
        }
        let (sub, kept) = (place.join("app/sub"), place.join("kept"));
        std::fs::rename(&sub, &kept).expect("it goes");
        if !place.link_away("app/sub", "home") {
            return;
        }
        for _ in 0..2 {
            let mut driven = alone(&place, &[]);
            assert_eq!(tabs(&driven), [], "{knows_tab}");
            assert_eq!(copies(&place), ["xa\n"], "{knows_tab}");
            driven.workspace.closed(&mut driven.platform);
        }
        std::fs::remove_dir(&sub).expect("the link goes");
        std::fs::rename(&kept, &sub).expect("it comes back");
        let driven = alone(&place, &[]);
        assert_eq!(tabs(&driven), [("a.txt".to_owned(), true)], "{knows_tab}");
        assert_eq!(text(&driven), "xa\n");
    }
}

/// A copy goes to the window with its folder. Where that is a link to another computer by
/// now, nobody asks which folder that is.
#[test]
#[cfg(windows)]
fn the_folder_of_a_copy_can_lie_on_another_computer() {
    let files = [
        ("app/sub/b.txt", "b\n"),
        ("first/c.txt", "c\n"),
        ("home/b.txt", "far\n"),
        ("a.txt", "a\n"),
    ];
    for is_away in [false, true] {
        let settings = "auto_save = false\n";
        let place = with_settings(&format!("folder-{is_away}"), settings, &files);
        let mut driven = alone(&place, &["app/sub"]);
        driven.open(&place, "a.txt");
        driven.typed("x");
        driven.a_second_passes();
        assert_eq!(copies(&place), ["xa\n"]);
        crash(vec![driven]);
        // A session of two windows with other folders, the one used last first.
        std::fs::remove_file(place.join("own/session.toml")).expect("a session");
        std::fs::rename(place.join("own/unsaved"), place.join("own/kept")).expect("copies");
        let folder = place.join("app/sub");
        std::fs::remove_dir_all(&folder).expect("it goes");
        let made = if is_away {
            place.link_away("app/sub", "home")
        } else {
            std::os::windows::fs::symlink_dir(place.join("home"), &folder).is_ok()
        };
        if !made {
            return;
        }
        let mut windows = begin(&place, &["home", "first"]);
        assert_eq!(windows.len(), 2);
        for driven in &mut windows {
            driven.run(Command::Quit);
        }
        crash(windows);
        let _ = std::fs::remove_dir_all(place.join("own/unsaved"));
        std::fs::rename(place.join("own/kept"), place.join("own/unsaved")).expect("copies");
        let windows = begin(&place, &[]);
        let shown = windows.iter().find(|driven| !tabs(driven).is_empty());
        let shown = shown.expect("the text is back").workspace.tree.as_ref();
        let name = shown.expect("a folder").rows[0].name.clone();
        assert_eq!(name == "home", !is_away, "{is_away}: {name}");
    }
}

/// The folder belongs to one editor at a time.
#[test]
fn another_editor_leaves_the_copies_alone() {
    let place = with_settings("two-editors", "", &[]);
    let mut first = alone(&place, &[]);
    first.run(Command::NewFile);
    first.typed("one");
    first.a_second_passes();
    let mut second = alone(&place, &[]);
    assert_eq!(second.workspace.tab_count(), 0);
    second.run(Command::NewFile);
    second.typed("two");
    second.a_second_passes();
    assert_eq!(copies(&place), ["one"]);
    // Also when the other one ends without a goodbye: what that left is for
    // the next start.
    crash(vec![first]);
    second.typed("!");
    second.a_second_passes();
    assert_eq!(copies(&place), ["one"]);
    drop(second);
    assert_eq!(copies(&place), ["one"]);
}

/// An editor that makes its first copy long after its start can find the folder by then,
/// with what another one left in it that ended without a goodbye.
#[test]
fn the_copies_of_an_editor_that_came_and_ended_meanwhile_stay() {
    let place = with_settings("late", "", &[]);
    let mut second = alone(&place, &[]);
    let mut first = alone(&place, &[]);
    first.run(Command::NewFile);
    first.typed("one");
    first.a_second_passes();
    crash(vec![first]);
    second.run(Command::NewFile);
    second.typed("two");
    second.a_second_passes();
    assert_eq!(copies(&place), ["one", "two"]);
}

/// Somebody else can have damaged a copy, and what can be read of it comes back.
#[test]
fn a_damaged_copy_comes_back_as_far_as_it_can_be_read() {
    let place = with_settings("damaged", "", &[]);
    let head = Head::default().text() + LINE;
    let copy = [head.as_bytes(), b"se\0ven \xC3 \xFF and"].concat();
    place.write("own/unsaved/7.txt", copy);
    let mut driven = alone(&place, &[]);
    assert_eq!(text(&driven), "se\0ven \u{FFFD} \u{FFFD} and");
    driven.typed("x");
    driven.a_second_passes();
    crash(vec![driven]);
    assert_eq!(text(&alone(&place, &[])), "xse\0ven \u{FFFD} \u{FFFD} and");
}

/// What is no copy, or one that cannot be read, stays where it is; a
/// half-written file goes.
#[test]
fn only_copies_come_back() {
    let place = with_settings("others", "", &[]);
    let written = Head::default().text() + LINE + "seven";
    for (name, contents) in [
        ("7.txt", written.as_str()),
        ("8.txt", "version = 2\n---\neight"),
        ("9.txt", "nine"),
        ("notes.txt", "mine"),
        (".6.txt.bracefly-1.tmp", "half"),
    ] {
        place.write(&format!("own/unsaved/{name}"), contents);
    }
    let mut driven = alone(&place, &[]);
    assert_eq!(text(&driven), "seven");
    assert_eq!(driven.workspace.tab_count(), 1);
    driven.run(Command::NewFile);
    driven.typed("more");
    driven.a_second_passes();
    let there = |name: &str| place.join("own/unsaved").join(name).exists();
    let names = ["8.txt", "9.txt", "notes.txt", "10.txt"];
    assert!(names.into_iter().all(there));
    assert!(!there(".6.txt.bracefly-1.tmp"));
}

/// A copy that is still being written goes with its tab.
#[test]
fn a_write_that_nobody_wants_leaves_no_copy() {
    for has_begun in [false, true] {
        let place = with_settings("unwanted", "", &[]);
        let mut driven = alone(&place, &[]);
        driven.run(Command::NewFile);
        driven.typed("one");
        driven.a_second_passes();
        let mut held = Held::new();
        driven.platform.disk.hold(&held);
        driven.platform.held = Some(Vec::new());
        driven.typed(" two");
        driven.a_second_passes();
        assert_eq!(copies(&place), ["one"]);
        let tasks = driven.platform.held.take().expect("a write");
        let write = move || {
            for task in tasks {
                task();
            }
        };
        driven.platform.choice = Some(SaveChoice::Discard);
        let tab = driven
            .workspace
            .tabs
            .remove(driven.workspace.tabs.len() - 1);
        // The write hears of it, so that nobody waits for all of a long one.
        let is_unwanted = {
            let doc = tab.doc();
            let file = doc.copied.file.as_ref().expect("a copy");
            Arc::clone(&file.is_unwanted)
        };
        assert!(!is_unwanted.load(Ordering::Relaxed));
        if has_begun {
            let writes = std::thread::spawn(write);
            held.at();
            held.open();
            drop(tab);
            writes.join().expect("the write");
        } else {
            drop(tab);
            held.open();
            write();
        }
        assert!(is_unwanted.load(Ordering::Relaxed));
        assert_eq!(copies(&place), [""; 0], "{has_begun}");
        let left = std::fs::read_dir(place.join("own/unsaved")).expect("a folder");
        assert_eq!(left.count(), 1, "the lock is all");
    }
}

#[test]
fn a_head_reads_back_the_same() {
    let whole = Head {
        tab: TabRecord {
            path: PathBuf::from("C:\\a \"b\"\n---\n.rs"),
            cursor: 12,
            anchor: Some(3),
            first_line: 2,
            first_row: 130,
            choices: Choices {
                language: Some(crate::lang::Language::Markdown),
                wrap: Some(false),
                indentation: Some(Level::Spaces(3)),
                as_text: false,
            },
            side: Side::Right,
            preview: Mode::Both,
        },
        folder: Some(PathBuf::from("/work")),
        index: 7,
        is_active: true,
        encoding: Encoding::Utf8WithBom,
        line_ending: LineEnding::CrLf,
        stamp: Some(FileStamp {
            modified: UNIX_EPOCH + Duration::from_nanos(1_734_000_000_123_456_700),
            len: 5_000_000_000,
            protected: true,
        }),
    };
    let early = Head {
        encoding: Encoding::Iso8859_1,
        stamp: Some(FileStamp {
            modified: UNIX_EPOCH - Duration::from_nanos(1_234_567_800),
            len: 0,
            protected: false,
        }),
        ..Head::default()
    };
    let place = Place::new("copies-heads");
    for (number, head) in [whole, early, Head::default()].iter().enumerate() {
        let written = head.text();
        assert_eq!(Head::read(&written).as_ref(), Some(head));
        // The first line with hyphens ends it, whatever the text has.
        let name = format!("{number}.txt");
        place.write(&name, format!("{written}{LINE}text\n{LINE}more"));
        let left = Left::of(place.join(&name)).expect("a copy");
        assert_eq!(&left.head, head);
        assert_eq!(left.before, written.len() + LINE.len());
    }
    for (old, new) in [("version = 1", "version = 2"), ("UTF-8", "EBCDIC")] {
        assert_eq!(Head::read(&Head::default().text().replace(old, new)), None);
    }
    assert!(Head::default().text().is_ascii());
}
