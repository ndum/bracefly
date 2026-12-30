//! Changing the settings with the mouse and with the keys: at once, in the
//! file, and in every window.

use super::*;
use crate::theme::Appearance;
use crate::workspace::Keys;
use crate::workspace::driven::{FILE, PRESS, saved, started};

#[test]
fn every_control_changes_its_setting_with_the_mouse() {
    let place = folder("page-mouse", &[]);
    let mut driven = page(&place, Language::English);
    let mut expect = |name: &str, part: Part, shown: &str, line: &str| {
        driven.press_on(name, part);
        assert_eq!(set(&place), [line]);
        assert_eq!(driven.setting(), name);
        assert_eq!(driven.control(name), format!("{BACK} {shown}").trim_end());
        // The arrow puts the default back, and the file has nothing to say.
        driven.press_on(name, Part::Back);
        assert!(!driven.control(name).contains(BACK), "{name}");
        assert!(set(&place).is_empty());
    };
    let (less, more) = (Part::Less, Part::More);
    expect("font_size", more, "\u{2212} 15 +", "font_size = 15");
    expect("font_size", less, "\u{2212} 13 +", "font_size = 13");
    expect("line_height", more, "\u{2212} 1.6 +", "line_height = 1.6");
    expect("ligatures", Part::Main, "", "ligatures = true");
    let words = "complete_words = false";
    expect("complete_words", Part::Main, "", words);
    let size = "interface_font_size = 14";
    expect("interface_font_size", more, "\u{2212} 14 +", size);
    let colors = "System Light Dark";
    let dark = "color_scheme = \"dark\"";
    expect("color_scheme", Part::Word(2), colors, dark);
    let light = "color_scheme = \"light\"";
    expect("color_scheme", Part::Word(1), colors, light);
    let languages = "System English Deutsch";
    let english = "language = \"en\"";
    expect("language", Part::Word(1), languages, english);
    expect("tab_width", less, "\u{2212} 3 +", "tab_width = 3");
    let tabs = "use_tabs = true";
    expect("use_tabs", Part::Word(1), "Spaces Tabs", tabs);
    expect("auto_save", Part::Main, "", "auto_save = false");
    let pause = "auto_save_delay = 1.5";
    expect("auto_save_delay", more, "\u{2212} 1.5 s +", pause);
    let format = "format_on_save = true";
    expect("format_on_save", Part::Main, "", format);
    let blanks = "trim_trailing_whitespace = true";
    expect("trim_trailing_whitespace", Part::Main, "", blanks);
    let ending = "insert_final_newline = true";
    expect("insert_final_newline", Part::Main, "", ending);
    let windows = "restore_windows = false";
    expect("restore_windows", Part::Main, "", windows);
    let ending = "end_of_line = \"system\"";
    expect("end_of_line", Part::Word(2), "LF CRLF System", ending);
    let numbers = "show_line_numbers = false";
    expect("show_line_numbers", Part::Main, "", numbers);
    let line = "highlight_current_line = false";
    expect("highlight_current_line", Part::Main, "", line);
    let words = "Never In the selection Always";
    let blanks = "show_whitespace = \"always\"";
    expect("show_whitespace", Part::Word(2), words, blanks);
    let words = "Never Text and Markdown Always";
    let wrap = "wrap_lines = \"never\"";
    expect("wrap_lines", Part::Word(0), words, wrap);
    expect("ruler", more, "\u{2212} 10 +", "ruler = 10");
    let brackets = "close_brackets = false";
    expect("close_brackets", Part::Main, "", brackets);
    let lines = "terminal_scrollback = 9000";
    expect("terminal_scrollback", less, "\u{2212} 9000 +", lines);
    let copy = "copy_on_select = true";
    expect("copy_on_select", Part::Main, "", copy);
    let history = "local_history = false";
    expect("local_history", Part::Main, "", history);
    let ignored = "show_ignored_files = false";
    expect("show_ignored_files", Part::Main, "", ignored);
    let limit = "highlight_file_limit = 30";
    expect("highlight_file_limit", more, "\u{2212} 30 MB +", limit);
    let limit = "highlight_line_limit = 19000";
    let shown = "\u{2212} 19 000 characters +";
    expect("highlight_line_limit", less, shown, limit);
}

/// A switch shows what it is, and a word that it is the chosen one.
#[test]
fn a_control_shows_the_value_that_it_got() {
    let place = folder("page-shows", &[]);
    let mut driven = page(&place, Language::English);
    driven.press_on("ligatures", Part::Main);
    assert!(driven.is_on("ligatures"));
    driven.press_on("ligatures", Part::Main);
    assert!(!driven.is_on("ligatures"));
    driven.press_on("color_scheme", Part::Word(2));
    assert_eq!(driven.marked("color_scheme"), "Dark");
}

