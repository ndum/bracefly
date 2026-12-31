//! A window in which somebody does whatever comes to their mind: every command, every key,
//! typing and what an input method composes, the mouse anywhere, files that other programs
//! change, and work in the background that ends in any order. Nothing of it may end the
//! editor, what holds for the tabs and the texts holds after every step, and an end without a
//! goodbye loses no text.

use super::Workspace;
use super::describing_tests::described;
use super::driven::{Driven, FILE, close_at_once, crash, folder, started, whole_window};
use super::outside::Outside;
use super::tests::pause_passes;
use crate::commands::PALETTE;
use crate::composition::Composition;
use crate::frame::Viewport;
use crate::testing::{Later, Place, Random, glyphs_of, quads_of, turn};
use crate::ui::{
    App, Binding, Command, Event, Key, Language, MenuEntry, Modifiers, MouseAction, SaveChoice,
    Wheel, WheelUnit,
};

/// What the palette does not list, or not always.
const OTHERS: &[Command] = &[
    Command::SelectAll,
    Command::Cut,
    Command::Copy,
    Command::Paste,
    Command::Undo,
    Command::Redo,
    Command::ScrollToStart,
    Command::ScrollToEnd,
    Command::ScrollPageUp,
    Command::ScrollPageDown,
    Command::AddCursorAbove,
    Command::AddCursorBelow,
    Command::AddNextOccurrence,
    Command::NextTab,
    Command::PreviousTab,
    Command::SwitchTab,
    Command::SwitchTabBack,
    Command::NextTerminal,
    Command::PreviousTerminal,
    Command::StartShell(0),
    Command::StartShell(9),
    Command::ChooseRun(0),
    Command::ChooseRun(9),
    Command::InSelectionOrPreserveCase,
    Command::ToggleMatchCase,
    Command::ToggleWholeWords,
    Command::ToggleRegex,
    Command::ToggleInSelection,
    Command::ReplaceMatch,
    Command::ReplaceAll,
    Command::ExcludeMatch,
    Command::ReplaceInFolder,
    Command::NextResult,
    Command::PreviousResult,
    Command::Binding(Binding::DeleteToRowStart),
    Command::Binding(Binding::DeleteToLineEnd),
    Command::Binding(Binding::DeleteToMark),
    Command::Binding(Binding::Yank),
    Command::Binding(Binding::Transpose),
    Command::Binding(Binding::Capitalize),
    Command::Binding(Binding::SelectWord),
    Command::Binding(Binding::SelectLine),
    Command::Binding(Binding::SetMark),
    Command::Binding(Binding::SwapWithMark),
    Command::Binding(Binding::Center),
];

/// What one does in a text, for those who write more than they look around.
const IN_TEXT: &[Command] = &[
    Command::Undo,
    Command::Undo,
    Command::Redo,
    Command::Cut,
    Command::Paste,
    Command::SelectAll,
    Command::DuplicateLine,
    Command::DeleteLine,
    Command::MoveLineUp,
    Command::MoveLineDown,
    Command::IndentLines,
    Command::UnindentLines,
    Command::CompleteWord,
    Command::ShowParameters,
    Command::Format,
    Command::CommentLine,
    Command::BlockComment,
    Command::ExtendSelection,
    Command::ShrinkSelection,
    Command::AddNextOccurrence,
    Command::RemoveLastOccurrence,
    Command::SelectAllOccurrences,
    Command::AddCursorAbove,
    Command::AddCursorBelow,
    Command::Find,
    Command::FindNext,
    Command::FindPrevious,
    Command::Replace,
    Command::ReplaceMatch,
    Command::ReplaceAll,
    Command::ExcludeMatch,
    Command::ToggleInSelection,
    Command::OpenBeside,
    Command::OtherSide,
    Command::ToggleWrapping,
    Command::Save,
    Command::Binding(Binding::DeleteToRowStart),
    Command::Binding(Binding::DeleteToRowEnd),
    Command::Binding(Binding::DeleteToLineStart),
    Command::Binding(Binding::DeleteToLineEnd),
    Command::Binding(Binding::DeleteToMark),
    Command::Binding(Binding::DeleteSelection),
    Command::Binding(Binding::Yank),
    Command::Binding(Binding::Transpose),
    Command::Binding(Binding::Uppercase),
    Command::Binding(Binding::SelectWord),
    Command::Binding(Binding::SelectLine),
    Command::Binding(Binding::SelectToLineStart),
    Command::Binding(Binding::SelectToLineEnd),
    Command::Binding(Binding::SetMark),
    Command::Binding(Binding::SelectToMark),
    Command::Binding(Binding::SwapWithMark),
];

