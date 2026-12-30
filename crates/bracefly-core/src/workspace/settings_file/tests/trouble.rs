//! Tests of the bar that tells what is wrong with the settings file.

use super::{FILE, saved, window, windows};
use crate::testing::Place;
use crate::ui::App;
use crate::ui::{Command, Event, Key, Language};
use crate::workspace::driven::{Driven, folder, whole_window};

const CROSS: &str = "\u{D7}";

/// A window with a settings file of the text `text`, in which `a.txt` is open.
fn told(test: &str, text: &str) -> (Place, Driven) {
    let files = [("app/a.txt", "one\n"), ("app/b.txt", "two\n"), (FILE, text)];
    let place = folder(&format!("settings-trouble-{test}"), &files);
    let mut driven = window(&place);
    driven.open(&place, "app/a.txt");
    (place, driven)
}

#[test]
fn the_bar_names_the_first_line_that_does_not_count_and_why() {
    let text = "font_size = 15\ntab_width = 40\nfont_sise = 12\nauto_save = 1\n";
    let (place, mut driven) = told("lines", text);
    // Every other line counts.
    assert_eq!(driven.font(), 15.0);
    let first = "settings.toml, line 2: Invalid value for tab_width. Allowed: a whole number \
                 from 1 to 16.";
    let expect = |driven: &mut Driven, text: &str, bar: String| {
        driven.others_write(&place, text);
        assert_eq!(driven.notice(), bar);
    };
    let others = " 2 more lines are ignored.";
    assert_eq!(
        driven.notice(),
        format!("{first}{others} Open File {CROSS}")
    );
    let text = "\ntab_width = 40\nfont_sise = 12\n";
    let others = " 1 more line is ignored.";
    expect(
        &mut driven,
        text,
        format!("{first}{others} Open File {CROSS}"),
    );
    expect(
        &mut driven,
        "\ntab_width = 40\n",
        format!("{first} Open File {CROSS}"),
    );
    let unknown = "settings.toml, line 1: Unknown setting: font_sise.";
    expect(
        &mut driven,
        "font_sise = 1\n",
        format!("{unknown} Open File {CROSS}"),
    );
    expect(&mut driven, "tab_width = 8\n", String::new());
    // In German, spelled as the region does.
    let place = folder(
        "settings-trouble-german",
        &[("app/a.txt", ""), (FILE, text)],
    );
    let [mut driven] = windows(&place, ["app"], Language::SwissGerman);
    let first = "settings.toml, Zeile 2: Ungültiger Wert für tab_width. Erlaubt: eine ganze Zahl \
                 von 1 bis 16.";
    let others = "1 weitere Zeile wird ignoriert. Datei öffnen";
    assert_eq!(driven.notice(), format!("{first} {others} {CROSS}"));
    driven.others_write(&place, "a = 1\nb = 1\nc = 1\n");
    let first = "settings.toml, Zeile 1: Unbekannte Einstellung: a.";
    let others = "2 weitere Zeilen werden ignoriert. Datei öffnen";
    assert_eq!(driven.notice(), format!("{first} {others} {CROSS}"));
}

#[test]
fn a_file_that_is_no_toml_changes_nothing_and_is_left_alone() {
    let (place, mut driven) = told("broken", "font_size = 20\n");
    let broken = "line_height = 2\nfont_size = 21\ncolor_scheme = light\n";
    assert!(driven.others_write(&place, broken));
    let style = driven.workspace.style();
    assert_eq!((style.font_size, style.line_height), (20.0, 1.5));
    let bar = driven.notice();
    let (first, rest) = (
        "settings.toml, line 3: ",
        "The file is ignored until this is fixed.",
    );
    assert!(
        bar.starts_with(first) && bar.ends_with(&format!("{rest} Open File {CROSS}")),
        "{bar}"
    );
    // A command says so again when the bar was closed.
    driven.press_notice(CROSS);
    assert_eq!(driven.notice(), "");
    assert!(driven.run(Command::LargerFont));
    assert_eq!((driven.notice(), driven.font()), (bar, 20.0));
    assert_eq!(saved(&place), broken);
    // One that is not UTF-8 is none either.
    place.write(FILE, b"# Mine\n# Gr\xF6sse\nfont_size = 22\n");
    driven.send(&Event::SettingsChanged);
    let first = "settings.toml, line 2: Invalid UTF-8. The file is ignored";
    assert!(driven.notice().starts_with(first), "{}", driven.notice());
    assert_eq!(driven.font(), 20.0);
    assert!(driven.others_write(&place, "# Mine\nfont_size = 22\n"));
    assert_eq!((driven.font(), driven.notice()), (22.0, String::new()));
    // From the start on nothing counts but the defaults.
    place.write(FILE, broken);
    let mut driven = window(&place);
    assert_eq!(driven.font(), 14.0);
    assert!(driven.notice().starts_with("settings.toml, line 3: "));
}