#[test]
fn a_held_button_presses_once() {
    let place = folder("page-held", &[]);
    let mut driven = page(&place, Language::English);
    driven.show("font_size");
    let plus = middle(driven.place_of(on("font_size", Part::More)));
    let switch = middle(driven.place_of(on("ligatures", Part::Main)));
    driven.drag(plus, plus);
    assert_eq!(set(&place), ["font_size = 15"]);
    driven.drag(plus, switch);
    assert_eq!(set(&place), ["font_size = 16"]);
    assert_eq!(driven.setting(), "font_size");
}

#[test]
fn a_change_counts_in_the_window_at_once() {
    let place = folder("page-at-once", &[]);
    let mut driven = page(&place, Language::English);
    driven.press_on("font_size", Part::More);
    assert_eq!(driven.workspace.style().font_size, 15.0);
    driven.press_on("ligatures", Part::Main);
    assert!(driven.workspace.style().has_ligatures);
    driven.press_on("color_scheme", Part::Word(1));
    assert_eq!(driven.workspace.style().appearance, Some(Appearance::Light));
    // The page speaks the new language, and so does its tab.
    driven.press_on("language", Part::Word(2));
    assert_eq!(driven.rows_of_page()[0], "Darstellung");
    assert_eq!(driven.workspace.title(), "Einstellungen - Bracefly");
    // The keys have other names in it as well.
    let shortcut = |driven: &Driven| driven.the_page().shortcut(Command::Save).map(str::to_owned);
    assert_eq!(shortcut(&driven).as_deref(), Some("Strg+S"));
    driven.press_on("language", Part::Back);
    assert_eq!(driven.rows_of_page()[0], "Appearance");
    assert_eq!(shortcut(&driven).as_deref(), Some("Ctrl+S"));
    // A word that is chosen already changes nothing.
    let before = saved(&place);
    driven.press_on("color_scheme", Part::Word(1));
    assert_eq!(saved(&place), before);
}

#[test]
fn a_press_on_what_does_nothing_only_chooses_the_setting() {
    let place = folder("page-choose", &[]);
    let mut driven = page(&place, Language::English);
    // On the name and between that and the control.
    driven.press_name("auto_save");
    assert_eq!(driven.setting(), "auto_save");
    driven.press_on("local_history", Part::Itself);
    assert_eq!(driven.setting(), "local_history");
    // On the title, between two cards or right of them it chooses none and gives
    // the page the keys.
    let row = driven.place_of(on("local_history", Part::Itself));
    let beside = [(300.0, 60.0), (600.0, row.y - 20.0), (990.0, 500.0)];
    for (x, y) in beside {
        driven.workspace.keys = Keys::Tree;
        assert!(driven.mouse(PRESS, x, y));
        assert_eq!(driven.workspace.keys, Keys::Text);
        assert_eq!(driven.setting(), "local_history");
        // A second one changes nothing, unless it ends the typing.
        assert!(!driven.mouse(PRESS, x, y));
        driven.press_on("auto_save_delay", Part::Number);
        assert!(driven.typed_number().is_some());
        assert!(driven.mouse(PRESS, x, y));
        assert_eq!(driven.typed_number(), None);
        driven.press_name("local_history");
    }
    // A button that leads nowhere leaves the number.
    assert!(!place.join(FILE).exists());
    driven.others_write(&place, "font_size = 72\n");
    driven.press_on("font_size", Part::More);
    assert_eq!(set(&place), ["font_size = 72"]);
    assert_eq!(driven.setting(), "font_size");
}

#[test]
fn the_shell_shows_by_its_name_also_when_it_is_only_the_first_one() {
    let place = folder("page-shell", &[]);
    let mut driven = page(&place, Language::English);
    assert_eq!(driven.control("shell"), "One");
    driven.press_on("shell", Part::Main);
    driven.typed("tw");
    driven.key(Key::Enter);
    assert_eq!(set(&place), ["shell = \"Two\""]);
    assert_eq!(driven.control("shell"), format!("{BACK} Two"));
    let back = middle(driven.place_of(on("shell", Part::Back)));
    driven.send(&Event::Pointer(Some(back)));
    assert_eq!(driven.about("shell"), "Default: One");
    driven.press_on("shell", Part::Back);
    assert_eq!(driven.control("shell"), "One");
    assert!(set(&place).is_empty());
}

