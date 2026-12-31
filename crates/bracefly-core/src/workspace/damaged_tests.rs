//! Files that are not what they were: damaged by the disk, cut in the middle, or made by
//! somebody who means harm. Those of the editor itself, its session, settings, copies,
//! history and the languages, formatters and debuggers of the user, may not keep it from
//! starting, and those of a folder may not end it.

use std::path::{Path, PathBuf};

use super::any_use_tests::{FILES, check};
use super::driven::{Driven, FILE, close_at_once, crash, folder, started, whole_window};
use super::tests::pause_passes;
use crate::frame::Viewport;
use crate::testing::{Place, Random, damaged, has_usual_numbers};
use crate::ui::{Command, Event, Key, Language, Modifiers, SaveChoice};

/// What a folder can have beside the files of [`FILES`], for those who look for what can be
/// started, for the formatters and for Git.
const OTHERS: &[(&str, &str)] = &[
    (
        "app/.bracefly/run.toml",
        "[[run]]\nname = \"Serve\"\ncommand = \"python tool.py --port 80\"\nfolder = \"sub\"\n\
         environment = { MODE = \"dev\" }\n\n[[run]]\nname = \"All\"\nruns = [\"Serve\"]\n",
    ),
    (
        "app/Cargo.toml",
        "[package]\nname = \"tide\"\nversion = \"0.1.0\"\n\n[[bin]]\nname = \"tide\"\npath = \
         \"main.rs\"\n\n[workspace]\nmembers = [\"sub\", \"more/*\"]\n",
    ),
    (
        "app/package.json",
        "{\"name\": \"tide\", \"scripts\": {\"dev\": \"node a.js\", \"test\": \"vitest\"}, \
         \"prettier\": {\"semi\": false}}\n",
    ),
    (
        "app/pyproject.toml",
        "[project]\nname = \"tide\"\n\n[tool.ruff]\nline-length = 100\n",
    ),
    ("app/go.mod", "module example.org/tide\n\ngo 1.25\n"),
    (
        "app/Makefile",
        ".PHONY: all\nall: build\n\t@echo one\nbuild:\n\tcc a.c\n",
    ),
    (
        "app/pom.xml",
        "<project><artifactId>tide</artifactId><packaging>jar</packaging></project>\n",
    ),
    (
        "app/Tide.csproj",
        "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><OutputType>Exe</OutputType>\
         </PropertyGroup></Project>\n",
    ),
    (
        "app/wave.svg",
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 9 9\"><defs><g id=\"a\"><path \
         d=\"M1 1h7v7z\"/></g></defs><use href=\"#a\"/></svg>\n",
    ),
    ("app/.prettierrc", "{\"tabWidth\": 2}\n"),
    ("app/rustfmt.toml", "max_width = 90\n"),
];

/// Whether `text` could name another computer, which no test may ask for a file.
fn leads_away(text: &[u8]) -> bool {
    let text = String::from_utf8_lossy(text);
    let places = [
        "\"\\\\", "'\\\\", "\"//", "'//", "\"\\/", "\"/\\\\", " \\\\", "=\\\\", "=//",
    ];
    places.iter().any(|place| text.contains(place))
}

/// All files below `folder`, in the order of their names.
fn files_in(folder: &Path) -> Vec<PathBuf> {
    let mut all = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let entries = std::fs::read_dir(folder).expect("a folder");
        for entry in entries {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                folders.push(path);
            } else if path.file_name().is_some_and(|name| name != "lock") {
                all.push(path);
            }
        }
    }
    all.sort();
    all
}

/// The windows of an editor whose session and settings lie in `place`.
fn begin(place: &Place) -> Vec<Driven> {
    let session = place.join("own/session.toml");
    let mut windows = started(
        place,
        Some(session),
        &[place.join("app")],
        Language::English,
    );
    for driven in &mut windows {
        driven.send(&Event::Tick);
    }
    windows
}

/// An editor that did a bit of everything and ended without a goodbye.
fn used(place: &Place) {
    place.write(
        FILE,
        "auto_save = false\nlanguage = \"en\"\nfont_size = 14\n",
    );
    let mut windows = begin(place);
    let mut driven = windows.pop().expect("a window");
    driven.platform.choice = Some(SaveChoice::Save);
    for command in [
        Command::AddLanguage,
        Command::AddFormatter,
        Command::AddDebugger,
    ] {
        driven.run(command);
        driven.run(Command::Save);
    }
    for (name, _) in FILES {
        driven.open(place, name);
        driven.typed("one ");
        driven.run(Command::Save);
    }
    // Save is for all of them, so what is not saved comes after it.
    for (name, _) in FILES {
        driven.open(place, name);
        driven.typed("two");
        driven.a_second_passes();
    }
    driven.open(place, "app/main.rs");
    driven.run(Command::ToggleBreakpoint);
    driven.run(Command::OpenBeside);
    driven.run(Command::Find);
    driven.typed("tide");
    driven.key(Key::Enter);
    driven.run(Command::FindInFolder);
    driven.typed("one");
    driven.key(Key::Enter);
    driven.run(Command::NewFile);
    driven.typed("never saved");
    pause_passes(&mut driven.workspace);
    driven.send(&Event::Tick);
    crash(vec![driven]);
}

