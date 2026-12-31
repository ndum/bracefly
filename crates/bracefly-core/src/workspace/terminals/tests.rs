//! The terminals of a window, with programs that a test plays: how they
//! begin and end, who gets the keys and the mouse, and what is asked. How they
//! look is in [`looks`].

mod looks;
mod mouse;

use super::draw::Places;
use super::*;
use crate::settings::{Edit, SETTINGS};
use crate::testing::{self, LONGEST};
use crate::toml::Value;
use crate::ui::{App, Binding, Command, Key, Language, MenuEntry, Modifiers};
use crate::workspace::describing_tests::described;
use crate::workspace::driven::{
    Driven, FILE, assert_files, empty_window, saved, three_files, whole_window,
};
use crate::workspace::lower::Lower;

impl Driven {
    /// A window with three files, one of them open, and a terminal, which has
    /// the keys.
    fn with_terminal(test: &str) -> (testing::Place, Self) {
        let place = three_files(&format!("terminal-{test}"));
        let mut driven = Self::new(&place);
        driven.workspace.has_focus = true;
        driven.open(&place, "src/main.rs");
        assert!(driven.run(Command::NewTerminal));
        (place, driven)
    }

    /// The program of terminal `index` says `text`; returns what it got since
    /// the last time.
    fn says(&mut self, index: usize, text: &str) -> String {
        self.platform.programs[index].exchange(text)
    }

    /// Where everything in the island lies.
    fn island(&self) -> Places {
        let viewport = self.workspace.islands(&whole_window());
        self.workspace.terminal_places(&viewport).expect("places")
    }

    /// The names of the terminals, the active one in brackets.
    fn terminals(&self) -> Vec<String> {
        let terminals = &self.workspace.terminals;
        let tabs = terminals.tabs.iter().enumerate();
        let name = |(index, tab): (usize, &Tab)| {
            if index == terminals.active {
                format!("[{}]", tab.name)
            } else {
                tab.name.clone()
            }
        };
        tabs.map(name).collect()
    }

    /// The lines of the active terminal that show, without the empty ones at
    /// the end.
    fn lines(&self) -> Vec<String> {
        let tab = self.workspace.terminals.active().expect("a terminal");
        let rows = u64::from(self.island().size.rows);
        let emulator = tab.terminal.look();
        let first = tab.first(&emulator.screen);
        let line = |line: u64| {
            let place = |column| Place { line, column };
            emulator.screen.text(place(0), place(usize::MAX))
        };
        let mut lines: Vec<String> = (first..first + rows).map(line).collect();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines
    }

    /// Presses the shortcut of `command`, which `is_known` to programs or not.
    fn shortcut(&mut self, command: Command, is_known: bool) {
        let command = self.workspace.of_shortcut(command, is_known);
        self.run(command.expect("a shortcut of the window"));
    }

    fn key_with(&mut self, key: Key, shift: bool, control: bool, alt: bool) -> bool {
        self.send(&Event::Key {
            key,
            modifiers: Modifiers {
                shift,
                control,
                alt,
            },
        })
    }

    /// The program of terminal `index` has ended, and the window knows it.
    fn ends(&mut self, index: usize) {
        let number = self.workspace.terminals.tabs[index].number;
        self.platform.programs[index].state().end();
        let begun = Instant::now();
        while !self.workspace.terminals.tabs[index].terminal.has_ended() {
            assert!(begun.elapsed() < LONGEST, "it does not end");
            std::thread::yield_now();
        }
        self.send(&Event::Terminal(number));
    }

    /// Gives the setting `name` the value `value`, as the page of the settings does.
    fn set_to(&mut self, name: &str, value: Value) {
        let setting = SETTINGS.iter().find(|own| own.name() == name);
        let (setting, edit) = (setting.expect("the setting"), Edit::To(value));
        let (workspace, platform) = (&self.workspace, &mut self.platform);
        workspace.change_settings(|settings| setting.edited(settings, &edit), platform);
        self.send(&Event::Tick);
    }

    /// The terminal `index` was started long ago.
    fn is_old(&mut self, index: usize) {
        let tab = &mut self.workspace.terminals.tabs[index];
        tab.begun = tab.begun.checked_sub(SOON).expect("a clock");
    }
}

