//! The mouse over the terminals: selecting, scrolling, the head of the
//! island, and programs that ask for the mouse themselves.

use super::*;
use crate::frame::Glyph;
use crate::testing::turn;
use crate::ui::{PointerShape, Wheel, WheelUnit};
use crate::workspace::driven::PRESS;
use crate::workspace::lower::Lower;

/// The width of a cell in the window of the tests.
const CELL: f32 = 8.0;

impl Driven {
    /// The middle of the cell `column` in line `row` of those that show.
    fn cell(&self, column: u8, row: u8) -> (f32, f32) {
        let places = self.island();
        (
            places.text.x + (f32::from(column) + 0.5) * CELL,
            places.text.y + (f32::from(row) + 0.5) * places.line,
        )
    }

    /// The left edge of that cell, where a selection of characters begins.
    fn before(&self, column: u8, row: u8) -> (f32, f32) {
        let (x, y) = self.cell(column, row);
        (x - CELL / 2.0, y)
    }

    fn mouse_with(&mut self, action: MouseAction, at: (f32, f32), shift: bool) -> bool {
        self.send(&Event::Mouse {
            action,
            x: at.0,
            y: at.1,
            modifiers: Modifiers {
                shift,
                ..Modifiers::default()
            },
        })
    }

    /// Copies what is selected; empty when nothing is.
    fn copied(&mut self) -> String {
        self.platform.clipboard = None;
        self.run(Command::Copy);
        self.platform.clipboard.take().unwrap_or_default()
    }
}

fn middle(area: Rect) -> (f32, f32) {
    (area.x + area.width / 2.0, area.y + area.height / 2.0)
}

#[test]
fn a_drag_selects_characters_and_a_copy_takes_them() {
    let (_place, mut driven) = Driven::with_terminal("drag");
    driven.says(0, "one two\r\nthree");
    let (from, to) = (driven.before(4, 0), driven.before(3, 1));
    driven.drag(from, to);
    let copies = |driven: &Driven| driven.workspace.of_shortcut(Command::Copy, true).is_some();
    assert!(copies(&driven));
    assert!(driven.workspace.has_selection());
    assert_eq!(driven.copied(), "two\nthr");
    // Once copied it is gone, so that the key stops the program again.
    assert!(!copies(&driven));
    assert_eq!(driven.copied(), "");
    // Backwards it is the same.
    driven.drag(to, from);
    assert_eq!(driven.copied(), "two\nthr");
    // A press alone selects nothing, and with Shift it selects from there on.
    driven.click(from.0, from.1);
    assert_eq!(driven.copied(), "");
    driven.click(from.0, from.1);
    driven.mouse_with(PRESS, to, true);
    driven.mouse_with(MouseAction::Release, to, true);
    assert_eq!(driven.copied(), "two\nthr");
    // The other keys for the clipboard.
    driven.drag(from, to);
    driven.key_with(Key::Insert, false, true, false);
    assert_eq!(driven.platform.clipboard.as_deref(), Some("two\nthr"));
    // Who types selects nothing any more.
    driven.drag(from, to);
    driven.typed("x");
    assert_eq!(driven.copied(), "");
    driven.run(Command::SelectAll);
    assert_eq!(driven.copied().trim_end(), "one two\nthree");
    // A drag that left the island goes on.
    driven.mouse(PRESS, from.0, from.1);
    driven.mouse(MouseAction::Drag, 5.0, 5.0);
    driven.mouse(MouseAction::Release, 5.0, 5.0);
    assert_eq!(driven.copied(), "one ");
}

