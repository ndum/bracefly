//! Tests of the status bar: what it says, how it fits into the window, and what
//! the mouse does on it.

use std::rc::Rc;

use crate::encoding::Encoding;
use crate::file::{LineEnding, Lock};
use crate::frame::{Quad, Viewport};
use crate::indentation::Level;
use crate::lang;
use crate::testing::{Place, glyphs_of, quads_of, turn};
use crate::ui::{App, Command, Event, Key, Language, Modifiers, MouseAction, PointerShape};
use crate::view::TextView;
use crate::workspace::chooser::Kind;
use crate::workspace::document::Document;
use crate::workspace::driven::{Driven, PRESS, folder, three_files, whole_window, window};
use crate::workspace::{Keys, Workspace, label};

const TWICE: MouseAction = MouseAction::Press { clicks: 2 };

impl Driven {
    /// What the bar says in `window`, each text with its left and its right
    /// end. Two texts are more than a space apart.
    fn bar_in(&mut self, window: &Viewport) -> Vec<(String, f32, f32)> {
        #[expect(clippy::cast_precision_loss, reason = "the height of a window")]
        let top = self.workspace.islands(window).height as f32;
        let mut glyphs = glyphs_of(&self.workspace.frame(window));
        glyphs.retain(|glyph| glyph.baseline > top);
        glyphs.sort_by(|one, next| one.x.total_cmp(&next.x));
        let mut texts: Vec<(String, f32, f32)> = Vec::new();
        for glyph in glyphs {
            assert_eq!(glyph.baseline, top + 4.0 + 12.0);
            let palette = window.palette();
            assert!([palette.secondary, palette.name].contains(&glyph.color));
            let character = glyph.character.to_string();
            let end = glyph.x + label::width(&window.interface, &character) * 8.0;
            match texts.last_mut() {
                Some((text, _, right)) if glyph.x < *right + 12.0 => {
                    if glyph.x > *right + 4.0 {
                        text.push(' ');
                    }
                    text.push_str(&character);
                    *right = end;
                }
                _ => texts.push((character, glyph.x, end)),
            }
        }
        texts
    }

    /// The texts of the bar in the whole window.
    pub(in crate::workspace) fn bar_says(&mut self) -> Vec<String> {
        let texts = self.bar_in(&whole_window()).into_iter();
        texts.map(|(text, ..)| text).collect()
    }

    /// The texts of the bar in a window as wide as `cells` cells.
    pub(in crate::workspace) fn bar_at(&mut self, cells: u32) -> Vec<String> {
        let texts = self.bar_in(&Viewport {
            width: cells * 8,
            ..whole_window()
        });
        texts.into_iter().map(|(text, ..)| text).collect()
    }

    /// The first text at the right edge, the position.
    fn position(&mut self) -> String {
        let texts = self.bar_says();
        let has_path = self.workspace.active_path().is_some();
        texts[usize::from(has_path)].clone()
    }

    /// Presses the main button in the middle of the bar at the text `text`.
    pub(in crate::workspace) fn press_status(&mut self, text: &str) -> bool {
        let texts = self.bar_in(&whole_window());
        let (_, left, right) = texts
            .iter()
            .find(|(shown, ..)| shown == text)
            .unwrap_or_else(|| panic!("no {text} in {texts:?}"));
        let changed = self.mouse(PRESS, (left + right) / 2.0, 812.0);
        self.mouse(MouseAction::Release, (left + right) / 2.0, 812.0);
        changed
    }

    fn kind(&self) -> Option<&Kind> {
        self.workspace.chooser.as_ref().map(|chooser| &chooser.kind)
    }

    /// Runs `command` as from the keyboard and returns what it opens, which
    /// is closed again.
    fn kind_of(&mut self, command: Command) -> String {
        self.run(command);
        let kind = format!("{:?}", self.kind().expect("a box"));
        self.key(Key::Escape);
        kind
    }
}

/// A window with a protected file of one line.
fn protected(test: &str) -> (Place, Driven) {
    let place = folder(test, &[("a.txt", "one\n")]);
    let path = place.join("a.txt");
    let mut permissions = std::fs::metadata(&path).expect("a file").permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(path, permissions).expect("protected");
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    (place, driven)
}