#[test]
fn a_terminal_begins_in_the_folder_of_the_window_and_has_the_keys() {
    let place = three_files("terminal-begins");
    let mut driven = Driven::new(&place);
    driven.open(&place, "src/main.rs");
    driven.typed("x");
    assert!(driven.run(Command::NewTerminal));
    // What one runs in it works with the file as it is.
    let text = std::fs::read_to_string(place.join("src/main.rs")).expect("the file");
    assert!(text.starts_with('x'));
    assert!(driven.workspace.is_in(Lower::Terminals));
    assert!(driven.workspace.has_raw_keys());
    let size = driven.island().size;
    let program = &driven.platform.programs[0];
    assert_eq!(
        (&*program.name(), program.folder.as_deref()),
        ("one", Some(&*place.0))
    );
    assert_eq!(*program.state().sizes.lock().expect("sizes"), [size]);
    // Others of the same shell have a number, and those of another one its name.
    driven.run(Command::NewTerminal);
    driven.run(Command::StartShell(1));
    assert_eq!(driven.terminals(), ["One", "One 2", "[Two]"]);
    // There is no third one.
    assert!(!driven.run(Command::StartShell(2)));
    // The name of a closed one is free again.
    driven.workspace.show_terminal(0);
    driven.run(Command::CloseTerminal);
    assert_eq!(driven.terminals(), ["[One 2]", "Two"]);
    driven.run(Command::NewTerminal);
    assert_eq!(driven.terminals(), ["One 2", "Two", "[One]"]);
}

#[test]
fn a_terminal_in_a_window_without_a_folder_begins_beside_the_file() {
    let place = three_files("terminal-beside");
    let mut driven = Driven::of(Workspace::new());
    driven.run(Command::NewTerminal);
    assert_eq!(driven.platform.programs[0].folder, None);
    driven.open(&place, "src/one.rs");
    driven.run(Command::NewTerminal);
    let folder = driven.platform.programs[1].folder.clone();
    assert_eq!(folder, Some(place.join("src")));
}

#[test]
fn open_in_terminal_takes_the_folder_of_the_tree_or_of_the_file() {
    let (place, mut driven) = Driven::with_terminal("open");
    let folder_for = |driven: &mut Driven| {
        assert!(driven.run(Command::OpenInTerminal));
        let program = driven.platform.programs.last().expect("a program");
        program.folder.clone().expect("a folder")
    };
    driven.choose_in_tree("src");
    assert_eq!(folder_for(&mut driven), place.join("src"));
    driven.choose_in_tree("readme.md");
    assert_eq!(folder_for(&mut driven), place.0);
    driven.workspace.keys = Keys::Text;
    assert_eq!(folder_for(&mut driven), place.join("src"));
}

#[test]
fn the_keys_go_to_the_program_and_come_back_with_a_press_on_the_text() {
    let (_place, mut driven) = Driven::with_terminal("keys");
    driven.typed("ls -l \u{E4}");
    driven.key(Key::Enter);
    driven.key(Key::Up);
    driven.key_with(Key::Right, false, true, false);
    driven.key(Key::Function(5));
    driven.key(Key::Tab);
    driven.key(Key::Escape);
    let expected = "ls -l \u{E4}\r\x1B[A\x1B[1;5C\x1B[15~\t\x1B";
    assert_eq!(driven.says(0, ""), expected);
    // Nothing of that came into the file, nor what edits a text.
    let before = driven.whole_text();
    assert!(!driven.run(Command::DeleteLine) && !driven.run(Command::Undo));
    assert_eq!(driven.whole_text(), before);
    assert_eq!(driven.says(0, ""), "");
    driven.click(500.0, 100.0);
    assert_eq!(driven.workspace.keys, Keys::Text);
    assert!(!driven.workspace.has_raw_keys());
    driven.typed("x");
    assert_ne!(driven.whole_text(), before);
    assert_eq!(driven.says(0, ""), "");
}

#[test]
fn a_key_draws_nothing_before_the_program_answers() {
    let (_place, mut driven) = Driven::with_terminal("answers");
    let text = Event::Text("x".to_owned());
    assert!(!driven.send(&text) && !driven.key(Key::Enter));
    driven.platform.clipboard = Some("one".to_owned());
    assert!(!driven.run(Command::Paste));
    // Unless it takes the view back to the last line, or a selection away.
    let lines: String = (0..60).map(|line| format!("{line}\r\n")).collect();
    driven.says(0, &lines);
    driven.key_with(Key::PageUp, true, false, false);
    assert!(driven.send(&text));
    assert!(!driven.send(&text));
    driven.run(Command::SelectAll);
    assert!(driven.key(Key::Left));
    assert!(!driven.key(Key::Left));
}

#[test]
fn an_open_box_takes_the_keys_from_the_terminal() {
    let (_place, mut driven) = Driven::with_terminal("box");
    driven.run(Command::CommandPalette);
    assert!(!driven.workspace.has_raw_keys());
    driven.typed("about");
    assert_eq!(driven.says(0, ""), "");
    driven.key(Key::Escape);
    assert!(driven.workspace.has_raw_keys());
    driven.typed("y");
    assert_eq!(driven.says(0, ""), "y");
}

