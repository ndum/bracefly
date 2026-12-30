use std::time::Duration;

use super::{
    Change, Edit, ForFiles, Group, Kind, Place, SETTINGS, Section, Setting, Settings, Where,
    changed, new_file, setting,
};
use crate::file::LineEnding;
use crate::lex::Limits;
use crate::testing::Random;
use crate::theme::Appearance;
use crate::toml::{Problem, Value};
use crate::ui::{Command, Language, Style};

const LANGUAGES: [Language; 3] = [Language::English, Language::German, Language::SwissGerman];

/// The settings of a file with `text`, all of whose lines count.
fn settings(text: &str) -> Settings {
    let (settings, problems) = Settings::read(text).expect("TOML");
    assert_eq!(problems, [], "{text}");
    settings
}

/// What the lines of a file with `text` that do not count say in English.
fn problems(text: &str) -> Vec<(usize, String)> {
    let (_, problems) = Settings::read(text).expect("TOML");
    let texts = problems
        .iter()
        .map(|problem| (problem.line, problem.text(Language::English)));
    texts.collect()
}

#[test]
fn the_defaults_are_those_that_were_decided() {
    let settings = settings("");
    assert_eq!(settings, Settings::default());
    assert_eq!(settings.style(), Style::default());
    assert_eq!(settings.language(), None);
    assert_eq!(settings.save_pause(), Some(Duration::from_secs(1)));
    assert!(settings.shows_ignored_files());
    let expected = ForFiles {
        tab_width: 4,
        use_tabs: false,
        limits: Limits::default(),
        numbers: true,
        current_line: true,
        blanks: Where::Usual,
        wraps: Where::Usual,
        ruler: 0,
        closes_brackets: true,
        trims: false,
        ends_with_break: false,
        line_ending: LineEnding::Lf,
    };
    assert_eq!(settings.for_files(), expected);
    assert_eq!(ForFiles::default(), expected);
    assert!(settings.restores_windows() && !settings.copies_selection());
    assert_eq!(settings.terminal_scrollback(), 10_000);
}

#[test]
fn a_file_changes_what_it_names() {
    let all = settings(
        "highlight_line_limit = 500\nfont_size = 14.5\nline_height = 1.5\ntab_width = 8.0\n\
         color_scheme = 'light'\nlanguage = \"de\"\nuse_tabs = true\nauto_save_delay = 0.25\n\
         show_ignored_files = false\nhighlight_file_limit = 3\nfont = 'Consolas'\n\
         ligatures = true\ninterface_font_size = 11.5\n",
    );
    let style = Style {
        font: "Consolas".into(),
        font_size: 14.5,
        line_height: 1.5,
        has_ligatures: true,
        // A terminal follows the text.
        terminal_font: "Consolas".into(),
        terminal_font_size: 14.5,
        interface_font_size: 11.5,
        appearance: Some(Appearance::Light),
    };
    assert_eq!(all.style(), style);
    assert_eq!(all.language(), Some("de"));
    assert_eq!(all.save_pause(), Some(Duration::from_millis(250)));
    assert!(!all.shows_ignored_files());
    let expected = ForFiles {
        tab_width: 8,
        use_tabs: true,
        limits: Limits {
            text: 3 << 20,
            line: 500,
        },
        ..ForFiles::default()
    };
    assert_eq!(all.for_files(), expected);
    let some = settings("color_scheme = \"dark\"\nlanguage = \"en\"\nauto_save = false\n");
    assert_eq!(some.style().appearance, Some(Appearance::Dark));
    assert_eq!(some.language(), Some("en"));
    assert_eq!(some.save_pause(), None);
    assert_eq!(some.for_files(), ForFiles::default());
    let system = settings("color_scheme = \"system\"\nlanguage = \"system\"\n");
    assert_eq!(system, Settings::default());
}

/// Those that came with the second page of the settings.
#[test]
fn the_newer_ones_count_for_the_texts_the_start_and_the_terminals() {
    let all = settings(
        "show_line_numbers = false\nhighlight_current_line = false\nshow_whitespace = \"always\"\n\
         wrap_lines = \"never\"\nruler = 80\nclose_brackets = false\n\
         trim_trailing_whitespace = true\ninsert_final_newline = true\nrestore_windows = false\n\
         end_of_line = \"crlf\"\nterminal_scrollback = 0\ncopy_on_select = true\n",
    );
    let expected = ForFiles {
        numbers: false,
        current_line: false,
        blanks: Where::Always,
        wraps: Where::Never,
        ruler: 80,
        closes_brackets: false,
        trims: true,
        ends_with_break: true,
        line_ending: LineEnding::CrLf,
        ..ForFiles::default()
    };
    assert_eq!(all.for_files(), expected);
    assert!(!all.restores_windows() && all.copies_selection());
    assert_eq!(all.terminal_scrollback(), 0);
    // The other words of those that have three.
    let others = settings(
        "show_whitespace = \"never\"\nwrap_lines = \"always\"\nend_of_line = \"system\"\n",
    );
    let others = others.for_files();
    assert_eq!((others.blanks, others.wraps), (Where::Never, Where::Always));
    let own = if cfg!(windows) {
        LineEnding::CrLf
    } else {
        LineEnding::Lf
    };
    assert_eq!(others.line_ending, own);
    let usual =
        settings("show_whitespace = \"selection\"\nwrap_lines = \"prose\"\nend_of_line = \"lf\"\n");
    assert_eq!(usual, Settings::default());
}

