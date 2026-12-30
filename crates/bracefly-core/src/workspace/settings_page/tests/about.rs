//! The last section, about the program itself.

use super::{Focus, Part, Row, Target, page, read};
use crate::facts::Build;
use crate::frame::{Rect, Viewport};
use crate::settings::Section;
use crate::testing::Place;
use crate::ui::{Command, Event, Facts, Key, Language};
use crate::workspace::driven::{Driven, folder, started};
use std::time::Duration;

/// A window in which all of the section shows.
fn whole_window() -> Viewport {
    Viewport {
        width: 1400,
        height: 2000,
        ..super::whole_window()
    }
}

/// What the system says in these tests.
fn facts() -> Facts {
    Facts {
        graphics: "Direct3D 11, a card with a name".to_owned(),
        screen: Some((2560, 1440)),
        memory: Some(61 << 20),
        first_frame: Some(Duration::from_millis(34)),
        running: Some(Duration::from_secs(8040)),
    }
}

/// A window with the folder `app` that shows the section.
fn about(test: &str, language: Language) -> (Place, Driven) {
    let place = folder(&format!("page-about-{test}"), &[("app/a.txt", "one\n")]);
    let session = Some(place.join("state/session.toml"));
    let mut windows = started(&place, session, &[place.join("app")], language);
    let mut driven = windows.pop().expect("a window");
    driven.platform.facts = facts();
    driven.workspace.editor.borrow_mut().build = Build {
        commit: "fecc488",
        day: "2026-12-27",
        compiler: "1.101.0",
        ..Build::default()
    };
    driven.open(&place, "app/a.txt");
    driven.window = Some(whole_window());
    assert!(driven.run(Command::About));
    (place, driven)
}

/// The button that runs `command`, and the one of the folder at `place`.
fn button(command: Command) -> Target {
    Target::Row(Row::Command(command), Part::Main)
}

fn folder_at(place: usize) -> Target {
    Target::Row(Row::Folder(place), Part::Main)
}

#[test]
fn it_says_what_is_known_of_the_program_and_the_computer() {
    let (_place, mut driven) = about("facts", Language::English);
    assert_eq!(driven.the_page().section, Section::About);
    let rows = driven.rows_of_page().join("\n");
    let version = crate::VERSION;
    for text in [
        "Bracefly",
        "Text editor for Windows and macOS",
        &format!("Version {version} (fecc488)"),
        "Build date December 27, 2026",
        "Built with Rust 1.101.0",
        "System Test 1.0",
        "Graphics Direct3D 11, a card with a name",
        "2560 \u{D7} 1440, 100%",
        "Startup time 34 ms",
        "Memory usage 61 MB",
        "1 window, 1 file",
        "Uptime 2 h 14 min",
        "Formatters 20",
        "Bracefly collects no usage data and sends no crash reports.",
        "Unicode Character Database Unicode License v3",
    ] {
        assert!(rows.contains(text), "{text}\n{rows}");
    }
    // In German as well, and what nobody knows has no row.
    let (_place, mut driven) = about("german", Language::German);
    driven.workspace.editor.borrow_mut().build = Build::default();
    driven.platform.facts = Facts::default();
    driven.press_target(Target::Section(Section::Keys));
    driven.press_target(Target::Section(Section::About));
    let rows = driven.rows_of_page().join("\n");
    assert!(
        rows.contains("Texteditor für Windows und macOS")
            && rows.contains(&format!("Version {version}")),
        "{rows}"
    );
    assert!(
        rows.contains("Bildschirm 100 %") && rows.contains("1 Fenster, 1 Datei"),
        "{rows}"
    );
    for text in [
        "Erstellt am",
        "Erstellt mit",
        "Grafik",
        "Speicherbelegung",
        "Erstes Bild",
    ] {
        assert!(!rows.contains(text), "{text}\n{rows}");
    }
}

#[test]
fn it_is_the_last_section_and_the_menu_leads_there() {
    let (_place, mut driven) = about("section", Language::English);
    // The command goes to the tab that is there, and the list has it at the bottom.
    let count = driven.workspace.tabs.len();
    driven.press_target(Target::Section(Section::Look));
    driven.run(Command::About);
    assert_eq!(driven.workspace.tabs.len(), count);
    assert_eq!(driven.the_page().section, Section::About);
    let list = driven.place_of(Target::Section(Section::About));
    let keys = driven.place_of(Target::Section(Section::Keys));
    let (area, _) = driven.page_area(&driven.above());
    assert!(list.y > keys.y + 500.0);
    let below = area.y + area.height - list.y - list.height;
    assert!((below - 12.0).abs() < 1.5, "{below}");
    // In a low window it follows the others, and the list can be scrolled to it.
    driven.window = Some(Viewport {
        height: 240,
        ..whole_window()
    });
    driven.send(&Event::Tick);
    let above = driven.above();
    let place = |driven: &Driven, section| {
        let place = driven.place_in(Target::Section(section), &above);
        place.expect("a section")
    };
    let next = place(&driven, Section::About).y - place(&driven, Section::Keys).y;
    assert!((next - 36.0).abs() < 0.5, "{next}");
}