#[test]
fn a_terminal_hides_while_its_program_goes_on() {
    let (_place, mut driven) = Driven::with_terminal("hides");
    driven.says(0, "before\r\n");
    // From the text the command gives the terminal the keys, and hides it from
    // there.
    driven.workspace.keys = Keys::Text;
    driven.run(Command::ToggleTerminal);
    assert!(driven.workspace.is_in(Lower::Terminals));
    let whole = driven.workspace.right_viewport(&whole_window()).height;
    driven.run(Command::ToggleTerminal);
    assert_eq!(driven.workspace.keys, Keys::Text);
    assert!(driven.workspace.right_viewport(&whole_window()).height > whole);
    driven.says(0, "after");
    let number = driven.workspace.terminals.tabs[0].number;
    // Nothing of it shows, so there is nothing to draw.
    assert!(!driven.send(&Event::Terminal(number)));
    driven.run(Command::ToggleTerminal);
    assert_eq!(driven.platform.programs.len(), 1);
    assert_eq!(driven.lines(), ["before", "after"]);
    assert!(driven.send(&Event::Terminal(number)));
    // Nor does one that is behind another one.
    driven.run(Command::NewTerminal);
    assert!(!driven.send(&Event::Terminal(number)));
    driven.run(Command::CloseTerminal);
    // Without one the command starts the first.
    driven.run(Command::CloseTerminal);
    assert!(driven.terminals().is_empty());
    assert_eq!(driven.workspace.keys, Keys::Text);
    driven.run(Command::ToggleTerminal);
    assert_eq!(driven.platform.programs.len(), 3);
    assert!(driven.platform.programs[0].has_ended());
}

#[test]
fn the_shortcuts_of_the_tabs_are_for_the_terminals() {
    let (place, mut driven) = Driven::with_terminal("tabs");
    driven.open(&place, "readme.md");
    driven.workspace.keys = Keys::Lower;
    // With one terminal Ctrl+Tab stays with the files, and gives those the keys.
    driven.shortcut(Command::SwitchTab, true);
    assert_eq!(driven.row(), ["[main.rs]", "readme.md"]);
    driven.workspace.keys = Keys::Lower;
    driven.shortcut(Command::ReopenClosedTab, true);
    driven.run(Command::StartShell(1));
    assert_eq!(driven.terminals(), ["One", "One 2", "[Two]"]);
    driven.shortcut(Command::SwitchTab, true);
    assert_eq!(driven.terminals(), ["[One]", "One 2", "Two"]);
    driven.shortcut(Command::SwitchTabBack, true);
    assert_eq!(driven.terminals(), ["One", "One 2", "[Two]"]);
    // Alt with an arrow goes by words in a shell, and ⌘ with a bracket on
    // macOS is known to none.
    assert_eq!(driven.workspace.of_shortcut(Command::NextTab, true), None);
    driven.shortcut(Command::PreviousTab, false);
    assert_eq!(driven.terminals(), ["One", "[One 2]", "Two"]);
    driven.shortcut(Command::NextTab, false);
    driven.shortcut(Command::CloseTab, true);
    assert_eq!(driven.terminals(), ["One", "[One 2]"]);
    driven.shortcut(Command::CloseTab, false);
    assert_eq!(driven.terminals(), ["[One]"]);
    assert_eq!(driven.row(), ["[main.rs]", "readme.md"]);
}

#[test]
fn a_program_gets_the_shortcuts_that_it_can_tell_from_others() {
    let (_place, mut driven) = Driven::with_terminal("shortcuts");
    let meant =
        |driven: &Driven, command, is_known| driven.workspace.of_shortcut(command, is_known);
    for command in [
        Command::Save,
        Command::Find,
        Command::Undo,
        Command::Copy,
        Command::SelectAll,
        Command::GoToLine,
        Command::ShrinkSelection,
    ] {
        assert_eq!(meant(&driven, command, true), None, "{command:?}");
        // One with ⌘ does what it always does.
        assert_eq!(meant(&driven, command, false), Some(command));
    }
    for command in [
        Command::Paste,
        Command::ToggleTerminal,
        Command::CommandPalette,
        Command::ToggleFileTree,
    ] {
        assert_eq!(meant(&driven, command, true), Some(command));
    }
    driven.workspace.keys = Keys::Text;
    for command in [Command::Save, Command::CloseTab, Command::Copy] {
        assert_eq!(meant(&driven, command, true), Some(command));
    }
}

#[test]
fn a_command_of_a_menu_means_the_files_while_a_terminal_has_the_keys() {
    let (place, mut driven) = Driven::with_terminal("menus");
    driven.open(&place, "readme.md");
    driven.typed("x");
    let text = driven.whole_text();
    driven.workspace.keys = Keys::Lower;
    // What changes a text waits until that has the keys again.
    for command in [
        Command::Undo,
        Command::Redo,
        Command::Cut,
        Command::DeleteLine,
        Command::DuplicateLine,
        Command::CommentLine,
        Command::Binding(Binding::DeleteToLineEnd),
        Command::ShrinkSelection,
    ] {
        assert!(!driven.run(command), "{command:?}");
    }
    assert_eq!(
        (driven.whole_text(), &driven.platform.clipboard),
        (text, &None)
    );
    assert_eq!(driven.terminals(), ["[One]"]);
    // The search opens above with the keys in its field.
    driven.run(Command::Find);
    driven.typed("the");
    assert_eq!(driven.says(0, ""), "");
    assert_eq!(driven.selected().1, "The");
    driven.workspace.keys = Keys::Lower;
    driven.run(Command::GoToLine);
    driven.search("2");
    assert_eq!((driven.line(), driven.workspace.keys), (2, Keys::Text));
    // The commands of the tabs are for the files.
    driven.workspace.keys = Keys::Lower;
    driven.run(Command::CloseTab);
    assert_eq!(driven.row(), ["[main.rs]"]);
    driven.workspace.keys = Keys::Lower;
    driven.run(Command::ReopenClosedTab);
    assert_eq!(driven.row(), ["main.rs", "[readme.md]"]);
    assert_eq!(driven.terminals(), ["[One]"]);
}

