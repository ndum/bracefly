//! The texts of the editor itself and their tabs, and what can be copied for the report
//! of an error.

use super::*;
use crate::file::Lock;
use crate::testing::Place;
use crate::theme::schemes;
use crate::ui::{App, Command, Key};
use crate::workspace::driven::{Driven, folder, started};

/// The words of `text`, without its lines.
fn words(text: &str) -> Vec<&str> {
    text.split_whitespace().collect()
}

/// What the page with what is new says, if the active tab has it.
fn news(driven: &Driven) -> Option<String> {
    let tab = driven.workspace.tabs.active()?;
    let is_page = matches!(tab.page, Some(Page::News(_)));
    is_page.then(|| said_in(tab).borrow().view.text.to_string())
}

/// The headings of `text`, each with its level.
fn headings(text: &str) -> Vec<(usize, &str)> {
    let lines = text.lines().filter(|line| line.starts_with('#'));
    let parted = |line: &'_ str| line.len() - line.trim_start_matches('#').len();
    lines
        .map(|line| (parted(line), line.trim_start_matches('#').trim()))
        .collect()
}

#[test]
fn every_license_stands_there_in_full() {
    for is_macos in [false, true] {
        let parts = parts(is_macos);
        let text = licenses(Language::English, is_macos);
        let start = "Bracefly contains third-party components.";
        assert!(text.starts_with(start), "{text}");
        for license in [UNICODE_LICENSE, MIT_LICENSE] {
            assert!(text.contains(license.trim()));
        }
        // The program for Windows carries no font.
        assert_eq!(text.contains(CASCADIA_CODE_LICENSE.trim()), is_macos);
        assert!(text.contains("\n\nMIT License\n===========\n\nThe standard library of Rust\n    Copyright (c) The Rust Project Contributors\nbacktrace and rustc-demangle, part of that library\n    Copyright"));
        // Every notice stands below its names and above the permission.
        let permission = text.find(MIT_LICENSE.trim()).expect("the license");
        let (in_rust, bindings) = parts;
        let within = in_rust
            .into_iter()
            .flatten()
            .map(|part| (part, ", part of that library"));
        let bindings = bindings.iter().map(|part| (part, ""));
        let schemes = SCHEMES
            .iter()
            .map(|part| (part, ", color scheme for the terminal"));
        for ((names, notices), after) in within.chain(bindings).chain(schemes) {
            let names = listed(names, Language::English);
            let lines = notices.iter().map(|notice| format!("    {notice}\n"));
            let part = format!("\n{names}{after}\n{}", lines.collect::<String>());
            assert!(text[..permission].contains(&part), "{part}");
        }
        assert_eq!(text.contains("\ngimli, part of that library\n"), is_macos);
        assert_eq!(
            text.contains("objc2-quartz-core and objc2-security\n    Copyright 2026 Mads Marquart"),
            is_macos
        );
        assert_eq!(
            text.contains(
                "windows-threading and windows-time\n    Copyright (c) Microsoft Corporation"
            ),
            !is_macos
        );
        assert!(text.ends_with("SOFTWARE.\n") && !text.contains(['\r', '\t']));
    }
}

/// Only what the editor says itself is in German; the licenses and the
/// notices stay word by word.
#[test]
fn in_german_it_says_the_same_with_the_same_licenses() {
    for is_macos in [false, true] {
        let [english, german] =
            [Language::English, Language::German].map(|language| licenses(language, is_macos));
        let pairs = english.lines().zip(german.lines());
        let mut told: Vec<(&str, &str)> = pairs.filter(|(one, other)| one != other).collect();
        assert_eq!(english.lines().count(), german.lines().count());
        // The line below the heading is as long as it.
        assert!(told.contains(&("MIT License", "MIT-Lizenz")));
        assert!(told.contains(&("===========", "==========")));
        told.retain(|(_, german)| !german.starts_with(['M', '=']));
        assert_eq!(
            told[0].1,
            "Bracefly enthält Komponenten von Drittanbietern. Ihre Lizenzen sind nachstehend \
             aufgeführt."
        );
        assert_eq!(told[1].1, "Die Standardbibliothek von Rust");
        assert_eq!(
            told[2].1,
            "backtrace und rustc-demangle, Bestandteil dieser Bibliothek"
        );
        for (english, german) in &told[2..] {
            let same = english
                .replace(" and ", " und ")
                .replace("part of that library", "Bestandteil dieser Bibliothek")
                .replace(
                    "color scheme for the terminal",
                    "Farbschema für das Terminal",
                );
            assert_eq!(*german, same);
        }
        assert_eq!(told.len(), if is_macos { 21 } else { 14 });
    }
}