#[test]
fn it_shows_where_the_editor_keeps_what() {
    let (place, mut driven) = about("places", Language::English);
    let rows = driven.rows_of_page().join("");
    // A long path goes on in the next row, below the button beside it.
    let text = rows
        .replace(' ', "")
        .replace("Open", "")
        .replace("Show", "");
    for path in ["own/settings.toml", "state"] {
        let path = place.join(path).to_string_lossy().replace(' ', "");
        assert!(text.contains(&path), "{path}\n{rows}");
    }
    assert!(rows.contains("Local history, 0 bytes"), "{rows}");
    // Each folder shows in the file manager, and one that is not there yet has the
    // one above it shown.
    place.write("state/session.toml", "");
    driven.press_target(folder_at(2));
    assert_eq!(driven.platform.folders, [place.join("state")]);
    std::fs::remove_dir_all(place.join("state")).ok();
    driven.press_target(folder_at(3));
    assert_eq!(driven.platform.folders[1], place.0);
    // That of the settings opens the file.
    driven.press_target(button(Command::OpenSettingsFile));
    assert_eq!(driven.selected().0, "settings.toml");
    // Without a session and settings only the program has one.
    let place = Place::new("page-about-nowhere");
    let mut driven = page(&place, Language::English);
    driven.window = Some(whole_window());
    driven.run(Command::About);
    let above = driven.above();
    assert!(driven.place_in(folder_at(1), &above).is_some());
}

#[test]
fn its_facts_can_be_copied_and_its_texts_shown() {
    let (_place, mut driven) = about("copy", Language::English);
    let area = driven.place_of(button(Command::CopyFacts));
    let label = |driven: &mut Driven| read(&driven.drawn(), area).join(" ");
    assert_eq!(label(&mut driven), "Copy Details");
    driven.press_target(button(Command::CopyFacts));
    let copied = driven.platform.clipboard.clone().expect("a text");
    assert!(copied.contains("\nMemory: 61 MB\n"), "{copied}");
    assert!(copied.contains("\nScreen: 2560 x 1440, 100%\n"), "{copied}");
    assert_eq!(label(&mut driven), "Copied");
    // It says so until the user looks at something else.
    driven.press_target(Target::Section(Section::Keys));
    driven.press_target(Target::Section(Section::About));
    assert_eq!(label(&mut driven), "Copy Details");
    // While another program holds the clipboard, nothing is said.
    driven.platform.clipboard_is_taken = true;
    driven.press_target(button(Command::CopyFacts));
    assert_eq!(label(&mut driven), "Copy Details");
    driven.press_target(button(Command::Licenses));
    assert!(driven.whole_text().contains("Permission is hereby granted"));
    driven.run(Command::About);
    driven.press_target(button(Command::WhatIsNew));
    let page = &driven.workspace.tabs.active().expect("a tab").page;
    assert!(matches!(page, Some(crate::workspace::page::Page::News(_))));
}

#[test]
fn the_keys_go_to_all_its_buttons() {
    let (_place, mut driven) = about("keys", Language::English);
    let mut stops = Vec::new();
    driven.key(Key::Tab);
    while let Focus::Row(row) = driven.the_page().focus {
        stops.push(row);
        if !driven.key(Key::Tab) {
            break;
        }
    }
    assert_eq!(
        stops,
        [
            Row::Command(Command::CopyFacts),
            Row::Command(Command::WhatIsNew),
            Row::Command(Command::OpenSettingsFile),
            Row::Folder(1),
            Row::Folder(2),
            Row::Folder(3),
            Row::Folder(4),
            Row::Command(Command::Licenses),
        ]
    );
    driven.key(Key::Up);
    driven.key(Key::Enter);
    assert_eq!(driven.platform.folders.len(), 1);
    driven.key(Key::Down);
    driven.key(Key::Enter);
    assert!(
        driven
            .whole_text()
            .contains("Their licenses are listed below")
    );
}

#[test]
fn the_facts_are_those_of_now() {
    let (_place, mut driven) = about("now", Language::English);
    assert!(
        driven
            .rows_of_page()
            .join("\n")
            .contains("Memory usage 61 MB")
    );
    driven.platform.facts.memory = Some(72 << 20);
    // They count for a second, and with the next look at the section they are new.
    driven.send(&Event::Tick);
    let since = std::time::Instant::now().checked_sub(Duration::from_secs(2));
    let page = driven.workspace.settings_tab().expect("the page");
    page.about.asked_at(since.expect("a time"));
    assert!(driven.send(&Event::Tick));
    assert!(
        driven
            .rows_of_page()
            .join("\n")
            .contains("Memory usage 72 MB")
    );
    driven.platform.facts.memory = Some(80 << 20);
    driven.press_target(Target::Section(Section::Keys));
    driven.press_target(Target::Section(Section::About));
    assert!(
        driven
            .rows_of_page()
            .join("\n")
            .contains("Memory usage 80 MB")
    );
}

