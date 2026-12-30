//! Tests of the settings in the windows and of the file that keeps them.

use std::path::PathBuf;

use crate::frame::{FontMetrics, Glyph, Viewport};
use crate::indentation::Level::{self, Spaces, Tab};
use crate::settings;
use crate::testing::{Place, glyphs_of};
use crate::theme::Appearance;
use crate::ui::{App, Command, Event, Key, Language, Modifiers, MouseAction, Style};
use crate::watch::{Scope, Watch};
use crate::workspace::document::Document;
use crate::workspace::driven::{
    Driven, FILE, PRESS, empty_window, folder, rows_of, saved, started, whole_window,
};
use crate::workspace::editor;
use crate::{commands, view::TextView};

mod trouble;
mod writing;

/// The windows for the folders `folders` of `place`.
fn windows<const N: usize>(place: &Place, folders: [&str; N], language: Language) -> [Driven; N] {
    let paths = folders.map(|folder| place.join(folder));
    let windows = started(place, None, &paths, language);
    windows.try_into().ok().expect("a window for each folder")
}

/// One window with the folder `app` of `place`.
fn window(place: &Place) -> Driven {
    let [driven] = windows(place, ["app"], Language::English);
    driven
}

/// The level of indentation of tab `index`.
fn level(driven: &Driven, index: usize) -> Level {
    let doc = driven.workspace.tabs[index].doc();
    doc.view.indentation().level()
}

impl Driven {
    /// The size of the text in the window.
    fn font(&self) -> f32 {
        self.workspace.style().font_size
    }

    /// The names in the rows of the tree.
    fn names_in_tree(&self) -> Vec<&str> {
        let tree = self.workspace.tree.as_ref().expect("a tree");
        tree.rows.iter().map(|row| row.name.as_str()).collect()
    }
}

#[test]
fn what_the_file_says_counts_from_the_start() {
    let text = "font_size = 20\nline_height = 1.5\ncolor_scheme = \"light\"\nlanguage = \"de\"\n\
                tab_width = 8\nuse_tabs = true\nshow_ignored_files = false\n";
    let place = folder(
        "settings-start",
        &[
            ("app/a.txt", "one\n"),
            ("app/b.log", "log\n"),
            ("app/.gitignore", "*.log\n"),
            (FILE, text),
        ],
    );
    let mut driven = window(&place);
    let style = Style {
        font_size: 20.0,
        terminal_font_size: 20.0,
        line_height: 1.5,
        appearance: Some(Appearance::Light),
        ..Style::default()
    };
    assert_eq!(driven.workspace.style(), style);
    assert_eq!(driven.workspace.language, Language::German);
    assert_eq!(driven.names_in_tree(), ["app", ".gitignore", "a.txt"]);
    driven.open(&place, "app/a.txt");
    assert_eq!(level(&driven, 0), Tab(8));
    assert_eq!(editor::chosen_language(&place.join(FILE)), Some("de"));
    // Without a file the defaults count, and none is made.
    std::fs::remove_file(place.join(FILE)).expect("removed");
    let mut driven = window(&place);
    assert_eq!(driven.workspace.style(), Style::default());
    assert_eq!(driven.workspace.language, Language::English);
    let all = ["app", ".gitignore", "a.txt", "b.log"];
    assert_eq!(driven.names_in_tree(), all);
    driven.open(&place, "app/a.txt");
    assert_eq!(level(&driven, 0), Spaces(4));
    assert_eq!(driven.notice(), "");
    assert_eq!(editor::chosen_language(&place.join(FILE)), None);
    assert!(!place.join(FILE).exists());
}

#[test]
fn a_file_has_the_settings_however_it_opens() {
    let files = [
        ("app/a.txt", "one\n"),
        ("app/b.txt", "two\n"),
        ("app/c.txt", "three\n"),
        (FILE, "tab_width = 8\n"),
    ];
    let place = folder("settings-ways", &files);
    let start = |paths: &[PathBuf]| {
        let session = Some(place.join("session.toml"));
        let mut windows = started(&place, session, paths, Language::English);
        windows.pop().expect("a window")
    };
    // Named at the start, from a later one, and chosen in the tree.
    let mut driven = start(&[place.join("app"), place.join("app/a.txt")]);
    driven.send(&Event::OpenPaths {
        paths: vec![place.join("app/b.txt")],
        wait: None,
        routed: false,
    });
    driven.choose_in_tree("c.txt");
    driven.key(Key::Enter);
    let levels = |driven: &Driven| -> Vec<Level> { (0..3).map(|tab| level(driven, tab)).collect() };
    assert_eq!(levels(&driven), [Spaces(8); 3]);
    // Under another name, and after another program was at the files.
    driven.choose_in_tree("a.txt");
    driven.run(Command::Rename);
    driven.key(Key::Home);
    driven.search("x");
    assert!(place.join("app/xa.txt").exists());
    assert_eq!(levels(&driven), [Spaces(8); 3]);
    place.write("app/.editorconfig", "root = true\n");
    driven.send(&Event::FilesChanged);
    assert_eq!(levels(&driven), [Spaces(8); 3]);
    // Kept in the session.
    driven.run(Command::Quit);
    assert_eq!(levels(&start(&[])), [Spaces(8); 3]);
}

