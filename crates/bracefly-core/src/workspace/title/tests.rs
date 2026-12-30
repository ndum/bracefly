//! The title bar: its menus, what lies where in it, and what it shows.

use super::*;
use crate::commands::PALETTE;
use crate::frame::{Chrome, Glyph};
use crate::testing::Place;
use crate::ui::{App, Language, Modifiers};
use crate::workspace::driven::{Driven, PRESS, folder, three_files, whole_window};

/// A window of 1000 by 824 pixels on Windows, whose bar is 42 pixels high.
fn window() -> Viewport {
    Viewport {
        chrome: Chrome::islands(1.0, 42.0),
        is_maximized: Some(false),
        ..whole_window()
    }
}

/// What the bar says from the left to the right, with where each word begins.
fn words(frame: &Frame) -> Vec<(String, f32)> {
    let mut glyphs: Vec<&Glyph> = frame
        .glyphs
        .iter()
        .filter(|glyph| glyph.baseline < 42.0)
        .collect();
    glyphs.sort_by(|one, other| one.x.total_cmp(&other.x));
    let mut words: Vec<(String, f32)> = Vec::new();
    let mut end = f32::MIN;
    for glyph in glyphs {
        // The words of a name stand a cell apart, the names further.
        if glyph.x > end + 12.0 {
            words.push((String::new(), glyph.x));
        } else if glyph.x > end + 1.0 {
            words.last_mut().expect("a word").0.push(' ');
        }
        words.last_mut().expect("a word").0.push(glyph.character);
        end = glyph.x + 8.0;
    }
    words
}

fn names(frame: &Frame) -> Vec<String> {
    words(frame).into_iter().map(|(name, _)| name).collect()
}

fn click(driven: &mut Driven, x: f32, y: f32, window: &Viewport) -> bool {
    let event = |action| Event::Mouse {
        action,
        x,
        y,
        modifiers: Modifiers::default(),
    };
    let changed = driven.send_in(&event(PRESS), window);
    driven.send_in(&event(MouseAction::Release), window);
    changed
}

/// The commands of the menus together.
fn all() -> Vec<Command> {
    let groups = MENUS.iter().flat_map(|Menu(_, _, groups)| groups.iter());
    groups.flat_map(|group| group.iter().copied()).collect()
}

#[test]
fn every_command_with_a_name_stands_in_one_menu() {
    let all = all();
    for (index, command) in all.iter().enumerate() {
        assert!(!all[..index].contains(command), "{command:?} twice");
        for language in [Language::English, Language::German] {
            assert!(commands::name(*command, language).is_some(), "{command:?}");
        }
    }
    let missing: Vec<Command> = PALETTE
        .iter()
        .map(|entry| entry.command)
        .filter(|command| !all.contains(command))
        .collect();
    assert_eq!(missing, []);
}

#[test]
fn the_bar_has_the_menus_the_folder_and_the_buttons() {
    let place = three_files("title-bar");
    let mut driven = Driven::new(&place);
    driven.workspace.has_focus = true;
    let wide = Viewport {
        width: 1400,
        ..window()
    };
    let frame = driven.workspace.frame(&wide);
    let folder = place.0.file_name().expect("a name").to_string_lossy();
    let caption = format!("{folder} \u{B7} Bracefly");
    let names = names(&frame);
    let menus = [
        "File", "Edit", "Find", "View", "Go", "Run", "Git", "Terminal", "Help",
    ];
    assert_eq!(
        (&names[..9], &names[9..]),
        (&menus.map(str::to_owned)[..], &[caption][..])
    );
    let icons: Vec<Icon> = frame
        .icons
        .iter()
        .filter(|mark| mark.y < 42.0)
        .map(|mark| mark.icon)
        .collect();
    let buttons = [Icon::CloseWindow, Icon::Maximize, Icon::Minimize];
    assert_eq!((icons[0], &icons[1..]), (Icon::Logo, &buttons[..]));
    // A window that fills the screen has the button for its other size.
    let large = Viewport {
        is_maximized: Some(true),
        ..window()
    };
    let frame = driven.workspace.frame(&large);
    assert!(frame.icons.iter().any(|mark| mark.icon == Icon::Restore));
    // Without a folder the file stands there, and without one the name alone.
    let mut other = Driven::of(Workspace::new());
    let frame = other.workspace.frame(&window());
    assert_eq!(super::tests::names(&frame)[9..], ["Bracefly"]);
    other.open(&place, "readme.md");
    let frame = other.workspace.frame(&wide);
    let (caption, left) = words(&frame).pop().expect("the caption");
    assert_eq!(caption, "readme.md \u{B7} Bracefly");
    // It has the middle of the window.
    assert!((left + 20.0 * 4.0 - 700.0).abs() <= 1.0, "{left}");
    // Where the system draws the bar there is nothing of it.
    let frame = driven.workspace.frame(&whole_window());
    assert!(frame.icons.iter().all(|mark| mark.icon != Icon::Logo));
}