#[test]
fn the_license_texts_are_whole() {
    let notice = "Copyright (c) 2019 - Present, Microsoft Corporation,\nwith Reserved Font Name Cascadia Code.";
    assert!(CASCADIA_CODE_LICENSE.starts_with(notice));
    assert!(CASCADIA_CODE_LICENSE.contains("SIL OPEN FONT LICENSE Version 1.1"));
    assert!(
        CASCADIA_CODE_LICENSE
            .trim()
            .ends_with("OTHER DEALINGS IN THE FONT SOFTWARE.")
    );
    assert!(UNICODE_LICENSE.starts_with("UNICODE LICENSE V3"));
    assert!(UNICODE_LICENSE.contains("Copyright © 1991-2026 Unicode, Inc."));
    assert!(UNICODE_LICENSE.ends_with("authorization of the copyright holder.\n"));
    assert!(MIT_LICENSE.starts_with("Permission is hereby granted, free of charge"));
    // As many words as the copy that comes with Rust has.
    assert_eq!(words(MIT_LICENSE).len(), 162);
}

/// The packages in `Cargo.lock` that others made have their notice, and no
/// notice is of a package that went.
#[test]
fn every_package_of_others_has_its_notice() {
    let lock = include_str!("../../../../../Cargo.lock");
    let packages: Vec<&str> = lock
        .lines()
        .filter_map(|line| line.strip_prefix("name = \"")?.strip_suffix('"'))
        .filter(|name| !name.starts_with("bracefly"))
        .collect();
    assert!(packages.len() > 20, "{packages:?}");
    let named: Vec<&str> = [WINDOWS, MACOS]
        .into_iter()
        .flatten()
        .flat_map(|(names, _)| names.iter().copied())
        .collect();
    let mut sorted = named.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, packages);
}

/// Every colour scheme of the terminals is of a project that has its notice, and no
/// notice is of a scheme that went.
#[test]
fn every_color_scheme_has_the_notice_of_its_project() {
    let named = SCHEMES.iter().flat_map(|(names, _)| names.iter().copied());
    let mut schemes: Vec<&str> = schemes::SCHEMES.iter().map(|(name, _)| *name).collect();
    for project in named {
        let before = schemes.len();
        schemes.retain(|name| !name.starts_with(project));
        assert!(schemes.len() < before, "{project}");
    }
    assert_eq!(schemes, [""; 0]);
}

/// The parts of the standard library are those of the version of Rust that
/// the project is pinned to. Fails after a move to another one, until its
/// `COPYRIGHT-library.html` was looked through (see the module).
#[test]
fn the_notices_of_rust_are_those_of_its_pinned_version() {
    const LOOKED_THROUGH: &str = "1.101.0";
    let pinned = include_str!("../../../../../rust-toolchain.toml");
    assert!(pinned.contains(&format!("channel = \"{LOOKED_THROUGH}\"")));
}

/// A window with the folder `app`, whose file `a.txt` is open, and the licenses.
fn after_one(test: &str, language: Language) -> (Place, Driven) {
    let place = folder(&format!("about-{test}"), &[("app/a.txt", "one\n")]);
    let session = Some(place.join("session.toml"));
    let mut windows = started(&place, session, &[place.join("app")], language);
    let mut driven = windows.pop().expect("a window");
    driven.open(&place, "app/a.txt");
    assert!(driven.run(Command::Licenses));
    (place, driven)
}