#[test]
fn undo_leaves_what_was_replaced_in_files_while_a_terminal_has_the_keys() {
    let (place, mut driven) = Driven::with_terminal("replaced");
    driven.replace_all("one", "two");
    let changed = [("readme.md", "Nothing.\nThe two.\n")];
    assert_files(&place, &changed);
    driven.run(Command::ToggleTerminal);
    assert!(!driven.run(Command::Undo));
    assert_files(&place, &changed);
    driven.workspace.keys = Keys::Text;
    driven.run(Command::Undo);
    assert_files(&place, &[("readme.md", "Nothing.\nThe one.\n")]);
}

#[test]
fn a_window_without_room_for_the_terminal_types_into_no_file() {
    let (_place, mut driven) = Driven::with_terminal("no-room");
    let before = driven.whole_text();
    let low = Viewport {
        height: 90,
        ..whole_window()
    };
    let viewport = driven.workspace.islands(&low);
    assert!(driven.workspace.terminal_places(&viewport).is_none());
    driven.send_in(&Event::Text("x".to_owned()), &low);
    for key in [Key::Enter, Key::Delete, Key::PageUp] {
        let modifiers = Modifiers::default();
        driven.send_in(&Event::Key { key, modifiers }, &low);
    }
    assert_eq!(driven.whole_text(), before);
    assert_eq!(driven.says(0, ""), "x\r\x1B[3~\x1B[5~");
}

/// Without a folder New File opens an empty text, and what one types then is for that.
#[test]
fn a_new_file_takes_the_keys_from_the_terminal() {
    let mut driven = Driven::of(Workspace::new());
    driven.workspace.has_focus = true;
    assert!(driven.run(Command::NewTerminal));
    driven.typed("ls");
    assert_eq!(driven.says(0, ""), "ls");
    driven.run(Command::NewFile);
    driven.typed("one");
    assert_eq!(driven.says(0, ""), "");
    assert_eq!(driven.whole_text(), "one");
}

#[test]
fn a_terminal_goes_with_its_shell() {
    let (_place, mut driven) = Driven::with_terminal("ends");
    driven.run(Command::StartShell(1));
    // One that ends at once has said why, which stays until a key.
    driven.says(1, "no such thing\r\n");
    driven.ends(1);
    assert_eq!(driven.terminals(), ["One", "[Two]"]);
    let end = "Process finished. Press Enter to close.";
    assert_eq!(driven.lines(), ["no such thing", "", end]);
    // It says so once.
    let number = driven.workspace.terminals.tabs[1].number;
    driven.send(&Event::Terminal(number));
    assert_eq!(driven.lines().len(), 3);
    driven.typed("x");
    driven.key(Key::Left);
    assert_eq!(driven.terminals(), ["One", "[Two]"]);
    driven.key(Key::Enter);
    assert_eq!(driven.terminals(), ["[One]"]);
    assert!(driven.workspace.is_in(Lower::Terminals));
    driven.is_old(0);
    driven.ends(0);
    assert!(driven.terminals().is_empty());
    assert_eq!(driven.workspace.keys, Keys::Text);
    assert!(!driven.workspace.shows(Lower::Terminals));
    // Nobody misses the news of one that is gone.
    assert!(!driven.send(&Event::Terminal(77)));
}

#[test]
fn the_news_of_a_program_come_from_its_thread() {
    let (_place, mut driven) = Driven::with_terminal("news");
    let number = driven.workspace.terminals.tabs[0].number;
    let wait = |driven: &Driven| {
        let begun = Instant::now();
        loop {
            assert!(begun.elapsed() < LONGEST, "no news");
            let mut news = driven.platform.news.lock().expect("no panic");
            if let Some(event) = news.pop() {
                return event;
            }
            drop(news);
            std::thread::yield_now();
        }
    };
    driven.platform.programs[0].says("one");
    let Event::Terminal(told) = wait(&driven) else {
        panic!("another event");
    };
    assert_eq!(told, number);
    // After a frame there is something new to tell of.
    driven.workspace.frame(&whole_window());
    driven.platform.programs[0].says("two");
    assert!(matches!(wait(&driven), Event::Terminal(told) if told == number));
}