#[test]
fn a_line_that_is_wrong_costs_only_itself() {
    let text = "font_siez = 14\nline_height = 5\ntab_width = 2.5\n# a comment\n\
                auto_save = \"no\"\ncolor_scheme = \"blue\"\nlanguage = true\nfont.size = 12\n\
                font_size = 15\n[editor]\nfont_size = 20\nx = 1\n[[use_tabs]]\n";
    let fonts = problems("font = 12\nligatures = \"no\"\ninterface_font_size = 7\n");
    let expected = [
        (
            1,
            "Invalid value for font. Allowed: the name of a monospaced font.",
        ),
        (2, "Invalid value for ligatures. Allowed: true or false."),
        (
            3,
            "Invalid value for interface_font_size. Allowed: a number from 8 to 32.",
        ),
    ];
    assert_eq!(fonts, expected.map(|(line, text)| (line, text.to_owned())));
    // A name of nothing is none; any other counts, installed or not.
    assert_eq!(problems("font = \" \"").len(), 1);
    assert_eq!(&*settings("font = \"Some Font\"").style().font, "Some Font");
    let expected = [
        (1, "Unknown setting: font_siez."),
        (
            2,
            "Invalid value for line_height. Allowed: a number from 1 to 3.",
        ),
        (
            3,
            "Invalid value for tab_width. Allowed: a whole number from 1 to 16.",
        ),
        (5, "Invalid value for auto_save. Allowed: true or false."),
        (
            6,
            "Invalid value for color_scheme. Allowed: \"system\", \"light\" or \"dark\".",
        ),
        (
            7,
            "Invalid value for language. Allowed: \"system\", \"en\" or \"de\".",
        ),
        (8, "Unknown setting: font.size."),
        (10, "Unknown setting: editor."),
        (13, "Invalid value for use_tabs. Allowed: true or false."),
    ];
    assert_eq!(
        problems(text),
        expected.map(|(line, text)| (line, text.to_owned()))
    );
    let (read, wrong) = Settings::read(text).expect("TOML");
    assert_eq!(read, settings("font_size = 15"));
    let german = |index: usize| wrong[index].text(Language::German);
    assert_eq!(german(0), "Unbekannte Einstellung: font_siez.");
    assert_eq!(
        german(1),
        "Ungültiger Wert für line_height. Erlaubt: eine Zahl von 1 bis 3."
    );
    assert_eq!(
        german(2),
        "Ungültiger Wert für tab_width. Erlaubt: eine ganze Zahl von 1 bis 16."
    );
    assert_eq!(
        german(3),
        "Ungültiger Wert für auto_save. Erlaubt: true oder false."
    );
    assert_eq!(
        german(4),
        "Ungültiger Wert für color_scheme. Erlaubt: \"system\", \"light\" oder \"dark\"."
    );
    let broken = Settings::read("font_size = 14\nfont_size = 15\n");
    assert_eq!(broken.expect_err("twice").line, 2);
}

#[test]
fn each_setting_takes_what_was_decided() {
    let takes = SETTINGS
        .each_ref()
        .map(|setting| (setting.name, setting.takes(Language::English)));
    let decided = [
        ("color_scheme", "\"system\", \"light\" or \"dark\""),
        ("language", "\"system\", \"en\" or \"de\""),
        ("interface_font_size", "a number from 8 to 32"),
        ("show_ignored_files", "true or false"),
        ("font", "the name of a monospaced font"),
        ("font_size", "a number from 6 to 72"),
        ("line_height", "a number from 1 to 3"),
        ("ligatures", "true or false"),
        ("show_line_numbers", "true or false"),
        ("highlight_current_line", "true or false"),
        ("show_whitespace", "\"never\", \"selection\" or \"always\""),
        ("wrap_lines", "\"never\", \"prose\" or \"always\""),
        ("ruler", "a whole number from 0 to 200"),
        ("complete_words", "true or false"),
        ("close_brackets", "true or false"),
        ("tab_width", "a whole number from 1 to 16"),
        ("use_tabs", "true or false"),
        ("auto_save", "true or false"),
        ("auto_save_delay", "a number from 0.1 to 60"),
        ("format_on_save", "true or false"),
        ("trim_trailing_whitespace", "true or false"),
        ("insert_final_newline", "true or false"),
        ("local_history", "true or false"),
        ("restore_windows", "true or false"),
        ("end_of_line", "\"lf\", \"crlf\" or \"system\""),
        ("highlight_file_limit", "a whole number from 1 to 1000"),
        ("highlight_line_limit", "a whole number from 100 to 1000000"),
        (
            "shell",
            "a name from the list of shells, the path of a program, or \"\"",
        ),
        ("terminal_scrollback", "a whole number from 0 to 100000"),
        ("copy_on_select", "true or false"),
        (
            "terminal_colors",
            "\"Catppuccin Mocha\", \"Dracula\", \"Gruvbox Dark\", \"Nord\", \"One Dark\", \
             \"Solarized Dark\", \"Solarized Light\", \"Tokyo Night\" or \"\"",
        ),
        ("terminal_font", "the name of a monospaced font, or \"\""),
        ("terminal_font_size", "a number from 6 to 72, or 0"),
        ("git", "true or false"),
        ("updates", "\"automatic\", \"notify\" or \"off\""),
    ];
    assert_eq!(takes, decided.map(|(name, takes)| (name, takes.to_owned())));
}