#[test]
fn of_two_tabs_with_it_that_on_the_side_with_the_keys_is_gone_to() {
    let (_place, mut driven) = after_one("sides", Language::English);
    driven.run(Command::OpenBeside);
    driven.run(Command::Licenses);
    assert_eq!(driven.workspace.tabs.active_index(), 2);
    driven.run(Command::OtherSide);
    driven.run(Command::Licenses);
    assert_eq!(driven.workspace.tabs.active_index(), 1);
}

/// The names on the tabs.
fn tabs(driven: &Driven) -> Vec<String> {
    let count = driven.workspace.tabs.len();
    (0..count)
        .map(|index| driven.workspace.label(index))
        .collect()
}

#[test]
fn a_window_has_one_tab_with_it_and_the_session_none() {
    let (place, mut driven) = after_one("one", Language::English);
    assert_eq!(tabs(&driven), ["a.txt", "Licenses"]);
    assert_eq!(App::title(&driven.workspace), "Licenses - Bracefly");
    // It has said nothing else before.
    assert!(!driven.workspace.tabs[1].doc().view.can_undo());
    // The bindings are those of the system that it runs on.
    let text = driven.whole_text();
    let bindings = ["windows-core", "objc2-app-kit"].map(|name| text.contains(name));
    assert_eq!(bindings, [cfg!(windows), cfg!(target_os = "macos")]);
    // The command goes back to it, also from the tree.
    driven.run(Command::NextTab);
    driven.workspace.keys = Keys::Tree;
    assert!(driven.run(Command::Licenses));
    assert_eq!(
        (
            driven.workspace.tabs.active_index(),
            driven.workspace.tabs.len()
        ),
        (1, 2)
    );
    assert!(driven.workspace.keys == Keys::Text);
    // The next start leaves it out, and it closes without a question.
    driven.run(Command::Quit);
    let session = Some(place.join("session.toml"));
    let mut windows = started(&place, session, &[], Language::English);
    let mut again = windows.pop().expect("a window");
    assert_eq!(tabs(&again), ["a.txt"]);
    // Another tab that cannot be changed is not it, and it takes the keys
    // from the tree.
    place.write("app/b.bin", b"\x89PNG\0");
    again.open(&place, "app/b.bin");
    assert_eq!(again.workspace.tabs[1].doc().lock, Some(Lock::NotText));
    again.workspace.keys = Keys::Tree;
    again.run(Command::Licenses);
    assert!(again.workspace.keys == Keys::Text);
    assert_eq!(tabs(&again), ["a.txt", "b.bin", "Licenses"]);
    again.run(Command::CloseTab);
    again.run(Command::ReopenClosedTab);
    assert_eq!(tabs(&again), ["a.txt", "b.bin"]);
    assert!(driven.platform.asked.is_empty() && again.platform.asked.is_empty());
}

#[test]
fn its_text_can_be_searched_and_copied_and_not_changed() {
    let (_place, mut driven) = after_one("locked", Language::English);
    let text = driven.whole_text();
    for command in [
        Command::Undo,
        Command::Redo,
        Command::Paste,
        Command::Cut,
        Command::DeleteLine,
        Command::DuplicateLine,
        Command::CommentLine,
        Command::ChangeEncoding,
        Command::ChangeLineEnding,
    ] {
        driven.run(command);
        assert_eq!(driven.whole_text(), text, "{command:?}");
    }
    driven.typed("x");
    driven.key(Key::Enter);
    assert_eq!(driven.whole_text(), text);
    let told = "This document is read-only. \u{D7}";
    assert_eq!(driven.notice(), told);
    // Neither does it get a file.
    driven.run(Command::SaveAs);
    driven.run(Command::Save);
    assert!(driven.platform.suggested.is_empty());
    // It can be copied and searched.
    driven.run(Command::SelectAll);
    assert_eq!(driven.selected().1, text);
    driven.run(Command::Find);
    driven.typed("merchantability");
    assert_eq!(driven.selected().1, "MERCHANTABILITY");
    // It has nothing that could be saved a moment later.
    assert_eq!(
        driven.workspace.schedule_saves(&mut driven.platform),
        (false, None)
    );
}

