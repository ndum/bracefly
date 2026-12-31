use super::{SLOW, Stage};
use crate::editorconfig::Properties;
use crate::programs::Environment;
use crate::reading::{Memory, Reader};
use crate::testing::{Held, Place, TestProgram};
use crate::ui::{Command, Event, Key, Language};
use crate::view::TextView;
use crate::workspace::document::Document;
use crate::workspace::driven::{Driven, assert_files, folder, started};
use crate::workspace::sides::Side;
use crate::workspace::{Keys, editor};

/// The tool of the tests, as the user describes one.
const MINE: &str = "name = \"Mine\"\nlanguages = [\"css\"]\ncommand = \"mine {file}\"\n\
                    programs = [\"mine.js\"]\ninstall = \"get mine\"\n";

/// A window on a computer that has the tool, with these files, of which the
/// first ones are open. Its tasks in the background wait for the test.
struct Bench {
    place: Place,
    driven: Driven,
}

impl Bench {
    fn new(test: &str, files: &[(&str, &str)], open: usize) -> Self {
        let place = folder(&format!("formatting-{test}"), files);
        place.write("own/formatters/mine.toml", MINE);
        place.write("tools/mine.exe", "");
        let folder = place.join("work");
        std::fs::create_dir_all(&folder).expect("a folder");
        let paths: Vec<_> = files[..open]
            .iter()
            .map(|(name, _)| place.join(name))
            .collect();
        let paths = [vec![folder], paths].concat();
        let mut driven = started(&place, None, &paths, Language::English).remove(0);
        driven.platform.environment = Environment {
            path: vec![place.join("tools")],
            endings: vec![".exe".to_owned()],
            ..Environment::default()
        };
        driven.platform.held = Some(Vec::new());
        Self { place, driven }
    }

    /// Runs what waits in the background, and hands its events to the window.
    fn goes_on(&mut self) {
        let held = self.driven.platform.held.as_mut().expect("held tasks");
        for task in std::mem::take(held) {
            if let Some(event) = task() {
                self.driven.send(&event);
            }
        }
    }

    /// Does so until nothing waits any more.
    fn settles(&mut self) {
        for _ in 0..20 {
            if self
                .driven
                .platform
                .held
                .as_ref()
                .is_some_and(Vec::is_empty)
            {
                return;
            }
            self.goes_on();
        }
        panic!("the tasks in the background never end");
    }

    /// Formats the active text up to the start of the tool.
    fn begins(&mut self, command: Command) -> TestProgram {
        self.driven.run(command);
        self.goes_on();
        self.program()
    }

    fn program(&mut self) -> TestProgram {
        self.driven.platform.programs.pop().expect("a tool")
    }

    /// The tool gives back `text` and ends with `code`.
    fn ends(&mut self, tool: &TestProgram, text: &str, code: i32) {
        tool.ends(text, code);
        self.goes_on();
    }
}

#[test]
fn a_tool_formats_the_text_as_one_step_of_undo() {
    let mut bench = Bench::new("step", &[("work/src/a.css", "a{b:c}\r\n")], 1);
    bench.driven.select("c");
    bench.driven.key(Key::Right);
    let mut tool = bench.begins(Command::Format);
    let file = editor::spelled(&bench.place.join("work/src/a.css"));
    assert_eq!(tool.name(), "mine");
    assert_eq!(tool.command[1..], [file.to_string_lossy().into_owned()]);
    assert_eq!(tool.folder.as_deref(), file.parent());
    assert!(
        tool.variables
            .iter()
            .any(|(name, _)| name == "PYTHONSAFEPATH")
    );
    tool.ends("a {\n  b: c;\n}\n", 0);
    bench.goes_on();
    assert_eq!(tool.got(), "a{b:c}\r\n");
    // The endings of its lines are those that the file had.
    assert_eq!(bench.driven.whole_text(), "a {\r\n  b: c;\r\n}\r\n");
    assert_eq!(bench.driven.line(), 2);
    bench.driven.typed("d");
    assert_eq!(bench.driven.whole_text(), "a {\r\n  b: cd;\r\n}\r\n");
    bench.driven.run(Command::Undo);
    bench.driven.run(Command::Undo);
    assert_eq!(bench.driven.whole_text(), "a{b:c}\r\n");
    // The same again changes nothing.
    let tool = bench.begins(Command::Format);
    bench.ends(&tool, "a{b:c}\n", 0);
    assert!(
        !bench
            .driven
            .workspace
            .active_view()
            .expect("a text")
            .modified
    );
    assert_eq!(bench.driven.notice(), "");
}

