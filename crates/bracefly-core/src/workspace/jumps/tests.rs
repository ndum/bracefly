//! Tests of Back and Forward: which events are jumps, where the
//! two lead after edits and in files that closed, moved or are gone, and
//! the steps of a search as one jump.

use super::{File, MOST};
use crate::testing::{Place, Random, turn};
use crate::ui::{App, Command, Event, Key, Modifiers, MouseAction, SaveChoice};
use crate::workspace::driven::{Driven, folder, three_files, whole_window, window};
use crate::workspace::{Keys, Workspace};

mod following;

const CONTROL: Modifiers = Modifiers {
    shift: false,
    control: true,
    alt: false,
};
const SHIFT: Modifiers = Modifiers {
    shift: true,
    control: false,
    alt: false,
};

impl Driven {
    /// The active tab's file name and the line of its cursor.
    pub(in crate::workspace) fn at(&self) -> (String, usize) {
        (self.selected().0, self.line())
    }

    fn press(&mut self, key: Key, modifiers: Modifiers) {
        self.send(&Event::Key { key, modifiers });
    }

    /// A mouse event at the start of `line`, which has to be in sight.
    fn mouse_at(&mut self, action: MouseAction, line: usize, modifiers: Modifiers) {
        let text = self.workspace.text_viewport_in(&window());
        let first = self.workspace.active_view().expect("a tab").first_line();
        #[expect(clippy::cast_precision_loss, reason = "a point of a window")]
        let (left, y) = (
            (window().width - text.width) as f32,
            self.workspace
                .text_top(&self.workspace.active_island(&window()))
                + 16.0 * (line - 1 - first) as f32
                + 8.0,
        );
        assert!(y < 800.0, "line {line} lies below the window");
        self.send(&Event::Mouse {
            action,
            x: left + 8.0,
            y,
            modifiers,
        });
    }

    /// Clicks at the start of `line`.
    fn click_line(&mut self, line: usize) {
        let press = MouseAction::Press { clicks: 1 };
        self.mouse_at(press, line, Modifiers::default());
        self.mouse_at(MouseAction::Release, line, Modifiers::default());
    }

    /// Where Back leads and how often it goes, each with file and line.
    fn way_back(&mut self) -> Vec<(String, usize)> {
        let mut way = Vec::new();
        while self.run(Command::Back) {
            way.push(self.at());
        }
        way
    }
}

/// `count` lines, each with its number.
fn numbered(count: usize) -> String {
    (1..=count).map(|line| format!("line {line}\n")).collect()
}

