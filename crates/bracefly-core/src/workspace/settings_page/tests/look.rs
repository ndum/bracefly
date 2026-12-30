//! What the page looks like: every setting in its section, what a control shows,
//! and that everything has a place of its own in every window.

use super::*;
use crate::frame::{Glyph, Layer};
use crate::testing::glyphs_of;
use crate::theme::{TokenKind, readable, schemes};
use crate::ui::Platform as _;
use crate::workspace::describing_tests::described;
use crate::workspace::driven::FILE;
use crate::workspace::settings_page::Around;
use crate::workspace::updating::tests::for_a_release;

#[test]
fn every_section_shows_its_settings() {
    let place = folder("page-look", &[]);
    let mut driven = page(&place, Language::English);
    let shown = |driven: &mut Driven, section: Section| {
        driven.press_target(Target::Section(section));
        driven.rows_of_page()
    };
    assert_eq!(
        shown(&mut driven, Section::Look),
        [
            "Appearance",
            "Color scheme, language and font size of the interface",
            "Color scheme",
            "System Light Dark",
            "Light, dark, or the system setting",
            "Language",
            "System English Deutsch",
            "Language of the user interface",
            "Interface font size",
            "\u{2212} 13 +",
            "File tree, tabs, menus and dialogs",
            "File tree",
            "Show ignored files",
            "Shows files excluded by .gitignore, dimmed",
        ]
    );
    // The platform of the tests knows no shortcut for the size of the text and none
    // for the words, so their sentences are missing.
    assert_eq!(
        shown(&mut driven, Section::Text),
        [
            "Editor",
            "Font, line height, line numbers and word wrap",
            "Font",
            "Font",
            "Cascadia Code",
            "Any installed monospaced font",
            "Font size \u{2212} 14 +",
            "Line height",
            "\u{2212} 1.5 +",
            "Multiple of the font size",
            "Ligatures",
            "Draws character combinations such as -> and != as one symbol",
            "// 0O 1lI| 5S 8B {} [] () äöü ÄÖÜ éèà ß €",
            "fn fits(width: u32, name: &str) -> bool {",
            "width >= 10 && name != \"Zürich\" // => true",
            "}",
            "Display",
            "Line numbers",
            "Click a line number to set a breakpoint",
            "Highlight the current line",
            "Gives the line with the cursor a different background",
            "Show whitespace",
            "Never In the selection Always",
            "Spaces as dots, tabs as arrows",
            "Word wrap",
            "Never Text and Markdown Always",
            "Also per file in the View menu",
            "Ruler at column",
            "\u{2212} 0 +",
            "Vertical line, for example at column 80. Hidden at 0",
        ]
    );
    assert_eq!(
        shown(&mut driven, Section::Typing),
        [
            "Typing",
            "Suggestions, brackets and indentation",
            "Suggestions while typing",
            "Auto-close brackets and quotation marks",
            "Inserts the closing character with the opening one",
            "Indentation",
            "Tab size",
            "\u{2212} 4 +",
            "Applies unless .editorconfig or the file specifies otherwise",
            "Indent with Spaces Tabs",
        ]
    );
    assert_eq!(
        shown(&mut driven, Section::Saving),
        [
            "Files",
            "Saving, local history, startup and large files",
            "Save automatically",
            "After a delay, and when the window loses focus",
            "Auto-save delay − 1 s +",
            "Format on manual save",
            "Trim trailing whitespace",
            "In changed lines only. .editorconfig takes precedence",
            "Newline at end of file",
            "Adds a missing one on save",
            "Local history",
            "Keep earlier versions",
            "30 days, up to 200 MB",
            "Stored versions",
            "Delete History\u{2026}",
            "Deletes the local history of all files",
            "Startup and new files",
            "Restore last session",
            "Windows with their tabs, cursors and unsaved changes",
            "Line ending of new files",
            "LF CRLF System",
            ".editorconfig takes precedence",
            "Large files",
            "Syntax highlighting for files up to − 20 MB +",
            "Syntax highlighting for lines up to − 20 000 characters +",
        ]
    );
    assert_eq!(
        shown(&mut driven, Section::Terminal),
        [
            "Terminal",
            "Shell, behavior, colors and font",
            "Shell",
            "One",
            "For new terminals",
            "Scrollback",
            "\u{2212} 10 000 +",
            "Number of lines kept for scrolling back",
            "Copy on select",
            "Copies text selected with the mouse to the clipboard",
            "Appearance",
            // What the settings below do.
            "~/bracefly main git status --short",
            "A src/look.rs",
            "M src/main.rs",
            "Color scheme",
            "Same as the editor",
            "Text that would be hard to read gets more contrast",
            "Font",
            "Same as the editor",
            "Symbols in the prompt are taken from an installed Nerd Font",
            "Font size",
            "\u{2212} 14 +",
            "Same as the editor unless changed here",
        ]
    );
    let git = shown(&mut driven, Section::Git);
    assert_eq!(git[0], "Git");
    assert!(git.contains(&"Git integration".to_owned()), "{git:?}");
    assert_eq!(driven.workspace.title(), "Settings - Bracefly");
    // Showing the settings writes none.
    assert!(!place.join(FILE).exists());
}