#[test]
fn a_new_text_has_the_settings_and_keeps_them_in_its_file() {
    let files = [("app/a.txt", "one\n"), (FILE, "tab_width = 8\n")];
    let place = folder("settings-new-text", &files);
    let mut driven = empty_window(&place, Language::English);
    driven.run(Command::NewFile);
    driven.key(Key::Tab);
    assert_eq!(driven.whole_text(), " ".repeat(8));
    driven.platform.save_as = Some(place.join("app/b.txt"));
    driven.run(Command::SaveAs);
    assert_eq!(driven.selected().0, "b.txt");
    driven.key(Key::Tab);
    assert_eq!(driven.whole_text(), " ".repeat(16));
}

#[test]
fn a_change_of_the_file_counts_in_every_window_at_once() {
    let files = [("one/a.txt", "a\n"), ("two/b.txt", "b\n")];
    let place = folder("settings-everywhere", &files);
    let [mut one, mut two] = windows(&place, ["one", "two"], Language::English);
    one.open(&place, "one/a.txt");
    two.open(&place, "two/b.txt");
    // The first events of the watches have nothing new.
    for driven in [&mut one, &mut two] {
        assert!(!driven.send(&Event::SettingsChanged));
        let told = std::mem::take(&mut driven.platform.posted);
        let mut events = told.iter().map(|(_, event)| event);
        assert!(!events.any(|event| *event == Event::SettingsChanged));
    }
    // The watch of either window may be the first to tell.
    assert!(one.others_write(&place, "font_size = 15\ntab_width = 8\n"));
    assert_eq!((one.font(), level(&one, 0)), (15.0, Spaces(8)));
    let id = two.workspace.window_id();
    let told = std::mem::take(&mut one.platform.posted);
    assert_eq!(told, [(id, Event::SettingsChanged)]);
    assert!(two.send(&Event::SettingsChanged));
    assert_eq!((two.font(), level(&two, 0)), (15.0, Spaces(8)));
    // Told again, by its own watch, neither changes nor tells anything.
    for driven in [&mut one, &mut two] {
        assert!(!driven.send(&Event::SettingsChanged));
        assert!(driven.platform.posted.is_empty());
    }
    // A window that opens later has them, too.
    one.send(&Event::OpenPaths {
        paths: vec![place.join("own")],
        wait: None,
        routed: false,
    });
    let later = one.platform.windows.pop().expect("a window");
    assert_eq!(later.style().font_size, 15.0);
}

#[test]
fn the_file_can_go_and_come_back() {
    let files = [("app/a.txt", "a\n"), (FILE, "font_size = 20\n")];
    let place = folder("settings-gone", &files);
    let mut driven = window(&place);
    std::fs::remove_file(place.join(FILE)).expect("removed");
    assert!(driven.send(&Event::SettingsChanged));
    assert_eq!(driven.font(), 14.0);
    std::fs::remove_dir_all(place.join("own")).expect("removed");
    assert!(!driven.send(&Event::SettingsChanged));
    assert!(driven.others_write(&place, "font_size = 9\n"));
    assert_eq!(driven.font(), 9.0);
    assert_eq!(driven.notice(), "");
}

#[test]
fn the_language_is_the_chosen_one_or_that_of_the_system() {
    let files = [("app/a.txt", "one\n"), (FILE, "language = \"en\"\n")];
    let place = folder("settings-language", &files);
    let [mut driven] = windows(&place, ["app"], Language::SwissGerman);
    let hint = |driven: &mut Driven, text: &str| {
        let shown = driven.rows_shown();
        assert!(shown.iter().any(|row| row.contains(text)), "{shown:?}");
    };
    assert_eq!(driven.workspace.language, Language::English);
    hint(&mut driven, "Command Palette");
    driven.run(Command::CommandPalette);
    driven.typed("increase");
    let palette = driven.workspace.frame(&whole_window()).overlay;
    let shown = rows_of(palette.glyphs.iter());
    let has_name = shown.iter().any(|row| row.contains("Increase Font Size"));
    assert!(has_name, "{shown:?}");
    driven.key(Key::Escape);
    // The region decides about the spelling, whoever chose German.
    assert!(driven.others_write(&place, "language = \"de\"\n# mine\n"));
    assert_eq!(driven.workspace.language, Language::SwissGerman);
    hint(&mut driven, "Befehlspalette");
    assert!(driven.others_write(&place, "language = \"en\" # mine\n"));
    hint(&mut driven, "Command Palette");
    assert!(driven.others_write(&place, "language = \"system\"\n"));
    assert_eq!(driven.workspace.language, Language::SwissGerman);
    let [mut driven] = windows(&place, ["app"], Language::English);
    driven.others_write(&place, "language = \"de\"\n");
    assert_eq!(driven.workspace.language, Language::German);
}

