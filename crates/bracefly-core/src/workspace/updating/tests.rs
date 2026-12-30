//! Tests of newer versions in the windows: when one is looked for, what becomes of it, and
//! what takes the place of the program at its end. The test plays the server.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::super::describing_tests::described as told_of;
use super::super::driven::{Driven, folder, started, whole_window};
use super::{DAY, State};
use crate::access::{Part, Role};
use crate::facts::Build;
use crate::frame::Viewport;
use crate::testing::{Place, glyphs_of};
use crate::ui::{App, Command, Event, Key, Language};
use crate::updates::tests::{KEY, described};
use crate::web::{Answer, Request};

const NAME: &str = "Bracefly-9.0.0.bin";
const DATA: &[u8] = b"the new version";
const PAGE: &str = "https://example.org/o/bracefly/releases/latest";

/// What the server was asked for, the ends of the paths.
type Asked = Arc<Mutex<Vec<String>>>;

/// What the server has; tests change it.
type Files = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

/// A window of a build for a release with `settings` in the file for them, on a computer
/// where the installer put the program.
struct Trial {
    place: Place,
    driven: Driven,
    asked: Asked,
    files: Files,
}

fn trial(test: &str, version: &str, settings: &str) -> Trial {
    let files = [("app/a.txt", "one\n"), ("own/settings.toml", settings)];
    let place = folder(&format!("updating-{test}"), &files);
    let session = Some(place.join("state/session.toml"));
    let mut windows = started(&place, session, &[place.join("app")], Language::English);
    let mut driven = windows.pop().expect("a window");
    driven.workspace.editor.borrow_mut().build = for_a_release();
    let asked = Asked::default();
    let files = Files::default();
    *files.lock().expect("no panic") = vec![
        ("update.txt".to_owned(), described(version, NAME, DATA)),
        (NAME.to_owned(), DATA.to_vec()),
    ];
    let (noted, own) = (Arc::clone(&asked), Arc::clone(&files));
    driven.platform.server = Some(Arc::new(move |request: &Request| {
        let name = request.path.rsplit('/').next().unwrap_or_default();
        noted.lock().expect("no panic").push(name.to_owned());
        let files = own.lock().expect("no panic");
        let file = files.iter().find(|(own, _)| own == name);
        Ok(Answer {
            status: if file.is_some() { 200 } else { 503 },
            body: file.map(|(_, data)| data.clone()).unwrap_or_default(),
        })
    }));
    driven.platform.can_be_updated = true;
    Trial {
        place,
        driven,
        asked,
        files,
    }
}

impl Trial {
    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().expect("no panic"))
    }

    /// What the status bar says of a newer version.
    fn note(&self) -> Option<String> {
        let editor = self.driven.workspace.editor.borrow();
        editor.update_note(Language::English)
    }

    /// What the page About says.
    fn text(&self) -> String {
        let editor = self.driven.workspace.editor.borrow();
        editor
            .update_text(Language::English)
            .expect("a build for a release")
    }

    /// Where a new version lies.
    fn file(&self) -> PathBuf {
        self.place.join("state/update").join(NAME)
    }

    /// What takes the place of the program now, and whether it starts again.
    fn at_the_end(&self) -> Option<(PathBuf, bool)> {
        let update = self.driven.workspace.editor.borrow().newer_version()?;
        Some((update.file, update.starts_again))
    }
}

#[test]
fn a_build_of_ones_own_asks_nobody() {
    let mut own = trial("own", "9.0.0", "");
    own.driven.workspace.editor.borrow_mut().build = Build::default();
    own.driven.typed("x");
    own.driven.run(Command::CheckForUpdates);
    own.driven.run(Command::InstallUpdate);
    assert_eq!(own.asked(), [""; 0]);
    assert_eq!((own.note(), own.at_the_end()), (None, None));
    let workspace = &own.driven.workspace;
    assert!(!workspace.offers(Command::CheckForUpdates));
    assert!(!workspace.can_run(Command::CheckForUpdates));
    assert_eq!(
        workspace.editor.borrow().update_text(Language::English),
        None
    );
    assert!(!own.driven.platform.quit);
}

