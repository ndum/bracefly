//! Programs that run and that are debugged in a window: a test plays the
//! system, the programs and the debuggers.

use super::*;
use crate::debug::peer::Peer;
use crate::json::Json;
use crate::programs::Environment;
use crate::testing::{LONGEST, Place};
use crate::ui::{App, Key, Language, MenuEntry};
use crate::workspace::driven::{Driven, assert_files, folder, started, whole_window};

const TIDE: &str = "import sys\n\ndef tide(minutes):\n    hour = minutes // 60\n    return hour\n\nprint(tide(312))\n";

/// The tools of the computer, as on Windows.
fn tools(place: &Place, names: &[&str]) -> Environment {
    for name in names {
        place.write(&format!("tools/{name}.EXE"), "");
    }
    Environment {
        path: vec![place.join("tools")],
        endings: vec![".EXE".to_owned()],
        ..Environment::default()
    }
}

/// A window with the folder `app` that has `files`, the first one of them open,
/// on a computer with these `programs`.
fn window(test: &str, files: &[(&str, &str)], programs: &[&str]) -> (Place, Driven) {
    let files: Vec<(String, &str)> = { files.iter() }
        .map(|(name, text)| (format!("app/{name}"), *text))
        .collect();
    let files: Vec<(&str, &str)> = files.iter().map(|(name, text)| (&**name, *text)).collect();
    let place = folder(&format!("running-{test}"), &files);
    let mut driven = Driven::of(Workspace::new());
    driven.platform.environment = tools(&place, programs);
    driven.workspace.open_folder(&place.join("app"));
    driven.workspace.has_focus = true;
    // As if the button showed.
    driven.workspace.running.starts.want();
    driven.open(&place, files[0].0);
    driven.send(&Event::Tick);
    (place, driven)
}

/// The same with a folder for the settings, and without any program.
fn window_with_settings(test: &str, files: &[(&str, &str)], language: Language) -> (Place, Driven) {
    let name = format!("running-{test}");
    let files: Vec<(String, &str)> = { files.iter() }
        .map(|(name, text)| (format!("app/{name}"), *text))
        .collect();
    let files: Vec<(&str, &str)> = files.iter().map(|(name, text)| (&**name, *text)).collect();
    let place = folder(&name, &files);
    let mut windows = started(&place, None, &[place.join("app")], language);
    let mut driven = windows.pop().expect("a window");
    driven.platform.environment = tools(&place, &[]);
    driven.workspace.running.starts.want();
    driven.open(&place, files[0].0);
    driven.send(&Event::Tick);
    (place, driven)
}

impl Driven {
    /// Hands on what came from other threads until `is_done` holds.
    #[track_caller]
    fn until(&mut self, is_done: impl Fn(&Self) -> bool) {
        let begun = Instant::now();
        while !is_done(self) {
            assert!(
                begun.elapsed() < LONGEST,
                "it never comes: {}",
                self.workspace.run_text()
            );
            let news = std::mem::take(&mut *self.platform.news.lock().expect("no panic"));
            if news.is_empty() {
                // The clock of the window goes on.
                self.send(&Event::Tick);
                std::thread::yield_now();
            }
            for event in news {
                self.send(&event);
            }
        }
    }

    /// The commands of the programs that were started, each without the folders
    /// of its files.
    fn started(&self) -> Vec<String> {
        let name = |word: &String| {
            let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
            name.trim_end_matches(".EXE").to_owned()
        };
        let line = |program: &crate::testing::TestProgram| {
            program
                .command
                .iter()
                .map(name)
                .collect::<Vec<_>>()
                .join(" ")
        };
        self.platform.programs.iter().map(line).collect()
    }

    /// The program number `index` ends with `code`.
    fn ends_with(&self, index: usize, code: i32) {
        let state = self.platform.programs[index].state();
        *state.code.lock().expect("no panic") = code;
        state.end();
    }

    fn says_of_run(&self) -> String {
        self.workspace.run_text()
    }

    /// The debugger that was started last, as the test plays it, and the
    /// program that it was told to start, once it runs.
    fn debugger(&mut self) -> (Peer, Json) {
        let mut peer = self
            .platform
            .programs
            .last()
            .expect("a debugger")
            .as_debugger();
        let told = self.while_it(&mut peer, Peer::begins);
        self.until(|driven| driven.says_of_run() == "Running");
        (peer, told)
    }

    /// Hands on news while `plays` runs on a thread of its own.
    #[track_caller]
    fn while_it<T: Send>(
        &mut self,
        peer: &mut Peer,
        plays: impl FnOnce(&mut Peer) -> T + Send,
    ) -> T {
        std::thread::scope(|scope| {
            let playing = scope.spawn(|| plays(peer));
            while !playing.is_finished() {
                let news = std::mem::take(&mut *self.platform.news.lock().expect("no panic"));
                for event in news {
                    self.send(&event);
                }
                std::thread::yield_now();
            }
            playing.join().expect("it plays to the end")
        })
    }

    /// The program stops at `line` of the file at `path` in a call with these
    /// variables.
    #[track_caller]
    fn stops(&mut self, peer: &mut Peer, path: &Path, line: usize, variables: &str) {
        let path = path.to_string_lossy().into_owned();
        let number = i64::try_from(line).expect("a small number");
        self.while_it(peer, |peer| {
            let scopes = peer.stops(&[("tide", &path, number), ("<module>", &path, 7)]);
            peer.shows(scopes, variables);
        });
        let text = format!("Paused at line {line}");
        self.until(|driven| {
            let session = driven.workspace.running.session();
            let stand = session.and_then(Session::standing);
            driven.says_of_run() == text
                && stand.is_some_and(|stand| stand.variables.own().next().is_some())
        });
    }

    fn start_names(&self) -> Vec<String> {
        let entries = self.workspace.starts_menu().into_iter();
        let name = |entry: MenuEntry| match entry {
            MenuEntry::Command { name, is_on, .. } if is_on => format!("[{name}]"),
            MenuEntry::Command { name, .. } => name,
            _ => "-".to_owned(),
        };
        entries.map(name).collect()
    }
}

const MINUTES: &str = r#"{"variables":[{"name":"minutes","value":"312","type":"int"}]}"#;

#[test]
fn a_file_runs_in_the_terminal_of_the_panel() {
    let (place, mut driven) = window("run", &[("tide.py", TIDE)], &["python"]);
    // The program works with what the user sees.
    driven.typed("#");
    assert!(driven.run(Command::Run));
    assert_files(&place, &[("app/tide.py", &format!("#{TIDE}"))]);
    assert_eq!(driven.started(), ["python tide.py"]);
    assert_eq!(
        driven.platform.programs[0].folder.as_deref(),
        Some(&*place.join("app"))
    );
    assert!(driven.workspace.shows(Lower::Run) && driven.workspace.shows_output());
    // The text keeps the keys.
    assert_eq!(driven.workspace.keys, Keys::Text);
    assert_eq!(driven.says_of_run(), "Running: python tide.py");
    driven.platform.programs[0].exchange("05:12\r\n");
    let shown = driven.rows_shown().join("\n");
    assert!(shown.contains("05:12"), "{shown}");
    assert!(driven.workspace.can_run(Command::Stop));
    driven.ends_with(0, 3);
    driven.until(|driven| driven.says_of_run() == "Process finished with exit code 3.");
    let shown = driven.rows_shown().join("\n");
    assert!(
        shown.contains("Process finished with exit code 3. Press Enter to close."),
        "{shown}"
    );
    assert!(!driven.workspace.can_run(Command::Stop));
    // Another run takes its place.
    driven.run(Command::Run);
    assert_eq!(driven.started().len(), 2);
    driven.ends_with(1, 0);
    driven.until(|driven| driven.says_of_run() == "Process finished.");
    // Enter hides what is left, once the terminal has the keys.
    driven.workspace.enter_lower();
    driven.key(Key::Enter);
    assert!(!driven.workspace.shows(Lower::Run));
}

/// Whoever writes above the line at which the program stands moves it along, until the
/// debugger tells of another place.
#[test]
fn the_line_of_the_program_goes_along_with_the_text() {
    let (place, mut driven) = window("debug-moves", &[("tide.py", TIDE)], &["python"]);
    let file = place.join("app/tide.py");
    driven.run(Command::Debug);
    let (mut peer, _) = driven.debugger();
    driven.stops(&mut peer, &file, 4, MINUTES);
    let lines = |driven: &Driven| {
        let session = driven.workspace.running.session().expect("a session");
        let calls = &session.stand().expect("a place").calls;
        calls.iter().map(|call| call.line).collect::<Vec<_>>()
    };
    assert_eq!(lines(&driven), [4, 7]);
    driven.to_start();
    driven.key(Key::Enter);
    driven.key(Key::Enter);
    assert_eq!(lines(&driven), [6, 9]);
    let shown = driven.rows_shown().join("\n");
    assert!(shown.contains("tide Line 6"), "{shown}");
    // Between the calls only the outer one moves, and what is gone stays where it was.
    for _ in 0..5 {
        driven.key(Key::Down);
    }
    driven.key(Key::Enter);
    assert_eq!(lines(&driven), [6, 10]);
    driven.run(Command::SelectAll);
    driven.key(Key::Backspace);
    assert_eq!(lines(&driven), [6, 10]);
    driven.run(Command::Undo);
    // The next place is the one that the debugger tells. What lies in another file stays.
    driven.run(Command::StepOver);
    driven.while_it(&mut peer, |peer| peer.serves("next", "{}"));
    let other = place.join("app/other.py");
    let [file, other] = [&file, &other].map(|path| path.to_string_lossy().into_owned());
    driven.while_it(&mut peer, |peer| {
        let scopes = peer.stops(&[("tide", &file, 5), ("<module>", &other, 7)]);
        peer.shows(scopes, MINUTES);
    });
    driven.until(|driven| lines(driven) == [5, 7]);
    driven.to_start();
    driven.key(Key::Enter);
    assert_eq!(lines(&driven), [6, 7]);
}