#[test]
fn the_system_learns_what_lies_where() {
    let place = three_files("title-parts");
    let driven = Driven::new(&place);
    let part = |x: f32, y: f32| driven.workspace.title_part(x, y, &window());
    for (x, y, expected) in [
        (20.0, 20.0, Some(TitlePart::Empty)),
        (60.0, 20.0, Some(TitlePart::Menu)),
        (500.0, 20.0, Some(TitlePart::Empty)),
        (880.0, 20.0, Some(TitlePart::Minimize)),
        (930.0, 20.0, Some(TitlePart::Maximize)),
        (999.0, 0.0, Some(TitlePart::Close)),
        (999.0, 41.0, Some(TitlePart::Close)),
        (500.0, 42.0, None),
        (20.0, 400.0, None),
    ] {
        assert_eq!(part(x, y), expected, "{x} {y}");
    }
    // Without a bar of the editor's own nothing is in it.
    assert_eq!(
        driven.workspace.title_part(60.0, 5.0, &whole_window()),
        None
    );
}

#[test]
fn a_press_on_a_name_opens_that_menu_below_it() {
    let place = three_files("title-press");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    let window = window();
    let frame = driven.workspace.frame(&window);
    for (index, (name, x)) in words(&frame).into_iter().take(9).enumerate() {
        assert!(click(&mut driven, x + 2.0, 20.0, &window));
        let (menus, first, by_key) = driven.platform.bar_menus.take().expect("the menus");
        assert_eq!((menus.len(), first, by_key), (9, index, false), "{name}");
        // The place is that in the window, around the name.
        let area = menus[index].area;
        assert!(area.x < x && area.x + area.width > x + 16.0, "{name}");
        assert!(area.y > 0.0 && area.y + area.height < 42.0);
        // The name is marked while the menu is open, wherever the pointer is.
        driven.send_in(&Event::Pointer(None), &window);
        let grounds = |frame: &Frame| {
            let marked = |quad: &&Quad| quad.rect == area;
            frame.quads.iter().filter(marked).count()
        };
        assert_eq!(grounds(&driven.workspace.frame(&window)), 0);
        assert!(driven.send_in(&Event::MenuOpen(Some(index)), &window));
        assert_eq!(grounds(&driven.workspace.frame(&window)), 1);
        assert!(driven.send_in(&Event::MenuOpen(None), &window));
        assert_eq!(grounds(&driven.workspace.frame(&window)), 0);
    }
    // Beside the names a press is for the system, and nothing opens.
    let (_, last) = words(&frame).swap_remove(8);
    assert!(!click(&mut driven, last + 48.0, 20.0, &window));
    assert!(driven.platform.bar_menus.is_none());
    // The key opens the first one, and an open box closes for it.
    driven.send_in(&Event::Command(Command::CommandPalette), &window);
    driven.send_in(&Event::MenuKey, &window);
    let (_, first, by_key) = driven.platform.bar_menus.take().expect("the menus");
    assert_eq!((first, by_key), (0, true));
    assert!(driven.workspace.chooser.is_none());
}

