//! Tests of the changes that the editor makes itself: in force at once, and in
//! the file soon after, next to what others write there.

use super::{FILE, saved, window, windows};
use crate::settings::Settings;
use crate::testing::Place;
use crate::ui::{App, Command, Event, Key, Language, SettingsWrite};
use crate::workspace::driven::{Driven, folder};

/// A window with a settings file of the text `text`, or none without one; the
/// folder has the file `a.txt`.
fn with_settings(test: &str, text: &str) -> (Place, Driven) {
    let place = folder(&format!("settings-{test}"), &[("app/a.txt", "one\n")]);
    if !text.is_empty() {
        place.write(FILE, text);
    }
    let driven = window(&place);
    (place, driven)
}

/// Has the system protect the settings file of `place`, or no longer.
fn protect(place: &Place, is_protected: bool) {
    let path = place.join(FILE);
    let mut permissions = std::fs::metadata(&path).expect("a file").permissions();
    permissions.set_readonly(is_protected);
    std::fs::set_permissions(path, permissions).expect("the file is ours");
}

impl Driven {
    /// Has the tasks in the background wait for the test.
    fn hold(&mut self) {
        self.platform.held = Some(Vec::new());
    }

    /// How many tasks wait.
    fn held(&self) -> usize {
        self.platform.held.as_ref().map_or(0, Vec::len)
    }

    /// Runs the first task that waits and returns the event of its end.
    fn first_ends(&mut self) -> Event {
        let held = self.platform.held.as_mut().expect("tasks that wait");
        held.remove(0)().expect("the end of a write")
    }
}

#[test]
fn the_commands_change_the_size_and_leave_the_rest_of_the_file() {
    let text = "# Mine.\nline_height = 1.5 # high\n";
    let (place, mut driven) = with_settings("font", text);
    assert!(driven.run(Command::LargerFont));
    assert_eq!(driven.font(), 15.0);
    assert_eq!(saved(&place), format!("{text}font_size = 15\n"));
    for size in [14.0, 13.0, 12.0] {
        assert!(driven.run(Command::SmallerFont));
        assert_eq!(driven.font(), size);
    }
    assert_eq!(saved(&place), format!("{text}font_size = 12\n"));
    // The default does not stand in the file.
    assert!(driven.run(Command::ResetFontSize));
    assert_eq!((driven.font(), saved(&place)), (14.0, text.to_owned()));
    assert!(!driven.run(Command::ResetFontSize));
    // As far as sizes go, also from one between two whole ones.
    driven.hold();
    driven.others_write(&place, "font_size = 71.5\n");
    assert!(driven.run(Command::LargerFont));
    let event = driven.first_ends();
    driven.send(&event);
    assert_eq!((driven.font(), &*saved(&place)), (72.0, "font_size = 72\n"));
    assert!(!driven.run(Command::LargerFont));
    assert_eq!(driven.held(), 0, "nothing to write");
    driven.others_write(&place, "font_size = 6 # small\n");
    assert!(!driven.run(Command::SmallerFont));
    assert_eq!(driven.held(), 0);
    // The end of a write alone changes nothing that shows.
    assert!(driven.run(Command::LargerFont));
    let event = driven.first_ends();
    assert!(!driven.send(&event));
    assert_eq!(saved(&place), "font_size = 7 # small\n");
}

#[test]
fn a_change_in_one_window_counts_in_the_others() {
    let place = folder(
        "settings-two",
        &[("one/a.txt", "a\n"), ("two/b.txt", "b\n")],
    );
    let [mut one, mut two] = windows(&place, ["one", "two"], Language::English);
    assert!(one.run(Command::LargerFont));
    let id = two.workspace.window_id();
    let told = std::mem::take(&mut one.platform.posted);
    assert_eq!(told, [(id, Event::SettingsChanged)]);
    assert!(two.send(&Event::SettingsChanged));
    assert_eq!(two.font(), 15.0);
    // The other one goes on from there.
    assert!(two.run(Command::LargerFont));
    assert_eq!(
        two.platform.posted,
        [(one.workspace.window_id(), Event::SettingsChanged)]
    );
    assert!(one.send(&Event::SettingsChanged));
    assert_eq!((one.font(), &*saved(&place)), (16.0, "font_size = 16\n"));
}