/// Whoever waits for a slow tool sees that it is at work, and nobody is bothered by a fast
/// one.
#[test]
fn the_status_bar_names_a_slow_tool() {
    let mut bench = Bench::new("slow", &[("work/a.css", "a{b:c}\n")], 1);
    let note = "Formatting with Mine\u{2026}";
    let says = |bench: &mut Bench| bench.driven.bar_says();
    let tool = bench.begins(Command::Format);
    bench.driven.platform.wake = None;
    assert!(!bench.driven.send(&Event::Tick));
    assert!(!says(&mut bench).contains(&note.to_owned()));
    // The window is woken when it is time to say so.
    let wait = bench.driven.platform.wake.expect("a wait");
    assert!(wait <= SLOW, "{wait:?}");
    let Stage::Working(_, _, since) = &mut bench.driven.workspace.formatting.jobs[0].stage else {
        panic!("no tool is at work");
    };
    *since = since.checked_sub(SLOW).expect("a while ago");
    bench.driven.platform.wake = None;
    assert!(bench.driven.send(&Event::Tick));
    let shown = says(&mut bench);
    assert_eq!(shown[1..3], [note, "1:1"], "{shown:?}");
    // What is selected still stands with the position, and nothing waits any more.
    bench.driven.select("b:c");
    let shown = says(&mut bench);
    assert!(shown[2].starts_with("1:6 (3"), "{shown:?}");
    assert!(bench.driven.platform.wake.is_none_or(|wait| wait > SLOW));
    // It is the first to go in a narrow window, and goes with the end of the tool.
    let note_and = |cells: u32, bench: &mut Bench| {
        let shown = bench.driven.bar_at(cells);
        let has = |text: &str| shown.iter().any(|own| own == text);
        (has(note), has("4 spaces"))
    };
    let widths = (30..120).rev().map(|cells| note_and(cells, &mut bench));
    let first = widths.into_iter().find(|(has_note, _)| !has_note);
    assert_eq!(first, Some((false, true)));
    bench.ends(&tool, "a {\n  b: c;\n}\n", 0);
    assert!(!says(&mut bench).contains(&note.to_owned()));
}

#[test]
fn what_a_tool_says_of_a_text_stands_on_the_bar_with_the_way_there() {
    let mut bench = Bench::new("bar", &[("work/a.css", "a\nb\nc{\n")], 1);
    let tool = bench.begins(Command::Format);
    bench.ends(&tool, "error: no end (3:2)\n", 2);
    assert_eq!(
        bench.driven.notice(),
        "Mine: no end (3:2) Go to Line \u{D7}"
    );
    assert_eq!(bench.driven.whole_text(), "a\nb\nc{\n");
    bench.driven.press_notice("Go to Line");
    assert_eq!(bench.driven.line(), 3);
    assert!(bench.driven.notice().starts_with("Mine"));
    // It goes with the next change, with Escape and with the next try.
    bench.driven.typed("x");
    assert_eq!(bench.driven.notice(), "");
    let tool = bench.begins(Command::Format);
    bench.ends(&tool, "", 7);
    assert_eq!(bench.driven.notice(), "Mine exited with code 7. ×");
    assert!(bench.driven.key(Key::Escape));
    assert_eq!(bench.driven.notice(), "");
    let tool = bench.begins(Command::Format);
    bench.ends(&tool, "", 7);
    let tool = bench.begins(Command::Format);
    bench.ends(&tool, "a b xc {\n}\n", 0);
    assert_eq!(bench.driven.notice(), "");
}

