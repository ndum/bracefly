//! Tests of saving through the window: the bytes that arrive in a file, what
//! its encoding cannot hold, Save As and the question before a tab closes.

use std::path::PathBuf;
use std::time::Duration;

use crate::encoding::Encoding;
use crate::file::{Lock, TextFile, WriteError};
use crate::system_error::SystemError;
use crate::testing::Place;
use crate::ui::{App, Command, Event, Key, Language, SaveChoice};
use crate::workspace::Workspace;
use crate::workspace::driven::{Driven, empty_window, folder};

mod by_hand;
mod tidying;

/// A window with the folder of the test `test`, in which the file `name`
/// with `bytes` is open.
fn opened(test: &str, name: &str, bytes: &[u8]) -> (Place, Driven) {
    let place = folder(test, &[]);
    place.write(name, bytes);
    let mut driven = Driven::new(&place);
    driven.open(&place, name);
    (place, driven)
}

/// The bytes of the file `name` of `place`.
fn bytes(place: &Place, name: &str) -> Vec<u8> {
    std::fs::read(place.join(name)).expect("a file")
}

impl Driven {
    /// Lets the next dialog of Save As give the file `name` of `place`.
    fn will_name(&mut self, place: &Place, name: &str) {
        self.platform.save_as = Some(place.join(name));
    }

    /// The paths that the dialogs of Save As suggested since the last call.
    fn suggested(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.platform.suggested)
    }

    /// Runs the writes that were held back, with what follows from their
    /// ends, and holds back no more; returns how many there were.
    fn release(&mut self) -> usize {
        let writes = self.platform.held.take().expect("writes held back");
        let count = writes.len();
        for write in writes {
            let event = write().expect("its end");
            self.send(&event);
        }
        count
    }

    /// The name of the active tab and whether it has unsaved changes.
    fn file_state(&self) -> (String, bool) {
        let tab = &self.workspace.tabs[self.workspace.tabs.active_index()];
        (tab.name(self.workspace.language), tab.doc().view.modified)
    }
}

#[test]
fn saving_writes_the_file_and_clears_the_marker() {
    let (place, mut driven) = opened("save", "bom.txt", b"\xEF\xBB\xBFa\r\nb");
    assert_eq!(driven.workspace.title(), "bom.txt - Bracefly");
    driven.key(Key::Right);
    driven.key(Key::Enter);
    assert_eq!(driven.workspace.title(), "*bom.txt - Bracefly");
    driven.run(Command::Save);
    assert_eq!(driven.workspace.title(), "bom.txt - Bracefly");
    assert_eq!(bytes(&place, "bom.txt"), b"\xEF\xBB\xBFa\r\n\r\nb");
    // Nothing is left to save, so nothing is asked.
    assert!(driven.workspace.close_requested(&mut driven.platform));
    assert!(driven.platform.asked.is_empty());
}

#[test]
fn a_text_above_twenty_megabytes_waits_a_second_longer() {
    let line = "a line of forty characters and its end.\n";
    let text = line.repeat(20_000_000 / line.len());
    let (_place, mut driven) = opened("saving-large", "a.txt", text.as_bytes());
    // One character makes it longer than that.
    driven.platform.wake = None;
    driven.typed("x");
    let wait = driven.platform.wake.expect("a wait for the save");
    let second = Duration::from_secs(1);
    assert!(wait > second && wait <= 2 * second, "{wait:?}");
}

#[test]
fn a_file_keeps_its_encoding_and_every_byte_that_was_not_changed() {
    let texts: [(&[u8], &[u8]); 5] = [
        (b"Gr\xF6sse \x80 \x81\r\n", b"\xE4Gr\xF6sse \x80 \x81\r\n"),
        (
            b"\xFF\xFEa\x00\r\x00\n\x00\x3D\xD8\x00\xDE",
            b"\xFF\xFE\xE4\x00a\x00\r\x00\n\x00\x3D\xD8\x00\xDE",
        ),
        (
            b"\xFE\xFF\x00a\x00\n\xD8\x3D\xDE\x00",
            b"\xFE\xFF\x00\xE4\x00a\x00\n\xD8\x3D\xDE\x00",
        ),
        (b"\xEF\xBB\xBFa\n", b"\xEF\xBB\xBF\xC3\xA4a\n"),
        (b"a\xC3\xB6\x00\n", b"\xC3\xA4a\xC3\xB6\x00\n"),
    ];
    for (before, after) in texts {
        let (place, mut driven) = opened("encodings", "a.txt", before);
        driven.typed("\u{E4}");
        driven.a_second_passes();
        assert_eq!(bytes(&place, "a.txt"), after);
        assert!(!driven.file_state().1);
        // Undo and the next save bring the old bytes back.
        driven.run(Command::Undo);
        driven.a_second_passes();
        assert_eq!(bytes(&place, "a.txt"), before);
    }
}