#[test]
fn numbers_reach_to_their_bounds_and_no_further() {
    for setting in &SETTINGS {
        let Kind::Number {
            bounds: (from, to),
            is_whole,
            ..
        } = setting.kind
        else {
            continue;
        };
        let name = setting.name;
        for number in [from, to] {
            let read = settings(&format!("{name} = {number}"));
            assert_eq!(setting.value(&read).as_number(), Some(number), "{name}");
        }
        for number in [from - 0.01, to + 0.01, -from - 1.0] {
            assert_eq!(problems(&format!("{name} = {number}")).len(), 1, "{name}");
        }
        let between = problems(&format!("{name} = {}", from + 0.5));
        assert_eq!(between.len(), usize::from(is_whole), "{name}");
    }
}

#[test]
fn a_new_file_shows_every_setting_and_changes_none() {
    for language in LANGUAGES {
        let text = new_file(language);
        assert_eq!(settings(&text), Settings::default());
        assert!(text.lines().all(|line| line.chars().count() <= 80));
        assert!(
            text.lines()
                .all(|line| line.is_empty() || line.starts_with("# "))
        );
        assert_eq!(text.contains('ß'), language == Language::German);
        for setting in &SETTINGS {
            // The line of the setting counts once its # is gone.
            let shown = format!("\n# {} = ", setting.name);
            assert_eq!(text.matches(&shown).count(), 1, "{}", setting.name);
            let without = text.replace(&shown, &format!("\n{} = ", setting.name));
            assert_eq!(settings(&without), Settings::default());
            let read = crate::toml::parse(&without).expect("TOML");
            let value = setting.value(&Settings::default());
            assert_eq!(read, [(setting.name.to_owned(), value)]);
        }
    }
    let english = new_file(Language::English);
    let end = "\n\
               # The color scheme.\n\
               # Allowed: \"system\", \"light\" or \"dark\".\n\
               # color_scheme = \"system\"\n";
    assert!(english.contains(end), "{english}");
    let german = new_file(Language::SwissGerman);
    let start = "# Einstellungen von Bracefly. Jede Einstellung ist mit ihrem Standardwert\n";
    assert!(german.starts_with(start));
    let size = "\n# Die Schriftgrösse in Pixeln bei 100 % Skalierung, unter macOS in Punkt.\n\
                # Erlaubt: eine Zahl von 6 bis 72.\n# font_size = 14\n";
    assert!(german.contains(size), "{german}");
    let font = "\n\
                # Die Schriftart des Editors.\n\
                # Erlaubt: der Name einer nichtproportionalen Schriftart.\n\
                # font = \"Cascadia Code\"\n";
    assert!(german.contains(font), "{german}");
    // A long line ends behind a comma.
    let colors = "\n\
                  # The color scheme of the terminal; \"\" stands for the colors of the editor.\n\
                  # Allowed: \"Catppuccin Mocha\", \"Dracula\", \"Gruvbox Dark\", \"Nord\", \"One Dark\",\n\
                  # \"Solarized Dark\", \"Solarized Light\", \"Tokyo Night\" or \"\".\n\
                  # terminal_colors = \"\"\n";
    assert!(english.contains(colors), "{english}");
}

