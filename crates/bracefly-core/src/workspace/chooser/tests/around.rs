//! Tests of the box and the window around it: what is drawn again, what
//! waits, what closes the box from outside, and what fits into it.

use std::rc::Rc;

use super::{NONE, folder, opened, saves};
use crate::commands::PALETTE;
use crate::frame::{FontMetrics, Glyph, Viewport};
use crate::lang;
use crate::testing::{Place, Random, TestPlatform, turn};
use crate::ui::{App, Command, Event, Key, Language, Modifiers, MouseAction};
use crate::workspace::driven::{Driven, three_files, whole_window, window};
use crate::workspace::overlay::Places;
use crate::workspace::{Keys, Workspace, editor, label};

const DOWN: Event = Event::Key {
    key: Key::Down,
    modifiers: NONE,
};

/// The commands that open a box at the top.
const BOXES: &[Command] = &[
    Command::CommandPalette,
    Command::ChangeLanguage,
    Command::QuickOpen,
    Command::RecentFiles,
    Command::SearchEverywhere,
    Command::GoToLine,
];

impl Driven {
    /// Hands `event` to the window, and then what its tasks in the
    /// background report, and asserts that each of them says so when the
    /// window looks different afterwards.
    pub(in crate::workspace) fn send_seeing(&mut self, event: &Event) {
        let mut before = self.workspace.frame(&whole_window());
        let mut next = Some(event.clone());
        while let Some(event) = next {
            let changed = self
                .workspace
                .handle(&event, &whole_window(), &mut self.platform);
            let after = self.workspace.frame(&whole_window());
            assert!(
                changed || before == after,
                "{event:?} leaves the old picture"
            );
            before = after;
            next = self.platform.background.pop();
        }
    }

    /// What the tasks that were held back report, to the window.
    fn finish_tasks(&mut self) {
        for task in self.platform.held.take().expect("held tasks") {
            if let Some(event) = task() {
                self.send(&event);
            }
        }
    }

    /// Lets another program or a command line open `path`.
    fn open_from_outside(&mut self, path: std::path::PathBuf) {
        self.send(&Event::OpenPaths {
            paths: vec![path],
            wait: None,
            routed: false,
        });
    }

    /// The signs of the box in the row `row` of its list, by their places.
    fn glyphs_of_row(&mut self, row: usize, view: &Viewport) -> Vec<Glyph> {
        let places = Places::new(self.chooser().rows.len(), view);
        let baseline = places.row_top(row, view) + view.interface.ascent;
        let glyphs = self.workspace.frame(view).overlay.glyphs;
        let mut glyphs: Vec<Glyph> = glyphs
            .into_iter()
            .filter(|glyph| (glyph.baseline - baseline).abs() < 0.5)
            .collect();
        glyphs.sort_by(|left, right| left.x.total_cmp(&right.x));
        glyphs
    }
}

#[test]
fn a_box_that_closes_is_drawn_away_whatever_its_command_did() {
    for open in BOXES {
        for entry in PALETTE {
            let (_place, mut driven) = opened("box-away", &["a.txt"]);
            driven.run(*open);
            assert!(!driven.is_closed());
            driven.send_seeing(&Event::Command(entry.command));
        }
    }
    // The list of a search field and the name field of the tree, too.
    for entry in PALETTE {
        let (_place, mut driven) = opened("box-away-list", &["a.txt"]);
        driven.run(Command::Find);
        driven.search("text");
        driven.alt_down();
        assert!(driven.workspace.recall.is_some());
        driven.send_seeing(&Event::Command(entry.command));
        let (_place, mut driven) = opened("box-away-name", &["a.txt"]);
        driven.choose_in_tree("a.txt");
        driven.run(Command::Rename);
        assert!(driven.workspace.field.is_some());
        driven.send_seeing(&Event::Command(entry.command));
    }
}