#[test]
fn a_command_that_can_do_nothing_is_dimmed() {
    let dimmed = |driven: &Driven| -> Vec<Command> {
        let entries = driven.workspace.entries(&all());
        let entries = entries.into_iter().filter_map(|entry| match entry {
            MenuEntry::Command {
                command,
                can_run: false,
                ..
            } => Some(command),
            _ => None,
        });
        entries.collect()
    };
    // In a window without anything there is a little to do.
    let empty = Driven::of(Workspace::new());
    let dimmed_there = dimmed(&empty);
    for command in [
        Command::Save,
        Command::Undo,
        Command::Paste,
        Command::Find,
        Command::CloseTab,
        Command::CloseFolder,
        Command::ToggleFileTree,
        Command::NextTab,
        Command::ReopenClosedTab,
        Command::Rename,
        Command::OpenInTerminal,
        Command::CloseTerminal,
    ] {
        assert!(dimmed_there.contains(&command), "{command:?}");
    }
    for command in [
        Command::NewFile,
        Command::Open,
        Command::Settings,
        Command::Quit,
        Command::CommandPalette,
        Command::About,
        Command::NewTerminal,
        Command::ToggleTerminal,
    ] {
        assert!(!dimmed_there.contains(&command), "{command:?}");
    }
    // One tab can close, and there is none to go to or to close beside it.
    let place = three_files("title-dimmed");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    let with_one = dimmed(&driven);
    for command in [
        Command::NextTab,
        Command::PreviousTab,
        Command::SwitchTab,
        Command::CloseOtherTabs,
    ] {
        assert!(with_one.contains(&command), "{command:?}");
    }
    assert!(!with_one.contains(&Command::CloseTab));
    // With two files of a folder and one closed only the search and the
    // terminals lack something.
    for name in ["src/one.rs", "readme.md"] {
        driven.open(&place, name);
    }
    driven.run(Command::CloseTab);
    let left = dimmed(&driven);
    let search = [
        Command::ReplaceMatch,
        Command::ReplaceAll,
        Command::ExcludeMatch,
        Command::ToggleMatchCase,
        Command::ToggleWholeWords,
        Command::ToggleRegex,
        Command::ToggleInSelection,
        Command::TogglePreserveCase,
        Command::NextResult,
        Command::PreviousResult,
    ];
    // Nothing runs, there is no breakpoint, and without the button nobody
    // looked for what can be started.
    let runs = [
        Command::Run,
        Command::Debug,
        Command::Stop,
        Command::Resume,
        Command::StepOver,
        Command::StepInto,
        Command::StepOut,
        Command::RemoveBreakpoints,
        Command::AddDebugger,
    ];
    // The folder lies in no repository.
    let git = [
        Command::CommitAndPush,
        Command::AmendCommit,
        Command::Push,
        Command::Pull,
        Command::Fetch,
        Command::Branches,
        Command::NewBranch,
        Command::MergeBranch,
        Command::RenameBranch,
        Command::DeleteBranch,
        Command::CompareWithCommit,
        Command::RevertChange,
        Command::NextChange,
        Command::PreviousChange,
        Command::OpenChanged,
        Command::DiscardChanges,
        Command::ShowCommit,
        Command::OpenOnServer,
        Command::NewRequest,
        Command::ShowRequests,
        Command::CheckOutRequest,
    ];
    let terminals = [Command::ClearTerminal, Command::CloseTerminal];
    // Only a build for a release looks for a newer one.
    let updates = [Command::CheckForUpdates, Command::InstallUpdate];
    // The file in front is no Markdown.
    let sides = [
        Command::OtherSide,
        Command::SwitchPreview,
        Command::NextDifference,
        Command::PreviousDifference,
    ];
    assert_eq!(
        left,
        [&search[..], &sides, &runs, &git, &terminals, &updates].concat()
    );
    driven.run(Command::Replace);
    driven.run(Command::ReplaceInFolder);
    driven.search("one");
    // With the keys in the panel what changes the text at its cursors waits.
    let of_the_text = [
        Command::DuplicateLine,
        Command::DeleteLine,
        Command::MoveLineUp,
        Command::MoveLineDown,
        Command::IndentLines,
        Command::UnindentLines,
        Command::CompleteWord,
        Command::ShowParameters,
        Command::CommentLine,
        Command::BlockComment,
        Command::ExtendSelection,
        Command::ShrinkSelection,
        Command::AddNextOccurrence,
        Command::RemoveLastOccurrence,
        Command::SelectAllOccurrences,
        Command::AddCursorAbove,
        Command::AddCursorBelow,
    ];
    let search = [Command::ToggleInSelection];
    let mut runs = runs.to_vec();
    runs.insert(7, Command::ToggleBreakpoint);
    let expected = [
        &of_the_text[..],
        &search,
        &sides,
        &runs,
        &git,
        &terminals,
        &updates,
    ]
    .concat();
    assert_eq!(dimmed(&driven), expected);
}