/// Where the settings ask for it, and the selection stays.
#[test]
fn a_selection_can_be_copied_when_the_button_goes_up() {
    let (_place, _, mut driven) = shell_with("copies", "copy_on_select = true\n");
    driven.says(0, "one two\r\nthree");
    let (from, to) = (driven.before(4, 0), driven.before(3, 1));
    let there = |driven: &mut Driven| driven.platform.clipboard.take();
    driven.mouse(PRESS, from.0, from.1);
    driven.mouse(MouseAction::Drag, to.0, to.1);
    assert_eq!(there(&mut driven), None);
    driven.mouse(MouseAction::Release, to.0, to.1);
    assert_eq!(there(&mut driven).as_deref(), Some("two\nthr"));
    assert!(driven.workspace.has_selection());
    // A word by a double click as well, and nothing for a press alone.
    let press = MouseAction::Press { clicks: 2 };
    driven.mouse(press, from.0, from.1);
    driven.mouse(MouseAction::Release, from.0, from.1);
    assert_eq!(there(&mut driven).as_deref(), Some("two"));
    driven.click(to.0, to.1);
    assert_eq!(there(&mut driven), None);
    // Usually it waits for the command.
    let (_place, mut driven) = Driven::with_terminal("copies-not");
    driven.says(0, "one two");
    driven.drag(driven.before(0, 0), driven.before(3, 0));
    assert_eq!(there(&mut driven), None);
    assert!(driven.workspace.has_selection());
}

/// Every terminal follows the settings, a new one and those that are there.
#[test]
fn a_terminal_keeps_as_many_lines_as_the_settings_say() {
    let (_place, _, mut driven) = shell_with("lines", "terminal_scrollback = 20\n");
    let kept = |driven: &Driven| {
        let tab = driven.workspace.terminals.active().expect("a terminal");
        let emulator = tab.terminal.look();
        emulator.screen.lines().count() - usize::from(driven.island().size.rows)
    };
    let many = "line\r\n".repeat(300);
    driven.says(0, &many);
    assert_eq!(kept(&driven), 20);
    driven.set_to("terminal_scrollback", Value::Float(5.0));
    assert_eq!(kept(&driven), 5);
    driven.set_to("terminal_scrollback", Value::Float(50.0));
    driven.says(0, &many);
    assert_eq!(kept(&driven), 50);
}

#[test]
fn a_service_of_the_system_gets_a_selection_also_without_a_file() {
    let mut driven = Driven::of(Workspace::new());
    driven.run(Command::NewTerminal);
    driven.says(0, "one");
    assert!(!driven.workspace.has_selection());
    let (from, to) = (driven.before(0, 0), driven.before(3, 0));
    driven.drag(from, to);
    assert!(driven.workspace.has_selection());
    driven.workspace.keys = Keys::Text;
    assert!(!driven.workspace.has_selection());
}

#[test]
fn a_double_click_takes_a_word_and_the_third_press_the_line() {
    let (_place, mut driven) = Driven::with_terminal("words");
    driven.says(
        0,
        "at C:\\a\\b.rs:12 (\u{201C}one\u{201D}) \u{2502}x\r\nlast one",
    );
    let press = |driven: &mut Driven, column: u8, row: u8, clicks: u32| {
        let at = driven.cell(column, row);
        driven.mouse(MouseAction::Press { clicks }, at.0, at.1);
        driven.mouse(MouseAction::Release, at.0, at.1);
        driven.copied()
    };
    // A path with its line is one word, brackets and quotation marks are not
    // of it.
    assert_eq!(press(&mut driven, 5, 0, 2), "C:\\a\\b.rs:12");
    assert_eq!(press(&mut driven, 19, 0, 2), "one");
    assert_eq!(press(&mut driven, 16, 0, 2), "(");
    assert_eq!(press(&mut driven, 25, 0, 2), "x");
    let line = "at C:\\a\\b.rs:12 (\u{201C}one\u{201D}) \u{2502}x";
    assert_eq!(press(&mut driven, 5, 0, 3), line);
    // Beyond the end of a line there is nothing to take.
    assert_eq!(press(&mut driven, 60, 1, 2).trim(), "");
    // A drag goes on by words, and the first one stays.
    let (from, to) = (driven.cell(6, 1), driven.cell(19, 0));
    driven.mouse(MouseAction::Press { clicks: 2 }, from.0, from.1);
    driven.mouse(MouseAction::Drag, to.0, to.1);
    driven.mouse(MouseAction::Release, to.0, to.1);
    assert_eq!(driven.copied(), "one\u{201D}) \u{2502}x\nlast one");
}

