//! Tests of tabs that close while their texts are still being written:
//! a write that ends well, one that fails, and everything that can happen to
//! the text until then.

use crate::testing::Place;
use crate::ui::{App, Command, Event, Key, Language, Modifiers, SaveChoice};
use crate::workspace::driven::{Driven, close_at_once, folder, window};
use crate::workspace::{Keys, Workspace};

/// Three files.
const FILES: &[(&str, &str)] = &[("a.txt", "a\n"), ("b.txt", "b\n"), ("c.txt", "c\n")];

impl Driven {
    /// Holds back the writes from now on.
    fn hold_writes(&mut self) {
        self.platform.held = Some(Vec::new());
    }

    /// Ends the write that was held back longest, and hands its end to the
    /// window; the next ones are held back, too.
    fn end_write(&mut self) {
        let write = self.platform.held.as_mut().expect("held back").remove(0);
        let event = write().expect("its end");
        self.send(&event);
    }

    /// How many writes are held back.
    fn writes(&self) -> usize {
        self.platform.held.as_ref().map_or(0, Vec::len)
    }
}

/// A window with the folder of the test `test` and its files as tabs, in each
/// of which an x was typed; closing waits for no write, and the writes are
/// held back.
fn typed_in_all(test: &str) -> (Place, Driven) {
    let place = folder(test, FILES);
    let mut driven = Driven::new(&place);
    for (name, _) in FILES {
        driven.open(&place, name);
    }
    close_at_once(&driven.workspace);
    driven.hold_writes();
    for (name, _) in FILES {
        driven.go_to(name);
        driven.typed("x");
    }
    // The first two were saved when they lost the focus.
    while driven.writes() > 0 {
        driven.end_write();
    }
    for (name, _) in FILES {
        driven.go_to(name);
    }
    (place, driven)
}

/// What the file `name` of `place` holds.
fn content(place: &Place, name: &str) -> String {
    std::fs::read_to_string(place.join(name)).expect("a file")
}

#[test]
fn a_tab_goes_before_its_text_is_written() {
    let (place, mut driven) = typed_in_all("closing-goes");
    driven.run(Command::CloseTab);
    assert_eq!(driven.row(), ["a.txt", "[b.txt]"]);
    assert_eq!(content(&place, "c.txt"), "c\n");
    assert_eq!(driven.workspace.closing.len(), 1);
    // Nothing is written twice, whatever happens meanwhile.
    driven.a_second_passes();
    driven.send(&Event::FilesChanged);
    driven.run(Command::Save);
    assert_eq!(driven.writes(), 1);
    driven.end_write();
    assert_eq!(content(&place, "c.txt"), "xc\n");
    assert!(driven.workspace.closing.is_empty());
    assert_eq!(driven.row(), ["a.txt", "[b.txt]"]);
    assert_eq!(driven.platform.asked, [""; 0]);
    // The steps of undo are kept as those of any closed file.
    driven.run(Command::ReopenClosedTab);
    assert_eq!(driven.whole_text(), "xc\n");
    driven.run(Command::Undo);
    assert_eq!(driven.whole_text(), "c\n");
}

#[test]
fn what_was_typed_during_a_write_is_written_after_it() {
    let (place, mut driven) = typed_in_all("closing-again");
    driven.run(Command::Save);
    driven.typed("y");
    driven.run(Command::CloseTab);
    assert_eq!((driven.row().len(), driven.writes()), (2, 1));
    driven.end_write();
    assert_eq!(content(&place, "c.txt"), "xc\n");
    assert_eq!((driven.workspace.closing.len(), driven.writes()), (1, 1));
    driven.end_write();
    assert_eq!(content(&place, "c.txt"), "xyc\n");
    assert!(driven.workspace.closing.is_empty());
    // The same for what was undone.
    driven.run(Command::ReopenClosedTab);
    driven.typed("z");
    driven.run(Command::Save);
    driven.run(Command::Undo);
    driven.run(Command::CloseTab);
    assert_eq!((driven.row().len(), driven.writes()), (2, 1));
    driven.end_write();
    driven.end_write();
    assert_eq!(content(&place, "c.txt"), "xyc\n");
    assert!(driven.workspace.closing.is_empty());
}

