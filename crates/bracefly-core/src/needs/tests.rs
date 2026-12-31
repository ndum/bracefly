use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::{Answers, Around, Need, Purpose, Row, State, Whose, look, rows, version_in};
use crate::debug::debuggers::{self, Debugger};
use crate::formatting::tools::{self, Tool};
use crate::lang::{BUILT_IN, Language};
use crate::programs::Environment;
use crate::terminal::{Between, Launch, Program, Running, Size};
use crate::testing::{Place, TestPlatform};
use crate::ui::{Platform as _, Starter};

/// The debuggers of the program for Windows.
fn known() -> Vec<Debugger> {
    let mut known = debuggers::all(&[]);
    known.retain(|debugger| debugger.is_for(false));
    known
}

/// All rows with the tools of the program.
fn all_rows() -> Vec<Row> {
    rows((&[], &tools::built_in()), &known())
}

/// A computer with the programs in `tools` of `place` and a window with `work`.
fn around(place: &Place, named: &[(&str, &Path)]) -> Around {
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let named = named.iter();
    let named = named.map(|(name, path)| ((*name).to_owned(), text(path)));
    let environment = Environment {
        path: vec![place.0.join("tools")],
        endings: vec![".EXE".to_owned(), ".CMD".to_owned()],
        ..Environment::default()
    };
    Around {
        environment: environment.with(named.collect()),
        root: place.0.join("work"),
        tools: (Vec::new(), tools::built_in()),
        debuggers: known(),
        folder: Some(place.0.join("debuggers")),
        is_macos: false,
    }
}

/// What `language` needs there.
fn needs_of(language: Language, around: &Around) -> Vec<Need> {
    let rows = all_rows();
    let is_it = |row: &&Row| row.languages.contains(&language);
    let row = rows.iter().find(is_it).expect("a row").clone();
    look(&[row], around).remove(0)
}

/// The one of `needs` for `purpose`, of which there is one alone.
fn one(needs: &[Need], purpose: Purpose) -> &Need {
    let mut own = needs.iter().filter(|need| need.purpose == purpose);
    let first = own.next().expect("a need");
    assert!(own.next().is_none(), "{needs:?}");
    first
}

fn is_there(need: &Need, path: &Path, whose: Whose) -> bool {
    need.state == State::There(path.to_path_buf(), whose)
}

#[test]
fn every_language_that_needs_something_has_one_row() {
    let rows = all_rows();
    let of = |language: Language| {
        let mut own = rows.iter().filter(|row| row.languages.contains(&language));
        let first = own.next();
        assert!(own.next().is_none(), "{language:?}");
        first
    };
    for language in BUILT_IN {
        let runs = !language.definition().run.steps.is_empty();
        let is_formatted = tools::built_in()
            .iter()
            .any(|tool| tool.languages.iter().any(|own| own == language.id()));
        let row = of(language);
        assert_eq!(row.is_some(), runs || is_formatted, "{language:?}");
        assert!(row.is_none_or(|row| row.runs == runs), "{language:?}");
    }
    // Those with the same tools share one, and those that have none do not.
    let names = |language| of(language).expect("a row").languages.clone();
    assert_eq!(names(Language::Cpp), [Language::C, Language::Cpp]);
    let scripts = [Language::JavaScript, Language::TypeScript];
    assert_eq!(names(Language::TypeScript), scripts);
    assert_eq!(names(Language::Groovy), [Language::Groovy]);
    assert_eq!(names(Language::PowerShell), [Language::PowerShell]);
    // JSON has the tools of CSS and is formatted by the editor itself.
    let json = [Language::Json, Language::JsonWithComments];
    assert_eq!(names(Language::Json), json);
    // Those that run come first, each part by its names.
    let split = rows.partition_point(|row| row.runs);
    assert!(rows[split..].iter().all(|row| !row.runs));
    for part in [&rows[..split], &rows[split..]] {
        let first = |row: &Row| row.languages[0].definition().name.to_lowercase();
        assert!(part.is_sorted_by_key(first));
    }
    let prettier = |row: &&Row| row.helpers.contains(&"Prettier".to_owned());
    assert!(rows.iter().filter(prettier).count() >= 3);
}