#[test]
fn a_selection_stays_on_its_lines_while_more_come() {
    let (_place, mut driven) = Driven::with_terminal("stays");
    driven.says(0, "one two\r\n");
    let (from, to) = (driven.before(4, 0), driven.before(7, 0));
    driven.drag(from, to);
    let lines: String = (0..60).map(|line| format!("{line}\r\n")).collect();
    driven.says(0, &lines);
    assert_eq!(driven.copied(), "two");
}

#[test]
fn a_drag_beyond_an_edge_scrolls() {
    let (_place, mut driven) = Driven::with_terminal("beyond");
    let lines: String = (0..60).map(|line| format!("{line}\r\n")).collect();
    driven.says(0, &lines);
    let places = driven.island();
    let top = (driven.before(0, 0).0, places.text.y - 1.0);
    let from = driven.before(2, 1);
    driven.mouse(PRESS, from.0, from.1);
    driven.mouse(MouseAction::Drag, top.0, top.1);
    let shown = driven.lines()[0].clone();
    let viewport = driven.workspace.islands(&whole_window());
    let workspace = &mut driven.workspace;
    // It waits for its time.
    let wait = workspace.terminal_wait(Instant::now()).expect("a wait");
    assert!(wait <= PACE);
    assert!(!workspace.drag_terminal_on(Instant::now(), &viewport) || wait.is_zero());
    let mut now = Instant::now();
    for _ in 0..100 {
        now += PACE;
        workspace.drag_terminal_on(now, &viewport);
    }
    assert_eq!(driven.lines()[0], "0");
    assert_ne!(shown, "0");
    // Back inside it stops.
    let inside = driven.before(1, 2);
    driven.mouse(MouseAction::Drag, inside.0, inside.1);
    assert_eq!(driven.workspace.terminal_wait(now), None);
    // The other way down to the end, and no further.
    let below = places.text.y + places.text.height + 3.0 * places.line;
    driven.mouse(MouseAction::Drag, top.0, below);
    for _ in 0..100 {
        now += PACE;
        driven.workspace.drag_terminal_on(now, &viewport);
    }
    driven.mouse(MouseAction::Release, top.0, below);
    assert_eq!(driven.lines().last().map(String::as_str), Some("59"));
    assert!(driven.copied().trim_end().ends_with("58\n59"));
    assert_eq!(driven.workspace.terminal_wait(now), None);
}

#[test]
fn the_wheel_and_the_keys_scroll_back_and_typing_returns() {
    let (_place, mut driven) = Driven::with_terminal("scrolls");
    let lines: String = (0..100).map(|line| format!("{line}\r\n")).collect();
    driven.says(0, &lines);
    let at = driven.cell(3, 3);
    let last = driven.lines();
    let first = |driven: &Driven| driven.lines()[0].parse::<i32>().expect("a number");
    let end = first(&driven);
    // Down it goes no further.
    assert!(!driven.send(&turn(3.0, at.0, at.1)));
    assert!(driven.send(&turn(-3.0, at.0, at.1)));
    assert_eq!(first(&driven), end - 3);
    // A part of a notch waits for the rest of it.
    assert!(!driven.send(&turn(-0.6, at.0, at.1)));
    assert!(driven.send(&turn(-0.6, at.0, at.1)));
    assert_eq!(first(&driven), end - 4);
    // The lines stay where they are while more come.
    driven.says(0, "100\r\n101\r\n");
    assert_eq!(first(&driven), end - 4);
    // The keys go by pages and to the ends.
    let page = i32::from(driven.island().size.rows) - 1;
    driven.key_with(Key::PageUp, true, false, false);
    assert_eq!(first(&driven), end - 4 - page);
    driven.key_with(Key::Home, true, true, false);
    assert_eq!(first(&driven), 0);
    driven.key_with(Key::PageDown, true, false, false);
    assert_eq!(first(&driven), page);
    driven.key_with(Key::End, true, true, false);
    assert_eq!(first(&driven), end + 2);
    // None of these was for the program, and typing shows its last line.
    assert_eq!(driven.says(0, ""), "");
    driven.key_with(Key::Home, true, true, false);
    driven.typed("x");
    assert_eq!(first(&driven), end + 2);
    assert_ne!(driven.lines(), last);
}