const KEYS: &[Key] = &[
    Key::Left,
    Key::Right,
    Key::Up,
    Key::Down,
    Key::Home,
    Key::End,
    Key::LineStart,
    Key::LineEnd,
    Key::PageUp,
    Key::PageDown,
    Key::Backspace,
    Key::Delete,
    Key::Enter,
    Key::Enter,
    Key::Tab,
    Key::Escape,
    Key::Insert,
    Key::Function(8),
];

const TYPED: &[&str] = &[
    "a",
    "one",
    "(",
    ")",
    "{",
    "}",
    "[",
    "\"",
    "'",
    "`",
    "<",
    ">",
    "/",
    "*",
    "#",
    ".",
    ",",
    ":",
    " ",
    "  ",
    "=",
    "-",
    "\u{E9}",
    "\u{6F22}",
    "\u{1F469}\u{200D}\u{1F4BB}",
    "e\u{301}",
    "fn ",
    "end",
    "x y",
    "\u{5D0}",
    "$",
    "\\",
];

pub(super) const FILES: &[(&str, &str)] = &[
    (
        "app/main.rs",
        "use std::fmt;\n\n/// One.\nstruct Tide {\n    height: f64,\n}\n\nimpl Tide {\n    \
         fn new(height: f64) -> Self {\n        Self { height }\n    }\n}\n\nfn main() {\n    \
         let tide = Tide::new(1.5);\n    println!(\"{}\", tide.height);\n}\n",
    ),
    (
        "app/notes.md",
        "# One\n\nA [link](main.rs) and ![picture](none.png).\n\n| a | b |\n|---|---|\n| 1 | 2 \
         |\n\n```rust\nfn a() {}\n```\n\n- [ ] one\n- two\n\n> quote\n",
    ),
    (
        "app/page.html",
        "<html>\n<head><style>a { color: red }</style></head>\n<body><script>let a = \
         `x${1}`;</script>\n<p class=\"one\">Text</p></body>\n</html>\n",
    ),
    (
        "app/data.json",
        "{\"a\": [1, 2, {\"b\": null}], \"c\": \"d\"}",
    ),
    (
        "app/wide.txt",
        "\u{6F22}\u{5B57}\tone\r\n\u{1F469}\u{200D}\u{1F4BB} \u{E9} e\u{301}\r\n\r\nlast one",
    ),
    ("app/mixed.txt", "one\r\ntwo\nthree\r\n\n\r\n"),
    (
        "app/progress.txt",
        "10 %\r20 %\rdone\n\r\none\r\n\rtwo\r\r\n",
    ),
    ("app/empty.txt", ""),
    (
        "app/sub/tool.py",
        "class Tool:\n    def run(self, name: str) -> int:\n        return len(name)\n\n\ntool = \
         Tool()\ntool.run(\"one\")\n",
    ),
    ("app/sub/list.yaml", "a:\n  - b\n  - c: d\n"),
    (
        "app/.editorconfig",
        "root = true\n[*.py]\nindent_size = 2\n",
    ),
    ("app/.gitignore", "*.log\n"),
    ("app/run.log", "one\n"),
];