#[test]
fn a_running_program_is_asked_about_before_it_ends() {
    let (_place, mut driven) = Driven::with_terminal("asks");
    driven.platform.cancels = true;
    *driven.platform.programs[0]
        .state()
        .runs
        .lock()
        .expect("a name") = Some("cargo".to_owned());
    driven.run(Command::CloseTerminal);
    assert_eq!(driven.terminals(), ["[One]"]);
    let (question, action) = driven.platform.questions.pop().expect("a question");
    let expected = "Close the terminal \u{201C}One\u{201D}?\n\
                    \n\
                    \u{201C}cargo\u{201D} is still running in it.";
    assert_eq!((&*question, &*action), (expected, "Close"));
    // The same when the window closes or the user ends the editor from outside,
    // but not when the user signs out.
    let expected = "Close the window?\n\
                    \n\
                    Still running in the terminal: \u{201C}cargo\u{201D}.";
    for quits in [false, true] {
        let (workspace, platform) = (&mut driven.workspace, &mut driven.platform);
        assert!(if quits {
            !workspace.may_quit(platform)
        } else {
            !workspace.close_requested(platform)
        });
        let (question, _) = driven.platform.questions.pop().expect("a question");
        assert_eq!(question, expected);
    }
    assert!(driven.workspace.may_session_end(&mut driven.platform));
    assert!(driven.platform.questions.is_empty());
    driven.platform.cancels = false;
    assert!(driven.workspace.close_requested(&mut driven.platform));
    driven.run(Command::CloseTerminal);
    assert!(driven.terminals().is_empty());
    assert!(driven.platform.programs[0].has_ended());
    // A shell that waits for a command is no reason to ask.
    driven.platform.questions.clear();
    driven.run(Command::NewTerminal);
    assert!(driven.workspace.close_requested(&mut driven.platform));
    driven.workspace.closed(&mut driven.platform);
    assert!(driven.platform.questions.is_empty());
    assert!(driven.platform.programs[1].has_ended());
}

/// The terminals go with the folder of the window, after the same question.
#[test]
fn the_terminals_go_with_the_folder() {
    let (place, mut driven) = Driven::with_terminal("folder");
    driven.run(Command::NewTerminal);
    let own = Some(place.0.clone());
    assert_eq!(driven.platform.programs[1].folder, own);
    driven.platform.cancels = true;
    let runs = &driven.platform.programs[0].state().runs;
    *runs.lock().expect("a name") = Some("cargo".to_owned());
    driven.run(Command::CloseFolder);
    assert_eq!(driven.terminals().len(), 2);
    assert!(driven.workspace.tree.is_some() && driven.workspace.shows(Lower::Terminals));
    let (question, action) = driven.platform.questions.pop().expect("a question");
    let expected = "Close the folder?\n\
                    \n\
                    Still running in the terminal: \u{201C}cargo\u{201D}.";
    assert_eq!((&*question, &*action), (expected, "Close"));
    driven.platform.cancels = false;
    assert!(driven.run(Command::CloseFolder));
    assert!(driven.terminals().is_empty());
    let mut programs = driven.platform.programs.iter();
    assert!(programs.all(crate::testing::TestProgram::has_ended));
    assert!(!driven.workspace.shows(Lower::Terminals));
    assert_eq!(driven.workspace.keys, Keys::Text);
    // The next one begins where one of a window without a folder does.
    driven.run(Command::NewTerminal);
    assert_eq!(driven.terminals().len(), 1);
    assert_ne!(driven.platform.programs[2].folder, own);
}

#[test]
fn a_shell_that_does_not_start_is_told() {
    let place = three_files("terminal-missing");
    let mut driven = Driven::new(&place);
    driven.platform.is_without_shell = true;
    assert!(!driven.run(Command::NewTerminal));
    let errors = driven.errors();
    assert_eq!(errors.len(), 1);
    assert!(
        errors[0].starts_with("One could not be started: "),
        "{errors:?}"
    );
    assert!(!driven.workspace.shows(Lower::Terminals));
    assert_eq!(driven.workspace.keys, Keys::Text);
}

#[test]
fn pasted_lines_are_asked_about_where_each_would_run() {
    let (_place, mut driven) = Driven::with_terminal("paste");
    assert!(!driven.run(Command::Paste));
    let paste = |driven: &mut Driven, text: &str| {
        driven.platform.clipboard = Some(text.to_owned());
        driven.run(Command::Paste);
        driven.says(0, "")
    };
    // One line does not run by itself, also with the end that a copied line
    // has: the user runs it.
    assert_eq!(paste(&mut driven, "one"), "one");
    for end in ["\r\n", "\n", "\r", " \n\r\n"] {
        assert_eq!(paste(&mut driven, &format!("one{end}")), "one", "{end:?}");
    }
    assert!(driven.platform.questions.is_empty());
    // Every sign for the end of a line runs one.
    assert_eq!(paste(&mut driven, "one\rtwo\r"), "one\rtwo");
    assert_eq!(driven.platform.questions.len(), 1);
    driven.platform.questions.clear();
    driven.platform.cares = 0;
    assert_eq!(paste(&mut driven, "one\ntwo\n"), "one\rtwo");
    let (question, _) = driven.platform.questions.pop().expect("a question");
    let expected = "Paste 2 lines into the terminal?\n\
                    \n\
                    The shell may execute them immediately.";
    assert_eq!((&*question, driven.platform.cares), (expected, 1));
    driven.platform.cancels = true;
    assert_eq!(paste(&mut driven, "one\ntwo"), "");
    // A program that knows what is pasted gets all of it.
    driven.platform.questions.clear();
    driven.says(0, "\x1B[?2004h");
    assert_eq!(paste(&mut driven, "one\ntwo"), "\x1B[200~one\rtwo\x1B[201~");
    assert!(driven.platform.questions.is_empty());
    // The keys of older programs.
    driven.key_with(Key::Insert, true, false, false);
    assert_eq!(driven.says(0, ""), "\x1B[200~one\rtwo\x1B[201~");
}

