//! Tests of what is typed for a text that is not there yet: typed ahead and
//! typed later come to the same, in every order and wherever the keys are.

use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::PathBuf;

use crate::commands::PALETTE;
use crate::testing::{Held, Place, glyphs_of, turn};
use crate::ui::{App, Binding, Command, Event, Key, Language, Modifiers, MouseAction};
use crate::workspace::Keys;
use crate::workspace::document::Tab;
use crate::workspace::driven::{
    Driven, FILE, PRESS, empty_window, folder, hold, holding, numbered, whole_window,
};
use crate::workspace::search::Options;
use crate::workspace::searches::Kind;
use crate::workspace::unread::Wanted;

impl Driven {
    /// Waits until the reads of the files of all tabs have ended, after which
    /// the window looks at them.
    fn all_arrive(&mut self) {
        for index in 0..self.workspace.tabs.len() {
            let is_being_read = self.workspace.tabs[index].doc().is_being_read();
            if is_being_read {
                self.wait_for(index);
            }
        }
        self.send(&Event::Tick);
    }

    /// Runs the tasks that the platform holds, and hands on what they report,
    /// until nothing is left.
    fn goes_on(&mut self) {
        for _ in 0..100 {
            let tasks = self.platform.held.replace(Vec::new());
            let tasks = tasks.expect("held tasks");
            if tasks.is_empty() {
                return;
            }
            for event in tasks.into_iter().filter_map(|task| task()) {
                self.send(&event);
            }
        }
        panic!("the tasks never end");
    }
}

/// Every command of the palette, every key and a character.
fn whatever_is_typed() -> Vec<Event> {
    let keys = [
        Key::Left,
        Key::Right,
        Key::Up,
        Key::Down,
        Key::Home,
        Key::End,
        Key::LineStart,
        Key::LineEnd,
        Key::PageUp,
        Key::PageDown,
        Key::Backspace,
        Key::Delete,
        Key::Enter,
        Key::Tab,
        Key::Escape,
    ];
    let modifiers = Modifiers::default();
    let commands = PALETTE.iter().map(|entry| Event::Command(entry.command));
    let keys = keys.map(|key| Event::Key { key, modifiers });
    let text = Event::Text("x".to_owned());
    commands.chain(keys).chain([text]).collect()
}

/// What a window shows, where its tabs stand and what it asked the system for;
/// the texts of its tabs.
fn state(driven: &mut Driven) -> (impl PartialEq + std::fmt::Debug + use<>, Vec<String>) {
    let tabs = &driven.workspace.tabs;
    let texts = tabs.iter().map(|tab| tab.doc().view.text.to_string());
    let texts = texts.collect();
    let stand = |tab: &Tab| {
        let place = tab.place();
        (place.cursor, place.anchor, place.first_line, place.choices)
    };
    let tabs: Vec<_> = tabs.iter().map(stand).collect();
    let mut rows = driven.rows_shown();
    // Once the folder has closed, the page of the start names it, and it is another one for
    // each window of the tests.
    let recent = driven.workspace.editor.borrow().recent_paths.clone();
    for name in recent.iter().filter_map(|path| path.file_name()) {
        let name = name.to_string_lossy();
        for row in &mut rows {
            *row = row.replace(&*name, "name");
        }
    }
    let platform = &driven.platform;
    let said = [&platform.errors, &platform.infos, &platform.asked].map(Clone::clone);
    let asked = (platform.questions.clone(), platform.registered.clone());
    let names = |paths: &Vec<PathBuf>| {
        let names = paths
            .iter()
            .map(|path| path.file_name().map(OsString::from));
        names.collect::<Vec<_>>()
    };
    let paths = [&platform.suggested, &platform.trashed].map(names);
    let ended = (platform.closed_window, platform.quit);
    let system = (said, asked, paths, ended, platform.clipboard.clone());
    ((rows, tabs, driven.workspace.keys, system), texts)
}