#[test]
fn a_character_that_the_encoding_lacks_stops_saving_until_it_is_gone() {
    let (place, mut driven) = opened("lacks", "a.txt", b"Gr\xF6sse\n");
    driven.typed("\u{3A9}");
    driven.a_second_passes();
    let bar = "Windows-1252 cannot represent the character \u{201C}Ω\u{201D} (line 1). The file \
               was not saved. Save as UTF-8";
    assert_eq!(driven.notice(), bar);
    assert_eq!(bytes(&place, "a.txt"), b"Gr\xF6sse\n");
    assert!(driven.workspace.tabs[0].doc().is_stuck());
    // Nothing is tried again before the next change.
    driven.platform.held = Some(Vec::new());
    driven.a_second_passes();
    assert!(
        driven
            .platform
            .held
            .take()
            .is_some_and(|held| held.is_empty())
    );
    // That is due like any other, and the character is still there.
    driven.typed("x");
    assert!(driven.workspace.tabs[0].doc().unsaved.is_some());
    driven.a_second_passes();
    assert_eq!(driven.notice(), bar);
    assert_eq!(driven.workspace.tabs[0].doc().unsaved, None);
    // Without it the file is saved, and the bar goes.
    for _ in 0..2 {
        driven.key(Key::Backspace);
    }
    driven.typed("a");
    driven.a_second_passes();
    assert_eq!(driven.notice(), "");
    assert_eq!(bytes(&place, "a.txt"), b"aGr\xF6sse\n");
    // It goes at once when Undo comes back to what the file holds.
    driven.key(Key::Right);
    driven.typed("\u{3A9}");
    driven.a_second_passes();
    assert_eq!(driven.notice(), bar);
    driven.run(Command::Undo);
    assert_eq!(driven.notice(), "");
    assert_eq!(driven.file_state(), ("a.txt".to_owned(), false));
    assert_eq!(driven.errors(), [""; 0]);
}

#[test]
fn save_as_utf_8_keeps_the_character() {
    let (place, mut driven) = opened("lacks-utf-8", "a.txt", b"Gr\xF6sse\n");
    driven.typed("\u{3A9}");
    driven.run(Command::Save);
    // The bar goes at once, because UTF-8 has the character.
    driven.platform.held = Some(Vec::new());
    driven.press_notice("Save as UTF-8");
    assert_eq!(driven.notice(), "");
    assert_eq!(bytes(&place, "a.txt"), b"Gr\xF6sse\n");
    assert_eq!(driven.release(), 1);
    assert_eq!(driven.notice(), "");
    assert_eq!(driven.file_state(), ("a.txt".to_owned(), false));
    assert_eq!(bytes(&place, "a.txt"), "\u{3A9}Gr\u{F6}sse\n".as_bytes());
    // From then on that is its encoding.
    driven.typed("\u{3A9}");
    driven.a_second_passes();
    assert_eq!(
        bytes(&place, "a.txt"),
        "\u{3A9}\u{3A9}Gr\u{F6}sse\n".as_bytes()
    );
}