#[test]
fn a_language_tells_what_is_there_and_what_is_missing() {
    let place = Place::new("needs");
    for file in ["tools/node.EXE", "tools/gofmt.EXE", "work/a.txt"] {
        place.write(file, "");
    }
    let around = around(&place, &[]);
    let tool = |name: &str| place.0.join("tools").join(name);
    let scripts = needs_of(Language::TypeScript, &around);
    let node = one(&scripts, Purpose::Run);
    assert!(is_there(node, &tool("node.EXE"), Whose::Computer));
    assert_eq!(
        (node.names.as_slice(), node.key.as_deref()),
        (&["node".to_owned()][..], Some("node"))
    );
    assert_eq!(node.file, ["node main.js"]);
    assert_eq!(node.projects, ["npm run \u{2026}"]);
    let prettier = one(&scripts, Purpose::Format);
    let State::Missing(source) = &prettier.state else {
        panic!("Prettier is missing");
    };
    assert_eq!(source.install.as_ref().expect("a command")[0], "npm");
    assert_eq!(prettier.names, ["Prettier"]);
    assert_eq!(prettier.key.as_deref(), Some("prettier"));
    // Its debugger is a script that the user unpacks, and no program to choose.
    let debugger = one(&scripts, Purpose::Debug);
    let State::Missing(source) = &debugger.state else {
        panic!("js-debug is missing");
    };
    assert_eq!(source.place, Some(place.0.join("debuggers")));
    assert_eq!(debugger.key, None);
    // Go itself is missing, and all three can be named.
    let go = needs_of(Language::Go, &around);
    let State::Missing(source) = &one(&go, Purpose::Run).state else {
        panic!("Go is missing");
    };
    assert!(source.page.is_some());
    assert!(is_there(
        one(&go, Purpose::Format),
        &tool("gofmt.EXE"),
        Whose::Computer
    ));
    let keys: Vec<_> = go.iter().map(|need| need.key.as_deref()).collect();
    assert_eq!(keys, [Some("go"), Some("gofmt"), Some("dlv")]);
    // Its debugger needs Python itself first.
    let python = needs_of(Language::Python, &around);
    assert_eq!(
        one(&python, Purpose::Debug).state,
        State::Waits("python".to_owned())
    );
    // That of JavaScript is told where its script lies, and that of Dart is Dart.
    place.write("debuggers/js-debug/src/dapDebugServer.js", "");
    place.write("tools/dart.EXE", "");
    let scripts = needs_of(Language::JavaScript, &around);
    let State::There(path, Whose::Computer) = &one(&scripts, Purpose::Debug).state else {
        panic!("js-debug is there");
    };
    assert!(path.starts_with(place.0.join("debuggers")), "{path:?}");
    let dart = needs_of(Language::Dart, &around);
    let own = one(&dart, Purpose::Debug);
    assert!(is_there(own, &tool("dart.EXE"), Whose::Computer));
    assert_eq!(own.key, None);
    // A script of the shell has nothing that stops it, and SQL only a tool.
    let shell = needs_of(Language::Shell, &around);
    assert!(shell.iter().all(|need| need.purpose != Purpose::Debug));
    let sql = needs_of(Language::Sql, &around);
    assert_eq!(sql.len(), 1);
    assert_eq!(sql[0].purpose, Purpose::Format);
    let json = needs_of(Language::Json, &around);
    assert_eq!(json[0].state, State::Itself);
}

#[test]
fn a_language_can_need_several_programs() {
    let place = Place::new("needs-several");
    for file in ["tools/gcc.EXE", "tools/java.EXE"] {
        place.write(file, "");
    }
    let around = around(&place, &[]);
    // Each compiler has a name of its own in the settings.
    let c = needs_of(Language::C, &around);
    assert_eq!(
        (c[0].key.as_deref(), c[0].names[0].as_str()),
        (Some("c"), "gcc")
    );
    assert_eq!(c[1].key.as_deref(), Some("cpp"));
    assert_eq!(c[1].names, ["clang++", "g++", "c++"]);
    assert_eq!(c[0].file, ["cc -g -o main main.c", "main"]);
    assert!(c[1].file[0].ends_with("main.cpp"));
    // What both start alike is told once.
    assert_eq!((c[0].projects, c[1].projects), (&["make"][..], &[][..]));
    // Kotlin is compiled, and Java runs what comes of it.
    let kotlin = needs_of(Language::Kotlin, &around);
    let keys: Vec<_> = kotlin.iter().map(|need| need.key.as_deref()).collect();
    assert_eq!(keys, [Some("kotlinc"), Some("java"), Some("ktfmt")]);
    assert!(matches!(kotlin[0].state, State::Missing(_)));
    assert!(matches!(kotlin[1].state, State::There(..)));
    assert_eq!((kotlin[0].file.len(), kotlin[1].file.len()), (2, 0));
}