#[test]
fn it_speaks_the_language_of_the_interface() {
    let (folder, mut driven) = after_one("language", Language::SwissGerman);
    assert_eq!(tabs(&driven), ["a.txt", "Lizenzen"]);
    let german = driven.whole_text();
    assert!(german.starts_with("Bracefly enthält Komponenten von Drittanbietern."));
    assert!(german.contains("\nDie Standardbibliothek von Rust\n"));
    // The settings take another one while it is open; its place stays.
    driven.run(Command::Find);
    driven.typed("Unicode, Inc.");
    let place = driven.selected();
    assert_eq!(place.1, "Unicode, Inc.");
    driven.key(Key::Escape);
    driven.others_write(&folder, "language = \"en\"\n");
    assert_eq!(tabs(&driven), ["a.txt", "Licenses"]);
    assert!(
        driven
            .whole_text()
            .starts_with("Bracefly contains third-party components.")
    );
    assert_eq!(driven.selected().1, "Unicode, Inc.");
    let doc = driven.workspace.tabs[1].doc();
    assert!(!doc.view.modified && doc.failure.is_none());
}

#[test]
fn what_is_new_is_a_page_beside_the_tab_of_the_licenses() {
    let (_place, mut driven) = after_one("news", Language::German);
    driven.run(Command::WhatIsNew);
    assert_eq!(tabs(&driven), ["a.txt", "Lizenzen", "Neuerungen"]);
    // Its title is that of its tab, and it begins with the version of the program.
    let start = |title: &str| format!("# {title}\n\n## {}", crate::VERSION);
    let german = news(&driven).expect("the page");
    assert!(german.starts_with(&start("Neuerungen")), "{german}");
    // Each has a place of its own, and the command goes back to it.
    driven.run(Command::Licenses);
    assert_eq!(driven.workspace.tabs.active_index(), 1);
    assert_eq!(news(&driven), None);
    driven.run(Command::WhatIsNew);
    assert_eq!(driven.workspace.tabs.active_index(), 2);
    assert_eq!(driven.workspace.tabs.len(), 3);
    // Another language changes both in their places.
    driven.workspace.language = Language::English;
    driven.workspace.retell_own();
    assert_eq!(tabs(&driven), ["a.txt", "Licenses", "What’s New"]);
    let english = news(&driven).expect("the page");
    assert!(english.starts_with(&start("What’s New")), "{english}");
    assert!(english.contains("\n### Find and replace\n"));
    assert!(german.contains("\n### Suchen und Ersetzen\n"));
    driven.run(Command::Licenses);
    let started = "Bracefly contains third-party components.";
    assert!(driven.whole_text().starts_with(started));
    // Swiss readers get theirs.
    driven.run(Command::WhatIsNew);
    driven.workspace.language = Language::SwissGerman;
    driven.workspace.retell_own();
    let swiss = news(&driven).expect("the page");
    assert_eq!(swiss, german.replace('ß', "ss"));
    assert!(german.contains('ß') && !swiss.contains('ß'));
}