/// What one types for a text that is still being read does what it does once the
/// text is there, whatever it is.
#[test]
fn typed_ahead_is_as_good_as_typed_later() {
    let text = numbered(8_000);
    let mut waited = 0;
    for event in whatever_is_typed() {
        let mut after = |is_ahead: bool| {
            let place = folder("ahead", &[("a.txt", &text), ("b.txt", "b\n")]);
            let (mut driven, mut held) = holding(&place);
            driven.platform.clipboard = Some("clip".to_owned());
            driven.open_path(place.join("a.txt"));
            held.at();
            if !is_ahead {
                held.open();
                driven.arrives();
            }
            driven.send(&event);
            driven.typed("xy");
            driven.key(Key::Enter);
            if is_ahead {
                // Until then it changes nothing, and nobody writes the file.
                let mut tabs = driven.workspace.tabs.iter();
                assert!(tabs.all(|tab| !tab.doc().is_being_read() || !tab.doc().view.modified));
                for entry in std::fs::read_dir(&place.0).expect("the folder") {
                    let bytes = std::fs::read(entry.expect("an entry").path()).unwrap_or_default();
                    let known: [&[u8]; 3] = [text.as_bytes(), b"b\n", b""];
                    assert!(known.contains(&&*bytes), "{event:?}");
                }
                waited += u32::from(driven.workspace.has_typed_ahead());
                held.open();
            }
            // Some events open a file, which is read beside the test.
            driven.all_arrive();
            assert!(!driven.workspace.has_typed_ahead(), "{event:?}");
            state(&mut driven)
        };
        let (ahead, later) = (after(true), after(false));
        assert_eq!(ahead.0, later.0, "{event:?}");
        assert!(ahead.1 == later.1, "another text after {event:?}");
    }
    assert!(waited > 60, "{waited}");
}

/// Whatever one does next, what was typed counts as soon as the text is there,
/// unless its tab closes or another one shows.
#[test]
fn nothing_that_is_typed_ahead_is_lost_but_with_its_tab() {
    let text = numbered(8_000);
    let typed = format!("x{text}");
    let files = [("a.txt", &*text), ("b.txt", "b\n"), ("c.txt", "c\n")];
    let mut dropped = Vec::new();
    for event in whatever_is_typed() {
        let after = |is_ahead: bool| {
            let place = folder("ahead-next", &files);
            let mut driven = Driven::new(&place);
            driven.open(&place, "b.txt");
            driven.open(&place, "c.txt");
            let mut held = hold(&driven.workspace);
            driven.open_path(place.join("a.txt"));
            held.at();
            if !is_ahead {
                held.open();
                driven.arrives();
            }
            driven.typed("x");
            driven.send(&event);
            driven.send(&Event::Tick);
            let is_kept = !is_ahead || driven.workspace.has_typed_ahead();
            held.open();
            driven.all_arrive();
            driven.a_second_passes();
            let on_disk = std::fs::read_to_string(place.join("a.txt")).unwrap_or_default();
            (is_kept, state(&mut driven), on_disk)
        };
        let (ahead, later) = (after(true), after(false));
        if ahead.0 {
            assert_eq!(ahead.1.0, later.1.0, "{event:?}");
            assert!(ahead.1.1 == later.1.1, "another text after {event:?}");
            assert!(ahead.2 == later.2, "another file after {event:?}");
        } else {
            // All is as if it had not been typed, in every tab and in the file.
            let texts = later.1.1.iter();
            let texts = texts.map(|other| if *other == typed { &text } else { other });
            assert!(ahead.1.1.iter().eq(texts), "another text after {event:?}");
            assert!(ahead.2 == text || ahead.2.is_empty(), "{event:?}");
            dropped.push(event);
        }
    }
    let commands = [
        Command::MoveToTrash,
        Command::CloseTab,
        Command::CloseAllTabs,
        Command::CloseFolder,
        Command::NextTab,
        Command::PreviousTab,
        Command::SwitchTab,
        Command::Settings,
        Command::EditRuns,
        Command::About,
        Command::Licenses,
        Command::WhatIsNew,
        Command::CheckForUpdates,
        Command::InstallUpdate,
    ];
    let commands = commands.map(Event::Command);
    let is_expected = |event: &Event| commands.contains(event);
    assert!(dropped.iter().all(is_expected), "{dropped:?}");
    assert!(dropped.len() > 5, "{dropped:?}");
}