#[test]
fn save_as_gives_the_text_another_file_and_the_tab_its_name() {
    let (place, mut driven) = opened("save-as", "a.txt", b"Gr\xF6sse\n");
    driven.typed("fn x");
    driven.will_name(&place, "sub/b.rs");
    std::fs::create_dir(place.join("sub")).expect("a folder");
    assert!(driven.run(Command::SaveAs));
    assert_eq!(driven.suggested(), [place.join("a.txt")]);
    assert_eq!(bytes(&place, "a.txt"), b"Gr\xF6sse\n");
    assert_eq!(bytes(&place, "sub/b.rs"), b"fn xGr\xF6sse\n");
    assert_eq!(driven.file_state(), ("b.rs".to_owned(), false));
    let view_language = driven.workspace.active_view().map(|view| view.language());
    assert_eq!(view_language, Some(crate::lang::Language::Rust));
    // What is typed from then on goes there, and Undo stops at what was
    // saved.
    driven.typed("y");
    driven.a_second_passes();
    assert_eq!(bytes(&place, "sub/b.rs"), b"fn xyGr\xF6sse\n");
    driven.run(Command::Undo);
    assert_eq!(driven.whole_text(), "fn xGr\u{F6}sse\n");
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"Gr\xF6sse\n");
    // A change by another program is noticed there and no longer here.
    place.write("a.txt", "theirs");
    assert_eq!(driven.whole_text(), "fn xGr\u{F6}sse\n");
    place.write("sub/b.rs", "theirs, longer\n");
    driven.send(&Event::FilesChanged);
    assert_eq!(driven.whole_text(), "theirs, longer\n");
    // The new file is the one used last, and the old one that before it.
    let history = &driven.workspace.history;
    assert_eq!(history[0], place.join("sub").join("b.rs"));
    let recent = driven.workspace.editor.borrow().recent_paths[0].clone();
    assert_eq!(recent, history[0]);
    // The next dialog starts with that file.
    driven.platform.save_as = None;
    driven.run(Command::SaveAs);
    assert_eq!(driven.suggested(), [place.join("sub").join("b.rs")]);
    driven.run(Command::RecentFiles);
    assert_eq!(driven.workspace.listed_names(), ["a.txt"]);
    assert_eq!(driven.errors(), [""; 0]);
}

#[test]
fn save_as_with_the_name_of_the_file_is_a_save() {
    let (place, mut driven) = opened("save-as-own", "a.txt", b"one\n");
    driven.typed("x");
    driven.will_name(&place, "A.TXT");
    if !cfg!(windows) {
        driven.will_name(&place, "a.txt");
    }
    assert!(driven.run(Command::SaveAs));
    assert_eq!(bytes(&place, "a.txt"), b"xone\n");
    assert_eq!(driven.file_state(), ("a.txt".to_owned(), false));
    // Without a file in the dialog nothing happens.
    driven.typed("y");
    driven.platform.save_as = None;
    driven.run(Command::SaveAs);
    assert_eq!(bytes(&place, "a.txt"), b"xone\n");
    assert_eq!(driven.file_state(), ("a.txt".to_owned(), true));
    // Neither without a tab.
    driven.run(Command::Save);
    driven.run(Command::CloseTab);
    driven.suggested();
    assert!(!driven.run(Command::SaveAs));
    assert!(driven.suggested().is_empty());
}

#[test]
fn save_as_leaves_a_file_that_another_tab_shows() {
    let place = folder("save-as-open", &[("a.txt", "one\n"), ("b.txt", "two\n")]);
    for is_elsewhere in [false, true] {
        let mut driven = Driven::new(&place);
        let editor = std::rc::Rc::clone(&driven.workspace.editor);
        let mut other = Driven::of(Workspace::with_editor(editor));
        if is_elsewhere {
            other.open(&place, "b.txt");
        } else {
            driven.open(&place, "b.txt");
        }
        driven.open(&place, "a.txt");
        driven.typed("x");
        driven.will_name(&place, "b.txt");
        assert!(driven.run(Command::SaveAs));
        let message = format!(
            "{}: The file is open in another tab. Close that tab first, or choose another name.",
            place.join("b.txt").display()
        );
        assert_eq!(driven.errors(), [message], "{is_elsewhere}");
        assert_eq!(driven.file_state(), ("a.txt".to_owned(), true));
        assert_eq!(bytes(&place, "a.txt"), b"one\n");
        assert_eq!(bytes(&place, "b.txt"), b"two\n");
        // Once that tab is closed, the name is free, and what is there is
        // replaced: the dialog of the system asks about that.
        if is_elsewhere {
            other.run(Command::CloseTab);
        } else {
            driven.workspace.remove(0, true);
        }
        driven.run(Command::SaveAs);
        assert_eq!(driven.file_state(), ("b.txt".to_owned(), false));
        assert_eq!(bytes(&place, "b.txt"), b"xone\n");
        assert_eq!(driven.errors(), [""; 0]);
        place.write("b.txt", "two\n");
    }
}