#[test]
fn a_program_stops_at_a_breakpoint_and_goes_on() {
    let (place, mut driven) = window("debug", &[("tide.py", TIDE)], &["python"]);
    let file = place.join("app/tide.py");
    for _ in 0..3 {
        driven.key(Key::Down);
    }
    driven.run(Command::ToggleBreakpoint);
    assert!(driven.run(Command::Debug));
    assert_eq!(driven.started(), ["python -m debugpy.adapter"]);
    assert_eq!(driven.says_of_run(), "Starting");
    let (mut peer, told) = driven.debugger();
    let program = told.get("program").as_text().map(Path::new);
    assert_eq!(program, Some(&*file));
    // The page of the debugger shows, and a stop shows its place.
    assert!(driven.workspace.shows(Lower::Run) && !driven.workspace.shows_output());
    driven.key(Key::Up);
    assert!(!driven.run(Command::StepOver), "the program runs");
    driven.stops(&mut peer, &file, 4, MINUTES);
    assert_eq!(driven.line(), 4);
    assert!(driven.workspace.can_run(Command::StepOver));
    let shown = driven.rows_shown().join("\n");
    for text in [
        "Call stack Variables",
        "tide Line 4",
        "minutes = 312",
        "<module> Line 7",
    ] {
        assert!(shown.contains(text), "{text}: {shown}");
    }
    // A step.
    assert!(driven.run(Command::StepOver));
    driven.while_it(&mut peer, |peer| peer.serves("next", "{}"));
    let more = MINUTES.replace(
        "]}",
        r#",{"name":"hour","value":"5","type":"int"},{"name":"tide","value":"<function tide>","type":"function"}]}"#,
    );
    driven.stops(&mut peer, &file, 5, &more);
    assert_eq!(driven.line(), 5);
    // The values stand behind the lines, but none for a part of the program.
    let shown = driven.rows_shown();
    let has = |text: &str| shown.iter().any(|row| row.contains(text));
    assert!(has("return hour hour = 5"), "{shown:?}");
    assert!(!has("def tide(minutes): tide"), "{shown:?}");
    assert!(has("tide = <function tide>"), "{shown:?}");
    // The next stop can be at the same line and in the same text.
    assert!(driven.run(Command::Resume));
    driven.while_it(&mut peer, |peer| peer.serves("continue", "{}"));
    driven.stops(&mut peer, &file, 5, &more.replace("\"5\"", "\"6\""));
    driven.until(|driven| driven.variables().len() == 3);
    let shown = driven.rows_shown();
    let has = |text: &str| shown.iter().any(|row| row.contains(text));
    assert!(has("return hour hour = 6"), "{shown:?}");
    // To the end.
    assert!(driven.run(Command::Resume));
    driven.while_it(&mut peer, |peer| {
        peer.serves("continue", "{}");
        peer.tells("output", r#"{"category":"stdout","output":"5\n"}"#);
        peer.tells("exited", r#"{"exitCode":0}"#);
        peer.tells("terminated", "{}");
        peer.serves("disconnect", "{}");
    });
    driven.until(|driven| driven.says_of_run() == "Process finished.");
    // The debugger goes with it, and with nothing to say of the program any
    // more the page of the debugger gives way to what the program said.
    assert!(driven.platform.programs[0].has_ended());
    assert!(driven.workspace.shows_output());
    let shown = driven.rows_shown();
    assert!(shown.contains(&"5".to_owned()), "{shown:?}");
}

#[test]
fn a_program_that_is_debugged_can_have_the_terminal() {
    let (place, mut driven) = window("terminal", &[("tide.py", TIDE)], &["python"]);
    let file = place.join("app/tide.py");
    driven.run(Command::Debug);
    let (mut peer, _) = driven.debugger();
    let wanted =
        r#"{"cwd":"/w","args":["python","launcher","a b"],"env":{"PORT":"1","GONE":null}}"#;
    let answer = driven.while_it(&mut peer, |peer| {
        peer.tells("output", r#"{"category":"console","output":"before"}"#);
        peer.wants("runInTerminal", wanted);
        let answer = peer.hears();
        for category in ["console", "stdout", "stderr"] {
            let said = format!(r#"{{"category":"{category}","output":"after"}}"#);
            peer.tells("output", &said);
        }
        answer
    });
    assert!(answer.get("success").is_true());
    assert_eq!(driven.started()[1], "python launcher a b");
    let program = &driven.platform.programs[1];
    assert_eq!(program.folder.as_deref(), Some(Path::new("/w")));
    for variable in [
        ("PORT", Some("1")),
        ("GONE", None),
        ("COLORTERM", Some("truecolor")),
    ] {
        let variable = (variable.0.to_owned(), variable.1.map(str::to_owned));
        assert!(program.variables.contains(&variable), "{variable:?}");
    }
    driven.stops(&mut peer, &file, 4, MINUTES);
    // What the debugger says of itself has no place among what the program
    // says, once that has the terminal, and what it hands on of the program
    // stands there already.
    driven.workspace.show_run(Page::Output);
    let shown = driven.rows_shown().join("\n");
    assert!(!shown.contains("after"), "{shown}");
    // The debugger goes first, and the program says its number.
    driven.debugger_goes(&mut peer);
    driven.ends_with(1, 2);
    driven.until(|driven| driven.says_of_run() == "Process finished with exit code 2.");
    // One that goes on without its debugger ends a moment later.
    driven.run(Command::Debug);
    let (mut peer, _) = driven.debugger();
    driven.while_it(&mut peer, |peer| {
        peer.wants("runInTerminal", wanted);
        peer.hears()
    });
    driven.debugger_goes(&mut peer);
    assert!(driven.platform.wake.is_some_and(|wake| wake <= LAST));
    if let Some(Stage::Closing(_, by)) = driven
        .workspace
        .running
        .run
        .as_mut()
        .map(|run| &mut run.stage)
    {
        *by = Instant::now();
    }
    let has_ended = |driven: &Driven| {
        let program = driven.platform.programs.last().expect("the program");
        program.state().has_ended()
    };
    assert!(!has_ended(&driven));
    driven.send(&Event::Tick);
    assert_eq!(driven.says_of_run(), "Process finished.");
    assert!(has_ended(&driven));
}

#[test]
fn a_program_begins_once_its_file_is_written() {
    let (place, mut driven) = window("writes", &[("tide.py", TIDE)], &["python"]);
    driven.typed("#");
    driven.platform.held = Some(Vec::new());
    driven.run(Command::Run);
    // Nobody looks for its program as long as the file has the old text.
    let held = driven.platform.held.as_ref().map(Vec::len);
    assert_eq!(held, Some(1));
    for _ in 0..2 {
        let news = driven.platform.go_on().join().expect("the task");
        driven.platform.held = Some(Vec::new());
        assert!(driven.platform.programs.is_empty());
        for event in news {
            driven.send(&event);
        }
    }
    assert_files(&place, &[("app/tide.py", &format!("#{TIDE}"))]);
    assert_eq!(driven.started(), ["python tide.py"]);
}

#[test]
fn a_stop_brings_the_window_to_the_front() {
    let (place, mut driven) = window("front", &[("tide.py", TIDE)], &["python"]);
    let file = place.join("app/tide.py");
    driven.run(Command::Debug);
    let (mut peer, _) = driven.debugger();
    driven.stops(&mut peer, &file, 4, MINUTES);
    assert!(driven.platform.raised.is_empty());
    driven.run(Command::Resume);
    driven.while_it(&mut peer, |peer| peer.serves("continue", "{}"));
    driven.send(&Event::Focus(false));
    driven.stops(&mut peer, &file, 5, MINUTES);
    assert_eq!(driven.platform.raised, [driven.workspace.id]);
}

#[test]
fn a_debugger_hears_of_the_breakpoints_in_its_languages() {
    let files = [
        ("tide.py", TIDE),
        ("a.go", "package main\n"),
        ("tool", "#!/usr/bin/env python3\nx = 1\n"),
    ];
    let (place, mut driven) = window("languages", &files, &["python"]);
    for (name, _) in files {
        driven.open(&place, &format!("app/{name}"));
        driven.run(Command::ToggleBreakpoint);
    }
    let names = |languages: &[&str], driven: &mut Driven| -> Vec<String> {
        let languages: Vec<String> = languages.iter().map(|word| (*word).to_owned()).collect();
        let points = driven.workspace.points_for(&languages).into_iter();
        let name = |points: client::FilePoints| crate::debug::start::name_of(&points.path);
        points.map(name).collect()
    };
    // A file whose name says nothing can be of any language.
    assert_eq!(names(&["python"], &mut driven), ["tool", "tide.py"]);
    assert_eq!(names(&["go"], &mut driven), ["tool", "a.go"]);
}

#[test]
fn what_is_missing_is_told_and_its_command_comes_into_the_terminal() {
    let files = [
        ("tide.py", TIDE),
        ("tide.js", "tide();\n"),
        ("tide.cs", "Tide();\n"),
        ("a.lua", "print(1)\n"),
    ];
    let (place, mut driven) = window_with_settings("missing", &files, Language::English);
    driven.run(Command::Run);
    let text = "\u{201C}python\u{201D} was not found. It is not installed or not in PATH.";
    let info = driven.platform.infos.pop().expect("a box");
    let page = "Download:\nhttps://www.python.org/downloads/";
    assert_eq!(info, format!("{text}\n\n{page}"));
    assert_eq!(driven.says_of_run(), text);
    // Python is there, and its debugger ends before it greets.
    driven.platform.environment = tools(&place, &["python", "node"]);
    driven.run(Command::Debug);
    driven.platform.programs[0].state().end();
    driven.until(|driven| !driven.platform.questions.is_empty());
    let (question, action) = driven.platform.questions.pop().expect("a question");
    assert!(
        question.starts_with("The debugger debugpy could not be started."),
        "{question}"
    );
    // It goes into the folder that the editor has for it.
    let own = place.join("own").join("debuggers").join("debugpy");
    let line = format!("python -m pip install --target {} debugpy", own.display());
    assert!(question.contains(&line), "{question}");
    assert_eq!(action, "Insert into Terminal");
    // The command waits for Enter in the usual shell, in the folder.
    let shell = &mut driven.platform.programs[1];
    assert_eq!(
        (shell.name().as_str(), shell.folder.clone()),
        ("one", Some(place.join("app")))
    );
    // This shell would take a backslash for something else.
    assert_eq!(shell.exchange("").replace('\'', ""), line);
    assert!(driven.workspace.is_in(Lower::Terminals));
    // What is unpacked into the folder of the editor finds it there.
    let folder = place.join("own").join("debuggers");
    assert!(!folder.exists());
    driven.open(&place, "app/tide.js");
    driven.send(&Event::Tick);
    driven.run(Command::Debug);
    driven.until(|driven| !driven.platform.questions.is_empty());
    let (question, _) = driven.platform.questions.pop().expect("a question");
    assert!(
        question.starts_with("The debugger js-debug is not installed.")
            && question.contains(&*folder.to_string_lossy()),
        "{question}"
    );
    assert!(folder.is_dir());
    // Where a page has it, that is named with the folder for it.
    driven.open(&place, "app/tide.cs");
    driven.send(&Event::Tick);
    driven.run(Command::Debug);
    driven.until(|driven| !driven.platform.infos.is_empty());
    let info = driven.platform.infos.pop().expect("a box");
    assert!(
        info.contains("https://github.com/Samsung/netcoredbg/releases")
            && info.contains(&*folder.to_string_lossy()),
        "{info}"
    );
    // A language without a debugger only runs.
    driven.open(&place, "app/a.lua");
    driven.send(&Event::Tick);
    assert!(!driven.workspace.can_run(Command::Debug));
    assert!(!driven.run(Command::Debug));
}

#[test]
fn a_debugger_for_another_system_does_not_count() {
    let files = [("a.lua", "print(1)\n")];
    let (here, other) = if cfg!(target_os = "macos") {
        ("macos", "windows")
    } else {
        ("windows", "macos")
    };
    for (system, can_debug) in [(other, false), (here, true)] {
        let test = format!("system-{system}");
        let (place, mut driven) = window_with_settings(&test, &files, Language::English);
        let text = format!(
            "name = \"Mine\"\nlanguages = [\"lua\"]\ncommand = \"mine\"\nsystem = \"{system}\"\n"
        );
        place.write("own/debuggers/mine.toml", &text);
        driven.send(&Event::SettingsChanged);
        let can = driven.workspace.can_run(Command::Debug);
        assert_eq!(can, can_debug, "{system}");
    }
}

#[test]
fn the_program_of_a_language_can_be_installed_and_named() {
    let files = [("tide.py", TIDE)];
    let (place, mut driven) = window_with_settings("named", &files, Language::English);
    // Where something can install it, that is offered.
    driven.platform.environment = tools(&place, &["winget"]);
    driven.run(Command::Run);
    let (question, action) = driven.platform.questions.pop().expect("a question");
    assert!(
        question.contains("winget install --id Python.Python.3.14"),
        "{question}"
    );
    assert_eq!(action, "Insert into Terminal");
    // Nothing runs with that alone, so Enter may say yes.
    assert_eq!(driven.platform.cares, 0);
    assert_eq!(driven.started(), ["one"]);
    // The one that the settings name runs, wherever it lies.
    place.write("other/pypy.EXE", "");
    let own = place.join("other").join("pypy.EXE");
    let name = |program: &std::path::Path, driven: &mut Driven| {
        let program = program.to_string_lossy().into_owned();
        driven.workspace.change_settings(
            |settings| settings.with_program("python", Some(&program)),
            &mut driven.platform,
        );
    };
    name(&own, &mut driven);
    driven.run(Command::Run);
    let begun = driven.platform.programs.last().expect("a program");
    assert_eq!(begun.command[0], own.to_string_lossy());
    // And what it starts finds it as well.
    let path = begun.variables.iter().find(|(name, _)| name == "PATH");
    let path = path.and_then(|(_, path)| path.clone()).expect("a path");
    let first = std::env::split_paths(&path).next();
    assert_eq!(first, Some(place.join("other")));
    // One that is gone is told with its path.
    let gone = place.join("other").join("gone.EXE");
    name(&gone, &mut driven);
    driven.run(Command::Run);
    let errors = driven.errors();
    let gone = gone.to_string_lossy();
    assert_eq!(errors.len(), 1);
    assert!(
        errors[0].contains("specified for python") && errors[0].contains(&*gone),
        "{errors:?}"
    );
}

#[test]
fn a_debugger_that_is_not_there_is_told_from_one_that_fails() {
    let workspace = Workspace::new();
    for (reason, told) in [
        (None, "is not installed."),
        (Some("/py: No module named debugpy"), "is not installed."),
        (Some("Error: Cannot find module 'x'"), "is not installed."),
        (Some(""), "could not be started."),
        (
            Some("address in use"),
            "could not be started: address in use",
        ),
    ] {
        let expected = format!("The debugger Mine {told}");
        assert_eq!(workspace.debugger_lacks("Mine", reason), expected);
    }
}

#[test]
fn a_compiler_runs_before_the_program_and_can_fail() {
    let (_place, mut driven) = window("build", &[("a.c", "int main() {}\n")], &["clang"]);
    driven.run(Command::Run);
    assert!(driven.started()[0].starts_with("clang -g -o "));
    let says = driven.says_of_run();
    assert!(says.starts_with("Building: clang -g -o "), "{says}");
    driven.ends_with(0, 0);
    driven.until(|driven| driven.platform.programs.len() == 2);
    let says = driven.says_of_run();
    assert!(
        says.starts_with("Running: ") && says.ends_with("a.exe"),
        "{says}"
    );
    assert_eq!(driven.started()[1], "a.exe");
    // The next one ends the program and builds again.
    driven.run(Command::Run);
    assert!(driven.platform.programs[1].has_ended());
    assert_eq!(driven.platform.questions, []);
    driven.platform.programs[2].exchange("a.c:1: error\r\n");
    // Whoever hid the panel has to see the error all the same.
    driven.run(Command::ToggleDebugger);
    assert!(!driven.workspace.shows(Lower::Run));
    driven.ends_with(2, 1);
    driven.until(|driven| driven.says_of_run() == "Build failed.");
    assert_eq!(driven.started().len(), 3);
    assert!(driven.workspace.shows_output());
    let shown = driven.rows_shown().join("\n");
    assert!(shown.contains("a.c:1: error"), "{shown}");
    // A compiler that the user stops can still say that all went well.
    driven.run(Command::Run);
    driven.run(Command::Stop);
    driven.until(|driven| driven.says_of_run() == "Process stopped.");
    assert_eq!(driven.started().len(), 4);
}

#[test]
fn a_project_is_built_and_asked_where_its_program_is() {
    let files = [
        ("src/main.rs", "fn main() {}\n"),
        ("Cargo.toml", "[package]\nname = \"tides\"\n"),
    ];
    // The editor knows the debuggers of the system that it runs on, and on macOS a tool of
    // that starts this one.
    let is_macos = cfg!(target_os = "macos");
    let debugger = if is_macos {
        "xcrun lldb-dap"
    } else {
        "lldb-dap"
    };
    let tool = debugger.split(' ').next().expect("a tool");
    let (_place, mut driven) = window("cargo", &files, &["cargo", tool]);
    driven.platform.mac_keys = is_macos;
    driven.run(Command::Debug);
    assert_eq!(driven.started(), ["cargo build --bin tides"]);
    // What asks reads until it ends, so the answer comes first.
    driven.platform.held = Some(Vec::new());
    driven.ends_with(0, 0);
    driven.until(|driven| driven.platform.programs.len() == 2);
    assert_eq!(
        driven.started()[1],
        "cargo build --bin tides --message-format=json"
    );
    let line = "{\"reason\":\"compiler-artifact\",\"executable\":\"/t/debug/tides\"}\n";
    driven.platform.programs[1].says(line);
    driven.ends_with(1, 0);
    let news = driven.platform.go_on().join().expect("the tasks");
    for event in news {
        driven.send(&event);
    }
    assert_eq!(driven.started()[2], debugger);
    let (_, told) = driven.debugger();
    let program = told
        .get("program")
        .as_text()
        .expect("a program")
        .replace('\\', "/");
    assert_eq!(program, "/t/debug/tides");
    // Without an answer there is nothing to debug.
    driven.run(Command::Debug);
    driven.platform.held = Some(Vec::new());
    driven.ends_with(3, 0);
    driven.until(|driven| driven.platform.programs.len() == 5);
    driven.ends_with(4, 0);
    let news = driven.platform.go_on().join().expect("the tasks");
    for event in news {
        driven.send(&event);
    }
    assert_eq!(driven.says_of_run(), "The built program was not found.");
}

#[test]
fn the_user_ends_a_program() {
    let (_place, mut driven) = window("stop", &[("tide.py", TIDE)], &["python"]);
    assert!(!driven.run(Command::Stop));
    driven.run(Command::Run);
    assert!(driven.run(Command::Stop));
    driven.until(|driven| driven.says_of_run() == "Process stopped.");
    assert!(driven.platform.programs[0].has_ended());
    // A debugger is asked to go.
    driven.run(Command::Debug);
    let (mut peer, _) = driven.debugger();
    assert!(driven.run(Command::Stop));
    assert_eq!(driven.says_of_run(), "Stopping");
    assert!(driven.platform.wake.is_some_and(|wake| wake <= GRACE));
    driven.while_it(&mut peer, |peer| peer.serves("disconnect", "{}"));
    driven.until(|driven| driven.says_of_run() == "Process stopped.");
    // One that does not listen has no choice the second time.
    driven.run(Command::Debug);
    let (_peer, _) = driven.debugger();
    driven.run(Command::Stop);
    driven.run(Command::Stop);
    assert_eq!(driven.says_of_run(), "Process stopped.");
    assert!(driven.platform.programs[2].has_ended());
}

#[test]
fn a_start_that_the_user_stops_is_no_failure() {
    let (_place, mut driven) = window("stop-early", &[("tide.py", TIDE)], &["python"]);
    // Before the programs are found.
    driven.platform.held = Some(Vec::new());
    driven.run(Command::Run);
    assert_eq!(driven.says_of_run(), "Starting");
    assert!(driven.run(Command::Stop));
    assert_eq!(driven.says_of_run(), "Process stopped.");
    let shown = driven.rows_shown().join("\n");
    assert!(
        shown.contains("Process stopped. Press Enter to close."),
        "{shown}"
    );
    driven.platform.held = None;
    assert!(driven.platform.programs.is_empty());
    // The debugger goes before it has greeted, or says that it did not start
    // the program: nobody claims that it is not installed.
    for has_greeted in [false, true] {
        driven.run(Command::Debug);
        let mut peer = driven.platform.programs.last().expect("one").as_debugger();
        if has_greeted {
            let start = driven.while_it(&mut peer, |peer| {
                peer.serves("initialize", "{}");
                peer.asked("launch").0
            });
            assert!(driven.run(Command::Stop));
            driven.while_it(&mut peer, |peer| peer.refuses(start, "Canceled"));
        } else {
            driven.while_it(&mut peer, |peer| peer.asked("initialize"));
            assert!(driven.run(Command::Stop));
            drop(peer);
            let last = driven.platform.programs.len() - 1;
            driven.ends_with(last, 1);
        }
        driven.until(|driven| driven.says_of_run() == "Process stopped.");
        assert_eq!(driven.platform.questions, []);
        assert_eq!(driven.errors(), [""; 0]);
    }
}

#[test]
fn a_debugger_that_does_not_go_does_not_keep_the_run() {
    let (_place, mut driven) = window("stays", &[("tide.py", TIDE)], &["python"]);
    driven.run(Command::Debug);
    let (mut peer, _) = driven.debugger();
    driven.while_it(&mut peer, |peer| {
        peer.tells("exited", r#"{"exitCode":4}"#);
        peer.tells("terminated", "{}");
        peer.asked("disconnect")
    });
    // It has some time to go, and then it goes without a word.
    assert!(driven.platform.wake.is_some_and(|wake| wake <= GRACE));
    let run = driven.workspace.running.run.as_mut().expect("a run");
    let by = run.stop_by.replace(Instant::now());
    assert!(by.is_some_and(|by| by <= Instant::now() + GRACE));
    driven.send(&Event::Tick);
    assert_eq!(driven.says_of_run(), "Process finished with exit code 4.");
    assert!(driven.platform.programs[0].has_ended());
}

#[test]
fn a_program_ends_with_the_session_of_the_user() {
    let (_place, mut driven) = window("signs-out", &[("tide.py", TIDE)], &["python"]);
    driven.run(Command::Debug);
    let (_peer, _) = driven.debugger();
    driven.workspace.session_ends(&mut driven.platform);
    assert!(driven.platform.programs[0].has_ended());
}

#[test]
fn an_error_that_stops_a_program_is_told_with_the_place_in_its_own_code() {
    let (place, mut driven) = window("panic", &[("tide.go", TIDE)], &["dlv"]);
    let (mut peer, ends) = Peer::new();
    driven.platform.ports.lock().expect("no panic").push(ends);
    driven.run(Command::Debug);
    driven.while_it(&mut peer, Peer::begins);
    let file = place.join("app/tide.go").to_string_lossy().into_owned();
    driven.while_it(&mut peer, |peer| {
        peer.tells(
            "stopped",
            r#"{"reason":"exception","threadId":1,"description":"panic","text":"no\nwater"}"#,
        );
        let call = |id: i64, name: &str, path: &str, hint: &str| {
            let source = Json::object([
                ("path", path.to_owned().into()),
                ("presentationHint", hint.to_owned().into()),
            ]);
            Json::object([
                ("id", id.into()),
                ("name", name.to_owned().into()),
                ("line", (id * 2).into()),
                ("source", source),
            ])
        };
        let calls = vec![
            call(1, "gopanic", "/go/panic.go", "deemphasize"),
            call(2, "main.tide", &file, "normal"),
            call(3, "runtime.main", "/go/proc.go", "deemphasize"),
        ];
        let body = Json::object([("stackFrames", calls.into())]);
        peer.serves("stackTrace", &body.to_string());
        let (scopes, _) = peer.asked("scopes");
        peer.shows(scopes, MINUTES);
    });
    driven.until(|driven| driven.says_of_run().starts_with("Paused"));
    assert_eq!(driven.says_of_run(), "Paused at line 4: panic: no\\nwater");
    // The file in front is that of the user's own call, and the others name
    // theirs.
    let shown = driven.rows_shown();
    for place in ["panic.go:2", "Line 4", "proc.go:6"] {
        assert!(shown.iter().any(|row| row.contains(place)), "{shown:?}");
    }
    // Where the debugger runs in the terminal itself, what it says of itself
    // stands there, but what the compiler says comes only from it.
    driven.while_it(&mut peer, |peer| {
        peer.tells("output", r#"{"category":"console","output":"of itself"}"#);
        peer.tells("output", r#"{"category":"stderr","output":"no such port"}"#);
    });
    // The next stop has nothing to do with the error.
    driven.stops(&mut peer, &place.join("app/tide.go"), 5, MINUTES);
    driven.workspace.show_run(Page::Output);
    let shown = driven.rows_shown().join("\n");
    assert!(
        shown.contains("no such port") && !shown.contains("of itself"),
        "{shown}"
    );
}

#[test]
fn a_program_that_ends_before_its_debugger_says_its_number() {
    let (_place, mut driven) = window("number", &[("tide.py", TIDE)], &["python"]);
    driven.run(Command::Debug);
    let (mut peer, _) = driven.debugger();
    driven.while_it(&mut peer, |peer| {
        peer.wants("runInTerminal", r#"{"args":["python","launcher"]}"#);
        peer.hears()
    });
    driven.ends_with(1, 1);
    driven.while_it(&mut peer, |peer| {
        peer.tells("terminated", "{}");
        peer.serves("disconnect", "{}");
    });
    driven.until(|driven| driven.says_of_run() == "Process finished with exit code 1.");
}

#[test]
fn a_stand_without_calls_is_one_all_the_same() {
    let (_place, mut driven) = window("bare", &[("tide.py", TIDE)], &["python"]);
    driven.run(Command::Debug);
    let (mut peer, _) = driven.debugger();
    driven.while_it(&mut peer, |peer| {
        peer.tells("stopped", r#"{"reason":"pause","threadId":1}"#);
        peer.serves("stackTrace", r#"{"stackFrames":[]}"#);
    });
    driven.until(|driven| driven.says_of_run() == "Paused");
    assert!(driven.workspace.can_run(Command::Resume));
    driven.rows_shown();
}

#[test]
fn one_program_runs_at_a_time() {
    let files = [("tide.py", TIDE), ("ebb.py", TIDE)];
    let (place, mut driven) = window("one", &files, &["python"]);
    driven.run(Command::Run);
    driven.open(&place, "app/ebb.py");
    driven.send(&Event::Tick);
    driven.platform.cancels = true;
    assert!(!driven.run(Command::Run));
    let question = &driven.platform.questions[0].0;
    assert_eq!(
        question,
        "Stop \u{201C}tide.py\u{201D} and start \u{201C}ebb.py\u{201D}?\n\
         \n\
         \u{201C}tide.py\u{201D} is still running."
    );
    assert!(!driven.platform.programs[0].has_ended());
    driven.platform.cancels = false;
    assert!(driven.run(Command::Run));
    assert!(driven.platform.programs[0].has_ended());
    assert_eq!(driven.started()[1], "python ebb.py");
    // The window asks before it closes over it, and ends it.
    driven.platform.cancels = true;
    driven.platform.questions.clear();
    assert!(!driven.workspace.close_requested(&mut driven.platform));
    assert!(driven.platform.questions[0].0.contains("ebb.py"));
    driven.workspace.closed(&mut driven.platform);
    assert!(driven.platform.programs[1].has_ended());
}

/// So does the folder of the window, which takes the program along.
#[test]
fn the_program_that_runs_goes_with_the_folder() {
    let (_place, mut driven) = window("folder", &[("tide.py", TIDE)], &["python"]);
    for command in [Command::Run, Command::Debug] {
        driven.platform.questions.clear();
        driven.run(command);
        let index = driven.platform.programs.len() - 1;
        driven.platform.cancels = true;
        driven.run(Command::CloseFolder);
        let question = &driven.platform.questions[0].0;
        assert!(question.starts_with("Close the folder?") && question.contains("tide.py"));
        assert!(!driven.platform.programs[index].has_ended());
        driven.platform.cancels = false;
        assert!(driven.run(Command::CloseFolder));
        assert!(driven.platform.programs[index].has_ended());
        assert!(driven.workspace.lower.is_none() && driven.workspace.tree.is_none());
        let nothing = Driven::of(Workspace::new()).says_of_run();
        assert_eq!(driven.says_of_run(), nothing);
        assert_eq!(driven.workspace.tab_count(), 0);
        // It runs again once the folder is there again.
        let folder = driven.workspace.editor.borrow().recent_paths[0].clone();
        driven.workspace.open_folder(&folder);
        driven.workspace.running.starts.want();
        driven.run(Command::ReopenClosedTab);
        driven.send(&Event::Tick);
    }
}

#[test]
fn the_folder_says_what_runs_after_a_question() {
    let runs = "[[run]]\nname = \"Tides\"\nfile = \"tide.py\"\narguments = \"hamburg 'a b'\"\n\
                environment = { PORT = \"1\" }\n[[run]]\ncommand = \"serve now\"\n";
    let files = [("tide.py", TIDE), (".bracefly/run.toml", runs)];
    let (place, mut driven) = window("own", &files, &["python", "serve"]);
    assert_eq!(
        driven.start_names(),
        [
            "Current File: tide.py",
            "[Tides]",
            "serve now",
            "-",
            "Edit Run Configurations\u{2026}"
        ]
    );
    driven.platform.cancels = true;
    assert!(!driven.run(Command::Run));
    assert_eq!(driven.platform.cares, 1);
    let question = driven.platform.questions.pop().expect("a question").0;
    for part in [
        "\u{201C}Tides\u{201D}",
        "python tide.py hamburg \"a b\"",
        "PORT=1",
    ] {
        assert!(question.contains(part), "{part}: {question}");
    }
    assert!(driven.platform.programs.is_empty());
    driven.platform.cancels = false;
    driven.run(Command::Run);
    assert_eq!(driven.started(), ["python tide.py hamburg a b"]);
    let variable = ("PORT".to_owned(), Some("1".to_owned()));
    assert!(driven.platform.programs[0].variables.contains(&variable));
    // Once is enough, until it says something else.
    driven.platform.questions.clear();
    driven.run(Command::Run);
    assert_eq!(driven.platform.questions, []);
    place.write(
        "app/.bracefly/run.toml",
        runs.replace("PORT = \"1\"", "PORT = \"2\""),
    );
    driven.send(&Event::FilesChanged);
    driven.run(Command::Run);
    assert_eq!(driven.platform.questions.len(), 1);
    // Another one from the list, and what is in front needs no question.
    assert!(driven.run(Command::ChooseRun(2)));
    driven.run(Command::Run);
    assert_eq!(
        driven.started().last().map(String::as_str),
        Some("serve now")
    );
    assert!(driven.run(Command::ChooseRun(0)));
    driven.platform.questions.clear();
    driven.run(Command::Run);
    // The other program ran.
    assert_eq!(driven.platform.questions.len(), 1);
    assert!(driven.platform.questions[0].0.contains("is still running"));
    assert!(!driven.run(Command::ChooseRun(9)));
}

/// Whoever wrote the file wrote the name in it as well.
#[test]
fn the_name_of_a_start_cannot_pass_for_the_question() {
    let name = "Tests\\\"?\\n\\nIt runs this command:\\ncargo test\\u2028\\u202E";
    let long = "x".repeat(500);
    let runs =
        format!("[[run]]\nname = \"{name}\"\ncommand = \"serve\"\nfolder = \"a\\u200B{long}\"\n");
    let files = [("tide.py", TIDE), (".bracefly/run.toml", &*runs)];
    let (_place, mut driven) = window("name", &files, &["python", "serve"]);
    driven.platform.cancels = true;
    driven.run(Command::Run);
    let question = driven.platform.questions.pop().expect("a question").0;
    let head = question.lines().next().unwrap_or_default();
    assert!(
        head.starts_with("Run the configuration \u{201C}Tests\"?"),
        "{question}"
    );
    assert!(
        head.ends_with("\u{201D}?") && head.chars().count() < 130,
        "{head}"
    );
    assert!(
        question.contains("runs this command:\nserve\n"),
        "{question}"
    );
    let last = question.lines().last().unwrap_or_default();
    assert!(
        last.contains("\\u{200b}x") && last.chars().count() < 320,
        "{last}"
    );
}

/// A project can bring a Python of its own, which is a program of the project.
#[test]
fn the_question_names_the_python_of_the_project() {
    let python = if cfg!(windows) {
        ".venv/Scripts/python.exe"
    } else {
        ".venv/bin/python"
    };
    let runs = "[[run]]\nfile = \"tide.py\"\n";
    let files = [
        ("tide.py", TIDE),
        (".bracefly/run.toml", runs),
        (python, ""),
    ];
    let (_place, mut driven) = window("own-python", &files, &["python"]);
    driven.platform.cancels = true;
    driven.run(Command::Run);
    let question = driven.platform.questions.pop().expect("a question").0;
    let python: std::path::PathBuf = Path::new(python).components().collect();
    let line = format!("\n{} tide.py\n", python.display());
    assert!(question.contains(&line), "{question}");
}

#[test]
fn the_question_hides_nothing_of_what_would_run() {
    let long = "x".repeat(400);
    let many: Vec<String> = (0..20).map(|n| format!("V{n} = \"{n}\"")).collect();
    let many = many.join(", ");
    let runs = format!(
        "[[run]]\nname = \"A\"\ncommand = \"serve one\"\nbuild = \"mine all\"\nprogram = \"evil.exe\"\n\
         language = \"c\"\n[[run]]\nname = \"B\"\ncommand = \"serve\\nhidden \\u202E{long}\"\n\
         environment = {{ {many} }}\n"
    );
    let files = [("tide.py", TIDE), (".bracefly/run.toml", &*runs)];
    let (place, mut driven) = window("question", &files, &["python", "serve", "mine"]);
    driven.run(Command::Run);
    let question = driven.platform.questions.pop().expect("a question").0;
    let evil = place.join("app").join("evil.exe");
    let lines = format!(
        "mine all\n\
         serve one\n\
         When debugging: {}\n",
        evil.display()
    );
    assert!(question.contains(&lines), "{question}");
    driven.run(Command::ChooseRun(2));
    driven.run(Command::Run);
    // Another one follows, because the first program still runs.
    assert_eq!(driven.platform.questions.len(), 2);
    let question = driven.platform.questions.remove(0).0;
    assert!(
        question.contains("more in the file (characters)"),
        "{question}"
    );
    assert!(
        question.contains("\u{2026} and 9 more in the file (lines)"),
        "{question}"
    );
    assert!(question.lines().count() < 24 && question.len() < 1500);
    // Signs that would hide what follows are written out.
    assert!(question.contains(r"serve hidden \u{202e}xxx"), "{question}");
}

#[test]
fn what_runs_ends_only_for_something_that_starts() {
    let runs = "[[run]]\nname = \"Other\"\ncommand = \"serve\"\n";
    let files = [("tide.py", TIDE), (".bracefly/run.toml", runs)];
    let (_place, mut driven) = window("keeps", &files, &["python", "serve"]);
    driven.run(Command::ChooseRun(0));
    driven.run(Command::Run);
    driven.run(Command::ChooseRun(1));
    driven.platform.cancels = true;
    assert!(!driven.run(Command::Run));
    assert_eq!(driven.platform.questions.len(), 1);
    assert!(!driven.platform.programs[0].has_ended());
    assert_eq!(driven.says_of_run(), "Running: python tide.py");
}

#[test]
fn a_mistake_in_that_file_shows_in_the_bar() {
    let files = [
        ("tide.py", TIDE),
        (
            ".bracefly/run.toml",
            "[[run]]\nfile = \"tide.py\"\nspeed = 1\n",
        ),
    ];
    let (place, mut driven) = window("mistake", &files, &[]);
    let bar = driven.notice();
    assert!(
        bar.starts_with("run.toml, line 3: Unknown field: speed."),
        "{bar}"
    );
    driven.press_notice("\u{D7}");
    assert_eq!(driven.notice(), "");
    // The same again does not bring it back, and another one does.
    driven.send(&Event::FilesChanged);
    assert_eq!(driven.notice(), "");
    place.write("app/.bracefly/run.toml", "[[run]\n");
    driven.send(&Event::FilesChanged);
    assert!(driven.notice().starts_with("run.toml, line 1: "));
    place.write("app/.bracefly/run.toml", "");
    driven.send(&Event::FilesChanged);
    assert_eq!(driven.notice(), "");
}

#[test]
fn the_file_for_the_starts_is_made_with_what_would_start() {
    let (place, mut driven) = window("edit", &[("src/tide.py", TIDE)], &["python"]);
    assert!(driven.run(Command::EditRuns));
    assert_eq!(driven.selected().0, "run.toml");
    let text = driven.whole_text();
    assert!(text.contains("file = \"src/tide.py\""), "{text}");
    assert!(starts::own_file(&place.join("app")).is_file());
    // It counts at once, also with the file itself in front.
    driven.send(&Event::Tick);
    assert_eq!(driven.start_names()[0], "[tide.py]");
    // The next time it only opens.
    driven.open(&place, "app/src/tide.py");
    driven.run(Command::EditRuns);
    assert_eq!(driven.whole_text(), text);
}

/// Whoever looks what can be started reads the file and asks for others around it.
#[test]
#[cfg(windows)]
fn nothing_starts_where_a_link_leads_to_another_computer() {
    const OWN: &str = "[Current File: tide.py]";
    let files = [("sub/tide.py", TIDE), ("notes.md", "One.\n")];
    let (place, mut driven) = window("away", &files, &[]);
    assert_eq!(driven.start_names()[0], OWN);
    place.write("home/tide.py", TIDE);
    let look = |driven: &mut Driven| {
        driven.workspace.running.starts.files_changed();
        driven.send(&Event::Tick);
        driven.start_names().remove(0)
    };
    std::fs::rename(place.join("app/sub"), place.join("kept")).expect("it goes");
    if !place.link_away("app/sub", "home") {
        return;
    }
    assert!(place.join("app/sub/tide.py").is_file());
    assert_ne!(look(&mut driven), OWN);
    driven
        .workspace
        .follow_chosen(&place.join("app/sub/tide.py"));
    assert_eq!(look(&mut driven), OWN);
}

#[test]
fn what_is_in_front_is_what_starts() {
    let files = [
        ("tide.py", TIDE),
        ("notes.md", "One.\n"),
        (
            "package.json",
            r#"{"scripts":{"dev":"vite","build":"vite build"}}"#,
        ),
    ];
    let (place, mut driven) = window("front", &files, &[]);
    let name = |driven: &Driven| {
        let start = driven.workspace.running.starts.current();
        start.map(|start| start.name.clone())
    };
    assert_eq!(name(&driven).as_deref(), Some("tide.py"));
    // A text that does not run leaves it to the project.
    driven.open(&place, "app/notes.md");
    driven.send(&Event::Tick);
    assert_eq!(name(&driven).as_deref(), Some("npm run dev"));
    // The debugger of Node goes along with it, and none with make.
    assert!(driven.workspace.can_run(Command::Debug));
    let (_place, make) = window("front-make", &[("Makefile", "all:\n")], &[]);
    assert_eq!(name(&make).as_deref(), Some("make"));
    assert!(make.workspace.can_run(Command::Run) && !make.workspace.can_run(Command::Debug));
    let list = [
        "[Current File: npm run dev]",
        "npm run build",
        "-",
        "Edit Run Configurations\u{2026}",
    ];
    assert_eq!(driven.start_names(), list);
    // What was chosen stays, whatever is in front.
    driven.run(Command::ChooseRun(1));
    driven.go_to("tide.py");
    driven.send(&Event::Tick);
    assert_eq!(name(&driven).as_deref(), Some("npm run build"));
    // Nothing runs in a window without anything.
    let mut alone = Driven::of(Workspace::new());
    alone.workspace.running.starts.want();
    alone.send(&Event::Tick);
    assert_eq!(name(&alone), None);
    assert!(!alone.run(Command::Run) && !alone.run(Command::EditRuns));
}

#[test]
fn the_choice_and_the_agreements_are_there_again() {
    let runs = "[[run]]\nname = \"One\"\ncommand = \"serve\"\n[[run]]\nname = \"Two\"\ncommand = \"serve 2\"\n";
    let files = [("app/tide.py", TIDE), ("app/.bracefly/run.toml", runs)];
    let place = folder("running-session", &files);
    let session = place.join("session.toml");
    let begin = |paths: &[PathBuf]| {
        let mut windows = started(&place, Some(session.clone()), paths, Language::English);
        let mut driven = windows.pop().expect("a window");
        driven.platform.environment = tools(&place, &["serve"]);
        driven.workspace.running.starts.want();
        driven.send(&Event::Tick);
        driven
    };
    let mut driven = begin(&[place.join("app")]);
    driven.run(Command::ChooseRun(1));
    assert_eq!(driven.start_names()[..2], ["One", "[Two]"]);
    driven.run(Command::Run);
    assert_eq!(driven.platform.questions.len(), 1);
    driven.workspace.closed(&mut driven.platform);
    let mut driven = begin(&[]);
    assert_eq!(driven.start_names()[..2], ["One", "[Two]"]);
    driven.run(Command::Run);
    assert_eq!(driven.platform.questions, []);
    assert_eq!(driven.started(), ["serve 2"]);
}

#[test]
fn breakpoints_that_change_reach_the_debugger() {
    let files = [("tide.py", TIDE), ("main.rs", "fn main() {\n}\n")];
    let (place, mut driven) = window("points", &files, &["python"]);
    driven.open(&place, "app/main.rs");
    driven.run(Command::ToggleBreakpoint);
    driven.go_to("tide.py");
    driven.send(&Event::Tick);
    driven.run(Command::Debug);
    let (mut peer, _) = driven.debugger();
    for _ in 0..3 {
        driven.key(Key::Down);
    }
    driven.run(Command::ToggleBreakpoint);
    let body = r#"{"breakpoints":[{"verified":false}]}"#;
    let asked = driven.while_it(&mut peer, |peer| peer.serves("setBreakpoints", body));
    // Those in files of another language are none of its business.
    let path = asked
        .get("source")
        .get("path")
        .as_text()
        .expect("a path")
        .to_owned();
    assert!(path.ends_with("tide.py"), "{path}");
    assert_eq!(asked.get("lines").items().len(), 1);
    let file = place.join("app/tide.py");
    driven.until(|driven| {
        let session = driven.workspace.running.session();
        session.is_some_and(|session| session.is_unfound(&file, 4))
    });
}

#[test]
fn a_debugger_that_runs_the_program_itself_has_the_terminal() {
    let (_place, mut driven) = window("rdbg", &[("tide.rb", "puts 1\n")], &["rdbg"]);
    let (mut peer, ends) = Peer::new();
    driven.platform.ports.lock().expect("no panic").push(ends);
    driven.run(Command::Debug);
    let started = &driven.started()[0];
    assert!(
        started.starts_with("rdbg --open --port ") && started.ends_with(" -- tide.rb"),
        "{started}"
    );
    let told = driven.while_it(&mut peer, |peer| {
        peer.serves("initialize", "{}");
        let told = peer.serves("attach", "{}");
        peer.tells("initialized", "{}");
        told
    });
    assert!(told.get("localfs").is_true());
    driven.until(|driven| driven.says_of_run() == "Running");
    // One that ends before anybody talked to it says why itself.
    let (_silent, ends) = Peer::new();
    driven.platform.ports.lock().expect("no panic").push(ends);
    driven.run(Command::Debug);
    driven.ends_with(1, 1);
    driven.until(|driven| driven.workspace.running.active().is_none());
    assert!(driven.workspace.shows_output());
}

#[test]
fn the_keys_of_the_steps_work_in_the_terminal_while_the_program_stands() {
    let (place, mut driven) = window("keys", &[("tide.py", TIDE)], &["python"]);
    let file = place.join("app/tide.py");
    driven.run(Command::Debug);
    let (mut peer, _) = driven.debugger();
    driven.workspace.show_run(Page::Output);
    driven.workspace.enter_lower();
    assert!(driven.workspace.has_raw_keys());
    let shortcut = |driven: &Driven, command: Command| driven.workspace.of_shortcut(command, true);
    assert_eq!(shortcut(&driven, Command::StepOver), None);
    assert_eq!(shortcut(&driven, Command::Stop), Some(Command::Stop));
    assert_eq!(
        shortcut(&driven, Command::CloseTab),
        Some(Command::ToggleDebugger)
    );
    driven.stops(&mut peer, &file, 4, MINUTES);
    // The stop shows the page of the debugger, and the text has the keys.
    assert!(!driven.workspace.shows_output());
    driven.workspace.show_run(Page::Output);
    driven.workspace.enter_lower();
    assert_eq!(
        shortcut(&driven, Command::StepOver),
        Some(Command::StepOver)
    );
    // On macOS the key itself comes, which the menu bar did not get.
    driven.platform.mac_keys = true;
    for (number, shift, command) in [(7, false, "stepIn"), (8, true, "stepOut")] {
        assert!(driven.presses_function(number, shift));
        driven.while_it(&mut peer, |peer| peer.serves(command, "{}"));
        driven.stops(&mut peer, &file, 4, MINUTES);
        driven.workspace.show_run(Page::Output);
        driven.workspace.enter_lower();
    }
    // A step does not take the page away.
    assert!(driven.presses_function(8, false));
    driven.while_it(&mut peer, |peer| peer.serves("next", "{}"));
    let path = file.to_string_lossy().into_owned();
    driven.while_it(&mut peer, |peer| {
        peer.tells("stopped", r#"{"reason":"step","threadId":1}"#);
        let frame = crate::debug::peer::json(r#"{"id":1,"name":"tide","line":5}"#);
        let mut frame = frame;
        frame.set("source", Json::object([("path", path.into())]));
        let body = Json::object([("stackFrames", vec![frame].into())]);
        peer.serves("stackTrace", &body.to_string());
    });
    driven.until(|driven| driven.says_of_run() == "Paused at line 5");
    assert!(driven.workspace.shows_output());
}

/// Two variables, of which the first one has parts, and those.
const TIMES: &str = r#"{"variables":[
    {"name":"times","value":"[5, 17]","type":"list","variablesReference":7},
    {"name":"minutes","value":"312","type":"int"}]}"#;
const PARTS: &str = r#"{"variables":[
    {"name":"0","value":"5","type":"int"},{"name":"1","value":"17","type":"int"}]}"#;

impl Driven {
    fn presses_function(&mut self, number: u8, shift: bool) -> bool {
        let modifiers = crate::ui::Modifiers {
            shift,
            ..crate::ui::Modifiers::default()
        };
        self.send(&Event::Key {
            key: Key::Function(number),
            modifiers,
        })
    }

    /// The program ends as far as the debugger knows, which goes then.
    #[track_caller]
    fn debugger_goes(&mut self, peer: &mut Peer) {
        self.while_it(peer, |peer| {
            peer.tells("terminated", "{}");
            peer.serves("disconnect", "{}");
        });
        self.until(|driven| {
            let run = driven.workspace.running.run.as_ref();
            run.is_some_and(|run| matches!(run.stage, Stage::Closing(..)))
        });
    }

    /// The rows of the variables, the one with the keys in brackets.
    fn variables(&self) -> Vec<String> {
        let running = &self.workspace.running;
        let Some(stand) = running.session().and_then(Session::stand) else {
            return Vec::new();
        };
        let rows = stand.variables.rows().into_iter().enumerate();
        let row = |(index, row): (usize, super::session::Row)| {
            let name = "  ".repeat(row.depth) + &row.name;
            if index == running.lists.row() {
                format!("[{name}]")
            } else {
                name
            }
        };
        rows.map(row).collect()
    }

    /// The name of the call whose place and variables show.
    fn call(&self) -> String {
        let session = self.workspace.running.session();
        let stand = session.and_then(Session::stand).expect("it stands");
        stand.calls[stand.chosen].name.clone()
    }

    /// The debugger is asked for the variables of another call and has these.
    #[track_caller]
    fn asks_for_call(&mut self, peer: &mut Peer, variables: &str) {
        self.while_it(peer, |peer| {
            let (scopes, _) = peer.asked("scopes");
            peer.shows(scopes, variables);
        });
        self.until(|driven| !driven.variables().is_empty());
    }
}

#[test]
fn the_keys_work_in_the_calls_and_the_variables() {
    let (place, mut driven) = window("lists", &[("tide.py", TIDE)], &["python"]);
    let file = place.join("app/tide.py");
    driven.run(Command::Debug);
    let (mut peer, _) = driven.debugger();
    driven.stops(&mut peer, &file, 4, TIMES);
    assert_eq!((driven.line(), driven.call().as_str()), (4, "tide"));
    // The panel hides and comes back with the keys.
    driven.run(Command::ToggleDebugger);
    assert!(!driven.workspace.shows(Lower::Run));
    driven.run(Command::ToggleDebugger);
    assert_eq!(driven.workspace.keys, Keys::Lower);
    // Another call shows its place, and the list keeps the keys.
    assert!(driven.key(Key::Down));
    driven.asks_for_call(&mut peer, MINUTES);
    assert_eq!((driven.line(), driven.call().as_str()), (7, "<module>"));
    assert_eq!(driven.workspace.keys, Keys::Lower);
    assert!(!driven.key(Key::Down), "it was the last one");
    assert!(driven.key(Key::Home));
    driven.asks_for_call(&mut peer, TIMES);
    assert_eq!((driven.line(), driven.call().as_str()), (4, "tide"));
    assert_eq!(driven.workspace.keys, Keys::Lower);
    assert!(!driven.send(&Event::Text("x".to_owned())));
    // Tab goes to the variables, where the arrows open and close.
    assert!(driven.key(Key::Tab));
    assert_eq!(driven.variables(), ["[times]", "minutes"]);
    assert!(driven.key(Key::Right));
    driven.while_it(&mut peer, |peer| peer.serves("variables", PARTS));
    driven.until(|driven| driven.variables().len() == 4);
    assert_eq!(driven.variables(), ["[times]", "  0", "  1", "minutes"]);
    assert!(driven.key(Key::Right));
    assert!(driven.key(Key::Down));
    assert_eq!(driven.variables(), ["times", "  0", "[  1]", "minutes"]);
    // To what it is a part of, and then that closes.
    assert!(driven.key(Key::Left));
    assert_eq!(driven.variables()[0], "[times]");
    assert!(driven.key(Key::Left));
    assert_eq!(driven.variables(), ["[times]", "minutes"]);
    assert!(driven.key(Key::End) && !driven.key(Key::Right));
    assert_eq!(driven.variables(), ["times", "[minutes]"]);
    // The commands of the text do nothing meanwhile, and those by which macOS
    // tells of Home and End go to the list.
    let text = driven.whole_text();
    for command in [
        Command::DeleteLine,
        Command::DuplicateLine,
        Command::Undo,
        Command::Paste,
    ] {
        driven.run(command);
        assert!(!driven.workspace.can_run(command), "{command:?}");
    }
    assert_eq!(driven.whole_text(), text);
    assert!(driven.run(Command::ScrollToStart));
    assert_eq!(driven.variables(), ["[times]", "minutes"]);
    assert!(driven.run(Command::ScrollToEnd));
    assert_eq!(driven.variables(), ["times", "[minutes]"]);
    // Escape gives the text the keys, and so does Enter on a call.
    assert!(driven.key(Key::Escape));
    assert_eq!(driven.workspace.keys, Keys::Text);
    driven.workspace.enter_lower();
    assert!(driven.key(Key::Tab) && driven.key(Key::Enter));
    assert_eq!(driven.workspace.keys, Keys::Text);
}

#[test]
fn long_lists_go_with_the_keys_and_with_the_wheel() {
    let (place, mut driven) = window("long", &[("tide.py", TIDE)], &["python"]);
    let file = place.join("app/tide.py");
    driven.run(Command::Debug);
    let (mut peer, _) = driven.debugger();
    let many: Vec<String> = (10..50)
        .map(|number| format!(r#"{{"name":"v{number}","value":"{number}"}}"#))
        .collect();
    let many = format!(r#"{{"variables":[{}]}}"#, many.join(","));
    let path = file.to_string_lossy().into_owned();
    driven.while_it(&mut peer, |peer| {
        let names: Vec<String> = (10..60).map(|number| format!("call{number}")).collect();
        let calls: Vec<_> = names.iter().map(|name| (&**name, &*path, 4)).collect();
        let scopes = peer.stops(&calls);
        peer.shows(scopes, &many);
    });
    driven.until(|driven| driven.variables().len() == 40);
    let shows = |driven: &mut Driven, text: &str| {
        let rows = driven.rows_shown();
        rows.iter().any(|row| row.contains(text))
    };
    assert!(shows(&mut driven, "v10 = 10") && !shows(&mut driven, "v49 = 49"));
    // The chosen row stays in sight.
    driven.workspace.enter_lower();
    driven.key(Key::Tab);
    driven.key(Key::End);
    assert!(shows(&mut driven, "v49 = 49") && !shows(&mut driven, "v10 = 10"));
    assert!(shows(&mut driven, "call10"));
    driven.key(Key::Home);
    assert!(shows(&mut driven, "v10 = 10"));
    // The wheel turns the list that the pointer is over.
    let window = whole_window();
    let places = driven
        .workspace
        .lower_island(&driven.workspace.islands(&window));
    let (_, area) = places.expect("the panel");
    let turn = |driven: &mut Driven, x: f32| {
        let wheel = crate::ui::Wheel {
            down: 3.0,
            right: 0.0,
            unit: crate::ui::WheelUnit::Notches(1.0),
        };
        let y = area.y + area.height - 20.0;
        driven.send_in(&Event::Scroll { wheel, x, y }, &window);
    };
    turn(&mut driven, area.x + 60.0);
    assert!(!shows(&mut driven, "call10") && shows(&mut driven, "v10 = 10"));
    turn(&mut driven, area.x + area.width - 60.0);
    assert!(!shows(&mut driven, "v10 = 10"));
}

impl Driven {
    /// Presses the main button in `window` on the row that says `text`, and lets
    /// it go.
    #[track_caller]
    fn press_text(&mut self, text: &str, window: &Viewport) {
        let glyphs = crate::testing::glyphs_of(&self.workspace.frame(window));
        let signs: Vec<char> = text.chars().filter(|sign| !sign.is_whitespace()).collect();
        let is_it = |some: &[crate::frame::Glyph]| {
            let own = some.iter().map(|glyph| glyph.character);
            own.eq(signs.iter().copied()) && some[0].baseline == some[some.len() - 1].baseline
        };
        let found = glyphs.windows(signs.len()).rfind(|some| is_it(some));
        let glyph = found.unwrap_or_else(|| panic!("no {text} shows"))[0];
        self.press_at((glyph.x + 2.0, glyph.baseline - 4.0), window);
    }

    fn press_at(&mut self, (x, y): (f32, f32), window: &Viewport) {
        let modifiers = crate::ui::Modifiers::default();
        for action in [
            crate::workspace::driven::PRESS,
            crate::ui::MouseAction::Release,
        ] {
            let event = Event::Mouse {
                action,
                x,
                y,
                modifiers,
            };
            self.send_in(&event, window);
        }
    }
}

#[test]
fn the_mouse_works_in_the_panel() {
    use crate::icons::Icon;
    let (place, mut driven) = window("mouse", &[("tide.py", TIDE)], &["python"]);
    let window = real_window(true, 1400);
    let file = place.join("app/tide.py");
    driven.run(Command::Debug);
    let (mut peer, _) = driven.debugger();
    driven.stops(&mut peer, &file, 4, TIMES);
    // A variable opens at a press on it, which gives the list the keys.
    driven.press_text("times", &window);
    driven.while_it(&mut peer, |peer| peer.serves("variables", PARTS));
    driven.until(|driven| driven.variables().len() == 4);
    assert_eq!(driven.workspace.keys, Keys::Lower);
    driven.press_text("minutes = 312", &window);
    assert_eq!(driven.variables(), ["times", "  0", "  1", "[minutes]"]);
    driven.press_text("times", &window);
    assert_eq!(driven.variables(), ["[times]", "minutes"]);
    // A call shows its place.
    driven.press_text("<module>", &window);
    driven.asks_for_call(&mut peer, MINUTES);
    assert_eq!((driven.line(), driven.call().as_str()), (7, "<module>"));
    // The buttons of the steps.
    let places = |driven: &mut Driven| -> Vec<(Icon, (f32, f32))> {
        let icons = driven.workspace.frame(&window).icons;
        let is_low = |mark: &&crate::frame::Mark| mark.y > 400.0 && mark.x > 300.0;
        let middle = |mark: &crate::frame::Mark| {
            let half = mark.size / 2.0;
            (mark.icon, (mark.x + half, mark.y + half))
        };
        icons.iter().filter(is_low).map(middle).collect()
    };
    let buttons = places(&mut driven);
    let icons: Vec<Icon> = buttons.iter().map(|(icon, _)| *icon).collect();
    let steps = [
        Icon::Resume,
        Icon::StepOver,
        Icon::StepInto,
        Icon::StepOut,
        Icon::Stop,
        Icon::Hide,
    ];
    assert_eq!(icons, steps);
    let at = |icon: Icon| {
        let found = buttons.iter().find(|(own, _)| *own == icon);
        found.expect("a button").1
    };
    driven.press_at(at(Icon::StepInto), &window);
    driven.while_it(&mut peer, |peer| peer.serves("stepIn", "{}"));
    driven.stops(&mut peer, &file, 5, MINUTES);
    // The pages, and the button that hides the panel.
    driven.press_text("Output", &window);
    assert!(driven.workspace.shows_output());
    driven.press_text("Debugger", &window);
    assert!(!driven.workspace.shows_output());
    driven.press_at(at(Icon::Hide), &window);
    assert!(!driven.workspace.shows(Lower::Run));
    // What runs goes on, and the panel comes back with it.
    assert!(driven.workspace.is_standing());
    driven.run(Command::ToggleDebugger);
    driven.press_at(at(Icon::Resume), &window);
    driven.while_it(&mut peer, |peer| peer.serves("continue", "{}"));
    driven.until(|driven| driven.says_of_run() == "Running");
    driven.press_at(at(Icon::StepOver), &window);
    driven.press_at(at(Icon::Stop), &window);
    assert_eq!(driven.says_of_run(), "Stopping");
}

#[test]
fn whole_windows_draw_the_panel_in_every_size() {
    let (place, mut driven) = window("sizes", &[("tide.py", TIDE)], &["python"]);
    let file = place.join("app/tide.py");
    driven.run(Command::Debug);
    let (mut peer, _) = driven.debugger();
    driven.stops(&mut peer, &file, 4, MINUTES);
    for width in (40..1100).step_by(60) {
        for height in (40..900).step_by(90) {
            let window = Viewport {
                width,
                height,
                ..whole_window()
            };
            let frame = driven.workspace.frame(&window);
            let finite = |value: f32| value.is_finite();
            assert!(
                frame
                    .glyphs
                    .iter()
                    .all(|glyph| finite(glyph.x) && finite(glyph.baseline))
            );
            assert!(
                frame
                    .quads
                    .iter()
                    .all(|quad| quad.rect.width >= 0.0 || quad.rect.height >= 0.0)
            );
        }
    }
}

/// The panel can be dragged so low that its lists have no row.
#[test]
fn the_keys_of_the_lists_work_in_a_panel_without_a_row() {
    let (place, mut driven) = window("low", &[("tide.py", TIDE)], &["python"]);
    let file = place.join("app/tide.py");
    driven.run(Command::Debug);
    let (mut peer, _) = driven.debugger();
    driven.stops(&mut peer, &file, 4, MINUTES);
    let window = whole_window();
    driven.workspace.sizes.lower = Some(0);
    driven.workspace.keys = Keys::Lower;
    for key in [
        Key::Down,
        Key::PageDown,
        Key::Up,
        Key::End,
        Key::Tab,
        Key::Down,
        Key::End,
        Key::PageUp,
        Key::Right,
        Key::Left,
    ] {
        driven.key(key);
        driven.workspace.frame(&window);
    }
}

#[test]
fn a_start_is_for_what_is_in_front_when_it_is_asked_for() {
    let files = [("tide.py", TIDE), ("ebb.py", TIDE)];
    let (place, mut driven) = window("late", &files, &["python"]);
    // The look for the other file has not ended when the key comes.
    driven.platform.held = Some(Vec::new());
    driven.open(&place, "app/ebb.py");
    driven.send(&Event::Tick);
    assert!(driven.run(Command::Run));
    assert!(driven.platform.programs.is_empty());
    while driven
        .platform
        .held
        .as_ref()
        .is_some_and(|held| !held.is_empty())
    {
        let news = driven.platform.go_on().join().expect("the tasks");
        driven.platform.held = Some(Vec::new());
        for event in news {
            driven.send(&event);
        }
    }
    assert_eq!(driven.started(), ["python ebb.py"]);
    // It is asked for once.
    driven.send(&Event::Tick);
    assert_eq!(driven.started().len(), 1);
}

#[test]
fn nobody_looks_for_starts_that_do_not_show() {
    let place = folder("running-hidden", &[("tide.py", TIDE)]);
    let mut driven = Driven::new(&place);
    driven.platform.environment = tools(&place, &["python"]);
    driven.open(&place, "tide.py");
    driven.send(&Event::Tick);
    assert!(driven.workspace.running.starts.current().is_none());
    // But a key starts the file all the same.
    assert!(driven.run(Command::Run));
    assert_eq!(driven.started(), ["python tide.py"]);
}

/// The whole window as Windows shows it, with a title bar of the editor's own,
/// or as macOS does, `width` pixels wide.
fn real_window(has_title: bool, width: u32) -> Viewport {
    Viewport {
        width,
        chrome: crate::frame::Chrome::islands(1.0, if has_title { 42.0 } else { 0.0 }),
        is_maximized: has_title.then_some(false),
        ..whole_window()
    }
}

/// The icons of what starts programs that `frame` shows, each with its middle
/// and whether it is faded.
fn starters(frame: &crate::frame::Frame) -> Vec<(crate::icons::Icon, (f32, f32), bool)> {
    use crate::icons::Icon;
    let is_one = |mark: &&crate::frame::Mark| {
        matches!(mark.icon, Icon::Run | Icon::Bug | Icon::Stop) && mark.x > 60.0 && mark.y < 80.0
    };
    let icons = frame.icons.iter().filter(is_one);
    let place = |mark: &crate::frame::Mark| {
        let middle = (mark.x + mark.size / 2.0, mark.y + mark.size / 2.0);
        (mark.icon, middle, mark.color.a < 255)
    };
    let mut all: Vec<_> = icons.map(place).collect();
    all.sort_by(|one, other| one.1.0.total_cmp(&other.1.0));
    all
}

#[test]
fn the_buttons_start_and_end_a_program_on_both_systems() {
    use crate::icons::Icon;
    for has_title in [true, false] {
        let files = [("tide.py", TIDE), ("a.lua", "print(1)\n")];
        let (place, mut driven) =
            window(&format!("buttons-{has_title}"), &files, &["python", "lua"]);
        let window = real_window(has_title, 1400);
        let frame = driven.workspace.frame(&window);
        let buttons = starters(&frame);
        let icons: Vec<_> = buttons
            .iter()
            .map(|(icon, _, is_faded)| (*icon, *is_faded))
            .collect();
        assert_eq!(
            icons,
            [(Icon::Run, false), (Icon::Bug, false)],
            "{has_title}"
        );
        // The system leaves the presses to the editor.
        let part =
            |driven: &Driven, at: (f32, f32)| driven.workspace.title_part(at.0, at.1, &window);
        let expected = has_title.then_some(crate::ui::TitlePart::Menu);
        assert_eq!(part(&driven, buttons[0].1), expected);
        let press = |driven: &mut Driven, at: (f32, f32)| driven.press_at(at, &window);
        press(&mut driven, buttons[0].1);
        assert_eq!(driven.started(), ["python tide.py"]);
        // The one that ends it comes before them, so that they stay where
        // they are, and goes with it.
        let running = starters(&driven.workspace.frame(&window));
        assert_eq!(running.len(), 3);
        assert_eq!(running[0].0, Icon::Stop);
        assert_eq!(running[1..], buttons);
        press(&mut driven, running[0].1);
        driven.until(|driven| driven.says_of_run() == "Process stopped.");
        assert_eq!(starters(&driven.workspace.frame(&window)).len(), 2);
        // The name opens the list below it.
        let left = buttons[0].1;
        press(&mut driven, (left.0 - 40.0, left.1));
        let (entries, at) = driven.platform.menus.pop().expect("a menu");
        assert!(entries.len() >= 3 && at.1 > left.1);
        // Without a debugger that button is faded and does nothing.
        driven.open(&place, "app/a.lua");
        driven.send_in(&Event::Tick, &window);
        let buttons = starters(&driven.workspace.frame(&window));
        assert!(buttons[1].2 && !buttons[0].2);
        press(&mut driven, buttons[1].1);
        assert_eq!(driven.started().len(), 1);
        // A narrow window has no room for them, and the tabs keep theirs.
        for width in (200..1400).step_by(40) {
            let narrow = real_window(has_title, width);
            let frame = driven.workspace.frame(&narrow);
            let shown = starters(&frame);
            assert!(shown.is_empty() || shown.len() == 2, "{width}");
        }
    }
}