#[test]
fn what_the_settings_name_and_what_the_project_brings_is_told() {
    let place = Place::new("needs-whose");
    for file in [
        "tools/python.EXE",
        "tools/ruff.EXE",
        "own/java.EXE",
        "own/ruff.EXE",
        "work/a.txt",
    ] {
        place.write(file, "");
    }
    let own = |name: &str| place.0.join("own").join(name);
    let named = [
        ("java", own("java.EXE")),
        ("go", own("go.EXE")),
        ("ruff", own("ruff.EXE")),
        ("dlv", own("dlv.EXE")),
        ("gofmt", own("gofmt.EXE")),
    ];
    let named: Vec<_> = named
        .iter()
        .map(|(name, path)| (*name, path.as_path()))
        .collect();
    let java = needs_of(Language::Java, &around(&place, &named));
    assert!(is_there(
        one(&java, Purpose::Run),
        &own("java.EXE"),
        Whose::Settings
    ));
    // One that is not there is told with its path, and what needs Go waits for it.
    let go = needs_of(Language::Go, &around(&place, &named));
    let wrong = |name: &str| State::Wrong(own(name).to_string_lossy().into_owned());
    assert_eq!(one(&go, Purpose::Run).state, wrong("go.EXE"));
    assert_eq!(one(&go, Purpose::Debug).state, wrong("dlv.EXE"));
    let gofmt = one(&go, Purpose::Format);
    assert_eq!(
        (&gofmt.state, gofmt.names[0].as_str()),
        (&wrong("gofmt.EXE"), "gofmt")
    );
    let python = needs_of(Language::Python, &around(&place, &named));
    assert!(is_there(
        one(&python, Purpose::Format),
        &own("ruff.EXE"),
        Whose::Settings
    ));
    assert!(is_there(
        one(&python, Purpose::Run),
        &place.0.join("tools").join("python.EXE"),
        Whose::Computer
    ));
    // What lies in the project goes before both.
    place.write("work/.venv/Scripts/python.exe", "");
    place.write("work/.venv/Scripts/ruff.EXE", "");
    let python = needs_of(Language::Python, &around(&place, &named));
    let scripts = place.0.join("work").join(".venv").join("Scripts");
    assert!(is_there(
        one(&python, Purpose::Run),
        &scripts.join("python.exe"),
        Whose::Project
    ));
    assert!(is_there(
        one(&python, Purpose::Format),
        &scripts.join("ruff.EXE"),
        Whose::Project
    ));
}

#[test]
fn a_program_below_the_folder_of_the_window_need_not_be_of_a_project() {
    // The folder of the window can be that of the user, below which all lies.
    let place = Place::new("needs-home");
    place.write("work/.cargo/bin/rustc.EXE", "");
    place.write("work/.cargo/bin/rustfmt.EXE", "");
    let mut around = around(&place, &[]);
    let folder = place.0.join("work").join(".cargo").join("bin");
    around.environment.path = vec![folder.clone()];
    let rust = needs_of(Language::Rust, &around);
    let rustc = one(&rust, Purpose::Run);
    assert!(is_there(rustc, &folder.join("rustc.EXE"), Whose::Computer));
    let rustfmt = one(&rust, Purpose::Format);
    assert!(is_there(
        rustfmt,
        &folder.join("rustfmt.EXE"),
        Whose::Computer
    ));
}