#[test]
fn the_history_is_counted_on_a_thread_once_for_a_visit() {
    let (place, mut driven) = about("history", Language::English);
    driven.press_target(Target::Section(Section::Keys));
    // Every save keeps what the file had, and nothing is counted meanwhile.
    driven.platform.held = Some(Vec::new());
    driven.press_target(Target::Section(Section::About));
    let chronicle = driven.workspace.editor.borrow().chronicle.clone();
    let former = crate::chronicle::Former {
        text: crate::rope::Rope::from("what it had before"),
        since: std::time::SystemTime::now(),
        is_own: true,
    };
    chronicle.keep(&place.join("app/a.txt"), &[former]);
    let tasks = driven.platform.held.take().expect("the tasks");
    assert_eq!(tasks.len(), 1);
    let shows = |driven: &mut Driven| {
        let rows = driven.rows_of_page();
        let row = rows.iter().find(|row| row.contains("Local history"));
        row.expect("a row").clone()
    };
    assert!(shows(&mut driven).contains("Local history, 0 bytes"));
    for task in tasks {
        assert_eq!(task(), Some(Event::Counted));
    }
    assert!(driven.send(&Event::Counted));
    let bytes = chronicle.counted();
    assert!(bytes > 0);
    let amount = crate::facts::amount(bytes, Language::English);
    let told = shows(&mut driven);
    assert!(told.contains(&format!("Local history, {amount}")), "{told}");
    // It is counted again with the next visit only.
    driven.platform.held = Some(Vec::new());
    let since = std::time::Instant::now().checked_sub(Duration::from_secs(2));
    let page = driven.workspace.settings_tab().expect("the page");
    page.about.asked_at(since.expect("a time"));
    driven.send(&Event::Tick);
    assert_eq!(driven.platform.held.as_ref().map(Vec::len), Some(0));
    driven.press_target(Target::Section(Section::Keys));
    driven.press_target(Target::Section(Section::About));
    assert_eq!(driven.platform.held.as_ref().map(Vec::len), Some(1));
}

#[test]
fn in_a_narrow_page_all_of_it_stands_one_below_the_other() {
    let (_place, mut driven) = about("narrow", Language::English);
    let row_of = |driven: &mut Driven, text: &str| {
        let (area, _) = driven.page_area(&driven.above());
        let rows = read(&driven.drawn(), area);
        let place = rows.iter().position(|row| row.contains(text));
        place.unwrap_or_else(|| panic!("{text} {rows:?}"))
    };
    let version = row_of(&mut driven, "Built with");
    assert_eq!(row_of(&mut driven, "Graphics"), version);
    driven.window = Some(Viewport {
        width: 840,
        ..whole_window()
    });
    driven.send(&Event::Tick);
    assert!(row_of(&mut driven, "Graphics") > row_of(&mut driven, "Built with"));
    // The buttons stand below the name then, and nothing is cut at the right edge.
    let copy = driven.place_of(button(Command::CopyFacts));
    let (area, _) = driven.page_area(&driven.above());
    let whole = Rect {
        height: copy.y - area.y,
        ..area
    };
    assert!(read(&driven.drawn(), whole).join(" ").contains("Bracefly"));
    let news = driven.place_of(button(Command::WhatIsNew));
    assert!(news.x > copy.x + copy.width && (news.y - copy.y).abs() < 0.5);
    assert!(news.x + news.width < area.x + area.width);
    // Where there is still less room, the second button stands below the first, and
    // the name is whole beside a smaller icon.
    driven.window = Some(Viewport {
        width: 440,
        ..whole_window()
    });
    driven.send(&Event::Tick);
    let copy = driven.place_of(button(Command::CopyFacts));
    let news = driven.place_of(button(Command::WhatIsNew));
    let (area, _) = driven.page_area(&driven.above());
    assert!(
        news.y >= copy.y + copy.height && (news.x - copy.x).abs() < 0.5,
        "{copy:?} {news:?} {area:?}"
    );
    assert!(news.x + news.width < area.x + area.width);
    let rows = read(&driven.drawn(), area);
    assert!(rows.iter().any(|row| row.ends_with("Bracefly")), "{rows:?}");
    // The cards begin below both.
    let above = Rect {
        height: news.y + news.height + 12.0 - area.y,
        ..area
    };
    let rows = read(&driven.drawn(), above);
    assert!(rows.iter().all(|row| row != "Program"), "{rows:?}");
}

#[test]
fn the_search_finds_its_buttons() {
    let (_place, mut driven) = about("search", Language::English);
    driven.run(Command::Find);
    driven.typed("licenses");
    let rows = driven.rows_of_page();
    assert_eq!(rows[0], "Search results");
    assert!(rows.iter().any(|row| row == "About Bracefly"), "{rows:?}");
    driven.press_target(button(Command::Licenses));
    assert!(
        driven
            .whole_text()
            .contains("Their licenses are listed below")
    );
}