#[test]
fn a_change_goes_into_the_file_and_the_default_out_of_it() {
    let before = Settings::default();
    let after = before.clone().larger_font(1.0, false);
    let change = after.changes_since(&before);
    let size = |value: Option<Value>| (Place::Setting("font_size"), value);
    assert_eq!(change, [size(Some(Value::Integer(15)))]);
    let text = changed(&new_file(Language::English), &change).expect("TOML");
    assert!(
        text.contains("\n# font_size = 14\nfont_size = 15\n\n"),
        "{text}"
    );
    assert_eq!(settings(&text), after);
    // A number with a fraction keeps it.
    let half = settings("font_size = 13.5").larger_font(-1.0, false);
    let change = half.changes_since(&after);
    assert_eq!(change, [size(Some(Value::Float(12.5)))]);
    let text = changed(&text, &change).expect("TOML");
    assert!(text.contains("\nfont_size = 12.5\n"), "{text}");
    // The default does not stand in the file.
    let change = half.clone().usual_font(false).changes_since(&half);
    assert_eq!(change, [size(None)]);
    let text = changed(&text, &change).expect("TOML");
    assert_eq!(text, new_file(Language::English));
    assert_eq!(before.changes_since(&before), []);
}

#[test]
fn a_file_is_never_changed_into_one_that_cannot_be_read() {
    let change = [(Place::Setting("font_size"), Some(Value::Integer(14)))];
    for text in ["font_size\n", "[font_size]\n", "font_size.a = 1\n"] {
        assert!(changed(text, &change).is_err(), "{text}");
    }
    let text = changed("font_size = [1,\n2] # a\n", &change).expect("TOML");
    assert_eq!(text, "font_size = 14 # a\n");
}

#[test]
fn the_size_of_the_text_stays_within_its_bounds() {
    let size = |settings: &Settings| settings.style().font_size;
    let largest = settings("font_size = 71.5").larger_font(1.0, false);
    assert!((size(&largest) - 72.0).abs() < f32::EPSILON);
    assert_eq!(largest.clone().larger_font(1.0, false), largest);
    let smallest = settings("font_size = 6.5").larger_font(-1.0, false);
    assert!((size(&smallest) - 6.0).abs() < f32::EPSILON);
    assert_eq!(smallest.clone().larger_font(-1.0, false), smallest);
    assert_eq!(largest.usual_font(false), Settings::default());
}

/// Without settings of their own the terminals look like the text, and each can have a
/// font, a size and colours that differ.
#[test]
fn the_terminals_follow_the_editor_until_they_have_a_look_of_their_own() {
    let look = |text: &str| {
        let settings = settings(text);
        let style = settings.style();
        let font = style.terminal_font.to_string();
        (font, style.terminal_font_size, settings.terminal_colors())
    };
    let usual = "Cascadia Code";
    assert_eq!(look(""), (usual.to_owned(), 14.0, ""));
    let text = "font = \"Menlo\"\nfont_size = 17\n";
    assert_eq!(look(text), ("Menlo".to_owned(), 17.0, ""));
    let own = "terminal_font = \"MesloLGS NF\"\nterminal_font_size = 12.5\n\
               terminal_colors = \"solarized dark\"\n";
    let expected = ("MesloLGS NF".to_owned(), 12.5, "Solarized Dark");
    assert_eq!(look(&format!("{text}{own}")), expected);
    // Nothing stands for what the editor has, also when it is written out.
    let nothing = "terminal_font = \" \"\nterminal_font_size = 0\nterminal_colors = \"\"\n";
    assert_eq!(problems(nothing), []);
    assert_eq!(settings(nothing), Settings::default());
    for (line, count) in [
        ("terminal_font_size = 6", 0),
        ("terminal_font_size = 72.0", 0),
        ("terminal_font_size = 5.9", 1),
        ("terminal_font_size = 72.5", 1),
        ("terminal_font_size = -1", 1),
        ("terminal_colors = \"Solarized\"", 1),
        ("terminal_colors = \" \"", 1),
        ("terminal_colors = 1", 1),
        ("terminal_font = 1", 1),
    ] {
        assert_eq!(problems(line).len(), count, "{line}");
    }
}

/// The page shows the size that counts, and steps from there.
#[test]
fn a_size_that_follows_the_editor_changes_from_there() {
    use Edit::{Down, Next, Reset, Up, Word};
    let sizes = after("terminal_font_size", "0", &[Up, Up, Reset, Down, Reset]);
    assert_eq!(sizes, ["15", "16", "14", "13", "14"]);
    let size = setting("terminal_font_size").expect("a setting");
    let large = settings("font_size = 20.5");
    assert_eq!(size.text(&large, Language::German), "20,5");
    assert!(size.is_as_in_the_editor(&large));
    let up = size.edited(large, &Up);
    assert_eq!(up, settings("font_size = 20.5\nterminal_font_size = 21"));
    assert!(!size.is_as_in_the_editor(&up));
    assert_eq!(size.usual_text(Language::German), "Wie im Editor");
    assert_eq!(size.range(Language::English), "6 to 72");
    // The colours go through the schemes, from those of the editor on.
    let edits = [Up, Up, Down, Down, Down, Next, Word(6), Word(8), Up, Reset];
    let colors = after("terminal_colors", "\"\"", &edits);
    let own = "Same as the editor";
    let (first, second) = ("Catppuccin Mocha", "Dracula");
    let (solarized, last) = ("Solarized Dark", "Tokyo Night");
    let expected = [
        first, second, first, own, own, first, solarized, last, last, own,
    ];
    assert_eq!(colors, expected);
    let font = after("terminal_font", "\"Menlo\"", &[Up, Reset]);
    assert_eq!(font, ["Menlo", own]);
}

