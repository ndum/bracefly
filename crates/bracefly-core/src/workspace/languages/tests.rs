use std::path::{Path, PathBuf};

use super::*;
use crate::debug::debuggers::Debugger;
use crate::formatting::tools::Tool;
use crate::icons::Icon;
use crate::lang::Language as FileLanguage;
use crate::testing::{Place, glyphs_of};
use crate::theme::TokenKind;
use crate::ui::{App, Command, Event, Key, Language as UiLanguage};
use crate::watch::Scope;
use crate::workspace::driven::{Driven, FILE, folder, started, whole_window};
use crate::workspace::own_files::MOST;

const NIM: &str = "name = \"Nim\"\nextensions = [\"nim\"]\nkeywords = [\"fn const\"]\n\
                   line_comment = \"//\"\n";

/// The place of the file of the language `name` beside the settings file.
fn at(name: &str) -> String {
    let (folder, _) = FILE.rsplit_once('/').expect("a folder for the settings");
    format!("{folder}/{}/{name}.toml", FileLanguage::FOLDER)
}

/// Windows for the folder `app` of a place with `files`, `count` of them.
fn windows(test: &str, files: &[(&str, &str)], count: usize) -> (Place, Vec<Driven>) {
    let place = folder(&format!("languages-{test}"), files);
    let folders: Vec<PathBuf> = ["app", "other"][..count]
        .iter()
        .map(|folder| place.join(folder))
        .collect();
    let driven = started(&place, None, &folders, UiLanguage::English);
    assert_eq!(driven.len(), count);
    (place, driven)
}

impl Driven {
    /// The language of the active text, by its name.
    fn language_of_text(&self) -> &'static str {
        let tab = self.workspace.active_text().expect("a text");
        tab.doc().view.language().name(UiLanguage::English)
    }

    /// The kinds of the characters in the first line of the active text that
    /// are not plain, as the frame colours them.
    fn colored(&mut self, text: &str) -> bool {
        let palette = whole_window().palette();
        let glyphs = glyphs_of(&self.workspace.frame(&whole_window()));
        let keyword = palette.token(TokenKind::Keyword);
        let shown: String = glyphs
            .iter()
            .filter(|glyph| glyph.color == keyword)
            .map(|glyph| glyph.character)
            .collect();
        shown.contains(text)
    }
}

#[test]
fn a_file_beside_the_settings_adds_a_language_from_the_start() {
    let (nim, html) = (at("nim"), at("page"));
    let files = [
        ("app/a.nim", "fn main\n"),
        ("app/b.tpl", "<p>\n"),
        (nim.as_str(), NIM),
        (html.as_str(), "like = \"html\"\nextensions = [\"tpl\"]\n"),
        // What is no TOML by its name, and what lies deeper, is none.
        (&at("note").replace(".toml", ".txt"), "name = \"Note\"\n"),
    ];
    let (place, mut driven) = windows("start", &files, 1);
    let driven = &mut driven[0];
    assert_eq!(driven.notice(), "");
    driven.open(&place, "app/a.nim");
    assert_eq!(driven.language_of_text(), "Nim");
    assert!(driven.colored("fn"));
    driven.open(&place, "app/b.tpl");
    assert_eq!(driven.language_of_text(), "page");
    // Its files have a badge of their own in the tree.
    let nim = FileLanguage::from_id("nim").expect("the language");
    assert_eq!(Icon::of_file("a.nim"), Icon::Code(nim));
    // The list has it, and it can be chosen for another file.
    driven.run(Command::ChangeLanguage);
    driven.typed("nim");
    driven.key(Key::Enter);
    assert_eq!(driven.language_of_text(), "Nim");
    assert_eq!(FileLanguage::from_id("note"), None);
}