#[test]
fn the_page_speaks_german_as_the_reader_writes_it() {
    let place = folder("page-look-german", &[]);
    for (language, sharp) in [(Language::German, "ß"), (Language::SwissGerman, "ss")] {
        let mut driven = page(&place, language);
        assert_eq!(driven.workspace.title(), "Einstellungen - Bracefly");
        let rows = driven.rows_of_page();
        assert_eq!(rows[0], "Darstellung");
        assert_eq!(
            rows[1],
            format!("Farbschema, Sprache und Schriftgrö{sharp}e der Oberfläche")
        );
        assert_eq!(
            rows[2..5],
            [
                "Farbschema",
                "System Hell Dunkel",
                &*format!("Hell, dunkel oder gemä{sharp} Systemeinstellung")
            ]
        );
        driven.press_target(Target::Section(Section::Text));
        let rows = driven.rows_of_page();
        assert!(rows.contains(&"\u{2212} 1,5 +".to_owned()));
        assert!(rows.contains(&format!("Vielfaches der Schriftgrö{sharp}e")));
    }
}

#[test]
fn the_controls_show_what_counts() {
    let place = folder("page-look-values", &[]);
    let mut driven = page(&place, Language::English);
    for (name, is_on) in [
        ("show_ignored_files", true),
        ("ligatures", false),
        ("show_line_numbers", true),
        ("highlight_current_line", true),
        ("complete_words", true),
        ("close_brackets", true),
        ("auto_save", true),
        ("format_on_save", false),
        ("trim_trailing_whitespace", false),
        ("insert_final_newline", false),
        ("local_history", true),
        ("restore_windows", true),
        ("copy_on_select", false),
    ] {
        assert_eq!(driven.is_on(name), is_on, "{name}");
    }
    for (name, word) in [
        ("color_scheme", "System"),
        ("language", "System"),
        ("show_whitespace", "In the selection"),
        ("wrap_lines", "Text and Markdown"),
        ("use_tabs", "Spaces"),
        ("end_of_line", "LF"),
    ] {
        assert_eq!(driven.marked(name), word, "{name}");
    }
}