#[test]
fn an_entry_without_a_file_that_ends_badly_is_no_program() {
    let place = Place::new("needs-entry");
    place.write("tools/python.EXE", "");
    let around = around(&place, &[]);
    let row = all_rows();
    let row = row.iter().find(|row| row.languages == [Language::Python]);
    let rows = [row.expect("a row").clone()];
    let answers = Answers::default();
    let mut needs = look(&rows, &around);
    // As that of the Store of Windows, which leads to no file.
    let gone = place.0.join("tools").join("store").join("python.EXE");
    needs[0][0].state = State::There(gone.clone(), Whose::Computer);
    let platform = speaking(&[("python", "Python was not found\n", 9009)]);
    answers.ask(&mut needs, &around.environment, &platform.starter());
    let State::Missing(source) = &needs[0][0].state else {
        panic!("Python is missing");
    };
    assert!(source.page.is_some());
    // A real one that ends badly is there and has no version.
    let mut needs = look(&rows, &around);
    answers.ask(&mut needs, &around.environment, &platform.starter());
    assert!(matches!(needs[0][0].state, State::There(..)));
    assert_eq!(needs[0][0].version, None);
}

/// A platform on which these programs say something when a thread starts them.
fn speaking(answers: &[(&str, &str, i32)]) -> TestPlatform {
    let platform = TestPlatform::default();
    let answers = answers.iter();
    let answers = answers.map(|(name, text, code)| ((*name).to_owned(), (*text).to_owned(), *code));
    platform.answers.lock().expect("no panic").extend(answers);
    platform
}

#[test]
fn a_program_is_asked_once_for_its_version() {
    let place = Place::new("needs-version");
    for file in [
        "java.EXE",
        "go.EXE",
        "node.EXE",
        "powershell.EXE",
        "gofmt.EXE",
    ] {
        place.write(&format!("tools/{file}"), "");
    }
    let around = around(&place, &[]);
    let platform = speaking(&[
        ("java", "openjdk 25.0.1 2025-10-21 LTS\n", 0),
        ("go", "go version go1.26.2 windows/amd64\n", 0),
        ("node", "something is wrong with 1.2\n", 3),
    ]);
    let languages = [
        Language::Go,
        Language::Java,
        Language::JavaScript,
        Language::Kotlin,
        Language::PowerShell,
    ];
    let rows: Vec<Row> = all_rows()
        .into_iter()
        .filter(|row| row.languages.iter().any(|own| languages.contains(own)))
        .collect();
    let answers = Answers::default();
    let mut needs = look(&rows, &around);
    assert!(answers.tell(&mut needs), "nobody said anything yet");
    let before = needs.clone();
    answers.ask(&mut needs, &around.environment, &platform.starter());
    let version = |needs: &[Vec<Need>], name: &str| -> Option<String> {
        let mut own = needs.iter().flatten();
        let own = own.find(|need| need.names[0] == name && need.purpose == Purpose::Run);
        own.expect("a need").version.clone()
    };
    assert_eq!(version(&needs, "java").as_deref(), Some("25"));
    assert_eq!(version(&needs, "go").as_deref(), Some("1.26"));
    // One that ends badly has none, and that of Windows is not asked.
    assert_eq!(version(&needs, "node"), None);
    assert_eq!(version(&needs, "powershell"), None);
    // Each is asked once, in its own way, and only what runs a language.
    let mut begun = platform.begun.lock().expect("no panic").clone();
    begun.sort();
    let tool = |line: &str| {
        let folder = place.0.join("tools").to_string_lossy().into_owned();
        format!("{folder}{}{line}", std::path::MAIN_SEPARATOR)
    };
    assert_eq!(
        begun,
        [
            tool("go.EXE version"),
            tool("java.EXE --version"),
            tool("node.EXE --version")
        ]
    );
    // Later everything is known at once.
    let mut again = before;
    assert!(!answers.tell(&mut again));
    assert_eq!(again, needs);
    answers.ask(&mut again, &around.environment, &platform.starter());
    assert_eq!(platform.begun.lock().expect("no panic").len(), 3);
}

/// A program that has ended.
struct Ended;

impl Program for Ended {
    fn resize(&self, _size: Size) {}
    fn runs(&self) -> Option<String> {
        None
    }
    fn code(&self) -> Option<i32> {
        Some(0)
    }
    fn end(&self) {}
}