#[test]
fn json_is_formatted_without_a_tool() {
    let files = [("work/a.json", "{\"a\":[1,2],\n\"b\": 1 \"c\"}\n")];
    let mut bench = Bench::new("json", &files, 1);
    bench.driven.workspace.language = Language::SwissGerman;
    bench.driven.run(Command::Format);
    bench.goes_on();
    bench.goes_on();
    assert_eq!(
        bench.driven.notice(),
        "JSON: Komma erwartet Gehe zu Zeile ×"
    );
    bench.driven.select(" \"c\"");
    bench.driven.key(Key::Delete);
    bench.driven.run(Command::Format);
    bench.goes_on();
    bench.goes_on();
    assert_eq!(
        bench.driven.whole_text(),
        "{\n  \"a\": [1, 2],\n  \"b\": 1\n}\n"
    );
    assert!(bench.driven.platform.programs.is_empty());
}

#[test]
fn a_text_that_changes_meanwhile_is_formatted_again() {
    let mut bench = Bench::new("again", &[("work/a.css", "a\n")], 1);
    let first = bench.begins(Command::Format);
    bench.driven.typed("x");
    bench.ends(&first, "old\n", 0);
    // The tool is looked for again, and gets the text as it is now.
    bench.goes_on();
    let mut second = bench.program();
    second.ends("xa b\n", 0);
    bench.goes_on();
    assert_eq!(second.got(), "xa\n");
    assert_eq!(bench.driven.whole_text(), "xa b\n");
    // Whoever types on and on keeps the text.
    let mut tool = bench.begins(Command::Format);
    for _ in 0..2 {
        bench.driven.typed("y");
        bench.ends(&tool, "old\n", 0);
        bench.goes_on();
        tool = bench.program();
    }
    bench.driven.typed("y");
    bench.ends(&tool, "old\n", 1);
    bench.goes_on();
    assert!(bench.driven.platform.programs.is_empty());
    assert!(bench.driven.whole_text().contains("yyy"));
    assert_eq!(bench.driven.notice(), "");
}

#[test]
fn a_save_by_hand_formats_first_when_the_setting_says_so() {
    let files = [
        ("work/a.css", "a\n"),
        ("work/b.css", "b\n"),
        ("work/c.txt", "c\n"),
    ];
    let mut bench = Bench::new("save", &files, 3);
    for name in ["a.css", "b.css", "c.txt"] {
        bench.driven.go_to(name);
        bench.driven.typed("x");
    }
    bench.driven.go_to("a.css");
    // Without the setting nothing is formatted, and by itself never.
    bench.driven.run(Command::Save);
    bench.settles();
    assert!(bench.driven.platform.programs.is_empty());
    assert_files(
        &bench.place,
        &[("work/a.css", "xa\n"), ("work/c.txt", "xc\n")],
    );
    bench
        .driven
        .others_write(&bench.place, "format_on_save = true\n");
    bench.driven.typed("y");
    bench.driven.a_second_passes();
    bench.settles();
    assert!(bench.driven.platform.programs.is_empty());
    assert_files(&bench.place, &[("work/a.css", "xya\n")]);
    // The active text is, although it is saved already, and the others with
    // changes; what no tool knows is saved at once.
    for name in ["b.css", "c.txt"] {
        bench.driven.go_to(name);
        bench.driven.typed("z");
    }
    bench.driven.go_to("a.css");
    bench.driven.run(Command::Save);
    bench.goes_on();
    assert_files(&bench.place, &[("work/c.txt", "xzc\n")]);
    let (second, first) = (bench.program(), bench.program());
    first.ends("a a\n", 0);
    // A text that a tool cannot read is saved as it is.
    second.ends("no (1:1)", 1);
    bench.goes_on();
    bench.goes_on();
    assert_files(
        &bench.place,
        &[("work/a.css", "a a\n"), ("work/b.css", "xzb\n")],
    );
    assert_eq!(bench.driven.whole_text(), "a a\n");
    bench.driven.go_to("b.css");
    assert!(bench.driven.notice().starts_with("Mine: no"));
}