/// The section of the keys has every command of the menus once, with its keys.
#[test]
fn the_keys_stand_beside_their_commands() {
    let place = folder("page-look-keys", &[]);
    let mut driven = page(&place, Language::English);
    driven.window = Some(Viewport {
        height: 6000,
        ..whole_window()
    });
    driven.press_target(Target::Section(Section::Keys));
    let rows = driven.rows_of_page();
    assert_eq!(
        rows[..3],
        [
            "Keyboard Shortcuts",
            "Based on the JetBrains keymap",
            "Search by command or shortcut Press Shortcut",
        ]
    );
    for heading in [
        "File", "Edit", "Find", "View", "Go", "Run", "Terminal", "Help",
    ] {
        assert!(rows.contains(&heading.to_owned()), "{heading}");
    }
    let has = |text: &str| rows.iter().filter(|row| *row == text).count();
    assert_eq!((has("Save Ctrl S"), has("New Folder none")), (1, 1));
    for (_, commands) in crate::workspace::title::menus(Language::English) {
        for command in commands {
            let name = crate::commands::name(command, Language::English).expect("a name");
            let shortcut = driven.platform.shortcut_label(command, Language::English);
            let keys = shortcut.unwrap_or("none".to_owned()).replace('+', " ");
            assert_eq!(has(&format!("{name} {keys}")), 1, "{name}");
        }
    }
}

/// The page on one side looks as if it had no keys while the text on the other one
/// has them.
#[test]
fn a_page_beside_the_text_with_the_keys_has_none() {
    let place = folder("page-beside", &[("a.txt", "one\n")]);
    let mut driven = page(&place, Language::English);
    driven.open(&place, "a.txt");
    driven.run(Command::MoveTab);
    let palette = window().palette();
    let marks = |driven: &mut Driven| {
        let quads = quads_of(&driven.drawn());
        let edges = quads.iter().filter(|quad| {
            let is_mark = [palette.accent, palette.rail_mark].contains(&quad.color);
            is_mark && matches!(quad.fill, Fill::Edge(_))
        });
        edges.count()
    };
    assert_eq!(marks(&mut driven), 0);
    driven.run(Command::OtherSide);
    // The search has them.
    assert_eq!(marks(&mut driven), 1);
}

#[test]
fn a_ring_shows_where_the_keys_are_and_the_mouse_needs_none() {
    let place = folder("page-ring", &[("app/a.txt", "one\n")]);
    let mut driven = page(&place, Language::English);
    let palette = window().palette();
    let ring = |driven: &mut Driven| {
        let quads = quads_of(&driven.drawn());
        let mut rings = quads
            .iter()
            .filter(|quad| quad.color == palette.rail_mark && matches!(quad.fill, Fill::Edge(_)));
        rings.next().map(|quad| middle(quad.rect))
    };
    let at = |driven: &Driven, target: Target| Some(middle(driven.place_of(target)));
    // The search shows them by its edge.
    assert_eq!(ring(&mut driven), None);
    driven.key(Key::Down);
    let section = Target::Section(Section::Look);
    assert_eq!(ring(&mut driven), at(&driven, section));
    driven.go("ligatures");
    let own = on("ligatures", Part::Main);
    assert_eq!(ring(&mut driven), at(&driven, own));
    driven.key(Key::Up);
    let (less, more) = (
        driven.place_of(on("line_height", Part::Less)),
        driven.place_of(on("line_height", Part::More)),
    );
    let whole = Rect {
        width: more.x + more.width - less.x,
        ..less
    };
    assert_eq!(ring(&mut driven), Some(middle(whole)));
    // With the keys in the tree the setting stays chosen without it.
    driven.workspace.open_folder(&place.join("app"));
    driven.workspace.keys = crate::workspace::Keys::Tree;
    assert_eq!(ring(&mut driven), None);
    assert_eq!(driven.setting(), "line_height");
    // A press gives the page the keys, and shows none.
    driven.press_name("ligatures");
    assert_eq!(driven.workspace.keys, crate::workspace::Keys::Text);
    assert_eq!((driven.setting(), ring(&mut driven)), ("ligatures", None));
    driven.key(Key::Up);
    assert!(ring(&mut driven).is_some());
}