#[test]
fn one_write_runs_at_a_time_and_the_last_value_stays() {
    let (place, mut driven) = with_settings("queue", "");
    driven.hold();
    for _ in 0..3 {
        assert!(driven.run(Command::LargerFont));
    }
    assert_eq!((driven.font(), driven.held()), (17.0, 1));
    // The watch tells of the first write before its end is known.
    let event = driven.first_ends();
    assert_eq!(saved(&place), "font_size = 15\n");
    assert!(!driven.send(&Event::SettingsChanged));
    assert!(!driven.send(&event));
    assert_eq!((driven.font(), driven.held()), (17.0, 1));
    // An end that nobody waits for any more starts nothing.
    assert!(!driven.send(&event));
    assert_eq!(driven.held(), 1);
    let event = driven.first_ends();
    assert!(!driven.send(&event));
    assert_eq!((driven.font(), driven.held()), (17.0, 0));
    assert_eq!(saved(&place), "font_size = 17\n");
    // Of the values that a setting had meanwhile only the last one waits.
    driven.run(Command::LargerFont);
    driven.run(Command::LargerFont);
    driven.run(Command::SmallerFont);
    let event = driven.first_ends();
    assert!(!driven.send(&event));
    assert_eq!((driven.font(), driven.held()), (18.0, 0));
    assert_eq!(saved(&place), "font_size = 18\n");
    // Back at the default before the write began, there is nothing to change.
    driven.run(Command::LargerFont);
    driven.run(Command::ResetFontSize);
    let event = driven.first_ends();
    driven.send(&event);
    let event = driven.first_ends();
    driven.send(&event);
    assert_eq!((driven.font(), &*saved(&place)), (14.0, ""));
}

#[test]
fn what_others_write_meanwhile_stays_and_counts() {
    let (place, mut driven) = with_settings("meanwhile", "tab_width = 2\n");
    driven.hold();
    driven.run(Command::LargerFont);
    // The write reads the file anew.
    assert!(!driven.others_write(&place, "line_height = 2\n"));
    let event = driven.first_ends();
    assert_eq!(saved(&place), "line_height = 2\nfont_size = 15\n");
    assert!(driven.send(&event), "the line height is new");
    let style = driven.workspace.style();
    assert_eq!((style.font_size, style.line_height), (15.0, 2.0));
    // What another program wrote after the write counts at its end.
    driven.run(Command::LargerFont);
    let event = driven.first_ends();
    place.write(FILE, "font_size = 30.5\n");
    assert!(driven.send(&event));
    assert_eq!(driven.font(), 30.5);
    // A command goes on from what is there, also before the watch tells.
    place.write(FILE, "font_size = 40\n");
    driven.run(Command::LargerFont);
    let event = driven.first_ends();
    driven.send(&event);
    assert_eq!((driven.font(), &*saved(&place)), (41.0, "font_size = 41\n"));
}

#[test]
fn a_file_that_cannot_be_written_keeps_the_change_until_it_can() {
    let (place, mut driven) = with_settings("protected", "tab_width = 2\n");
    protect(&place, true);
    driven.hold();
    assert!(driven.run(Command::LargerFont));
    let event = driven.first_ends();
    assert!(driven.send(&event));
    let bar = "The settings could not be saved: The file is write-protected. Open File \u{D7}";
    assert_eq!(driven.notice(), bar);
    // It counts all the same and is not tried again by itself.
    assert_eq!((driven.font(), driven.held()), (15.0, 0));
    assert!(!driven.send(&Event::SettingsChanged));
    assert_eq!((driven.font(), driven.held()), (15.0, 0));
    assert_eq!(saved(&place), "tab_width = 2\n");
    // The next change takes it along.
    protect(&place, false);
    driven.run(Command::LargerFont);
    let event = driven.first_ends();
    driven.send(&event);
    assert_eq!((driven.font(), driven.notice()), (16.0, String::new()));
    assert_eq!(saved(&place), "tab_width = 2\nfont_size = 16\n");
    // What others write instead counts for a change that waits.
    protect(&place, true);
    driven.run(Command::LargerFont);
    let event = driven.first_ends();
    driven.send(&event);
    assert_eq!(driven.font(), 17.0);
    protect(&place, false);
    assert!(driven.others_write(&place, "tab_width = 3 # odd\n"));
    assert_eq!((driven.font(), driven.notice()), (14.0, String::new()));
    driven.workspace.closed(&mut driven.platform);
    assert_eq!(saved(&place), "tab_width = 3 # odd\n");
}

#[test]
fn what_others_write_counts_also_when_the_write_fails() {
    let (place, mut driven) = with_settings("failed", "tab_width = 2\n");
    driven.hold();
    driven.run(Command::LargerFont);
    assert!(!driven.others_write(&place, "font_size = 30.5\n"));
    protect(&place, true);
    let event = driven.first_ends();
    assert!(driven.send(&event));
    assert_eq!((driven.font(), driven.notice()), (30.5, String::new()));
    protect(&place, false);
    assert_eq!(driven.held(), 0);
}