#[test]
fn a_save_as_that_fails_changes_nothing() {
    let (place, mut driven) = opened("save-as-fails", "a.txt", b"Gr\xF6sse\n");
    driven.typed("x");
    // A folder that is not there.
    driven.will_name(&place, "missing/b.txt");
    assert!(driven.run(Command::SaveAs));
    let errors = driven.errors();
    let path = place.join("missing").join("b.txt");
    let start = format!("{}: ", path.display());
    assert!(
        errors.len() == 1 && errors[0].starts_with(&start) && errors[0].len() > start.len(),
        "{errors:?}"
    );
    // A file that is protected from it.
    place.write("c.txt", "theirs");
    let protected = place.join("c.txt");
    let mut permissions = std::fs::metadata(&protected).expect("c.txt").permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&protected, permissions).expect("protected");
    driven.will_name(&place, "c.txt");
    driven.workspace.language = Language::SwissGerman;
    driven.run(Command::SaveAs);
    let message = format!(
        "{}: Die Datei ist schreibgesch\u{FC}tzt.",
        protected.display()
    );
    assert_eq!(driven.errors(), [message]);
    assert_eq!(bytes(&place, "c.txt"), b"theirs");
    Lock::remove(&protected).expect("no longer protected");
    // A character that the encoding lacks: the text keeps its encoding.
    driven.typed("\u{3A9}");
    driven.will_name(&place, "d.txt");
    driven.run(Command::SaveAs);
    let message = format!(
        "{}: Windows-1252 kann das Zeichen «Ω» nicht darstellen (Zeile 1).",
        place.join("d.txt").display()
    );
    assert_eq!(driven.errors(), [message]);
    assert!(!place.join("d.txt").exists());
    // The tab is what it was, and its file is saved as before.
    assert_eq!(driven.file_state(), ("a.txt".to_owned(), true));
    assert_eq!(driven.workspace.tabs[0].doc().failure, None);
    driven.key(Key::Backspace);
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"xGr\xF6sse\n");
}

#[test]
fn save_as_leads_out_of_what_is_wrong_with_the_file() {
    let (place, mut driven) = opened("save-as-out", "a.txt", b"one\n");
    driven.typed("x");
    // Another program changed the file meanwhile.
    place.write("a.txt", "theirs, longer\n");
    driven.send(&Event::FilesChanged);
    assert!(driven.notice().starts_with("The file was changed by"));
    driven.will_name(&place, "b.txt");
    driven.run(Command::SaveAs);
    assert_eq!(driven.notice(), "");
    assert_eq!(bytes(&place, "a.txt"), b"theirs, longer\n");
    assert_eq!(bytes(&place, "b.txt"), b"xone\n");
    // A save failed.
    driven.typed("y");
    let failure = WriteError::System(SystemError::Full);
    driven.workspace.tabs[0].doc_mut().failure = Some(failure);
    assert_eq!(
        driven.notice(),
        "The file could not be saved: no space left on the disk. Retry Save As\u{2026}"
    );
    driven.will_name(&place, "c.txt");
    driven.press_notice("Save As\u{2026}");
    assert_eq!(driven.notice(), "");
    assert_eq!(driven.file_state(), ("c.txt".to_owned(), false));
    assert_eq!(bytes(&place, "c.txt"), b"xyone\n");
    // An encoding was refused.
    driven.typed("\u{3A9}");
    driven.run(Command::ChangeEncoding);
    driven.search("1252");
    assert!(
        driven
            .notice()
            .starts_with("Windows-1252 cannot represent the character")
    );
    driven.will_name(&place, "d.txt");
    driven.run(Command::SaveAs);
    assert_eq!(driven.notice(), "");
    assert_eq!(bytes(&place, "d.txt"), "xy\u{3A9}one\n".as_bytes());
}

#[test]
fn both_windows_learn_the_new_name() {
    let place = folder("save-as-windows", &[("a.txt", "one\n")]);
    let mut first = Driven::new(&place);
    let editor = std::rc::Rc::clone(&first.workspace.editor);
    let mut second = Driven::of(Workspace::with_editor(editor));
    for driven in [&mut first, &mut second] {
        driven.open(&place, "a.txt");
        driven.send(&Event::Tick);
    }
    first.platform.posted.clear();
    // Nothing but the name is another one.
    first.will_name(&place, "b.txt");
    first.run(Command::SaveAs);
    let told = (second.workspace.id, Event::TextsChanged);
    assert_eq!(first.platform.posted, [told]);
    assert_eq!(second.file_state(), ("b.txt".to_owned(), false));
}

