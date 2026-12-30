//! The guess against the cases of VS Code's own tests
//! (`textModel.test.ts`), and what follows from it together with the
//! `.editorconfig` files, the language, the settings and a choice of the user.

use super::{Guess, HEAD, Indentation, LINES, Level};
use crate::Rope;
use crate::editorconfig::Properties;
use crate::lang::Language;
use crate::settings::ForFiles;
use crate::ui;

/// The lines that `shapes` describe, each with an `x` behind its blanks: a
/// digit stands for so many spaces and `t` for a tab.
fn lines(shapes: &str) -> Vec<String> {
    let blanks = |shape: char| match shape {
        't' => "\t".to_owned(),
        _ => " ".repeat(shape.to_digit(10).expect("a number of spaces") as usize),
    };
    let shapes = shapes.split_whitespace();
    shapes
        .map(|shape| shape.chars().map(blanks).collect::<String>() + "x")
        .collect()
}

/// The level that the lines of `text` lead to when nothing else is known but
/// `usual`.
fn judged(text: &str, usual: Level) -> Level {
    let guess = Guess::of(&Rope::from(text), usual);
    if guess.tabs.unwrap_or(matches!(usual, Level::Tab(_))) {
        assert_eq!(guess.size, None, "{text:?}");
        Level::Tab(usual.cells())
    } else {
        Level::Spaces(guess.size.unwrap_or(usual.cells()))
    }
}

/// Defaults that no text can show.
const SPACES: Level = Level::Spaces(13370);
const TABS: Level = Level::Tab(13371);

/// Checks `lines` with both of these defaults and both line endings.
fn check(lines: &[String], expected: [Level; 2]) {
    for ending in ["\n", "\r\n"] {
        let text = lines.join(ending);
        let found = [SPACES, TABS].map(|usual| judged(&text, usual));
        assert_eq!(found, expected, "{text:?}");
    }
}

#[test]
fn texts_are_judged_as_in_vs_code() {
    let usual = [SPACES, TABS];
    let tabs = [Level::Tab(13370), TABS];
    let spaces = |size: usize| [Level::Spaces(size); 2];
    for (shapes, count, expected) in [
        ("0", 7, usual),
        ("t 0 0 0 0 0 0", 1, tabs),
        ("2 0 0 0 0 0 0", 1, spaces(2)),
        ("t", 7, tabs),
        ("t 2", 4, [Level::Spaces(2), TABS]),
        ("t 1", 4, tabs),
        ("t t 2 t 2 t 2 t 2", 1, tabs),
        ("t t 0 t 0 t 0 t 2", 1, tabs),
        ("t t 0 t 0 t 0 t 4", 1, tabs),
        ("t t 0 t 0 t 2 t 4", 1, tabs),
        // One space is no level.
        ("0 1 1 1 1 1 1 1", 1, usual),
        ("0 55 1 1 1 1 1 1", 1, [SPACES, Level::Spaces(13371)]),
        ("0 3 3 4", 3, spaces(3)),
        ("0 5 5 4", 3, spaces(5)),
        ("0 7 7 5 0 7 7 4 0 7 7 4", 1, spaces(7)),
        ("0 8 8", 4, spaces(8)),
        ("0 2 2 2 2 0 2 2 2 2", 1, spaces(2)),
        ("0 2 2", 4, spaces(2)),
        ("0 2 4", 4, spaces(2)),
        ("0 2 2 4", 3, spaces(2)),
        ("0 2 2 4 4", 2, spaces(2)),
        ("0 2 4 4", 2, spaces(2)),
        ("0 4 4", 4, spaces(4)),
        ("0 2 4 4 6", 2, spaces(2)),
        ("0 2 4 4 6 6 8", 1, spaces(2)),
        ("0 4 4 4 5 8", 2, spaces(4)),
        ("0 4 4 4 5 8 8", 1, spaces(4)),
        ("0 0 4 4 5 8 8", 2, spaces(4)),
        ("0 1 1 1 1 1 0 3 4 4", 1, spaces(3)),
        // Blanks of both kinds.
        ("t1 1t1 t", 1, tabs),
        ("t t4", 1, tabs),
        ("2t 2 2t 2 2t", 1, tabs),
        // Two lines differ by what follows the blanks that they share.
        ("t t2 t t2 3 3 3 3 3", 1, spaces(2)),
        // Both kinds in one line, and three spaces against two tabs, are no
        // step.
        ("0 2t 0 2t 0 5 5 5", 1, spaces(5)),
        ("tt 5 5", 1, [SPACES, Level::Spaces(13371)]),
        // Issues 44991 (Python), 70832 and 62143.
        ("0 0 0 4 4 8 8 8 0 0 0 8 8 8", 1, spaces(4)),
        ("0 0 0 0 t tt 4 tt t tt t t t t 0", 1, tabs),
        ("0 0 2 2", 1, spaces(2)),
        ("0 2 2", 1, spaces(2)),
        // Issue 249040 (a function with an object that goes in by two
        // spaces) and issue 65668 (a file in YAML, its empty lines left out).
        ("0 4 4 4 8 8 4 4 6 6 4 4 0", 1, spaces(4)),
        (
            "0 0 2 4 6 2 4 2 4 4 4 8 10 4 8 8 4 8 8 10 10 4 8 8 4 8 8 10 4 8 8 4 8",
            1,
            spaces(2),
        ),
    ] {
        // No digit stands for ten.
        let shapes = shapes.replace("10", "55");
        check(&vec![lines(&shapes); count].concat(), expected);
    }
    let blank = |size: usize| " ".repeat(2 * size);
    check(&(0..8).map(blank).collect::<Vec<_>>(), usual);
}

