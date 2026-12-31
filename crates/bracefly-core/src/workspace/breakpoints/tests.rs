use super::*;
use crate::file::TextFile;
use crate::testing::Place;
use crate::ui::{App, Command, Key, Language};
use crate::workspace::driven::{Driven, FILE, PRESS, folder, started, whole_window};
use crate::workspace::pointer::Spot;
use crate::workspace::sides::Side;

const PROGRAM: &str = "import sys\n\ndef tide(minutes):\n    hour = minutes // 60\n    return hour\n\nprint(tide(312))\n";

fn python(test: &str) -> (Place, Driven) {
    let files = [("tide.py", PROGRAM), ("notes.md", "one\ntwo\n")];
    let place = folder(&format!("breakpoints-{test}"), &files);
    let mut driven = Driven::new(&place);
    driven.open(&place, "tide.py");
    (place, driven)
}

impl Driven {
    /// The lines of the file `name` with a breakpoint, counted from one.
    fn points(&self, place: &Place, name: &str) -> Vec<usize> {
        let editor = self.workspace.editor.borrow();
        let lines = editor.breakpoints.lines(&place.join(name));
        lines.into_iter().map(|line| line + 1).collect()
    }

    /// The point of the window over the number of `line` of the text.
    fn number(&self, line: usize) -> (f32, f32) {
        let window = whole_window();
        let islands = self.workspace.islands(&window);
        let (area, _) = self.workspace.text_area(&islands).expect("a text");
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let row = (line - 1) as f32;
        (area.x + 20.0, area.y + row * 16.0 + 8.0)
    }

    fn mouse_on(&mut self, action: MouseAction, (x, y): (f32, f32)) -> bool {
        let modifiers = Modifiers::default();
        self.send(&Event::Mouse {
            action,
            x,
            y,
            modifiers,
        })
    }

    fn click_number(&mut self, line: usize) {
        let at = self.number(line);
        self.mouse_on(PRESS, at);
        self.mouse_on(MouseAction::Release, at);
    }

    fn cursor_with(&self) -> (usize, Option<std::ops::Range<usize>>) {
        let view = self.workspace.active_view().expect("a text");
        (view.cursor, view.selected())
    }
}

#[test]
fn a_press_on_a_number_sets_a_breakpoint_and_the_next_one_takes_it_away() {
    let (place, mut driven) = python("press");
    driven.click_number(4);
    driven.click_number(3);
    assert_eq!(driven.points(&place, "tide.py"), [3, 4]);
    // The cursor stays where it was.
    assert_eq!(driven.cursor_with(), (0, None));
    driven.click_number(3);
    assert_eq!(driven.points(&place, "tide.py"), [4]);
    // The same by the key, on the line of the cursor.
    assert!(driven.run(Command::ToggleBreakpoint));
    assert_eq!(driven.points(&place, "tide.py"), [1, 4]);
    // An empty line has none, so a press there puts the cursor on it.
    driven.click_number(2);
    assert_eq!(driven.cursor_with().0, 11);
    assert!(!driven.run(Command::ToggleBreakpoint));
    assert_eq!(driven.points(&place, "tide.py"), [1, 4]);
    assert!(driven.run(Command::RemoveBreakpoints));
    assert!(driven.points(&place, "tide.py").is_empty());
    assert!(!driven.run(Command::RemoveBreakpoints));
}

#[test]
fn a_drag_over_the_numbers_selects_lines_and_sets_none() {
    let (place, mut driven) = python("drag");
    let (from, to) = (driven.number(3), driven.number(5));
    driven.mouse_on(PRESS, from);
    // A small move is none.
    driven.mouse_on(MouseAction::Drag, (from.0 + 3.0, from.1 + 2.0));
    assert_eq!(driven.cursor_with(), (0, None));
    driven.mouse_on(MouseAction::Drag, to);
    driven.mouse_on(MouseAction::Release, to);
    let start = PROGRAM.find("def").expect("the line");
    let end = PROGRAM.find("    return").expect("the line");
    assert_eq!(driven.cursor_with(), (end, Some(start..end)));
    assert!(driven.points(&place, "tide.py").is_empty());
    // A release elsewhere sets none either.
    driven.mouse_on(PRESS, from);
    let beside = (from.0 + 200.0, from.1);
    driven.mouse_on(MouseAction::Release, beside);
    assert!(driven.points(&place, "tide.py").is_empty());
    // The window is drawn for the cursor alone, also where nothing is selected and nothing
    // else changes.
    let start = (from.0 + 21.0, from.1);
    driven.mouse_on(PRESS, from);
    let (x, y) = start;
    let drag = Event::Mouse {
        action: MouseAction::Drag,
        x,
        y,
        modifiers: Modifiers::default(),
    };
    let islands = driven.workspace.islands(&whole_window());
    let platform = &mut driven.platform;
    let changed = driven.workspace.pointer_event(&drag, &islands, platform);
    assert_eq!(changed, Some(true));
    assert_ne!(driven.cursor_with().0, end);
    // From there on it goes with the mouse.
    assert!(driven.mouse_on(MouseAction::Drag, to));
    assert_eq!(driven.cursor_with().0, end);
}

