//! The texts of the editor itself, each in a tab that nobody can change: the licenses
//! of everything in the program that others made, word by word, and what is new with
//! each version. The MIT license stands once, below the notices of all the parts that
//! are under it or may be used under it. The rest that there is to say of the program
//! stands in the last section of the settings ([`super::settings_page`]), and what of
//! it helps with an error can be copied.
//!
//! Which parts of others the standard library of Rust holds is written in
//! `share/doc/rust/COPYRIGHT-library.html` of its toolchain and at the top of
//! some of its files. [`IN_RUST`] and [`IN_RUST_ON_MACOS`] have those that end
//! up in the program; a newer version of Rust can have others, which is why a
//! test fails until they were looked through again.

use std::cell::RefCell;
use std::rc::Rc;

use super::document::{Document, Shared, Tab};
use super::page::Page;
use super::preview::Mode;
use super::{Keys, Workspace};
use crate::commands;
use crate::facts::Known;
use crate::fonts::{CASCADIA_CODE_LICENSE, CODE_FONT};
use crate::icons::Icon;
use crate::lang;
use crate::ui::{Command, Language, Platform};

/// The Unicode License v3, which the tables made from the Unicode Character
/// Database are under, those of the editor and those of Rust.
const UNICODE_LICENSE: &str = include_str!("../../../../assets/licenses/Unicode-3.0.txt");

/// The MIT license without a copyright notice.
const MIT_LICENSE: &str = include_str!("../../../../assets/licenses/MIT.txt");

/// What others made and may be used under the MIT license: its names, and its
/// copyright notice word by word.
type Part = (&'static [&'static str], &'static [&'static str]);

/// The notice of the standard library of Rust itself.
const RUST: &str = "Copyright (c) The Rust Project Contributors";

/// What that library holds of others on both systems.
const IN_RUST: &[Part] = &[
    (
        &["backtrace", "rustc-demangle"],
        &["Copyright (c) 2014 Alex Crichton"],
    ),
    (
        &["crossbeam-channel"],
        &["Copyright (c) 2019 The Crossbeam Project Developers"],
    ),
    (&["hashbrown"], &["Copyright (c) 2016 Amanieu d'Antras"]),
    (
        &["rust-memchr"],
        &["Copyright 2015 Andrew Gallant, bluss and Nicolas Koch"],
    ),
];

/// What it holds besides them on macOS.
const IN_RUST_ON_MACOS: &[Part] = &[
    (
        &["addr2line"],
        &["Copyright (c) 2016-2018 The gimli Developers"],
    ),
    // Its license names nobody.
    (&["adler2"], &[]),
    (
        &["gimli"],
        &["Copyright (c) 2015 The Rust Project Developers"],
    ),
    (&["libc"], &["Copyright (c) The Rust Project Developers"]),
    (&["memchr"], &["Copyright (c) 2015 Andrew Gallant"]),
    (
        &["miniz_oxide"],
        &[
            "Copyright 2013-2014 RAD Game Tools and Valve Software",
            "Copyright 2010-2014 Rich Geldreich and Tenacious Software LLC",
            "Copyright (c) 2017 Frommi",
            "Copyright (c) 2017-2024 oyvindln",
        ],
    ),
    (&["object"], &["Copyright (c) 2015 The Gimli Developers"]),
];

/// The bindings to Windows.
const WINDOWS: &[Part] = &[(
    &[
        "windows",
        "windows-collections",
        "windows-core",
        "windows-future",
        "windows-link",
        "windows-numerics",
        "windows-reference",
        "windows-result",
        "windows-strings",
        "windows-threading",
        "windows-time",
    ],
    &["Copyright (c) Microsoft Corporation."],
)];

/// The bindings to macOS.
const MACOS: &[Part] = &[
    (
        &["bitflags"],
        &["Copyright (c) 2014 The Rust Project Developers"],
    ),
    (
        &[
            "block2",
            "dispatch2",
            "objc2",
            "objc2-app-kit",
            "objc2-core-foundation",
            "objc2-core-graphics",
            "objc2-core-services",
            "objc2-core-text",
            "objc2-encode",
            "objc2-foundation",
            "objc2-io-surface",
            "objc2-metal",
            "objc2-quartz-core",
            "objc2-security",
        ],
        &["Copyright 2026 Mads Marquart"],
    ),
];