#[test]
fn the_scroll_bar_goes_through_the_lines() {
    let (_place, mut driven) = Driven::with_terminal("bar");
    let lines: String = (0..100).map(|line| format!("{line}\r\n")).collect();
    driven.says(0, &lines);
    let places = driven.island();
    let bar = places.area.x + places.area.width - 6.0;
    let thumbs = |driven: &mut Driven| {
        let palette = whole_window().palette();
        let frame = driven.workspace.frame(&whole_window());
        let quads = frame.overlay.quads.iter();
        let thumbs = [palette.thumb, palette.thumb_held];
        quads.filter(|quad| thumbs.contains(&quad.color)).count()
    };
    // What the program says is no scrolling, so that no bar flickers.
    driven.workspace.bars.run_out();
    driven.send(&Event::Tick);
    driven.says(0, "more\r\n");
    let number = driven.workspace.terminals.tabs[0].number;
    driven.send(&Event::Terminal(number));
    assert_eq!(thumbs(&mut driven), 0);
    driven.mouse(PRESS, bar, places.text.y + 4.0);
    assert_eq!(driven.lines()[0], "0");
    assert_eq!(thumbs(&mut driven), 1);
    driven.mouse(MouseAction::Drag, bar, 2000.0);
    driven.mouse(MouseAction::Release, bar, 2000.0);
    assert_eq!(driven.lines().last().map(String::as_str), Some("more"));
    // Nothing of it is a press on the lines.
    assert!(!driven.workspace.has_terminal_selection());
}

#[test]
fn a_program_that_asks_for_the_mouse_gets_it() {
    let (_place, mut driven) = Driven::with_terminal("program");
    driven.says(0, "one two\x1B[?1002h\x1B[?1006h");
    let (from, to) = (driven.cell(1, 0), driven.cell(4, 2));
    driven.drag(from, to);
    let told = driven.says(0, "");
    assert_eq!(told, "\x1B[<0;2;1M\x1B[<32;5;3M\x1B[<0;5;3m");
    // A move inside of one cell is none.
    driven.mouse(PRESS, from.0, from.1);
    driven.mouse(MouseAction::Drag, from.0 + 2.0, from.1 + 2.0);
    driven.mouse(MouseAction::Release, from.0, from.1);
    assert_eq!(driven.says(0, ""), "\x1B[<0;2;1M\x1B[<0;2;1m");
    assert!(!driven.workspace.has_terminal_selection());
    // Let go outside of the island, it learns of the end.
    driven.mouse(PRESS, from.0, from.1);
    driven.mouse(MouseAction::Release, 1.0, 1.0);
    assert_eq!(driven.says(0, ""), "\x1B[<0;2;1M\x1B[<0;1;1m");
    // With Shift the mouse is for the terminal.
    let (from, to) = (driven.before(4, 0), driven.before(7, 0));
    driven.mouse_with(PRESS, from, true);
    driven.mouse_with(MouseAction::Drag, to, true);
    driven.mouse_with(MouseAction::Release, to, true);
    assert_eq!(driven.says(0, ""), "");
    assert_eq!(driven.copied(), "two");
    // The wheel comes by notches and not by lines.
    let at = driven.cell(0, 0);
    let notches = |down: f32| Event::Scroll {
        wheel: Wheel {
            down,
            right: 0.0,
            unit: WheelUnit::Notches(3.0),
        },
        x: at.0,
        y: at.1,
    };
    driven.send(&notches(-1.0));
    driven.send(&notches(2.0));
    let up = "\x1B[<64;1;1M";
    let down = "\x1B[<65;1;1M";
    assert_eq!(driven.says(0, ""), format!("{up}{down}{down}"));
    // Every move only for a program that asks for all.
    let moved = |driven: &mut Driven, column: u8| {
        let at = driven.cell(column, 1);
        driven.send(&Event::Pointer(Some(at)));
        driven.says(0, "")
    };
    assert_eq!(moved(&mut driven, 3), "");
    driven.says(0, "\x1B[?1003h");
    assert_eq!(moved(&mut driven, 3), "\x1B[<35;4;2M");
    // Nothing behind an open box, and nothing over the head.
    driven.run(Command::CommandPalette);
    assert_eq!(moved(&mut driven, 4), "");
    driven.key(Key::Escape);
    let head = driven.island().area;
    driven.send(&Event::Pointer(Some((head.x + 300.0, head.y + 5.0))));
    assert_eq!(driven.says(0, ""), "");
}

