//! The section of the languages: what it says of the programs, and how one names
//! another one or gets one that is missing. The computer has the programs that a
//! test puts into a folder.

use super::{Part, Row, Target};
use crate::frame::{Fill, Rect, Viewport};
use crate::programs::Environment;
use crate::settings::Section;
use crate::testing::{Place, quads_of};
use crate::ui::{Command, Event, Key, Language as Interface};
use crate::workspace::driven::{Driven, folder, started};
use crate::workspace::repository::Server;
use crate::workspace::settings_page::Focus;
use crate::workspace::settings_page::languages::Task;
use std::path::PathBuf;

/// A window in which all of the section shows, with all columns.
fn whole_window() -> Viewport {
    Viewport {
        width: 1500,
        height: 2600,
        ..super::whole_window()
    }
}

/// A window with the folder `app` of a place that has `files`, on a computer whose
/// programs lie in its folder `tools`. It shows the section of the languages.
fn languages(test: &str, files: &[&str], language: Interface) -> (Place, Driven) {
    let texts: Vec<(&str, &str)> = files.iter().map(|file| (*file, "")).collect();
    let place = folder(&format!("page-languages-{test}"), &texts);
    let mut windows = started(&place, None, &[place.join("app")], language);
    let mut driven = windows.pop().expect("a window");
    driven.platform.environment = Environment {
        path: vec![place.join("tools")],
        endings: vec![".EXE".to_owned()],
        ..Environment::default()
    };
    driven.window = Some(whole_window());
    driven.run(Command::Settings);
    driven.press_target(Target::Section(Section::Languages));
    driven.settle();
    (place, driven)
}

const JAVA: [&str; 3] = ["app/a.txt", "tools/java.EXE", "own/java.EXE"];

/// The signs for the marks of the table: a program that is there, one that is missing,
/// and that the editor knows none.
const THERE: &str = "\u{25CF}";
const MISSING: &str = "\u{25CB}";
const NONE: &str = "\u{2013}";

impl Driven {
    /// Hands on what came from threads until nothing more comes.
    fn settle(&mut self) {
        for _ in 0..4 {
            self.send(&Event::Programs);
        }
    }

    /// The place of the row with the language `name`.
    fn row_of(&self, name: &str) -> usize {
        let own = &self.the_page().languages;
        let mut all = 0..own.rows.len();
        let is_it = |index: &usize| {
            let names = own.name(*index, Interface::English);
            names.split(", ").any(|own| own == name)
        };
        all.find(is_it)
            .unwrap_or_else(|| panic!("a row for {name}"))
    }

    fn language(&self, name: &str) -> Target {
        Target::Row(Row::Language(self.row_of(name)), Part::Itself)
    }

    /// What the row of the language `name` says.
    fn told(&mut self, name: &str) -> String {
        let area = self.place_of(self.language(name));
        super::read(&self.drawn(), area).join(" ")
    }

    /// What the cells of that row show, each with a sign for its mark.
    fn cells(&mut self, name: &str) -> Vec<String> {
        let area = self.place_of(self.language(name));
        self.marked_in(area)
    }

    /// The marks in `area` as signs, each with the text up to the next one.
    fn marked_in(&mut self, area: Rect) -> Vec<String> {
        let frame = self.drawn();
        let mut marks: Vec<(f32, &str)> = Vec::new();
        for quad in quads_of(&frame) {
            let own = quad.rect;
            let is_inside = own.y >= area.y && own.y < area.y + area.height;
            if own.width != 8.0 || !is_inside || own.x < area.x {
                continue;
            }
            let sign = match quad.fill {
                Fill::Edge(_) => MISSING,
                _ if own.height == 8.0 => THERE,
                _ => NONE,
            };
            marks.push((own.x, sign));
        }
        marks.sort_by(|one, other| one.0.total_cmp(&other.0));
        let ends = marks.iter().skip(1).map(|(x, _)| *x);
        let ends: Vec<f32> = ends.chain([area.x + area.width - 36.0]).collect();
        let cell = |((x, sign), end): (&(f32, &str), f32)| {
            let own = Rect {
                x: x + 8.0,
                width: end - x - 8.0,
                ..area
            };
            let text = super::read(&frame, own).join(" ");
            format!("{sign} {text}").trim_end().to_owned()
        };
        marks.iter().zip(ends).map(cell).collect()
    }