#[test]
fn a_button_that_leads_nowhere_is_pale() {
    let place = folder("page-pale", &[(FILE, "font_size = 72\ntab_width = 1\n")]);
    let mut driven = page(&place, Language::English);
    let palette = window().palette();
    let mut color = |name: &str, part: Part| {
        driven.show(name);
        let area = driven.place_of(on(name, part));
        let frame = driven.drawn();
        let glyphs = glyphs_of(&frame);
        let mut own = glyphs
            .iter()
            .filter(|glyph| contains(&area, glyph.x, glyph.baseline));
        own.next().expect("a sign").color
    };
    assert_eq!(color("font_size", Part::More), palette.field_line);
    assert_eq!(color("font_size", Part::Less), palette.secondary);
    assert_eq!(color("font_size", Part::Back), palette.rail_mark);
    assert_eq!(color("tab_width", Part::Less), palette.field_line);
    assert_eq!(color("tab_width", Part::More), palette.secondary);
    assert_eq!(color("color_scheme", Part::Word(0)), palette.name);
    assert_eq!(color("color_scheme", Part::Word(1)), palette.secondary);
}

/// A changed setting has a bar at its left, and the pointer over its arrow tells
/// what it goes back to.
#[test]
fn a_changed_setting_shows_that_it_is_one() {
    let place = folder("page-changed", &[(FILE, "line_height = 1.6\n")]);
    let mut driven = page(&place, Language::English);
    driven.show("line_height");
    let accent = window().palette().accent;
    let bar = |driven: &mut Driven, name: &str| {
        let area = driven.place_of(on(name, Part::Itself));
        let quads = quads_of(&driven.drawn());
        let is_bar = |quad: &Quad| quad.color == accent && quad.rect.x == area.x;
        quads
            .iter()
            .any(|quad| is_bar(quad) && contains(&area, quad.rect.x, quad.rect.y))
    };
    assert!(bar(&mut driven, "line_height"));
    assert!(!bar(&mut driven, "font_size"));
    // Its arrow says what it does to whoever rests the pointer there.
    let told = described(&mut driven.workspace, &whole_window());
    let mut arrows = told.nodes().iter().filter(|node| node.part.is_unnamed);
    assert!(arrows.any(|node| node.part.name == "Reset to Default"));
    let usual = "Multiple of the font size";
    assert_eq!(driven.about("line_height"), usual);
    let (x, y) = middle(driven.place_of(on("line_height", Part::Back)));
    assert!(driven.send(&Event::Pointer(Some((x, y)))));
    assert_eq!(driven.about("line_height"), "Default: 1.5");
    // The ground under the arrow shows as well.
    let hover = window().palette().hover;
    let shapes = driven.shapes(on("line_height", Part::Back));
    assert_eq!(
        shapes.iter().map(|quad| quad.color).collect::<Vec<_>>(),
        [hover]
    );
    assert!(driven.send(&Event::Pointer(Some((x, y + 80.0)))));
    assert_eq!(driven.about("line_height"), usual);
}

/// The ground of a card lies below everything that stands on it, and its line
/// around all of its rows.
#[test]
fn a_card_lies_below_its_rows() {
    let place = folder("page-card", &[]);
    let mut driven = page(&place, Language::English);
    let palette = window().palette();
    let (first, last) = (
        driven.place_of(on("color_scheme", Part::Itself)),
        driven.place_of(on("interface_font_size", Part::Itself)),
    );
    let quads = quads_of(&driven.drawn());
    let is_around = |quad: &Quad| {
        quad.rect.x == first.x
            && quad.rect.y == first.y - 1.0
            && quad.rect.y + quad.rect.height == last.y + last.height + 1.0
    };
    let grounds: Vec<usize> = (0..quads.len())
        .filter(|at| is_around(&quads[*at]))
        .collect();
    let colors: Vec<Color> = grounds.iter().map(|at| quads[*at].color).collect();
    assert_eq!(colors, [palette.card, palette.card_line]);
    let word = driven.place_of(on("color_scheme", Part::Word(0)));
    let mark = quads.iter().position(|quad| quad.rect == word);
    assert!(mark.expect("the chosen word") > grounds[1]);
}