#[test]
fn the_keys_change_the_chosen_setting() {
    let place = folder("page-change", &[]);
    let mut driven = page(&place, Language::English);
    let expect = |driven: &mut Driven, keys: &[Key], shown: &[&str]| {
        for key in keys {
            driven.key(*key);
        }
        assert_eq!(set(&place), shown, "{keys:?}");
    };
    // Left and Right do nothing to the font.
    driven.go("font");
    driven.key(Key::Right);
    let own = &mut driven;
    expect(own, &[Key::Down, Key::Right], &["font_size = 15"]);
    expect(own, &[Key::Left, Key::Left], &["font_size = 13"]);
    expect(own, &[Key::Delete], &[]);
    expect(own, &[Key::Down, Key::Left], &["line_height = 1.4"]);
    expect(own, &[Key::Left, Key::Left], &["line_height = 1.2"]);
    expect(own, &[Key::Backspace], &[]);
    // A switch goes one way with each of them, and Enter turns it over.
    expect(own, &[Key::Down, Key::Left], &[]);
    expect(own, &[Key::Right, Key::Right], &["ligatures = true"]);
    expect(own, &[Key::Left], &[]);
    expect(own, &[Key::Enter], &["ligatures = true"]);
    expect(own, &[Key::Enter], &[]);
    // With words they go no further than the last one, Space and Enter round
    // all of them.
    own.go("color_scheme");
    expect(own, &[Key::Left], &[]);
    expect(own, &[Key::Right], &["color_scheme = \"light\""]);
    expect(own, &[Key::Right, Key::Right], &["color_scheme = \"dark\""]);
    expect(own, &[Key::Left], &["color_scheme = \"light\""]);
    expect(own, &[Key::Enter], &["color_scheme = \"dark\""]);
    expect(own, &[Key::Enter], &[]);
    own.typed(" ");
    assert_eq!(set(&place), ["color_scheme = \"light\""]);
    own.key(Key::Delete);
    own.go("use_tabs");
    own.typed(" ");
    assert_eq!(set(&place), ["use_tabs = true"]);
    own.typed(" ");
    assert!(set(&place).is_empty());
    // A key with Control does nothing.
    let with_control = Event::Key {
        key: Key::Right,
        modifiers: Modifiers {
            control: true,
            ..Modifiers::default()
        },
    };
    own.send(&with_control);
    assert!(set(&place).is_empty());
    // Escape has nothing to end there.
    assert!(!own.key(Key::Escape));
    // A number for words is a search and no change.
    own.typed("1");
    assert!(set(&place).is_empty() && own.typed_number().is_none());
    assert_eq!(own.the_page().find.text(), "1");
}

#[test]
fn a_change_shows_in_every_window() {
    let files = [("one/a.txt", "a\n"), ("two/b.txt", "b\n")];
    let place = folder("page-windows", &files);
    let folders = ["one", "two"].map(|name| place.join(name));
    let [mut one, mut two]: [Driven; 2] = started(&place, None, &folders, Language::English)
        .try_into()
        .ok()
        .expect("two windows");
    for own in [&mut one, &mut two] {
        own.window = Some(Viewport {
            width: 1300,
            ..whole_window()
        });
        own.run(Command::Settings);
        own.show("font_size");
    }
    one.press_on("font_size", Part::More);
    // The other window hears of it.
    let own = two.workspace.id;
    let posted = std::mem::take(&mut one.platform.posted);
    assert!(posted.iter().any(|(window, _)| *window == own));
    for (window, event) in posted {
        if window == own {
            assert!(two.send(&event));
        }
    }
    assert_eq!(two.control("font_size"), format!("{BACK} {LESS} 15 +"));
    assert_eq!(two.the_page().focus, Focus::Sections);
    // Another program changes the file.
    assert!(two.others_write(&place, "font_size = 20\nligatures = true\n"));
    assert_eq!(two.control("font_size"), format!("{BACK} {LESS} 20 +"));
    assert!(two.is_on("ligatures"));
}

#[test]
fn a_file_that_is_no_toml_is_left_alone() {
    let text = "font_size = 15\n";
    let place = folder("page-broken", &[("app/a.txt", "one\n"), (FILE, text)]);
    let mut driven = page(&place, Language::English);
    driven.show("font_size");
    let top = driven.place_of(on("font_size", Part::Itself)).y;
    let broken = "font_size = 20\ncolor_scheme = light\n";
    driven.others_write(&place, broken);
    // The bar tells of it above the page, whose rows are below it.
    let rows = driven.rows_shown();
    let is_told = |row: &String| row.starts_with("settings.toml, line 2: ");
    assert!(rows.iter().any(is_told), "{rows:?}");
    assert!(driven.place_of(on("font_size", Part::Itself)).y > top);
    assert_eq!(driven.control("font_size"), format!("{BACK} {LESS} 15 +"));
    // What was in force stays, and nothing changes from here.
    for (name, part) in [
        ("font_size", Part::More),
        ("color_scheme", Part::Word(2)),
        ("font_size", Part::Back),
    ] {
        driven.press_on(name, part);
        assert_eq!(driven.setting(), name);
        assert_eq!(saved(&place), broken);
        assert_eq!(driven.workspace.style().font_size, 15.0);
        assert_eq!(driven.workspace.style().appearance, None);
    }
    driven.others_write(&place, "font_size = 20\n");
    assert!(!driven.rows_shown().iter().any(is_told));
    driven.press_on("font_size", Part::More);
    assert_eq!(set(&place), ["font_size = 21"]);
}
