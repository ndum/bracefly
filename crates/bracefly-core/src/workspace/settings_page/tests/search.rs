//! The search above the sections, and how the keys go from it to the sections and
//! on to the rows.

use super::*;
use crate::ui::MenuEntry;
use crate::workspace::driven::FILE;

fn found(driven: &mut Driven) -> Vec<String> {
    let rows = driven.rows_of_page();
    assert_eq!(rows[0], "Search results");
    rows[1..].to_vec()
}

#[test]
fn what_is_typed_finds_settings_and_commands() {
    let place = folder("page-find", &[]);
    let mut driven = page(&place, Language::English);
    // The page opens with the keys in the search.
    driven.typed("line height");
    let rows = found(&mut driven);
    assert_eq!(
        rows,
        [
            "1 setting",
            "Editor",
            "Line height",
            "\u{2212} 1.5 +",
            "Multiple of the font size",
        ]
    );
    // No section shows as the chosen one.
    let chosen = window().palette().chosen;
    let marked = |driven: &mut Driven| {
        let sections = Section::ALL.into_iter();
        let is_marked = |section: &Section| {
            let shapes = driven.shapes(Target::Section(*section));
            shapes.iter().any(|quad| quad.color == chosen)
        };
        sections.filter(is_marked).collect::<Vec<_>>()
    };
    assert_eq!(marked(&mut driven), []);
    // What was found works there as in its section.
    driven.press_on("line_height", Part::More);
    assert_eq!(set(&place), ["line_height = 1.6"]);
    assert_eq!(found(&mut driven)[0], "1 setting");
    // Escape leaves the search, and the section shows again.
    driven.key(Key::Escape);
    assert_eq!(marked(&mut driven), [Section::Look]);
    assert_eq!(driven.the_page().focus, Focus::Find);
    assert!(!driven.key(Key::Escape));
    // A key finds its command, and so does the name of a menu entry.
    driven.typed("ctrl+s");
    assert_eq!(
        found(&mut driven),
        ["1 command", "Keyboard Shortcuts", "Save Ctrl S"]
    );
    driven.key(Key::Escape);
    driven.typed("delete history");
    let rows = found(&mut driven);
    assert_eq!(rows[0], "1 setting, 1 command");
    assert_eq!(rows[1..3], ["Files", "Stored versions"]);
    assert_eq!(
        rows.last().map(String::as_str),
        Some("Delete Local History\u{2026} none")
    );
    // More of the word begins at the top again.
    driven.key(Key::Escape);
    driven.typed("e");
    driven.key(Key::PageDown);
    assert!(driven.section().1 > 10);
    driven.typed(" ");
    assert_eq!(driven.section().1, 0);
    driven.key(Key::Escape);
    driven.typed("zzz");
    assert_eq!(found(&mut driven), ["No results"]);
}

/// The name in the file, a word of a choice, the heading and the section find a
/// setting as well, and every word has to be there.
#[test]
fn a_setting_is_found_by_all_that_it_says() {
    let place = folder("page-find-said", &[]);
    let mut driven = page(&place, Language::German);
    let mut settings = |typed: &str| {
        driven.run(Command::Find);
        driven.key(Key::Escape);
        driven.typed(typed);
        let all = SETTINGS
            .iter()
            .map(super::super::super::super::settings::Setting::name);
        let is_there = |name: &&str| {
            let above = driven.above();
            driven.place_in(on(name, Part::Itself), &above).is_some()
        };
        all.filter(is_there).collect::<Vec<_>>()
    };
    assert_eq!(settings("auto_save"), ["auto_save", "auto_save_delay"]);
    assert_eq!(settings("DUNKEL"), ["color_scheme"]);
    assert_eq!(settings("einrückung"), ["tab_width", "use_tabs"]);
    // It stands in a word of the choice alone, and the name in the file has
    // another one for it.
    assert_eq!(settings("deutsch"), ["language"]);
    assert_eq!(settings("terminal shell"), ["shell"]);
    assert_eq!(settings("sprache oberfläche"), ["language"]);
    assert_eq!(settings("sprache schrift"), [""; 0]);
}

#[test]
fn the_keys_go_from_the_search_to_the_rows_and_back() {
    let place = folder("page-find-keys", &[]);
    let mut driven = page(&place, Language::English);
    let focus = |driven: &Driven| driven.the_page().focus;
    let row = |name: &str| Focus::Row(Row::Setting(index_of(name)));
    assert_eq!(focus(&driven), Focus::Find);
    assert!(!driven.with_shift(Key::Tab));
    driven.key(Key::Tab);
    assert_eq!(focus(&driven), Focus::Sections);
    // Up and Down show another section at once.
    driven.key(Key::Down);
    assert_eq!(driven.section(), (Section::Text, 0));
    driven.key(Key::End);
    assert_eq!(driven.section().0, Section::About);
    assert!(!driven.key(Key::Down));
    driven.key(Key::Up);
    // The shortcuts scroll by pages.
    assert_eq!(driven.section().0, Section::Keys);
    assert!(driven.key(Key::PageDown));
    assert!(driven.section().1 > 20);
    driven.key(Key::Home);
    assert_eq!(driven.section(), (Section::Look, 0));
    driven.key(Key::Right);
    assert_eq!(focus(&driven), row("color_scheme"));
    driven.with_shift(Key::Tab);
    assert_eq!(focus(&driven), Focus::Sections);
    driven.key(Key::Enter);
    assert_eq!(focus(&driven), row("color_scheme"));
    driven.key(Key::Up);
    assert_eq!(focus(&driven), Focus::Sections);
    driven.key(Key::Up);
    assert_eq!(focus(&driven), Focus::Find);
    driven.key(Key::Down);
    driven.with_shift(Key::Tab);
    assert_eq!(focus(&driven), Focus::Find);
    // With something in the search they go straight to what it finds.
    driven.typed("size");
    for key in [Key::Enter, Key::Down, Key::Tab] {
        assert!(driven.key(key));
        assert_eq!(focus(&driven), row("interface_font_size"), "{key:?}");
        driven.key(Key::Up);
        assert_eq!(focus(&driven), Focus::Find);
    }
    // A letter goes on with the search from wherever the keys are.
    driven.key(Key::Down);
    driven.typed("x");
    assert_eq!(focus(&driven), Focus::Find);
    assert_eq!(driven.the_page().find.text(), "sizex");
    // So it does from the sections, and a press on one of them ends it.
    driven.press_target(Target::Section(Section::Typing));
    assert_eq!(driven.the_page().find.text(), "");
    assert_eq!(
        (driven.section(), focus(&driven)),
        ((Section::Typing, 0), Focus::Sections)
    );
    driven.typed("tab");
    assert_eq!(driven.the_page().find.text(), "tab");
    assert!(!place.join(FILE).exists());
}