    /// What stands below it while it is open, row by row.
    fn details(&mut self) -> Vec<String> {
        let open = self.the_page().languages.rows.len();
        let open = (0..open).find(|index| self.the_page().languages.is_open(*index));
        let row = Row::Language(open.expect("an open language"));
        let area = self.place_of(Target::Row(row, Part::Itself));
        let (page, view) = self.page_area(&self.above());
        let around = self.workspace.around(self.workspace.tabs.side());
        let (_, end) = self
            .the_page()
            .laid(&view, &around)
            .edges_of(row)
            .expect("a row");
        let below = crate::frame::Rect {
            y: area.y + area.height,
            height: page.y + end - area.y - area.height,
            ..area
        };
        super::read(&self.drawn(), below)
    }

    /// The button `task` of the program at `place` of the open language.
    fn button(place: usize, task: Task) -> Target {
        Target::Row(Row::Need(place, task), Part::Main)
    }

    /// The program that the settings name for `name`.
    fn named(&self, name: &str) -> Option<String> {
        let settings = self.workspace.settings();
        let mut programs = settings.programs().iter();
        let own = programs.find(|(own, _)| own == name);
        own.map(|(_, program)| program.clone())
    }
}

#[test]
fn a_language_says_in_a_row_what_there_is() {
    let files = ["app/a.txt", "tools/java.EXE", "tools/gofmt.EXE"];
    let (_place, mut driven) = languages("rows", &files, Interface::English);
    // No name is cut, not even the longest one.
    let google = format!("{MISSING} google-java-format");
    assert_eq!(driven.cells("Java"), ["\u{25CF} java", &*google, NONE]);
    let go = driven.cells("Go");
    assert_eq!(go, ["\u{25CB} go", "\u{25CF} gofmt", "\u{25CB} Delve"]);
    let scripts = driven.told("TypeScript");
    assert!(
        scripts.starts_with("JavaScript, TypeScript node"),
        "{scripts}"
    );
    assert_eq!(driven.cells("JSON"), ["\u{25CF} built-in"]);
    let rows = driven.rows_of_page();
    assert_eq!(rows[0], "Languages");
    assert!(
        rows.contains(&"Language Run Format Debug".to_owned()),
        "{rows:?}"
    );
    assert!(rows.contains(&"Formatting only".to_owned()));
}

/// Kotlin is built by one program and run by another.
#[test]
fn of_several_programs_the_missing_one_counts() {
    for (tool, cell) in [
        ("tools/java.EXE", "\u{25CB} kotlinc"),
        ("tools/kotlinc.EXE", "\u{25CB} java"),
    ] {
        let (_place, mut driven) = languages("several", &["app/a.txt", tool], Interface::English);
        assert_eq!(driven.cells("Kotlin")[0], cell);
    }
}

#[test]
fn a_line_above_the_table_says_what_the_marks_mean() {
    let english = ["Installed", "Not installed", "Not available"];
    let german = ["Installiert", "Nicht installiert", "Nicht verfügbar"];
    for (language, texts) in [(Interface::English, english), (Interface::German, german)] {
        let (_place, mut driven) = languages("legend", &["app/a.txt"], language);
        let first = driven.place_of(Target::Row(Row::Language(0), Part::Itself));
        // It stands between the sentence below the title and the head of the table.
        let above = Rect {
            y: first.y - 34.0 - 40.0,
            height: 40.0,
            ..first
        };
        let marks = [THERE, MISSING, NONE].iter().zip(texts);
        let expected: Vec<String> = marks.map(|(sign, text)| format!("{sign} {text}")).collect();
        assert_eq!(driven.marked_in(above), expected);
    }
}

#[test]
fn the_versions_come_once_the_programs_said_them() {
    let (_place, mut driven) = languages("versions", &JAVA, Interface::English);
    assert!(driven.told("Java").contains("Java java"));
    // Nothing answered, so nobody is asked again until there is another program.
    let begun = |driven: &Driven| driven.platform.begun.lock().expect("no panic").len();
    let first = begun(&driven);
    assert!(first >= 1);
    driven.send(&Event::Focus(true));
    driven.settle();
    assert_eq!(begun(&driven), first);
    let answer = ("java".to_owned(), "openjdk 25.0.1\n".to_owned(), 0);
    driven
        .platform
        .answers
        .lock()
        .expect("no panic")
        .push(answer);
    driven.platform.open = Some(
        driven
            .workspace
            .usual_folder()
            .expect("a folder")
            .join("../own/java.EXE"),
    );
    let java = driven.language("Java");
    driven.press_target(java);
    driven.press_target(Driven::button(0, Task::Choose));
    driven.settle();
    let told = driven.told("Java");
    assert!(told.contains("java 25"), "{told}");
}