#[test]
fn the_bar_says_where_the_cursor_is_and_how_the_file_is_written() {
    let place = folder(
        "status",
        &[
            ("src/main.rs", "fn main() {\n    one();\n}\n"),
            ("a.md", "\u{FEFF}a\r\nb\r\n"),
            ("list", "one\n\t\u{6F22}two\r\n"),
        ],
    );
    let mut driven = Driven::new(&place);
    // Without a file the bar stays, empty.
    assert_eq!(driven.bar_says(), [""; 0]);
    driven.open(&place, "src/main.rs");
    let written = ["LF", "UTF-8", "4 spaces", "Rust"];
    assert_eq!(driven.bar_says()[..2], ["src/main.rs", "1:1"]);
    assert_eq!(driven.bar_says()[2..], written);
    for key in [Key::Down, Key::End] {
        driven.key(key);
    }
    assert_eq!(driven.position(), "2:11");
    // In the language of the interface.
    driven.workspace.language = Language::SwissGerman;
    assert_eq!(driven.bar_says()[4..], ["4 Leerzeichen", "Rust"]);
    driven.open(&place, "a.md");
    assert_eq!(
        driven.bar_says()[..4],
        ["a.md", "1:1", "CRLF", "UTF-8 mit BOM"]
    );
    // Lines of both kinds, and a wide character after a tab.
    driven.open(&place, "list");
    for key in [Key::Down, Key::Right, Key::Right] {
        driven.key(key);
    }
    assert_eq!(
        driven.bar_says(),
        [
            "list",
            "2:6",
            "LF, gemischt",
            "UTF-8",
            "Tabulatoren, Breite 4",
            "Reiner Text"
        ]
    );
    driven.workspace.language = Language::English;
    assert_eq!(
        driven.bar_says()[2..],
        ["LF, mixed", "UTF-8", "Tabs, width 4", "Plain Text"]
    );
    // What is typed and chosen counts at once.
    driven.typed("x");
    assert_eq!(driven.position(), "2:7");
    driven.run(Command::ChangeLineEnding);
    driven.search("CRLF");
    assert_eq!(driven.bar_says()[2], "CRLF");
    driven.run(Command::Undo);
    assert_eq!(driven.bar_says()[2], "LF, mixed");
}

#[test]
fn a_file_elsewhere_has_its_whole_path_and_a_new_text_none() {
    let place = folder("status-inside", &[("a.txt", "one")]);
    let other = folder("status-elsewhere", &[("sub/b.txt", "two")]);
    let whole = |path: std::path::PathBuf| {
        let shown = path.to_string_lossy();
        shown.replace(std::path::MAIN_SEPARATOR, "/")
    };
    let wide = Viewport {
        width: 4000,
        ..whole_window()
    };
    let mut driven = Driven::new(&place);
    driven.open(&other, "sub/b.txt");
    assert_eq!(driven.bar_in(&wide)[0].0, whole(other.join("sub/b.txt")));
    driven.workspace.add_new(Document::default());
    assert_eq!(driven.bar_says()[..2], ["1:1", "LF"]);
    // So does every file in a window without a folder.
    let mut driven = Driven::of(Workspace::new());
    driven.open(&place, "a.txt");
    assert_eq!(driven.bar_in(&wide)[0].0, whole(place.join("a.txt")));
}

#[test]
fn a_file_that_is_not_text_has_nothing_but_its_path() {
    let place = folder("status-image", &[]);
    place.write("img/a.png", b"\x89PNG\r\n\x1A\n\x00\x00\xFF");
    let mut driven = Driven::new(&place);
    driven.open(&place, "img/a.png");
    assert_eq!(driven.bar_says(), ["img/a.png"]);
    // A press there does nothing, whether the bar says something or not.
    for x in [20.0, 500.0, 990.0] {
        assert!(!driven.mouse(PRESS, x, 812.0));
        assert_eq!(driven.kind(), None);
    }
    // The path has the whole bar.
    for (cells, shown) in [
        (11, &["img/a.png"][..]),
        (10, &["\u{2026}/a.png"]),
        (9, &["\u{2026}/a.png"]),
        (8, &[]),
    ] {
        assert_eq!(driven.bar_at(cells), shown);
    }
}