/// A file that somebody shows can hold the sign that switches the marks on, and the
/// command prompt runs what stands between them all the same.
#[test]
fn a_shell_without_marks_is_not_taken_for_one_that_has_them() {
    let (_place, mut driven) = Driven::with_terminal("paste-marks");
    driven.says(0, "a text\x1B[?2004h\r\nC:\\>");
    driven.platform.clipboard = Some("one\ntwo".to_owned());
    let paste = |driven: &mut Driven| {
        driven.run(Command::Paste);
        let count = driven.platform.questions.drain(..).count();
        (driven.says(0, ""), count)
    };
    let with_marks = ("\x1B[200~one\rtwo\x1B[201~".to_owned(), 0);
    assert_eq!(paste(&mut driven), with_marks);
    let tab = driven.workspace.terminals.active_mut().expect("a terminal");
    tab.knows_marks = false;
    assert_eq!(paste(&mut driven), ("one\rtwo".to_owned(), 1));
    // A program in it can know them.
    let runs = Some("vim".to_owned());
    *driven.platform.programs[0]
        .state()
        .runs
        .lock()
        .expect("a name") = runs;
    assert_eq!(paste(&mut driven), with_marks);
    for (program, knows) in [
        ("C:\\Windows\\System32\\cmd.exe", !cfg!(windows)),
        ("/usr/bin/pwsh", false),
        ("/bin/sh", false),
        ("/opt/homebrew/bin/bash", true),
        ("/bin/bash", !cfg!(target_os = "macos")),
        ("/bin/zsh", true),
        ("fish", true),
    ] {
        assert_eq!(
            super::knows_marks(std::path::Path::new(program)),
            knows,
            "{program}"
        );
    }
}

/// The command prompt starts what lies in the folder before what the user has installed.
#[test]
fn a_command_for_the_command_prompt_names_the_program_itself() {
    let (place, mut driven) = Driven::with_terminal("typed");
    let tools = crate::programs::tests::with_programs("typed-tools", &["git.exe"]);
    driven.platform.environment.path = vec![tools.0.clone()];
    driven.platform.environment.endings = vec![".exe".to_owned()];
    let words = ["git", "push"].map(str::to_owned);
    let folder = place.0.clone();
    let typed = |driven: &mut Driven, shell: &'static str| {
        driven.platform.shell = Some(shell);
        driven.workspace.terminals.shells = None;
        let viewport = whole_window();
        let Driven {
            workspace,
            platform,
            ..
        } = driven;
        assert!(workspace.type_in_terminal(&words, folder.clone(), &viewport, platform));
        let last = driven.platform.programs.len() - 1;
        driven.says(last, "")
    };
    assert_eq!(typed(&mut driven, "One"), "git push");
    let git = tools.0.join("git.exe").display().to_string();
    // The folder for temporary files can have a short name, whose tilde needs quotes.
    let named = if git.contains(['~', ' ']) {
        format!("\"{git}\" push")
    } else {
        format!("{git} push")
    };
    assert_eq!(typed(&mut driven, "cmd"), named);
}

#[test]
fn a_terminal_is_emptied() {
    let (_place, mut driven) = Driven::with_terminal("clear");
    let lines: String = (0..99).map(|line| format!("{line}\r\n")).collect();
    driven.says(0, &lines);
    let count = |driven: &Driven| {
        let tab = driven.workspace.terminals.active().expect("a terminal");
        let lines = tab.terminal.look().screen.lines();
        lines.end - lines.start
    };
    let rows = u64::from(driven.island().size.rows);
    assert!(count(&driven) > rows);
    driven.key_with(Key::PageUp, true, false, false);
    assert!(driven.run(Command::ClearTerminal));
    assert_eq!(count(&driven), rows);
    // The shell draws its line anew.
    assert_eq!(driven.says(0, ""), "\x0C");
    // A program that runs would not know what that is.
    let runs = Some("cargo".to_owned());
    *driven.platform.programs[0]
        .state()
        .runs
        .lock()
        .expect("a name") = runs;
    driven.run(Command::ClearTerminal);
    assert_eq!(driven.says(0, ""), "");
}