#[test]
fn every_window_follows_a_file_that_comes_changes_and_goes() {
    let files = [
        ("app/a.nim", "fn main\n"),
        ("other/b.nim", "const a\n"),
        ("other/c.md", "```nim\nfn a\n```\n"),
    ];
    let (place, mut driven) = windows("follow", &files, 2);
    let [one, two] = driven.as_mut_slice() else {
        panic!("two windows");
    };
    one.open(&place, "app/a.nim");
    two.open(&place, "other/c.md");
    assert!(!two.colored("fn"));
    two.open(&place, "other/b.nim");
    assert_eq!(one.language_of_text(), "Plain Text");
    // Somebody makes the folder with a file, which the watch of the settings file
    // tells.
    let folders = [FileLanguage::FOLDER, Debugger::FOLDER, Tool::FOLDER].map(Path::new);
    let of_settings = |driven: &Driven| {
        let mut watches = driven.platform.watches.iter();
        watches.any(|watch| {
            let is_told = folders.iter().all(|folder| watch.counts(folder));
            matches!(watch.scope, Scope::Entry(_)) && is_told
        })
    };
    assert!(of_settings(one) && of_settings(two));
    place.write(&at("nim"), NIM);
    let changed = |one: &mut Driven, two: &mut Driven| {
        one.send(&Event::SettingsChanged);
        let told = std::mem::take(&mut one.platform.posted);
        assert!(
            told.iter()
                .any(|(_, event)| *event == Event::SettingsChanged)
        );
        two.send(&Event::SettingsChanged);
    };
    changed(one, two);
    assert_eq!(
        (one.language_of_text(), two.language_of_text()),
        ("Nim", "Nim")
    );
    assert!(one.colored("fn") && two.colored("const"));
    // The folder is watched from now on.
    let watch = |driven: &Driven| {
        let mut watches = driven.platform.watches.iter();
        watches.any(|watch| watch.scope == Scope::Own)
    };
    assert!(watch(one) && watch(two));
    // A code block in it is coloured, too.
    two.open(&place, "other/c.md");
    assert!(two.colored("fn"));
    // Another list of keywords, and the choice of a user stays.
    one.run(Command::ChangeLanguage);
    one.typed("nim");
    one.key(Key::Enter);
    place.write(&at("nim"), NIM.replace("fn const", "main"));
    changed(one, two);
    assert!(one.colored("main") && !one.colored("fn"));
    assert_eq!(one.language_of_text(), "Nim");
    // A file that is as it was is not read again.
    let revision = |driven: &Driven| {
        let editor = driven.workspace.editor.borrow();
        editor.settings.languages_revision()
    };
    let before = revision(one);
    one.send(&Event::SettingsChanged);
    assert_eq!(revision(one), before);
    std::fs::remove_file(place.join(at("nim"))).expect("removed");
    changed(one, two);
    assert_eq!(one.language_of_text(), "Plain Text");
    two.open(&place, "other/b.nim");
    assert_eq!(two.language_of_text(), "Plain Text");
}

#[test]
fn the_bar_tells_what_is_wrong_with_a_language_and_opens_its_file() {
    let (broken, wrong) = (at("a"), at("b"));
    let files = [
        ("app/a.txt", "one\n"),
        (broken.as_str(), "name = \"A\"\nkeywords = if\n"),
        (wrong.as_str(), "name = \"B\"\n\nindentation = 99\n"),
    ];
    let (place, mut driven) = windows("trouble", &files, 1);
    let driven = &mut driven[0];
    driven.open(&place, "app/a.txt");
    let bar = driven.notice();
    assert!(bar.starts_with("a.toml, line 2: "), "{bar}");
    driven.press_notice("Open File");
    assert_eq!(driven.selected().0, "a.toml");
    // The next one, once that is right.
    let expect = |driven: &mut Driven, text: &str| {
        driven.send(&Event::SettingsChanged);
        assert_eq!(driven.notice(), text);
    };
    // Another fault in it is told although no language came or went.
    place.write(&broken, "name = \"A\"\n\nkeywords = if\n");
    assert!(driven.send(&Event::SettingsChanged));
    let bar = driven.notice();
    assert!(bar.starts_with("a.toml, line 3: "), "{bar}");
    place.write(&broken, "name = \"A\"\n");
    let text = "b.toml, line 3: Invalid value for indentation. Allowed: a whole number from 1 to \
                16, or \"tab\". Open File ×";
    expect(driven, text);
    // What is right in it counts.
    assert_eq!(
        FileLanguage::from_id("b").map(|own| own.name(UiLanguage::English)),
        Some("B")
    );
    // Closed it stays away until there is something else to tell.
    driven.press_notice("\u{D7}");
    expect(driven, "");
    place.write(&at("c"), "name = \"C\"\n");
    expect(driven, "");
    assert!(FileLanguage::from_id("c").is_some());
    place.write(&wrong, "name = \"B\"\nwords = 1\n");
    expect(
        driven,
        "b.toml, line 2: Unknown field: words. Open File \u{D7}",
    );
    // The settings themselves come first.
    place.write(FILE, "nothing = 1\n");
    driven.send(&Event::SettingsChanged);
    let bar = driven.notice();
    assert!(bar.starts_with("settings.toml, line 1: "), "{bar}");
    place.write(FILE, "");
    std::fs::remove_file(place.join(&wrong)).expect("removed");
    expect(driven, "");
}