#[test]
fn a_text_without_a_debugger_has_no_breakpoints() {
    let (place, mut driven) = python("none");
    driven.open(&place, "notes.md");
    driven.click_number(2);
    // The press puts the cursor on the line, as everywhere.
    assert_eq!(driven.cursor_with().0, 4);
    assert!(!driven.run(Command::ToggleBreakpoint));
    assert!(driven.points(&place, "notes.md").is_empty());
    assert!(!driven.workspace.can_run(Command::ToggleBreakpoint));
    // Neither has a text without a file.
    driven.run(Command::NewFile);
    assert!(!driven.workspace.takes_breakpoints());
}

#[test]
fn a_breakpoint_goes_along_with_its_line() {
    let (place, mut driven) = python("edit");
    for line in [4, 5, 7] {
        driven.click_number(line);
    }
    // A line comes in above, and one line becomes two.
    driven.typed("# Tides.");
    driven.key(Key::Enter);
    assert_eq!(driven.points(&place, "tide.py"), [5, 6, 8]);
    for _ in 0..3 {
        driven.key(Key::Down);
    }
    driven.key(Key::End);
    driven.key(Key::Enter);
    assert_eq!(driven.points(&place, "tide.py"), [5, 7, 9]);
    // Enter at the start of a line takes it down with it.
    driven.key(Key::Down);
    driven.run(Command::ToggleBreakpoint);
    driven.run(Command::ToggleBreakpoint);
    for _ in 0..2 {
        driven.key(Key::Home);
    }
    driven.key(Key::Enter);
    assert_eq!(driven.points(&place, "tide.py"), [5, 8, 10]);
    // The line goes, and what was on it does not come back with it.
    driven.run(Command::DeleteLine);
    assert_eq!(driven.points(&place, "tide.py"), [5, 9]);
    driven.run(Command::Undo);
    assert_eq!(driven.points(&place, "tide.py"), [5, 10]);
}

#[test]
fn the_number_under_the_pointer_shows_what_a_press_would_do() {
    let (_place, mut driven) = python("hover");
    let spot = |driven: &mut Driven, line: usize| {
        let at = driven.number(line);
        driven.send(&Event::Pointer(Some(at)));
        driven
            .workspace
            .pointer
            .is_on(Spot::Number(Side::Left, line - 1))
    };
    assert!(spot(&mut driven, 3));
    assert!(!spot(&mut driven, 2), "the line is empty");
    let below = driven.number(20);
    driven.send(&Event::Pointer(Some(below)));
    assert!(!driven.workspace.pointer.is_on(Spot::Number(Side::Left, 19)));
    // Of a text on both sides the one under the pointer shows it.
    driven.run(Command::OpenBeside);
    let at = driven.number(3);
    driven.send(&Event::Pointer(Some(at)));
    let pointer = &driven.workspace.pointer;
    let lines = [Side::Left, Side::Right].map(|side| pointer.number_on(side));
    assert_eq!(lines, [None, Some(2)]);
}

#[test]
fn breakpoints_count_in_every_window_and_outlive_their_tab() {
    let (place, mut one) = python("windows");
    let mut two = one.beside(&place, "tide.py");
    one.send(&Event::Tick);
    one.platform.posted.clear();
    one.click_number(3);
    let told = one.platform.posted.iter();
    assert_eq!(
        told.filter(|(_, event)| *event == Event::TextsChanged)
            .count(),
        1
    );
    assert_eq!(two.points(&place, "tide.py"), [3]);
    // An edit in one window moves them in the other.
    two.key(Key::Enter);
    assert_eq!(one.points(&place, "tide.py"), [4]);
    two.run(Command::Undo);
    for driven in [&mut one, &mut two] {
        driven.platform.choice = Some(crate::ui::SaveChoice::Discard);
        driven.run(Command::CloseTab);
    }
    assert_eq!(one.points(&place, "tide.py"), [3]);
    // The file has another text when it opens again; the number counts.
    place.write("tide.py", format!("# One\n{PROGRAM}"));
    one.open(&place, "tide.py");
    one.send(&Event::Tick);
    assert_eq!(one.points(&place, "tide.py"), [3]);
    // What lies behind the end of the text by now is gone.
    one.run(Command::CloseTab);
    place.write("tide.py", "one\n");
    one.open(&place, "tide.py");
    one.send(&Event::Tick);
    assert!(one.points(&place, "tide.py").is_empty());
}

#[test]
fn the_session_brings_them_back() {
    let place = folder("breakpoints-session", &[("app/tide.py", PROGRAM)]);
    let session = place.join("session.toml");
    let begin = |paths: &[PathBuf]| {
        let mut windows = started(&place, Some(session.clone()), paths, Language::English);
        windows.pop().expect("a window")
    };
    let mut driven = begin(&[place.join("app/tide.py")]);
    driven.click_number(4);
    driven.workspace.close_requested(&mut driven.platform);
    driven.workspace.closed(&mut driven.platform);
    let driven = begin(&[]);
    assert_eq!(driven.points(&place, "app/tide.py"), [4]);
}

