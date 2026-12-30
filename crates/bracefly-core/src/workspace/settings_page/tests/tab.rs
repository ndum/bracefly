//! The tab with the page: one for each window, which the session does not keep,
//! and which everything that works on a text leaves alone.

use super::*;
use crate::commands::PALETTE;
use crate::testing::{Random, turn};
use crate::ui::{MenuEntry, MouseAction};
use crate::workspace::Keys;
use crate::workspace::driven::{FILE, started};

/// A window with the folder `app`, whose files `a.txt` and `b.txt` are open,
/// and the page after them.
fn after_two(test: &str) -> (Place, Driven) {
    let files = [("app/a.txt", "one\n"), ("app/b.txt", "two\n")];
    let place = folder(&format!("page-tab-{test}"), &files);
    let session = Some(place.join("session.toml"));
    let mut windows = started(&place, session, &[place.join("app")], Language::English);
    let mut driven = windows.pop().expect("a window");
    driven.window = Some(whole_window());
    driven.open(&place, "app/a.txt");
    driven.open(&place, "app/b.txt");
    driven.run(Command::Settings);
    (place, driven)
}

/// A point on the tab `index`.
fn on_tab(driven: &Driven, index: usize) -> (f32, f32) {
    let mut points = (0..250_u8).map(|step| (f32::from(step) * 4.0, 10.0));
    let is_on = |(x, y): &(f32, f32)| driven.workspace.tab_at(*x, *y, &window()) == Some(index);
    points.find(is_on).expect("the tab")
}

/// The names on the tabs.
fn tabs(driven: &Driven) -> Vec<String> {
    let count = driven.workspace.tabs.len();
    (0..count)
        .map(|index| driven.workspace.label(index))
        .collect()
}

#[test]
fn a_window_has_one_page() {
    let (_place, mut driven) = after_two("one");
    assert_eq!(tabs(&driven), ["a.txt", "b.txt", "Settings"]);
    assert_eq!(driven.workspace.tabs.active_index(), 2);
    driven.go("font_size");
    driven.run(Command::NextTab);
    assert_eq!(driven.workspace.tabs.active_index(), 0);
    // The command goes back to it, as it was, from the tree as well.
    driven.workspace.keys = Keys::Tree;
    assert!(driven.run(Command::Settings));
    assert_eq!(tabs(&driven), ["a.txt", "b.txt", "Settings"]);
    let active = driven.workspace.tabs.active_index();
    assert_eq!((active, driven.setting()), (2, "font_size"));
    driven.key(Key::Down);
    assert_eq!(driven.setting(), "line_height");
    // It opens after the active tab and has the keys.
    driven.run(Command::CloseTab);
    assert_eq!(tabs(&driven), ["a.txt", "b.txt"]);
    driven.workspace.choose_tab(0);
    driven.workspace.keys = Keys::Tree;
    driven.run(Command::Settings);
    assert_eq!(tabs(&driven), ["a.txt", "Settings", "b.txt"]);
    assert_eq!(driven.workspace.keys, Keys::Text);
    // A press beside it gives the keys to the tree and back.
    driven.workspace.keys = Keys::Tree;
    driven.key(Key::Down);
    assert_eq!(driven.the_page().focus, Focus::Find);
    driven.press_name("auto_save");
    assert_eq!(driven.workspace.keys, Keys::Text);
    assert_eq!(driven.setting(), "auto_save");
}

#[test]
fn the_session_and_the_lists_of_files_leave_it_out() {
    let (place, mut driven) = after_two("session");
    driven.run(Command::Quit);
    let start = || {
        let session = Some(place.join("session.toml"));
        let mut windows = started(&place, session, &[], Language::English);
        windows.pop().expect("a window")
    };
    let mut again = start();
    assert_eq!(tabs(&again), ["a.txt", "b.txt"]);
    // The file used before the page is the active one.
    assert_eq!(again.workspace.tabs.active_index(), 1);
    again.workspace.choose_tab(0);
    again.run(Command::Settings);
    again.run(Command::Quit);
    let mut again = start();
    assert_eq!(again.workspace.tabs.active_index(), 0);
    // Closed, it is no file to open again, and nothing asks.
    again.run(Command::Settings);
    again.run(Command::CloseTab);
    assert!(again.platform.asked.is_empty());
    again.run(Command::ReopenClosedTab);
    assert_eq!(tabs(&again), ["a.txt", "b.txt"]);
    again.run(Command::Settings);
    again.run(Command::RecentFiles);
    assert!(!again.names().iter().any(|name| name.contains("Settings")));
}

