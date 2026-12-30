//! The search of the keyboard shortcuts: its field, the button that waits for the
//! keys of one, and what both find.

use super::*;
use crate::access::{Part as Told, Role};
use crate::testing::turn;
use crate::workspace::describing_tests::described;

/// The page with the shortcuts.
fn keys_page(name: &str, language: Language) -> (Place, Driven) {
    let place = folder(name, &[("a.txt", "one\n")]);
    let mut driven = page(&place, language);
    driven.press_target(Target::Section(Section::Keys));
    (place, driven)
}

const FIELD: Target = Target::Row(Row::Shortcut, Part::Itself);
const BUTTON: Target = Target::Row(Row::Press, Part::Main);

impl Driven {
    /// What the page says below its title, what stands in the field and on the button,
    /// and the headings and commands below them.
    fn found(&mut self) -> (String, String, Vec<String>) {
        let rows = self.rows_of_page();
        (rows[1].clone(), rows[2].clone(), rows[3..].to_vec())
    }

    /// The keys `keys` go down, which run `command` otherwise.
    fn press_keys(&mut self, keys: &str, command: Option<Command>) -> bool {
        let keys = keys.to_owned();
        self.send(&Event::Pressed { keys, command })
    }

    fn waits(&self) -> bool {
        self.workspace.waits_for_keys()
    }

    fn text_of_field(&self) -> String {
        self.the_page().shortcuts.find.text()
    }
}

#[test]
fn a_field_finds_the_shortcuts_by_words_and_by_keys() {
    let (_place, mut driven) = keys_page("page-keys-find", Language::English);
    let hint = "Search by command or shortcut Press Shortcut";
    let (about, field, all) = driven.found();
    assert_eq!(
        (about.as_str(), field.as_str()),
        ("Based on the JetBrains keymap", hint)
    );
    assert_eq!(all[0], "File");
    driven.press_target(FIELD);
    assert_eq!(driven.the_page().focus, Focus::Row(Row::Shortcut));
    driven.typed("save");
    assert_eq!(
        driven.found(),
        (
            "2 commands".to_owned(),
            "save Press Shortcut".to_owned(),
            ["File", "Save Ctrl S", "Save As\u{2026} none"]
                .map(str::to_owned)
                .to_vec()
        )
    );
    // The name of a menu finds all that it has.
    driven.run(Command::SelectAll);
    driven.typed("terminal clear");
    assert_eq!(driven.found().2, ["Terminal", "Clear Terminal none"]);
    // The keys have their names in both languages, whatever the page speaks.
    for typed in ["ctrl+s", "strg s", "Steuerung-S"] {
        driven.run(Command::SelectAll);
        driven.typed(typed);
        assert_eq!(driven.found().0, "1 command", "{typed}");
        assert_eq!(driven.found().2, ["File", "Save Ctrl S"], "{typed}");
    }
    driven.run(Command::SelectAll);
    driven.typed("alt");
    assert_eq!(
        driven.found().2,
        ["Find", "Match Case Alt C", "View", "Toggle File Tree Alt 1"]
    );
    driven.typed("x");
    assert_eq!(driven.found().0, "No results");
    assert_eq!(driven.found().2, [""; 0]);
    // Escape empties the field, which keeps the keys.
    assert!(driven.key(Key::Escape));
    assert_eq!(driven.found().1, hint);
    assert_eq!(driven.the_page().focus, Focus::Row(Row::Shortcut));
    assert!(!driven.key(Key::Escape));
    // Another section forgets what was searched.
    driven.typed("save");
    driven.press_target(Target::Section(Section::Look));
    driven.press_target(Target::Section(Section::Keys));
    assert_eq!(driven.found().1, hint);
}

