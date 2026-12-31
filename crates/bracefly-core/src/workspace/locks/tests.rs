//! Tests of the files that cannot be changed as they are, of the page of a file
//! that is not text, and of the lists that choose how a file is written.

use super::size_text;
use crate::composition::Composition;
use crate::encoding::Encoding;
use crate::file::{LineEnding, Lock, WriteError};
use crate::frame::{Color, Glyph, Viewport};
use crate::system_error::SystemError;
use crate::testing::{Place, glyphs_of};
use crate::ui::{App, Command, Event, Key, Language, MenuEntry, Modifiers, PointerShape};
use crate::workspace::describing_tests::described;
use crate::workspace::driven::{Driven, folder, rows_of, whole_window, window};
use crate::workspace::outside::Outside;
use crate::workspace::{Keys, Workspace};

/// What the bar of a protected file says.
const PROTECTED: &str = "The file is write-protected. Make Writable Save As\u{2026} ×";
/// Bytes that are not text.
const BINARY: &[u8] = b"\x89PNG\r\n\x1A\n\x00\x00\x00\rIHDR";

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

/// Gives the file `name` of `place` the mark that protects it.
fn protect(place: &Place, name: &str) {
    let path = place.join(name);
    let mut permissions = std::fs::metadata(&path).expect("a file").permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(path, permissions).expect("protected");
}

/// Takes that mark away, as another program does.
fn unprotect(place: &Place, name: &str) {
    Lock::remove(&place.join(name)).expect("no longer protected");
}

/// A window with a file of one line that is protected.
fn protected(test: &str) -> (Place, Driven) {
    let place = folder(test, &[("a.txt", "one\n")]);
    protect(&place, "a.txt");
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    (place, driven)
}

/// What an input method composes shows only where it can be typed.
#[test]
fn a_protected_file_shows_no_composition_and_tells_why() {
    let (place, mut driven) = protected("lock-composing");
    let composed = || Event::Composition(Composition::new("\u{65E5}", 0..0, 1));
    let signs = |driven: &mut Driven| {
        let frame = driven.workspace.frame(&whole_window());
        let glyphs = crate::testing::glyphs_of(&frame);
        let signs = glyphs.iter().filter(|glyph| glyph.character == '\u{65E5}');
        (signs.count(), driven.notice() == PROTECTED)
    };
    assert_eq!(signs(&mut driven), (0, false));
    driven.send(&composed());
    assert_eq!(signs(&mut driven), (0, true));
    driven.send(&Event::Composition(None));
    driven.send(&Event::Text("\u{65E5}".to_owned()));
    assert_eq!(driven.whole_text(), "one\n");
    unprotect(&place, "a.txt");
    driven.send(&Event::FilesChanged);
    driven.send(&composed());
    assert_eq!(signs(&mut driven).0, 1);
}

impl Driven {
    /// Why the active file is locked.
    fn lock(&self) -> Option<Lock> {
        self.workspace.tabs[self.workspace.tabs.active_index()]
            .doc()
            .lock
    }

    /// Whether the active text has changes that are not saved.
    fn is_modified(&self) -> bool {
        self.workspace.active_view().expect("a tab").modified
    }

    /// The colour of the name on the tab of the only file.
    fn tab_color(&mut self) -> Color {
        let frame = self.workspace.frame(&whole_window());
        let bar = Workspace::bar_height(&window());
        let mut layers = frame.layers.iter();
        let tabs = layers.find(|layer| {
            let mut glyphs = layer.glyphs.iter();
            glyphs.next().is_some_and(|glyph| glyph.baseline < bar)
        });
        tabs.expect("the tab bar").glyphs[0].color
    }
}