/// Its text is not there yet, and "x" is typed for it.
fn typed_for(test: &str) -> (Place, Driven, Held, String) {
    let text = numbered(8_000);
    let place = folder(test, &[("a.txt", &text), ("b.txt", "b\n")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "b.txt");
    let held = hold(&driven.workspace);
    driven.open_path(place.join("a.txt"));
    held.at();
    driven.typed("x");
    assert!(driven.is_reading() && driven.workspace.has_typed_ahead());
    (place, driven, held, text)
}

/// What the user does in a window.
type Act = fn(&mut Driven);

/// A large text is searched beside the window, and what is typed behind the
/// search waits for its end as somebody does who sees it.
#[test]
fn a_search_that_is_typed_ahead_ends_before_what_follows_it() {
    let text = numbered(100_000);
    let cases: [(&str, Act); 7] = [
        ("find", |driven| {
            driven.run(Command::Find);
            driven.search("77");
            driven.key(Key::Escape);
        }),
        // The step to the last match is a search of its own, and moves the
        // place from where the next character searches on.
        ("find on", |driven| {
            driven.run(Command::Find);
            driven.typed("1");
            driven.key(Key::Up);
            driven.key(Key::Up);
            driven.typed("0");
            driven.key(Key::Escape);
        }),
        // The window has the query of the other tab.
        ("as before", |driven| {
            driven.run(Command::FindNext);
            driven.run(Command::FindNext);
        }),
        ("without the bar", |driven| {
            driven.run(Command::Find);
            driven.typed("99999");
            driven.key(Key::Escape);
            driven.run(Command::FindPrevious);
            driven.run(Command::FindPrevious);
            driven.key(Key::Down);
        }),
        ("replace", |driven| {
            driven.run(Command::Replace);
            driven.typed("line 7");
            driven.key(Key::Tab);
            driven.search("row 8");
            driven.key(Key::Enter);
            driven.key(Key::Escape);
        }),
        ("replace all", |driven| {
            driven.run(Command::Replace);
            driven.typed("line 7");
            driven.key(Key::Tab);
            driven.typed("row 8");
            driven.run(Command::ReplaceAll);
            driven.key(Key::Escape);
        }),
        ("no match", |driven| {
            driven.run(Command::Find);
            driven.search("line x");
            driven.key(Key::Escape);
        }),
    ];
    let mut texts = Vec::new();
    for (name, act) in cases {
        let after = |is_ahead: bool| {
            let place = folder("ahead-search", &[("a.txt", &text), ("b.txt", "b\n")]);
            let mut driven = Driven::new(&place);
            driven.open(&place, "b.txt");
            driven.run(Command::Find);
            driven.typed("line 77");
            driven.key(Key::Escape);
            let mut held = hold(&driven.workspace);
            driven.open_path(place.join("a.txt"));
            held.at();
            if !is_ahead {
                held.open();
                driven.arrives();
            }
            act(&mut driven);
            driven.typed("Q");
            if is_ahead {
                // Each search ends some time after it began, and not at once.
                driven.platform.held = Some(Vec::new());
                held.open();
                driven.arrives();
                assert!(driven.workspace.has_typed_ahead(), "{name}");
                driven.goes_on();
                assert!(!driven.workspace.has_typed_ahead(), "{name}");
            }
            state(&mut driven)
        };
        let (ahead, later) = (after(true), after(false));
        assert_eq!(ahead.0, later.0, "{name}");
        assert!(ahead.1 == later.1, "another text after {name}");
        texts.push(ahead.1.into_iter().nth(1).expect("the large one"));
    }
    texts.sort_unstable();
    texts.dedup();
    assert_eq!(texts.len(), cases.len(), "two of them do the same");
}

/// Its text has come, and "Q" waits until the search for the match that it is
/// to replace has ended.
fn searching_for(test: &str) -> (Place, Driven, String) {
    let text = numbered(100_000);
    let place = folder(test, &[("a.txt", &text), ("b.txt", "b\n")]);
    let (mut driven, mut held) = holding(&place);
    driven.open_path(place.join("a.txt"));
    held.at();
    driven.run(Command::Find);
    driven.search("line 77");
    driven.key(Key::Escape);
    driven.typed("Q");
    driven.platform.held = Some(Vec::new());
    held.open();
    driven.arrives();
    // Only the characters of the query wait for no search.
    assert_eq!(driven.workspace.bar_text(Kind::Query), "line 77");
    assert!(driven.workspace.has_typed_ahead());
    assert!(driven.whole_text() == text);
    (place, driven, text)
}

#[test]
fn what_is_typed_while_that_search_runs_waits_in_its_order() {
    let (_place, mut driven, text) = searching_for("ahead-search-order");
    driven.typed("R");
    driven.key(Key::Left);
    driven.run(Command::Undo);
    driven.typed("S");
    driven.run(Command::Find);
    assert!(driven.whole_text() == text);
    driven.goes_on();
    assert!(!driven.workspace.has_typed_ahead());
    // Undo took back what was typed for the match, and "S" replaced it anew.
    assert!(driven.whole_text() == text.replacen("line 770\n", "S0\n", 1));
    let bar = driven.workspace.tabs[0].bar.as_ref();
    assert!(bar.is_some(), "Find came last");
}

#[test]
fn a_key_binding_of_macos_waits_in_its_order_as_well() {
    let start = Command::Binding(Binding::DeleteToLineStart);
    let text = numbered(100_000);
    let place = folder("ahead-binding", &[("a.txt", &text)]);
    let (mut driven, mut held) = holding(&place);
    driven.platform.mac_keys = true;
    driven.open_path(place.join("a.txt"));
    held.at();
    driven.run(Command::Find);
    driven.search("7");
    driven.typed("8");
    driven.platform.held = Some(Vec::new());
    held.open();
    driven.arrives();
    assert!(driven.workspace.has_typed_ahead());
    driven.run(start);
    driven.typed("line 5");
    driven.goes_on();
    assert_eq!(driven.workspace.bar_text(Kind::Query), "line 5");
    // In a box over the text it has nothing to wait for.
    let (_place, mut driven, _held, _) = typed_for("ahead-binding-box");
    driven.platform.mac_keys = true;
    driven.run(Command::CommandPalette);
    driven.typed("undo");
    driven.run(start);
    driven.typed("x");
    let field = part_with_the_keys(&mut driven).2;
    assert_eq!(field.as_deref(), Some("x"));
}

#[test]
fn undo_waits_in_its_order_also_for_a_replacing_in_files() {
    let text = numbered(100_000);
    let place = folder("ahead-undo", &[("a.txt", &text)]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.replace_all("line 99999", "row");
    driven.key(Key::Escape);
    driven.a_second_passes();
    let replaced = text.replacen("line 99999\n", "row\n", 1);
    assert!(driven.whole_text() == replaced);
    driven.run(Command::CloseTab);
    let mut held = hold(&driven.workspace);
    driven.open_path(place.join("a.txt"));
    held.at();
    driven.run(Command::Find);
    driven.search("line 77");
    driven.key(Key::Escape);
    driven.typed("Q");
    driven.platform.held = Some(Vec::new());
    held.open();
    driven.arrives();
    assert!(driven.workspace.has_typed_ahead());
    driven.run(Command::Undo);
    driven.goes_on();
    assert!(driven.whole_text() == replaced);
    // The next one is for all the files.
    driven.run(Command::Undo);
    driven.goes_on();
    assert!(driven.whole_text() == text);
}

#[test]
fn that_search_ends_for_the_text_wherever_the_keys_are_by_then() {
    for (name, turn) in ELSEWHERE {
        // The folder search needs its results.
        if matches!(name, "panel" | "list") {
            continue;
        }
        let (_place, mut driven, text) = searching_for(&format!("ahead-search-{name}"));
        turn(&mut driven);
        let part = part_with_the_keys(&mut driven);
        assert!(driven.workspace.has_typed_ahead(), "{name}");
        assert!(driven.whole_text() == text, "{name}");
        driven.goes_on();
        let replaced = text.replacen("line 770\n", "Q0\n", 1);
        assert!(driven.whole_text() == replaced, "{name}");
        assert_eq!(part_with_the_keys(&mut driven), part, "{name}");
        assert!(driven.workspace.tabs[0].bar.is_none(), "{name}");
    }
}

#[test]
fn a_list_of_that_search_takes_no_keys_once_its_bar_closed() {
    let (_place, mut driven, text) = searching_for("ahead-search-list");
    let before = [(Kind::Query, "before")];
    let workspace = &driven.workspace;
    workspace.remember_searches(&before, Options::default(), None);
    let field = workspace.bar_field(Kind::Query, &whole_window());
    let (_, button) = field.expect("the field of the query");
    driven.click(button.x + 2.0, button.y + 2.0);
    assert!(driven.workspace.recall.is_some());
    assert!(driven.workspace.has_typed_ahead());
    driven.goes_on();
    assert!(driven.workspace.tabs[0].bar.is_none());
    driven.typed("R");
    assert!(driven.whole_text() == text.replacen("line 770\n", "QR0\n", 1));
}

#[test]
fn closing_its_bar_drops_what_waits_for_that_search() {
    let (_place, mut driven, text) = searching_for("ahead-search-cross");
    let glyphs = glyphs_of(&driven.workspace.frame(&whole_window()));
    let crosses = glyphs.iter().filter(|glyph| glyph.character == '\u{d7}');
    let lowest = crosses.max_by(|one, other| one.baseline.total_cmp(&other.baseline));
    let cross = lowest.expect("the cross of the bar");
    driven.click(cross.x + 2.0, cross.baseline - 3.0);
    assert!(driven.workspace.tabs[0].bar.is_none());
    assert!(!driven.workspace.has_typed_ahead());
    driven.goes_on();
    // Not even the Enter that was for the field.
    assert!(driven.whole_text() == text);
}

#[test]
fn a_click_into_the_text_drops_what_waits_for_that_search() {
    let press = Event::Mouse {
        action: PRESS,
        x: 600.0,
        y: 400.0,
        modifiers: Modifiers::default(),
    };
    for event in [press, Event::ContextMenu(Some((600.0, 400.0)))] {
        let (_place, mut driven, text) = searching_for("ahead-search-click");
        // To look around is no reason to forget it.
        driven.send(&Event::Pointer(Some((600.0, 400.0))));
        driven.send(&turn(3.0, 600.0, 400.0));
        assert!(driven.workspace.has_typed_ahead());
        driven.send(&event);
        assert!(!driven.workspace.has_typed_ahead(), "{event:?}");
        let line = driven.line();
        assert!(line > 5, "the click is in line {line}");
        driven.goes_on();
        assert!(driven.whole_text() == text, "{event:?}");
        assert_eq!(driven.line(), line, "{event:?}");
        // What one types now is for that place.
        driven.typed("y");
        let is_there = |text: &String| text.lines().nth(line - 1).unwrap_or_default().contains('y');
        assert!(is_there(&driven.whole_text()), "{event:?}");
    }
}

#[test]
fn what_is_typed_ahead_is_dropped_with_its_tab() {
    let turns: [(&str, Act, Act); 2] = [
        (
            "other",
            |driven| assert!(driven.run(Command::PreviousTab)),
            |driven| assert!(driven.run(Command::NextTab)),
        ),
        (
            "closed",
            |driven| assert!(driven.run(Command::CloseTab)),
            |driven| assert!(driven.run(Command::ReopenClosedTab)),
        ),
    ];
    for (name, turn, back) in turns {
        let (_place, mut driven, mut held, text) = typed_for(&format!("ahead-turn-{name}"));
        turn(&mut driven);
        driven.send(&Event::Tick);
        assert!(!driven.workspace.has_typed_ahead(), "{name}");
        // Nobody else gets it.
        let beside = driven.workspace.tabs[0].doc().view.text.to_string();
        assert_eq!(beside, "b\n", "{name}");
        back(&mut driven);
        held.open();
        driven.arrives();
        assert!(driven.whole_text() == text, "{name}");
        // From then on it counts again.
        driven.typed("y");
        assert!(driven.whole_text() == format!("y{text}"), "{name}");
    }
}

/// The ways to another part of the window, whose field gets "un" as far as it
/// has one.
const ELSEWHERE: [(&str, Act); 5] = [
    ("palette", |driven| {
        driven.run(Command::CommandPalette);
        driven.typed("un");
    }),
    ("tree", |driven| driven.choose_in_tree("b.txt")),
    ("name", |driven| {
        driven.run(Command::NewFile);
        driven.typed("un");
    }),
    ("panel", |driven| {
        driven.run(Command::FindInFolder);
        driven.typed("un");
    }),
    ("list", |driven| {
        driven.run(Command::FindInFolder);
        driven.search("un");
        assert!(driven.alt_down());
        assert!(driven.workspace.recall.is_some());
    }),
];

/// Who has the keys, what is open, and what its field holds.
fn part_with_the_keys(driven: &mut Driven) -> (Keys, [bool; 3], Option<String>) {
    let workspace = &mut driven.workspace;
    let open = [
        workspace.chooser.is_some(),
        workspace.field.is_some(),
        workspace.recall.is_some(),
    ];
    let field = workspace.field_of_the_keys();
    let field = field.map(|field| field.text());
    (workspace.keys, open, field)
}

#[test]
fn what_is_typed_ahead_counts_wherever_the_keys_are_by_then() {
    for (name, turn) in ELSEWHERE {
        let (_place, mut driven, mut held, text) = typed_for(&format!("ahead-part-{name}"));
        turn(&mut driven);
        let part = part_with_the_keys(&mut driven);
        assert!(!driven.workspace.is_in_text(), "{name}");
        assert!(
            part.2.as_deref().is_none_or(|field| field == "un"),
            "{name}"
        );
        held.open();
        driven.arrives();
        assert!(driven.whole_text() == format!("x{text}"), "{name}");
        // The part keeps the keys, and what one types there is its own.
        assert_eq!(part_with_the_keys(&mut driven), part, "{name}");
        driven.typed("d");
        assert!(driven.whole_text() == format!("x{text}"), "{name}");
    }
}

#[test]
fn a_box_that_is_typed_ahead_does_not_stay_over_what_one_went_on_to() {
    let (_place, mut driven, mut held, text) = typed_for("ahead-box");
    driven.run(Command::GoToLine);
    driven.typed("77");
    driven.choose_in_tree("b.txt");
    held.open();
    driven.arrives();
    let part = part_with_the_keys(&mut driven);
    assert_eq!(part, (Keys::Tree, [false; 3], None));
    assert_eq!(driven.line(), 1);
    assert!(driven.whole_text() == format!("x{text}"));
}

#[test]
fn a_box_that_is_typed_ahead_stays_open() {
    let (_place, mut driven, mut held, _) = typed_for("ahead-box-open");
    driven.run(Command::GoToLine);
    driven.typed("7");
    held.open();
    driven.arrives();
    let part = part_with_the_keys(&mut driven);
    assert_eq!(part, (Keys::Text, [true, false, false], Some("7".into())));
    driven.search("7");
    assert_eq!(driven.at(), ("a.txt".into(), 77));
}

#[test]
fn a_command_of_the_palette_comes_after_what_was_typed_ahead() {
    let (_place, mut driven, mut held, text) = typed_for("ahead-palette");
    driven.run(Command::CommandPalette);
    driven.search("Duplicate Line");
    assert!(driven.is_reading());
    held.open();
    driven.arrives();
    let (first, rest) = text.split_once('\n').expect("two lines");
    assert!(driven.whole_text() == format!("x{first}\nx{first}\n{rest}"));
}

#[test]
fn what_is_typed_ahead_is_for_the_place_where_one_was() {
    let text = numbered(50_000);
    let place = folder("ahead-places", &[("a.txt", &text), ("b.txt", "b\n")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.run(Command::SelectAll);
    driven.select("line 30000");
    driven.run(Command::GoToLine);
    driven.search("40000");
    driven.go_to_file(&place, "b.txt");
    driven.run(Command::CloseOtherTabs);
    let mut held = hold(&driven.workspace);
    assert!(driven.run(Command::Back));
    held.at();
    driven.typed("x");
    assert!(driven.is_reading() && driven.workspace.has_typed_ahead());
    assert!(driven.run(Command::Back));
    assert!(driven.is_reading());
    driven.typed("y");
    held.open();
    driven.arrives();
    assert_eq!(driven.at(), ("a.txt".into(), 30_000));
    assert!(driven.whole_text() == text.replacen("line 30000\n", "y\n", 1));
}

#[test]
fn what_is_typed_ahead_comes_before_what_follows_a_frame() {
    let (_place, mut driven, mut held, text) = typed_for("ahead-frame");
    // A click on the page means nothing in a text that does not show.
    driven.mouse(PRESS, 600.0, 400.0);
    driven.mouse(MouseAction::Release, 600.0, 400.0);
    held.open();
    driven.wait();
    // The text comes with a frame, and before the next event.
    driven.page();
    assert!(!driven.is_reading() && driven.workspace.has_typed_ahead());
    driven.click(600.0, 400.0);
    assert!(driven.whole_text() == format!("x{text}"));
    let line = driven.line();
    assert!(line > 5, "the click is in line {line}");
    driven.typed("y");
    let whole = driven.whole_text();
    let clicked = whole.lines().nth(line - 1).unwrap_or_default();
    assert!(whole.starts_with("xline 1\n") && clicked.contains('y'));
}

#[test]
fn a_save_that_is_typed_ahead_writes_what_was_typed_before_it() {
    let text = numbered(8_000);
    let place = folder("ahead-save", &[("a.txt", &text), ("b.txt", "b\n")]);
    place.write(FILE, "auto_save = false\n");
    let mut driven = empty_window(&place, Language::English);
    driven.open(&place, "b.txt");
    driven.typed("z");
    let mut held = hold(&driven.workspace);
    driven.open_path(place.join("a.txt"));
    held.at();
    driven.typed("x");
    driven.run(Command::Save);
    driven.typed("y");
    // The other file is saved at once, and this one when it can be.
    let on_disk = |name: &str| std::fs::read_to_string(place.join(name)).expect("the file");
    assert_eq!(on_disk("b.txt"), "zb\n");
    assert!(on_disk("a.txt") == text);
    held.open();
    driven.arrives();
    assert!(driven.whole_text() == format!("xy{text}"));
    assert!(on_disk("a.txt") == format!("x{text}"));
}

#[test]
fn what_is_typed_ahead_for_a_file_that_cannot_be_read_is_dropped() {
    let (_place, mut driven, mut held, text) = typed_for("ahead-fails");
    // It is not for the button of the page that comes.
    driven.key(Key::Enter);
    held.go_on(Err(ErrorKind::TimedOut.into()));
    driven.arrives();
    assert_eq!(driven.page().last().map(String::as_str), Some("Retry"));
    assert!(!driven.workspace.has_typed_ahead());
    // Enter is for the page now.
    driven.key(Key::Enter);
    held.at();
    driven.typed("y");
    held.open();
    driven.arrives();
    assert!(driven.whole_text() == format!("y{text}"));
}

#[test]
fn find_and_go_to_line_take_the_keys_from_the_tree_ahead_too() {
    for (command, typed) in [(Command::Find, "line 77"), (Command::GoToLine, "77\n")] {
        let (_place, mut driven, mut held, text) = typed_for("ahead-from-tree");
        driven.choose_in_tree("b.txt");
        driven.run(command);
        for character in typed.chars() {
            match character {
                '\n' => driven.key(Key::Enter),
                _ => driven.send(&Event::Text(character.to_string())),
            };
        }
        assert!(driven.is_reading() && driven.workspace.has_typed_ahead());
        held.open();
        driven.arrives();
        assert_eq!(driven.at(), ("a.txt".into(), 77), "{command:?}");
        // What was typed for the text before one went to the tree is there.
        assert!(driven.whole_text() == format!("x{text}"));
    }
}

/// It is about the file that is chosen there, and not about the one in front.
#[test]
fn the_history_of_a_file_in_the_tree_waits_for_no_other_text() {
    let (_place, mut driven, mut held, _) = typed_for("ahead-history");
    driven.choose_in_tree("b.txt");
    driven.run(Command::FileHistory);
    let shown = |driven: &Driven| {
        let tab = driven.workspace.tabs.active().expect("a tab");
        let file = tab.earlier().expect("the page").file();
        file.expect("a file").borrow().view.path.clone()
    };
    assert!(shown(&driven).is_some_and(|path| path.ends_with("b.txt")));
    held.open();
    driven.all_arrive();
    assert!(shown(&driven).is_some_and(|path| path.ends_with("b.txt")));
}

#[test]
fn what_is_typed_ahead_waits_in_its_own_window() {
    let text = numbered(8_000);
    let place = folder("ahead-windows", &[("a.txt", &text)]);
    let (mut first, mut held) = holding(&place);
    first.open_path(place.join("a.txt"));
    held.at();
    let mut second = first.beside(&place, "a.txt");
    first.typed("x");
    second.typed("y");
    held.open();
    first.arrives();
    assert!(first.whole_text() == format!("x{text}"));
    second.send(&Event::TextsChanged);
    assert!(second.whole_text() == format!("yx{text}"));
}

#[test]
fn what_is_typed_ahead_goes_to_the_place_that_its_window_stands_at() {
    let text = numbered(8_000);
    let ways: [Act; 2] = [
        // The place of a closed tab, and a line that another program names.
        |driven| assert!(driven.run(Command::ReopenClosedTab)),
        |driven| {
            driven.run(Command::ReopenClosedTab);
            let line = Wanted::Line(77);
            driven.workspace.show_wanted(line, &whole_window());
        },
    ];
    for (way, line) in ways.into_iter().zip([88, 77]) {
        let place = folder("ahead-place", &[("a.txt", &text)]);
        let mut first = Driven::new(&place);
        let mut second = first.beside(&place, "a.txt");
        second.run(Command::GoToLine);
        second.search("88");
        second.run(Command::CloseTab);
        let mut held = hold(&first.workspace);
        first.open_path(place.join("a.txt"));
        held.at();
        way(&mut second);
        assert!(second.is_reading());
        second.typed("y");
        held.open();
        // The other window brings the text.
        first.arrives();
        second.send(&Event::TextsChanged);
        assert_eq!(second.at(), ("a.txt".into(), line));
        let [old, new] = ["", "y"].map(|typed| format!("\n{typed}line {line}\n"));
        assert!(second.whole_text() == text.replacen(&old, &new, 1));
    }
}