#[test]
fn the_keys_that_zoom_change_the_terminals_where_these_have_a_size() {
    // Without one the size of the text is that of both.
    let both = settings("font_size = 15");
    assert_eq!(Settings::default().larger_font(1.0, true), both);
    assert_eq!(both.usual_font(true), Settings::default());
    let own = settings("terminal_font_size = 20");
    let larger = own.clone().larger_font(1.0, true);
    assert_eq!(larger, settings("terminal_font_size = 21"));
    let text = larger.larger_font(-1.0, false);
    assert_eq!(text, settings("font_size = 13\nterminal_font_size = 21"));
    // Its usual size is that of the editor.
    assert_eq!(text.usual_font(true), settings("font_size = 13"));
    let largest = settings("terminal_font_size = 72");
    assert_eq!(largest.clone().larger_font(1.0, true), largest);
}

/// A value that `setting` takes, now and then its default.
fn some_value(name: &str, random: &mut Random) -> Value {
    let setting = setting(name).expect("a setting");
    if random.below(4) == 0 {
        return setting.value(&Settings::default());
    }
    match &setting.kind {
        Kind::Number {
            bounds: (from, to), ..
        } => {
            #[expect(clippy::cast_possible_truncation, reason = "small numbers")]
            let (from, to) = (from.ceil() as i64, to.floor() as i64);
            let span = usize::try_from(to - from).expect("a span") + 1;
            Value::Integer(from + i64::try_from(random.below(span)).expect("a step"))
        }
        Kind::Switch { .. } => Value::Boolean(random.below(2) == 0),
        Kind::Size(_) => Value::Integer([0, 6, 20, 72][random.below(4)]),
        Kind::Font { .. } => {
            let names = ["Consolas", "MS Gothic", "\u{FF2D}\u{FF33} \"\\"];
            Value::String(names[random.below(names.len())].to_owned())
        }
        Kind::Scheme(_) => {
            let names = ["Nord", "Tokyo Night", ""];
            Value::String(names[random.below(names.len())].to_owned())
        }
        Kind::Shell(_) => {
            let names = ["Git Bash", "C:\\nu\\nu.exe", " "];
            Value::String(names[random.below(names.len())].to_owned())
        }
        Kind::Choice { words, .. } => Value::String(words[random.below(3)].to_owned()),
    }
}

#[test]
fn a_file_after_any_changes_reads_as_the_settings_in_force() {
    let mut random = Random(0x5E77);
    for round in 0..200 {
        let mut text = if round % 2 == 0 {
            new_file(LANGUAGES[round % 3])
        } else {
            "# mine\ntab_width = 3 # odd\n".to_owned()
        };
        let mut now = settings(&text);
        for _ in 0..12 {
            let before = now.clone();
            let steps = 1 + random.below(3);
            let wanted: Vec<Change> = (0..steps)
                .map(|_| {
                    if random.below(4) == 0 {
                        let name = ["java", "c", "clang-format"][random.below(3)];
                        let program = ["/jdk/bin/java", r"C:\it's\java.exe", r"C:\jdk\java.exe"];
                        let program = program[random.below(3)].to_owned();
                        let value = (random.below(3) > 0).then_some(Value::String(program));
                        return (Place::Program(name.to_owned()), value);
                    }
                    let name = SETTINGS[random.below(SETTINGS.len())].name;
                    let value = some_value(name, &mut random);
                    (Place::Setting(name), Some(value))
                })
                .collect();
            now.apply(&wanted);
            let changes = now.changes_since(&before);
            text = changed(&text, &changes).expect("TOML");
            assert_eq!(settings(&text), now);
            // What was changed by hand meanwhile stays, and the changes that
            // still wait lie over it.
            let mut late = before;
            late.apply(&changes);
            assert_eq!(late, now);
        }
        assert!(round % 2 == 0 || text.starts_with("# mine\n"));
    }
}

/// The text of the setting `name` in a file that sets it to `from`, after
/// each of `edits`.
fn after(name: &str, from: &str, edits: &[Edit]) -> Vec<String> {
    let mut now = settings(&format!("{name} = {from}"));
    let setting = setting(name).expect("a setting");
    let texts = edits.iter().map(|edit| {
        let before = now.clone();
        let changes = setting.changes(&now, edit);
        now = setting.edited(now.clone(), edit);
        assert_eq!(changes, now != before, "{name} {edit:?}");
        setting.text(&now, Language::English)
    });
    texts.collect()
}