#[test]
fn the_button_waits_for_the_keys_of_a_shortcut() {
    let (_place, mut driven) = keys_page("page-keys-press", Language::English);
    assert!(!driven.waits());
    // Nobody asked for keys.
    assert!(!driven.press_keys("Ctrl+S", Some(Command::Save)));
    driven.press_target(BUTTON);
    assert!(driven.waits());
    let (about, field, all) = driven.found();
    assert_eq!(about, "Press the shortcut to look up. Esc cancels.");
    assert_eq!(field, "Press a shortcut\u{2026} Cancel");
    assert_eq!(all[0], "File");
    // The command is found and does not run.
    let count = driven.workspace.tabs.len();
    assert!(driven.press_keys("Ctrl+N", Some(Command::NewFile)));
    assert_eq!(driven.workspace.tabs.len(), count);
    assert!(!driven.waits());
    assert_eq!(
        driven.found(),
        (
            "1 command".to_owned(),
            "Ctrl+N Press Shortcut".to_owned(),
            ["File", "New File none"].map(str::to_owned).to_vec()
        )
    );
    // The next letter takes the place of the keys, and words are searched again.
    driven.typed("s");
    assert_eq!(driven.text_of_field(), "s");
    assert!(
        driven
            .found()
            .2
            .contains(&"Save As\u{2026} none".to_owned())
    );
    // Keys alone find what has them, and the words in the names do not count.
    driven.press_target(BUTTON);
    assert_eq!(driven.text_of_field(), "");
    driven.press_keys("Ctrl+S", None);
    assert_eq!(driven.found().2, ["File", "Save Ctrl S"]);
    driven.press_target(BUTTON);
    driven.press_keys("S", None);
    assert_eq!(driven.found().0, "No command has this shortcut");
    assert_eq!(driven.found().2, [""; 0]);
    // The list has one of the two directions.
    driven.press_target(BUTTON);
    driven.press_keys("Ctrl+Shift+Tab", Some(Command::SwitchTabBack));
    assert_eq!(driven.found().2.len(), 2);
}

#[test]
fn the_waiting_ends_with_whatever_else_the_user_does() {
    let (place, mut driven) = keys_page("page-keys-cancel", Language::German);
    let begin = |driven: &mut Driven| {
        assert!(!driven.waits());
        driven.press_target(BUTTON);
        assert!(driven.waits());
    };
    begin(&mut driven);
    assert_eq!(driven.found().1, "Tastenkürzel drücken \u{2026} Abbrechen");
    // The button itself, and Escape, which does nothing else.
    driven.press_target(BUTTON);
    begin(&mut driven);
    assert!(driven.key(Key::Escape));
    assert_eq!(driven.the_page().focus, Focus::Row(Row::Shortcut));
    assert_eq!(
        driven.found().1,
        "Befehl oder Tastenkürzel suchen Tastenkürzel drücken"
    );
    // A press on the field, on a section and beside the page.
    begin(&mut driven);
    driven.press_target(FIELD);
    begin(&mut driven);
    driven.press_target(Target::Section(Section::Look));
    assert!(!driven.waits());
    driven.press_target(Target::Section(Section::Keys));
    begin(&mut driven);
    driven.click(500.0, 5.0);
    // Typing goes into the field.
    begin(&mut driven);
    driven.typed("neu");
    assert_eq!(
        (driven.waits(), driven.text_of_field()),
        (false, "neu".to_owned())
    );
    // The wheel lets it go on, and so does the release of the button.
    begin(&mut driven);
    driven.send(&turn(5.0, 600.0, 200.0));
    assert!(driven.waits());
    driven.send(&Event::Focus(false));
    // A command runs, and what waited on another tab does so no more.
    begin(&mut driven);
    driven.send(&Event::OpenPaths {
        paths: vec![place.0.join("a.txt")],
        wait: None,
        routed: true,
    });
    assert!(driven.workspace.page().is_none());
    driven.run(Command::Settings);
    begin(&mut driven);
    driven.run(Command::QuickOpen);
    assert!(!driven.waits());
    assert!(driven.workspace.chooser.is_some());
    driven.key(Key::Escape);
    assert!(!driven.waits());
}