#[test]
fn every_open_text_follows_unless_something_else_says_it() {
    let config = "root = true\n[*.rs]\nindent_style = space\nindent_size = 3\n";
    let files = [
        ("app/.editorconfig", config),
        ("app/a.txt", "one\n"),
        ("app/b.txt", "one\n  two\n    three\n"),
        ("app/c.rs", "fn main() {}\n"),
        ("app/d.txt", "chosen\n"),
    ];
    let place = folder("settings-texts", &files);
    let mut driven = window(&place);
    for name in ["app/a.txt", "app/b.txt", "app/c.rs", "app/d.txt"] {
        driven.open(&place, name);
    }
    driven.run(Command::ChangeIndentation);
    driven.search("6 spaces");
    let properties = driven.workspace.conventions().without_file();
    let text = Document::new(TextView::without_file(properties), None);
    driven.workspace.add_new(text);
    let levels = |driven: &Driven| -> Vec<Level> { (0..5).map(|tab| level(driven, tab)).collect() };
    let before = [Spaces(4), Spaces(2), Spaces(3), Spaces(6), Spaces(4)];
    assert_eq!(levels(&driven), before);
    assert!(driven.others_write(&place, "tab_width = 8\nuse_tabs = true\n"));
    let after = [Tab(8), Spaces(2), Spaces(3), Spaces(6), Tab(8)];
    assert_eq!(levels(&driven), after);
    // The texts that open from now on begin with it.
    driven.key(Key::Tab);
    assert_eq!(driven.whole_text(), "\t");
}

#[test]
fn the_limits_of_the_highlighting_follow() {
    // A line of 103 characters, and a short one.
    let text = format!("// {}\n// b\n", "a".repeat(100));
    let files = [("app/a.rs", &*text), (FILE, "highlight_line_limit = 102\n")];
    let place = folder("settings-limits", &files);
    let mut driven = window(&place);
    driven.open(&place, "app/a.rs");
    let is_colored = |driven: &mut Driven| {
        let glyphs = glyphs_of(&driven.workspace.frame(&whole_window()));
        let color = |letter| {
            let is_text =
                |glyph: &&Glyph| glyph.x > 296.0 && (32.0..790.0).contains(&glyph.baseline);
            let found = glyphs.iter().filter(is_text);
            let found = found.rev().find(|glyph| glyph.character == letter);
            found.map(|glyph| glyph.color)
        };
        color('a') == color('b')
    };
    assert!(!is_colored(&mut driven));
    assert!(driven.others_write(&place, "highlight_line_limit = 103\n# up to\n"));
    assert!(is_colored(&mut driven));
    assert!(driven.others_write(&place, "highlight_line_limit = 100\n"));
    assert!(!is_colored(&mut driven));
}