#[test]
fn a_press_opens_a_language_and_closes_it() {
    let (place, mut driven) = languages("open", &JAVA, Interface::English);
    let java = driven.language("Java");
    driven.press_target(java);
    let details = driven.details();
    let path = place.join("tools").join("java.EXE");
    let path = path.to_string_lossy().into_owned();
    // A long path goes on in the next row.
    let text = details.join("").replace(' ', "");
    assert!(text.contains(&path.replace(' ', "")), "{details:?}");
    let has = |line: &str| details.iter().any(|own| own.contains(line));
    assert!(has("Run") && has("Change\u{2026}"), "{details:?}");
    assert!(has("File: java main.java"), "{details:?}");
    assert!(has("Project: gradlew run, mvnw exec:java"), "{details:?}");
    assert!(has("google-java-format is not in PATH."), "{details:?}");
    assert!(
        has("No debugger is available for this language."),
        "{details:?}"
    );
    // Another one takes its place, and a second press closes it.
    let go = driven.language("Go");
    driven.press_target(go);
    assert!(
        driven
            .details()
            .iter()
            .any(|line| line.contains("go run main.go"))
    );
    let go = driven.language("Go");
    driven.press_target(go);
    assert!(driven.the_page().languages.open.is_none());
    // What lies in the folder for the debuggers is looked for in no path.
    let scripts = driven.language("JavaScript");
    driven.press_target(scripts);
    let details = driven.details().join("\n");
    assert!(details.contains("js-debug is not installed."), "{details}");
    // Nobody can choose a program for it, only for the others.
    let above = driven.above();
    let choose = |place: usize| Driven::button(place, Task::Choose);
    assert!(driven.place_in(choose(1), &above).is_some());
    assert!(driven.place_in(choose(2), &above).is_none());
    assert!(
        driven
            .place_in(Driven::button(2, Task::Install), &above)
            .is_some()
    );
    assert!(details.contains("node is not in PATH."), "{details}");
}

#[test]
fn what_the_project_brings_along_is_told_by_its_place_in_it() {
    let files = [
        "app/a.txt",
        "app/.venv/Scripts/python.exe",
        "tools/python.EXE",
    ];
    let (place, mut driven) = languages("project", &files, Interface::English);
    let python = driven.language("Python");
    driven.press_target(python);
    let details = driven.details().join("\n");
    let path = PathBuf::from(".venv").join("Scripts").join("python.exe");
    assert!(
        details.contains(&format!("Run {}", path.display())),
        "{details}"
    );
    assert!(
        details.contains("From this project (takes precedence)."),
        "{details}"
    );
    // Another one would not count here, so none can be chosen.
    let above = driven.above();
    let choose = Driven::button(0, Task::Choose);
    assert!(driven.place_in(choose, &above).is_none());
    assert!(place.join("tools").join("python.EXE").is_file());
}

#[test]
fn what_nobody_says_how_to_get_has_no_button_for_that() {
    let (place, mut driven) = languages("no-source", &JAVA, Interface::English);
    // The user describes a tool, and the page follows that at once.
    place.write(
        "own/formatters/mine.toml",
        "name = \"Mine\"\nlanguages = [\"groovy\"]\ncommand = \"mine -\"\n",
    );
    driven.send(&Event::SettingsChanged);
    driven.settle();
    let groovy = driven.language("Groovy");
    driven.press_target(groovy);
    let details = driven.details().join(" ");
    assert!(details.contains("Mine is not in PATH."), "{details}");
    let above = driven.above();
    let has = |task: Task| driven.place_in(Driven::button(1, task), &above).is_some();
    assert!(has(Task::Choose) && !has(Task::Install));
}