#[test]
fn it_is_no_place_to_go_back_to() {
    let (_place, mut driven) = after_two("back");
    driven.workspace.choose_tab(0);
    driven.run(Command::NextTab);
    driven.run(Command::Settings);
    // From the page Back goes to the text before it, and on from there.
    driven.run(Command::Back);
    assert_eq!(driven.selected().0, "b.txt");
    driven.run(Command::Back);
    assert_eq!(driven.selected().0, "a.txt");
    driven.run(Command::Forward);
    assert_eq!(driven.selected().0, "b.txt");
    assert!(!driven.run(Command::Forward));
    // Switch Tabs goes there, as to any other tab.
    driven.run(Command::Settings);
    driven.workspace.choose_tab(0);
    driven.run(Command::SwitchTab);
    assert!(driven.workspace.page().is_some());
}

#[test]
fn no_command_of_a_text_does_anything_there() {
    for entry in PALETTE {
        let (_place, mut driven) = after_two("commands");
        driven.platform.save_as = Some(_place.join("app/c.txt"));
        driven.platform.open = Some(_place.join("app/a.txt"));
        driven.platform.clipboard = Some("12".into());
        driven.platform.cancels = true;
        let command = entry.command;
        driven.run(command);
        driven.typed("x");
        // Whatever it opened, the document of the page stays empty.
        for tab in driven.workspace.tabs.iter() {
            if tab.page.is_some() {
                let doc = tab.doc();
                assert!(doc.view.text.to_string().is_empty(), "{command:?}");
                assert!(!doc.view.modified && doc.view.path.is_none(), "{command:?}");
            }
        }
        assert!(!_place.join("app/c.txt").exists(), "{command:?}");
        assert!(driven.platform.asked.is_empty(), "{command:?}");
        // Without Git on the computer there can be no repository.
        let is_about_git = command == Command::CreateRepository;
        assert!(driven.errors().is_empty() || is_about_git, "{command:?}");
        driven.workspace.frame(&whole_window());
    }
    let (_place, mut driven) = after_two("nothing");
    for command in [
        Command::Undo,
        Command::Paste,
        Command::Save,
        Command::SaveAs,
        Command::Replace,
        Command::GoToLine,
        Command::ChangeLanguage,
        Command::ChangeEncoding,
        Command::ChangeIndentation,
        Command::ChangeLineEnding,
        Command::ToggleWrapping,
        Command::DuplicateLine,
        Command::CommentLine,
    ] {
        driven.run(command);
        assert!(driven.workspace.page().is_some(), "{command:?}");
        assert!(driven.is_closed(), "{command:?}");
        assert!(driven.workspace.tabs[2].bar.is_none(), "{command:?}");
    }
    assert!(driven.platform.suggested.is_empty());
}

#[test]
fn it_has_the_menu_of_the_window() {
    let (_place, mut driven) = after_two("menu");
    let last = |driven: &mut Driven| {
        let (entries, _) = driven.platform.menus.pop().expect("a menu");
        match entries.last() {
            Some(MenuEntry::Command { command, .. }) => *command,
            other => panic!("{other:?}"),
        }
    };
    driven.send(&Event::ContextMenu(Some((600.0, 300.0))));
    assert_eq!(last(&mut driven), Command::Settings);
    driven.send(&Event::ContextMenu(None));
    assert_eq!(last(&mut driven), Command::Settings);
    // Its tab has that of every tab, but shows on one side alone.
    let tab = on_tab(&driven, 2);
    driven.send(&Event::ContextMenu(Some(tab)));
    assert_eq!(last(&mut driven), Command::MoveTab);
}

#[test]
fn closing_the_window_asks_nothing_about_it() {
    let (_place, mut driven) = after_two("closing");
    let Driven {
        workspace,
        platform,
        ..
    } = &mut driven;
    assert!(workspace.close_requested(platform));
    assert!(platform.asked.is_empty());
}