/// The projects whose values the colour schemes of the terminals have.
const SCHEMES: &[Part] = &[
    (&["Catppuccin"], &["Copyright (c) 2021 Catppuccin"]),
    (&["Dracula"], &["Copyright (c) 2013-present Dracula Theme"]),
    // The files with the colours of this one and of the last one name an author and no
    // copyright.
    (&["Gruvbox"], &["Author: morhetz"]),
    // Without the addresses that stand behind the name.
    (&["Nord"], &["Copyright (c) 2016-present Sven Greb"]),
    (&["One Dark"], &["Copyright (c) 2015 Joshua Dick"]),
    (&["Solarized"], &["Copyright (c) 2011 Ethan Schoonover"]),
    (&["Tokyo Night"], &["Author: Folke Lemaitre"]),
];

/// The parts in the program for macOS or for Windows: those in the standard
/// library of Rust, and the bindings to the system.
const fn parts(is_macos: bool) -> ([&'static [Part]; 2], &'static [Part]) {
    if is_macos {
        ([IN_RUST, IN_RUST_ON_MACOS], MACOS)
    } else {
        ([IN_RUST, &[]], WINDOWS)
    }
}

/// `names` as a list in a sentence of `language`.
fn listed(names: &[&str], language: Language) -> String {
    match names {
        [] => String::new(),
        [name] => (*name).to_owned(),
        [first @ .., last] => {
            let and = language.pick("and", "und");
            format!("{} {and} {last}", first.join(", "))
        }
    }
}

/// The licenses of all `parts` and of the colour schemes, each under its names.
fn notices(language: Language, parts: ([&[Part]; 2], &[Part])) -> String {
    let (in_rust, bindings) = parts;
    let library = language.pick(
        "The standard library of Rust",
        "Die Standardbibliothek von Rust",
    );
    let mut text = format!("{library}\n    {RUST}\n");
    let mut add = |names: String, notices: &[&str]| {
        text.push_str(&format!("{names}\n"));
        for notice in notices {
            text.push_str(&format!("    {notice}\n"));
        }
    };
    let within = language.pick("part of that library", "Bestandteil dieser Bibliothek");
    for (names, notices) in in_rust.into_iter().flatten() {
        add(format!("{}, {within}", listed(names, language)), notices);
    }
    for (names, notices) in bindings {
        add(listed(names, language), notices);
    }
    let colors = language.pick(
        "color scheme for the terminal",
        "Farbschema für das Terminal",
    );
    for (names, notices) in SCHEMES {
        add(format!("{}, {colors}", listed(names, language)), notices);
    }
    text
}

/// What is new with each version, in the words of the changelog, and the same in German.
const NEWS: &str = include_str!("../../../../CHANGELOG.md");
const NEWS_IN_GERMAN: &str = include_str!("about/news-de.md");

/// The subjects that it is about, as the headings call them in English and in German, each
/// with its icon.
const SUBJECTS: [(Icon, &str, &str); 14] = [
    (Icon::Files, "Folders and windows", "Ordner und Fenster"),
    (Icon::Keyboard, "Editing", "Bearbeiten"),
    (Icon::Lines, "Suggestions", "Vorschläge"),
    (
        Icon::Languages,
        "Languages and formatting",
        "Sprachen und Formatierung",
    ),
    (Icon::Find, "Find and replace", "Suchen und Ersetzen"),
    (
        Icon::History,
        "Saving and local history",
        "Speichern und lokaler Verlauf",
    ),
    (Icon::Preview, "Markdown preview", "Markdown-Vorschau"),
    (Icon::Terminal, "Terminal", "Terminal"),
    (Icon::Bug, "Running and debugging", "Ausführen und Debuggen"),
    (Icon::Branch, "Git", "Git"),
    (Icon::Request, "GitHub and GitLab", "GitHub und GitLab"),
    (
        Icon::Settings,
        "Settings and keyboard shortcuts",
        "Einstellungen und Tastenkürzel",
    ),
    (
        Icon::People,
        "Accessibility and input methods",
        "Barrierefreiheit und Eingabemethoden",
    ),
    (
        Icon::Fetch,
        "Installation and updates",
        "Installation und Updates",
    ),
];

/// The icon of the subject that is called `name` in `language`.
pub(super) fn icon_of(name: &str, language: Language) -> Option<Icon> {
    let mut subjects = SUBJECTS.iter();
    let found = subjects.find(|(_, english, german)| language.pick(english, german) == name);
    found.map(|(icon, ..)| *icon)
}

/// A text of the editor itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Own {
    Licenses,
    News,
}