#[test]
fn the_sample_shows_what_the_settings_of_the_text_do() {
    let place = folder("page-sample", &[]);
    let mut driven = page(&place, Language::English);
    driven.press_target(Target::Section(Section::Text));
    let sample = |driven: &mut Driven, window: &Viewport| {
        let frame = driven.workspace.frame(window);
        let mut layers = frame.layers.into_iter();
        let layer = layers.find(|layer| layer.font == FontUse::TEXT);
        layer.expect("the sample")
    };
    let palette = window().palette();
    let first = sample(&mut driven, &whole_window());
    assert!(!first.has_ligatures);
    let color = |text: &str| {
        let shown: Vec<char> = first.glyphs.iter().map(|glyph| glyph.character).collect();
        let text: Vec<char> = text.chars().collect();
        let place = shown.windows(text.len()).rposition(|part| part == text);
        first.glyphs[place.expect("the text")].color
    };
    // It is coloured as code, and what is plain text is there, too.
    assert_eq!(color("//0O"), palette.token(TokenKind::Comment));
    assert_eq!(color("fn"), palette.token(TokenKind::Keyword));
    assert_eq!(color("10"), palette.token(TokenKind::Number));
    assert_eq!(color("\"Zürich\""), palette.token(TokenKind::String));
    assert_eq!(color("width>="), palette.token(TokenKind::Text));
    assert_eq!(color("}"), palette.token(TokenKind::Text));
    // It stands in the cells of the text, not in those of the page.
    let mut large = whole_window();
    large.has_ligatures = true;
    large.text.cell_width = 12.0;
    large.text.line_height = 24.0;
    let second = sample(&mut driven, &large);
    assert!(second.has_ligatures);
    let step = |glyphs: &[Glyph]| (glyphs[1].x - glyphs[0].x, first.glyphs.len());
    assert_eq!(step(&first.glyphs).0, 8.0);
    assert_eq!(step(&second.glyphs).0, 12.0);
    let rows = |glyphs: &[Glyph]| {
        let mut rows: Vec<f32> = glyphs.iter().map(|glyph| glyph.baseline).collect();
        rows.dedup();
        rows
    };
    let below = |rows: Vec<f32>| -> Vec<f32> { rows.iter().map(|row| row - rows[0]).collect() };
    assert_eq!(below(rows(&first.glyphs)), [0.0, 16.0, 32.0, 48.0]);
    assert_eq!(below(rows(&second.glyphs)), [0.0, 24.0, 48.0, 72.0]);
    // With a very large text fewer lines show, but always one.
    let mut huge = whole_window();
    for (height, lines) in [
        (82.0, 4),
        (83.0, 3),
        (110.0, 3),
        (111.0, 2),
        (165.0, 2),
        (166.0, 1),
        (900.0, 1),
    ] {
        huge.text.line_height = height;
        let glyphs = sample(&mut driven, &huge).glyphs;
        assert_eq!(rows(&glyphs).len(), lines, "{height}");
    }
}