/// The steps so far, which a failure prints.
struct Steps(Vec<String>);

impl Drop for Steps {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let first = self.0.len().saturating_sub(40);
            println!(
                "the last of {} steps:\n{}",
                self.0.len(),
                self.0[first..].join("\n")
            );
        }
    }
}

/// What a menu lets one choose.
fn commands_of(entries: &[MenuEntry]) -> Vec<Command> {
    let own = |entry: &MenuEntry| match entry {
        MenuEntry::Command {
            command, can_run, ..
        } => can_run.then_some(*command).into_iter().collect(),
        MenuEntry::Menu(_, entries) => commands_of(entries),
        MenuEntry::Separator => Vec::new(),
    };
    entries.iter().flat_map(own).collect()
}

/// The windows of an editor whose session and settings lie in `place`.
fn begin(place: &Place) -> Vec<Driven> {
    let session = place.join("own/session.toml");
    let paths = [place.join("app")];
    let mut windows = started(place, Some(session), &paths, Language::English);
    for driven in &mut windows {
        driven.send(&Event::Tick);
    }
    windows
}

/// Every text that the window has, with the name of its tab. One without changes goes
/// with the window when it has no file, as the licences, not yet one or no longer one.
fn texts(workspace: &Workspace) -> Vec<(String, String)> {
    let texts = workspace.tabs.iter().filter(|tab| {
        let doc = tab.doc();
        let has_file = doc.stamp.is_some() && doc.outside != Some(Outside::Gone);
        tab.page.is_none() && (doc.view.modified || has_file)
    });
    let mut texts: Vec<_> = texts
        .map(|tab| (tab.name(Language::English), tab.doc().view.text.to_string()))
        .collect();
    texts.sort();
    texts.dedup();
    texts
}

/// What holds after every step.
pub(super) fn check(driven: &mut Driven, size: &Viewport, looks: bool) {
    let workspace = &mut driven.workspace;
    let tabs = &workspace.tabs;
    assert!(tabs.is_empty() || tabs.active_index() < tabs.len());
    for side in tabs.sides() {
        let row = tabs.of(*side);
        assert!(tabs.is_empty() || tabs.shown(*side).is_some_and(|own| row.contains(&own)));
    }
    for tab in tabs.iter() {
        let doc = tab.doc();
        let view = &doc.view;
        let selected = view.selected().unwrap_or(view.cursor..view.cursor);
        for at in [view.cursor, selected.start, selected.end] {
            assert!(at <= view.text.len_bytes(), "{at}");
            assert_eq!(view.settled(at..at), at..at, "a place inside of something");
        }
    }
    let frame = workspace.frame(size);
    for quad in quads_of(&frame) {
        let area = quad.rect;
        let own = [area.x, area.y, area.width, area.height];
        assert!(own.iter().all(|own| own.is_finite()), "{own:?}");
        assert!(area.width >= 0.0 && area.height >= 0.0, "{own:?}");
    }
    for glyph in glyphs_of(&frame) {
        assert!(glyph.x.is_finite() && glyph.baseline.is_finite());
    }
    workspace.reuse(frame);
    if looks {
        described(workspace, size);
    }
}