impl Own {
    /// The command that shows it, whose name it has in its tab.
    pub(super) const fn command(self) -> Command {
        match self {
            Self::Licenses => Command::Licenses,
            Self::News => Command::WhatIsNew,
        }
    }

    /// The language that it is written in for a computer.
    pub(super) const fn language(self) -> lang::Language {
        match self {
            Self::Licenses => lang::Language::PlainText,
            Self::News => lang::Language::Markdown,
        }
    }

    /// What it says in `language`.
    pub(super) fn text(self, language: Language) -> String {
        match self {
            Self::Licenses => licenses(language, cfg!(target_os = "macos")),
            Self::News => {
                // Its title is that of its tab, and the one of the file that of its kind.
                let text = language.pick(NEWS, NEWS_IN_GERMAN);
                let rest = text.split_once('\n').map_or("", |(_, rest)| rest);
                let name = commands::name(self.command(), language).unwrap_or_default();
                format!("# {name}\n{rest}")
            }
        }
    }
}

/// The licenses in `language`, of the program for macOS or of that for Windows.
fn licenses(language: Language, is_macos: bool) -> String {
    let about = language.pick(
        "Bracefly contains third-party components. Their licenses are listed below.",
        "Bracefly enthält Komponenten von Drittanbietern. Ihre Lizenzen sind nachstehend \
         aufgeführt.",
    );
    let mut text = format!("{about}\n");
    let mut add = |title: &str, body: &str| {
        let line = "=".repeat(title.chars().count());
        text.push_str(&format!("\n\n{title}\n{line}\n\n{}\n", body.trim()));
    };
    // Windows has a font for code of its own.
    if is_macos {
        add(CODE_FONT, CASCADIA_CODE_LICENSE);
    }
    add("Unicode Character Database", UNICODE_LICENSE);
    let mit = language.pick("MIT License", "MIT-Lizenz");
    let notices = notices(language, parts(is_macos));
    add(&mit, &format!("{notices}\n{MIT_LICENSE}"));
    text
}

/// What `tab` says: the text of its page with what is new, or its own one.
const fn said_in(tab: &Tab) -> &Shared {
    match &tab.page {
        Some(Page::News(text)) => text,
        _ => &tab.doc,
    }
}

impl Workspace {
    /// Shows the text `own` of the editor itself: goes to its tab, or opens it.
    pub(super) fn open_own(&mut self, own: Own) -> bool {
        if let Some(index) = self.tab_where(|tab: &Tab| said_in(tab).borrow().own == Some(own)) {
            self.choose_tab(index);
            return true;
        }
        let properties = self.conventions().without_file();
        let document = Document::of_own(own, self.language, properties);
        let text = Rc::new(RefCell::new(document));
        match own {
            Own::Licenses => self.add(text),
            Own::News => {
                self.add(Rc::new(RefCell::new(Document::of_page())));
                if let Some(tab) = self.tabs.active_mut() {
                    tab.page = Some(Page::News(text));
                    tab.preview.mode = Mode::Preview;
                }
            }
        }
        self.keys = Keys::Text;
        true
    }

    /// Has these texts speak the language that the interface has now.
    pub(super) fn retell_own(&self) {
        for tab in self.tabs.iter() {
            let mut text = said_in(tab).borrow_mut();
            if let Some(own) = text.own {
                text.retell(&own.text(self.language));
            }
        }
    }

    /// All that is known of the program and of the computer now.
    pub(super) fn known_facts(&self, scale: f32, platform: &dyn Platform) -> Known {
        let editor = self.editor.borrow();
        let program = std::env::current_exe().ok();
        let size = program.and_then(|program| program.metadata().ok());
        // What the other windows have is as the session knows it.
        let others = editor.windows.iter().filter(|(id, _)| *id != self.id);
        let others: usize = others.map(|(_, record)| record.tabs.len()).sum();
        let own = self.tabs.iter().filter(|tab| tab.page.is_none()).count();
        Known {
            build: editor.build,
            facts: platform.facts(),
            system: platform.system(),
            size: size.map(|file| file.len()),
            windows: editor.windows.len(),
            tabs: own + others,
            scale,
        }
    }

    /// Puts what helps with an error into the clipboard.
    pub(super) fn copy_facts(&mut self, scale: f32, platform: &mut dyn Platform) -> bool {
        let report = self.known_facts(scale, platform).report(self.language);
        let is_copied = platform.set_clipboard_text(&report);
        self.facts_copied(is_copied);
        is_copied
    }
}

#[cfg(test)]
mod tests;