#[test]
fn a_narrow_page_has_the_column_of_what_runs() {
    let (_place, mut driven) = languages("narrow", &JAVA, Interface::English);
    assert!(driven.told("Java").contains("google"));
    driven.window = Some(Viewport {
        width: 900,
        ..whole_window()
    });
    let told = driven.told("Java");
    assert_eq!(told, "Java java");
    // The rest stands in the open row.
    let java = driven.language("Java");
    driven.press_target(java);
    let details = driven.details().join(" ");
    assert!(details.contains("google-java-format"), "{details}");
    assert!(details.contains("Install\u{2026}"), "{details}");
}

#[test]
fn another_program_can_be_chosen_and_taken_away_again() {
    let (place, mut driven) = languages("choose", &JAVA, Interface::English);
    let java = driven.language("Java");
    driven.press_target(java);
    // Whoever cancels the box changes nothing.
    driven.press_target(Driven::button(0, Task::Choose));
    assert_eq!(driven.named("java"), None);
    let own = place.join("own").join("java.EXE");
    driven.platform.open = Some(own.clone());
    driven.press_target(Driven::button(0, Task::Choose));
    let own = own.to_string_lossy().into_owned();
    assert_eq!(driven.named("java"), Some(own.clone()));
    let text = crate::workspace::driven::saved(&place);
    let line = format!(
        "java = {}",
        if own.contains('\\') {
            format!("'{own}'")
        } else {
            format!("\"{own}\"")
        }
    );
    assert!(text.ends_with(&format!("[programs]\n{line}\n")), "{text}");
    driven.settle();
    let details = driven.details();
    assert!(
        details
            .iter()
            .any(|line| line.contains("Selected in the settings.")),
        "{details:?}"
    );
    // The arrow beside the button takes it away.
    driven.press_target(Target::Row(Row::Need(0, Task::Choose), Part::Back));
    assert_eq!(driven.named("java"), None);
    assert!(!crate::workspace::driven::saved(&place).contains("java ="));
    driven.settle();
    let details = driven.details();
    assert!(
        !details
            .iter()
            .any(|line| line.contains("Selected in the settings."))
    );
}

#[test]
fn a_program_of_the_settings_that_is_gone_is_told() {
    let (place, mut driven) = languages("gone", &JAVA, Interface::English);
    let gone = place.join("own").join("gone.EXE");
    let gone = gone.to_string_lossy().into_owned();
    driven.workspace.change_settings(
        |settings| settings.with_program("java", Some(&gone)),
        &mut driven.platform,
    );
    driven.settle();
    assert_eq!(driven.cells("Java")[0], "\u{25CB} java");
    let java = driven.language("Java");
    driven.press_target(java);
    let details = driven.details().join(" ");
    assert!(
        details.contains("The program specified in the settings was not found."),
        "{details}"
    );
    driven.press_target(Target::Row(Row::Need(0, Task::Choose), Part::Back));
    driven.settle();
    assert_eq!(driven.cells("Java")[0], "\u{25CF} java");
}

#[test]
fn what_is_missing_can_be_installed_and_is_found_when_one_comes_back() {
    let files = ["app/a.txt", "tools/winget.EXE", "tools/npm.EXE"];
    let (place, mut driven) = languages("install", &files, Interface::English);
    let java = driven.language("Java");
    driven.press_target(java);
    driven.press_target(Driven::button(0, Task::Install));
    let (question, _) = driven.platform.questions.pop().expect("a question");
    assert!(
        question.starts_with("\u{201C}java\u{201D} was not found")
            && question.contains("winget install --id EclipseAdoptium.Temurin.25.JDK"),
        "{question}"
    );
    let shell = driven.platform.programs.last_mut().expect("a terminal");
    assert_eq!(shell.folder, Some(place.join("app")));
    assert!(shell.exchange("").starts_with("winget install"));
    // What has only a page is named with that.
    driven.press_target(Driven::button(1, Task::Install));
    let info = driven.platform.infos.pop().expect("a box");
    assert!(
        info.starts_with("google-java-format is not installed."),
        "{info}"
    );
    assert!(
        info.contains("https://github.com/google/google-java-format"),
        "{info}"
    );
    // It is there when the user comes back to the window.
    place.write("tools/java.EXE", "");
    driven.settle();
    assert_eq!(driven.cells("Java")[0], "\u{25CB} java");
    driven.send(&Event::Focus(true));
    driven.settle();
    assert_eq!(driven.cells("Java")[0], "\u{25CF} java");
    // And when they come back from the terminal of the window, which has the keys.
    driven.run(Command::ToggleTerminal);
    place.write("tools/go.EXE", "");
    driven.settle();
    assert_eq!(driven.cells("Go")[0], "\u{25CB} go");
    let go = driven.language("Go");
    driven.press_target(go);
    assert_eq!(driven.cells("Go")[..2], ["\u{25CF} go", "\u{25CB} gofmt"]);
}