#[test]
fn ignored_files_leave_the_tree_and_come_back() {
    let files = [
        ("app/a.txt", "one\n"),
        ("app/b.log", "log\n"),
        ("app/.gitignore", "*.log\n"),
    ];
    let place = folder("settings-ignored", &files);
    let mut driven = window(&place);
    let (all, some) = (
        ["app", ".gitignore", "a.txt", "b.log"],
        ["app", ".gitignore", "a.txt"],
    );
    assert_eq!(driven.names_in_tree(), all);
    assert!(driven.others_write(&place, "show_ignored_files = false\n"));
    assert_eq!(driven.names_in_tree(), some);
    // The active file has a row as soon as something is done with it there,
    // and it keeps the row.
    driven.open(&place, "app/b.log");
    assert_eq!(driven.names_in_tree(), some);
    driven.run(Command::Rename);
    assert_eq!(driven.names_in_tree(), all);
    driven.key(Key::Home);
    driven.search("x");
    assert_eq!(driven.errors(), [""; 0]);
    let renamed = ["app", ".gitignore", "a.txt", "xb.log"];
    assert_eq!(driven.names_in_tree(), renamed);
    // While a name is typed the rows stay as they are.
    driven.workspace.keys = crate::workspace::Keys::Tree;
    driven.run(Command::NewFile);
    let rows = driven.names_in_tree().len();
    driven.others_write(&place, "");
    assert_eq!(driven.names_in_tree().len(), rows);
    driven.key(Key::Escape);
    assert_eq!(driven.names_in_tree(), renamed);
    // So have the folders above it.
    place.write("app/.gitignore", "out/\n*.log\n");
    place.write("app/out/deep/c.txt", "three\n");
    place.write(FILE, "show_ignored_files = false\n");
    let mut driven = window(&place);
    driven.open(&place, "app/out/deep/c.txt");
    assert_eq!(driven.names_in_tree(), some);
    driven.run(Command::Rename);
    let shown = ["app", "out", "deep", "c.txt", ".gitignore", "a.txt"];
    assert_eq!(driven.names_in_tree(), shown);
    // A folder that opens later begins without them.
    let mut driven = empty_window(&place, Language::English);
    driven.platform.open = Some(place.join("app"));
    assert!(driven.run(Command::Open));
    assert_eq!(driven.names_in_tree(), some);
}

#[test]
fn the_file_is_watched_wherever_it_lies_or_is_to_lie() {
    let place = folder("settings-watched", &[("app/a.txt", "one\n")]);
    let entry = |folder: PathBuf, name: &str| Watch {
        folder,
        scope: Scope::Entry(name.into()),
    };
    let tree = Watch {
        folder: place.join("app"),
        scope: Scope::Tree,
    };
    let mut driven = window(&place);
    // Its folder has yet to be made.
    let to_come = [entry(place.to_path_buf(), "own"), tree.clone()];
    assert_eq!(driven.platform.watches, to_come);
    driven.others_write(&place, "font_size = 15\n");
    let there = [entry(place.join("own"), "settings.toml"), tree.clone()];
    assert_eq!(driven.platform.watches, there);
    std::fs::remove_dir_all(place.join("own")).expect("removed");
    driven.send(&Event::SettingsChanged);
    assert_eq!(driven.platform.watches, to_come);
    // Larger Font makes the folder, and the end of the write sees that.
    driven.run(Command::LargerFont);
    assert_eq!(driven.platform.watches, there);
    // A file that lies elsewhere is watched there as well.
    std::fs::remove_file(place.join(FILE)).expect("removed");
    place.write("other/mine.toml", "font_size = 21\n");
    place.link_file(FILE, &place.join("other/mine.toml"));
    driven.send(&Event::SettingsChanged);
    let other = std::fs::canonicalize(place.join("other")).expect("a folder");
    let both = [there[0].clone(), entry(other, "mine.toml"), tree];
    assert_eq!(driven.platform.watches, both);
    assert_eq!(driven.font(), 21.0);
}

#[test]
fn without_a_place_for_the_file_the_settings_last_as_long_as_the_editor() {
    let place = folder("settings-nowhere", &[("a.txt", "one\n")]);
    let mut driven = Driven::new(&place);
    driven.platform.held = Some(Vec::new());
    assert!(driven.run(Command::LargerFont));
    assert_eq!(driven.font(), 15.0);
    assert!(!driven.run(Command::OpenSettingsFile));
    assert!(!driven.send(&Event::SettingsChanged));
    assert_eq!(driven.font(), 15.0);
    driven.workspace.closed(&mut driven.platform);
    assert!(driven.platform.held.is_some_and(|held| held.is_empty()));
    assert_eq!(driven.platform.errors, [""; 0]);
}

#[test]
fn a_new_window_takes_what_changed_while_there_was_none() {
    let files = [("app/a.txt", "one\n"), (FILE, "font_size = 20\n")];
    let place = folder("settings-windowless", &files);
    let started = editor::start(None, Some(place.join(FILE)), &[place.join("app")], |_| None);
    // On macOS the editor goes on without a window, so nobody is told.
    drop(started.windows);
    place.write(FILE, "font_size = 30\n");
    let window = (started.new_window)();
    assert_eq!(window.style().font_size, 30.0);
}

#[test]
fn the_palette_has_the_commands_in_both_languages() {
    let place = folder("settings-palette", &[("app/a.txt", "one\n")]);
    let [english] = windows(&place, ["app"], Language::English);
    let [german] = windows(&place, ["app"], Language::German);
    let names = [
        (english, ["increase font", "decrease font", "reset font"]),
        (german, ["größe erhö", "größe verr", "größe zurück"]),
    ];
    for (mut driven, names) in names {
        driven.others_write(&place, "font_size = 20\n");
        for (name, size) in names.into_iter().zip([21.0, 20.0, 14.0]) {
            driven.run(Command::CommandPalette);
            driven.search(name);
            assert_eq!(driven.font(), size, "{name}");
        }
    }
}