#[test]
fn a_save_writes_no_text_before_it_is_formatted() {
    let files = [("work/a.css", "a\n"), ("work/b.css", "b\n")];
    let mut bench = Bench::new("before", &files, 2);
    let settings = "auto_save = false\nformat_on_save = true\n";
    bench.driven.others_write(&bench.place, settings);
    for name in ["b.css", "a.css"] {
        bench.driven.go_to(name);
        bench.driven.typed("x");
    }
    bench.driven.run(Command::Save);
    bench.goes_on();
    assert_files(&bench.place, &files);
    for text in ["b b\n", "a a\n"] {
        let tool = bench.program();
        tool.ends(text, 0);
    }
    bench.settles();
    let formatted = [("work/a.css", "a a\n"), ("work/b.css", "b b\n")];
    assert_files(&bench.place, &formatted);
}

#[test]
fn a_formatted_text_shows_the_cursor_and_is_saved_by_itself() {
    let line = "a{b:c}\n";
    let text = format!("{}x{{y:z}}\n{}", line.repeat(39), line.repeat(20));
    let mut bench = Bench::new("sight", &[("work/a.css", &text)], 1);
    bench.driven.select("z");
    bench.driven.key(Key::Right);
    let tool = bench.begins(Command::Format);
    let formatted = { text.replace('{', " {\n  ").replace(':', ": ") }.replace('}', ";\n}");
    bench.ends(&tool, &formatted, 0);
    // The rows above it have become three times as many as before.
    assert_eq!(bench.driven.line(), 39 * 3 + 2);
    let rows = bench.driven.page();
    assert!(rows.iter().any(|row| row.contains("y: z;")), "{rows:?}");
    bench.driven.a_second_passes();
    bench.settles();
    assert_files(&bench.place, &[("work/a.css", &formatted)]);
}

#[test]
fn a_text_on_the_other_side_shows_its_cursor_as_well() {
    let line = "a{b:c}\n";
    let text = format!("{}x{{y:z}}\n{}", line.repeat(39), line.repeat(20));
    let mut bench = Bench::new("beside", &[("work/a.css", &text), ("work/b.css", "b\n")], 2);
    let settings = "auto_save = false\nformat_on_save = true\n";
    bench.driven.others_write(&bench.place, settings);
    bench.driven.go_to("a.css");
    bench.driven.select("z");
    bench.driven.typed("z");
    bench.driven.go_to("b.css");
    bench.driven.run(Command::MoveTab);
    bench.driven.run(Command::Save);
    bench.goes_on();
    let formatted = { text.replace('{', " {\n  ").replace(':', ": ") }.replace('}', ";\n}");
    let first = bench.driven.platform.programs.remove(0);
    first.ends(&formatted, 0);
    bench.program().ends("b\n", 0);
    bench.settles();
    let tab = bench.driven.workspace.tab_on(Side::Left).expect("a tab");
    let mut doc = tab.doc_mut();
    let view = doc.view_of(tab.id);
    let line = view.text.byte_to_line(view.cursor) + 1;
    assert_eq!(line, 39 * 3 + 2);
    let first = view.first_line() + 1;
    assert!((first..first + 47).contains(&line), "{line} below {first}");
}

#[test]
fn a_new_text_gets_its_name_before_a_save_formats_it() {
    let mut bench = Bench::new("name", &[("work/a.txt", "a\n")], 1);
    bench
        .driven
        .others_write(&bench.place, "format_on_save = true\n");
    bench.driven.workspace.keys = Keys::Text;
    let view = TextView::without_file(Properties::default());
    bench.driven.workspace.add_new(Document::new(view, None));
    bench.driven.typed("a");
    bench.driven.platform.save_as = Some(bench.place.join("work/new.css"));
    let tool = bench.begins(Command::Save);
    assert_files(&bench.place, &[("work/new.css", "a")]);
    bench.ends(&tool, "a a\n", 0);
    bench.settles();
    assert_files(&bench.place, &[("work/new.css", "a a\n")]);
    // Whoever gives it none keeps the text as it is.
    let view = TextView::without_file(Properties::default());
    bench.driven.workspace.add_new(Document::new(view, None));
    bench.driven.typed("b");
    bench.driven.platform.save_as = None;
    bench.driven.run(Command::Save);
    bench.settles();
    assert!(bench.driven.platform.programs.is_empty());
    assert_eq!(bench.driven.whole_text(), "b");
}