#[test]
fn a_tab_whose_save_fails_late_comes_back_and_tells_why() {
    let (place, mut driven) = typed_in_all("closing-fails");
    driven.go_to("b.txt");
    driven.typed("y");
    let closed = driven.workspace.closed.len();
    driven.run(Command::CloseTab);
    assert_eq!(driven.row(), ["a.txt", "[c.txt]"]);
    driven.platform.disk.set_full(true);
    // Those of c.txt, which lost the focus, and of b.txt.
    assert_eq!(driven.writes(), 2);
    driven.end_write();
    driven.end_write();
    assert_eq!(driven.row(), ["a.txt", "[b.txt]", "c.txt"]);
    assert!(driven.notice().contains("no space left on the disk"));
    // No box, whose answer could be a key that the user is typing.
    assert_eq!(driven.platform.asked, [""; 0]);
    assert_eq!(driven.errors(), [""; 0]);
    assert!(driven.workspace.closing.is_empty());
    assert_eq!(driven.workspace.closed.len(), closed);
    // Its cursor is where it was, and its steps are there.
    driven.typed("z");
    assert_eq!(driven.whole_text(), "xyzb\n");
    // Closing it once more asks, and Cancel keeps it.
    driven.platform.held = None;
    driven.run(Command::CloseTab);
    assert_eq!(driven.platform.asked, ["Save the changes to b.txt?"]);
    assert_eq!(driven.row(), ["a.txt", "[b.txt]", "c.txt"]);
    driven.platform.disk.set_full(false);
    driven.press_notice("Retry");
    assert_eq!(content(&place, "b.txt"), "xyzb\n");
    driven.run(Command::CloseTab);
    assert_eq!(driven.row().len(), 2);
    assert_eq!(driven.platform.asked.len(), 1);
}

#[test]
fn a_tab_that_comes_back_interrupts_nobody() {
    type Act = fn(&mut Driven);
    let does: [(&str, Act); 6] = [
        ("types", |driven| driven.typed("y")),
        ("goes to the tree", |driven| {
            driven.workspace.keys = Keys::Tree;
        }),
        ("goes to another tab", |driven| driven.go_to("a.txt")),
        ("opens the palette", |driven| {
            driven.run(Command::CommandPalette);
        }),
        ("types a query", |driven| {
            driven.run(Command::Find);
        }),
        ("goes and comes back", |driven| {
            driven.go_to("a.txt");
            driven.go_to("b.txt");
        }),
    ];
    for (what, act) in does {
        let (_place, mut driven) = typed_in_all("closing-quiet");
        driven.run(Command::CloseTab);
        act(&mut driven);
        let active = driven.workspace.tabs[driven.workspace.tabs.active_index()].id;
        let look = driven.workspace.look();
        driven.platform.disk.set_full(true);
        driven.end_write();
        assert_eq!(driven.workspace.tab_count(), 3, "{what}");
        let workspace = &driven.workspace;
        assert_eq!(
            workspace.tabs[workspace.tabs.active_index()].id,
            active,
            "{what}"
        );
        assert_eq!(workspace.look(), look, "{what}");
        // Its tab tells that something is wrong with it.
        assert!(workspace.tabs[2].doc().is_stuck(), "{what}");
    }
    // One that stood before the active tab does so again.
    let (_place, mut driven) = typed_in_all("closing-before");
    driven.go_to("a.txt");
    driven.send(&Event::Tick);
    driven.end_write();
    driven.typed("y");
    driven.run(Command::CloseTab);
    driven.typed("y");
    driven.platform.disk.set_full(true);
    driven.end_write();
    assert_eq!(driven.row(), ["a.txt", "b.txt", "[c.txt]"]);
    // The search field of the tab behind it can have the keys already.
    let (_place, mut driven) = typed_in_all("closing-query");
    driven.go_to("b.txt");
    driven.run(Command::Find);
    driven.go_to("c.txt");
    driven.run(Command::CloseTab);
    driven.typed("q");
    driven.platform.disk.set_full(true);
    driven.end_write();
    assert_eq!(driven.row(), ["a.txt", "[b.txt]", "c.txt"]);
    // Where no tab is left, it shows behind the box that the user types in.
    let (_place, mut driven) = typed_in_all("closing-last");
    driven.run(Command::CloseTab);
    driven.run(Command::CloseAllTabs);
    driven.run(Command::CommandPalette);
    driven.platform.disk.set_full(true);
    driven.end_write();
    assert_eq!(driven.row(), ["[c.txt]"]);
    driven.typed("q");
    assert!(driven.workspace.chooser.is_some());
    assert_eq!(driven.whole_text(), "xc\n");
}