/// A window with a folder of two files of 200 lines, `a.txt` open with the
/// cursor in line 20.
fn started(test: &str) -> (Place, Driven) {
    let text = numbered(200);
    let place = folder(test, &[("a.txt", &text), ("b.txt", &text)]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.select("line 20");
    driven.key(Key::Home);
    assert_eq!(driven.at(), ("a.txt".to_owned(), 20));
    (place, driven)
}

/// `a.txt` with a line, as [`Driven::at`] gives it.
fn a(line: usize) -> (String, usize) {
    ("a.txt".to_owned(), line)
}

fn b(line: usize) -> (String, usize) {
    ("b.txt".to_owned(), line)
}

#[test]
fn back_returns_to_the_place_left_with_its_selection_and_forward_leads_on() {
    let (_place, mut driven) = started("jumps-way");
    // Nothing was left yet.
    assert!(!driven.run(Command::Back));
    assert!(!driven.run(Command::Forward));
    driven.press(Key::End, SHIFT);
    assert_eq!(driven.selected().1, "line 20");
    driven.press(Key::End, CONTROL);
    assert_eq!(driven.line(), 201);
    assert!(driven.run(Command::Back));
    assert_eq!(driven.line(), 20);
    assert_eq!(driven.selected().1, "line 20");
    assert!(!driven.run(Command::Back));
    assert!(driven.run(Command::Forward));
    assert_eq!(driven.line(), 201);
    assert!(!driven.run(Command::Forward));
    // Where the cursor went on foot before Back is where Forward leads.
    driven.key(Key::PageUp);
    let left = driven.line();
    assert!(left < 197);
    assert!(driven.run(Command::Back));
    assert!(driven.run(Command::Forward));
    assert_eq!(driven.line(), left);
    // Another jump forgets the places in front.
    driven.press(Key::Home, CONTROL);
    assert!(driven.run(Command::Back));
    driven.press(Key::End, CONTROL);
    assert!(!driven.run(Command::Forward));
    assert_eq!(driven.way_back(), [a(left), a(20)]);
}

#[test]
fn the_window_scrolls_only_when_the_place_is_out_of_sight() {
    let (_place, mut driven) = started("jumps-scroll");
    let first = |driven: &Driven| driven.workspace.active_view().expect("a tab").first_line();
    driven.click_line(30);
    let before = first(&driven);
    driven.run(Command::Back);
    assert_eq!((driven.line(), first(&driven)), (20, before));
    driven.press(Key::End, CONTROL);
    assert!(first(&driven) > 100);
    driven.run(Command::Back);
    // In the middle of the 48 lines that fit.
    assert_eq!(driven.line(), 20);
    assert!(first(&driven) < 19);
}

#[test]
fn a_move_of_four_lines_is_a_jump_and_going_through_the_text_is_none() {
    type Step = fn(&mut Driven);
    let steps: &[(&str, bool, Step)] = &[
        ("a click three lines below", false, |d| d.click_line(23)),
        ("a click three lines above", false, |d| d.click_line(17)),
        ("a click four lines below", true, |d| d.click_line(24)),
        ("a click four lines above", true, |d| d.click_line(16)),
        ("a click with Shift", false, |d| {
            d.mouse_at(MouseAction::Press { clicks: 1 }, 40, SHIFT);
        }),
        ("a drag", false, |d| {
            let press = MouseAction::Press { clicks: 1 };
            d.mouse_at(press, 20, Modifiers::default());
            d.mouse_at(MouseAction::Drag, 40, Modifiers::default());
            d.mouse_at(MouseAction::Release, 40, Modifiers::default());
        }),
        ("Ctrl+Home", true, |d| d.press(Key::Home, CONTROL)),
        ("Ctrl+End", true, |d| d.press(Key::End, CONTROL)),
        ("Ctrl+Shift+End", false, |d| {
            let shift = true;
            d.press(Key::End, Modifiers { shift, ..CONTROL });
        }),
        ("Select All", true, |d| {
            d.run(Command::SelectAll);
        }),
        ("the arrows", false, |d| {
            for _ in 0..9 {
                d.key(Key::Down);
            }
        }),
        ("the pages", false, |d| {
            d.key(Key::PageDown);
            d.key(Key::PageDown);
            d.key(Key::PageUp);
        }),
        ("Left from a long selection", false, |d| {
            d.mouse_at(MouseAction::Press { clicks: 1 }, 40, SHIFT);
            d.key(Key::Left);
            assert_eq!(d.line(), 20);
        }),
        ("Right from a long selection", false, |d| {
            d.mouse_at(MouseAction::Press { clicks: 1 }, 5, SHIFT);
            d.key(Key::Right);
            assert_eq!(d.line(), 20);
        }),
        ("Escape", false, |d| {
            for _ in 0..9 {
                d.run(Command::AddCursorBelow);
            }
            d.key(Key::Escape);
        }),
        ("the next occurrence", false, |d| {
            d.press(Key::End, SHIFT);
            // The next "line 20" is in line 200.
            d.run(Command::AddNextOccurrence);
            assert_eq!(d.line(), 200);
        }),
        ("typing over a selection", false, |d| {
            d.mouse_at(MouseAction::Press { clicks: 1 }, 40, SHIFT);
            d.typed("x");
            assert_eq!(d.line(), 20);
        }),
        ("moving lines", false, |d| {
            for _ in 0..9 {
                d.run(Command::MoveLineDown);
            }
            assert_eq!(d.line(), 29);
        }),
        ("Undo", false, |d| {
            d.typed("x");
            for _ in 0..9 {
                d.key(Key::Down);
            }
            d.run(Command::Undo);
            assert_eq!(d.line(), 20);
        }),
        ("the wheel", false, |d| {
            d.send(&turn(90.0, 600.0, 400.0));
        }),
        ("another tab", true, |d| {
            d.run(Command::NextTab);
        }),
    ];
    for (name, jumps, step) in steps {
        let (place, mut driven) = started("jumps-steps");
        driven.open(&place, "b.txt");
        driven.run(Command::PreviousTab);
        driven.workspace.jumps = super::Jumps::default();
        assert_eq!(driven.at(), a(20));
        step(&mut driven);
        assert_eq!(driven.run(Command::Back), *jumps, "{name}");
        if *jumps {
            assert_eq!(driven.at(), a(20), "{name}");
        }
    }
    // A file that opens from outside takes the cursor along, too.
    let (place, mut driven) = started("jumps-outside");
    driven.send(&Event::OpenPaths {
        paths: vec![place.join("b.txt")],
        wait: None,
        routed: true,
    });
    assert_eq!(driven.at(), b(1));
    assert_eq!(driven.way_back(), [a(20)]);
}

#[test]
fn a_place_near_the_last_one_takes_its_place_and_the_oldest_are_forgotten() {
    let (_place, mut driven) = started("jumps-near");
    driven.click_line(40);
    // Back near the place it left, on foot, and away from there.
    for _ in 0..18 {
        driven.key(Key::Up);
    }
    assert_eq!(driven.line(), 22);
    driven.click_line(35);
    assert_eq!(driven.way_back(), [a(22)]);
    // To and fro, more often than places are kept.
    for turn in 0..MOST + 20 {
        let key = [Key::Home, Key::End][turn % 2];
        driven.press(key, CONTROL);
    }
    let way = driven.way_back();
    assert_eq!(way.len(), MOST);
    assert!(way.iter().all(|at| *at == a(1) || *at == a(201)));
}

#[test]
fn whether_a_place_is_near_goes_by_where_both_are_after_the_edits() {
    let (_place, mut driven) = started("jumps-near-edits");
    driven.press(Key::Home, CONTROL);
    // Line 20 goes to line 40, and the cursor to the new line 20.
    for _ in 0..20 {
        driven.key(Key::Enter);
    }
    driven.key(Key::Up);
    assert_eq!(driven.line(), 20);
    driven.press(Key::End, CONTROL);
    assert_eq!(driven.way_back(), [a(20), a(40)]);
    // From near the moved place its own takes its place.
    let (_place, mut driven) = started("jumps-near-moved");
    driven.press(Key::Home, CONTROL);
    for _ in 0..20 {
        driven.key(Key::Enter);
    }
    for _ in 0..21 {
        driven.key(Key::Down);
    }
    assert_eq!(driven.line(), 42);
    driven.press(Key::End, CONTROL);
    assert_eq!(driven.workspace.jumps.back.len(), 1);
    assert_eq!(driven.way_back(), [a(42)]);
}

#[test]
fn a_place_near_the_cursor_is_passed() {
    let (_place, mut driven) = started("jumps-pass");
    driven.press(Key::Home, CONTROL);
    driven.click_line(21);
    // Back would lead to line 1 and then to line 20; from line 2 it goes on.
    for _ in 0..19 {
        driven.key(Key::Up);
    }
    assert_eq!(driven.line(), 2);
    assert!(driven.run(Command::Back));
    assert_eq!(driven.line(), 20);
    assert!(driven.run(Command::Forward));
    assert_eq!(driven.line(), 2);
}

#[test]
fn the_places_follow_the_edits_of_the_text() {
    let (_place, mut driven) = started("jumps-edits");
    driven.press(Key::End, SHIFT);
    driven.press(Key::Home, CONTROL);
    for _ in 0..10 {
        driven.key(Key::Enter);
    }
    assert!(driven.run(Command::Back));
    assert_eq!(
        driven.selected(),
        ("a.txt".to_owned(), "line 20".to_owned())
    );
    assert_eq!(driven.line(), 30);
    // The text around the place goes: the place stays where it was.
    driven.press(Key::Home, CONTROL);
    driven.mouse_at(MouseAction::Press { clicks: 1 }, 35, SHIFT);
    driven.key(Key::Delete);
    driven.press(Key::End, CONTROL);
    assert!(driven.run(Command::Back));
    assert_eq!(driven.line(), 1);
}

#[test]
fn a_place_is_found_again_after_more_edits_than_the_text_records() {
    let (_place, mut driven) = started("jumps-many");
    driven.press(Key::End, SHIFT);
    driven.press(Key::Home, CONTROL);
    for _ in 0..5_000 {
        driven.send(&Event::Text("x".to_owned()));
    }
    assert!(driven.run(Command::Back));
    assert_eq!(driven.selected().1, "line 20");
}

#[test]
fn back_opens_a_closed_file_again_where_the_cursor_was() {
    let (place, mut driven) = started("jumps-closed");
    driven.open(&place, "b.txt");
    driven.run(Command::PreviousTab);
    assert_eq!(driven.at(), a(20));
    // Closing the active tab leads to the other one, and Back opens the
    // file again; so does the way forward.
    driven.run(Command::CloseTab);
    assert_eq!(driven.at(), b(1));
    assert!(driven.run(Command::Back));
    assert_eq!(driven.at(), a(20));
    assert!(driven.run(Command::Forward));
    assert_eq!(driven.at(), b(1));
    driven.run(Command::CloseTab);
    assert!(driven.run(Command::Back));
    assert_eq!(driven.at(), b(1));
    assert!(driven.run(Command::Back));
    assert_eq!(driven.at(), a(20));
    // Also when it was the only one, and when it changed in the meantime.
    driven.run(Command::CloseAllTabs);
    assert!(driven.workspace.tabs.is_empty());
    place.write(
        "a.txt",
        format!("{}{}", "0123456789\n".repeat(5), numbered(200)),
    );
    assert!(driven.run(Command::Back));
    assert_eq!(driven.at(), a(20));
}

#[test]
fn the_places_of_a_closed_file_follow_its_text_before_and_after() {
    let (place, mut driven) = started("jumps-closed-edits");
    driven.open(&place, "b.txt");
    driven.run(Command::PreviousTab);
    // Nothing is noted between these ten lines and the end of the tab, and
    // lines split off behind typed text move no place along at once.
    driven.press(Key::Home, CONTROL);
    for _ in 0..10 {
        driven.typed("x");
        driven.key(Key::Enter);
    }
    driven.run(Command::Save);
    driven.run(Command::CloseTab);
    assert_eq!(driven.at(), b(1));
    // Its text and the record of what changed in it are gone as well.
    let file = place.join("a.txt");
    let text = driven.workspace.editor.borrow_mut().find_document(&file);
    assert!(text.is_none());
    // Another way than Back opens it again; the first edit is a line above.
    driven.open(&place, "a.txt");
    driven.press(Key::Home, CONTROL);
    for _ in 0..10 {
        driven.key(Key::Enter);
    }
    driven.run(Command::NextTab);
    assert_eq!(driven.at(), b(1));
    assert_eq!(driven.way_back(), [a(11), a(21), a(40), b(1)]);
}

#[test]
fn files_that_are_gone_are_passed_and_a_renamed_one_is_found() {
    let place = folder(
        "jumps-gone",
        &[
            ("sub/a.txt", &numbered(50)),
            ("b.txt", &numbered(50)),
            ("c.txt", &numbered(50)),
        ],
    );
    let mut driven = Driven::new(&place);
    for name in ["sub/a.txt", "b.txt", "c.txt"] {
        driven.workspace.keys = Keys::Text;
        driven.open_path(place.join(name));
        driven.select("line 30");
    }
    // Over all three files, the one that goes last, and both others close.
    for _ in 0..3 {
        driven.run(Command::NextTab);
    }
    assert_eq!(driven.at().0, "c.txt");
    let files = driven.workspace.jumps.back.iter();
    let ids: Vec<File> = files.map(|place| place.file.clone()).collect();
    let tabs = &driven.workspace.tabs;
    assert_eq!(
        ids,
        [2, 0, 1].map(|index: usize| File::Open(tabs[index].id))
    );
    for index in (0..2).rev() {
        driven.workspace.remove(index, true);
    }
    driven.workspace.tabs.choose(0);
    std::fs::remove_file(place.join("b.txt")).expect("the file goes");
    // The folder of the other one gets a new name.
    driven.send(&Event::FilesChanged);
    driven.choose_in_tree("sub");
    driven.run(Command::Rename);
    driven.typed("under");
    driven.key(Key::Enter);
    assert!(place.join("under/a.txt").is_file());
    assert!(driven.run(Command::Back));
    assert_eq!(driven.at(), a(30));
    let view = driven.workspace.active_view().expect("a tab");
    assert_eq!(
        view.path.as_deref(),
        Some(place.join("under/a.txt").as_path())
    );
    drop(view);
    assert_eq!(driven.platform.errors, [""; 0]);
}

#[test]
fn the_places_in_a_text_without_a_file_are_passed_once_it_closed() {
    let place = folder("jumps-untitled", &[("a.txt", &numbered(50))]);
    let mut driven = Driven::of(Workspace::new());
    driven.open(&place, "a.txt");
    driven.run(Command::NewFile);
    driven.typed("new");
    driven.run(Command::PreviousTab);
    driven.press(Key::End, CONTROL);
    driven.run(Command::NextTab);
    driven.platform.choice = Some(SaveChoice::Discard);
    driven.run(Command::CloseTab);
    assert_eq!(driven.at(), a(51));
    assert_eq!(driven.way_back(), [a(1)]);
}

#[test]
fn the_steps_of_one_search_are_one_jump() {
    let (_place, mut driven) = started("jumps-search");
    // From the first character typed over every step of the bar.
    driven.run(Command::Find);
    driven.typed("line 5");
    assert_eq!(driven.line(), 50);
    for _ in 0..3 {
        driven.key(Key::Enter);
    }
    assert_eq!(driven.line(), 53);
    driven.key(Key::Escape);
    assert_eq!(driven.way_back(), [a(20)]);
    assert!(driven.run(Command::Forward));
    assert_eq!(driven.selected().1, "line 5");
    assert_eq!(driven.line(), 53);
    // F3 without the bar begins another one, which goes on with F3.
    for _ in 0..5 {
        driven.run(Command::FindNext);
    }
    assert_eq!(driven.line(), 58);
    assert_eq!(driven.way_back(), [a(53), a(20)]);
    // A move in between ends it.
    driven.run(Command::FindNext);
    assert_eq!(driven.line(), 50);
    for _ in 0..5 {
        driven.key(Key::Down);
    }
    driven.run(Command::FindPrevious);
    driven.run(Command::FindPrevious);
    driven.run(Command::FindPrevious);
    driven.run(Command::FindPrevious);
    driven.run(Command::FindPrevious);
    assert_eq!(driven.line(), 51);
    assert_eq!(driven.way_back(), [a(55), a(20)]);
}

#[test]
fn a_jump_in_between_ends_a_search() {
    let (place, mut driven) = started("jumps-search-ends");
    driven.open(&place, "b.txt");
    driven.run(Command::PreviousTab);
    driven.workspace.jumps = super::Jumps::default();
    driven.run(Command::Find);
    driven.typed("line 5");
    driven.key(Key::Escape);
    let find = |driven: &mut Driven, steps, line| {
        for _ in 0..steps {
            driven.run(Command::FindNext);
        }
        assert_eq!(driven.at(), a(line));
    };
    // To the other file and back, where the match is still selected.
    find(&mut driven, 1, 51);
    driven.run(Command::NextTab);
    driven.run(Command::PreviousTab);
    find(&mut driven, 5, 56);
    assert_eq!(driven.way_back(), [a(51), b(1), a(51), a(20)]);
    // Back and Forward do so, too.
    find(&mut driven, 5, 54);
    assert!(driven.run(Command::Back));
    assert!(driven.run(Command::Forward));
    find(&mut driven, 5, 59);
    assert_eq!(driven.way_back(), [a(54), a(20)]);
}

#[test]
fn a_search_of_many_steps_forgets_no_places() {
    let (_place, mut driven) = started("jumps-search-long");
    driven.press(Key::End, CONTROL);
    // Every step adds a line above the place where this search began.
    driven.run(Command::Replace);
    driven.typed("line ");
    driven.key(Key::Tab);
    driven.typed("\nrow ");
    let steps = MOST + 10;
    for _ in 0..steps {
        driven.key(Key::Enter);
    }
    driven.key(Key::Escape);
    assert_eq!(driven.way_back(), [a(201 + steps), a(20 + 19)]);
}

#[test]
fn replacing_step_by_step_is_one_jump() {
    let (_place, mut driven) = started("jumps-replace");
    driven.run(Command::Replace);
    driven.typed("0");
    driven.key(Key::Tab);
    driven.typed("zero\n");
    assert_eq!(driven.line(), 20);
    for _ in 0..4 {
        driven.key(Key::Enter);
    }
    // Four lines came in above, and the fifth match is in line 60.
    assert_eq!(driven.line(), 64);
    driven.key(Key::Escape);
    assert_eq!(driven.way_back(), [a(20)]);
}

#[test]
fn the_results_of_a_folder_search_are_one_jump() {
    let place = three_files("jumps-results");
    place.write("a.txt", numbered(60));
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.press(Key::End, CONTROL);
    driven.run(Command::FindInFolder);
    driven.search("one");
    for _ in 0..4 {
        driven.run(Command::NextResult);
    }
    assert_ne!(driven.at().0, "a.txt");
    assert!(driven.run(Command::Back));
    assert_eq!(driven.at(), a(61));
    assert!(driven.run(Command::Back));
    assert_eq!(driven.at(), a(1));
}

#[test]
fn a_command_run_from_the_palette_is_one_jump() {
    let (_place, mut driven) = started("jumps-palette");
    driven.run(Command::CommandPalette);
    driven.search("select all");
    assert_eq!(driven.line(), 201);
    driven.run(Command::CommandPalette);
    driven.typed("back");
    driven.key(Key::Enter);
    assert_eq!(driven.line(), 20);
    assert!(driven.run(Command::Forward));
    assert_eq!(driven.line(), 201);
}

#[test]
fn back_and_forward_give_the_text_the_keys() {
    let (place, mut driven) = started("jumps-keys");
    driven.open(&place, "b.txt");
    driven.run(Command::PreviousTab);
    driven.run(Command::Find);
    driven.typed("line 7");
    assert_eq!(driven.line(), 70);
    assert!(driven.run(Command::Back));
    driven.typed("x");
    let text = driven.whole_text();
    assert!(text.contains("\nxline 20\n"), "{text}");
    // From the tree, too.
    driven.choose_in_tree("a.txt");
    assert!(driven.run(Command::Forward));
    assert_eq!(driven.workspace.keys, Keys::Text);
    assert_eq!(driven.line(), 70);
}

#[test]
fn each_window_has_places_of_its_own_that_follow_the_shared_text() {
    let (place, mut driven) = started("jumps-windows");
    driven.press(Key::End, SHIFT);
    driven.press(Key::End, CONTROL);
    let editor = std::rc::Rc::clone(&driven.workspace.editor);
    let mut other = Driven::of(Workspace::with_editor(editor));
    other.open(&place, "a.txt");
    assert!(!other.run(Command::Back));
    for _ in 0..7 {
        other.key(Key::Enter);
    }
    assert!(driven.run(Command::Back));
    assert_eq!(driven.selected().1, "line 20");
    assert_eq!(driven.line(), 27);
    assert!(!other.run(Command::Back));
}

/// What holds after every step: at most so many places, each in a tab of
/// the window or in a file whose tab closed, inside its text.
fn check(driven: &mut Driven, history: &[String]) {
    let workspace = &driven.workspace;
    let jumps = &workspace.jumps;
    assert!(jumps.left.is_none(), "{history:?}");
    assert!(
        jumps.back.len() + jumps.forward.len() <= MOST + 1,
        "{history:?}"
    );
    for place in jumps.back.iter().chain(&jumps.forward) {
        let mut place = place.clone();
        workspace.follow(&mut place);
        match &place.file {
            File::Open(id) => {
                let tab = workspace.tabs.iter().find(|tab| tab.id == *id);
                let doc = tab.expect("a tab of the window").doc();
                assert_eq!(place.spot.version(), doc.view.text_version());
                assert!(place.spot.line() < doc.view.text.len_lines());
            }
            File::Closed(path) => {
                assert!(path.is_absolute(), "{history:?}");
            }
        }
    }
    driven.workspace.frame(&whole_window());
}

/// Random things done in a window, from `seed`: whenever Back or Forward
/// goes somewhere, the other one leads to exactly where the cursor was, and
/// neither changes a text.
fn random_walk(seed: u64) {
    const FILES: &[&str] = &["a.txt", "b.txt", "sub/c.txt", "sub/d.txt"];
    const COMMANDS: &[Command] = &[
        Command::NextTab,
        Command::PreviousTab,
        Command::SwitchTab,
        Command::CloseTab,
        Command::ReopenClosedTab,
        Command::SelectAll,
        Command::Undo,
        Command::Redo,
        Command::DuplicateLine,
        Command::DeleteLine,
        Command::MoveLineUp,
        Command::AddCursorBelow,
        Command::AddNextOccurrence,
        Command::ExtendSelection,
        Command::FindNext,
        Command::FindPrevious,
        Command::Find,
        Command::Replace,
        Command::NextResult,
        Command::PreviousResult,
        Command::Save,
    ];
    const KEYS: &[Key] = &[
        Key::Up,
        Key::Down,
        Key::PageUp,
        Key::PageDown,
        Key::Enter,
        Key::Delete,
        Key::Backspace,
        Key::Escape,
        Key::Tab,
    ];
    let mut random = Random(seed);
    let mut moved = 0;
    for _ in 0..8 {
        let place = folder("jumps-walk", &[]);
        for file in FILES {
            place.write(file, numbered(random.below(120)));
        }
        let mut driven = Driven::new(&place);
        driven.run(Command::FindInFolder);
        driven.search("7");
        driven.key(Key::Escape);
        let mut history = Vec::new();
        for _ in 0..120 {
            let step = random.below(20);
            history.push(format!("{step}"));
            match step {
                0..6 => {
                    let command = random.pick(&[Command::Back, Command::Back, Command::Forward]);
                    history.push(format!("{command:?}"));
                    let before = driven.workspace.here();
                    driven.run(command);
                    let there = driven.workspace.here();
                    if there != before {
                        moved += 1;
                        let opposite = if command == Command::Back {
                            Command::Forward
                        } else {
                            Command::Back
                        };
                        if before.is_some() {
                            assert!(driven.run(opposite), "{history:?}");
                            assert_eq!(driven.workspace.here(), before, "{history:?}");
                            assert!(driven.run(command), "{history:?}");
                            assert_eq!(driven.workspace.here(), there, "{history:?}");
                        }
                    }
                }
                6..9 => {
                    let path = place.join(random.pick(FILES));
                    driven.send(&Event::Dropped(vec![path]));
                }
                9..12 => {
                    let command = random.pick(COMMANDS);
                    history.push(format!("{command:?}"));
                    driven.run(command);
                }
                12..14 => {
                    let key = random.pick(KEYS);
                    history.push(format!("{key:?}"));
                    driven.key(key);
                }
                14 => driven.press(random.pick(&[Key::Home, Key::End]), CONTROL),
                15 => driven.typed(random.pick(&["x", "1", "7", "\u{E4}"])),
                16..19 => {
                    let at = |random: &mut Random| {
                        let x = 300 + random.below(600);
                        let y = 40 + random.below(700);
                        #[expect(clippy::cast_precision_loss, reason = "a point of a window")]
                        let at = (x as f32, y as f32);
                        at
                    };
                    let (from, to) = (at(&mut random), at(&mut random));
                    history.push(format!("{from:?}, {to:?}"));
                    if random.below(3) == 0 {
                        driven.drag(from, to);
                    } else {
                        driven.click(from.0, from.1);
                    }
                }
                _ => {
                    // Another program writes a file that no tab shows.
                    let file = random.pick(FILES);
                    if driven.workspace.find(&place.join(file)).is_none() {
                        place.write(file, numbered(random.below(120)));
                    }
                }
            }
            check(&mut driven, &history);
        }
        assert_eq!(driven.platform.errors, [""; 0]);
    }
    assert!(moved > 60, "{moved}");
}

#[test]
fn back_and_forward_undo_each_other_whatever_one_does() {
    random_walk(0x7F7F_0000_1234_0001);
}

#[test]
fn back_and_forward_undo_each_other_whatever_one_does_second_part() {
    random_walk(0x7F7F_0000_1234_0002);
}