#[test]
fn the_position_counts_what_is_selected_and_the_cursors() {
    let text = "one two\r\n\u{FC}b\r\nc\r\none\r\none\r\n";
    let place = folder("status-selected", &[("a.txt", text)]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    for (selected, english, german) in [
        ("one", "1:4 (3 characters)", "1:4 (3 Zeichen)"),
        ("o", "1:2 (1 character)", "1:2 (1 Zeichen)"),
        (
            "two\r\n\u{FC}b",
            "2:3 (6 characters, 1 line break)",
            "2:3 (6 Zeichen, 1 Zeilenumbruch)",
        ),
        (
            "o\r\n\u{FC}b\r\n",
            "3:1 (5 characters, 2 line breaks)",
            "3:1 (5 Zeichen, 2 Zeilenumbr\u{FC}che)",
        ),
    ] {
        driven.select(selected);
        for (language, expected) in [
            (Language::English, english),
            (Language::German, german),
            (Language::SwissGerman, german),
        ] {
            driven.workspace.language = language;
            assert_eq!(driven.position(), expected);
        }
    }
    driven.workspace.language = Language::English;
    // The position is that of the cursor, at whichever end it is.
    driven.to_start();
    let selecting = |key| Event::Key {
        key,
        modifiers: Modifiers {
            shift: true,
            ..Modifiers::default()
        },
    };
    driven.key(Key::End);
    driven.send(&selecting(Key::Left));
    driven.send(&selecting(Key::Left));
    assert_eq!(driven.position(), "1:6 (2 characters)");
    // Several cursors have nothing but their number.
    driven.select("one");
    for expected in ["2 cursors", "3 cursors"] {
        driven.run(Command::AddNextOccurrence);
        assert_eq!(driven.position(), expected);
    }
    driven.workspace.language = Language::German;
    assert_eq!(driven.position(), "3 Cursor");
    driven.key(Key::Escape);
    assert_eq!(driven.position(), "1:4");
}

#[test]
fn a_narrow_window_leaves_out_one_after_the_other() {
    let path = "crates/core/src/view/mod.rs";
    let place = folder("status-narrow", &[(path, "one two\n    three\n")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, path);
    driven.select("one");
    // The number of cells from which on the bar says so.
    let parts = ["LF", "UTF-8", "4 spaces", "Rust"];
    let selection = "1:4 (3 characters)";
    let expected: &[(u32, &[&str])] = &[
        (81, &[path, selection]),
        (76, &["\u{2026}/core/src/view/mod.rs", selection]),
        (71, &["\u{2026}/src/view/mod.rs", selection]),
        (67, &["\u{2026}/view/mod.rs", selection]),
        (62, &["\u{2026}/mod.rs", selection]),
        (51, &[selection]),
        // Without the numbers there is room for the name again.
        (47, &["\u{2026}/mod.rs", "1:4"]),
        (36, &["1:4"]),
    ];
    let mut expected: Vec<(u32, Vec<&str>)> = expected
        .iter()
        .map(|(cells, texts)| (*cells, [*texts, &parts[..]].concat()))
        .collect();
    expected.extend([
        (25, vec!["1:4", "LF", "UTF-8", "Rust"]),
        (20, vec!["1:4", "UTF-8", "Rust"]),
        (12, vec!["1:4", "Rust"]),
        (5, vec!["1:4"]),
        (0, vec![]),
    ]);
    let mut expected = expected.into_iter().peekable();
    for width in (0..=700).rev() {
        let texts = driven.bar_in(&Viewport {
            width,
            ..whole_window()
        });
        // At its own width in cells each state is still there, and a pixel
        // less has the next one.
        expected.next_if(|(cells, _)| width < cells * 8);
        let (cells, shown) = expected.peek().expect("a state");
        let names: Vec<&str> = texts.iter().map(|(text, ..)| text.as_str()).collect();
        assert_eq!(names, *shown, "{width}, from {cells} cells on");
        // A cell is free at both ends, and at least three between two.
        #[expect(clippy::cast_precision_loss, reason = "the width of a window")]
        let end = width as f32 - 8.0;
        if let [(_, first, _), .., (_, _, last)] = &texts[..] {
            assert!(*first >= 8.0 && (*last - end).abs() < 0.1, "{width}");
        }
        for pair in texts.windows(2) {
            assert!(pair[1].1 - pair[0].2 >= 23.9, "{width}: {texts:?}");
        }
    }
    assert_eq!(expected.count(), 1);
}

#[test]
fn a_file_that_is_read_only_says_so_to_the_last() {
    let (place, mut driven) = protected("status-locked");
    let whole = ["a.txt", "1:1", "LF", "UTF-8", "4 spaces", "Plain Text"];
    assert_eq!(driven.bar_says()[..6], whole);
    assert_eq!(driven.bar_says()[6..], ["read-only"]);
    driven.workspace.language = Language::German;
    assert_eq!(driven.bar_says()[6..], ["schreibgeschützt"]);
    // Only the position stays longer.
    driven.workspace.language = Language::English;
    for (cells, shown) in [
        (30, &["1:1", "Plain Text", "read-only"][..]),
        (17, &["1:1", "read-only"]),
        // Then there is room for the path again.
        (16, &["a.txt", "1:1"]),
        (12, &["1:1"]),
    ] {
        assert_eq!(driven.bar_at(cells), shown);
    }
    // Without its protection it is a file like the others.
    Lock::remove(&place.join("a.txt")).expect("no longer protected");
    driven.send(&Event::FilesChanged);
    assert_eq!(driven.bar_says(), whole);
}

#[test]
fn everything_else_ends_above_the_bar() {
    let names: Vec<String> = (0..80).map(|index| format!("{index:02}.txt")).collect();
    let text = format!("{}\n", "a word ".repeat(400)).repeat(200);
    let files: Vec<(&str, &str)> = names
        .iter()
        .map(|name| (name.as_str(), text.as_str()))
        .collect();
    let place = folder("status-below", &files);
    let mut driven = Driven::new(&place);
    let check = |driven: &mut Driven, shows: &str| {
        let frame = driven.workspace.frame(&whole_window());
        let below = |quads: &[Quad]| -> Vec<Quad> {
            let quads = quads.iter().copied();
            quads
                .filter(|quad| quad.rect.y + quad.rect.height > 800.0)
                .collect()
        };
        assert_eq!(below(&quads_of(&frame)), [], "{shows}");
        assert_eq!(below(&frame.overlay.quads), [], "{shows}");
        // The glyphs of the bar stand on one line; no other goes below 800.
        let glyphs = frame.glyphs.iter().chain(&frame.overlay.glyphs);
        let mut lowest: Vec<f32> = glyphs
            .map(|glyph| glyph.baseline)
            .filter(|baseline| baseline + 4.0 > 800.0)
            .collect();
        lowest.dedup();
        assert!(matches!(lowest[..], [] | [816.0]), "{shows}: {lowest:?}");
    };
    check(&mut driven, "no file");
    driven.open(&place, "00.txt");
    check(&mut driven, "a file");
    for (x, y) in [(100.0, 700.0), (600.0, 500.0)] {
        driven.send(&turn(5.0, x, y));
        check(&mut driven, "bars");
    }
    for command in [
        Command::FindInFolder,
        Command::ReplaceInFolder,
        Command::Replace,
        Command::CommandPalette,
    ] {
        driven.run(command);
        driven.typed("a");
        check(&mut driven, "a box or a panel");
    }
    driven.key(Key::Escape);
    driven.run(Command::ToggleFileTree);
    check(&mut driven, "no tree");
}

#[test]
fn the_bar_stands_on_whole_pixels() {
    let place = three_files("status-pixels");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    for (scale, line_height, bar, middle) in [
        (1.0, 16.0, 24.0, 4.0),
        (1.25, 20.0, 30.0, 5.0),
        (1.5, 23.0, 35.0, 6.0),
        (2.0, 31.0, 47.0, 8.0),
        (3.0, 17.0, 26.0, 5.0),
    ] {
        let mut window = Viewport {
            scale,
            ..whole_window()
        };
        window.interface.line_height = line_height;
        let frame = driven.workspace.frame(&window);
        let top = 824.0 - bar;
        let last = frame.glyphs.last().expect("a glyph");
        assert_eq!(
            last.baseline,
            top + middle + window.interface.ascent,
            "{scale}"
        );
    }
}

#[test]
fn the_text_and_the_panel_go_before_the_bar() {
    let place = three_files("status-low");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    // The heights from which on the bar is there, or is not: 28 pixels of
    // tabs, three rows of text and the bar, and with the panel its fields
    // with a row at least. Where only the bar would push the panel out, the
    // panel stays.
    for (command, chosen, expected) in [
        (None, None, &[(100, true)][..]),
        (Some(Command::FindInFolder), None, &[(163, true)]),
        (None, Some(9999), &[(163, true)]),
        (
            Some(Command::ReplaceInFolder),
            None,
            &[(100, true), (116, false), (188, true)],
        ),
        (None, Some(9999), &[(100, true), (116, false), (188, true)]),
    ] {
        if let Some(command) = command {
            driven.run(command);
        }
        driven.workspace.sizes.lower = chosen;
        let mut changes = Vec::new();
        let mut before = false;
        for height in 0..900 {
            let window = Viewport { height, ..window() };
            let above = driven.workspace.islands(&window);
            let shows = above.height < height;
            if std::mem::replace(&mut before, shows) != shows {
                changes.push((height, shows));
            }
            // What it says of the text stands at its place, or nowhere.
            #[expect(clippy::cast_precision_loss, reason = "the height of a window")]
            let baseline = height as f32 - 24.0 + 4.0 + 12.0;
            let glyphs = driven.workspace.frame(&window).glyphs;
            let color = window.palette().secondary;
            let mut said = glyphs.iter().filter(|glyph| glyph.color == color);
            let is_drawn = said.any(|glyph| glyph.baseline == baseline && glyph.x > 900.0);
            assert_eq!(is_drawn, shows, "{height}");
            if shows {
                assert_eq!(above.height + 24, height);
                let text = driven.workspace.text_viewport_in(&above);
                assert!(text.height >= 48, "{height}");
                let has_panel = |view| driven.workspace.panel_area(view).is_some();
                assert_eq!(has_panel(&above), has_panel(&window), "{height}");
            }
        }
        assert_eq!(changes, expected, "{command:?}, {chosen:?}");
    }
}

#[test]
fn a_press_on_a_part_does_what_its_command_does() {
    let place = three_files("status-parts");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    let texts = driven.bar_in(&whole_window());
    let commands = [
        Command::GoToLine,
        Command::ChangeLineEnding,
        Command::ChangeEncoding,
        Command::ChangeIndentation,
        Command::ChangeLanguage,
    ];
    assert_eq!(texts.len(), commands.len() + 1);
    let kinds = commands.map(|command| driven.kind_of(command));
    let places = texts[1..].iter().zip(&kinds);
    for ((text, left, right), kind) in places {
        // Each reaches to the middle of the gap on both sides and over the
        // whole height of the bar.
        for (x, y) in [(left - 12.0, 800.0), (*left, 823.0), (right + 11.0, 812.0)] {
            assert!(driven.mouse(PRESS, x, y), "{text} at {x}");
            let opened = format!("{:?}", driven.kind().expect("a box"));
            assert_eq!(opened, *kind, "{text} at {x}");
            driven.mouse(MouseAction::Release, x, y);
            driven.key(Key::Escape);
        }
        // Above the bar the press is the text's.
        driven.mouse(PRESS, *left, 799.0);
        assert_eq!(driven.kind(), None);
        driven.mouse(MouseAction::Release, *left, 799.0);
    }
    // What is chosen there goes for the file.
    driven.press_status("Rust");
    driven.search("toml");
    driven.press_status("4 spaces");
    driven.search("Tabs, width 8");
    driven.press_status("UTF-8");
    driven.search("UTF-16 LE");
    driven.press_status("LF");
    driven.search("CRLF");
    assert_eq!(
        driven.bar_says()[2..],
        ["CRLF", "UTF-16 LE", "Tabs, width 8", "TOML"]
    );
    let position = driven.position();
    driven.press_status(&position);
    driven.search("3:2");
    assert_eq!(driven.position(), "3:2");
    // The path is there to be read, and nothing lies between it and the
    // position.
    let texts = driven.bar_in(&whole_window());
    let (_, left, right) = texts[0];
    let before = driven.selected();
    for x in [0.0, left, right, right + 40.0, texts[1].1 - 13.0] {
        assert!(!driven.mouse(PRESS, x, 812.0), "{x}");
        assert_eq!(driven.kind(), None, "{x}");
    }
    assert_eq!(driven.selected(), before);
}

#[test]
fn a_press_on_read_only_tells_why() {
    let (place, mut driven) = protected("status-why");
    let bar = "The file is write-protected. Make Writable Save As\u{2026} ×";
    // The lists that change the file tell it, too.
    for part in ["read-only", "LF", "UTF-8"] {
        assert_eq!(driven.notice(), "", "{part}");
        assert!(driven.press_status(part), "{part}");
        assert_eq!(driven.notice(), bar, "{part}");
        assert_eq!(driven.kind(), None, "{part}");
        driven.press_notice("\u{D7}");
    }
    // Its path is there to be read, here too.
    driven.press_status("a.txt");
    assert_eq!((driven.notice().as_str(), driven.kind()), ("", None));
    // How it shows can be chosen all the same.
    assert!(driven.press_status("Plain Text"));
    assert_eq!(
        driven.kind(),
        Some(&Kind::Languages(lang::Language::PlainText))
    );
    Lock::remove(&place.join("a.txt")).expect("no longer protected");
}

#[test]
fn the_second_press_of_a_double_click_leaves_the_list_open() {
    let place = three_files("status-twice");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    let texts = driven.bar_in(&whole_window());
    let at = |index: usize| (texts[index].1, 812.0);
    let twice = |driven: &mut Driven, (x, y): (f32, f32)| {
        for action in [PRESS, MouseAction::Release, TWICE, MouseAction::Release] {
            driven.mouse(action, x, y);
        }
    };
    twice(&mut driven, at(5));
    let rust = Kind::Languages(lang::Language::Rust);
    assert_eq!(driven.kind(), Some(&rust));
    // The next press beside the box closes it, on whatever part it is, and
    // does nothing else.
    driven.mouse(PRESS, at(3).0, at(3).1);
    assert_eq!(driven.kind(), None);
    driven.mouse(TWICE, at(3).0, at(3).1);
    let utf_8 = Kind::Encodings(Encoding::Utf8);
    assert_eq!(driven.kind(), Some(&utf_8));
    driven.key(Key::Escape);
    // The list of a search field opens alike with its button.
    driven.run(Command::Find);
    driven.search("one");
    let field = driven.workspace.tree_width(&window()) + 12.0;
    driven.click(field, 44.0);
    assert!(driven.workspace.recall.is_some());
    driven.click(field, 44.0);
    assert!(driven.workspace.recall.is_none());
    twice(&mut driven, (field, 44.0));
    assert!(driven.workspace.recall.is_some());
}

#[test]
fn the_mouse_over_the_bar_reaches_nothing_else() {
    let mut files: Vec<(String, String)> = (0..80)
        .map(|index| (format!("{index:02}.txt"), "one\n".repeat(200)))
        .collect();
    files.push(("main.rs".to_owned(), "one\n".repeat(200)));
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_str()))
        .collect();
    let place = folder("status-mouse", &files);
    let mut driven = Driven::new(&place);
    driven.open(&place, "main.rs");
    driven.run(Command::FindInFolder);
    driven.search("one");
    let state = |driven: &Driven| {
        (
            driven.workspace.scrolled(),
            driven.workspace.tree.as_ref().map(|tree| tree.chosen),
            driven.workspace.active_view().map(|view| view.cursor),
            driven.workspace.tree_width(&window()),
            driven.workspace.keys,
        )
    };
    let before = state(&driven);
    // The last one is on the language.
    for x in [2.0, 100.0, 256.0, 300.0, 980.0] {
        for rows in [3.0, -3.0] {
            assert!(!driven.send(&turn(rows, x, 812.0)), "{x}");
        }
        assert!(!driven.send(&Event::MiddlePress { x, y: 812.0 }));
        // The menu of the window opens and changes nothing below it.
        driven.send(&Event::ContextMenu(Some((x, 812.0))));
        assert!(driven.platform.menus.pop().is_some(), "{x}");
        let shape = driven.workspace.pointer_shape(x, 812.0, &whole_window());
        assert_eq!(shape, PointerShape::Arrow, "{x}");
        assert_eq!((state(&driven), driven.kind()), (before, None), "{x}");
    }
    // The edge of the tree ends with the tree.
    let shape = |y| {
        let window = whole_window();
        driven.workspace.pointer_shape(256.0, y, &window)
    };
    assert_eq!(shape(799.0), PointerShape::Columns);
    assert_eq!(shape(800.0), PointerShape::Arrow);
    driven.drag((256.0, 812.0), (300.0, 812.0));
    assert_eq!(state(&driven), before);
    // A press on a part leaves the keys where they are, for when its box
    // closes.
    driven.workspace.keys = Keys::Tree;
    driven.press_status("Rust");
    driven.key(Key::Escape);
    assert_eq!(driven.workspace.keys, Keys::Tree);
}