#[test]
fn the_search_in_the_folder_and_the_terminals_take_turns() {
    let (_place, mut driven) = Driven::with_terminal("turns");
    driven.run(Command::FindInFolder);
    assert!(driven.workspace.shows(Lower::Search) && !driven.workspace.shows(Lower::Terminals));
    assert!(driven.workspace.is_in(Lower::Search));
    driven.typed("one");
    assert_eq!(driven.says(0, ""), "");
    driven.run(Command::ToggleTerminal);
    assert!(!driven.workspace.shows(Lower::Search) && driven.workspace.shows(Lower::Terminals));
    assert!(driven.workspace.is_in(Lower::Terminals));
    // Both have the height that the user gave one of them.
    let height = |driven: &Driven| {
        let viewport = driven.workspace.islands(&whole_window());
        driven.workspace.lower_height(&viewport)
    };
    let edge = driven.island().area.y;
    driven.drag((700.0, edge), (700.0, edge - 100.0));
    let taller = height(&driven);
    driven.run(Command::FindInFolder);
    assert_eq!(height(&driven), taller);
    // A shell that ends behind the search takes nothing from it.
    driven.is_old(0);
    driven.ends(0);
    assert!(driven.terminals().is_empty());
    assert!(driven.workspace.is_in(Lower::Search));
}

#[test]
fn a_program_learns_of_the_size_and_of_the_focus() {
    let (_place, mut driven) = Driven::with_terminal("learns");
    let sizes = |driven: &Driven| {
        let sizes = driven.platform.programs[0].state().sizes.lock();
        sizes.expect("sizes").clone()
    };
    driven.workspace.frame(&whole_window());
    assert_eq!(sizes(&driven).len(), 1);
    let narrow = Viewport {
        width: 700,
        ..whole_window()
    };
    driven.workspace.frame(&narrow);
    let [first, second] = sizes(&driven)[..] else {
        panic!("two sizes");
    };
    assert!(second.columns < first.columns && second.rows == first.rows);
    // Hidden it keeps its size.
    driven.run(Command::ToggleTerminal);
    driven.workspace.frame(&whole_window());
    assert_eq!(sizes(&driven).len(), 2);
    driven.run(Command::ToggleTerminal);
    // Who asks for the focus is told of it from then on.
    driven.says(0, "\x1B[?1004h");
    driven.send(&Event::Focus(false));
    assert_eq!(driven.says(0, ""), "\x1B[O");
    driven.send(&Event::Focus(true));
    assert_eq!(driven.says(0, ""), "\x1B[I");
    driven.run(Command::NewTerminal);
    assert_eq!(driven.says(0, ""), "\x1B[O");
    driven.workspace.show_terminal(0);
    driven.send(&Event::Tick);
    assert_eq!(driven.says(0, ""), "\x1B[I");
    driven.run(Command::ToggleTerminal);
    assert_eq!(driven.says(0, ""), "\x1B[O");
}

#[test]
fn the_keys_of_macos_know_words_and_scroll() {
    let (_place, mut driven) = Driven::with_terminal("mac");
    driven.platform.mac_keys = true;
    driven.key_with(Key::Left, false, false, true);
    driven.key_with(Key::Right, false, false, true);
    driven.key_with(Key::Left, false, false, false);
    assert_eq!(driven.says(0, ""), "\x1Bb\x1Bf\x1B[D");
    let lines: String = (0..99).map(|line| format!("{line}\r\n")).collect();
    driven.says(0, &lines);
    let last = driven.lines();
    assert!(driven.run(Command::ScrollPageUp));
    assert_ne!(driven.lines(), last);
    assert!(driven.run(Command::ScrollToStart));
    assert_eq!(driven.lines()[0], "0");
    assert!(driven.run(Command::ScrollToEnd));
    assert_eq!(driven.lines(), last);
    // ⌘ ↑ and ⌘ ↓, as the system hands them on.
    assert!(driven.key_with(Key::Home, false, true, false));
    assert_eq!(driven.lines()[0], "0");
    assert!(driven.key_with(Key::End, false, true, false));
    assert_eq!(driven.lines(), last);
    assert_eq!(driven.says(0, ""), "");
    // ⌘ ⌫ empties the line.
    driven.shortcut(Command::DeleteLine, false);
    assert_eq!(driven.says(0, ""), "\u{15}");
}

/// The shell of a new terminal with the settings `text`.
fn shell_with(test: &str, text: &str) -> (testing::Place, String, Driven) {
    let place = three_files(&format!("terminal-shell-{test}"));
    place.write(FILE, text);
    let mut driven = empty_window(&place, Language::English);
    assert!(driven.run(Command::NewTerminal));
    (place, driven.platform.programs[0].name(), driven)
}