#[test]
fn a_version_can_come_where_errors_stand() {
    let place = Place::new("needs-errors");
    place.write("tools/kotlinc.CMD", "");
    let around = around(&place, &[]);
    let rows = all_rows();
    let row = rows.iter().find(|row| row.languages == [Language::Kotlin]);
    let mut needs = look(&[row.expect("a row").clone()], &around);
    let begun = Arc::new(Mutex::new(Vec::new()));
    let own = Arc::clone(&begun);
    let starter: Starter = Arc::new(move |launch: &Launch<'_>| {
        let words = launch.arguments.iter();
        let words = words.map(|word| word.to_string_lossy().into_owned());
        own.lock().expect("no panic").extend(words);
        Ok(Running {
            input: Box::new(std::io::sink()),
            output: Box::new(std::io::Cursor::new("\n")),
            errors: Some(Box::new(std::io::Cursor::new(
                "info: kotlinc-jvm 2.4.10 (JRE 25.0.1+8)\n",
            ))),
            program: Arc::new(Ended),
            between: Between::Nothing,
        })
    });
    Answers::default().ask(&mut needs, &around.environment, &starter);
    assert_eq!(needs[0][0].version.as_deref(), Some("2.4"));
    assert_eq!(*begun.lock().expect("no panic"), ["-version"]);
}

#[test]
fn a_program_that_changed_is_asked_again() {
    let place = Place::new("needs-changed");
    place.write("tools/java.EXE", "");
    let around = around(&place, &[]);
    let rows: Vec<Row> = all_rows()
        .into_iter()
        .filter(|row| row.languages == [Language::Java])
        .collect();
    let answers = Answers::default();
    let mut needs = look(&rows, &around);
    let old = speaking(&[("java", "openjdk 24.1 2025\n", 0)]);
    answers.ask(&mut needs, &around.environment, &old.starter());
    assert_eq!(needs[0][0].version.as_deref(), Some("24.1"));
    let file = std::fs::File::options()
        .append(true)
        .open(place.0.join("tools").join("java.EXE"))
        .expect("a file");
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    file.set_modified(later).expect("a time");
    let mut needs = look(&rows, &around);
    assert!(answers.tell(&mut needs));
    assert_eq!(needs[0][0].version, None);
    let new = speaking(&[("java", "openjdk 25 2025-09-16\n", 0)]);
    answers.ask(&mut needs, &around.environment, &new.starter());
    assert_eq!(needs[0][0].version.as_deref(), Some("25"));
    assert_eq!(answers.known().len(), 1);
}

#[test]
fn a_debugger_that_is_a_module_is_asked_for() {
    let place = Place::new("needs-module");
    place.write("tools/python.EXE", "");
    let rows: Vec<Row> = all_rows()
        .into_iter()
        .filter(|row| row.languages == [Language::Python])
        .collect();
    let around = |place: &Place| around(place, &[]);
    let debugger = |code: i32, answers: &Answers| {
        let around = around(&place);
        let platform = speaking(&[("python", "Python 3.14.2\n", code)]);
        let mut needs = look(&rows, &around);
        answers.ask(&mut needs, &around.environment, &platform.starter());
        let begun = platform.begun.lock().expect("no panic").clone();
        (one(&needs[0], Purpose::Debug).clone(), begun)
    };
    let (there, begun) = debugger(0, &Answers::default());
    assert!(matches!(there.state, State::There(_, Whose::Computer)));
    assert!(
        begun.iter().any(|line| line.ends_with("-c import debugpy")),
        "{begun:?}"
    );
    let (gone, _) = debugger(1, &Answers::default());
    let State::Missing(source) = gone.state else {
        panic!("debugpy is missing");
    };
    let install = source.install.expect("a command");
    assert_eq!(install[1..4], ["-m", "pip", "install"]);
    // Nothing of the project is started: its files say it.
    place.write("work/.venv/Scripts/python.exe", "");
    place.write("work/.venv/pyvenv.cfg", "home = x\nversion = 3.13.5\n");
    let of_project = || {
        let around = around(&place);
        let platform = speaking(&[("python", "Python 9.9\n", 0)]);
        let answers = Answers::default();
        let mut needs = look(&rows, &around);
        assert!(!answers.tell(&mut needs), "nobody is to be asked");
        answers.ask(&mut needs, &around.environment, &platform.starter());
        assert_eq!(platform.begun.lock().expect("no panic").len(), 0);
        needs.remove(0)
    };
    let needs = of_project();
    assert_eq!(one(&needs, Purpose::Run).version.as_deref(), Some("3.13"));
    assert!(matches!(
        one(&needs, Purpose::Debug).state,
        State::Missing(_)
    ));
    for folder in ["Lib", "lib/python3.13"] {
        let module: PathBuf = place.0.join("work/.venv").join(folder);
        place.write(
            &format!("work/.venv/{folder}/site-packages/debugpy/__init__.py"),
            "",
        );
        let needs = of_project();
        let state = &one(&needs, Purpose::Debug).state;
        assert!(matches!(state, State::There(_, Whose::Project)), "{folder}");
        std::fs::remove_dir_all(module).expect("it goes");
    }
}