#[test]
fn a_newer_version_is_fetched_and_takes_its_place_at_the_end() {
    let mut own = trial("fetched", "9.0.0", "");
    let mut other = own.driven.beside(&own.place, "app/a.txt");
    own.driven.send(&Event::Tick);
    assert_eq!(own.asked(), ["update.txt", NAME]);
    assert_eq!(std::fs::read(own.file()).expect("a file"), DATA);
    assert_eq!(own.note().as_deref(), Some("Update 9.0.0 ready"));
    assert_eq!(own.text(), "Version 9.0.0 ready to install");
    // The other window learns of it, and asks nobody again.
    let posted: Vec<u64> = { own.driven.platform.posted.iter() }
        .filter(|(_, event)| *event == Event::Updates)
        .map(|(window, _)| *window)
        .collect();
    assert_eq!(posted, [other.workspace.id; 2]);
    assert!(other.send(&Event::Updates));
    own.driven.typed("more");
    assert_eq!(own.asked(), [""; 0]);
    // Without a word of the user it waits for the end of the editor.
    assert_eq!(own.at_the_end(), Some((own.file(), false)));
    assert!(!own.driven.platform.quit);
}

#[test]
fn a_press_ends_the_editor_and_the_new_version_starts() {
    let mut own = trial("press", "9.0.0", "auto_save = false\n");
    own.driven.open(&own.place, "app/a.txt");
    own.driven.send(&Event::Tick);
    let bar = own.driven.bar_says();
    assert_eq!(
        bar.last().map(String::as_str),
        Some("Update 9.0.0 ready"),
        "{bar:?}"
    );
    own.driven.press_status("Update 9.0.0 ready");
    assert!(own.driven.platform.quit);
    assert_eq!(own.at_the_end(), Some((own.file(), true)));
    // Whoever cancels the question about a text goes on working, and the new version
    // waits for the end again.
    own.driven.typed("not saved");
    own.driven.platform.choice = None;
    assert!(
        !own.driven
            .workspace
            .close_requested(&mut own.driven.platform)
    );
    assert_eq!(own.at_the_end(), Some((own.file(), false)));
}

/// With `notify` the status bar tells of it, and a press fetches it.
#[test]
fn a_version_that_is_only_told_of_is_fetched_on_a_press() {
    let mut own = trial("notify", "9.0.0", "updates = \"notify\"\n");
    own.place.write("state/update/Bracefly-8.0.0.bin", "old");
    own.driven.send(&Event::Tick);
    assert_eq!(own.asked(), ["update.txt"]);
    assert_eq!(own.note().as_deref(), Some("Update 9.0.0 available"));
    assert!(!own.place.join("state/update/Bracefly-8.0.0.bin").exists());
    assert_eq!(own.text(), "Version 9.0.0 available");
    assert!(!own.file().exists());
    assert_eq!(own.at_the_end(), None);
    assert!(!own.driven.workspace.offers(Command::InstallUpdate));
    own.driven.press_status("Update 9.0.0 available");
    assert_eq!(own.asked(), ["update.txt", NAME]);
    assert_eq!(own.note().as_deref(), Some("Update 9.0.0 ready"));
    assert!(own.driven.workspace.offers(Command::InstallUpdate));
    // Nothing happens at the end that the user did not want.
    assert_eq!(own.at_the_end(), None);
    own.driven.run(Command::InstallUpdate);
    assert_eq!(own.at_the_end(), Some((own.file(), true)));
}

/// Where the editor cannot put anything in its place the page of the release opens.
#[test]
fn a_program_that_nobody_installed_only_tells_of_a_newer_version() {
    let mut own = trial("elsewhere", "9.0.0", "");
    own.driven.platform.can_be_updated = false;
    own.driven.send(&Event::Tick);
    assert_eq!(own.asked(), ["update.txt"]);
    assert_eq!(own.note().as_deref(), Some("Update 9.0.0 available"));
    own.driven.run(Command::InstallUpdate);
    assert_eq!(own.driven.platform.addresses, [PAGE]);
    assert_eq!((own.at_the_end(), own.driven.platform.quit), (None, false));
}