#[test]
fn the_middle_button_closes_its_tab() {
    let (_place, mut driven) = after_two("middle");
    let (x, y) = on_tab(&driven, 2);
    driven.send(&Event::MiddlePress { x, y });
    assert_eq!(tabs(&driven), ["a.txt", "b.txt"]);
}

#[test]
fn a_file_opens_beside_it() {
    let place = folder("page-tab-beside", &[("app/a.txt", "one\n")]);
    let mut driven = page(&place, Language::English);
    driven.send(&Event::OpenPaths {
        paths: vec![place.join("app/a.txt")],
        wait: None,
        routed: false,
    });
    assert_eq!(tabs(&driven), ["Settings", "a.txt"]);
    driven.run(Command::PreviousTab);
    driven.run(Command::NewFile);
    assert_eq!(driven.workspace.tabs.len(), 3);
    driven.run(Command::Settings);
    driven.run(Command::CloseOtherTabs);
    assert_eq!(tabs(&driven), ["Settings"]);
}

/// Random events on the page: one that changes what shows says so, and the
/// file always holds settings that count.
fn walk(seed: u64) {
    const COMMANDS: &[Command] = &[
        Command::Settings,
        Command::SelectAll,
        Command::Undo,
        Command::Cut,
        Command::Paste,
        Command::NextTab,
        Command::ToggleFileTree,
        Command::CommandPalette,
        Command::ScrollPageDown,
        Command::ScrollToStart,
        Command::LargerFont,
        Command::NewFile,
        Command::Find,
    ];
    const KEYS: &[Key] = &[
        Key::Enter,
        Key::Tab,
        Key::Down,
        Key::Up,
        Key::Escape,
        Key::Left,
        Key::Right,
        Key::Home,
        Key::End,
        Key::PageDown,
        Key::PageUp,
        Key::Delete,
        Key::Backspace,
    ];
    let mut random = Random(seed);
    let (place, mut driven) = after_two(&format!("walk-{seed}"));
    driven.platform.fonts = Some(|| vec!["Consolas".into(), "Cascadia Mono".into()]);
    for _ in 0..700 {
        #[expect(clippy::cast_precision_loss, reason = "a point of a window")]
        let (x, y) = (random.below(1000) as f32, random.below(824) as f32);
        let event = match random.below(12) {
            0 => Event::Command(random.pick(COMMANDS)),
            1 => Event::Command(Command::Settings),
            2 | 3 => Event::Text(random.pick(&["1", "2", "5", ".", ",", " ", "s"]).to_owned()),
            4..=6 => Event::Key {
                key: random.pick(KEYS),
                modifiers: Modifiers {
                    alt: random.below(9) == 0,
                    shift: random.below(4) == 0,
                    control: random.below(9) == 0,
                },
            },
            7..=9 => Event::Mouse {
                action: random.pick(&[
                    MouseAction::Press { clicks: 1 },
                    MouseAction::Press { clicks: 1 },
                    MouseAction::Press { clicks: 2 },
                    MouseAction::Drag,
                    MouseAction::Release,
                ]),
                x: 200.0 + 0.8 * x,
                y,
                modifiers: Modifiers::default(),
            },
            10 => turn(random.pick(&[-2.0, 3.0]), x, y),
            _ => Event::Pointer(Some((x, y))),
        };
        driven.send_seeing(&event);
        let active = driven.workspace.active_path();
        if active.is_some_and(|path| path.ends_with(FILE)) {
            // A button opened the file itself, and nothing is to be typed there.
            driven.run(Command::CloseTab);
        }
        if let Ok(text) = std::fs::read_to_string(place.join(FILE)) {
            let (_, problems) = crate::settings::Settings::read(&text).expect("TOML");
            assert_eq!(problems, [], "{text}");
        }
    }
}

#[test]
fn what_changes_on_the_page_is_drawn() {
    // Each of them draws thousands of pictures, so they go side by side.
    std::thread::scope(|scope| {
        for seed in 1..=4_u64 {
            scope.spawn(move || walk(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15)));
        }
    });
}