#[test]
fn the_first_change_of_a_protected_file_brings_the_bar() {
    let (_place, mut driven) = protected("protected");
    driven.platform.clipboard = Some("clip".to_owned());
    // Looking and copying go as in every file.
    for key in [Key::Right, Key::End, Key::Down, Key::Escape] {
        driven.key(key);
    }
    driven.run(Command::SelectAll);
    driven.run(Command::Copy);
    assert_eq!(driven.platform.clipboard.as_deref(), Some("one\n"));
    assert_eq!(driven.notice(), "");
    // Its tab looks like any other: nothing waits to be saved.
    assert_eq!(driven.tab_color(), window().palette().name);
    // Every way to change the text brings the bar instead.
    let modifiers = Modifiers::default();
    let mut events: Vec<Event> = [Key::Backspace, Key::Delete, Key::Enter, Key::Tab]
        .into_iter()
        .map(|key| Event::Key { key, modifiers })
        .collect();
    events.push(Event::Text("x".to_owned()));
    let commands = [
        Command::Undo,
        Command::Redo,
        Command::Cut,
        Command::Paste,
        Command::DuplicateLine,
        Command::DeleteLine,
        Command::MoveLineUp,
        Command::MoveLineDown,
        Command::IndentLines,
        Command::UnindentLines,
        Command::CommentLine,
        Command::BlockComment,
        Command::ChangeEncoding,
        Command::ChangeLineEnding,
    ];
    events.extend(commands.map(Event::Command));
    driven.platform.clipboard = Some("clip".to_owned());
    for event in events {
        assert!(driven.send(&event), "{event:?}");
        assert_eq!(driven.notice(), PROTECTED, "{event:?}");
        assert_eq!(driven.whole_text(), "one\n", "{event:?}");
        assert!(driven.workspace.chooser.is_none(), "{event:?}");
        // Escape closes it, and the selection stays.
        driven.key(Key::Escape);
        assert_eq!(driven.notice(), "");
        assert_eq!(driven.selected().1, "one\n");
    }
    assert!(!driven.is_modified());
    assert_eq!(driven.platform.clipboard.as_deref(), Some("clip"));
    // A control character is no text, and the next Escape is the text's.
    driven.send(&Event::Text("\u{8}".to_owned()));
    assert_eq!(driven.notice(), "");
    driven.key(Key::Escape);
    assert_eq!(driven.selected().1, "");
    // The cross closes the bar, too, and has a name.
    driven.typed("x");
    assert_eq!(driven.notice(), PROTECTED);
    described(&mut driven.workspace, &whole_window());
    driven.press_notice("\u{D7}");
    assert_eq!(driven.notice(), "");
    assert_eq!(driven.lock(), Some(Lock::Protected));
}

#[test]
fn escape_closes_what_lies_above_the_text_first() {
    let (_place, mut driven) = protected("protected-escape");
    driven.typed("x");
    // The box, then the search bar, then the bar about the file.
    driven.run(Command::Find);
    driven.run(Command::CommandPalette);
    driven.key(Key::Escape);
    assert!(driven.workspace.chooser.is_none());
    assert!(driven.workspace.tabs[0].bar.is_some());
    driven.key(Key::Escape);
    assert!(driven.workspace.tabs[0].bar.is_none());
    assert_eq!(driven.notice(), PROTECTED);
    // While the tree has the keys, its Escape gives them back.
    driven.workspace.keys = Keys::Tree;
    driven.key(Key::Escape);
    assert_eq!(driven.workspace.keys, Keys::Text);
    assert_eq!(driven.notice(), PROTECTED);
    driven.key(Key::Escape);
    assert_eq!(driven.notice(), "");
}