/// Goes through all tabs, until each has its text or says why it has none.
fn see_every_text(driven: &mut Driven) {
    let size = whole_window();
    for _ in 0..driven.workspace.tabs.len() {
        driven.run(Command::NextTab);
        for _ in 0..9 {
            let index = driven.workspace.tabs.active_index();
            let has_tab = index < driven.workspace.tabs.len();
            if !(has_tab && driven.is_reading()) {
                break;
            }
            driven.wait();
            driven.send(&Event::Tick);
        }
        check(driven, &size, false);
    }
}

/// What somebody does with a window right after the start.
fn look_around(driven: &mut Driven, place: &Place, random: &mut Random) {
    close_at_once(&driven.workspace);
    driven.platform.cancels = true;
    see_every_text(driven);
    let mut size = whole_window();
    for name in [
        random.pick(FILES).0,
        random.pick(OTHERS).0,
        random.pick(OTHERS).0,
    ] {
        driven.send(&Event::OpenPaths {
            paths: vec![place.join(name)],
            wait: None,
            routed: false,
        });
        check(driven, &size, true);
    }
    see_every_text(driven);
    let commands = [
        Command::Outline,
        Command::Settings,
        Command::SwitchPreview,
        Command::Run,
        Command::Debug,
        Command::EditRuns,
        Command::Format,
        Command::CompleteWord,
        Command::FileHistory,
        Command::RecentFiles,
        Command::QuickOpen,
        Command::ReopenClosedTab,
        Command::ToggleTerminal,
        Command::FindNext,
        Command::NextTab,
        Command::Undo,
    ];
    for _ in 0..8 {
        driven.run(random.pick(&commands));
        size.width = random.pick(&[300, 1000]);
        check(driven, &size, false);
    }
    let modifiers = Modifiers::default();
    for key in [Key::Down, Key::End, Key::Enter, Key::Escape] {
        driven.send_in(&Event::Key { key, modifiers }, &Viewport { ..size });
    }
    driven.typed("x");
    check(driven, &whole_window(), true);
}

fn damaged_start(name: &str, seed: u64) {
    let mut random = Random(seed);
    let place = folder(&format!("damaged-{name}"), FILES);
    for (name, text) in OTHERS {
        place.write(name, text);
    }
    used(&place);
    let own: Vec<(PathBuf, Vec<u8>)> = files_in(&place)
        .into_iter()
        .map(|path| (path.clone(), std::fs::read(path).expect("a file")))
        .collect();
    // Each kind of them is as often damaged as any other.
    let kinds = ["own/unsaved", "own/history", "own", "app", "app/.bracefly"];
    let kinds = kinds.map(|kind| {
        let folder = place.join(kind);
        let is_its = |(path, _): &&(PathBuf, Vec<u8>)| match kind {
            "own" => path.starts_with(&folder) && path.extension().is_some_and(|own| own == "toml"),
            _ => path.starts_with(&folder),
        };
        own.iter().filter(is_its).collect::<Vec<_>>()
    });
    let counts = kinds.each_ref().map(Vec::len);
    assert!(
        counts[0] > 9 && counts[1] > 20 && counts[2] > 4 && counts[4] == 1,
        "{counts:?}"
    );
    // Each takes a while, and whoever tries other numbers has it.
    let rounds = if has_usual_numbers() { 4 } else { 24 };
    for round in 0..rounds {
        // Everything as it was, but for a few files.
        for path in files_in(&place) {
            std::fs::remove_file(path).expect("removed");
        }
        for (path, text) in &own {
            std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
            std::fs::write(path, text).expect("written");
        }
        let mut names = Vec::new();
        for _ in 0..=random.below(3) {
            let kind = &kinds[random.below(kinds.len())];
            let (path, text) = kind[random.below(kind.len())];
            let mut text = damaged(text, &mut random);
            if leads_away(&text) {
                text.clear();
            }
            std::fs::write(path, &text).expect("written");
            names.push((path.strip_prefix(&*place).expect("in it").to_owned(), text));
        }
        let told = Told { round, names };
        let mut windows = begin(&place);
        for driven in &mut windows {
            look_around(driven, &place, &mut random);
        }
        // An editor that stays keeps the copies for itself.
        crash(windows);
        std::mem::forget(told);
    }
}

/// What was damaged, which a failure prints.
struct Told {
    round: usize,
    names: Vec<(PathBuf, Vec<u8>)>,
}

impl Drop for Told {
    fn drop(&mut self) {
        println!("round {}", self.round);
        for (name, text) in &self.names {
            let text = String::from_utf8_lossy(text);
            let start: String = text.chars().take(1500).collect();
            println!(
                "--- {} with {} bytes\n{start:?}",
                name.display(),
                text.len()
            );
        }
    }
}

#[test]
fn an_editor_starts_whatever_its_files_hold() {
    damaged_start("first", 0x0DA4_A6ED_0000_0001);
}

#[test]
fn an_editor_starts_whatever_its_files_hold_second_part() {
    damaged_start("second", 0x0DA4_A6ED_0000_0002);
}