#[test]
fn a_version_is_the_first_number_that_looks_like_one() {
    for (said, version) in [
        (
            "openjdk 25.0.1 2025-10-21 LTS\nOpenJDK Runtime Environment",
            "25",
        ),
        ("openjdk 25 2025-09-16\n", "25"),
        ("java version \"1.8.0_392\"\n", "1.8"),
        ("go version go1.26.2 windows/amd64\n", "1.26"),
        ("v24.11.1\n", "24.11"),
        ("Python 3.14.2\n", "3.14"),
        ("rustc 1.101.0 (0123456 2026-12-18)\n", "1.101"),
        ("10.0.101\n", "10"),
        ("clang version 21.1.0 (https://example.com 21)\n", "21.1"),
        (
            "gcc.exe (MinGW-W64 x86_64-ucrt-posix-seh, r3) 16.1.0\n",
            "16.1",
        ),
        ("PHP 8.5.1 (cli) (built: Dec 18 2026)\n", "8.5"),
        ("Lua 5.4.6  Copyright (C) 1994-2023 Lua.org\n", "5.4"),
        (
            "GNU bash, version 5.2.37(1)-release (x86_64-pc-msys)\n",
            "5.2",
        ),
        ("info: kotlinc-jvm 2.4.10 (JRE 25.0.1+8)\n", "2.4"),
        (
            "Dart SDK version: 3.12.0 (stable) (Tue) on \"windows_x64\"\n",
            "3.12",
        ),
        ("Rscript (R) version 4.6.1 (2026-06-24)\n", "4.6"),
        (
            "ruby 4.0.5 (2026-10-01 revision 0123456789) [x64-mingw-ucrt]\n",
            "4",
        ),
        ("Apple Swift version 6.4.1 (swiftlang-6.4)\n", "6.4"),
    ] {
        assert_eq!(version_in(said).as_deref(), Some(version), "{said}");
    }
    for said in ["", "no number", "x64-only"] {
        assert_eq!(version_in(said), None, "{said}");
    }
}

#[test]
fn tools_and_debuggers_of_the_user_count_as_well() {
    let place = Place::new("needs-own");
    for file in ["tools/mine.EXE", "tools/stop.EXE", "work/a.txt"] {
        place.write(file, "");
    }
    let tool = Tool {
        name: "Mine".to_owned(),
        languages: vec!["groovy".to_owned()],
        commands: vec!["mine -".to_owned()],
        ..Tool::default()
    };
    let text = "name = \"Stop\"\nlanguages = [\"groovy\"]\ncommand = \"stop --dap\"\n";
    let (debugger, _) = debuggers::read(text).expect("TOML");
    let mut around = around(&place, &[]);
    around.tools.0.push(tool);
    around.debuggers.insert(0, debugger);
    let rows = rows((&around.tools.0, &around.tools.1), &around.debuggers);
    let row = rows.iter().find(|row| row.languages == [Language::Groovy]);
    let row = row.expect("a row").clone();
    assert_eq!(row.helpers, ["Mine", "Stop"]);
    let needs = look(&[row], &around).remove(0);
    let own = |purpose: Purpose| {
        let need = one(&needs, purpose);
        (need.names[0].clone(), need.key.clone().unwrap_or_default())
    };
    assert_eq!(own(Purpose::Format), ("Mine".to_owned(), "mine".to_owned()));
    assert_eq!(own(Purpose::Debug), ("Stop".to_owned(), "stop".to_owned()));
}
