//! Tests of files whose change is held against the text beside the windows, and
//! of those that do not fit into the memory.

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::{content, outside};
use crate::reading::{Memory, Reader};
use crate::testing::{Held, Place};
use crate::ui::{Command, Event, Key, Language, Modifiers};
use crate::workspace::driven::{Driven, folder, numbered};
use crate::workspace::outside::Outside;

/// A window with the file `a.txt` of 20,000 lines open, whose changes are held
/// from now on, and its text.
fn opened(test: &str) -> (Place, Driven, Held, String) {
    let text = numbered(20_000);
    let place = folder(&format!("renewing-{test}"), &[("a.txt", &text)]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    assert!(driven.whole_text() == text);
    let held = driven.hold_active();
    (place, driven, held, text)
}

impl Driven {
    /// Holds what is read of the active file from now on before each block.
    fn hold_active(&self) -> Held {
        let held = Held::new();
        let reader = Reader::held(Memory::new(|_| None), &held);
        let tab = &self.workspace.tabs[self.workspace.tabs.active_index()];
        tab.doc_mut().reader = reader;
        held
    }

    /// Whether a change of the active file is held against its text.
    fn is_renewing(&self) -> bool {
        let doc = self.workspace.tabs[self.workspace.tabs.active_index()].doc();
        doc.renewal.is_some()
    }

    /// The time is over for which the active file is left alone.
    fn is_rested(&mut self) {
        let index = self.workspace.tabs.active_index();
        self.workspace.tabs[index].doc_mut().rests = Some(Instant::now());
        self.send(&Event::Tick);
    }

    /// Goes to the end of the text.
    fn go_to_end(&mut self) {
        self.send(&Event::Key {
            key: Key::End,
            modifiers: Modifiers {
                control: true,
                ..Modifiers::default()
            },
        });
    }
}

#[test]
fn a_file_keeps_its_old_text_until_the_new_one_is_there() {
    let (place, mut driven, mut held, old) = opened("old");
    let new = old.replace("line 500\n", "line five hundred\n");
    place.write("a.txt", &new);
    driven.platform.wake = None;
    driven.send(&Event::FilesChanged);
    assert_eq!(held.at(), 0);
    assert!(driven.is_renewing());
    // The window looks again soon, and one goes on in the old text.
    let wake = driven.platform.wake.expect("a wait");
    assert!(wake < Duration::from_millis(100), "{wake:?}");
    driven.go_to_end();
    assert_eq!(driven.line(), 20_001);
    assert!(driven.whole_text() == old);
    assert_eq!(driven.notice(), "");
    held.open();
    driven.is_renewed();
    assert!(driven.whole_text() == new);
    assert_eq!((driven.line(), outside(&driven)), (20_001, None));
    assert_eq!(driven.notice(), "");
    // That is one step of undo, after which the text differs from the file.
    driven.run(Command::Undo);
    assert!(driven.whole_text() == old);
    assert!(driven.workspace.active_view().expect("a tab").modified);
    driven.run(Command::Redo);
    assert!(driven.whole_text() == new);
    assert!(!driven.workspace.active_view().expect("a tab").modified);
}

#[test]
fn a_change_of_the_user_meanwhile_brings_the_bar() {
    let (place, mut driven, mut held, old) = opened("typed");
    let new = format!("theirs\n{old}");
    place.write("a.txt", &new);
    driven.send(&Event::FilesChanged);
    held.at();
    driven.typed("mine ");
    held.open();
    driven.is_renewed();
    let mine = format!("mine {old}");
    assert!(driven.whole_text() == mine);
    assert_eq!(outside(&driven), Some(Outside::Changed));
    // Reload keeps the bar until the text is there, and nothing is saved.
    let mut held = driven.hold_active();
    driven.press_notice("Reload");
    held.at();
    assert!(driven.whole_text() == mine);
    assert!(driven.notice().contains("Keep My Version"));
    driven.a_second_passes();
    assert!(content(&place, "a.txt").as_deref() == Some(&new));
    held.open();
    driven.is_renewed();
    assert!(driven.whole_text() == new);
    assert_eq!((driven.notice(), outside(&driven)), (String::new(), None));
    driven.run(Command::Undo);
    assert!(driven.whole_text() == mine);
}

#[test]
fn a_save_that_meets_the_change_ends_the_comparison() {
    let (place, mut driven, held, old) = opened("met");
    place.write("a.txt", format!("theirs\n{old}"));
    driven.send(&Event::FilesChanged);
    held.at();
    driven.typed("mine ");
    driven.a_second_passes();
    assert_eq!(outside(&driven), Some(Outside::Changed));
    assert!(!driven.is_renewing());
    held.go_on(Ok(()));
    held.assert_end();
}

#[test]
fn what_is_typed_after_reload_leaves_the_bar_and_the_text() {
    let (place, mut driven, _held, old) = opened("reload");
    driven.typed("one ");
    let new = format!("theirs\n{old}");
    place.write("a.txt", &new);
    driven.send(&Event::FilesChanged);
    assert_eq!(outside(&driven), Some(Outside::Changed));
    let mut held = driven.hold_active();
    driven.press_notice("Reload");
    held.at();
    driven.typed("two ");
    held.open();
    driven.is_renewed();
    assert!(driven.whole_text() == format!("one two {old}"));
    assert_eq!(outside(&driven), Some(Outside::Changed));
    assert!(driven.notice().contains("Reload"));
    // Keep Mine ends another one that runs, before the text is written.
    let held = driven.hold_active();
    driven.press_notice("Reload");
    held.at();
    driven.platform.held = Some(Vec::new());
    driven.press_notice("Keep My Version");
    assert!(!driven.is_renewing());
    held.go_on(Ok(()));
    held.assert_end();
    for write in driven.platform.held.take().expect("the write") {
        let event = write().expect("its end");
        driven.send(&event);
    }
    assert!(content(&place, "a.txt") == Some(format!("one two {old}")));
    assert_eq!((driven.notice(), outside(&driven)), (String::new(), None));
}

#[test]
fn a_file_that_does_not_fit_into_the_memory_keeps_its_old_text() {
    for (language, says) in [
        (
            Language::English,
            "Opening {path} requires about 681.1 kB of memory, but only 5 bytes are available.",
        ),
        (
            Language::SwissGerman,
            "Zum Öffnen von {path} werden etwa 681,1 kB Arbeitsspeicher benötigt, verfügbar sind \
             nur 5 Bytes.",
        ),
    ] {
        let (place, mut driven, _held, old) = opened("memory");
        driven.workspace.language = language;
        let free = Arc::new(AtomicU64::new(10));
        let left = Arc::clone(&free);
        let memory = Memory::new(move |_| Some(left.load(Ordering::SeqCst)));
        driven.workspace.tabs[0].doc_mut().reader = Reader::new(memory);
        let new = old.replace("line", "row");
        place.write("a.txt", &new);
        assert!(driven.send(&Event::FilesChanged));
        assert!(driven.whole_text() == old);
        assert_eq!(outside(&driven), Some(Outside::Changed));
        assert!(!driven.workspace.active_view().expect("a tab").modified);
        assert_eq!(driven.errors(), [""; 0]);
        // The same again tells nothing new.
        driven.send(&Event::FilesChanged);
        assert_eq!(outside(&driven), Some(Outside::Changed));
        // Reload tells why it brings nothing.
        let button = language.pick("Reload", "Neu laden").into_owned();
        driven.press_notice(&button);
        let path = place.join("a.txt").display().to_string();
        assert_eq!(driven.errors(), [says.replace("{path}", &path)]);
        assert!(driven.whole_text() == old);
        assert_eq!(outside(&driven), Some(Outside::Changed));
        // With more memory it does.
        free.store(1 << 30, Ordering::SeqCst);
        driven.press_notice(&button);
        assert!(driven.whole_text() == new);
        assert_eq!(outside(&driven), None);
        assert_eq!(driven.errors(), [""; 0]);
    }
}

#[test]
fn a_file_that_goes_on_changing_is_left_alone_between_two_looks() {
    let (place, mut driven, mut held, old) = opened("rests");
    held.open();
    driven.workspace.tabs[0].doc_mut().rests = Some(Instant::now() + Duration::from_secs(3600));
    place.write("a.txt", format!("{old}more\n"));
    assert_eq!(driven.workspace.reading_wait(), None);
    driven.send(&Event::FilesChanged);
    assert!(!driven.is_renewing());
    let wait = driven.workspace.reading_wait().expect("a wait");
    assert!(wait > Duration::from_mins(50), "{wait:?}");
    // The time is over.
    driven.is_rested();
    assert!(driven.is_renewing());
    driven.is_renewed();
    assert!(driven.whole_text() == format!("{old}more\n"));
    // It rests now, and nothing is to be looked at.
    let rests = driven.workspace.tabs[0].doc().rests;
    assert!(
        rests.is_some_and(
            |until| until > Instant::now().checked_sub(Duration::from_secs(60)).unwrap()
        )
    );
    assert!(!driven.workspace.tabs[0].doc().recheck);
    // What another program changes while the file is looked at is looked at
    // after that.
    let mut held = driven.hold_active();
    driven.is_rested();
    place.write("a.txt", format!("{old}more and more\n"));
    driven.send(&Event::FilesChanged);
    held.at();
    std::fs::remove_file(place.join("a.txt")).expect("removed");
    driven.send(&Event::FilesChanged);
    held.open();
    driven.is_renewed();
    assert!(driven.whole_text() == format!("{old}more and more\n"));
    assert_eq!(outside(&driven), None);
    driven.is_rested();
    assert_eq!(outside(&driven), Some(Outside::Gone));
}

#[test]
fn a_file_that_takes_long_to_open_leaves_the_window_its_old_text() {
    let (place, mut driven, _held, old) = opened("opens");
    let mut held = Held::early();
    let reader = Reader::held(Memory::new(|_| None), &held);
    driven.workspace.tabs[0].doc_mut().reader = reader;
    let new = format!("{old}more\n");
    place.write("a.txt", &new);
    driven.send(&Event::FilesChanged);
    held.at();
    assert!(driven.is_renewing() && driven.whole_text() == old);
    held.open();
    driven.is_renewed();
    assert!(driven.whole_text() == new);
}

#[test]
fn closing_the_tab_ends_it() {
    let (place, mut driven, held, old) = opened("closed");
    place.write("a.txt", format!("{old}more\n"));
    driven.send(&Event::FilesChanged);
    held.at();
    driven.run(Command::CloseTab);
    assert_eq!(driven.workspace.tab_count(), 0);
    held.go_on(Ok(()));
    held.assert_end();
}

#[test]
fn the_cursors_of_a_text_that_is_gone_do_not_come_back() {
    let place = folder("no-text-cursors", &[("a.txt", "one\ntwo\nthree\n")]);
    let mut first = Driven::new(&place);
    first.open(&place, "a.txt");
    let mut second = first.beside(&place, "a.txt");
    for window in [&mut second, &mut first] {
        window.go_to_end();
        assert_eq!(window.line(), 4);
    }
    // Another program makes it no text, and then a shorter one.
    for bytes in [&b"\0\xFF"[..], b"a\n"] {
        place.write("a.txt", bytes);
        first.send(&Event::FilesChanged);
    }
    for window in [&mut second, &mut first] {
        assert_eq!(window.whole_text(), "a\n");
        assert_eq!(window.line(), 1);
        assert_eq!(window.page()[0], "1 a");
    }
}

/// Nor do the places that the search bar remembers of it, such as the lines that it
/// searched, which can lie beyond the end of the other one.
#[test]
fn the_places_of_a_search_in_a_text_that_is_gone_do_not_come_back() {
    let place = folder("no-text-scope", &[("a.txt", "zero\none\none\none\none\n")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.select("one\none\none\n");
    driven.run(Command::Replace);
    driven.typed("one");
    driven.key(Key::Tab);
    driven.typed("two");
    driven.run(Command::ReplaceMatch);
    assert_eq!(driven.whole_text(), "zero\ntwo\none\none\none\n");
    driven.a_second_passes();
    for bytes in [&b"\0\xFF"[..], b"a\n"] {
        place.write("a.txt", bytes);
        driven.send(&Event::FilesChanged);
        driven.run(Command::FindNext);
    }
    assert_eq!(driven.whole_text(), "a\n");
}

#[test]
fn a_file_that_is_no_text_any_more_gets_its_page() {
    let (place, mut driven, mut held, old) = opened("no-text");
    let doc = Rc::clone(&driven.workspace.tabs[0].doc);
    let json = crate::lang::Language::Json;
    doc.borrow_mut().view.choose_language(json);
    let bytes = [old.as_bytes(), &[0, 0xFF]].concat();
    place.write("a.txt", &bytes);
    driven.send(&Event::FilesChanged);
    held.open();
    driven.is_renewed();
    let size = bytes.len() / 1000;
    let page = driven.page();
    assert!(
        page[0].starts_with("a.txt is not a text file ("),
        "{page:?} {size}"
    );
    // Undo does not bring the old text back into its place.
    driven.run(Command::Undo);
    assert_eq!(driven.page(), page);
    assert_eq!(driven.whole_text(), "");
    // It is one again.
    place.write("a.txt", &old);
    driven.is_rested();
    driven.send(&Event::FilesChanged);
    driven.workspace.settle_text(&doc);
    assert!(driven.whole_text() == old);
    assert_eq!(content(&place, "a.txt"), Some(old));
    // What the user chose for it still holds.
    assert_eq!(doc.borrow().view.language(), json);
}