#[test]
fn whoever_wants_none_is_left_alone_until_they_ask() {
    let mut own = trial("off", "9.0.0", "updates = \"off\"\n");
    own.driven.send(&Event::Tick);
    assert_eq!((own.asked(), own.note()), (Vec::new(), None));
    assert_eq!(own.text(), "Off");
    own.driven.run(Command::CheckForUpdates);
    assert_eq!(own.asked(), ["update.txt"]);
    let shown = own.driven.rows_of_page().join("\n");
    assert!(
        shown.contains("Text editor for Windows and macOS"),
        "{shown}"
    );
    assert_eq!(own.text(), "Version 9.0.0 available");
}

#[test]
fn the_newest_version_says_so_and_clears_up() {
    let mut own = trial("newest", crate::VERSION, "");
    own.place.write("state/update/Bracefly-0.0.1.bin", "old");
    own.place.write("state/other.txt", "kept");
    own.driven.send(&Event::Tick);
    assert_eq!(
        (own.asked(), own.note()),
        (vec!["update.txt".to_owned()], None)
    );
    assert_eq!(own.text(), "Up to date");
    assert!(!own.place.join("state/update/Bracefly-0.0.1.bin").exists());
    assert!(own.place.join("state/other.txt").exists());
}

/// What was fetched the last time is not fetched again, unless it is not whole.
#[test]
fn a_file_that_lies_there_is_looked_at_before_it_counts() {
    let mut own = trial("there", "9.0.0", "");
    let write = |own: &Trial, data: &[u8]| {
        let path = format!("state/update/{NAME}");
        own.place.write(&path, data);
    };
    write(&own, DATA);
    own.place.write("state/update/Bracefly-8.0.0.bin", "old");
    own.driven.send(&Event::Tick);
    assert_eq!(own.asked(), ["update.txt"]);
    assert_eq!(own.at_the_end(), Some((own.file(), false)));
    assert!(!own.place.join("state/update/Bracefly-8.0.0.bin").exists());
    // Somebody changed it since: it does not take the place of anything.
    write(&own, b"something else");
    assert_eq!(own.at_the_end(), None);
    own.driven.run(Command::CheckForUpdates);
    assert_eq!(own.asked(), ["update.txt", NAME]);
    assert_eq!(own.at_the_end(), Some((own.file(), false)));
    // When the system ends the editor nothing new begins.
    own.driven.workspace.session_ends(&mut own.driven.platform);
    assert_eq!(own.at_the_end(), None);
}

#[test]
fn a_look_that_fails_is_told_of_on_the_page_alone() {
    let mut own = trial("fails", "9.0.0", "");
    own.files.lock().expect("no panic").pop();
    own.driven.send(&Event::Tick);
    assert_eq!(own.asked(), ["update.txt", NAME]);
    assert_eq!((own.note(), own.at_the_end()), (None, None));
    assert_eq!(own.text(), "The server responded with 503");
    assert!(own.driven.platform.errors.is_empty());
    // Another one is told of as what it is.
    let other = (NAME.to_owned(), b"somebody else's".to_vec());
    own.files.lock().expect("no panic").push(other);
    own.driven.run(Command::CheckForUpdates);
    assert_eq!(own.text(), "The signature of the update is invalid");
    assert!(!own.file().exists());
    own.files.lock().expect("no panic").clear();
    own.driven.platform.server = None;
    own.driven.run(Command::CheckForUpdates);
    let state = own.driven.workspace.editor.borrow().updates.state.clone();
    assert!(matches!(state, State::Failed(_)), "{state:?}");
}

/// While a thread looks nobody begins another look, and an answer counts for a day.
#[test]
fn one_look_at_a_time_and_one_a_day() {
    let mut own = trial("day", crate::VERSION, "");
    own.driven.platform.held = Some(Vec::new());
    own.driven.send(&Event::Tick);
    own.driven.run(Command::CheckForUpdates);
    assert_eq!(own.text(), "Checking\u{2026}");
    let tasks = own.driven.platform.held.take().expect("the tasks");
    let looks: Vec<Option<Event>> = { tasks.into_iter() }
        .map(|task| task())
        .filter(|event| *event == Some(Event::Updates))
        .collect();
    assert_eq!(looks.len(), 1);
    assert_eq!(own.asked(), ["update.txt"]);
    own.driven.send(&Event::Updates);
    assert_eq!(own.text(), "Up to date");
    own.driven.key(Key::Down);
    assert_eq!(own.asked(), [""; 0]);
    // A computer that runs for less than a day has no such moment.
    let long_ago = Instant::now().checked_sub(DAY + Duration::from_secs(1));
    if let Some(looked) = long_ago {
        own.driven.workspace.editor.borrow_mut().updates.looked = Some(looked);
        own.driven.send(&Event::Tick);
        assert_eq!(own.asked(), ["update.txt"]);
    }
}