#[test]
fn what_an_event_changes_in_passing_is_drawn() {
    let click = |x: f32, y: f32| Event::Mouse {
        action: MouseAction::Press { clicks: 1 },
        x,
        y,
        modifiers: NONE,
    };
    let text = format!("one\n{}", "two\n".repeat(100));
    let place = folder("box-passing", &[("a.txt", &text)]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    // The field of the bar loses its caret with a click beside the tabs.
    driven.run(Command::Find);
    driven.send_seeing(&click(900.0, 5.0));
    // The note of the bar goes with a command that finds nothing to do.
    driven.run(Command::Find);
    driven.search("one");
    driven.send(&click(300.0, 300.0));
    driven.run(Command::FindNext);
    assert!(driven.workspace.tabs[0].bar.as_ref().is_some_and(|bar| {
        let (_, note) = bar.look();
        note.is_some()
    }));
    driven.send_seeing(&Event::Command(Command::Undo));
    driven.run(Command::Find);
    driven.key(Key::Escape);
    // A key that moves nothing brings the cursor back into sight.
    driven.to_start();
    let scroll = turn(30.0, 500.0, 300.0);
    driven.send_seeing(&scroll);
    let first_line = |driven: &Driven| driven.workspace.tabs[0].doc().view.first_line();
    assert_eq!(first_line(&driven), 30);
    driven.send_seeing(&Event::Key {
        key: Key::Up,
        modifiers: NONE,
    });
    assert_eq!(first_line(&driven), 0);
}

/// Random events in a window with every kind of box, bar and panel: one that
/// changes what shows says so.
fn seen_walk(seed: u64) {
    const COMMANDS: &[Command] = &[
        Command::ToggleIgnoredFiles,
        Command::Find,
        Command::Replace,
        Command::FindInFolder,
        Command::ReplaceInFolder,
        Command::NextTab,
        Command::ToggleFileTree,
        Command::ShrinkSelection,
        Command::SelectAll,
        Command::FindNext,
        Command::NextResult,
        Command::NewFile,
        Command::Settings,
        Command::About,
        Command::Licenses,
        Command::Rename,
        Command::ToggleRegex,
        Command::DuplicateLine,
        Command::ReplaceMatch,
        Command::Save,
        Command::Back,
        Command::Undo,
        Command::Cut,
        Command::Paste,
    ];
    const KEYS: &[Key] = &[
        Key::Enter,
        Key::Tab,
        Key::Down,
        Key::Up,
        Key::Escape,
        Key::Left,
        Key::Home,
        Key::PageDown,
        Key::Delete,
        Key::Backspace,
    ];
    let mut random = Random(seed);
    let place = three_files(&format!("box-seen-{seed}"));
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    driven.open(&place, "readme.md");
    for _ in 0..900 {
        #[expect(clippy::cast_precision_loss, reason = "a point of a window")]
        let (x, y) = (random.below(1000) as f32, random.below(824) as f32);
        let event = match random.below(10) {
            0 | 1 => Event::Command(random.pick(BOXES)),
            2 | 3 => Event::Command(random.pick(COMMANDS)),
            4 | 5 => Event::Text(random.pick(&["o", "one", "(", "x", "1", ":"]).to_owned()),
            6 | 7 => Event::Key {
                key: random.pick(KEYS),
                modifiers: Modifiers {
                    alt: random.below(4) == 0,
                    shift: random.below(4) == 0,
                    control: random.below(6) == 0,
                },
            },
            8 => Event::Mouse {
                action: random.pick(&[
                    MouseAction::Press { clicks: 1 },
                    MouseAction::Press { clicks: 2 },
                    MouseAction::Drag,
                    MouseAction::Release,
                ]),
                x,
                y,
                modifiers: NONE,
            },
            _ => turn(random.pick(&[-2.0, 3.0]), x, y),
        };
        driven.send_seeing(&event);
    }
}

#[test]
fn an_event_that_changes_what_shows_says_so() {
    for seed in 1..=4_u64 {
        seen_walk(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    }
}

#[test]
fn replacing_waits_while_a_box_is_open() {
    for row in [Command::Replace, Command::ReplaceInFolder] {
        for open in BOXES {
            let place = folder("box-replace", &[("a.txt", "one two one\n")]);
            let mut driven = Driven::new(&place);
            driven.open(&place, "a.txt");
            driven.run(row);
            driven.search("one");
            driven.key(Key::Tab);
            driven.typed("X");
            driven.run(*open);
            for command in [
                Command::ReplaceMatch,
                Command::ReplaceAll,
                Command::ExcludeMatch,
            ] {
                assert!(!driven.run(command), "{open:?}, {command:?}");
                assert!(!driven.is_closed(), "{open:?}, {command:?}");
            }
            assert_eq!(driven.whole_text(), "one two one\n");
            assert!(driven.platform.questions.is_empty());
            // Once it closed, they go on.
            driven.key(Key::Escape);
            assert!(driven.run(Command::ReplaceAll), "{row:?}");
        }
    }
}

#[test]
fn a_file_or_a_folder_from_outside_closes_the_box() {
    let files = [("a.txt", "a\nb\nc\n"), ("b.rs", "")];
    let place = folder("box-outside", &files);
    for open in BOXES {
        let mut driven = Driven::new(&place);
        driven.open(&place, "a.txt");
        driven.run(*open);
        driven.typed("rust");
        driven.open_from_outside(place.join("b.rs"));
        assert!(driven.is_closed(), "{open:?}");
        // What is typed goes on in the file that came, whose language
        // nobody chose.
        driven.search("x");
        assert_eq!(driven.whole_text(), "x\n", "{open:?}");
        let language = |index: usize| {
            let tab: &crate::workspace::Tab = &driven.workspace.tabs[index];
            tab.doc().view.language()
        };
        assert_eq!(language(0), lang::Language::PlainText, "{open:?}");
        assert_eq!(language(1), lang::Language::Rust, "{open:?}");
    }
    // An empty window takes the folder, and its box has nothing of it yet.
    let mut driven = Driven::of(Workspace::new());
    driven.run(Command::QuickOpen);
    driven.typed("a");
    driven.open_from_outside(place.0.clone());
    assert!(driven.is_closed());
    driven.run(Command::QuickOpen);
    driven.typed("a");
    assert_eq!(driven.names(), ["a.txt"]);
    // So does the list of a search field.
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.run(Command::Find);
    driven.search("b");
    driven.alt_down();
    assert!(driven.workspace.recall.is_some());
    driven.open_from_outside(place.join("b.rs"));
    assert!(driven.workspace.recall.is_none());
}

#[test]
fn the_files_stay_listed_while_others_are_gathered() {
    let files = [("readme.md", ""), ("src/red.rs", ""), ("a.txt", "")];
    let place = folder("box-gathering", &files);
    place.write(".gitignore", "*.log\n");
    place.write("red.log", "");
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.run(Command::SearchEverywhere);
    driven.typed("re");
    assert_eq!(driven.names()[..3], ["Files", "src/red.rs", "readme.md"]);
    let before = driven.names();
    driven.platform.held = Some(Vec::new());
    driven.run(Command::ToggleIgnoredFiles);
    assert_eq!(driven.names(), before);
    // Also for what is typed in the meantime.
    driven.typed("d");
    assert_eq!(driven.names()[..3], ["Files", "src/red.rs", "readme.md"]);
    driven.finish_tasks();
    assert!(driven.names().contains(&"red.log".to_owned()));
    assert_eq!(driven.entry(), driven.names()[1]);
}

#[test]
fn what_the_user_chose_stays_chosen_when_files_come_and_go() {
    let names = ["a.txt", "b.txt", "c.txt", "d.txt"];
    let (place, mut driven) = opened("box-chosen", &names);
    std::fs::remove_file(place.join("c.txt")).expect("removed");
    driven.workspace.remove(2, true);
    // The key of the list, and an arrow.
    for next in [Event::Command(Command::RecentFiles), DOWN] {
        driven.platform.held = Some(Vec::new());
        driven.run(Command::RecentFiles);
        assert_eq!(driven.names(), ["c.txt", "b.txt", "a.txt"]);
        driven.send(&next);
        driven.send(&next);
        assert_eq!(driven.entry(), "a.txt");
        driven.finish_tasks();
        assert_eq!(driven.names(), ["b.txt", "a.txt"]);
        assert_eq!(driven.entry(), "a.txt");
        driven.key(Key::Escape);
    }
    // The next group, by the key of the list and by Tab.
    let tab = Event::Key {
        key: Key::Tab,
        modifiers: NONE,
    };
    for next in [Event::Command(Command::SearchEverywhere), tab] {
        driven.workspace.forget_files();
        driven.platform.held = Some(Vec::new());
        driven.run(Command::SearchEverywhere);
        driven.typed("t");
        driven.send(&next);
        let chosen = driven.entry();
        let commands = driven.names();
        let heading = commands.iter().position(|name| name == "Commands");
        assert_eq!(Some(&chosen), commands.get(heading.expect("commands") + 1));
        driven.finish_tasks();
        assert_ne!(driven.names(), commands);
        assert_eq!(driven.entry(), chosen);
        driven.key(Key::Escape);
    }
}

#[test]
fn the_last_page_of_a_list_stays_full() {
    let (place, mut driven) = saves("box-full", 30);
    driven.run(Command::QuickOpen);
    let shown = Places::new(30, &window()).rows;
    assert_eq!(shown, 12);
    for _ in 0..3 {
        driven.key(Key::PageDown);
    }
    for _ in 0..11 {
        driven.key(Key::Up);
    }
    assert_eq!(driven.box_rows().len(), 1 + shown);
    // The last eight files go, and the chosen one stays.
    let entry = driven.entry();
    assert_eq!(entry, "save18.txt");
    for number in 22..30 {
        std::fs::remove_file(place.join(format!("save{number:02}.txt"))).expect("removed");
    }
    driven.workspace.gather(&mut driven.platform);
    driven.send(&Event::Tick);
    assert_eq!(driven.names().len(), 22);
    assert_eq!(driven.entry(), entry);
    let rows = driven.box_rows();
    assert_eq!(rows.len(), 1 + shown, "{rows:?}");
    assert_eq!(rows[shown], "save21.txt");
    // A window that becomes higher shows more rows above, and a click takes
    // the row that it shows there.
    let low = Viewport {
        height: 36 + 16 * 3,
        ..window()
    };
    for _ in 0..9 {
        driven.workspace.handle(&DOWN, &low, &mut driven.platform);
    }
    let rows = driven.box_rows();
    assert_eq!(rows.len(), 1 + shown, "{rows:?}");
    driven.click(300.0, 40.0 + 16.0 * 4.0);
    assert_eq!(driven.at().0, rows[1 + 4]);
}

#[test]
fn a_wide_sign_in_the_name_of_a_file_takes_two_cells() {
    let (_place, mut driven) = opened("box-wide", &["\u{6F22}\u{5B57}/x\u{6F22}y.txt", "b.txt"]);
    driven.run(Command::QuickOpen);
    let glyphs = driven.glyphs_of_row(0, &window());
    let text: String = glyphs.iter().map(|glyph| glyph.character).collect();
    assert_eq!(text, "x\u{6F22}y.txt\u{6F22}\u{5B57}");
    let cells: Vec<f32> = glyphs
        .iter()
        .map(|glyph| (glyph.x - glyphs[0].x) / 8.0)
        .collect();
    // The folder stands a cell behind the name.
    assert_eq!(cells, [0.0, 1.0, 3.0, 4.0, 5.0, 6.0, 7.0, 9.0, 11.0]);
    // In a narrow window no sign goes past the edge of the box, not even
    // half a one.
    for width in 160..260 {
        let narrow = Viewport { width, ..window() };
        let places = Places::new(1, &narrow);
        let (_, right) = places.text_edges(&narrow);
        for glyph in driven.glyphs_of_row(0, &narrow) {
            let end = glyph.x + label::width(&narrow.interface, &glyph.character.to_string()) * 8.0;
            assert!(end <= right + 0.1, "{width}: {glyph:?}");
        }
    }
}

#[test]
fn a_match_inside_of_a_sign_marks_the_whole_of_it() {
    // A woman at a computer is three characters in one sign, and the computer
    // is the last of them.
    let name = "of/a\u{1F469}\u{200D}\u{1F4BB}b.txt";
    let (_place, mut driven) = opened("box-match", &[name, "c.txt"]);
    driven.run(Command::QuickOpen);
    driven.typed("\u{1F4BB}b");
    let matched = window().palette().matched;
    let glyphs = driven.glyphs_of_row(0, &window());
    let marked = glyphs.iter().map(|glyph| glyph.color == matched);
    let marked: Vec<bool> = marked.collect();
    assert_eq!(marked[..5], [false, true, true, true, true], "{glyphs:?}");
    assert_eq!(marked[5..], [false; 6]);
    // The places count from the start of the path, which shows last.
    driven.run(Command::SelectAll);
    driven.typed("ofa");
    let glyphs = driven.glyphs_of_row(0, &window());
    let marked = glyphs.iter().map(|glyph| glyph.color == matched);
    let marked: Vec<bool> = marked.collect();
    assert_eq!(marked[..5], [true, false, false, false, false]);
    assert_eq!(marked[9..], [true; 2], "{glyphs:?}");
}

#[test]
fn a_scrolled_field_shows_every_sign_that_fits() {
    for (scale, cell) in [(1.0, 7.8), (1.25, 9.75), (1.5, 11.7), (1.75, 13.65)] {
        for width in (300..1500).step_by(7) {
            let view = Viewport {
                width,
                scale,
                interface: FontMetrics {
                    size: 13.0 * scale,
                    cell_width: cell,
                    line_height: 21.0 * scale,
                    ascent: 16.0 * scale,
                    height: 15.0 * scale,
                    widths: None,
                    is_bold: false,
                },
                ..window()
            };
            let mut workspace = Workspace::new();
            let mut platform = TestPlatform::default();
            let open = Event::Command(Command::CommandPalette);
            workspace.handle(&open, &view, &mut platform);
            let digits = "0123456789".repeat(15);
            workspace.handle(&Event::Text(digits), &view, &mut platform);
            let overlay = workspace.frame(&view).overlay;
            let (left, right) = Places::new(0, &view).text_edges(&view);
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a few cells"
            )]
            let fit = ((right - left) / cell + 0.01) as usize;
            // The caret stands in the last cell, behind the last digit.
            let glyphs = &overlay.glyphs;
            assert_eq!(glyphs.len(), fit - 1, "cell {cell}, width {width}");
            assert!(
                (glyphs[0].x - left).abs() < 0.01,
                "cell {cell}, width {width}"
            );
            assert_eq!(glyphs[glyphs.len() - 1].character, '9');
            let color = view.palette().cursor;
            let caret = overlay.quads.iter().find(|quad| quad.color == color);
            assert!(caret.is_some_and(|caret| caret.rect.x < right));
            // From the start, every sign that fits shows, and none goes past
            // the end, not even half a wide one.
            let home = Event::Key {
                key: Key::Home,
                modifiers: NONE,
            };
            workspace.handle(&home, &view, &mut platform);
            let digits = workspace.frame(&view).overlay.glyphs.len();
            assert_eq!(digits, fit, "cell {cell}, width {width}");
            let wide = "\u{6F22}\u{5B57}".repeat(80);
            workspace.handle(&Event::Text(wide), &view, &mut platform);
            workspace.handle(&home, &view, &mut platform);
            let wide = workspace.frame(&view).overlay.glyphs.len();
            assert_eq!(wide, fit / 2, "cell {cell}, width {width}");
        }
    }
}