#[test]
fn the_settings_file_opens_and_is_made_when_there_is_none() {
    let place = folder("settings-open", &[("app/a.txt", "one\n")]);
    let mut driven = window(&place);
    driven.open(&place, "app/a.txt");
    assert!(driven.run(Command::OpenSettingsFile));
    let text = settings::new_file(Language::English);
    assert_eq!((saved(&place), driven.whole_text()), (text.clone(), text));
    assert_eq!(driven.selected().0, "settings.toml");
    assert_eq!(driven.notice(), "");
    assert_eq!(driven.font(), 14.0);
    // It is watched from now on, and its folder as that of any open file.
    let folder = place.join("own");
    let watches = driven.platform.watches.iter();
    let scopes = watches.filter(|watch| watch.folder == folder);
    let scopes: Vec<&Scope> = scopes.map(|watch| &watch.scope).collect();
    let name = Scope::Entry("settings.toml".into());
    assert_eq!(scopes, [&name, &Scope::Entries]);
    // An existing one stays as it is and has one tab.
    driven.others_write(&place, "font_size = 15\n");
    driven.workspace.activate(0);
    assert!(driven.run(Command::OpenSettingsFile));
    assert_eq!(driven.selected().0, "settings.toml");
    assert_eq!(driven.workspace.tab_count(), 2);
    assert_eq!(saved(&place), "font_size = 15\n");
    // In German for who has the interface in German.
    std::fs::remove_dir_all(&folder).expect("removed");
    let [mut driven] = windows(&place, ["app"], Language::SwissGerman);
    driven.run(Command::OpenSettingsFile);
    assert_eq!(saved(&place), settings::new_file(Language::SwissGerman));
    assert_eq!(driven.platform.errors, [""; 0]);
}

#[test]
fn a_settings_file_that_cannot_be_made_tells_why() {
    // A file lies where its folder is to be.
    let files = [("app/a.txt", "one\n"), ("own", "no folder\n")];
    let place = folder("settings-not-made", &files);
    let mut driven = window(&place);
    assert!(!driven.run(Command::OpenSettingsFile));
    let errors = driven.errors();
    assert_eq!(errors.len(), 1);
    assert!(
        errors[0].starts_with("The file could not be created"),
        "{errors:?}"
    );
    assert_eq!(driven.workspace.tab_count(), 0);
}

#[test]
fn every_command_runs_in_the_largest_and_the_smallest_font() {
    let text = "fn main() {\n    let one = 1;\n}\n".repeat(20);
    // Cells of 72 pixels at a scale of 150 %, and of 6 at one of 100 %.
    let sizes = [(108.0, 65.0, 130.0, 110.0), (6.0, 4.0, 7.0, 6.0)];
    for (size, cell_width, line_height, ascent) in sizes {
        for (width, height) in [(1000, 824), (420, 300), (90, 40)] {
            let font = FontMetrics {
                size,
                cell_width,
                line_height,
                ascent,
                height: size * 1.2,
                widths: None,
                is_bold: false,
            };
            let viewport = Viewport {
                width,
                height,
                text: font,
                interface: font,
                ..whole_window()
            };
            // Some of the commands change the files.
            let files = [("app/a.rs", &*text), ("app/b.txt", "one\n")];
            let place = folder("settings-sizes", &files);
            let mut driven = window(&place);
            driven.open(&place, "app/b.txt");
            driven.open(&place, "app/a.rs");
            let mut send = |event: &Event| {
                driven
                    .workspace
                    .handle(event, &viewport, &mut driven.platform);
                driven.workspace.frame(&viewport);
            };
            let key = |key| Event::Key {
                key,
                modifiers: Modifiers::default(),
            };
            for entry in commands::PALETTE {
                send(&Event::Command(entry.command));
                send(&Event::Text("o".to_owned()));
                send(&key(Key::Down));
                #[expect(clippy::cast_precision_loss, reason = "small numbers")]
                for (x, y) in [(width / 2, height / 2), (width - 1, height - 1), (1, 1)] {
                    for action in [PRESS, MouseAction::Drag, MouseAction::Release] {
                        send(&Event::Mouse {
                            action,
                            x: x as f32,
                            y: y as f32,
                            modifiers: Modifiers::default(),
                        });
                    }
                }
                send(&key(Key::Escape));
            }
        }
    }
}