#[test]
fn a_number_goes_to_the_next_multiple_of_its_step() {
    use Edit::{Down, Reset, Up};
    assert_eq!(
        after("font_size", "13", &[Up, Down, Down]),
        ["14", "13", "12"]
    );
    assert_eq!(after("font_size", "13.5", &[Up, Up]), ["14", "15"]);
    assert_eq!(after("font_size", "13.5", &[Down, Reset]), ["13", "14"]);
    assert_eq!(after("font_size", "71.5", &[Up, Up]), ["72", "72"]);
    assert_eq!(after("font_size", "6.5", &[Down, Down]), ["6", "6"]);
    // One close to a multiple does not count as it.
    assert_eq!(after("line_height", "1.21", &[Down]), ["1.2"]);
    assert_eq!(after("line_height", "1.19", &[Up]), ["1.2"]);
    // A bound beside the multiples is a stop on the way.
    let limit = after("highlight_file_limit", "20", &[Down, Down, Down, Up, Up]);
    assert_eq!(limit, ["10", "1", "1", "10", "20"]);
    assert_eq!(after("highlight_line_limit", "20000", &[Up]), ["21000"]);
    assert_eq!(
        after("highlight_line_limit", "1000", &[Down, Up]),
        ["100", "1000"]
    );
    let pause = after("auto_save_delay", "1", &[Down, Down, Down, Up, Up, Up]);
    assert_eq!(pause, ["0.5", "0.1", "0.1", "0.5", "1", "1.5"]);
    // Tenths stay tenths in both directions, and in the file.
    let setting = setting("line_height").expect("a setting");
    let mut now = settings("line_height = 1");
    for tenths in (11..=30_i32).chain((10..30).rev()) {
        let is_up = f64::from(tenths) / 10.0 > now.line_height;
        now = setting.edited(now, if is_up { &Up } else { &Down });
        let whole = tenths % 10 == 0;
        let expected = match (tenths / 10, tenths % 10) {
            (ones, _) if whole => ones.to_string(),
            (ones, tenths) => format!("{ones}.{tenths}"),
        };
        assert_eq!(setting.text(&now, Language::English), expected);
        assert_eq!(settings(&format!("line_height = {expected}")), now);
    }
}

#[test]
fn a_word_goes_to_its_neighbour_or_round() {
    use Edit::{Down, Next, Reset, Up, Word};
    let colors = after("color_scheme", "\"light\"", &[Up, Up, Down, Down, Down]);
    assert_eq!(colors, ["Dark", "Dark", "Light", "System", "System"]);
    let colors = after("color_scheme", "\"light\"", &[Next, Next, Next, Reset]);
    assert_eq!(colors, ["Dark", "System", "Light", "System"]);
    let words = [Word(2), Word(0), Word(1), Word(1), Word(3)];
    let languages = after("language", "\"en\"", &words);
    // There is no fourth one.
    let ends = ["Deutsch", "System", "English", "English", "English"];
    assert_eq!(languages, ends);
    let ends = after("auto_save", "true", &[Up, Down, Down, Next, Next, Reset]);
    assert_eq!(ends, ["On", "Off", "Off", "On", "Off", "On"]);
    assert_eq!(
        after("use_tabs", "false", &[Word(1), Word(0)]),
        ["Tabs", "Spaces"]
    );
    // A font has neither neighbours nor words.
    let font = after("font", "\"Consolas\"", &[Up, Down, Next, Word(1), Reset]);
    let own = "Consolas";
    assert_eq!(font, [own, own, own, own, "Cascadia Code"]);
    // Nor has a shell.
    let shell = after("shell", "\"zsh\"", &[Up, Down, Next, Word(1), Reset]);
    assert_eq!(shell, ["zsh", "zsh", "zsh", "zsh", ""]);
}

#[test]
fn a_typed_number_counts_when_the_setting_takes_it() {
    let typed = |name: &str, typed: &str| -> Option<Settings> {
        let setting = setting(name).expect("a setting");
        let value = setting.typed(typed)?;
        Some(setting.edited(Settings::default(), &Edit::To(value)))
    };
    for (name, text, line) in [
        ("font_size", "14", "font_size = 14"),
        ("font_size", " 14,5 ", "font_size = 14.5"),
        ("font_size", "014.50", "font_size = 14.5"),
        ("font_size", "6", "font_size = 6"),
        ("font_size", "72.", "font_size = 72"),
        ("auto_save_delay", ",25", "auto_save_delay = 0.25"),
        ("auto_save_delay", ".1", "auto_save_delay = 0.1"),
        ("tab_width", "8,0", "tab_width = 8"),
        (
            "highlight_line_limit",
            "1000000",
            "highlight_line_limit = 1000000",
        ),
    ] {
        assert_eq!(typed(name, text), Some(settings(line)), "{name} {text}");
    }
    for (name, texts) in [
        (
            "font_size",
            &[
                "",
                " ",
                ".",
                ",",
                "1",
                "5.9",
                "72.1",
                "1.4.5",
                "+14",
                "-14",
                "1e1",
                "inf",
                "NaN",
                "14 px",
                "1 4",
                "0x10",
                "\u{FF11}\u{FF14}",
                "9".repeat(400).as_str(),
            ][..],
        ),
        ("tab_width", &["0", "17", "2.5"]),
        // Neither words nor a font are typed.
        ("ligatures", &["1", "true"]),
        ("language", &["1", "en"]),
        ("font", &["1", "Consolas"]),
    ] {
        for text in texts {
            assert_eq!(typed(name, text), None, "{name} {text}");
        }
    }
}