#[test]
fn a_press_on_the_bar_ends_the_name_and_closes_the_list() {
    let place = three_files("status-elsewhere-open");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    // The part is the one that was pressed, although the longer name of the
    // new language puts another one there.
    driven.run(Command::NewFile);
    driven.typed("a.md");
    let before = driven.bar_in(&whole_window());
    assert!(driven.press_status("LF"));
    assert!(place.join("src/a.md").is_file());
    let after = driven.bar_in(&whole_window());
    assert_eq!(
        (after[0].0.as_str(), after[5].0.as_str()),
        ("src/a.md", "Markdown")
    );
    let middle = f32::midpoint(before[2].1, before[2].2);
    assert_eq!((before[2].0.as_str(), after[3].0.as_str()), ("LF", "UTF-8"));
    assert!((after[3].1 - 12.0..after[3].2).contains(&middle));
    assert!(matches!(driven.kind(), Some(Kind::LineEndings { .. })));
    driven.key(Key::Escape);
    // Beside the parts, too.
    driven.run(Command::NewFile);
    driven.typed("b.md");
    driven.mouse(PRESS, 400.0, 812.0);
    assert!(place.join("src/b.md").is_file() && driven.workspace.field.is_none());
    driven.run(Command::Find);
    driven.search("one");
    driven.alt_down();
    assert!(driven.workspace.recall.is_some());
    assert!(driven.mouse(PRESS, 400.0, 812.0));
    assert!(driven.workspace.recall.is_none());
}