#[test]
fn a_reload_ends_what_was_wrong_with_the_text_before() {
    let (place, mut driven) = opened("reload-ends", "a.txt", "\u{3A9}\n".as_bytes());
    // An encoding was refused.
    driven.run(Command::ChangeEncoding);
    driven.search("1252");
    assert!(
        driven
            .notice()
            .starts_with("Windows-1252 cannot represent the character")
    );
    place.write("a.txt", "theirs\n");
    driven.send(&Event::FilesChanged);
    assert_eq!(driven.notice(), "");
    // A save failed, and then the file changed.
    driven.typed("x");
    let failure = WriteError::System(SystemError::Full);
    driven.workspace.tabs[0].doc_mut().failure = Some(failure);
    place.write("a.txt", "theirs, longer\n");
    driven.send(&Event::FilesChanged);
    driven.press_notice("Reload");
    assert_eq!(driven.notice(), "");
    // Changes are saved by themselves again.
    driven.to_start();
    driven.typed("y");
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"ytheirs, longer\n");
}

#[test]
fn the_end_of_a_write_of_the_old_file_says_nothing_about_the_new_one() {
    let (place, mut driven) = opened("save-as-late", "a.txt", b"one\n");
    driven.typed("x");
    driven.platform.held = Some(Vec::new());
    driven.run(Command::Save);
    driven.typed("y");
    // One more is asked for, to follow it.
    driven.run(Command::Save);
    driven.will_name(&place, "b.txt");
    driven.run(Command::SaveAs);
    driven.typed("z");
    assert_eq!(driven.file_state(), ("b.txt".to_owned(), true));
    let stamp = driven.workspace.tabs[0].doc().stamp;
    assert_eq!(driven.release(), 1);
    assert_eq!(bytes(&place, "a.txt"), b"xone\n");
    assert_eq!(driven.workspace.tabs[0].doc().stamp, stamp);
    assert_eq!(driven.file_state(), ("b.txt".to_owned(), true));
    // The new file is written once and not a second time after that.
    driven.platform.held = Some(Vec::new());
    driven.a_second_passes();
    let write = driven.platform.held.as_mut().and_then(Vec::pop);
    let ends = write.expect("the write")().expect("its end");
    driven.send(&ends);
    assert_eq!(driven.release(), 0);
    assert_eq!(bytes(&place, "b.txt"), b"xyzone\n");
    assert_eq!(bytes(&place, "a.txt"), b"xone\n");
}

#[test]
fn a_write_that_a_newer_one_overtook_says_nothing_about_the_text() {
    let (place, mut driven) = opened("overtaken", "a.txt", b"one\n");
    driven.typed("x");
    driven.platform.held = Some(Vec::new());
    driven.run(Command::Save);
    // Another text of the file was written after this one began.
    let (writer, number, newer) = {
        let mut editor = driven.workspace.editor.borrow_mut();
        let writer = editor.writer(&driven.platform);
        let newer = TextFile::decode(b"newer\n").expect("text");
        (writer, editor.next_write(), newer)
    };
    let written = writer.write(&newer, &place.join("a.txt"), number, None);
    assert!(written.is_ok_and(|stamp| stamp.is_some()));
    assert_eq!(driven.release(), 1);
    assert_eq!(bytes(&place, "a.txt"), b"newer\n");
    assert!(driven.workspace.tabs[0].doc().saving.is_none());
    assert_eq!(driven.file_state(), ("a.txt".to_owned(), true));
}

#[test]
fn a_second_save_leaves_a_file_alone_that_went_during_the_first() {
    let (place, mut driven) = opened("overtaken-gone", "a.txt", b"one\n");
    driven.typed("x");
    driven.platform.held = Some(Vec::new());
    driven.run(Command::Save);
    driven.typed("y");
    driven.run(Command::Save);
    std::fs::remove_file(place.join("a.txt")).expect("removed");
    assert_eq!(driven.release(), 1);
    // The bar asks first.
    assert!(!place.join("a.txt").exists());
    let asks = "The file was deleted or moved by another program. Save";
    assert_eq!(driven.notice(), asks);
    driven.run(Command::Save);
    assert_eq!(bytes(&place, "a.txt"), b"xyone\n");
}