#[test]
fn a_program_of_the_project_is_asked_about_once_for_its_folder() {
    let files = [("work/a.css", "a\n"), ("work/mine.js", "")];
    let mut bench = Bench::new("foreign", &files, 1);
    bench.driven.platform.cancels = true;
    bench.driven.run(Command::Format);
    bench.goes_on();
    assert!(bench.driven.platform.programs.is_empty());
    let (question, action) = bench.driven.platform.questions.pop().expect("a question");
    let path = editor::spelled(&bench.place.join("work/mine.js"));
    assert!(question.contains(&path.display().to_string()), "{question}");
    assert_eq!((&*action, bench.driven.platform.cares), ("Allow", 1));
    // Whoever said no is not asked at every save, but again by the command.
    bench
        .driven
        .others_write(&bench.place, "format_on_save = true\n");
    bench.driven.run(Command::Save);
    bench.goes_on();
    assert!(bench.driven.platform.questions.is_empty());
    bench.driven.platform.cancels = false;
    let tool = bench.begins(Command::Format);
    bench.ends(&tool, "a a\n", 0);
    assert_eq!(bench.driven.platform.questions.len(), 1);
    // From then on nobody is asked for this folder, also at a save.
    let tool = bench.begins(Command::Save);
    bench.ends(&tool, "a b\n", 0);
    assert_eq!(bench.driven.platform.questions.len(), 1);
    let approved = bench.driven.workspace.editor.borrow().approved.clone();
    assert_eq!(approved.len(), 1);
    // The tool of the project itself is such a program, too.
    bench.place.write("other/node_modules/.bin/mine.exe", "");
    bench.place.write("other/b.css", "b\n");
    bench.driven.go_to_file(&bench.place, "other/b.css");
    bench.driven.run(Command::Format);
    bench.goes_on();
    let (question, _) = bench.driven.platform.questions.pop().expect("a question");
    assert!(question.contains("node_modules"), "{question}");
    let tool = bench.program();
    bench.ends(&tool, "b\n", 0);
    // Whoever made a folder can hide something in its name.
    let hidden = "o\u{200B}ther";
    let tool = format!("{hidden}/node_modules/.bin/mine.exe");
    bench.place.write(&tool, "");
    bench.place.write(&format!("{hidden}/c.css"), "c\n");
    bench
        .driven
        .go_to_file(&bench.place, &format!("{hidden}/c.css"));
    bench.driven.run(Command::Format);
    bench.goes_on();
    let (question, _) = bench.driven.platform.questions.pop().expect("a question");
    assert_eq!(question.matches("o\\u{200b}ther").count(), 2, "{question}");
    assert!(!question.contains(hidden), "{question}");
}

#[test]
fn a_tool_that_is_not_there_is_offered_and_never_at_a_save() {
    let mut bench = Bench::new(
        "missing",
        &[("work/a.css", "a\n"), ("work/a.sql", "a\n")],
        2,
    );
    std::fs::remove_file(bench.place.join("tools/mine.exe")).expect("gone");
    bench
        .driven
        .others_write(&bench.place, "format_on_save = true\n");
    bench.driven.go_to("a.css");
    bench.driven.typed("x");
    bench.driven.run(Command::Save);
    bench.goes_on();
    bench.goes_on();
    assert!(bench.driven.platform.questions.is_empty());
    assert_files(&bench.place, &[("work/a.css", "xa\n")]);
    bench.driven.platform.cancels = true;
    bench.driven.run(Command::Format);
    bench.goes_on();
    let (question, action) = bench.driven.platform.questions.pop().expect("a question");
    let expected = "Mine is required to format this file, but it is not installed.\n\
                    \n\
                    Installation command:\n\
                    get mine\n\
                    \n\
                    In the terminal, press Enter to run it.";
    assert_eq!(
        (question.as_str(), action.as_str()),
        (expected, "Insert into Terminal")
    );
}