#[test]
fn the_levels_to_choose_from_have_those_of_the_file() {
    let choices = |language, others| {
        let levels = Level::choices(language, others);
        assert!(levels.is_sorted());
        levels
    };
    let usual = choices(Language::Rust, [Level::Spaces(4), Level::Tab(8)]);
    assert_eq!(usual.len(), 16);
    assert_eq!(usual[..2], [Level::Spaces(1), Level::Spaces(2)]);
    assert_eq!(usual[7..9], [Level::Spaces(8), Level::Tab(1)]);
    assert_eq!(usual.last(), Some(&Level::Tab(8)));
    // Wider ones only when the file has them.
    let wider = choices(Language::Rust, [Level::Spaces(12), Level::Tab(16)]);
    assert_eq!(wider.len(), 18);
    assert_eq!((wider[8], wider[17]), (Level::Spaces(12), Level::Tab(16)));
    // YAML has no tabs.
    let yaml = choices(Language::Yaml, [Level::Spaces(2); 2]);
    assert_eq!(yaml, (1..=8).map(Level::Spaces).collect::<Vec<_>>());
}

#[test]
fn a_line_aligned_under_the_text_of_another_does_not_count() {
    let check = |lines: &[&str], size: usize| {
        let lines: Vec<String> = lines.iter().map(ToString::to_string).collect();
        check(&lines, [Level::Spaces(size); 2]);
    };
    // Issue 55818 of VS Code.
    check(
        &[
            "",
            "const foo = require ( 'foo' ),",
            "      bar = require ( 'bar' );",
            "function myFn () {",
            "  const asd = 1,",
            "        dsa = 2;",
            "  return bar ( foo ( asd ) );",
            "}",
            "module.exports = myFn;",
        ],
        2,
    );
    // Lists, where the default is the difference.
    for lines in [
        &["x x", "  x", "  x"][..],
        &["x x", "  x", "  x", "    x"],
        &["<!--test1.md -->", "- item1", "  - item2", "    - item3"],
        &["- one,", "  - two,", "    - three"],
    ] {
        let judged = judged(&lines.join("\n"), Level::Spaces(2));
        assert_eq!(judged, Level::Spaces(2), "{lines:?}");
    }
    // A comma at the end makes the line below it an aligned one.
    let first = "a = b,";
    for (second, first_size) in [("    c", None), ("   c", Some(3))] {
        let text = format!("{first}\n{second}\n");
        let guess = Guess::of(&Rope::from(text.as_str()), SPACES);
        assert_eq!(guess.size, first_size, "{text:?}");
        let text = format!("{}\n{second}\n", first.replace(',', ";"));
        let guess = Guess::of(&Rope::from(text.as_str()), SPACES);
        assert_eq!(guess.size, Some(second.len() - 1), "{text:?}");
        // The comma counts in a line of any length, and with its ending.
        let long = format!("a = {},\r\n{second}\r\n", "ä".repeat(HEAD));
        let guess = Guess::of(&Rope::from(long.as_str()), SPACES);
        assert_eq!(guess.size, first_size, "{second:?}");
    }
    // The line that it is compared with stays the one before.
    let text = "a = b,\n    c\n   d\n";
    let guess = Guess::of(&Rope::from(text), SPACES);
    assert_eq!(guess.size, Some(3));
}