#[test]
fn the_view_says_what_a_setting_is_in_both_languages() {
    let odd = settings(
        "font = \"Fira Code\"\nfont_size = 13.5\nline_height = 1.25\ncolor_scheme = \"dark\"\n\
         auto_save = false\nhighlight_line_limit = 1000000\n",
    );
    let texts = |name: &str| {
        let setting = setting(name).expect("a setting");
        LANGUAGES[..2]
            .iter()
            .map(|language| setting.text(&odd, *language))
            .collect::<Vec<_>>()
    };
    assert_eq!(texts("font"), ["Fira Code", "Fira Code"]);
    assert_eq!(texts("font_size"), ["13.5", "13,5"]);
    assert_eq!(texts("line_height"), ["1.25", "1,25"]);
    assert_eq!(texts("color_scheme"), ["Dark", "Dunkel"]);
    assert_eq!(texts("auto_save"), ["Off", "Aus"]);
    assert_eq!(texts("highlight_line_limit"), ["1000000", "1000000"]);
    let ranges = |name: &str| {
        let setting = setting(name).expect("a setting");
        LANGUAGES[..2]
            .iter()
            .map(|language| setting.range(*language))
            .collect::<Vec<_>>()
    };
    assert_eq!(ranges("auto_save_delay"), ["0.1 to 60", "0,1 bis 60"]);
    assert_eq!(ranges("highlight_file_limit"), ["1 to 1000", "1 bis 1000"]);
    assert_eq!(ranges("ligatures"), ["", ""]);
}

/// Each has a name of its own within its section, and those of a group and of a
/// section follow each other, in the order in which the page lists these.
#[test]
fn every_setting_has_its_place_on_the_page() {
    for language in LANGUAGES {
        let name = |setting: &Setting| (setting.group().section(), setting.label(language));
        let names: Vec<_> = SETTINGS.iter().map(name).collect();
        for (index, name) in names.iter().enumerate() {
            let is_there = names[..index].contains(name);
            assert!(!name.1.is_empty() && !is_there, "{name:?}");
        }
    }
    let mut groups: Vec<Group> = SETTINGS.iter().map(Setting::group).collect();
    groups.dedup();
    for (index, group) in groups.iter().enumerate() {
        assert!(!groups[..index].contains(group), "{group:?}");
    }
    let mut sections: Vec<Section> = groups.iter().map(|group| group.section()).collect();
    sections.dedup();
    // Those of the languages and of the keys have no settings.
    let without = [Section::Languages, Section::Keys];
    let mut expected = Section::ALL.to_vec();
    expected.retain(|section| !without.contains(section));
    assert_eq!(sections, expected);
    // Only the first group of a section goes without a heading.
    for (index, group) in groups.iter().enumerate() {
        let is_first = index == 0 || groups[index - 1].section() != group.section();
        for language in LANGUAGES {
            assert!(is_first || !group.name(language).is_empty(), "{group:?}");
            assert!(!group.section().name(language).is_empty());
            // About Bracefly begins in a way of its own.
            let is_about = group.section() == Section::About;
            assert_eq!(group.section().about(language).is_empty(), is_about);
        }
    }
}

/// A sentence names as many shortcuts as it has places for, and without one of them
/// there is none.
#[test]
fn a_sentence_names_the_keys_that_the_system_has() {
    for setting in &SETTINGS {
        for language in LANGUAGES {
            let hint = setting.hint(language, |_| Some("F7".to_owned()));
            assert!(!hint.contains("{}"), "{hint}");
            assert_eq!(hint.matches("F7").count(), setting.keys.len(), "{hint}");
            let without = setting.hint(language, |_| None);
            if setting.keys.is_empty() {
                assert_eq!(without, hint);
            } else {
                assert_eq!(without, "");
            }
        }
    }
    let size = setting("font_size").expect("a setting");
    let shortcut = |command| {
        Some(
            if command == Command::LargerFont {
                "+"
            } else {
                "-"
            }
            .to_owned(),
        )
    };
    let hint = size.hint(Language::English, shortcut);
    assert_eq!(hint, "Can also be changed with + and -");
}