#[test]
fn the_note_beside_the_field_gives_way_in_a_narrow_window() {
    for language in [Language::English, Language::German] {
        let (_place, mut driven) = opened("box-note", &["a.txt", "b.txt"]);
        driven.platform.language = language;
        driven.run(Command::QuickOpen);
        driven.run(Command::ToggleIgnoredFiles);
        driven.typed("a.t");
        let mut noted = Vec::new();
        for width in (160..500).step_by(10) {
            let view = Viewport { width, ..window() };
            let places = Places::new(1, &view);
            let baseline = places.top + places.padding + view.interface.ascent;
            let glyphs = driven.workspace.frame(&view).overlay.glyphs;
            let mut row: Vec<&Glyph> = glyphs
                .iter()
                .filter(|glyph| (glyph.baseline - baseline).abs() < 0.5)
                .collect();
            row.sort_by(|left, right| left.x.total_cmp(&right.x));
            // What is typed always shows from its start, and nothing lies
            // on it.
            let typed: String = row.iter().take(3).map(|glyph| glyph.character).collect();
            assert_eq!(typed, "a.t", "{language:?}, {width}");
            assert!((row[0].x - places.text_edges(&window()).0).abs() < 0.01);
            let apart = row.windows(2).all(|pair| pair[1].x >= pair[0].x + 7.9);
            assert!(apart, "{language:?}, {width}");
            if row.len() > 3 {
                noted.push(width);
            }
        }
        // It shows wherever the field keeps its cells.
        assert!(noted.first() > Some(&250) && noted.last() == Some(&490));
        assert!(noted.is_sorted_by(|left, right| right - left == 10));
    }
}