#[test]
fn only_the_first_lines_and_the_start_of_a_line_count() {
    let guess = |text: String| Guess::of(&Rope::from(text), SPACES);
    let nothing = Guess::default();
    let two = Guess {
        tabs: Some(false),
        size: Some(2),
    };
    assert_eq!(guess("x\n".repeat(LINES - 1) + "  x"), two);
    assert_eq!(guess("x\n".repeat(LINES - 1) + "  x\n"), two);
    assert_eq!(guess("x\n".repeat(LINES) + "  x\n"), nothing);
    // More blanks than are looked at.
    assert_eq!(guess(" ".repeat(HEAD) + "x\n"), nothing);
    assert_eq!(
        guess(" ".repeat(HEAD - 1) + "x\n").tabs,
        Some(false),
        "the last byte that is looked at"
    );
    assert_eq!(guess(String::new()), nothing);
}

#[test]
fn a_choice_comes_before_the_files_and_those_before_the_lines() {
    let of = |pairs: &str, text: &str, language| {
        let properties = Properties::of_pairs(pairs);
        Indentation::of(&Rope::from(text), language, &properties)
    };
    let (tabs, spaces, nothing) = ("a\n\tb\n", "a\n   b\n", "a\nb\n");
    let settings = Indentation::default();
    assert_eq!(settings.level(), Level::Spaces(4));
    for (pairs, text, level, width) in [
        ("", nothing, Level::Spaces(4), 4),
        ("", spaces, Level::Spaces(3), 4),
        ("", tabs, Level::Tab(4), 4),
        ("indent_style = tab", spaces, Level::Tab(4), 4),
        (
            "indent_style = tab\nindent_size = 8",
            spaces,
            Level::Tab(8),
            8,
        ),
        (
            "indent_style = tab\nindent_size = 4\ntab_width = 8",
            nothing,
            Level::Tab(8),
            8,
        ),
        ("indent_style = space", nothing, Level::Spaces(4), 4),
        ("indent_style = space", spaces, Level::Spaces(3), 4),
        ("indent_style = space", tabs, Level::Spaces(4), 4),
        (
            "indent_style = space\nindent_size = 6",
            spaces,
            Level::Spaces(6),
            6,
        ),
        ("indent_size = 6", spaces, Level::Spaces(6), 6),
        ("indent_size = 6", tabs, Level::Tab(6), 6),
        ("indent_size = 6", nothing, Level::Spaces(6), 6),
        ("tab_width = 8", spaces, Level::Spaces(3), 8),
        ("tab_width = 8", tabs, Level::Tab(8), 8),
        (
            "indent_size = tab\ntab_width = 8",
            nothing,
            Level::Spaces(8),
            8,
        ),
    ] {
        let found = of(pairs, text, Language::Rust);
        assert_eq!(found, Indentation::new(level, width), "{pairs:?} {text:?}");
        assert_eq!((found.level(), found.tab_width()), (level, width));
        // What the user chose holds instead, and the tabs of the text show
        // as before.
        assert_eq!(
            found.with(Level::Spaces(5)),
            Indentation::new(Level::Spaces(5), width)
        );
        let tab = found.with(Level::Tab(7));
        assert_eq!((tab.level(), tab.tab_width()), (Level::Tab(7), 7));
    }
}

#[test]
fn yaml_and_json_start_with_two_spaces_and_yaml_never_has_tabs() {
    let of = |pairs: &str, text: &str, language| {
        let properties = Properties::of_pairs(pairs);
        Indentation::of(&Rope::from(text), language, &properties).level()
    };
    let with_tab = "indent_style = tab\nindent_size = 8";
    for language in [Language::Yaml, Language::Json, Language::JsonWithComments] {
        assert_eq!(of("", "", language), Level::Spaces(2));
        assert_eq!(of("", "a\n   b\n", language), Level::Spaces(3));
        assert_eq!(of("indent_size = 5", "", language), Level::Spaces(5));
        let (tabs, chosen) = if language == Language::Yaml {
            (Level::Spaces(2), Level::Spaces(2))
        } else {
            (Level::Tab(4), Level::Tab(8))
        };
        assert_eq!(of("", "a\n\tb\n", language), tabs);
        // The size of a tab is none of spaces.
        assert_eq!(of(with_tab, "", language), chosen);
        assert_eq!(Level::Tab(4).suits(language), language != Language::Yaml);
        assert!(Level::Spaces(4).suits(language));
    }
    let lines = "a:\n   b:\n      c\n";
    assert_eq!(of(with_tab, lines, Language::Yaml), Level::Spaces(3));
    assert_eq!(of("", "", Language::Markdown), Level::Spaces(4));
}