/// Nobody asks for the mouse once the program is gone, and what it wrote can be scrolled and
/// selected like any other text.
#[test]
fn a_program_that_ended_leaves_the_mouse_to_the_terminal() {
    let (_place, mut driven) = Driven::with_terminal("left");
    let lines: String = (0..60).map(|line| format!("line {line}\r\n")).collect();
    driven.says(0, &format!("{lines}\x1B[?1003;1006h"));
    driven.ends(0);
    let first = driven.lines()[0].clone();
    let (from, to) = (driven.before(0, 0), driven.before(4, 0));
    driven.drag(from, to);
    assert!(driven.workspace.has_terminal_selection());
    assert_eq!(driven.copied(), first[..4]);
    let at = driven.cell(0, 0);
    driven.send(&turn(-3.0, at.0, at.1));
    assert_ne!(driven.lines()[0], first);
}

/// The lines of a program that fills the screen are counted behind those of the past, which
/// can get more or fewer behind it when the window gets lower or higher.
#[test]
fn what_is_selected_in_a_program_that_fills_the_screen_goes_at_another_height() {
    let (_place, mut driven) = Driven::with_terminal("height");
    driven.says(0, &numbered(0, 60));
    driven.says(0, &format!("\x1B[?1049h\x1B[H{}", numbered(100, 103)));
    let (from, to) = (driven.before(0, 1), driven.before(4, 1));
    driven.drag(from, to);
    assert!(driven.workspace.has_terminal_selection());
    let lower = Viewport {
        height: 600,
        ..whole_window()
    };
    driven.workspace.frame(&lower);
    // Else it would lie on lines of the past, which can be empty.
    assert!(driven.workspace.terminals.tabs[0].selection.is_none());
}

/// A program can say that its frame is not whole yet, and then say nothing any more. What
/// there is shows after a while all the same.
#[test]
fn a_frame_that_never_gets_whole_shows_after_a_while() {
    let (_place, mut driven) = Driven::with_terminal("whole");
    let number = driven.workspace.terminals.tabs[0].number;
    driven.workspace.frame(&whole_window());
    driven.platform.wake = None;
    driven.says(0, "\x1B[?2026hone");
    assert!(!driven.send(&Event::Terminal(number)));
    let wait = driven.platform.wake.expect("a wait");
    assert!(wait <= Duration::from_millis(150), "{wait:?}");
    assert!(!driven.send(&Event::Tick) || wait.is_zero());
    driven.workspace.terminals.waits_until = Some(Instant::now());
    assert!(driven.send(&Event::Tick));
    assert!(!driven.send(&Event::Tick));
    // One that ends in time shows at once.
    driven.says(0, "\x1B[?2026h\rtwo\x1B[?2026l");
    assert!(driven.send(&Event::Terminal(number)));
}

#[test]
fn the_wheel_is_the_arrows_in_a_program_that_fills_the_screen() {
    let (_place, mut driven) = Driven::with_terminal("arrows");
    driven.says(0, "\x1B[?1049h\x1B[?1007h");
    let at = driven.cell(0, 0);
    driven.send(&turn(-2.0, at.0, at.1));
    driven.send(&turn(1.0, at.0, at.1));
    let up = "\x1B[A";
    let down = "\x1B[B";
    assert_eq!(driven.says(0, ""), format!("{up}{up}{down}"));
    // Its keys are its own there: the screen has no lines above it.
    driven.key_with(Key::PageUp, true, false, false);
    assert_eq!(driven.says(0, "\x1B[?1007l"), "\x1B[5;2~");
    driven.send(&turn(-2.0, at.0, at.1));
    assert_eq!(driven.says(0, ""), "");
}