#[test]
fn a_language_without_a_tool_leads_to_the_file_that_describes_one() {
    let files = [("work/Makefile", "a:\n"), ("work/a.txt", "a\n")];
    let mut bench = Bench::new("nothing", &files, 2);
    // A plain text has nothing to format.
    bench.driven.go_to("a.txt");
    assert!(!bench.driven.workspace.can_run(Command::Format));
    assert!(!bench.driven.run(Command::Format));
    bench.driven.go_to("Makefile");
    bench.driven.run(Command::Format);
    bench.goes_on();
    let (question, _) = bench.driven.platform.questions.pop().expect("a question");
    assert!(question.contains("available for Makefile"), "{question}");
    assert!(
        bench
            .driven
            .row()
            .contains(&"[my-formatter.toml]".to_owned())
    );
    // It counts at once.
    let text = MINE.replace("css", "make");
    bench.place.write("own/formatters/my-formatter.toml", &text);
    bench.driven.send(&Event::SettingsChanged);
    bench.driven.go_to("Makefile");
    let tool = bench.begins(Command::Format);
    assert_eq!(tool.name(), "mine");
    // What is wrong in such a file stands on the bar.
    bench
        .place
        .write("own/formatters/my-formatter.toml", "names = 1\n");
    bench.driven.send(&Event::SettingsChanged);
    let notice = bench.driven.notice();
    assert!(notice.contains("Unknown field: names."), "{notice}");
}

#[test]
fn a_text_that_cannot_be_changed_or_is_not_there_yet_is_left_alone() {
    let mut bench = Bench::new("locked", &[("work/a.css", "a\n")], 1);
    let file = bench.place.join("work/a.css");
    let mut permissions = std::fs::metadata(&file).expect("a file").permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&file, permissions.clone()).expect("protected");
    bench.driven.send(&Event::FilesChanged);
    assert!(bench.driven.run(Command::Format));
    assert!(
        bench
            .driven
            .notice()
            .starts_with("The file is write-protected")
    );
    assert!(
        bench
            .driven
            .platform
            .held
            .as_ref()
            .expect("held")
            .is_empty()
    );
    #[expect(clippy::permissions_set_readonly_false, reason = "it was so before")]
    permissions.set_readonly(false);
    std::fs::set_permissions(&file, permissions).expect("not protected");
    // The command waits for a text that is being read.
    bench.place.write("work/b.css", "b\n");
    let held = Held::early();
    let reader = Reader::held(Memory::new(|_| None), &held);
    bench.driven.workspace.editor.borrow_mut().reader = reader;
    let path = bench.place.join("work/b.css");
    bench
        .driven
        .workspace
        .open_path(&path, &mut bench.driven.platform);
    bench.driven.run(Command::Format);
    assert!(bench.driven.workspace.formatting.jobs.is_empty());
    drop(held);
    bench.driven.wait();
    bench.driven.send(&Event::Tick);
    bench.goes_on();
    let mut tool = bench.program();
    tool.ends("b b\n", 0);
    bench.goes_on();
    assert_eq!(tool.got(), "b\n");
    assert_eq!(bench.driven.whole_text(), "b b\n");
}

#[test]
fn the_cursor_stays_in_sight() {
    let text = "a{}\n".repeat(60);
    let mut bench = Bench::new("sight", &[("work/a.css", &text)], 1);
    for _ in 0..20 {
        bench.driven.key(Key::Down);
    }
    let tool = bench.begins(Command::Format);
    bench.ends(&tool, &"a {\n}\n\n\n\n".repeat(60), 0);
    assert_eq!(bench.driven.line(), 101);
    let rows = bench.driven.rows_shown().join("\n");
    assert!(rows.contains("101"), "{rows}");
}