#[test]
fn the_settings_count_where_nothing_else_is_known() {
    let of = |settings: (usize, bool), pairs: &str, text: &str, language| {
        let (tab_width, use_tabs) = settings;
        let mut properties = Properties::of_pairs(pairs);
        properties.settings = ForFiles {
            tab_width,
            use_tabs,
            ..ForFiles::default()
        };
        let found = Indentation::of(&Rope::from(text), language, &properties);
        (found.level(), found.tab_width())
    };
    let (three, eight) = ((3, false), (8, true));
    let (tabs, spaces) = ("a\n\tb\n", "a\n  b\n");
    for (settings, pairs, text, language, level, width) in [
        (three, "", "", Language::Rust, Level::Spaces(3), 3),
        (eight, "", "", Language::Rust, Level::Tab(8), 8),
        // Two languages have a level of their own, and one has no tabs.
        (three, "", "", Language::Json, Level::Spaces(2), 3),
        (eight, "", "", Language::Json, Level::Spaces(2), 8),
        (eight, "", "", Language::Yaml, Level::Spaces(2), 8),
        // The lines come first.
        (eight, "", spaces, Language::Rust, Level::Spaces(2), 8),
        (three, "", tabs, Language::Rust, Level::Tab(3), 3),
        // And the files before them, as far as they say something.
        (
            eight,
            "indent_style = space",
            "",
            Language::Rust,
            Level::Spaces(8),
            8,
        ),
        (
            three,
            "indent_style = tab",
            "",
            Language::Rust,
            Level::Tab(3),
            3,
        ),
        (eight, "tab_width = 5", "", Language::Rust, Level::Tab(5), 5),
        (
            three,
            "indent_size = 5",
            "",
            Language::Rust,
            Level::Spaces(5),
            5,
        ),
    ] {
        let found = of(settings, pairs, text, language);
        assert_eq!(
            found,
            (level, width),
            "{settings:?} {pairs:?} {text:?} {language:?}"
        );
    }
}

#[test]
fn blanks_are_counted_in_cells_and_written_as_the_text_is_indented() {
    let spaces = Indentation::new(Level::Spaces(2), 4);
    let tabs = Indentation::new(Level::Tab(4), 8);
    assert_eq!(tabs.tab_width(), 4, "the width of the level");
    for (blanks, cell) in [
        ("", 0),
        (" ", 1),
        ("\t", 4),
        ("  \t", 4),
        ("\t ", 5),
        ("    \t", 8),
    ] {
        assert_eq!(spaces.cell_after(blanks), cell, "{blanks:?}");
        assert_eq!(tabs.cell_after(blanks), cell, "{blanks:?}");
    }
    for (blanks, deeper, less) in [
        ("", "  ", ""),
        (" ", "   ", ""),
        ("   ", "     ", " "),
        ("\t", "      ", "  "),
        ("\t\t", "          ", "      "),
        (" \t ", "       ", "   "),
    ] {
        assert_eq!(spaces.deeper(blanks), deeper, "{blanks:?}");
        assert_eq!(spaces.less_deep(blanks), less, "{blanks:?}");
    }
    for (blanks, deeper, less) in [
        ("", "\t", ""),
        ("  ", "\t  ", ""),
        ("      ", "\t\t  ", "  "),
        ("\t", "\t\t", ""),
        ("\t   ", "\t\t   ", "   "),
        ("  \t", "\t\t", ""),
        ("        ", "\t\t\t", "\t"),
    ] {
        assert_eq!(tabs.deeper(blanks), deeper, "{blanks:?}");
        assert_eq!(tabs.less_deep(blanks), less, "{blanks:?}");
    }
    // The Tab key.
    for (cell, size) in [(0, 2), (1, 1), (2, 2), (5, 1)] {
        assert_eq!(spaces.step(cell).len(), size);
        assert_eq!(tabs.step(cell), "\t");
    }
    for (blanks, cell, place) in [
        ("\t\t  ", 0, 0),
        ("\t\t  ", 3, 0),
        ("\t\t  ", 4, 1),
        ("\t\t  ", 9, 3),
        ("\t\t  ", 99, 4),
        ("  \t", 3, 2),
        ("  \t", 4, 3),
        ("", 4, 0),
    ] {
        assert_eq!(tabs.place_at(blanks, cell), place, "{blanks:?} at {cell}");
    }
}

#[test]
fn a_level_has_a_name_in_every_language() {
    let names = |language| {
        [Level::Spaces(1), Level::Spaces(4), Level::Tab(8)].map(|level| level.name(language))
    };
    assert_eq!(
        names(ui::Language::English),
        ["1 space", "4 spaces", "Tabs, width 8"]
    );
    assert_eq!(
        names(ui::Language::SwissGerman),
        ["1 Leerzeichen", "4 Leerzeichen", "Tabulatoren, Breite 8"]
    );
}