#[test]
fn a_command_by_its_name_has_the_same_room_as_by_its_key() {
    let place = folder("status-by-name", &[("a.txt", &"one\n".repeat(400))]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    let mut lines = Vec::new();
    for by_name in [false, true] {
        driven.to_start();
        if by_name {
            let above = window();
            let Driven {
                workspace,
                platform,
                ..
            } = &mut driven;
            workspace.run_by_name(Command::ScrollPageDown, &above, platform);
        } else {
            driven.run(Command::ScrollPageDown);
        }
        let view = driven.workspace.active_view().expect("a text");
        lines.push(view.first_line());
        drop(view);
    }
    assert!(lines[0] > 40);
    assert_eq!(lines[0], lines[1]);
}

#[test]
fn another_window_shows_a_changed_ending_encoding_and_lock_at_once() {
    let place = folder("status-windows", &[("a.txt", "one\r\n")]);
    let mut first = Driven::new(&place);
    first.open(&place, "a.txt");
    let editor = Rc::clone(&first.workspace.editor);
    let mut second = Driven::of(Workspace::with_editor(editor));
    second.open(&place, "a.txt");
    second.send(&Event::Tick);
    first.send(&Event::Tick);
    let told = [(second.workspace.id, Event::TextsChanged)];
    let expect = |first: &mut Driven, second: &mut Driven, shown: [&str; 2]| {
        assert_eq!(first.platform.posted, told, "{shown:?}");
        first.platform.posted.clear();
        assert_eq!(second.bar_says()[2..4], shown);
    };
    first.platform.posted.clear();
    let change = |first: &mut Driven, change: fn(&mut TextView)| {
        change(&mut first.workspace.tabs[0].doc_mut().view);
        first.send(&Event::Tick);
    };
    change(&mut first, |view| view.line_ending = LineEnding::Lf);
    expect(&mut first, &mut second, ["LF", "UTF-8"]);
    change(&mut first, |view| view.encoding = Encoding::Utf16Be);
    expect(&mut first, &mut second, ["LF", "UTF-16 BE"]);
    change(&mut first, |view| view.choose_level(Level::Tab(3)));
    expect(&mut first, &mut second, ["LF", "UTF-16 BE"]);
    first.workspace.tabs[0].doc_mut().lock = Some(Lock::Protected);
    first.send(&Event::Tick);
    expect(&mut first, &mut second, ["LF", "UTF-16 BE"]);
    assert_eq!(second.bar_says()[6], "read-only");
    // Nothing changed since, so nothing is told.
    first.send(&Event::Tick);
    assert!(first.platform.posted.is_empty());
}