#[test]
fn what_is_no_file_of_a_language_is_left_alone() {
    let large = format!("name = \"Large\"\n# {}\n", "x".repeat(1 << 20));
    let inside = at("folder.toml/a");
    let mut files = vec![
        ("app/a.txt".to_owned(), "one\n".to_owned()),
        (at("large"), large),
        (inside, "name = \"Inside\"\n".to_owned()),
    ];
    // One more than are read, by their names.
    files.extend((0..=MOST).map(|number| (at(&format!("n{number:03}")), String::new())));
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(name, text)| (&**name, &**text))
        .collect();
    let (_place, mut driven) = windows("left-alone", &files, 1);
    assert_eq!(driven[0].notice(), "");
    let is_there = |id: &str| FileLanguage::from_id(id).is_some();
    assert!(!is_there("large") && !is_there("folder") && !is_there("a"));
    assert!(is_there("n000") && !is_there(&format!("n{MOST:03}")));
}

/// Such as one that another program still writes.
#[cfg(windows)]
#[test]
fn a_file_that_could_not_be_read_is_tried_again() {
    use std::os::windows::fs::OpenOptionsExt;
    let nim = at("nim");
    let files = [("app/a.nim", "fn main\n"), (nim.as_str(), NIM)];
    let place = folder("languages-again", &files);
    let mut alone = std::fs::OpenOptions::new();
    let held = alone.write(true).share_mode(0).open(place.join(&nim));
    let folders = [place.join("app")];
    let mut driven = started(&place, None, &folders, UiLanguage::English);
    let driven = &mut driven[0];
    let bar = driven.notice();
    assert!(bar.starts_with("nim.toml could not be read: "), "{bar}");
    drop(held.expect("the file, for one program alone"));
    driven.send(&Event::SettingsChanged);
    assert_eq!(driven.notice(), "");
    assert!(FileLanguage::from_id("nim").is_some());
}

#[test]
fn a_new_language_begins_with_a_file_that_says_all_there_is() {
    let (_place, mut driven) = windows("new", &[("app/a.txt", "one\n")], 1);
    let driven = &mut driven[0];
    assert!(driven.run(Command::AddLanguage));
    assert_eq!(driven.selected().0, "my-language.toml");
    assert_eq!(driven.whole_text(), added::new_file(UiLanguage::English));
    assert_eq!(driven.notice(), "");
    // It counts at once.
    assert!(FileLanguage::from_id("my-language").is_some());
    // The next one has a name of its own.
    assert!(driven.run(Command::AddLanguage));
    assert_eq!(driven.selected().0, "my-language-2.toml");
    assert_eq!(driven.platform.errors, [""; 0]);
    // Without a settings file there is no place for one.
    let mut alone = Driven::of(Workspace::new());
    assert!(!alone.run(Command::AddLanguage));
}

#[test]
fn a_language_that_cannot_be_made_tells_why() {
    // A file lies where the folder is to be.
    let place = at("x").replace("/x.toml", "");
    let (_place, mut driven) = windows("not-made", &[("app/a.txt", ""), (&place, "")], 1);
    assert!(!driven[0].run(Command::AddLanguage));
    let errors = driven[0].errors();
    assert!(
        errors[0].starts_with("The file could not be created"),
        "{errors:?}"
    );
}