#[test]
fn a_closed_bar_stays_closed_in_every_window_until_there_is_something_else() {
    let files = [
        ("one/a.txt", ""),
        ("two/b.txt", ""),
        (FILE, "tab_width = 40\n"),
    ];
    let place = folder("settings-trouble-closed", &files);
    let [mut one, mut two] = windows(&place, ["one", "two"], Language::English);
    let bar = "settings.toml, line 1: Invalid value for tab_width. Allowed: a whole number from \
               1 to 16.";
    for driven in [&mut one, &mut two] {
        assert_eq!(driven.notice(), format!("{bar} Open File {CROSS}"));
    }
    one.press_notice(CROSS);
    let told = std::mem::take(&mut one.platform.posted);
    assert_eq!(told, [(two.workspace.window_id(), Event::SettingsChanged)]);
    assert!(
        two.send(&Event::SettingsChanged),
        "it draws without the bar"
    );
    assert_eq!((one.notice(), two.notice()), (String::new(), String::new()));
    // The same again is nothing else, whatever other lines say.
    assert!(one.others_write(&place, "tab_width = 41\nfont_size = 15\n"));
    assert_eq!(one.notice(), "");
    assert!(one.others_write(&place, "\ntab_width = 40\n"));
    assert!(one.notice().starts_with("settings.toml, line 2: "));
    // Escape closes it as well, and one that went comes back.
    two.open(&place, "two/b.txt");
    assert!(two.key(Key::Escape));
    assert_eq!(one.notice(), "");
    two.others_write(&place, "");
    two.others_write(&place, "\ntab_width = 40\n");
    assert!(two.notice().starts_with("settings.toml, line 2: "));
}

#[test]
fn the_button_opens_the_file_at_the_line() {
    let text = "font_size = 15\n\n\ntab_width = 40\nauto_save = 1\n";
    let (place, mut driven) = told("button", text);
    driven.press_notice("Open File");
    assert_eq!(
        (driven.selected().0, driven.line()),
        ("settings.toml".to_owned(), 4)
    );
    // From the tab of the file itself, and for a file that is no TOML.
    driven.others_write(&place, "font_size = 15\ncolor_scheme = light\n");
    driven.send(&Event::FilesChanged);
    driven.to_start();
    driven.press_notice("Open File");
    assert_eq!((driven.line(), driven.workspace.tab_count()), (2, 2));
}

#[test]
fn what_is_wrong_with_the_open_file_comes_first() {
    let (place, mut driven) = told("order", "tab_width = 40\n");
    let settings = "settings.toml, line 1: ";
    assert!(driven.notice().starts_with(settings));
    driven.typed("x");
    place.write("app/a.txt", "another\n");
    driven.send(&Event::FilesChanged);
    assert!(
        driven
            .notice()
            .starts_with("The file was changed by another program")
    );
    driven.open(&place, "app/b.txt");
    assert!(driven.notice().starts_with(settings));
    // A window without a tab has it above its page.
    let mut driven = window(&place);
    assert!(driven.notice().starts_with(settings));
    let height = driven
        .workspace
        .notice_height(&driven.workspace.active_island(&whole_window()));
    assert!(height > 0.0);
    driven.press_notice("Open File");
    assert_eq!(driven.selected().0, "settings.toml");
}

#[test]
fn a_file_that_cannot_be_read_says_so_and_is_tried_again() {
    let (place, mut driven) = told("unread", "font_size = 20\n");
    // A folder lies in its place.
    std::fs::remove_file(place.join(FILE)).expect("removed");
    std::fs::create_dir(place.join(FILE)).expect("a folder");
    assert!(driven.send(&Event::SettingsChanged));
    let bar = driven.notice();
    let (first, last) = ("settings.toml could not be read: ", format!(" {CROSS}"));
    assert!(bar.starts_with(first) && bar.ends_with(&last), "{bar}");
    // There is no file to open. What counted counts on.
    assert!(!bar.contains("Open File"), "{bar}");
    assert_eq!(driven.font(), 20.0);
    driven.press_notice(CROSS);
    assert!(!driven.send(&Event::SettingsChanged));
    assert_eq!(driven.notice(), "");
    // It cannot take a change either, which counts all the same.
    driven.run(Command::LargerFont);
    let bar = driven.notice();
    let (first, last) = ("The settings could not be saved: ", ". Open File \u{D7}");
    assert!(bar.starts_with(first) && bar.ends_with(last), "{bar}");
    assert_eq!(driven.font(), 21.0);
    std::fs::remove_dir(place.join(FILE)).expect("removed");
    assert!(driven.others_write(&place, "font_size = 9\n"));
    assert_eq!((driven.font(), driven.notice()), (9.0, String::new()));
}

/// Nothing about the file differs when that program lets go of it.
#[cfg(windows)]
#[test]
fn a_file_that_another_program_uses_alone_counts_as_soon_as_it_can_be_read() {
    use std::os::windows::fs::OpenOptionsExt;
    let (place, mut driven) = told("used", "font_size = 20\n");
    place.write(FILE, "font_size = 9\n");
    let mut options = std::fs::OpenOptions::new();
    let user = options.read(true).share_mode(0).open(place.join(FILE));
    let user = user.expect("nobody else uses it");
    assert!(driven.send(&Event::SettingsChanged));
    let told = "settings.toml could not be read: in use by another program.";
    assert_eq!(driven.notice(), format!("{told} {CROSS}"));
    assert_eq!(driven.font(), 20.0);
    drop(user);
    assert!(driven.send(&Event::SettingsChanged));
    assert_eq!((driven.font(), driven.notice()), (9.0, String::new()));
}