#[test]
fn a_double_click_on_a_row_counts_once() {
    let words = "one two three four five six seven\n".repeat(60);
    let files = [("a.txt", &*words), ("b.txt", &*words)];
    let place = folder("box-double", &files);
    let mut driven = Driven::new(&place);
    let press = |driven: &mut Driven, clicks: u32, (x, y): (f32, f32)| {
        for action in [MouseAction::Press { clicks }, MouseAction::Release] {
            driven.send(&Event::Mouse {
                action,
                x,
                y,
                modifiers: NONE,
            });
        }
    };
    let row = (400.0, 40.0);
    for name in ["b.txt", "a.txt"] {
        driven.send(&Event::Dropped(vec![place.join(name)]));
    }
    driven.run(Command::RecentFiles);
    press(&mut driven, 1, row);
    assert_eq!(driven.at(), ("b.txt".to_owned(), 1));
    press(&mut driven, 2, row);
    press(&mut driven, 3, row);
    assert_eq!((driven.selected().1, driven.line()), (String::new(), 1));
    // The next click is one of its own, and a double click in the text
    // selects its word.
    press(&mut driven, 1, row);
    press(&mut driven, 2, row);
    assert_ne!(driven.selected().1, "");
    // So does one that closed the box from beside it.
    driven.run(Command::GoToLine);
    driven.typed("30");
    let beside = (400.0, 400.0);
    press(&mut driven, 1, beside);
    assert!(driven.is_closed());
    press(&mut driven, 2, beside);
    assert_ne!(driven.selected().1, "");
    assert_ne!(driven.line(), 30);
}