#[test]
fn the_head_has_tabs_and_buttons() {
    let (_place, mut driven) = Driven::with_terminal("head");
    let press = |driven: &mut Driven, area: Rect| {
        let (x, y) = middle(area);
        driven.click(x, y);
    };
    let add = driven.island().add;
    press(&mut driven, add);
    let add = driven.island().add;
    press(&mut driven, add);
    assert_eq!(driven.terminals(), ["One", "One 2", "[One 3]"]);
    // A press on a name shows that terminal.
    let tab = |driven: &mut Driven, index: usize| {
        let head = driven.island().area;
        let frame = driven.workspace.frame(&whole_window());
        let is_in_head =
            |glyph: &&Glyph| glyph.x > head.x && (head.y..head.y + 28.0).contains(&glyph.baseline);
        let glyphs: Vec<Glyph> = frame.glyphs.iter().filter(is_in_head).copied().collect();
        let of = |sign: char| {
            let mut found = glyphs.iter().filter(|glyph| glyph.character == sign);
            let glyph = found.nth(index).expect("a sign");
            (glyph.x + 2.0, glyph.baseline - 2.0)
        };
        (of('O'), of('\u{D7}'))
    };
    let (name, _) = tab(&mut driven, 0);
    driven.click(name.0, name.1);
    assert_eq!(driven.terminals(), ["[One]", "One 2", "One 3"]);
    // Its cross closes it, and the second press of a double click not the next
    // one, which stands there now.
    let (_, cross) = tab(&mut driven, 1);
    driven.click(cross.0, cross.1);
    assert_eq!(driven.terminals(), ["[One]", "One 3"]);
    driven.mouse(MouseAction::Press { clicks: 2 }, cross.0, cross.1);
    driven.mouse(MouseAction::Release, cross.0, cross.1);
    assert_eq!(driven.terminals(), ["[One]", "One 3"]);
    driven.click(cross.0, cross.1);
    assert_eq!(driven.terminals(), ["[One]"]);
    // So does the middle button.
    let add = driven.island().add;
    press(&mut driven, add);
    let (name, _) = tab(&mut driven, 0);
    driven.send(&Event::MiddlePress {
        x: name.0,
        y: name.1,
    });
    assert_eq!(driven.terminals(), ["[One 2]"]);
    // The list of the shells opens below its button.
    let more = driven.island().more;
    press(&mut driven, more);
    let (entries, at) = driven.platform.menus.pop().expect("a menu");
    assert_eq!((entries.len(), at), (2, (more.x, more.y + more.height)));
    driven.workspace.keys = Keys::Text;
    // The rest of the head gives the keys, and the last button hides all.
    let places = driven.island();
    driven.click(places.area.x + 500.0, places.area.y + 5.0);
    assert!(driven.workspace.is_in(Lower::Terminals));
    driven.click(
        places.area.x + places.area.width - 14.0,
        places.area.y + 14.0,
    );
    assert!(!driven.workspace.shows(Lower::Terminals));
    assert_eq!(driven.workspace.keys, Keys::Text);
    assert_eq!(driven.terminals(), ["[One 2]"]);
}

#[test]
fn the_secondary_button_opens_a_menu_and_keeps_the_selection() {
    let (_place, mut driven) = Driven::with_terminal("menu-mouse");
    driven.says(0, "one two");
    let (from, to) = (driven.before(0, 0), driven.before(3, 0));
    driven.drag(from, to);
    driven.workspace.keys = Keys::Text;
    let at = driven.cell(1, 0);
    let shape = |driven: &Driven, at: (f32, f32)| {
        driven.workspace.pointer_shape(at.0, at.1, &whole_window())
    };
    assert_eq!(shape(&driven, at), PointerShape::Text);
    let head = driven.island().add;
    assert_eq!(shape(&driven, middle(head)), PointerShape::Arrow);
    driven.send(&Event::ContextMenu(Some(at)));
    assert!(driven.workspace.is_in(Lower::Terminals));
    let (entries, place) = driven.platform.menus.pop().expect("a menu");
    assert_eq!(place, at);
    let commands = |entries: &[MenuEntry]| -> Vec<(Command, bool)> {
        let commands = entries.iter().filter_map(|entry| match entry {
            MenuEntry::Command {
                command, can_run, ..
            } => Some((*command, *can_run)),
            _ => None,
        });
        commands.collect()
    };
    let expected = [
        (Command::Copy, true),
        (Command::Paste, true),
        (Command::SelectAll, true),
        (Command::NewTerminal, true),
        (Command::ClearTerminal, true),
        (Command::CloseTerminal, true),
        (Command::ToggleTerminal, true),
    ];
    assert_eq!(commands(&entries), expected);
    assert_eq!(driven.copied(), "one");
    // From the keyboard it opens below the head.
    driven.send(&Event::ContextMenu(None));
    let (entries, at) = driven.platform.menus.pop().expect("a menu");
    assert_eq!(commands(&entries)[0], (Command::Copy, false));
    let places = driven.island();
    assert!(places.area.x < at.0 && places.area.y <= at.1);
}