/// One thing that somebody or something does; whoever `writes` stays in the texts more
/// often. Returns the events that come of it.
fn step(
    driven: &mut Driven,
    place: &Place,
    (size, writes): (&mut Viewport, bool),
    random: &mut Random,
) -> Vec<Event> {
    let names: Vec<&str> = FILES.iter().map(|(name, _)| *name).collect();
    #[expect(clippy::cast_precision_loss, reason = "a point of a window")]
    let mut point = || {
        let (width, height) = (size.width.max(1) as usize, size.height.max(1) as usize);
        (random.below(width) as f32, random.below(height) as f32)
    };
    let (at, other) = (point(), point());
    let mut modifiers = Modifiers::default();
    if random.below(3) == 0 {
        modifiers.shift = random.below(2) == 0;
        modifiers.control = random.below(3) == 0;
        modifiers.alt = random.below(3) == 0;
    }
    let mouse = |action, (x, y)| Event::Mouse {
        action,
        x,
        y,
        modifiers,
    };
    let clicks = 1 + u32::try_from(random.below(3)).unwrap_or(0);
    if writes && random.below(12) > 0 {
        return match random.below(12) {
            0..=4 => vec![Event::Command(random.pick(IN_TEXT))],
            5..=7 => vec![Event::Text(random.pick(TYPED).to_owned())],
            8..=10 => vec![Event::Key {
                key: random.pick(KEYS),
                modifiers,
            }],
            _ => vec![Event::OpenPaths {
                paths: vec![place.join(random.pick(&names))],
                wait: None,
                routed: false,
            }],
        };
    }
    match random.below(24) {
        0..=4 => vec![Event::Command(random.pick(PALETTE).command)],
        5 | 6 => vec![Event::Command(random.pick(OTHERS))],
        7..=9 => vec![Event::Text(random.pick(TYPED).to_owned())],
        10 | 11 => vec![Event::Key {
            key: random.pick(KEYS),
            modifiers,
        }],
        12 | 13 => vec![
            mouse(MouseAction::Press { clicks }, at),
            mouse(MouseAction::Release, at),
        ],
        14 => vec![
            mouse(MouseAction::Press { clicks }, at),
            mouse(MouseAction::Drag, other),
            Event::Tick,
            mouse(MouseAction::Release, other),
        ],
        15 => vec![Event::ContextMenu((random.below(3) > 0).then_some(at))],
        16 => {
            // What the last menu has is chosen.
            let menu = driven.platform.menus.pop();
            let commands = menu.map(|(entries, _)| commands_of(&entries));
            let commands = commands.unwrap_or_default();
            if commands.is_empty() {
                vec![Event::MiddlePress { x: at.0, y: at.1 }]
            } else {
                vec![Event::Command(random.pick(&commands))]
            }
        }
        17 => {
            let wheel = Wheel {
                down: random.pick(&[-40.0, 0.0, 25.0]),
                right: random.pick(&[-30.0, 0.0, 60.0]),
                unit: WheelUnit::Pixels,
            };
            vec![
                turn(random.pick(&[-90.0, -3.0, 3.0, 90.0]), at.0, at.1),
                Event::Scroll {
                    wheel,
                    x: at.0,
                    y: at.1,
                },
                Event::Pointer((random.below(4) > 0).then_some(at)),
            ]
        }
        18 => {
            // Another program writes or deletes a file.
            let name = random.pick(&names);
            let text = random.pick(&["", "one\n", "two\r\none\r\n", "\u{6F22} one\nthree\n"]);
            if random.below(4) == 0 {
                let _ = std::fs::remove_file(place.join(name));
            } else {
                place.write(name, text);
            }
            vec![Event::FilesChanged]
        }
        19 => {
            size.width = random.pick(&[0, 1, 90, 300, 620, 1000, 2400]);
            size.height = random.pick(&[0, 20, 60, 300, 824, 1400]);
            vec![Event::Focus(random.below(2) == 0), Event::Focus(true)]
        }
        20 => {
            let composed = Composition::new("ni hao", 0..2, 2);
            let end = random.pick(&["", "\u{6F22}\u{5B57}"]);
            let mut events = vec![Event::Composition(composed), Event::Composition(None)];
            if !end.is_empty() {
                events.push(Event::Text(end.to_owned()));
            }
            events
        }
        21 => {
            pause_passes(&mut driven.workspace);
            vec![Event::Tick]
        }
        22 => {
            let paths = vec![place.join(random.pick(&names))];
            let routed = random.below(2) == 0;
            let wait = None;
            vec![Event::OpenPaths {
                paths,
                wait,
                routed,
            }]
        }
        _ => {
            // A program in a terminal says something or ends.
            let say = random.pick(&[
                "one\r\n",
                "\x1B[2J\x1B[H",
                "\x1B[31mred \u{6F22}\x1B[0m",
                "\x1B[?1049h",
                "\x1B[5;10r\x1B[20S",
                "\x1B[999;999Hx",
            ]);
            if let Some(program) = driven.platform.programs.last()
                && !program.has_ended()
            {
                if random.below(6) == 0 {
                    program.ends(say, 1);
                } else {
                    program.says(say);
                }
            }
            let mut news = driven.platform.news.lock().expect("no panic");
            news.drain(..).collect()
        }
    }
}