#[test]
fn a_narrow_window_keeps_its_buttons_and_room_to_take_it() {
    let place = folder("title-narrow", &[("a.txt", "one")]);
    let mut driven = Driven::new(&place);
    let mut before = usize::MAX;
    for width in (160..1200).rev().step_by(20) {
        let narrow = Viewport { width, ..window() };
        let frame = driven.workspace.frame(&narrow);
        let layout = driven
            .workspace
            .title_layout(&driven.workspace.islands(&narrow));
        let layout = layout.expect("the bar");
        assert_eq!(layout.buttons.len(), 3);
        assert!(layout.menus.len() <= before, "{width}");
        before = layout.menus.len();
        let last = layout
            .menus
            .last()
            .map_or(0.0, |(area, _)| area.x + area.width);
        let button = layout.buttons[2].1.x;
        assert!(last + 59.0 <= button || layout.menus.is_empty(), "{width}");
        if let Some((left, text)) = &layout.caption {
            #[expect(clippy::cast_precision_loss, reason = "a short text")]
            let end = left + text.chars().count() as f32 * 8.0;
            assert!(*left >= last && end <= button, "{width}");
        }
        // What does not show cannot be opened.
        let shown = names(&frame).len();
        assert!(shown >= layout.menus.len());
        let narrow = driven.workspace.islands(&narrow);
        let menus = driven.workspace.bar_menus(&narrow, &driven.platform);
        assert_eq!(menus.len(), layout.menus.len());
    }
    assert!(before < 7);
}

#[test]
fn a_button_shows_the_pointer_and_the_bar_the_focus() {
    let place: Place = three_files("title-pointer");
    let mut driven = Driven::new(&place);
    let window = window();
    let palette = window.palette();
    let color_of = |driven: &mut Driven, icon: Icon| {
        let frame = driven.workspace.frame(&window);
        let mark = frame.icons.iter().find(|mark| mark.icon == icon);
        mark.expect("the button").color
    };
    // The names fade without the focus.
    assert_eq!(color_of(&mut driven, Icon::Minimize), palette.dim);
    assert!(driven.send_in(&Event::Focus(true), &window));
    assert_eq!(color_of(&mut driven, Icon::Minimize), palette.name);
    for (x, ground, sign) in [
        (880.0, palette.frame_hover, palette.name),
        (930.0, palette.frame_hover, palette.name),
        (980.0, CLOSING, ON_CLOSING),
    ] {
        assert!(driven.send_in(&Event::Pointer(Some((x, 20.0))), &window));
        let frame = driven.workspace.frame(&window);
        let mut quads = frame.quads.iter();
        let quad = quads.find(|quad| quad.color == ground && quad.rect.y == 0.0);
        let quad = quad.expect("a ground");
        assert_eq!((quad.rect.width, quad.rect.height), (46.0, 42.0));
        assert!((quad.rect.x..quad.rect.x + 46.0).contains(&x));
        let mut marks = frame.icons.iter();
        let mark = marks.find(|mark| (mark.x - 20.0..mark.x + 30.0).contains(&x) && mark.y < 42.0);
        assert_eq!(mark.expect("the sign").color, sign);
    }
    assert!(driven.send_in(&Event::Pointer(None), &window));
    // Where the system draws the bar, the focus changes nothing.
    driven.send(&Event::Focus(true));
    assert!(!driven.send(&Event::Focus(false)));
}