#[test]
fn any_edits_leave_settings_that_a_file_can_hold() {
    let mut random = Random(0xED17);
    let mut now = Settings::default();
    for _ in 0..4000 {
        let setting = random.pick(&SETTINGS.each_ref());
        let edit = match random.below(6) {
            0 => Edit::Reset,
            1 => Edit::Up,
            2 => Edit::Down,
            3 => Edit::Next,
            4 => Edit::Word(random.below(4)),
            _ => Edit::To(some_value(setting.name, &mut random)),
        };
        let before = now.clone();
        let changes = setting.changes(&before, &edit);
        now = setting.edited(before.clone(), &edit);
        assert_eq!(changes, now != before, "{} {edit:?}", setting.name);
        let text = changed("", &now.changes_since(&Settings::default())).expect("TOML");
        assert_eq!(settings(&text), now, "{text}");
        let usual = SETTINGS.iter().filter(|setting| !setting.is_usual(&now));
        assert_eq!(usual.count(), text.lines().count(), "{text}");
    }
}

#[test]
fn the_programs_of_the_user_stand_in_a_table() {
    let named = |text: &str| -> Vec<(String, String)> { settings(text).programs().to_vec() };
    let two = [
        ("java".to_owned(), r"C:\jdk\bin\java.exe".to_owned()),
        ("python".to_owned(), "pypy3".to_owned()),
    ];
    for text in [
        "[programs]\njava = 'C:\\jdk\\bin\\java.exe'\npython = \" pypy3 \"\n",
        "programs.java = 'C:\\jdk\\bin\\java.exe'\nfont_size = 12\nprograms.python = 'pypy3'\n",
        "programs = { java = 'C:\\jdk\\bin\\java.exe', python = 'pypy3' }\n",
    ] {
        assert_eq!(named(text), two, "{text}");
    }
    assert_eq!(settings("[programs]\n"), Settings::default());
    // What is no program costs its own line alone.
    let read = |text: &str| -> (usize, Vec<(usize, String)>) {
        let (settings, problems) = Settings::read(text).expect("TOML");
        let told = |problem: &Problem| (problem.line, problem.text(Language::English));
        (
            settings.programs().len(),
            problems.iter().map(told).collect(),
        )
    };
    let wrong = |line: usize, name: &str| {
        let text = format!("Invalid value for {name}. Allowed: the path or the name of a program.");
        (line, text)
    };
    assert_eq!(
        read("[programs]\njava = 25\ngo = ''\nnode = 'n'\nx.y = 'z'\n[programs.c]\npath = 'p'\n"),
        (
            1,
            vec![
                wrong(2, "programs.java"),
                wrong(3, "programs.go"),
                wrong(5, "programs.x.y"),
                wrong(6, "programs.c"),
                wrong(7, "programs.c.path"),
            ]
        )
    );
    assert_eq!(read("programs = 'java'\n"), (0, vec![wrong(1, "programs")]));
    assert_eq!(
        read("programs = { java = 1 }\n"),
        (0, vec![wrong(1, "programs")])
    );
    assert_eq!(
        read("[[programs]]\njava = 'j'\n"),
        (0, vec![wrong(1, "programs"), wrong(2, "programs.java")])
    );
    // The keys of any other table are not looked at.
    let (count, problems) = read("[other]\njava = 'j'\nfont_size = 0\n");
    assert_eq!((count, problems.len(), problems[0].0), (0, 1, 1));
}

#[test]
fn a_program_goes_into_the_file_and_out_of_it() {
    let before = Settings::default();
    let after = before.clone().with_program("java", Some("/jdk/java"));
    assert!(after.has_program("java") && !after.has_program("go"));
    let changes = after.changes_since(&before);
    // What still waits to be written lies over what the file says.
    let mut late = before.clone();
    late.apply(&changes);
    assert_eq!(late, after);
    let text = changed("font_size = 12\n", &changes).expect("TOML");
    assert_eq!(text, "font_size = 12\n\n[programs]\njava = \"/jdk/java\"\n");
    assert_eq!(settings(&text).programs(), after.programs());
    let other = after.clone().with_program("java", Some("/other/java"));
    let other = other.with_program("go", Some("/go/bin/go"));
    let text = changed(&text, &other.changes_since(&after)).expect("TOML");
    assert_eq!(settings(&text).programs(), other.programs());
    let without = other.clone().with_program("java", None);
    assert_eq!(without.programs(), [("go".into(), "/go/bin/go".into())]);
    let text = changed(&text, &without.changes_since(&other)).expect("TOML");
    assert_eq!(settings(&text).programs(), without.programs());
    // One that was not there changes nothing.
    let same = without.clone().with_program("java", None);
    assert_eq!(same.changes_since(&without), []);
}