/// The lines `from..to`, each with its number, and an empty one behind each.
fn numbered(from: usize, to: usize) -> String {
    (from..to)
        .map(|line| format!("line{line}\r\n\r\n"))
        .collect()
}

#[test]
fn a_double_click_on_an_empty_line_of_the_past_selects_nothing() {
    let (_place, mut driven) = Driven::with_terminal("empty-line");
    driven.says(0, &numbered(0, 60));
    driven.key_with(Key::PageUp, true, false, false);
    let lines = driven.lines();
    let empty = lines
        .iter()
        .position(String::is_empty)
        .expect("one of them");
    let row = u8::try_from(empty).expect("a row that shows");
    for clicks in [2, 3] {
        let at = driven.cell(3, row);
        driven.mouse(MouseAction::Press { clicks }, at.0, at.1);
        driven.mouse(MouseAction::Release, at.0, at.1);
        assert_eq!(driven.copied(), "");
    }
    // A word that is dragged over such lines goes on to the next one.
    let full = if empty == 0 { 1 } else { empty - 1 };
    let from = driven.cell(1, u8::try_from(full).expect("a row"));
    let to = driven.cell(1, u8::try_from(full + 2).expect("a row"));
    driven.mouse(MouseAction::Press { clicks: 2 }, from.0, from.1);
    for row in [full + 1, full + 2] {
        let at = driven.cell(1, u8::try_from(row).expect("a row"));
        driven.mouse(MouseAction::Drag, at.0, at.1);
    }
    driven.mouse(MouseAction::Release, to.0, to.1);
    let copied = format!("{}\n\n{}", lines[full], lines[full + 2]);
    assert_eq!(driven.copied(), copied);
}

#[test]
fn what_is_selected_goes_when_the_lines_get_other_numbers() {
    let (_place, mut driven) = Driven::with_terminal("renumbered");
    driven.says(0, &numbered(0, 60));
    let select = |driven: &mut Driven, row: u8| {
        let (from, to) = (driven.before(0, row), driven.before(9, row));
        driven.drag(from, to);
    };
    let stops = |driven: &mut Driven| {
        let command = driven.workspace.of_shortcut(Command::Copy, true);
        assert_eq!(command, None, "the key is for the program");
        assert_eq!(driven.copied(), "");
    };
    let widths = [900, 700, 1200];
    let show = |driven: &mut Driven, width: u32| {
        let window = Viewport {
            width,
            ..whole_window()
        };
        driven.workspace.frame(&window);
    };
    // On the screen and in the past, in windows that get narrower and wider.
    for is_back in [false, true] {
        for width in widths {
            show(&mut driven, 1000);
            if is_back {
                driven.key_with(Key::PageUp, true, false, false);
            }
            select(&mut driven, 0);
            select(&mut driven, 1);
            assert!(driven.workspace.has_selection() || driven.lines()[1].is_empty());
            select(&mut driven, 0);
            select(&mut driven, 2);
            show(&mut driven, width);
            stops(&mut driven);
            // Nor does a press with Shift go on from there.
            let at = driven.before(3, 1);
            driven.mouse_with(MouseAction::Press { clicks: 1 }, at, true);
            driven.mouse_with(MouseAction::Release, at, true);
            stops(&mut driven);
            let at = driven.before(5, 1);
            driven.mouse_with(MouseAction::Press { clicks: 1 }, at, true);
            driven.mouse_with(MouseAction::Release, at, true);
            assert!(driven.copied().len() <= 2);
            driven.workspace.terminals.tabs[0].first = None;
        }
    }
    show(&mut driven, 1000);
    // After Clear Terminal, and when a program has the past forgotten.
    driven.key_with(Key::PageUp, true, false, false);
    driven.run(Command::SelectAll);
    driven.run(Command::ClearTerminal);
    stops(&mut driven);
    driven.says(0, &numbered(0, 60));
    driven.run(Command::SelectAll);
    assert!(driven.workspace.has_selection());
    driven.says(0, "\x1B[3J");
    stops(&mut driven);
    // What is cleared can still be on the screen then.
    driven.says(0, "\r\nabcdefghij\r\n");
    let shown = driven.lines();
    let row = shown.iter().position(|line| line == "abcdefghij");
    select(
        &mut driven,
        u8::try_from(row.expect("the line")).expect("a row"),
    );
    assert!(driven.workspace.has_selection());
    driven.run(Command::ClearTerminal);
    stops(&mut driven);
}