/// Lets one of the tasks that wait in the background end, whichever it is, or all of them.
fn let_end(driven: &mut Driven, size: &Viewport, random: &mut Random, all: bool) {
    let Some(later) = driven.platform.later.clone() else {
        return;
    };
    for _ in 0..2000 {
        later.let_end(|count| random.below(count));
        for event in later.events() {
            driven.send_in(&event, size);
        }
        if !all || later.is_empty() {
            return;
        }
    }
    panic!("the tasks in the background never end");
}

fn random_use(name: &str, seed: u64) {
    let mut random = Random(seed);
    for round in 0..4 {
        let place = folder(&format!("any-{name}-{round}"), FILES);
        place.write(FILE, "");
        let mut windows = begin(&place);
        let mut driven = windows.pop().expect("a window");
        // Work in the background ends at once, or some time and in any order.
        let is_late = round % 2 == 1;
        if is_late {
            driven.platform.later = Some(Later::begin());
            close_at_once(&driven.workspace);
        }
        driven.platform.save_as = Some(place.join("app/saved.txt"));
        let mut size = whole_window();
        let mut steps = Steps(vec![format!("{name}, round {round}")]);
        for number in 0..220 {
            let choices = [None, Some(SaveChoice::Save), Some(SaveChoice::Discard)];
            driven.platform.choice = random.pick(&choices);
            driven.platform.cancels = random.below(3) == 0;
            driven.platform.open = Some(place.join(random.pick(&["app/sub/tool.py", "app/sub"])));
            let about = (&mut size, round >= 2);
            for event in step(&mut driven, &place, about, &mut random) {
                steps.0.push(format!(
                    "{number}: {event:?} in {} by {}",
                    size.width, size.height
                ));
                driven.send_in(&event, &size);
            }
            if random.below(3) == 0 {
                let_end(&mut driven, &size, &mut random, false);
            }
            check(&mut driven, &size, number % 16 == 0);
            // The windows beside this one are of no interest.
            driven.platform.windows.clear();
            driven.platform.quit = false;
        }
        // The pause before the copies passes, and then the editor ends without a goodbye.
        steps.0.push("the end".to_owned());
        let size = whole_window();
        for _ in 0..3 {
            driven.send_in(&Event::FilesChanged, &size);
            let_end(&mut driven, &size, &mut random, true);
            pause_passes(&mut driven.workspace);
            driven.send_in(&Event::Tick, &size);
            let_end(&mut driven, &size, &mut random, true);
        }
        let had = texts(&driven.workspace);
        crash(vec![driven]);
        let has: Vec<_> = begin(&place)
            .iter()
            .flat_map(|driven| texts(&driven.workspace))
            .collect();
        for (name, text) in &had {
            let same = has.iter().filter(|(own, _)| own == name);
            let same: Vec<&String> = same.map(|(_, text)| text).collect();
            assert!(same.contains(&text), "{name} is lost: {text:?}, {same:?}");
        }
    }
}

#[test]
fn whatever_somebody_does_ends_nothing_and_loses_no_text() {
    random_use("first", 0x0A11_5EED_0000_0001);
}

#[test]
fn whatever_somebody_does_ends_nothing_and_loses_no_text_second_part() {
    random_use("second", 0x0A11_5EED_0000_0002);
}