/// Whether the disk takes a file for the same one in another case.
fn is_case_blind(place: &Place) -> bool {
    place.join("README.MD").is_file()
}

#[test]
fn a_file_has_one_name_however_it_was_opened() {
    let files = [("Readme.md", "x\n"), ("Sub/File.txt", ""), ("b.txt", "")];
    let place = folder("box-spelled", &files);
    if !is_case_blind(&place) {
        return;
    }
    let mut driven = Driven::new(&place);
    for name in ["README.MD", "sub/file.TXT", "readme.md", "B.TXT"] {
        driven.open_from_outside(place.join(name));
    }
    assert_eq!(driven.tabs(), ["Readme.md", "b.txt", "File.txt"]);
    driven.run(Command::RecentFiles);
    assert_eq!(driven.names(), ["Readme.md", "Sub/File.txt"]);
    driven.run(Command::QuickOpen);
    assert_eq!(driven.names(), ["Readme.md", "Sub/File.txt", "b.txt"]);
    driven.key(Key::Escape);
    // A place noted in a file that closed goes with its text once the file
    // is open again, under whatever name.
    driven.run(Command::PreviousTab);
    assert_eq!(driven.at(), ("Readme.md".to_owned(), 1));
    for _ in 0..6 {
        driven.key(Key::Enter);
    }
    driven.run(Command::Save);
    driven.run(Command::NextTab);
    driven.workspace.remove(0, true);
    driven.open_from_outside(place.join("README.md"));
    assert_eq!(driven.at(), ("Readme.md".to_owned(), 1));
    for _ in 0..3 {
        driven.key(Key::Enter);
    }
    for (name, line) in [("b.txt", 1), ("Readme.md", 10)] {
        assert!(driven.run(Command::Back));
        assert_eq!(driven.at(), (name.to_owned(), line));
    }
    // The recent files of the first page know it once as well.
    let recent = driven.workspace.editor.borrow().recent_paths.clone();
    let of_readme = recent.iter().filter(|path| path.ends_with("Readme.md"));
    assert_eq!(of_readme.count(), 1, "{recent:?}");
    // Files that are dropped, chosen in a dialog or named at the start.
    let active = |workspace: &Workspace| workspace.active_path().expect("a file");
    place.write("Sub/New.txt", "");
    driven.send(&Event::Dropped(vec![place.join("SUB/NEW.txt")]));
    assert_eq!(active(&driven.workspace), place.join("Sub/New.txt"));
    let started = editor::start(None, None, &[place.join("SUB/FILE.txt")], |_| None);
    let window = &started.windows[0].0;
    assert_eq!(active(window), place.join("Sub/File.txt"));
    // The session may know a name of before.
    let path = place.join("sub/file.TXT");
    let tab = format!("[[window.tab]]\npath = '{}'\n", path.display());
    place.write("s.toml", format!("version = 1\n[[window]]\n{tab}"));
    let started = editor::start(Some(place.join("s.toml")), None, &[], |_| None);
    let window = &started.windows[0].0;
    assert_eq!(active(window), place.join("Sub/File.txt"));
    // A folder, too.
    let mut other = Driven::of(Workspace::with_editor(Rc::clone(&driven.workspace.editor)));
    other.workspace.open_folder(&place.join("sUB"));
    let root = other.workspace.tree.as_ref().expect("a tree").root.clone();
    assert_eq!(root, place.join("Sub"));
    assert_eq!(other.workspace.keys, Keys::Tree);
}