#[test]
fn a_file_that_has_the_change_already_is_not_written() {
    let text = "font_size = 15 # by hand\n";
    let (place, mut driven) = with_settings("same", text);
    protect(&place, true);
    driven.run(Command::LargerFont);
    let bar = driven.notice();
    assert!(bar.starts_with("The settings could not be saved"), "{bar}");
    // Back at what the file says, it does not matter that it is protected.
    driven.run(Command::SmallerFont);
    assert_eq!((driven.font(), driven.notice()), (15.0, String::new()));
    protect(&place, false);
    driven.workspace.closed(&mut driven.platform);
    assert_eq!(saved(&place), text);
}

#[test]
fn a_window_that_closes_writes_what_waits() {
    let (place, mut driven) = with_settings("closing", "tab_width = 2\n");
    driven.hold();
    driven.run(Command::LargerFont);
    driven.run(Command::LargerFont);
    driven.workspace.closed(&mut driven.platform);
    let text = "tab_width = 2\nfont_size = 16\n";
    assert_eq!(saved(&place), text);
    // The write that comes too late changes nothing.
    let event = driven.first_ends();
    let late = matches!(
        event,
        Event::SettingsWritten {
            outcome: SettingsWrite::Late,
            ..
        }
    );
    assert!(late, "{event:?}");
    assert_eq!(saved(&place), text);
    driven.send(&event);
    assert_eq!((driven.font(), driven.held()), (16.0, 0));
    // Nothing waits any more.
    protect(&place, true);
    driven.workspace.closed(&mut driven.platform);
    assert_eq!(driven.notice(), "");
    protect(&place, false);
}

#[test]
fn a_write_that_came_too_late_is_done_again() {
    // The file is saved in a tab after the write began, so that this one has
    // the higher number and the write finds itself late.
    let (place, mut driven) = with_settings("late", "tab_width = 2\n");
    driven.open(&place, FILE);
    driven.hold();
    driven.run(Command::LargerFont);
    driven.search("# mine");
    driven.platform.held.as_mut().expect("held").rotate_left(1);
    let settings_write = driven.platform.held.take().expect("held");
    driven.run(Command::Save);
    driven.hold();
    assert_eq!(saved(&place), "# mine\ntab_width = 2\n");
    for write in settings_write {
        let event = write().expect("its end");
        driven.send(&event);
    }
    assert_eq!((driven.font(), driven.held()), (15.0, 1));
    let event = driven.first_ends();
    driven.send(&event);
    assert_eq!(saved(&place), "# mine\ntab_width = 2\nfont_size = 15\n");
    assert_eq!((driven.font(), driven.held()), (15.0, 0));
}

#[test]
fn a_text_of_the_file_in_a_tab_is_saved_first() {
    let (place, mut driven) = with_settings("tab", "tab_width = 2\n");
    driven.open(&place, FILE);
    driven.search("# mine");
    assert_eq!(saved(&place), "tab_width = 2\n");
    assert!(driven.run(Command::LargerFont));
    let text = "# mine\ntab_width = 2\nfont_size = 15\n";
    assert_eq!(saved(&place), text);
    // The tab takes the change as one of another program.
    driven.send(&Event::FilesChanged);
    assert_eq!(
        (driven.whole_text(), driven.notice()),
        (text.to_owned(), String::new())
    );
    // What is typed there counts once it is saved.
    driven.search("line_height = 2");
    assert_eq!(driven.workspace.style().line_height, 1.5);
    driven.a_second_passes();
    driven.send(&Event::SettingsChanged);
    assert_eq!(driven.workspace.style().line_height, 2.0);
    // A text that nobody changed there never goes over what others wrote.
    place.write(FILE, "tab_width = 3\n");
    driven.run(Command::LargerFont);
    assert_eq!(saved(&place), "tab_width = 3\nfont_size = 15\n");
}

#[test]
fn without_automatic_saving_a_tab_with_the_file_keeps_its_text() {
    let (place, mut driven) = with_settings("tab-by-hand", "auto_save = false\n");
    driven.open(&place, FILE);
    driven.search("# mine");
    assert!(driven.run(Command::LargerFont));
    assert_eq!(saved(&place), "auto_save = false\nfont_size = 15\n");
    driven.send(&Event::FilesChanged);
    assert_eq!(driven.whole_text(), "# mine\nauto_save = false\n");
    // The user decides, as with any other program.
    let bar = driven.notice();
    assert!(
        bar.starts_with("The file was changed by another program"),
        "{bar}"
    );
    // Such a text is not saved by the next change either.
    driven.run(Command::LargerFont);
    assert_eq!(saved(&place), "auto_save = false\nfont_size = 16\n");
}