/// The lines of a shell have the font, the size and the colours of the terminals.
#[test]
fn the_sample_of_the_terminal_shows_what_its_settings_do() {
    let place = folder("page-sample-shell", &[]);
    let mut driven = page(&place, Language::English);
    driven.press_target(Target::Section(Section::Terminal));
    let palette = window().palette();
    let nord = &schemes::named("Nord").expect("a scheme").1;
    for scheme in [palette.scheme(), *nord] {
        let frame = driven.drawn();
        let is_shell = |layer: &&Layer| layer.font == FontUse::TERMINAL;
        let lines = frame.layers.iter().find(is_shell).expect("the sample");
        let glyph = |character: char| {
            let found = lines.glyphs.iter().find(|own| own.character == character);
            *found.expect("the sign")
        };
        // What has no colour, and what a program colours by a number.
        assert_eq!(glyph('g').color, readable(scheme.text, scheme.ground));
        let added = glyph('A');
        assert_eq!(added.color, readable(scheme.numbered[2], scheme.ground));
        let mut quads = frame.layers.iter().flat_map(|layer| &layer.quads);
        let at = |quad: &&Quad| contains(&quad.rect, added.x + 100.0, added.baseline);
        let ground = quads.rfind(at).expect("a ground");
        assert_eq!(ground.color, scheme.ground);
        // All sixteen show in its last line, and no cursor does.
        let colors: Vec<Color> = lines.icons.iter().map(|icon| icon.color).collect();
        let blocks = &colors[colors.len() - 32..];
        for (at, color) in scheme.numbered.iter().enumerate() {
            assert_eq!(blocks[2 * at..2 * at + 2], [*color; 2], "{at}");
        }
        assert!(lines.caret.is_none() && !lines.quads.iter().any(|quad| quad.fill != Fill::Whole));
        driven.press_on("terminal_colors", Part::Main);
        driven.typed("nord");
        driven.key(Key::Enter);
    }
    // Its cells are those of the terminals, not those of the text.
    let sample = |driven: &mut Driven, window: &Viewport| {
        let frame = driven.workspace.frame(window);
        let mut layers = frame.layers.into_iter();
        let lines = layers.find(|layer| layer.font == FontUse::TERMINAL);
        let glyphs = lines.expect("the sample").glyphs;
        let place = glyphs
            .windows(3)
            .position(|own| own.iter().map(|own| own.character).eq("git".chars()));
        let at = place.expect("the command");
        glyphs[at + 1].x - glyphs[at].x
    };
    let mut large = whole_window();
    large.terminal.cell_width = 13.0;
    large.terminal.line_height = 26.0;
    assert_eq!(sample(&mut driven, &whole_window()), 8.0);
    assert_eq!(sample(&mut driven, &large), 13.0);
    // Of a very large one only what has room shows.
    large.terminal.line_height = 200.0;
    let frame = driven.workspace.frame(&large);
    let lines = frame
        .layers
        .iter()
        .find(|layer| layer.font == FontUse::TERMINAL);
    let baselines = lines
        .expect("the sample")
        .glyphs
        .iter()
        .map(|own| own.baseline);
    let mut rows: Vec<f32> = baselines.collect();
    rows.dedup();
    assert_eq!(rows.len(), 1);
}

/// Every setting with another value than at the start.
const CHANGED: &str = "font = \"Fira Code\"\nfont_size = 15\nline_height = 1.6\nligatures = true\ncomplete_words = false\n\
    interface_font_size = 14\ncolor_scheme = \"dark\"\nlanguage = \"LANGUAGE\"\n\
    tab_width = 2\nuse_tabs = true\nauto_save = false\nauto_save_delay = 0.25\nformat_on_save = true\n\
    local_history = false\n\
    git = false\n\
    show_ignored_files = false\nhighlight_file_limit = 1000\n\
    highlight_line_limit = 1000000\nshell = \"Two\"\n\
    show_line_numbers = false\nhighlight_current_line = false\nshow_whitespace = \"always\"\n\
    wrap_lines = \"never\"\nruler = 120\nclose_brackets = false\n\
    trim_trailing_whitespace = true\ninsert_final_newline = true\nrestore_windows = false\n\
    end_of_line = \"crlf\"\nterminal_scrollback = 100000\ncopy_on_select = true\n\
    terminal_colors = \"Catppuccin Mocha\"\nterminal_font = \"Menlo\"\nterminal_font_size = 12.5\n\
    updates = \"off\"\n";

/// All parts that the row of the setting `index` can have.
fn parts(index: usize) -> impl Iterator<Item = Target> {
    let words = (0..3).map(Part::Word);
    let parts = [Part::Back, Part::Less, Part::Number, Part::More, Part::Main];
    let parts = parts.into_iter().chain(words);
    parts.map(move |part| Target::Row(Row::Setting(index), part))
}