#[test]
fn replacing_in_a_protected_file_brings_the_bar() {
    let (_place, mut driven) = protected("protected-replace");
    driven.run(Command::Replace);
    driven.typed("one");
    driven.key(Key::Tab);
    driven.typed("two");
    // Leaving a match out changes only what a replace would do.
    assert!(driven.run(Command::ExcludeMatch));
    assert_eq!(driven.notice(), "");
    for command in [Command::ReplaceMatch, Command::ReplaceAll] {
        assert!(driven.run(command));
        assert_eq!(driven.notice(), PROTECTED, "{command:?}");
        assert_eq!(driven.whole_text(), "one\n");
        driven.press_notice("\u{D7}");
    }
    // One that was made before the protection came stays, too.
    let place = folder("replace-then-protect", &[("a.txt", "one\n")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.run(Command::Replace);
    driven.typed("one");
    driven.key(Key::Tab);
    driven.typed("two");
    driven.run(Command::ReplaceAll);
    driven.a_second_passes();
    assert_eq!(driven.whole_text(), "two\n");
    protect(&place, "a.txt");
    driven.send(&Event::FilesChanged);
    assert!(driven.run(Command::Undo));
    assert_eq!(driven.notice(), PROTECTED);
    assert_eq!(driven.whole_text(), "two\n");
    unprotect(&place, "a.txt");
    driven.send(&Event::FilesChanged);
    driven.run(Command::Undo);
    assert_eq!(driven.whole_text(), "one\n");
}

#[test]
fn remove_protection_lets_the_file_be_changed() {
    let (place, mut driven) = protected("unprotect");
    driven.typed("x");
    driven.press_notice("Make Writable");
    assert_eq!((driven.lock(), driven.notice()), (None, String::new()));
    // The stamp knows it, so nothing seems to have changed from outside.
    let stamp = driven.workspace.tabs[0].doc().stamp.expect("a stamp");
    assert!(!stamp.protected);
    driven.typed("x");
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"xone\n");
    assert_eq!(driven.errors(), [""; 0]);
    // The system can refuse that, here because the file is gone.
    protect(&place, "a.txt");
    driven.send(&Event::FilesChanged);
    driven.typed("y");
    let away = place.join("b.txt");
    std::fs::rename(place.join("a.txt"), &away).expect("moved");
    driven.press_notice("Make Writable");
    let errors = driven.errors();
    let start = format!(
        "{}: The write protection could not be removed: ",
        place.join("a.txt").display()
    );
    assert!(
        errors.len() == 1 && errors[0].starts_with(&start),
        "{errors:?}"
    );
    assert_eq!(driven.lock(), Some(Lock::Protected));
    unprotect(&place, "b.txt");
}

#[test]
fn a_protection_that_comes_and_goes_is_noticed() {
    let place = folder("protection", &[("a.txt", "one\n")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    assert_eq!(driven.lock(), None);
    protect(&place, "a.txt");
    // Without changes there is nothing to tell before the first key.
    assert!(driven.send(&Event::FilesChanged));
    assert_eq!(driven.lock(), Some(Lock::Protected));
    assert_eq!(driven.notice(), "");
    driven.typed("x");
    assert_eq!(driven.notice(), PROTECTED);
    unprotect(&place, "a.txt");
    assert!(driven.send(&Event::FilesChanged));
    assert_eq!((driven.lock(), driven.notice()), (None, String::new()));
    // Changes that cannot be saved are told at once, and the tab shows it.
    driven.typed("x");
    protect(&place, "a.txt");
    driven.send(&Event::FilesChanged);
    let unsaved = "The file is write-protected. The changes were not saved. Make Writable Save \
                   As\u{2026} ×";
    assert_eq!(driven.notice(), unsaved);
    assert_eq!(driven.tab_color(), window().palette().failed);
    // The bar stays closed, because nothing is tried meanwhile.
    driven.press_notice("\u{D7}");
    driven.a_second_passes();
    assert_eq!(driven.notice(), "");
    assert_eq!(bytes(&place, "a.txt"), b"one\n");
    // They are saved once the protection is gone.
    unprotect(&place, "a.txt");
    driven.send(&Event::FilesChanged);
    assert_eq!(driven.notice(), "");
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"xone\n");
    assert_eq!(driven.tab_color(), window().palette().name);
}

#[test]
fn a_save_that_meets_the_protection_brings_the_bar() {
    let place = folder("save-protected", &[("a.txt", "one\n")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.typed("x");
    // Nobody tells of the protection before the write.
    protect(&place, "a.txt");
    driven.a_second_passes();
    let doc_failure = driven.workspace.tabs[0].doc().failure.clone();
    assert_eq!(doc_failure, None);
    assert!(
        driven
            .notice()
            .starts_with("The file is write-protected. The changes")
    );
    assert_eq!(bytes(&place, "a.txt"), b"one\n");
    // Save tries once more, and brings a closed bar back.
    driven.press_notice("\u{D7}");
    driven.run(Command::Save);
    assert!(
        driven
            .notice()
            .starts_with("The file is write-protected. The changes")
    );
    unprotect(&place, "a.txt");
    driven.run(Command::Save);
    assert_eq!((driven.lock(), driven.notice()), (None, String::new()));
    assert_eq!(bytes(&place, "a.txt"), b"xone\n");
    // Once the protection is gone, what waited for it is saved by itself,
    // whatever went wrong before.
    driven.typed("y");
    let failure = WriteError::System(SystemError::Full);
    driven.workspace.tabs[0].doc_mut().failure = Some(failure);
    protect(&place, "a.txt");
    driven.run(Command::Save);
    assert_eq!(driven.lock(), Some(Lock::Protected));
    unprotect(&place, "a.txt");
    driven.send(&Event::FilesChanged);
    assert_eq!((driven.lock(), driven.notice()), (None, String::new()));
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"xyone\n");
}

#[test]
fn a_reload_closes_the_bar_once_the_protection_is_gone() {
    let (place, mut driven) = protected("protected-reload");
    driven.typed("x");
    // Another program wrote the file, and it is as protected as before.
    unprotect(&place, "a.txt");
    place.write("a.txt", "theirs\n");
    protect(&place, "a.txt");
    driven.send(&Event::FilesChanged);
    assert_eq!(driven.whole_text(), "theirs\n");
    assert_eq!(driven.notice(), PROTECTED);
    unprotect(&place, "a.txt");
    place.write("a.txt", "theirs, longer\n");
    driven.send(&Event::FilesChanged);
    assert_eq!(driven.whole_text(), "theirs, longer\n");
    assert_eq!((driven.lock(), driven.notice()), (None, String::new()));
    // The next protection is told with the next key.
    protect(&place, "a.txt");
    driven.send(&Event::FilesChanged);
    assert_eq!(driven.lock(), Some(Lock::Protected));
    assert_eq!(driven.notice(), "");
    unprotect(&place, "a.txt");
}

/// An access list can forbid writing without the mark of a protected file,
/// so the system is asked wherever a file may be another one.
#[cfg(windows)]
#[test]
fn an_access_list_shows_when_the_file_comes_back_and_behind_its_protection() {
    let place = folder("denied-back", &[("a.txt", "one\n")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    let (path, away) = (place.join("a.txt"), place.join("away.txt"));
    std::fs::rename(&path, &away).expect("moved away");
    driven.send(&Event::FilesChanged);
    assert_eq!(driven.lock(), None);
    place.deny_writing("away.txt", true);
    std::fs::rename(&away, &path).expect("moved back");
    driven.send(&Event::FilesChanged);
    assert_eq!(driven.lock(), Some(Lock::Denied));
    protect(&place, "a.txt");
    driven.send(&Event::FilesChanged);
    driven.typed("x");
    assert_eq!(driven.notice(), PROTECTED);
    driven.press_notice("Make Writable");
    assert_eq!(driven.lock(), Some(Lock::Denied));
    assert!(driven.notice().starts_with("No write permission"));
    place.deny_writing("a.txt", false);
}

#[test]
fn a_narrow_window_shows_the_whole_message_above_the_buttons() {
    let (place, mut driven) = protected("protected-narrow");
    unprotect(&place, "a.txt");
    driven.send(&Event::FilesChanged);
    driven.typed("x");
    protect(&place, "a.txt");
    driven.send(&Event::FilesChanged);
    let narrow = Viewport {
        width: 480,
        ..window()
    };
    let left = driven.workspace.tree_width(&narrow);
    let island = driven.workspace.active_island(&narrow);
    let (top, bottom) = (28.0, driven.workspace.text_top(&island));
    let frame = driven.workspace.frame(&narrow);
    let is_in_bar = |x: f32, y: f32| x >= left && y >= top && y < bottom;
    let glyphs = frame.glyphs.iter();
    assert_eq!(
        rows_of(glyphs.filter(|glyph| is_in_bar(glyph.x, glyph.baseline))),
        [
            "The file is write-protected. The",
            "changes were not saved.",
            "Make Writable Save As\u{2026} ×"
        ]
    );
    // The ground covers all rows, and the buttons stand in the last one.
    let quads = frame.quads.iter().map(|quad| quad.rect);
    let mut quads = quads.filter(|rect| is_in_bar(rect.x, rect.y));
    let ground = quads.next().expect("the ground of the bar");
    assert_eq!((ground.y, ground.y + ground.height), (top, bottom));
    let buttons: Vec<f32> = quads.map(|rect| rect.y).collect();
    assert_eq!(buttons, [bottom - 24.0; 3]);
    unprotect(&place, "a.txt");
}

#[test]
fn a_protected_file_that_closes_with_changes_asks_for_a_name() {
    let place = folder("close-protected", &[("a.txt", "one\n")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.typed("x");
    protect(&place, "a.txt");
    driven.send(&Event::FilesChanged);
    driven.platform.choice = Some(crate::ui::SaveChoice::Save);
    driven.run(Command::CloseTab);
    assert_eq!(driven.platform.asked, ["Save the changes to a.txt?"]);
    assert_eq!(driven.platform.suggested, [place.join("a.txt")]);
    assert_eq!(driven.workspace.tabs.len(), 1, "no name was given");
    driven.platform.save_as = Some(place.join("b.txt"));
    driven.run(Command::CloseTab);
    assert!(driven.workspace.tabs.is_empty());
    assert_eq!(bytes(&place, "a.txt"), b"one\n");
    assert_eq!(bytes(&place, "b.txt"), b"xone\n");
    // Nothing is asked when the protection went and nobody told of it yet.
    unprotect(&place, "a.txt");
    driven.open(&place, "a.txt");
    driven.typed("y");
    protect(&place, "a.txt");
    driven.send(&Event::FilesChanged);
    unprotect(&place, "a.txt");
    driven.platform.asked.clear();
    driven.run(Command::CloseTab);
    assert!(driven.workspace.tabs.is_empty() && driven.platform.asked.is_empty());
    assert_eq!(bytes(&place, "a.txt"), b"yone\n");
}

#[test]
fn the_change_of_another_program_is_told_before_the_protection() {
    let place = folder("changed-protected", &[("a.txt", "one\n")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.typed("x");
    protect(&place, "a.txt");
    driven.send(&Event::FilesChanged);
    assert!(driven.notice().starts_with("The file is write-protected."));
    unprotect(&place, "a.txt");
    place.write("a.txt", "theirs, longer\n");
    protect(&place, "a.txt");
    driven.send(&Event::FilesChanged);
    // There are two texts to choose from.
    let changed = "The file was changed by another program. Reload Keep My Version";
    assert_eq!(driven.notice(), changed);
    driven.press_notice("Keep My Version");
    assert!(driven.notice().starts_with("The file is write-protected."));
    unprotect(&place, "a.txt");
    driven.run(Command::Save);
    assert_eq!(driven.notice(), "");
    assert_eq!(bytes(&place, "a.txt"), b"xone\n");
}

#[test]
fn a_file_that_the_system_denies_offers_another_name() {
    let place = folder("denied", &[("a.txt", "one\n")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.workspace.tabs[0].doc_mut().lock = Some(Lock::Denied);
    driven.typed("x");
    assert_eq!(
        driven.notice(),
        "No write permission for this file. Save As\u{2026} ×"
    );
    driven.workspace.language = Language::SwissGerman;
    assert_eq!(
        driven.notice(),
        "Keine Schreibberechtigung für diese Datei. Speichern unter \u{2026} ×"
    );
    driven.platform.save_as = Some(place.join("b.txt"));
    driven.press_notice("Speichern unter \u{2026}");
    assert_eq!((driven.lock(), driven.notice()), (None, String::new()));
    driven.typed("x");
    driven.a_second_passes();
    assert_eq!(bytes(&place, "b.txt"), b"xone\n");
}

#[test]
fn a_file_whose_bytes_would_not_come_back_is_read_only() {
    // Half a surrogate pair.
    let lossy = b"\xFF\xFEa\x00\x00\xD8b\x00";
    let (place, mut driven) = opened("lossy", "a.txt", lossy);
    assert_eq!(driven.whole_text(), "a\u{FFFD}b");
    let bar = "The file is read-only because it contains invalid UTF-16 that would be lost on \
               saving. Save As\u{2026} ×";
    driven.typed("x");
    assert_eq!(driven.notice(), bar);
    assert_eq!(driven.whole_text(), "a\u{FFFD}b");
    // No sign from outside takes the lock away while the bytes are there.
    driven.send(&Event::FilesChanged);
    assert_eq!(driven.lock(), Some(Lock::Lossy));
    // Save As under its own name is no way around it.
    driven.press_notice("\u{D7}");
    driven.platform.save_as = Some(place.join("a.txt"));
    driven.run(Command::SaveAs);
    assert_eq!(driven.notice(), bar);
    assert_eq!(bytes(&place, "a.txt"), lossy);
    // Under another name the text is a file of its own.
    driven.platform.save_as = Some(place.join("b.txt"));
    driven.press_notice("Save As\u{2026}");
    assert_eq!((driven.lock(), driven.notice()), (None, String::new()));
    assert_eq!(bytes(&place, "b.txt"), b"\xFF\xFEa\x00\xFD\xFFb\x00");
    assert_eq!(bytes(&place, "a.txt"), lossy);
    // Once the bytes are whole, the file is like any other.
    driven.open(&place, "a.txt");
    place.write("a.txt", b"\xFF\xFEa\x00b\x00");
    driven.send(&Event::FilesChanged);
    assert_eq!(driven.lock(), None);
    driven.typed("x");
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"\xFF\xFEx\x00a\x00b\x00");
}

#[test]
fn a_file_that_is_gone_can_be_changed_whatever_protected_it() {
    for (test, before, after) in [
        ("gone-protected", &b"one\n"[..], &b"xone\n"[..]),
        (
            "gone-lossy",
            b"\xFF\xFEa\x00\x00\xD8",
            b"\xFF\xFEx\x00a\x00\xFD\xFF",
        ),
    ] {
        let (place, mut driven) = opened(test, "a.txt", before);
        if test == "gone-protected" {
            protect(&place, "a.txt");
            driven.send(&Event::FilesChanged);
        }
        assert!(driven.lock().is_some());
        std::fs::remove_file(place.join("a.txt")).expect("removed");
        driven.send(&Event::FilesChanged);
        driven.typed("x");
        assert_eq!(
            driven.notice(),
            "The file was deleted or moved by another program. Save"
        );
        driven.press_notice("Save");
        assert_eq!((driven.lock(), driven.notice()), (None, String::new()));
        assert_eq!(bytes(&place, "a.txt"), after);
    }
    // One that comes back as it was is protected again.
    let (place, mut driven) = protected("gone-and-back");
    let (path, away) = (place.join("a.txt"), place.join("away.txt"));
    std::fs::rename(&path, &away).expect("moved away");
    driven.send(&Event::FilesChanged);
    driven.typed("x");
    std::fs::rename(&away, &path).expect("moved back");
    driven.send(&Event::FilesChanged);
    assert_eq!(driven.workspace.tabs[0].doc().outside, None);
    assert!(
        driven
            .notice()
            .starts_with("The file is write-protected. The changes")
    );
    unprotect(&place, "a.txt");
    // Bytes that would be lost are still there, and no save goes over them.
    let lossy = b"\xFF\xFEa\x00\x00\xD8";
    let (place, mut driven) = opened("gone-and-back-lossy", "a.txt", lossy);
    let (path, away) = (place.join("a.txt"), place.join("away.txt"));
    std::fs::rename(&path, &away).expect("moved away");
    driven.send(&Event::FilesChanged);
    driven.typed("x");
    std::fs::rename(&away, &path).expect("moved back");
    driven.send(&Event::FilesChanged);
    let bar = "The file is read-only because it contains invalid UTF-16 that would be lost on \
               saving. The changes were not saved. Save As\u{2026} ×";
    assert_eq!(driven.notice(), bar);
    driven.press_notice("\u{D7}");
    driven.run(Command::Save);
    assert_eq!(driven.notice(), bar);
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), lossy);
    // Over another file in its place the user decides.
    place.write("a.txt", "theirs, longer\n");
    driven.send(&Event::FilesChanged);
    assert!(driven.notice().starts_with("The file was changed by"));
    driven.press_notice("Keep My Version");
    assert_eq!((driven.lock(), driven.notice()), (None, String::new()));
    assert_eq!(bytes(&place, "a.txt"), b"\xFF\xFEx\x00a\x00\xFD\xFF");
}

#[test]
fn a_file_that_is_not_text_shows_a_page_with_its_size() {
    let mut image = BINARY.to_vec();
    image.resize(1_234_567, 7);
    let (place, mut driven) = opened("page", "image.png", &image);
    let page = ["image.png is not a text file (1.2 MB)", "Open as Text"];
    assert_eq!(driven.page(), page);
    // It stands in the third row below the tabs, and the button below it.
    let frame = driven.workspace.frame(&whole_window());
    let is_there = |glyph: &&Glyph| glyph.baseline > 28.0 && glyph.baseline < 800.0;
    let page = glyphs_of(&frame);
    let page = page.iter().filter(is_there).filter(|glyph| glyph.x > 300.0);
    let baselines: Vec<f32> = page.map(|glyph| glyph.baseline).collect();
    let first = 28.0 + 2.0 * 16.0 + 12.0;
    assert_eq!(baselines.iter().copied().reduce(f32::min), Some(first));
    assert!(baselines.iter().any(|baseline| *baseline > first + 16.0));
    driven.workspace.language = Language::SwissGerman;
    let page = ["image.png ist keine Textdatei (1,2 MB)", "Als Text öffnen"];
    assert_eq!(driven.page(), page);
    // Nothing works in it, and nothing gets onto the clipboard.
    driven.typed("x");
    for command in [
        Command::SelectAll,
        Command::Copy,
        Command::Cut,
        Command::Paste,
        Command::Undo,
        Command::Find,
        Command::Replace,
        Command::FindNext,
        Command::GoToLine,
        Command::ChangeLanguage,
        Command::ChangeEncoding,
        Command::ChangeLineEnding,
        Command::ToggleWrapping,
        Command::DuplicateLine,
    ] {
        assert!(!driven.run(command), "{command:?}");
        assert!(driven.workspace.chooser.is_none(), "{command:?}");
        assert!(driven.workspace.tabs[0].bar.is_none(), "{command:?}");
    }
    driven.run(Command::Save);
    driven.run(Command::SaveAs);
    assert!(driven.platform.suggested.is_empty());
    assert_eq!(
        (driven.notice(), driven.platform.clipboard.take()),
        (String::new(), None)
    );
    // Neither does the mouse, which only gives the page the keys.
    driven.workspace.keys = Keys::Tree;
    let shape = driven
        .workspace
        .pointer_shape(600.0, 300.0, &whole_window());
    assert_eq!(shape, PointerShape::Arrow);
    driven.click(600.0, 300.0);
    assert_eq!(driven.workspace.keys, Keys::Text);
    driven.send(&crate::testing::turn(3.0, 600.0, 300.0));
    // Its menu is that of the window, without the commands of a text.
    for at in [None, Some((600.0, 300.0))] {
        driven.send(&Event::ContextMenu(at));
        let (entries, _) = driven.platform.menus.pop().expect("a menu");
        let first = MenuEntry::in_a_line(&entries[..1]);
        assert_eq!(first, "Neue Datei", "{at:?}");
    }
    assert!(!driven.is_modified());
    // It closes without a question, and the file is as it was.
    driven.run(Command::CloseTab);
    assert!(driven.workspace.tabs.is_empty() && driven.platform.asked.is_empty());
    assert_eq!(bytes(&place, "image.png"), image);
}

#[test]
fn a_file_stops_being_text_and_becomes_it_again() {
    let (place, mut driven) = opened("not-text", "a.txt", b"one\ntwo\n");
    driven.key(Key::Down);
    driven.typed("x");
    driven.a_second_passes();
    place.write("a.txt", BINARY);
    assert!(driven.send(&Event::FilesChanged));
    let page = ["a.txt is not a text file (16 bytes)", "Open as Text"];
    assert_eq!(driven.page(), page);
    // Undo cannot bring the text back over it, and Save has nothing to do.
    driven.run(Command::Undo);
    driven.run(Command::Save);
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), BINARY);
    // As a text again it begins anew.
    place.write("a.txt", "three\nfour\nfive\n");
    assert!(driven.send(&Event::FilesChanged));
    assert_eq!(driven.whole_text(), "three\nfour\nfive\n");
    assert!(!driven.is_modified());
    driven.run(Command::Undo);
    assert_eq!(driven.whole_text(), "three\nfour\nfive\n");
    driven.typed("x");
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"xthree\nfour\nfive\n");
    driven.run(Command::Undo);
    assert!(driven.is_modified());
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"three\nfour\nfive\n");
}

#[test]
fn unsaved_changes_and_a_file_that_is_no_longer_text_leave_the_choice() {
    for keeps in [true, false] {
        let (place, mut driven) = opened("not-text-changed", "a.txt", b"one\n");
        driven.typed("x");
        place.write("a.txt", BINARY);
        driven.send(&Event::FilesChanged);
        assert_eq!(
            driven.notice(),
            "The file was changed by another program. Reload Keep My Version"
        );
        assert_eq!(driven.whole_text(), "xone\n");
        if keeps {
            driven.press_notice("Keep My Version");
            assert_eq!(bytes(&place, "a.txt"), b"xone\n");
            assert_eq!(driven.lock(), None);
        } else {
            driven.press_notice("Reload");
            assert_eq!(driven.page()[0], "a.txt is not a text file (16 bytes)");
            assert_eq!(bytes(&place, "a.txt"), BINARY);
        }
        assert_eq!(driven.notice(), "");
        assert_eq!(driven.errors(), [""; 0]);
    }
}

#[test]
fn a_file_that_is_not_text_and_gone_is_not_written_again() {
    let (place, mut driven) = opened("not-text-gone", "a.bin", BINARY);
    std::fs::remove_file(place.join("a.bin")).expect("removed");
    driven.send(&Event::FilesChanged);
    let doc_outside = driven.workspace.tabs[0].doc().outside;
    assert_eq!(doc_outside, Some(Outside::Gone));
    assert_eq!(driven.notice(), "");
    assert_eq!(driven.page()[0], "a.bin is not a text file (16 bytes)");
    driven.run(Command::Save);
    assert!(!place.join("a.bin").exists());
    driven.run(Command::CloseTab);
    assert!(driven.workspace.tabs.is_empty() && driven.platform.asked.is_empty());
}

#[test]
fn sizes_have_the_largest_unit_that_fits() {
    for (bytes, english, german) in [
        (0, "0 bytes", "0 Bytes"),
        (999, "999 bytes", "999 Bytes"),
        (1000, "1.0 kB", "1,0 kB"),
        (1049, "1.0 kB", "1,0 kB"),
        (1050, "1.1 kB", "1,1 kB"),
        (999_949, "999.9 kB", "999,9 kB"),
        (999_950, "1.0 MB", "1,0 MB"),
        (20_000_000, "20.0 MB", "20,0 MB"),
        (1_500_000_000, "1.5 GB", "1,5 GB"),
        (7_250_000_000_000_000, "7250.0 TB", "7250,0 TB"),
    ] {
        assert_eq!(size_text(bytes, Language::English), english);
        assert_eq!(size_text(bytes, Language::German), german);
    }
}

#[test]
fn both_windows_show_the_bar_about_a_file() {
    let (place, mut first) = protected("protected-windows");
    let editor = std::rc::Rc::clone(&first.workspace.editor);
    let mut second = Driven::of(Workspace::with_editor(editor));
    second.open(&place, "a.txt");
    second.send(&Event::Tick);
    first.send(&Event::Tick);
    first.platform.posted.clear();
    second.platform.posted.clear();
    let told = (second.workspace.id, Event::TextsChanged);
    first.typed("x");
    assert_eq!(first.platform.posted, [told]);
    assert_eq!(second.notice(), PROTECTED);
    // Closed in the second one, it is closed in the first one, too.
    second.press_notice("\u{D7}");
    let told = (first.workspace.id, Event::TextsChanged);
    assert_eq!(second.platform.posted, [told]);
    assert_eq!(first.notice(), "");
    unprotect(&place, "a.txt");
}

#[test]
fn an_encoding_from_the_list_counts_from_the_next_save_on() {
    let (place, mut driven) = opened("encoding", "a.txt", "Gr\u{F6}sse\n".as_bytes());
    driven.run(Command::ChangeEncoding);
    assert_eq!(
        driven.box_rows(),
        [
            "Change File Encoding",
            "UTF-8 current",
            "UTF-8 with BOM",
            "UTF-16 LE",
            "UTF-16 BE",
            "Windows-1252",
            "ISO-8859-1"
        ]
    );
    assert_eq!(driven.entry(), "UTF-8");
    driven.search("1252");
    assert!(driven.is_closed() && driven.is_modified());
    assert_eq!(bytes(&place, "a.txt"), "Gr\u{F6}sse\n".as_bytes());
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"Gr\xF6sse\n");
    assert!(!driven.is_modified());
    // The list begins with the one that the file has now, and choosing it
    // changes nothing.
    driven.run(Command::ChangeEncoding);
    assert_eq!(driven.entry(), "Windows-1252");
    driven.key(Key::Enter);
    assert!(driven.is_closed() && !driven.is_modified());
    // The text is the same, so nothing is there to undo.
    driven.run(Command::Undo);
    assert_eq!(driven.whole_text(), "Gr\u{F6}sse\n");
    assert_eq!(
        driven.workspace.active_view().map(|view| view.encoding),
        Some(Encoding::Windows1252)
    );
    // The names are found in the interface language and in English.
    driven.platform.language = Language::SwissGerman;
    for typed in ["mit bom", "with bom"] {
        driven.run(Command::ChangeEncoding);
        driven.typed(typed);
        assert_eq!(driven.names(), ["UTF-8 mit BOM"], "{typed}");
        driven.key(Key::Escape);
    }
}

#[test]
fn an_encoding_that_lacks_a_character_is_refused_with_its_place() {
    let text = "one\nGr\u{F6}sse \u{3A9}\n";
    let (place, mut driven) = opened("encoding-lacks", "a.txt", text.as_bytes());
    let bar = "Windows-1252 cannot represent the character \u{201C}Ω\u{201D} (line 2). The \
               encoding remains UTF-8. ×";
    let closings: [fn(&mut Driven); 4] = [
        |driven| {
            driven.key(Key::Escape);
        },
        |driven| driven.press_notice("\u{D7}"),
        |driven| driven.typed("x"),
        // Another choice that works.
        |driven| {
            driven.run(Command::ChangeEncoding);
            driven.search("16 le");
        },
    ];
    for closes in closings {
        driven.run(Command::ChangeEncoding);
        driven.search("1252");
        assert_eq!(driven.notice(), bar);
        assert_eq!(
            driven.workspace.active_view().map(|view| view.encoding),
            Some(Encoding::Utf8)
        );
        closes(&mut driven);
        assert_eq!(driven.notice(), "");
    }
    driven.a_second_passes();
    let utf_16 = Encoding::Utf16Le.encode(["xone\nGr\u{F6}sse \u{3A9}\n"], 0);
    assert_eq!(bytes(&place, "a.txt"), utf_16.expect("Unicode"));
}

#[test]
fn a_file_that_is_protected_while_its_list_is_open_stays_as_it_is() {
    for (command, typed) in [
        (Command::ChangeEncoding, "1252"),
        (Command::ChangeLineEnding, "crlf"),
    ] {
        let place = folder("list-protected", &[("a.txt", "one\n")]);
        let mut driven = Driven::new(&place);
        driven.open(&place, "a.txt");
        driven.run(command);
        protect(&place, "a.txt");
        driven.send(&Event::FilesChanged);
        driven.search(typed);
        assert!(driven.is_closed(), "{command:?}");
        assert_eq!(driven.notice(), PROTECTED, "{command:?}");
        assert!(!driven.is_modified(), "{command:?}");
        assert_eq!(driven.whole_text(), "one\n");
        unprotect(&place, "a.txt");
    }
}

#[test]
fn an_encoding_that_has_the_character_lets_the_file_be_saved() {
    let (place, mut driven) = opened("encoding-out", "a.txt", b"Gr\xF6sse\n");
    driven.typed("\u{3A9}");
    driven.a_second_passes();
    assert!(
        driven
            .notice()
            .starts_with("Windows-1252 cannot represent the character")
    );
    driven.run(Command::ChangeEncoding);
    driven.search("utf-8 with");
    assert_eq!(driven.notice(), "");
    driven.a_second_passes();
    assert_eq!(
        bytes(&place, "a.txt"),
        "\u{FEFF}\u{3A9}Gr\u{F6}sse\n".as_bytes()
    );
}

#[test]
fn a_line_ending_from_the_list_turns_over_every_line() {
    let (place, mut driven) = opened("ending", "a.txt", b"one\r\ntwo\nthree\r\nfour");
    driven.run(Command::ChangeLineEnding);
    assert_eq!(
        driven.box_rows(),
        ["Change Line Ending", "LF", "CRLF current, mixed"]
    );
    assert_eq!(driven.entry(), "CRLF");
    // The one that most lines have turns over the others.
    driven.key(Key::Enter);
    assert!(driven.is_closed());
    assert_eq!(driven.whole_text(), "one\r\ntwo\r\nthree\r\nfour");
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"one\r\ntwo\r\nthree\r\nfour");
    // Now there is nothing left to turn over.
    driven.run(Command::ChangeLineEnding);
    assert_eq!(driven.box_rows()[2], "CRLF current");
    driven.key(Key::Enter);
    assert!(!driven.is_modified());
    // The first one that is found is chosen, though both have these letters.
    driven.run(Command::ChangeLineEnding);
    driven.typed("lf");
    assert_eq!((driven.names().len(), driven.entry()), (2, "LF".to_owned()));
    driven.key(Key::Enter);
    assert_eq!(driven.whole_text(), "one\ntwo\nthree\nfour");
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"one\ntwo\nthree\nfour");
    // Each choice is one step of undo, and Enter follows the ending.
    driven.key(Key::Enter);
    assert_eq!(driven.whole_text(), "\none\ntwo\nthree\nfour");
    for text in [
        "one\ntwo\nthree\nfour",
        "one\r\ntwo\r\nthree\r\nfour",
        "one\r\ntwo\nthree\r\nfour",
    ] {
        driven.run(Command::Undo);
        assert_eq!(driven.whole_text(), text);
    }
    driven.a_second_passes();
    assert_eq!(bytes(&place, "a.txt"), b"one\r\ntwo\nthree\r\nfour");
    let view_ending = driven.workspace.active_view().map(|view| view.line_ending);
    assert_eq!(view_ending, Some(LineEnding::CrLf));
}