#[test]
fn the_places_in_a_tab_that_comes_back_go_with_its_lines_again() {
    let lines: String = (1..=200).map(|line| format!("line {line}\n")).collect();
    let place = folder("closing-places", &[("a.txt", "a\n"), ("b.txt", &lines)]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.open(&place, "b.txt");
    close_at_once(&driven.workspace);
    driven.hold_writes();
    driven.typed("x");
    // A jump from line 140 to the start of the text.
    driven.put(140, 140);
    let modifiers = Modifiers {
        control: true,
        ..Modifiers::default()
    };
    driven.send(&Event::Key {
        key: Key::Home,
        modifiers,
    });
    driven.run(Command::CloseTab);
    driven.platform.disk.set_full(true);
    driven.end_write();
    assert_eq!(driven.row(), ["a.txt", "[b.txt]"]);
    driven.key(Key::Enter);
    assert!(driven.run(Command::Back));
    assert_eq!(driven.line(), 141);
}

#[test]
fn tabs_that_come_back_one_by_one_stand_in_their_order() {
    let picks: [fn(usize) -> usize; 3] = [|_| 0, |count| count - 1, |count| count / 2];
    for (round, pick) in picks.into_iter().enumerate() {
        let (place, mut driven) = typed_in_all("closing-order");
        for (name, _) in FILES {
            driven.go_to(name);
            driven.typed("y");
        }
        driven.run(Command::CloseAllTabs);
        assert_eq!(driven.row(), [""; 0]);
        assert_eq!(driven.workspace.closing.len(), 3);
        driven.platform.disk.set_full(true);
        while driven.writes() > 0 {
            let write = pick(driven.writes());
            let write = driven.platform.held.as_mut().expect("held").remove(write);
            let event = write().expect("its end");
            driven.send(&event);
        }
        let tabs = driven.workspace.tabs.iter();
        let names: Vec<String> = tabs.map(|tab| tab.name(Language::English)).collect();
        assert_eq!(names, ["a.txt", "b.txt", "c.txt"], "{round}");
        assert_eq!(content(&place, "a.txt"), "xa\n");
        assert_eq!(driven.platform.asked, [""; 0]);
    }
}

#[test]
fn a_file_that_is_opened_again_meanwhile_goes_on_with_its_text() {
    for fails in [false, true] {
        let (place, mut driven) = typed_in_all("closing-reopened");
        driven.run(Command::CloseTab);
        driven.run(Command::ReopenClosedTab);
        assert_eq!(driven.whole_text(), "xc\n");
        assert_eq!(driven.row(), ["a.txt", "b.txt", "[c.txt]"]);
        assert!(driven.workspace.closing.is_empty());
        driven.typed("y");
        driven.platform.disk.set_full(fails);
        driven.end_write();
        assert_eq!(driven.workspace.tab_count(), 3);
        assert_eq!(driven.notice().is_empty(), !fails);
        driven.platform.disk.set_full(false);
        driven.run(Command::Save);
        driven.end_write();
        assert_eq!(content(&place, "c.txt"), "xyc\n");
        driven.run(Command::Undo);
        assert_ne!(driven.whole_text(), "xyc\n");
    }
}

#[test]
fn a_window_waits_for_the_writes_of_its_closed_tabs() {
    let (place, mut driven) = typed_in_all("closing-window");
    driven.run(Command::CloseTab);
    let writes = driven.platform.go_on();
    assert!(driven.workspace.close_requested(&mut driven.platform));
    // Their ends are still on the way, and say nothing new any more.
    assert_eq!(content(&place, "c.txt"), "xc\n");
    assert!(driven.workspace.closing.is_empty());
    for event in writes.join().expect("no panic") {
        assert!(
            !driven
                .workspace
                .handle_event(&event, &window(), &mut driven.platform)
        );
    }
    // One that fails is asked about like any other.
    for choice in [SaveChoice::Cancel, SaveChoice::Discard] {
        let (place, mut driven) = typed_in_all("closing-window-fails");
        driven.run(Command::CloseTab);
        driven.platform.disk.set_full(true);
        driven.platform.choice = Some(choice);
        let writes = driven.platform.go_on();
        let closes = driven.workspace.close_requested(&mut driven.platform);
        writes.join().expect("no panic");
        assert_eq!(closes, choice == SaveChoice::Discard);
        assert_eq!(driven.platform.asked, ["Save the changes to c.txt?"]);
        assert_eq!(driven.row(), ["a.txt", "b.txt", "[c.txt]"]);
        assert_eq!(content(&place, "c.txt"), "c\n");
    }
}

#[test]
fn a_text_that_changes_after_its_tab_closed_is_written_again() {
    let (place, mut driven) = typed_in_all("closing-replaced");
    driven.run(Command::CloseTab);
    // A replacing in the folder changes it like the other open texts.
    let writes = driven.platform.held.take().expect("the write");
    driven.replace_all("xc", "new");
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(content(&place, "c.txt"), "c\n");
    for write in writes {
        let event = write().expect("its end");
        driven.send(&event);
    }
    assert_eq!(content(&place, "c.txt"), "new\n");
    assert!(driven.workspace.closing.is_empty());
    assert_eq!(driven.row(), ["a.txt", "[b.txt]"]);
}

#[test]
fn a_write_of_another_window_counts_for_a_tab_that_closed_here() {
    for window_closes in [false, true] {
        let place = folder("closing-windows", FILES);
        let mut first = Driven::new(&place);
        first.open(&place, "a.txt");
        first.open(&place, "b.txt");
        let mut second = first.beside(&place, "b.txt");
        close_at_once(&first.workspace);
        second.hold_writes();
        second.typed("x");
        second.run(Command::Save);
        // The text shows in the other window, so this one lets go of it.
        second.run(Command::CloseTab);
        assert!(second.workspace.closing.is_empty());
        first.hold_writes();
        first.run(Command::CloseTab);
        assert_eq!(first.row(), ["[a.txt]"]);
        assert_eq!((first.workspace.closing.len(), first.writes()), (1, 0));
        first.platform.posted.clear();
        second.platform.posted.clear();
        let told = (first.workspace.id, Event::TextsChanged);
        if window_closes {
            // Nobody hears of the end of that write, so there is another one.
            second.workspace.closed(&mut second.platform);
            assert!(second.platform.posted.contains(&told));
            first.send(&told.1);
            assert_eq!((first.workspace.closing.len(), first.writes()), (1, 1));
            first.end_write();
        } else {
            second.end_write();
            assert_eq!(second.platform.posted, std::slice::from_ref(&told));
            assert_eq!(first.workspace.closing.len(), 1);
            first.send(&told.1);
            assert_eq!(first.writes(), 0);
        }
        assert!(first.workspace.closing.is_empty());
        assert_eq!(content(&place, "b.txt"), "xb\n");
    }
}

#[test]
fn a_tool_waits_until_the_text_of_its_tab_is_written() {
    let (place, mut driven) = typed_in_all("closing-tool");
    driven.send(&Event::OpenPaths {
        paths: vec![place.join("c.txt")],
        wait: Some(7),
        routed: false,
    });
    driven.run(Command::CloseTab);
    assert_eq!(driven.workspace.tab_count(), 2);
    assert_eq!(driven.platform.released, [0_u64; 0]);
    driven.end_write();
    assert_eq!(driven.platform.released, [7]);
}

#[test]
fn another_program_at_the_file_brings_the_tab_back_with_its_bar() {
    let (place, mut driven) = typed_in_all("closing-outside");
    driven.run(Command::CloseTab);
    place.write("c.txt", "theirs, longer\n");
    driven.end_write();
    assert_eq!(driven.row(), ["a.txt", "b.txt", "[c.txt]"]);
    assert_eq!(content(&place, "c.txt"), "theirs, longer\n");
    driven.press_notice("Keep My Version");
    driven.end_write();
    assert_eq!(content(&place, "c.txt"), "xc\n");
}

#[test]
fn a_text_is_written_before_its_file_gets_another_name() {
    let (place, mut driven) = typed_in_all("closing-renamed");
    driven.run(Command::CloseTab);
    let writes = driven.platform.go_on();
    driven.rename("c.txt", "d");
    writes.join().expect("no panic");
    assert_eq!(content(&place, "d.txt"), "xc\n");
    assert!(!place.join("c.txt").exists());
    assert!(driven.workspace.closing.is_empty());
    // The trash gets the text, too.
    let (place, mut driven) = typed_in_all("closing-trashed");
    driven.run(Command::CloseTab);
    let writes = driven.platform.go_on();
    driven.choose_in_tree("c.txt");
    driven.key(Key::Delete);
    writes.join().expect("no panic");
    assert_eq!(driven.platform.trashed, [place.join("c.txt")]);
    assert!(!place.join("c.txt").exists());
    assert!(driven.workspace.closing.is_empty());
}

#[test]
fn another_text_can_take_the_file_of_a_tab_that_closed() {
    for fails in [false, true] {
        let (place, mut driven) = typed_in_all("closing-save-as");
        driven.run(Command::CloseTab);
        driven.platform.disk.set_full(fails);
        driven.platform.save_as = Some(place.join("c.txt"));
        // The dialog keeps the end of the write away from the window.
        let writes = driven.platform.go_on();
        assert!(driven.run(Command::SaveAs));
        writes.join().expect("no panic");
        assert_eq!(driven.errors().len(), usize::from(fails));
        assert!(driven.workspace.closing.is_empty());
        if fails {
            // The box says that another tab has it, and that one comes back.
            assert_eq!(driven.row(), ["a.txt", "b.txt", "[c.txt]"]);
            assert_eq!(content(&place, "c.txt"), "c\n");
        } else {
            assert_eq!(driven.row(), ["a.txt", "[c.txt]"]);
            assert_eq!(content(&place, "c.txt"), "xb\n");
        }
    }
}

#[test]
fn a_window_that_nobody_asked_drops_its_closed_tabs() {
    let (_place, mut driven) = typed_in_all("closing-dropped");
    driven.run(Command::CloseTab);
    driven.workspace.closed(&mut driven.platform);
    assert!(driven.workspace.closing.is_empty() && driven.workspace.tabs.is_empty());
    let editor = std::rc::Rc::clone(&driven.workspace.editor);
    driven.workspace = Workspace::new();
    assert_eq!(editor.borrow().documents().count(), 0);
}