#[test]
fn a_new_text_is_saved_under_the_chosen_name() {
    let place = folder("save-new", &[]);
    let mut driven = Driven::new(&place);
    driven.workspace.add_new(super::Document::default());
    driven.typed("neu");
    // Save asks for the name, in the folder of the window.
    assert!(driven.run(Command::Save));
    assert_eq!(driven.suggested(), [place.join("Untitled")]);
    assert_eq!(driven.file_state(), ("Untitled".to_owned(), true));
    driven.will_name(&place, "neu.txt");
    assert!(driven.run(Command::Save));
    assert_eq!(bytes(&place, "neu.txt"), b"neu");
    assert_eq!(driven.file_state(), ("neu.txt".to_owned(), false));
    // The tab is the file's from now on.
    driven.send(&Event::Dropped(vec![place.join("neu.txt")]));
    assert_eq!(driven.workspace.tabs.len(), 1);
    driven.typed("er");
    driven.a_second_passes();
    assert_eq!(bytes(&place, "neu.txt"), b"neuer");
}

#[test]
fn a_new_text_that_closes_is_asked_about() {
    let place = folder("save-close", &[]);
    for choice in [SaveChoice::Cancel, SaveChoice::Discard, SaveChoice::Save] {
        let mut driven = Driven::new(&place);
        driven.workspace.add_new(super::Document::default());
        // An empty one has nothing to save.
        assert!(driven.workspace.close_requested(&mut driven.platform));
        assert!(driven.platform.asked.is_empty());
        driven.typed("neu");
        driven.platform.choice = Some(choice);
        let closes = driven.workspace.close_requested(&mut driven.platform);
        // Without a name the text stays open.
        assert_eq!(closes, choice == SaveChoice::Discard, "{choice:?}");
        assert_eq!(driven.platform.asked, ["Save the changes to Untitled?"]);
        driven.will_name(&place, "neu.txt");
        let closes = driven.workspace.close_requested(&mut driven.platform);
        assert_eq!(closes, choice != SaveChoice::Cancel, "{choice:?}");
        let is_saved = place.join("neu.txt").exists();
        assert_eq!(is_saved, choice == SaveChoice::Save, "{choice:?}");
    }
    assert_eq!(bytes(&place, "neu.txt"), b"neu");
}

#[test]
fn a_new_text_has_a_name_in_the_language_of_the_interface() {
    let place = folder("save-german", &[]);
    let mut driven = empty_window(&place, Language::SwissGerman);
    driven.run(Command::NewFile);
    assert_eq!(driven.workspace.label(0), "Unbenannt");
    driven.typed("neu");
    assert_eq!(App::title(&driven.workspace), "*Unbenannt - Bracefly");
    // So have the question before it closes and the dialog that names it.
    driven.platform.choice = Some(SaveChoice::Save);
    driven.run(Command::CloseTab);
    let asked = "Änderungen an Unbenannt speichern?";
    assert_eq!(driven.platform.asked, [asked]);
    assert_eq!(driven.suggested(), [PathBuf::from("Unbenannt")]);
}

#[test]
fn a_tab_whose_text_cannot_be_saved_closes_only_when_the_user_says_so() {
    let (place, mut driven) = opened("close-lacks", "a.txt", b"Gr\xF6sse\n");
    driven.typed("\u{3A9}");
    // The save that comes first fails, and so does the one of the question.
    driven.platform.choice = Some(SaveChoice::Save);
    driven.run(Command::CloseTab);
    assert_eq!(driven.platform.asked, ["Save the changes to a.txt?"]);
    assert_eq!(driven.workspace.tabs.len(), 1);
    assert!(
        driven
            .notice()
            .starts_with("Windows-1252 cannot represent the character")
    );
    assert!(driven.suggested().is_empty());
    // One that another program changed is written over on Save.
    driven.key(Key::Backspace);
    driven.typed("x");
    place.write("a.txt", "theirs, longer\n");
    driven.send(&Event::FilesChanged);
    driven.run(Command::CloseTab);
    assert_eq!(driven.platform.asked, ["Save the changes to a.txt?"; 2]);
    assert!(driven.workspace.tabs.is_empty());
    assert_eq!(bytes(&place, "a.txt"), b"xGr\xF6sse\n");
}

#[test]
fn keep_mine_shows_why_the_text_cannot_be_saved() {
    let (place, mut driven) = opened("keep-lacks", "a.txt", b"Gr\xF6sse\n");
    driven.typed("\u{3A9}");
    place.write("a.txt", "theirs, longer\n");
    driven.send(&Event::FilesChanged);
    driven.press_notice("Keep My Version");
    assert!(
        driven
            .notice()
            .starts_with("Windows-1252 cannot represent the character")
    );
    assert_eq!(bytes(&place, "a.txt"), b"theirs, longer\n");
    // The decision counts: the next save writes over what is there.
    driven.send(&Event::FilesChanged);
    assert!(
        driven
            .notice()
            .starts_with("Windows-1252 cannot represent the character")
    );
    driven.key(Key::Backspace);
    driven.typed("x");
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"xGr\xF6sse\n");
    assert_eq!(driven.notice(), "");
}