#[test]
fn the_keys_reach_the_field_and_the_button() {
    let (_place, mut driven) = keys_page("page-keys-way", Language::English);
    let focus = |driven: &Driven| driven.the_page().focus;
    assert_eq!(focus(&driven), Focus::Sections);
    driven.key(Key::Tab);
    assert_eq!(focus(&driven), Focus::Row(Row::Shortcut));
    driven.key(Key::Tab);
    assert_eq!(focus(&driven), Focus::Row(Row::Press));
    // What lies below can be read with the keys that go by pages.
    driven.window = Some(Viewport {
        height: 500,
        ..whole_window()
    });
    driven.drawn();
    assert!(driven.key(Key::PageDown));
    assert!(driven.section().1 > 10);
    assert_eq!(focus(&driven), Focus::Row(Row::Press));
    // Enter waits, for the keys as well as for the mouse.
    assert!(driven.key(Key::Enter));
    assert!(driven.waits());
    assert_eq!(
        (driven.section().1, focus(&driven)),
        (0, Focus::Row(Row::Shortcut))
    );
    driven.press_keys("Alt+1", Some(Command::ToggleFileTree));
    assert_eq!(driven.found().0, "1 command");
    driven.key(Key::Escape);
    driven.with_shift(Key::Tab);
    assert_eq!(focus(&driven), Focus::Sections);
    // What is typed there goes into the field, too.
    driven.typed("sa");
    driven.typed("ve");
    assert_eq!(
        (focus(&driven), driven.text_of_field()),
        (Focus::Row(Row::Shortcut), "save".to_owned())
    );
    // Find goes to the field first and then to the search above the sections.
    driven.key(Key::Down);
    driven.run(Command::Find);
    assert_eq!(focus(&driven), Focus::Row(Row::Shortcut));
    driven.typed("undo");
    assert_eq!(driven.text_of_field(), "undo");
    driven.run(Command::Find);
    assert_eq!(focus(&driven), Focus::Find);
    driven.typed("strg s");
    let rows = driven.rows_of_page();
    assert_eq!(rows[..2], ["Search results", "1 command"]);
    // The field is one like every other.
    driven.key(Key::Escape);
    driven.run(Command::Find);
    assert_eq!(focus(&driven), Focus::Row(Row::Shortcut));
    driven.run(Command::SelectAll);
    driven.run(Command::Copy);
    assert_eq!(driven.platform.clipboard.as_deref(), Some("undo"));
    assert!(driven.workspace.can_run(Command::Paste));
}

#[test]
fn a_narrow_page_has_the_button_below_the_field() {
    let (_place, mut driven) = keys_page("page-keys-narrow", Language::German);
    let (field, button) = (driven.place_of(FIELD), driven.place_of(BUTTON));
    assert_eq!((field.y, field.height), (button.y, button.height));
    assert!(field.x + field.width < button.x);
    // The field keeps its place while the button says something shorter.
    driven.press_target(BUTTON);
    assert_eq!(
        (driven.place_of(FIELD), driven.place_of(BUTTON)),
        (field, button)
    );
    driven.window = Some(Viewport {
        width: 400,
        ..whole_window()
    });
    let (field, button) = (driven.place_of(FIELD), driven.place_of(BUTTON));
    assert!(field.y + field.height < button.y);
    assert_eq!(field.x, button.x);
}

#[test]
fn a_screen_reader_hears_of_the_field_the_button_and_what_was_found() {
    let (_place, mut driven) = keys_page("page-keys-told", Language::English);
    let told = |driven: &mut Driven| {
        let window = described(&mut driven.workspace, &whole_window());
        let parts = window.nodes().iter().map(|node| node.part.clone());
        parts.collect::<Vec<Told>>()
    };
    let has = |parts: &[Told], role: Role, name: &str| {
        parts
            .iter()
            .any(|part| part.role == role && part.name == name)
    };
    let live = |parts: &[Told]| {
        let mut live = parts.iter().filter(|part| part.state.is_live);
        live.next().map(|part| part.name.clone())
    };
    let parts = told(&mut driven);
    assert!(has(&parts, Role::Button, "Press Shortcut"));
    assert!(has(&parts, Role::Field, "Search by command or shortcut"));
    assert_eq!(live(&parts), None);
    driven.press_target(BUTTON);
    let parts = told(&mut driven);
    assert!(has(&parts, Role::Button, "Cancel"));
    let keys = parts.iter().find(|part| part.state.has_keys);
    assert_eq!(
        keys.map(|part| part.name.as_str()),
        Some("Press a shortcut\u{2026}")
    );
    assert_eq!(
        live(&parts).as_deref(),
        Some("Press the shortcut to look up. Esc cancels.")
    );
    driven.press_keys("Ctrl+S", Some(Command::Save));
    assert_eq!(live(&told(&mut driven)).as_deref(), Some("1 command"));
}