/// The search is a text field like every other one, and Find goes to it.
#[test]
fn the_search_is_a_field_like_every_other_one() {
    let place = folder("page-find-field", &[]);
    let mut driven = page(&place, Language::English);
    let text = |driven: &Driven| driven.the_page().find.text();
    driven.typed("font size");
    driven.key(Key::Home);
    driven.key(Key::Delete);
    assert_eq!(text(&driven), "ont size");
    driven.run(Command::Undo);
    assert_eq!(text(&driven), "font size");
    driven.run(Command::SelectAll);
    driven.run(Command::Copy);
    assert_eq!(driven.platform.clipboard.as_deref(), Some("font size"));
    let with_control = |key: Key| Event::Key {
        key,
        modifiers: Modifiers {
            control: true,
            ..Modifiers::default()
        },
    };
    driven.key(Key::End);
    driven.send(&with_control(Key::Backspace));
    assert_eq!(text(&driven), "font ");
    driven.run(Command::Paste);
    assert_eq!(text(&driven), "font font size");
    // Find selects all of it, also from the rows.
    driven.key(Key::Down);
    assert_ne!(driven.the_page().focus, Focus::Find);
    assert!(driven.run(Command::Find));
    assert_eq!(driven.the_page().focus, Focus::Find);
    driven.typed("wrap");
    assert_eq!(text(&driven), "wrap");
    // A press puts the caret between two letters.
    let area = driven.place_of(Target::Find);
    let first = area.x + 9.0 + 17.0 + 7.0;
    driven.click(first + 9.0, area.y + area.height / 2.0);
    driven.typed("_");
    assert_eq!(text(&driven), "w_rap");
    // The pointer is that of a text there and nowhere else beside the rows.
    let shape = |driven: &mut Driven, target: Target| {
        let (x, y) = middle(driven.place_of(target));
        driven.workspace.pointer_shape(x, y, &whole_window())
    };
    use crate::ui::PointerShape;
    assert_eq!(shape(&mut driven, Target::Find), PointerShape::Text);
    let section = Target::Section(Section::Look);
    assert_eq!(shape(&mut driven, section), PointerShape::Arrow);
}

/// The secondary button gives it the keys and the menu of a text.
#[test]
fn the_search_has_the_menu_of_a_text() {
    let place = folder("page-find-menu", &[]);
    let mut driven = page(&place, Language::English);
    driven.press_name("color_scheme");
    let commands = |driven: &mut Driven| {
        let (entries, _) = driven.platform.menus.pop().expect("a menu");
        let commands = entries.into_iter().filter_map(|entry| match entry {
            MenuEntry::Command { command, .. } => Some(command),
            _ => None,
        });
        commands.collect::<Vec<_>>()
    };
    let (x, y) = middle(driven.place_of(Target::Find));
    driven.send(&Event::ContextMenu(Some((x, y))));
    assert!(commands(&mut driven).contains(&Command::Paste));
    assert_eq!(driven.the_page().focus, Focus::Find);
    assert!(driven.workspace.can_run(Command::Paste));
    // Beside it there is the menu of the window.
    let section = middle(driven.place_of(Target::Section(Section::Keys)));
    driven.send(&Event::ContextMenu(Some(section)));
    assert!(!commands(&mut driven).contains(&Command::Paste));
    driven.press_name("color_scheme");
    assert!(!driven.workspace.can_run(Command::Paste));
}

/// The button of the local history asks as the command does.
#[test]
fn a_row_can_have_a_button_that_runs_a_command() {
    let place = folder("page-find-button", &[]);
    let mut driven = page(&place, Language::English);
    driven.platform.cancels = true;
    let button = Row::Command(Command::DeleteHistory);
    driven.press_target(Target::Section(Section::Saving));
    driven.press_target(Target::Row(button, Part::Main));
    assert_eq!(std::mem::take(&mut driven.platform.questions).len(), 1);
    assert_eq!(driven.the_page().focus, Focus::Row(button));
    // Enter and Space press it, too, and the keys of a value do nothing.
    driven.key(Key::Enter);
    driven.typed(" ");
    assert_eq!(std::mem::take(&mut driven.platform.questions).len(), 2);
    for key in [Key::Left, Key::Right, Key::Delete] {
        assert!(!driven.key(key));
    }
    assert!(driven.platform.questions.is_empty());
    // The row beside its button only chooses it.
    driven.press_name("auto_save");
    let area = driven.place_of(Target::Row(button, Part::Itself));
    driven.click(area.x + 20.0, area.y + 20.0);
    assert_eq!(driven.the_page().focus, Focus::Row(button));
    assert!(driven.platform.questions.is_empty());
}