#[test]
fn the_keys_go_to_every_language_and_every_button() {
    let (_place, mut driven) = languages("keys", &JAVA, Interface::English);
    let focus = |driven: &Driven| driven.the_page().focus;
    driven.key(Key::Right);
    assert_eq!(focus(&driven), Focus::Row(Row::Language(0)));
    let java = driven.row_of("Java");
    while focus(&driven) != Focus::Row(Row::Language(java)) {
        assert!(driven.key(Key::Down));
    }
    // Right opens it and Left closes it, each once.
    assert!(driven.key(Key::Right) && !driven.key(Key::Right));
    assert!(driven.the_page().languages.is_open(java));
    assert!(driven.key(Key::Left) && !driven.key(Key::Left));
    assert!(driven.key(Key::Enter) && driven.the_page().languages.is_open(java));
    let mut stops = Vec::new();
    loop {
        driven.key(Key::Down);
        match focus(&driven) {
            Focus::Row(Row::Language(_)) => break,
            Focus::Row(row) => stops.push(row),
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(
        stops,
        [
            Row::Need(0, Task::Choose),
            Row::Need(1, Task::Install),
            Row::Need(1, Task::Choose),
            Row::Offer(Command::AddDebugger),
        ]
    );
    // The same command stands at the end of the page as well, and the keys get there
    // without going back to the button of the language.
    let mut last = focus(&driven);
    let mut seen = vec![last];
    while driven.key(Key::Down) && focus(&driven) != last {
        last = focus(&driven);
        assert!(!seen.contains(&last), "{last:?} comes twice");
        seen.push(last);
    }
    assert_eq!(last, Focus::Row(Row::Command(Command::AddDebugger)));
    while focus(&driven) != Focus::Row(Row::Offer(Command::AddDebugger)) {
        assert!(driven.key(Key::Up));
    }
    driven.key(Key::Down);
    // From a button Left goes back to the language, and Enter does what it says.
    driven.key(Key::Up);
    driven.key(Key::Up);
    driven.key(Key::Up);
    assert_eq!(focus(&driven), Focus::Row(Row::Need(1, Task::Install)));
    driven.key(Key::Enter);
    assert_eq!(driven.platform.infos.len(), 1);
    driven.key(Key::Left);
    assert_eq!(focus(&driven), Focus::Row(Row::Language(java)));
    // Delete takes the program of the user away, where there is one.
    driven.key(Key::Down);
    assert!(!driven.key(Key::Delete));
    driven.platform.open = Some(PathBuf::from("/own/java"));
    driven.key(Key::Enter);
    assert_eq!(driven.named("java").as_deref(), Some("/own/java"));
    driven.settle();
    assert!(driven.key(Key::Delete));
    assert_eq!(driven.named("java"), None);
}

#[test]
fn the_search_finds_languages_and_their_tools() {
    let (_place, mut driven) = languages("search", &JAVA, Interface::English);
    driven.run(Command::Find);
    driven.typed("prettier");
    let rows = driven.rows_of_page();
    assert_eq!(rows[0], "Search results");
    assert!(rows[1].ends_with(" languages"), "{rows:?}");
    assert!(
        rows.iter()
            .any(|row| row.contains("JavaScript, TypeScript")),
        "{rows:?}"
    );
    assert!(
        rows.iter()
            .any(|row| row.contains("Biome, Prettier, js-debug")),
        "{rows:?}"
    );
    // Also those by which it is not formatted at the moment.
    driven.run(Command::Find);
    driven.typed("black");
    let rows = driven.rows_of_page();
    assert!(rows.iter().any(|row| row.contains("Python")), "{rows:?}");
    driven.run(Command::Find);
    driven.typed("prettier");
    // The button leads to the language, which is open there.
    let index = driven.row_of("TypeScript");
    driven.press_target(Target::Row(Row::Language(index), Part::Main));
    let page = driven.the_page();
    assert!(page.find.is_empty() && page.section == Section::Languages);
    assert!(page.languages.is_open(index));
    // A press beside it only chooses it, and its key does the same as the button.
    driven.run(Command::Find);
    driven.typed("kotlin");
    let index = driven.row_of("Kotlin");
    driven.press_target(Target::Row(Row::Language(index), Part::Itself));
    assert!(!driven.the_page().find.is_empty());
    driven.key(Key::Enter);
    assert!(driven.the_page().languages.is_open(index));
}

#[test]
fn nothing_is_looked_for_until_the_section_shows() {
    let place = folder(
        "page-languages-idle",
        &[("tools/java.EXE", ""), ("a.txt", "")],
    );
    let mut windows = started(
        &place,
        None,
        std::slice::from_ref(&place.0),
        Interface::English,
    );
    let mut driven = windows.pop().expect("a window");
    driven.platform.environment = Environment {
        path: vec![place.join("tools")],
        endings: vec![".EXE".to_owned()],
        ..Environment::default()
    };
    driven.window = Some(whole_window());
    driven.run(Command::Settings);
    driven.settle();
    driven.send(&Event::Focus(true));
    driven.run(Command::Find);
    driven.typed("java");
    driven.settle();
    assert_eq!(driven.platform.begun.lock().expect("no panic").len(), 0);
    assert!(driven.the_page().languages.open.is_none());
    // The rows are there all the same, for the search.
    assert!(driven.the_page().languages.rows.len() > 20);
}

#[test]
fn what_the_folder_starts_and_what_the_user_describes_has_buttons() {
    let (place, mut driven) = languages("own", &JAVA, Interface::English);
    let button = |command| Target::Row(Row::Command(command), Part::Main);
    driven.press_target(button(Command::EditRuns));
    assert!(place.join("app/.bracefly/run.toml").is_file());
    // Without a folder nothing starts, and the button is not there.
    let place = Place::new("page-languages-no-folder");
    let mut driven = super::page(&place, Interface::English);
    driven.window = Some(whole_window());
    driven.press_target(Target::Section(Section::Languages));
    let above = driven.above();
    assert!(driven.place_in(button(Command::EditRuns), &above).is_none());
    assert!(
        driven
            .place_in(button(Command::AddFormatter), &above)
            .is_some()
    );
}

/// The section of Git has the program that the windows work with.
#[test]
fn the_section_of_git_names_the_program_and_lets_one_choose_another() {
    let files = ["app/a.txt", "tools/git.EXE", "own/git.EXE"];
    let (place, mut driven) = languages("git", &files, Interface::English);
    let answer = (
        "git".to_owned(),
        "git version 2.41.0.windows.3\n".to_owned(),
        0,
    );
    driven
        .platform
        .answers
        .lock()
        .expect("no panic")
        .push(answer);
    // A language that is open has buttons of its own, and Git other ones.
    let java = driven.language("Java");
    driven.press_target(java);
    driven.press_target(Target::Section(Section::Git));
    driven.settle();
    let rows = driven.rows_of_page().join("\n");
    for text in ["Git integration", "Program", "Git ", "git.EXE"] {
        assert!(rows.contains(text), "{text}: {rows}");
    }
    // It is changed as any other setting.
    let index = crate::settings::SETTINGS
        .iter()
        .position(|own| own.name() == "git");
    let row = Row::Setting(index.expect("a setting"));
    driven.press_target(Target::Row(row, Part::Main));
    assert!(!driven.workspace.uses_git());
    driven.press_target(Target::Row(row, Part::Main));
    // By the keys one gets to the button as well.
    driven.key(Key::Down);
    let choose = Row::Need(0, Task::Choose);
    assert_eq!(driven.the_page().focus, Focus::Row(choose));
    assert!(!driven.key(Key::Left));
    let own = place.join("own").join("git.EXE");
    driven.platform.open = Some(own.clone());
    driven.key(Key::Enter);
    driven.settle();
    let own = own.to_string_lossy().into_owned();
    assert_eq!(driven.named("git"), Some(own));
    let rows = driven.rows_of_page().join("\n");
    for text in ["Git 2.41", "Selected in the settings."] {
        assert!(rows.contains(text), "{text}: {rows}");
    }
    driven.press_target(Target::Row(choose, Part::Back));
    driven.settle();
    assert_eq!(driven.named("git"), None);
}

/// The section of Git has the servers at which the user is signed in as well.
#[test]
fn the_section_of_git_has_the_accounts() {
    let files = ["app/a.txt", "tools/git.EXE"];
    let (_place, mut driven) = languages("accounts", &files, Interface::English);
    driven.press_target(Target::Section(Section::Git));
    driven.settle();
    let rows = driven.rows_of_page().join("\n");
    assert!(
        rows.contains("Accounts") && rows.contains("Sign In\u{2026}"),
        "{rows}"
    );
    let server = |place: &str| {
        let kept = format!("GitLab {place} mara");
        Server::read(&kept).expect("a server")
    };
    for host in ["gitlab.com", "git.example.org"] {
        let editor = &driven.workspace.editor;
        editor.borrow_mut().signed_in(server(host));
    }
    let rows = driven.rows_of_page().join("\n");
    assert!(
        rows.contains("git.example.org") && rows.contains("Signed in as mara"),
        "{rows}"
    );
    driven.press_target(Target::Row(Row::Account(1), Part::Main));
    let (question, _) = driven.platform.questions.pop().expect("a question");
    assert!(
        question.starts_with("Sign out of git.example.org?"),
        "{question}"
    );
    assert_eq!(driven.workspace.known_servers(), [server("gitlab.com")]);
    // By the keys one gets there as well, and to the dialog that signs in.
    driven.key(Key::Up);
    driven.press_target(Target::Row(Row::Command(Command::SignIn), Part::Main));
    assert!(driven.workspace.dialog.is_some());
    driven.key(Key::Escape);
    assert!(driven.workspace.dialog.is_none());
    // Without Git there are none.
    let index = crate::settings::SETTINGS
        .iter()
        .position(|own| own.name() == "git");
    let row = Row::Setting(index.expect("a setting"));
    driven.press_target(Target::Row(row, Part::Main));
    let rows = driven.rows_of_page().join("\n");
    assert!(!rows.contains("Accounts"), "{rows}");
}

/// Where a token is over the page says so, and Enter leads to a new one.
#[test]
fn a_token_that_is_over_is_replaced_from_the_settings() {
    let (_place, mut driven) = languages("token-over", &["app/a.txt"], Interface::English);
    let line = "GitLab git.example.org mara\tlast_day=2020-02-29";
    let server = Server::read(line).expect("a server");
    let editor = &driven.workspace.editor;
    editor.borrow_mut().signed_in(server.clone());
    driven.press_target(Target::Section(Section::Git));
    driven.settle();
    let rows = driven.rows_of_page().join("\n");
    assert!(rows.contains("The token expired on February 29, 2020."));
    assert!(rows.contains("New Token\u{2026}") && rows.contains("Sign Out\u{2026}"));
    let row = Row::Account(0);
    driven.press_target(Target::Row(row, Part::Main));
    assert!(driven.workspace.dialog.take().is_some());
    driven.key(Key::Enter);
    assert!(driven.workspace.dialog.take().is_some());
    assert!(driven.platform.questions.is_empty());
    // The other button signs out, and so does the key that takes something away.
    driven.platform.cancels = true;
    driven.press_target(Target::Row(row, Part::Back));
    driven.key(Key::Delete);
    assert_eq!(driven.platform.questions.len(), 2);
    let question = &driven.platform.questions[0].0;
    assert!(question.starts_with("Sign out of git.example.org?"));
    assert_eq!(driven.workspace.known_servers(), [server]);
}

#[test]
fn a_missing_git_can_be_installed_from_its_section() {
    let files = ["app/a.txt", "tools/winget.EXE"];
    let (place, mut driven) = languages("git-missing", &files, Interface::English);
    driven.press_target(Target::Section(Section::Git));
    driven.settle();
    let rows = driven.rows_of_page().join("\n");
    assert!(rows.contains("git is not in PATH."), "{rows}");
    driven.press_target(Driven::button(0, Task::Install));
    let (question, _) = driven.platform.questions.pop().expect("a question");
    assert!(
        question.starts_with("Git was not found")
            && question.contains("winget install --id Git.Git"),
        "{question}"
    );
    let shell = driven.platform.programs.last_mut().expect("a terminal");
    assert_eq!(shell.folder, Some(place.join("app")));
    assert!(
        shell
            .exchange("")
            .starts_with("winget install --id Git.Git")
    );
}