#[test]
fn a_file_that_cannot_be_read_is_told_with_the_reason() {
    let place = folder("unreadable", &[]);
    let mut driven = Driven::new(&place);
    let path = place.join("missing.txt");
    for (language, told) in [
        (Language::English, "The file could not be read: "),
        (
            Language::SwissGerman,
            "Die Datei konnte nicht gelesen werden: ",
        ),
    ] {
        driven.workspace.language = language;
        driven.send(&Event::Dropped(vec![path.clone()]));
        let errors = driven.errors();
        let start = format!("{}: {told}", path.display());
        assert!(
            errors.len() == 1 && errors[0].starts_with(&start) && errors[0].len() > start.len(),
            "{errors:?}"
        );
        assert!(driven.workspace.tabs.is_empty());
    }
}

#[test]
fn what_cannot_be_opened_at_the_start_is_told_in_the_language_of_the_window() {
    let place = folder("start-missing", &[]);
    let path = place.join("missing").join("a.txt");
    let mut driven = Driven::new(&place);
    driven.workspace.open_at_start(&path);
    // The window learns its language only once it shows.
    driven.platform.language = Language::SwissGerman;
    driven.workspace.started(&mut driven.platform);
    let folder = place.join("missing");
    let message = format!(
        "{}: Der Ordner {} existiert nicht.",
        path.display(),
        folder.display()
    );
    assert_eq!(driven.errors(), [message]);
    assert!(driven.workspace.tabs.is_empty());
}

/// Such a file is there, so naming it at the start makes no new one.
#[cfg(windows)]
#[test]
fn a_file_that_another_program_uses_alone_is_told_at_the_start() {
    use std::os::windows::fs::OpenOptionsExt;
    let place = folder("used", &[("a.txt", "one\n")]);
    let path = place.join("a.txt");
    let mut options = std::fs::OpenOptions::new();
    let user = options.read(true).share_mode(0).open(&path);
    let mut driven = Driven::new(&place);
    driven.workspace.open_at_start(&path);
    driven.workspace.started(&mut driven.platform);
    let page = driven.page();
    assert_eq!(
        page,
        [
            "The file could not be read: in use by another program.",
            "Retry"
        ]
    );
    assert_eq!(driven.errors(), [""; 0]);
    drop(user.expect("nobody else uses it"));
}

#[test]
fn a_file_that_went_with_its_folder_says_why_it_cannot_be_written_again() {
    let (place, mut driven) = opened("gone-folder", "sub/a.txt", b"one\n");
    driven.typed("x");
    std::fs::remove_dir_all(place.join("sub")).expect("removed");
    driven.send(&Event::FilesChanged);
    assert!(driven.notice().starts_with("The file was deleted or moved"));
    driven.press_notice("Save");
    assert!(driven.notice().starts_with("The file could not be saved: "));
    std::fs::create_dir(place.join("sub")).expect("a folder");
    driven.press_notice("Retry");
    assert_eq!(driven.notice(), "");
    assert_eq!(bytes(&place, "sub/a.txt"), b"xone\n");
}

#[test]
fn a_file_that_is_gone_says_why_it_cannot_be_written_again() {
    let (place, mut driven) = opened("gone-lacks", "a.txt", b"Gr\xF6sse\n");
    driven.typed("\u{3A9}");
    std::fs::remove_file(place.join("a.txt")).expect("removed");
    driven.send(&Event::FilesChanged);
    assert!(driven.notice().starts_with("The file was deleted or moved"));
    driven.press_notice("Save");
    assert!(
        driven
            .notice()
            .starts_with("Windows-1252 cannot represent the character")
    );
    assert!(!place.join("a.txt").exists());
    driven.press_notice("Save as UTF-8");
    assert_eq!(driven.notice(), "");
    assert_eq!(bytes(&place, "a.txt"), "\u{3A9}Gr\u{F6}sse\n".as_bytes());
    let view_encoding = driven.workspace.active_view().map(|view| view.encoding);
    assert_eq!(view_encoding, Some(Encoding::Utf8));
}