#[test]
fn the_settings_name_the_shell_of_a_new_terminal() {
    for (test, text, expected) in [
        ("none", "", "one"),
        ("name", "shell = \"two\"\n", "two"),
        ("unknown", "shell = \"Three\"\n", "one"),
        ("blank", "shell = \"  \"\n", "one"),
    ] {
        assert_eq!(shell_with(test, text).1, expected, "{text}");
    }
    // Another program by its path.
    let program = std::env::temp_dir().join("shells").join("my shell.exe");
    let text = format!("shell = '{}'\n", program.display());
    let (_place, shell, mut driven) = shell_with("path", &text);
    assert_eq!(shell, "my shell");
    // Those of the list are there all the same.
    driven.run(Command::StartShell(0));
    assert_eq!(driven.platform.programs[1].name(), "one");
}

#[test]
fn the_command_prompt_of_windows_is_emptied_by_its_own_command() {
    let program = std::env::temp_dir().join("CMD.exe");
    let text = format!("shell = '{}'\n", program.display());
    let (_place, _, mut driven) = shell_with("command-prompt", &text);
    driven.run(Command::ClearTerminal);
    // It would show the sign that the others know as two letters.
    assert_eq!(driven.says(0, ""), "\x1B[1;5F\x1B[1;5Hcls\r");
}

#[test]
fn the_page_of_the_settings_lists_the_shells() {
    let place = three_files("terminal-page");
    let mut driven = empty_window(&place, Language::German);
    driven.run(Command::Settings);
    driven.typed("shell");
    driven.key(Key::Down);
    driven.key(Key::Enter);
    assert_eq!(driven.names(), ["One", "Two"]);
    assert_eq!(driven.box_rows(), ["Shell", "One aktuell", "Two"]);
    driven.key(Key::Down);
    driven.key(Key::Enter);
    assert_eq!(saved(&place).lines().last(), Some("shell = \"Two\""));
    driven.run(Command::NewTerminal);
    assert_eq!(driven.platform.programs[0].name(), "two");
    driven.workspace.keys = Keys::Text;
    driven.key(Key::Enter);
    assert_eq!(driven.box_rows(), ["Shell", "One", "Two aktuell"]);
    driven.key(Key::Escape);
    // The default is the first one, whichever that is, and not its name.
    driven.key(Key::Delete);
    assert!(!saved(&place).contains("\nshell"));
}

#[test]
fn the_menu_of_the_title_bar_lists_the_shells() {
    let (_place, mut driven) = Driven::with_terminal("menu");
    let window = Viewport {
        chrome: crate::frame::Chrome::islands(1.0, 42.0),
        is_maximized: Some(false),
        ..whole_window()
    };
    driven.send_in(&Event::MenuKey, &window);
    let (menus, _, _) = driven.platform.bar_menus.take().expect("the menus");
    let entries = &menus[7].entries;
    let names: Vec<&str> = entries
        .iter()
        .map(|entry| match entry {
            MenuEntry::Command { name, .. } | MenuEntry::Menu(name, _) => name,
            MenuEntry::Separator => "-",
        })
        .collect();
    let expected = [
        "Toggle Terminal",
        "New Terminal",
        "New Terminal With",
        "Open Folder in Terminal",
        "-",
        "Clear Terminal",
        "Close Terminal",
    ];
    assert_eq!(names, expected);
    let MenuEntry::Menu(_, shells) = &entries[2] else {
        panic!("no menu");
    };
    let command = |entry: &MenuEntry| match entry {
        MenuEntry::Command { command, name, .. } => (*command, name.clone()),
        _ => panic!("no command"),
    };
    let shells: Vec<_> = shells.iter().map(command).collect();
    let expected = [(0, "One"), (1, "Two")];
    let expected = expected.map(|(number, name)| (Command::StartShell(number), name.to_owned()));
    assert_eq!(shells, expected);
    // It is marked while the terminals show.
    assert!(matches!(entries[0], MenuEntry::Command { is_on: true, .. }));
}

/// Whoever has the keys, the folder search and the terminals never lie over
/// each other: not even when a window opens the panel to say why it stays.
#[test]
fn a_window_that_waits_for_its_files_hides_the_terminals() {
    let (_place, mut driven) = Driven::with_terminal("leaving");
    let goes = Goes::Window;
    driven.workspace.close_later(goes, &mut driven.platform);
    assert!(driven.workspace.shows(Lower::Search));
    assert!(!driven.workspace.shows(Lower::Terminals));
}

/// A program can put its cursor on the second half of a wide character. A screen reader is at
/// that character then, and not behind it.
#[test]
fn the_cursor_on_a_wide_character_is_told_at_that_one() {
    let (_place, mut driven) = Driven::with_terminal("half");
    let mut at = |column: usize| {
        let text = format!("\x1B[2J\x1B[Ha\u{6F22}b\x1B[1;{column}H");
        driven.says(0, &text);
        let told = described(&mut driven.workspace, &whole_window());
        let text = told.focus().part.text.as_ref().expect("the terminal");
        text.cursor()
    };
    let places = [1, 2, 3, 4, 5].map(&mut at);
    assert_eq!(places, [0, 1, 1, 4, 5].map(Some));
}