#[test]
fn a_text_of_the_file_that_the_user_has_to_decide_on_is_not_saved_first() {
    let (place, mut driven) = with_settings("tab-asked", "tab_width = 2\n");
    driven.open(&place, FILE);
    driven.search("# mine");
    driven.others_write(&place, "tab_width = 3\n");
    driven.send(&Event::FilesChanged);
    let bar = driven.notice();
    assert!(
        bar.starts_with("The file was changed by another program"),
        "{bar}"
    );
    driven.run(Command::LargerFont);
    assert_eq!(saved(&place), "tab_width = 3\nfont_size = 15\n");
    assert_eq!(driven.whole_text(), "# mine\ntab_width = 2\n");
}

#[test]
fn a_change_that_the_file_cannot_take_says_why_once_more() {
    // With a table of that name it cannot have the setting as well.
    let text = "[font_size]\na = 1\n";
    let (place, mut driven) = with_settings("table", text);
    let bar = driven.notice();
    let first = "settings.toml, line 1: Invalid value for font_size. Allowed: a number from 6 to \
                 72.";
    assert!(bar.starts_with(first), "{bar}");
    driven.press_notice("\u{D7}");
    driven.hold();
    driven.run(Command::LargerFont);
    assert_eq!(driven.notice(), "");
    let event = driven.first_ends();
    assert!(driven.send(&event));
    assert_eq!((driven.font(), driven.notice()), (15.0, bar));
    assert_eq!((driven.held(), &*saved(&place)), (0, text));
}

#[test]
fn a_change_while_the_file_is_no_toml_does_nothing() {
    let (place, mut driven) = with_settings("refused", "font_size = 20\n");
    driven.hold();
    let broken = "font_size = \n";
    assert!(driven.others_write(&place, broken));
    assert!(!driven.run(Command::LargerFont));
    assert_eq!((driven.font(), driven.held()), (20.0, 0));
    // It breaks between the change and the write: the change counts, and the
    // file is left as it is.
    driven.others_write(&place, "font_size = 30.5\n");
    assert!(driven.run(Command::LargerFont));
    place.write(FILE, broken);
    let event = driven.first_ends();
    assert!(driven.send(&event));
    assert_eq!((driven.font(), driven.held()), (31.5, 0));
    assert_eq!(saved(&place), broken);
    let bar = "settings.toml, line 1:";
    assert!(driven.notice().starts_with(bar));
    // Or into one that is no text in UTF-8.
    driven.others_write(&place, "font_size = 30.5\n");
    assert!(driven.run(Command::LargerFont));
    place.write(FILE, b"# Gr\xF6sse\n");
    let event = driven.first_ends();
    assert!(driven.send(&event));
    assert_eq!((driven.font(), driven.held()), (31.5, 0));
    let bar = "settings.toml, line 1: Invalid UTF-8.";
    assert!(driven.notice().starts_with(bar), "{}", driven.notice());
    // Put right, the file counts.
    assert!(driven.others_write(&place, "font_size = 9\n"));
    assert_eq!((driven.font(), driven.notice()), (9.0, String::new()));
}

#[test]
fn a_change_goes_into_the_file_behind_a_link() {
    let (place, _) = with_settings("link", "");
    place.write("other/mine.toml", "tab_width = 2\n");
    place.write("own/readme", "");
    place.link_file(FILE, &place.join("other/mine.toml"));
    let mut driven = window(&place);
    driven.run(Command::LargerFont);
    let read = std::fs::read_to_string(place.join("other/mine.toml"));
    assert_eq!(read.expect("a file"), "tab_width = 2\nfont_size = 15\n");
    let link = std::fs::symlink_metadata(place.join(FILE)).expect("a link");
    assert!(link.is_symlink());
    assert_eq!((driven.font(), driven.notice()), (15.0, String::new()));
}

#[test]
fn the_settings_that_wait_lie_over_what_the_file_says() {
    let (place, mut driven) = with_settings("over", "font_size = 20\nline_height = 2\n");
    driven.hold();
    let change = |settings: Settings| settings.larger_font(5.0, false);
    driven
        .workspace
        .change_settings(change, &mut driven.platform);
    driven
        .workspace
        .change_settings(|settings| settings.usual_font(false), &mut driven.platform);
    // The first write says 25, and what waits is the default.
    let event = driven.first_ends();
    assert_eq!(saved(&place), "font_size = 25\nline_height = 2\n");
    driven.send(&event);
    assert_eq!(driven.font(), 14.0);
    let event = driven.first_ends();
    driven.send(&event);
    assert_eq!(saved(&place), "line_height = 2\n");
    driven.key(Key::Escape);
    assert_eq!(driven.held(), 0);
}