/// The key would stop the program the next time.
#[test]
fn what_the_clipboard_does_not_take_stays_selected() {
    let (_place, mut driven) = Driven::with_terminal("taken");
    driven.says(0, "abcdefghij\r\n");
    let shown = driven.lines();
    let row = shown.iter().position(|line| line.ends_with("abcdefghij"));
    let row = u8::try_from(row.expect("the line")).expect("a row");
    let (from, to) = (driven.before(0, row), driven.before(3, row));
    driven.drag(from, to);
    driven.platform.clipboard_is_taken = true;
    assert!(!driven.run(Command::Copy));
    assert!(driven.workspace.has_selection());
    driven.platform.clipboard_is_taken = false;
    assert_eq!(driven.copied().len(), 3);
    assert!(!driven.workspace.has_selection());
}

#[test]
fn a_terminal_that_is_scrolled_back_stays_there_at_another_width() {
    let (_place, mut driven) = Driven::with_terminal("back");
    // Short lines, which break nowhere anew.
    let lines: String = (0..90).map(|line| format!("line{line}\r\n")).collect();
    driven.says(0, &lines);
    driven.key_with(Key::PageUp, true, false, false);
    let shown = driven.lines();
    assert_ne!(shown[0], "line0");
    for width in [800, 1100, 1000] {
        let window = Viewport {
            width,
            ..whole_window()
        };
        driven.workspace.frame(&window);
        assert_eq!(driven.lines(), shown, "{width}");
    }
    // At the end it stays at the end.
    driven.typed("x");
    let last = driven.lines();
    driven.workspace.frame(&Viewport {
        width: 800,
        ..whole_window()
    });
    assert_eq!(driven.lines(), last);
}

/// Lines that take two rows only in the narrow window: as far from the end there
/// is nothing in the wide one, so the first line shows, and the wheel goes on
/// from that.
#[test]
fn a_terminal_that_is_scrolled_back_has_an_end_at_every_width() {
    let (_place, mut driven) = Driven::with_terminal("back-end");
    let long: String = (0..40).map(|line| format!("{line:-<90}\r\n")).collect();
    let show = |driven: &mut Driven, width: u32| {
        let window = Viewport {
            width,
            ..whole_window()
        };
        driven.workspace.frame(&window);
    };
    driven.says(0, "\x1B[3J\x1B[2J\x1B[H");
    show(&mut driven, 700);
    driven.says(0, &long);
    for _ in 0..20 {
        driven.key_with(Key::PageUp, true, false, false);
    }
    show(&mut driven, 1200);
    let is_line = |driven: &Driven, number: usize| {
        let shown = driven.lines();
        shown[0].starts_with(&format!("{number}-"))
    };
    assert!(is_line(&driven, 0), "{:?}", driven.lines()[0]);
    let at = driven.cell(3, 1);
    driven.send(&turn(3.0, at.0, at.1));
    assert!(is_line(&driven, 3), "{:?}", driven.lines()[0]);
}