/// The page says at once what a look found, and not with the next event.
#[test]
fn the_page_about_does_not_lag_behind() {
    let mut own = trial("page", "9.0.0", "");
    own.driven.run(Command::About);
    own.driven.platform.held = Some(Vec::new());
    own.driven.send(&Event::Tick);
    own.driven.run(Command::CheckForUpdates);
    let shown = own.driven.rows_of_page().join("\n");
    assert!(shown.contains("Updates Checking\u{2026}"), "{shown}");
    for task in own.driven.platform.held.take().expect("the tasks") {
        if task() == Some(Event::Updates) {
            assert!(own.driven.send(&Event::Updates));
        }
    }
    let shown = own.driven.rows_of_page().join("\n");
    assert!(shown.contains("Updates Version 9.0.0 ready"), "{shown}");
}

/// The note is to be seen, stays when a window gets narrow, and is read once.
#[test]
fn the_status_bar_makes_way_for_the_note() {
    let mut own = trial("bar", "9.0.0", "");
    own.driven.open(&own.place, "app/a.txt");
    own.driven.send(&Event::Tick);
    let note = "Update 9.0.0 ready";
    let window = whole_window();
    let palette = window.palette();
    assert_eq!(own.driven.bar_at(30), ["1:1", note]);
    let glyphs = glyphs_of(&own.driven.workspace.frame(&window));
    let mut of_the_note = glyphs.iter().filter(|glyph| glyph.color == palette.name);
    assert!(of_the_note.any(|glyph| glyph.character == 'U'));
    let told = told_of(&mut own.driven.workspace, &window);
    let parts = told.nodes().iter().map(|node| &node.part);
    let parts: Vec<&Part> = parts.filter(|part| part.name.contains("9.0.0")).collect();
    let [part] = parts[..] else {
        panic!("{parts:?}");
    };
    assert_eq!((part.name.as_str(), part.role), (note, Role::Button));
    assert_eq!(part.value, "");
}

/// The page has the button that fits, and the setting only where it counts.
#[test]
fn the_pages_offer_what_can_be_done() {
    let mut own = trial("pages", "9.0.0", "updates = \"notify\"\n");
    own.driven.window = Some(Viewport {
        width: 1400,
        height: 2400,
        ..whole_window()
    });
    own.driven.run(Command::About);
    let rows = |own: &mut Trial| own.driven.rows_of_page().join("\n");
    let shown = rows(&mut own);
    assert!(shown.contains("Updates Version 9.0.0 available"), "{shown}");
    assert!(shown.contains("Check for Updates"), "{shown}");
    assert!(
        shown.contains("to check for updates, by commands"),
        "{shown}"
    );
    own.driven.run(Command::InstallUpdate);
    let shown = rows(&mut own);
    assert!(shown.contains("Restart and Update"), "{shown}");
    let mut found = |build: Build| {
        own.driven.workspace.editor.borrow_mut().build = build;
        own.driven.run(Command::Settings);
        own.driven.run(Command::SelectAll);
        own.driven.typed("updates");
        rows(&mut own)
    };
    let look = "Looks for a new version of Bracefly";
    let with = found(for_a_release());
    assert!(with.contains("Automatic Notify Off"), "{with}");
    assert!(with.contains(look), "{with}");
    let without = found(Build::default());
    assert!(!without.contains("Automatic Notify Off"), "{without}");
    assert!(!without.contains(look), "{without}");
}

/// A build for a release.
pub(in crate::workspace) fn for_a_release() -> Build {
    Build {
        updates: "https://example.org/o/bracefly/releases/latest/download/update.txt",
        key: KEY,
        ..Build::default()
    }
}