#[test]
fn a_renamed_file_keeps_them_and_one_in_the_trash_does_not() {
    let (place, mut driven) = python("moved");
    driven.click_number(3);
    // A name that stays the same changes nothing.
    driven.choose_in_tree("tide.py");
    driven.run(Command::Rename);
    driven.key(Key::Enter);
    assert_eq!(driven.points(&place, "tide.py"), [3]);
    driven.choose_in_tree("tide.py");
    driven.run(Command::Rename);
    driven.run(Command::SelectAll);
    driven.typed("ebb.py");
    driven.key(Key::Enter);
    assert_eq!(driven.points(&place, "ebb.py"), [3]);
    assert!(driven.points(&place, "tide.py").is_empty());
    driven.choose_in_tree("ebb.py");
    driven.run(Command::MoveToTrash);
    assert!(driven.points(&place, "ebb.py").is_empty());
}

#[test]
fn a_file_that_takes_the_place_of_another_brings_its_own() {
    let (one, two) = (PathBuf::from("/work/one.py"), PathBuf::from("/work/two.py"));
    let mut points = Breakpoints {
        files: vec![
            FilePoints::of(two.clone(), [7]),
            FilePoints::of(one.clone(), [1, 2]),
        ],
        revision: 0,
    };
    points.moved(&one, &two);
    assert_eq!(points.files, [FilePoints::of(two.clone(), [1, 2])]);
    points.forget(Path::new("/work"));
    assert!(points.is_empty());
}

#[test]
fn the_files_that_got_one_last_are_kept() {
    let (place, mut driven) = python("most");
    let old =
        (0..MOST).map(|number| FilePoints::of(PathBuf::from(format!("/work/{number}.py")), [0]));
    driven.workspace.editor.borrow_mut().breakpoints.files = old.collect();
    driven.click_number(3);
    assert_eq!(driven.points(&place, "tide.py"), [3]);
    let editor = driven.workspace.editor.borrow();
    let files = &editor.breakpoints.files;
    assert_eq!(files.len(), MOST);
    assert_eq!(files[1].path, Path::new("/work/0.py"));
    assert!(
        files
            .iter()
            .all(|file| file.path != Path::new("/work/199.py"))
    );
}

#[test]
fn a_breakpoint_whose_line_is_empty_by_now_can_be_taken_away() {
    let (place, mut driven) = python("emptied");
    driven.click_number(7);
    for _ in 0..6 {
        driven.key(Key::Down);
    }
    for _ in 0.."print(tide(312))".len() {
        driven.key(Key::Delete);
    }
    assert_eq!(driven.points(&place, "tide.py"), [7]);
    driven.click_number(7);
    assert!(driven.points(&place, "tide.py").is_empty());
    // But it does not come back there.
    driven.click_number(7);
    assert!(driven.points(&place, "tide.py").is_empty());
}

#[test]
fn a_change_from_elsewhere_reaches_the_session() {
    let (place, mut driven) = python("outside");
    driven.click_number(4);
    let editor = std::rc::Rc::clone(&driven.workspace.editor);
    driven.send(&Event::Tick);
    // Another program writes a line at the top of the file, and no cursor moves
    // for that.
    let text = format!("# One\n{PROGRAM}");
    let file = TextFile::decode(text.as_bytes()).expect("a text");
    {
        let documents: Vec<_> = editor.borrow().documents().collect();
        documents[0].borrow_mut().view.reload(file);
    }
    let mut editor = editor.borrow_mut();
    editor.session_due = None;
    assert!(editor.follow_breakpoints());
    assert!(editor.session_due.is_some());
    assert_eq!(editor.breakpoints.lines(&place.join("tide.py")), [4]);
}

#[test]
fn the_user_adds_a_debugger_for_another_language() {
    let place = folder("breakpoints-own", &[("app/a.lua", "print(1)\n")]);
    let mut windows = started(&place, None, &[place.join("app/a.lua")], Language::German);
    let mut driven = windows.pop().expect("a window");
    driven.click_number(1);
    assert!(driven.points(&place, "app/a.lua").is_empty());
    let (own, _) = FILE.rsplit_once('/').expect("a folder");
    let file = format!("{own}/debuggers/mine.toml");
    place.write(
        &file,
        "name = \"Mine\"\nlanguages = [\"lua\"]\ncommand = \"mine\"\n",
    );
    driven.send(&Event::SettingsChanged);
    driven.click_number(1);
    assert_eq!(driven.points(&place, "app/a.lua"), [1]);
    // What is wrong in such a file is told, and one without a command is none.
    place.write(&file, "name = \"Mine\"\nlanguages = [\"lua\"]\nspeed = 1\n");
    driven.send(&Event::SettingsChanged);
    let bar = driven.notice();
    assert!(
        bar.starts_with("mine.toml, Zeile 3: Unbekanntes Feld: speed."),
        "{bar}"
    );
    assert!(!driven.workspace.takes_breakpoints());
    // A new one shows all that it can say.
    assert!(driven.run(Command::AddDebugger));
    assert_eq!(driven.selected().0, "my-debugger.toml");
    assert_eq!(driven.whole_text(), debuggers::new_file(Language::German));
}