/// No command and no key changes or saves the page, and nothing of it gets into another
/// place.
#[test]
fn the_page_with_what_is_new_only_shows() {
    let (place, mut driven) = after_one("only-shows", Language::English);
    driven.run(Command::WhatIsNew);
    let text = news(&driven);
    assert!(text.is_some());
    for command in [
        Command::Undo,
        Command::Redo,
        Command::SelectAll,
        Command::Copy,
        Command::Cut,
        Command::Paste,
        Command::DeleteLine,
        Command::DuplicateLine,
        Command::CommentLine,
        Command::Find,
        Command::Replace,
        Command::SwitchPreview,
        Command::ChangeEncoding,
        Command::ChangeLineEnding,
        Command::Save,
        Command::SaveAs,
    ] {
        driven.run(command);
        assert_eq!(news(&driven), text, "{command:?}");
    }
    assert!(driven.workspace.tabs[2].bar.is_none(), "nothing to search");
    driven.typed("x");
    driven.key(Key::Enter);
    assert_eq!(news(&driven), text);
    assert_eq!(driven.platform.clipboard, None);
    assert!(driven.platform.suggested.is_empty());
    assert!(!driven.workspace.tabs[2].doc().view.modified);
    // It closes without a question, and the next start leaves it out.
    driven.run(Command::CloseTab);
    assert_eq!(tabs(&driven), ["a.txt", "Licenses"]);
    driven.run(Command::WhatIsNew);
    driven.run(Command::Quit);
    let session = Some(place.join("session.toml"));
    let mut windows = started(&place, session, &[], Language::English);
    let again = windows.pop().expect("a window");
    assert_eq!(tabs(&again), ["a.txt"]);
    assert!(driven.platform.asked.is_empty());
}

/// The English text and the German one go together, and each of their subjects has an
/// icon.
#[test]
fn what_is_new_has_the_same_subjects_in_both_languages() {
    let [english, german] = [NEWS, NEWS_IN_GERMAN].map(headings);
    assert_eq!(english.len(), german.len());
    let number = |version: &str| version.split(' ').next().map(str::to_owned);
    // What is new comes first, so a release cannot go out with the news of another one.
    let newest = english.iter().find(|(level, _)| *level == 2);
    let newest = newest.and_then(|(_, version)| number(version));
    assert_eq!(newest.as_deref(), Some(crate::VERSION));
    let mut subjects = Vec::new();
    for ((level, english), (same, german)) in english.into_iter().zip(german) {
        assert_eq!(level, same, "{english} and {german}");
        match level {
            1 => {}
            2 => assert_eq!(number(english), number(german)),
            3 => {
                let found = SUBJECTS.iter().find(|own| own.1 == english);
                let (icon, _, name) = found.unwrap_or_else(|| panic!("no icon for {english}"));
                assert_eq!(*name, german);
                for language in [Language::English, Language::German, Language::SwissGerman] {
                    let name = language.pick(english, german);
                    assert_eq!(icon_of(&name, language), Some(*icon), "{name}");
                }
                subjects.push(english);
            }
            _ => panic!("the page has no place for {english}"),
        }
    }
    for (_, english, _) in SUBJECTS {
        assert!(subjects.contains(&english), "nothing is new with {english}");
    }
    assert_eq!(icon_of("Nothing", Language::English), None);
}

#[test]
fn the_facts_for_a_report_go_into_the_clipboard() {
    let (place, mut driven) = after_one("facts", Language::German);
    driven.platform.facts.graphics = "a card".to_owned();
    driven.workspace.editor.borrow_mut().build = crate::facts::Build {
        commit: "fecc488",
        day: "2026-12-27",
        compiler: "1.101.0",
        ..crate::facts::Build::default()
    };
    assert!(driven.run(Command::CopyFacts));
    let copied = driven.platform.clipboard.clone().expect("a text");
    let version = format!("Bracefly {} (fecc488)\n", crate::VERSION);
    assert!(copied.starts_with(&version), "{copied}");
    for line in [
        "Built: 2026-12-27, Rust 1.101.0",
        "System: Test 1.0",
        "Graphics: a card",
        "Interface: de",
        "Open: 1 window, 2 tabs",
    ] {
        assert!(copied.lines().any(|own| own == line), "{line} {copied}");
    }
    // Nothing of the user stands there: no folder, no file and no name.
    let folder = place.0.to_string_lossy().into_owned();
    assert!(!copied.contains(&folder) && !copied.contains("a.txt"));
}