/// In windows of many widths and in both languages, with every setting changed:
/// each control lies in its row beside or below the texts, and no part over another.
#[test]
fn everything_on_the_page_has_its_own_place() {
    for language in ["en", "de"] {
        let text = CHANGED.replace("LANGUAGE", language);
        let place = folder("page-places", &[(FILE, &text)]);
        let mut driven = page(&place, Language::English);
        // Only a build for a release has all of them.
        driven.workspace.editor.borrow_mut().build = for_a_release();
        for width in (160..1400).step_by(37) {
            let whole = Viewport {
                width,
                text_font: TextFont::Missing,
                terminal_font: TextFont::Uneven,
                ..whole_window()
            };
            for section in Section::ALL {
                driven.press_in(Target::Section(section), &whole);
                driven.workspace.frame(&whole);
                let (_, view) = driven.page_area(&driven.workspace.islands(&whole));
                let around: Around = driven.workspace.around(driven.workspace.tabs.side());
                let laid = driven.the_page().laid(&view, &around);
                let mut end = 0.0;
                for (index, setting) in SETTINGS.iter().enumerate() {
                    let row = laid.area_of(Target::Row(Row::Setting(index), Part::Itself));
                    let Some(row) = row else {
                        assert_ne!(setting.group().section(), section);
                        continue;
                    };
                    // One row comes below the other.
                    assert!(row.y >= end, "{width}: {}", setting.name());
                    end = row.y + row.height;
                    let areas = parts(index).filter_map(|part| Some((part, laid.area_of(part)?)));
                    let areas: Vec<(Target, Rect)> = areas.collect();
                    assert!(areas.len() >= 2, "{}", setting.name());
                    assert_eq!(areas[0].0, Target::Row(Row::Setting(index), Part::Back));
                    for (at, (target, area)) in areas.iter().enumerate() {
                        assert!(area.y >= row.y && area.y + area.height <= row.y + row.height);
                        assert!(area.width > 0.0 && area.x >= row.x, "{width}: {target:?}");
                        if width >= 420 {
                            let inside = row.x + row.width;
                            assert!(area.x + area.width <= inside, "{width}: {target:?}");
                        }
                        // What a press in its middle is on.
                        let (x, y) = middle(*area);
                        if contains(&view.area(), x, y) {
                            assert_eq!(laid.at(x, y), Some(*target), "{width}");
                        }
                        for (_, other) in &areas[..at] {
                            let is_apart =
                                other.x + other.width <= area.x || area.x + area.width <= other.x;
                            assert!(is_apart, "{width}: {target:?}");
                        }
                    }
                }
            }
        }
    }
}

/// In a narrow page the sections are icons, the search stands above the rows, and
/// the controls stand below the texts.
#[test]
fn a_narrow_page_has_less_beside_its_rows() {
    let place = folder("page-narrow", &[]);
    let mut driven = page(&place, Language::English);
    let narrow = Viewport {
        width: 460,
        ..whole_window()
    };
    driven.window = Some(narrow);
    let above = driven.workspace.islands(&narrow);
    let find = driven.place_in(Target::Find, &above).expect("the search");
    let section = Target::Section(Section::Saving);
    let list = driven.place_in(section, &above).expect("a section");
    assert!(find.x > list.x + list.width && list.width < 40.0);
    driven.press_target(section);
    let row = driven.place_of(on("auto_save", Part::Itself));
    let switch = driven.place_of(on("auto_save", Part::Main));
    assert_eq!(switch.x, row.x + row.width - 16.0 - switch.width);
    // The number of the longest line has less room beside its name than that needs.
    let number = driven.place_of(on("highlight_line_limit", Part::Less));
    let row = driven.place_of(on("highlight_line_limit", Part::Itself));
    assert_eq!(number.x, row.x + 16.0);
    assert!(number.y > row.y + 30.0);
}

impl Driven {
    /// Clicks on `target` in the window `whole`.
    fn press_in(&mut self, target: Target, whole: &Viewport) {
        let above = self.workspace.islands(whole);
        let (x, y) = middle(self.place_in(target, &above).expect("the target"));
        for action in [driven::PRESS, crate::ui::MouseAction::Release] {
            let modifiers = Modifiers::default();
            self.send_in(
                &Event::Mouse {
                    action,
                    x,
                    y,
                    modifiers,
                },
                whole,
            );
        }
    }
}
