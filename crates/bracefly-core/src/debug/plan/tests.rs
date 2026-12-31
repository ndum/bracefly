use super::{Missing, Plan, Surroundings, found_in, number_of};
use crate::debug::client::Kind;
use crate::debug::debuggers::{self, Debugger};
use crate::debug::line::Address;
use crate::debug::runs::{self, of_front};
use crate::debug::start::Start;
use crate::lang::Language;
use crate::programs::Environment;
use crate::testing::Place;
use std::path::{MAIN_SEPARATOR_STR, Path, PathBuf};

/// What is around a window with the folder `work` of `place`, whose programs
/// lie in `tools` and have endings as on Windows, or none.
fn around(place: &Place, has_endings: bool) -> Surroundings {
    let endings: &[&str] = if has_endings { &[".EXE", ".CMD"] } else { &[] };
    Surroundings {
        root: place.0.join("work"),
        environment: Environment {
            variables: vec![("TIDE".to_owned(), "high".to_owned())],
            path: vec![place.0.join("tools")],
            endings: endings.iter().map(|ending| (*ending).to_owned()).collect(),
            ..Environment::default()
        },
        debuggers: Some(place.0.join("debuggers")),
        is_macos: !has_endings,
    }
}

/// The programs of which one is missing.
fn names_of(missing: Missing) -> Vec<String> {
    match missing {
        Missing::Program(names, _) => names,
        other => panic!("no program is missing: {other:?}"),
    }
}

fn start(place: &Place, file: &str) -> Start {
    let path = place.0.join("work").join(file);
    let language = runs::language_of(&path);
    let found = of_front(&path, language, &place.0.join("work")).0;
    found.expect("a start")
}

fn known() -> Vec<Debugger> {
    debuggers::all(&[])
}

fn shown(plan: &Plan) -> Vec<&str> {
    plan.steps
        .iter()
        .map(|order| order.shown.as_str())
        .collect()
}

fn path(parts: &[&str]) -> String {
    parts.join(MAIN_SEPARATOR_STR)
}

#[test]
fn a_script_runs_by_a_program_that_is_there() {
    let place = Place::new("plan-script");
    place.write("work/tides.py", "");
    place.write("tools/python.EXE", "");
    let mut script = start(&place, "tides.py");
    script.arguments = vec!["ham burg".to_owned()];
    script.variables = vec![("PORT".to_owned(), "1".to_owned())];
    let plan = Plan::new(script.clone(), around(&place, true), &known(), false).expect("a plan");
    assert_eq!(shown(&plan), ["python tides.py \"ham burg\""]);
    assert_eq!(
        plan.steps[0].program,
        place.0.join("tools").join("python.EXE")
    );
    let file = place.0.join("work").join("tides.py");
    assert_eq!(
        plan.steps[0].arguments,
        [&*file.to_string_lossy(), "ham burg"]
    );
    assert_eq!(plan.folder(), place.0.join("work"));
    // What the shell of the user has, and what the start adds.
    let variables = [("TIDE", "high"), ("PORT", "1")];
    let variables = variables.map(|(name, value)| (name.to_owned(), Some(value.to_owned())));
    assert_eq!(plan.variables(), variables);
    assert!(plan.debugger.is_none() && plan.address().is_none());
    // Without Python it says so.
    let missing = Plan::new(script, around(&place, false), &known(), false);
    assert_eq!(names_of(missing.expect_err("no Python")), ["python"]);
}

#[test]
fn a_debugger_is_told_what_starts_and_where() {
    let place = Place::new("plan-debug");
    place.write("work/tides.py", "");
    place.write("work/.venv/Scripts/python.exe", "");
    let mut script = start(&place, "tides.py");
    script.arguments = vec!["hamburg".to_owned()];
    let plan = Plan::new(script, around(&place, true), &known(), true).expect("a plan");
    // The debugger starts the program, and nothing has to be built.
    assert!(plan.steps.is_empty() && plan.find.is_none());
    let (debugger, order) = plan.debugger.as_ref().expect("a debugger");
    assert_eq!(debugger.name, "debugpy");
    let python = place
        .0
        .join("work")
        .join(".venv")
        .join("Scripts")
        .join("python.exe");
    assert_eq!(order.program, python);
    assert_eq!(order.arguments, ["-m", "debugpy.adapter"]);
    // The Python of the project is named by its place in it.
    let python = path(&[".venv", "Scripts", "python.exe"]);
    assert!(order.shown.starts_with(&*order.program.to_string_lossy()));
    let install = plan.source().install.expect("a command");
    assert!(install[0].ends_with(&python));
    let own = place.0.join("debuggers").join("debugpy");
    let own = own.to_string_lossy();
    assert_eq!(
        install[1..],
        ["-m", "pip", "install", "--target", &own, "debugpy"]
    );
    let (kind, request) = plan.begin(None);
    assert_eq!(kind, Kind::Launch);
    let file = place.0.join("work").join("tides.py");
    assert_eq!(
        request.get("program").as_text(),
        Some(&*file.to_string_lossy())
    );
    assert_eq!(request.get("args").items()[0].as_text(), Some("hamburg"));
    assert_eq!(
        request.get("python").as_text(),
        Some(&*order.program.to_string_lossy())
    );
    assert!(request.get("env").fields().is_empty());
}

#[test]
fn a_program_is_built_before_it_runs() {
    let place = Place::new("plan-build");
    place.write("work/a.c", "");
    for tool in ["tools/clang", "tools/clang.EXE", "tools/lldb-dap.EXE"] {
        place.write(tool, "");
    }
    let c = start(&place, "a.c");
    let plan = Plan::new(c.clone(), around(&place, true), &known(), false).expect("a plan");
    let [build, run] = plan.steps.as_slice() else {
        panic!("{:?}", plan.steps);
    };
    assert_eq!(build.program, place.0.join("tools").join("clang.EXE"));
    let built = build.arguments[2].clone();
    assert!(built.ends_with(&path(&["", "a.exe"])), "{built}");
    assert_eq!(run.program, PathBuf::from(&built));
    assert!(Path::new(&built).parent().is_some_and(Path::is_dir));
    // A debugger gets the same program.
    let plan = Plan::new(c.clone(), around(&place, true), &known(), true).expect("a plan");
    assert_eq!(plan.steps.len(), 1);
    assert_eq!(
        plan.begin(None).1.get("program").as_text(),
        Some(built.as_str())
    );
    let plain = Plan::new(c, around(&place, false), &known(), false).expect("a plan");
    assert!(plain.steps[0].arguments[2].ends_with(&path(&["", "a"])));
    // Two files of one name do not build the same program.
    assert_ne!(
        number_of(Path::new("/a/x.c")),
        number_of(Path::new("/b/x.c"))
    );
}

#[test]
fn a_project_says_where_its_program_is() {
    let place = Place::new("plan-cargo");
    place.write("work/Cargo.toml", "[package]\nname = \"tides\"\n");
    place.write("work/src/main.rs", "");
    place.write("tools/cargo.EXE", "");
    place.write("tools/lldb-dap.CMD", "");
    let cargo = start(&place, "src/main.rs");
    let plan = Plan::new(cargo.clone(), around(&place, true), &known(), false).expect("a plan");
    // The sign before the arguments goes with them.
    assert_eq!(shown(&plan), ["cargo run --bin tides"]);
    let mut with = cargo.clone();
    with.arguments = vec!["-v".to_owned()];
    let plan = Plan::new(with, around(&place, true), &known(), false).expect("a plan");
    assert_eq!(shown(&plan), ["cargo run --bin tides -- -v"]);
    let plan = Plan::new(cargo, around(&place, true), &known(), true).expect("a plan");
    assert_eq!(shown(&plan), ["cargo build --bin tides"]);
    let find = plan.find.as_ref().expect("a command");
    assert_eq!(find.shown, "cargo build --bin tides --message-format=json");
    let (_, request) = plan.begin(Some("/work/target/debug/tides"));
    let program: PathBuf = Path::new("/work/target/debug/tides").components().collect();
    assert_eq!(
        request.get("program").as_text(),
        Some(&*program.to_string_lossy())
    );
}

#[test]
fn what_is_missing_is_said_with_what_brings_it() {
    let place = Place::new("plan-missing");
    for file in [
        "work/a.py",
        "work/a.js",
        "work/a.lua",
        "work/a.go",
        "work/a.rs",
        "work/a.cs",
    ] {
        place.write(file, "");
    }
    let missing = |file: &str| {
        let plan = Plan::new(start(&place, file), around(&place, true), &known(), true);
        plan.expect_err("something is missing")
    };
    assert_eq!(missing("a.lua"), Missing::Language);
    let debugger = |file: &str| match missing(file) {
        Missing::Debugger(name, source) => (name, source),
        other => panic!("no debugger is missing: {other:?}"),
    };
    let (name, source) = debugger("a.cs");
    assert_eq!((name.as_str(), source.install), ("netcoredbg", None));
    assert!(source.page.is_some_and(|page| page.starts_with("https://")));
    assert_eq!(source.place, Some(place.0.join("debuggers")));
    // Of the commands that install one the first counts whose program is there.
    let install = |tool: &str| {
        place.write(tool, "");
        let install = debugger("a.js").1.install.expect("a command");
        let folder = place.0.join("debuggers");
        assert!(install[install.len() - 1].contains(&*folder.to_string_lossy()));
        install[0].clone()
    };
    assert_eq!(install("tools/none.EXE"), "powershell");
    assert_eq!(install("tools/sh.EXE"), "sh");
    assert_eq!(install("tools/powershell.EXE"), "powershell");
    let (name, source) = debugger("a.go");
    assert_eq!(
        (name.as_str(), source.page, source.place),
        ("Delve", None, None)
    );
    assert_eq!(source.install.expect("a command")[..2], ["go", "install"]);
    // Node alone is not all of it.
    place.write("tools/node.EXE", "");
    assert!(matches!(missing("a.js"), Missing::Debugger { .. }));
    place.write("debuggers/js-debug/src/dapDebugServer.js", "");
    let script = start(&place, "a.js");
    let plan = Plan::new(script, around(&place, true), &known(), true).expect("a plan");
    // Over a pipe whose name nobody else knows.
    let Some(Address::Own(pipe)) = plan.address() else {
        panic!("no pipe: {:?}", plan.address());
    };
    let pipe = pipe.to_string_lossy();
    let (_, order) = plan.debugger.as_ref().expect("a debugger");
    assert_eq!(order.arguments[1..], [&*pipe]);
    let secret = pipe.strip_prefix(r"\\.\pipe\bracefly-").expect("a pipe");
    assert!(secret.len() == 32 && secret.chars().all(|sign| sign.is_ascii_hexdigit()));
    assert!(Path::new(&order.arguments[0]).is_file());
    // Without the language itself its debugger is not what is missing, and
    // neither is one that is there and lacks what runs it.
    assert_eq!(names_of(missing("a.py")), ["python"]);
    std::fs::remove_file(place.0.join("tools").join("node.EXE")).expect("it goes");
    assert_eq!(names_of(missing("a.js")), ["node"]);
}

#[test]
fn a_debugger_goes_along_with_a_script() {
    let place = Place::new("plan-script-debug");
    place.write("work/app/package.json", r#"{"scripts":{"dev":"vite"}}"#);
    place.write("work/app/src/a.js", "");
    place.write("tools/node.EXE", "");
    place.write("debuggers/js-debug/src/dapDebugServer.js", "");
    let path = place.0.join("work").join("app").join("src").join("a.js");
    let (file, others) = of_front(&path, Language::JavaScript, &place.0.join("work"));
    let (file, mut dev) = (file.expect("a start"), others[0].clone());
    dev.variables = vec![("PORT".to_owned(), "1".to_owned())];
    let plan = |start: &Start| Plan::new(start.clone(), around(&place, true), &known(), true);
    assert_eq!(names_of(plan(&dev).expect_err("no npm")), ["npm"]);
    place.write("tools/npm.CMD", "");
    let plan_of_dev = plan(&dev).expect("a plan");
    assert!(plan_of_dev.steps.is_empty());
    let (kind, request) = plan_of_dev.begin(None);
    assert_eq!(kind, Kind::Launch);
    let own = place.0.join("tools").join("npm.CMD");
    let text = |name: &str| request.get(name).as_text().map(PathBuf::from);
    assert_eq!(text("runtimeExecutable"), Some(own));
    assert_eq!(request.get("runtimeArgs").to_string(), r#"["run","dev"]"#);
    assert_eq!(request.get("env").to_string(), r#"{"PORT":"1"}"#);
    assert_eq!(text("program"), None);
    // The package is the project, and one around it as well.
    let app = place.0.join("work").join("app");
    assert_eq!(text("__workspaceFolder"), Some(app.clone()));
    let project = |start: &Start| {
        let (_, request) = plan(start).expect("a plan").begin(None);
        let project = request.get("__workspaceFolder").as_text();
        project.map(PathBuf::from)
    };
    assert_eq!(project(&file), Some(app.clone()));
    // The file itself is started by the debugger.
    let (_, request) = plan(&file).expect("a plan").begin(None);
    let program = request.get("program").as_text().map(PathBuf::from);
    assert_eq!(program, Some(path));
    assert_eq!(request.get("runtimeExecutable").as_text(), None);
    place.write("package.json", "{}");
    assert_eq!(project(&file), Some(app.clone()));
    place.write("work/package.json", "{}");
    assert_eq!(project(&file), Some(place.0.join("work")));
    // A file without any has only its own folder.
    for gone in ["work/package.json", "work/app/package.json"] {
        std::fs::remove_file(place.0.join(gone)).expect("it goes");
    }
    assert_eq!(project(&file), Some(app.join("src")));
    // What comes before the last command runs before it.
    let text = "[[run]]\nbuild = \"npm run clean\"\ncommand = [\"npm run build\", \"npm start\"]\narguments = \"-v\"\n";
    let (starts, _) = runs::read(text, &place.0.join("work")).expect("TOML");
    let plan = plan(&starts[0]).expect("a plan");
    assert_eq!(shown(&plan), ["npm run clean", "npm run build"]);
    let (_, request) = plan.begin(None);
    assert_eq!(request.get("runtimeArgs").to_string(), r#"["start","-v"]"#);
}

#[test]
fn what_a_debugger_builds_lies_outside_the_project() {
    let place = Place::new("plan-delve");
    place.write("work/go.mod", "module tides\n");
    place.write("work/main.go", "package main\n");
    place.write("tools/dlv.EXE", "");
    let start = start(&place, "main.go");
    let plan = Plan::new(start, around(&place, true), &known(), true).expect("a plan");
    assert!(plan.steps.is_empty());
    let (_, request) = plan.begin(None);
    let output = request.get("output").as_text().map(PathBuf::from);
    let output = output.expect("a path");
    assert!(output.ends_with("work"), "{output:?}");
    // In a test the folder for that lies beside the project, else among the temporary files.
    assert!(output.starts_with(place.0.join("bracefly-run")));
    assert!(output.parent().is_some_and(Path::is_dir));
}

#[test]
fn a_debugger_in_its_own_folder_is_there_for_every_python() {
    let place = Place::new("plan-own-debugger");
    place.write("work/tides.py", "");
    place.write("tools/python.EXE", "");
    let order = || {
        let script = start(&place, "tides.py");
        let plan = Plan::new(script, around(&place, true), &known(), true).expect("a plan");
        plan.debugger.expect("a debugger").1
    };
    // Without it the one that the user installed for this Python has to do.
    assert_eq!(order().arguments, ["-m", "debugpy.adapter"]);
    place.write("debuggers/debugpy/debugpy/adapter/__main__.py", "");
    let own = ["debuggers", "debugpy", "debugpy", "adapter"];
    let own = own
        .iter()
        .fold(place.0.clone(), |path, name| path.join(name));
    assert_eq!(order().arguments, [own.to_string_lossy()]);
    // Where nobody knows a folder for them, that one does not count.
    let script = start(&place, "tides.py");
    let without = Surroundings {
        debuggers: None,
        ..around(&place, true)
    };
    let plan = Plan::new(script, without, &known(), true).expect("a plan");
    let (_, order) = plan.debugger.as_ref().expect("a debugger");
    assert_eq!(order.arguments, ["-m", "debugpy.adapter"]);
    assert_eq!(plan.source().install, None);
}

#[test]
fn braces_in_a_command_of_the_user_mean_themselves() {
    let place = Place::new("plan-braces");
    place.write("tools/awk.EXE", "");
    let text = "[[run]]\ncommand = \"awk '{print} {TIDE}' {} {file}\"\n";
    let (starts, _) = runs::read(text, &place.0.join("work")).expect("TOML");
    let plan = Plan::new(starts[0].clone(), around(&place, true), &known(), false);
    let plan = plan.expect("a plan");
    // But a variable is one.
    assert_eq!(plan.steps[0].arguments, ["{print} high", "{}", "{file}"]);
    // A tool that is not there is missing all the same.
    let text = "[[run]]\ncommand = \"{c} -v\"\n";
    let (starts, _) = runs::read(text, &place.0.join("work")).expect("TOML");
    let plan = Plan::new(starts[0].clone(), around(&place, true), &known(), false);
    let missing = plan.expect_err("no compiler");
    assert_eq!(names_of(missing), ["clang", "gcc", "cc"]);
}

/// Anybody can have written the file, and the word would stand in itself without end.
#[test]
fn a_program_does_not_stand_in_itself() {
    let place = Place::new("plan-itself");
    place.write("tools/awk.EXE", "");
    for program in ["{program}", "x {program}", "{name} {program}"] {
        let text = format!(
            "[[run]]\nname = \"{{program}}\"\nprogram = \"{program}\"\ncommand = \"awk {{program}} {{name}}\"\n"
        );
        let (starts, _) = runs::read(&text, &place.0.join("work")).expect("TOML");
        for is_debugged in [false, true] {
            let around = around(&place, true);
            let plan = Plan::new(starts[0].clone(), around, &known(), is_debugged);
            if let Ok(plan) = plan {
                assert!(plan.steps.iter().all(|step| step.shown.len() < 200));
            }
        }
    }
}

#[test]
fn a_command_of_the_user_begins_in_its_folder() {
    let place = Place::new("plan-own");
    place.write("work/app/build/tide.EXE", "");
    let text =
        "[[run]]\ncommand = \"build/tide --fast\"\nfolder = \"app\"\n[[run]]\ncommand = \"none\"\n";
    let (starts, _) = runs::read(text, &place.0.join("work")).expect("TOML");
    let plan = Plan::new(starts[0].clone(), around(&place, true), &known(), false);
    let plan = plan.expect("a plan");
    assert!(plan.steps[0].program.ends_with("tide.EXE") && plan.steps[0].program.is_file());
    assert_eq!(shown(&plan), ["build/tide --fast"]);
    let missing = |start: &Start, is_debugged: bool| {
        let plan = Plan::new(start.clone(), around(&place, true), &known(), is_debugged);
        plan.err()
    };
    assert_eq!(
        missing(&starts[1], false).map(names_of),
        Some(vec!["none".to_owned()])
    );
    // A command without a program can only run.
    assert_eq!(missing(&starts[0], true), Some(Missing::Language));
}

#[test]
fn a_command_starts_what_the_one_before_it_builds() {
    let place = Place::new("plan-later");
    place.write("tools/make.EXE", "");
    let text = "[[run]]\nbuild = \"make\"\ncommand = \"build/tide --fast\"\n\
                [[run]]\ncommand = [\"make\", \"none\"]\n[[run]]\ncommand = \"build/none\"\n";
    let (starts, _) = runs::read(text, &place.0.join("work")).expect("TOML");
    let plan = |start: &Start| Plan::new(start.clone(), around(&place, true), &known(), false);
    let first = plan(&starts[0]).expect("a plan before the first build");
    assert_eq!(shown(&first), ["make", "build/tide --fast"]);
    let program = |index: usize| first.step(index).expect("a step").program;
    assert!(program(0).is_file() && !program(1).is_file());
    // Its ending counts once it is there.
    place.write("work/build/tide.EXE", "");
    assert!(program(1).is_file() && first.step(2).is_none());
    // A name without a folder is a program of the computer, and one without a step
    // before it is there or not.
    for (start, name) in [(&starts[1], "none"), (&starts[2], "build/none")] {
        assert_eq!(names_of(plan(start).expect_err("no program")), [name]);
    }
}

#[test]
fn a_debugger_is_talked_to_as_its_command_has_it() {
    let place = Place::new("plan-ports");
    place.write("tools/tide.EXE", "");
    let own = "name = \"Mine\"\nlanguages = [\"zig\"]\n\
               command = [\"mine\", \"first {socket}\", \"second {pipe}\", \"other --port {port}\"]\n\
               [launch]\nport = \"{port}\"\n";
    let (own, problems) = debuggers::read(own).expect("a debugger");
    assert_eq!(problems, []);
    let start = Start {
        name: "tide".to_owned(),
        folder: place.0.join("work"),
        language: "zig".to_owned(),
        program: Some("tide".to_owned()),
        ..Start::default()
    };
    let plan = |is_macos: bool| {
        let known = debuggers::all(std::slice::from_ref(&own));
        let around = Surroundings {
            is_macos,
            ..around(&place, true)
        };
        let plan = Plan::new(start.clone(), around, &known, true).expect("a plan");
        let (_, order) = plan.debugger.clone().expect("a debugger");
        (order.arguments, plan)
    };
    place.write("tools/other.EXE", "");
    for is_macos in [false, true] {
        assert!(matches!(plan(is_macos).1.address(), Some(Address::Port(_))));
    }
    // Each system has its own way that nobody else reaches.
    place.write("tools/first.EXE", "");
    place.write("tools/second.EXE", "");
    let (arguments, pipe) = plan(false);
    assert!(
        arguments[0].starts_with(r"\\.\pipe\bracefly-"),
        "{arguments:?}"
    );
    assert_eq!(
        pipe.address(),
        Some(Address::Own(arguments[0].clone().into()))
    );
    assert_ne!(plan(false).0, arguments);
    let (arguments, socket) = plan(true);
    let path = PathBuf::from(&arguments[0]);
    let folder = path.parent().expect("a folder");
    assert!(folder.is_dir() && folder.starts_with(std::env::temp_dir()));
    assert_eq!(socket.address(), Some(Address::Own(path.clone())));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = folder.metadata().expect("a folder").permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }
    drop(socket);
    assert!(!folder.exists());
    place.write("tools/mine.EXE", "");
    assert_eq!(plan(true).1.address(), None);
}

#[test]
fn the_answer_of_a_tool_names_the_program() {
    let cargo = "{\"reason\":\"compiler-artifact\",\"executable\":null}\n\
                 {\"reason\":\"compiler-artifact\",\"executable\":\"/t/debug/tides\"}\n\
                 {\"reason\":\"build-finished\",\"success\":true}\n";
    assert_eq!(found_in(cargo).as_deref(), Some("/t/debug/tides"));
    assert_eq!(
        found_in("Building...\r\n/w/bin/Tides.dll\r\n\r\n").as_deref(),
        Some("/w/bin/Tides.dll")
    );
    assert_eq!(found_in("{\"executable\":null}\n"), None);
    assert_eq!(found_in("\n"), None);
}

#[test]
fn every_language_that_runs_makes_a_plan_with_all_programs_there() {
    let place = Place::new("plan-all");
    let tools = [
        "python",
        "clang",
        "clang++",
        "dotnet",
        "dart",
        "go",
        "groovy",
        "java",
        "node",
        "kotlinc",
        "lua",
        "php",
        "pwsh",
        "Rscript",
        "ruby",
        "rustc",
        "swiftc",
        "git",
        "bin/bash",
        "cmd",
        "cscript",
        "elixir",
        "julia",
        "perl",
        "runhaskell",
        "scala",
        "zig",
    ];
    for tool in tools {
        place.write(&format!("tools/{tool}.EXE"), "");
    }
    for language in crate::lang::BUILT_IN {
        let definition = language.definition();
        let Some(extension) = definition
            .run
            .only
            .first()
            .or(definition.extensions.first())
        else {
            continue;
        };
        if definition.run.steps.is_empty() {
            continue;
        }
        let name = format!("work/{}/a.{extension}", definition.id);
        place.write(&name, "");
        let file = place.0.join(&name);
        assert_eq!(Language::detect(&file, ""), language);
        let start = Start::of_file(&file, language).expect("it runs");
        let plan = Plan::new(start, around(&place, true), &known(), false);
        let plan = plan.unwrap_or_else(|missing| panic!("{language:?}: {missing:?}"));
        let words = plan.steps.iter().flat_map(|order| &order.arguments);
        assert!(
            words.clone().all(|word| !word.contains(['{', '}'])),
            "{language:?}"
        );
    }
}

/// The wrapper of a project has another ending on Windows, and its folder is that of
/// the whole build.
#[test]
fn a_project_starts_by_its_wrapper() {
    let place = Place::new("plan-wrapper");
    place.write("work/settings.gradle", "include 'app'\n");
    place.write("work/app/build.gradle", "plugins { id 'application' }\n");
    place.write("work/app/App.java", "");
    place.write("work/gradlew", "#!/bin/sh\n");
    place.write("work/gradlew.CMD", "");
    let mut start = start(&place, "app/App.java");
    start.arguments = vec!["ham burg".to_owned(), "1".to_owned()];
    let plan = |has_endings: bool| {
        let around = around(&place, has_endings);
        Plan::new(start.clone(), around, &known(), false).expect("a plan")
    };
    let work = place.0.join("work");
    let windows = plan(true);
    assert_eq!(windows.steps[0].program, work.join("gradlew.CMD"));
    let arguments = [":app:run", "--args=\"ham burg\" 1"];
    assert_eq!(windows.steps[0].arguments, arguments);
    assert_eq!(windows.folder(), work);
    let line = "./gradlew :app:run '--args=\"ham burg\" 1'";
    assert_eq!(shown(&windows), [line]);
    // On the Mac the wrapper of an archive can have lost its mark as a program, which
    // the files of this test have not got either.
    let macos = plan(false);
    let wrapper = work.join("gradlew");
    if cfg!(unix) {
        assert_eq!(macos.steps[0].program, Path::new("/bin/sh"));
        assert_eq!(macos.steps[0].arguments[0], wrapper.to_string_lossy());
    } else {
        assert_eq!(macos.steps[0].program, wrapper);
    }
}

#[test]
fn a_program_of_the_settings_runs_unless_the_project_has_its_own() {
    let place = Place::new("plan-named");
    for file in [
        "work/tides.py",
        "work/a.js",
        "own/python.EXE",
        "tools/python.EXE",
    ] {
        place.write(file, "");
    }
    let own = place.0.join("own").join("python.EXE");
    let named = |name: &str, program: &Path| {
        let program = program.to_string_lossy().into_owned();
        let mut around = around(&place, true);
        around.environment = around.environment.with(vec![(name.to_owned(), program)]);
        around
    };
    let plan = |file: &str, around: Surroundings| {
        let plan = Plan::new(start(&place, file), around, &known(), false);
        plan.map(|plan| (plan.steps[0].program.clone(), shown(&plan).join(" ")))
    };
    let (program, told) = plan("tides.py", named("python", &own)).expect("a plan");
    assert_eq!(program, own);
    // It goes by its name, because nobody has another one of that.
    assert_eq!(told, "python tides.py");
    // One that is not there is no reason to take another one.
    let gone = place.0.join("gone").join("node");
    let missing = plan("a.js", named("node", &gone)).expect_err("no Node");
    let gone = gone.to_string_lossy().into_owned();
    assert_eq!(missing, Missing::Named("node".to_owned(), gone.clone()));
    let missing = plan("tides.py", named("python", Path::new(&gone))).expect_err("no Python");
    assert_eq!(missing, Missing::Named("python".to_owned(), gone));
    // What the project brings along goes first.
    place.write("work/.venv/Scripts/python.exe", "");
    let (program, _) = plan("tides.py", named("python", &own)).expect("a plan");
    assert!(program.starts_with(place.0.join("work")));
}

#[test]
fn a_look_for_a_debugger_makes_nothing() {
    let place = Place::new("plan-look");
    for file in ["work/a.go", "tools/dlv.EXE", "work/a.rb"] {
        place.write(file, "");
    }
    let look = |file: &str| Plan::debugger_for(start(&place, file), around(&place, true), &known());
    let (order, source) = look("a.go").expect("a debugger");
    assert!(order.program.ends_with("dlv.EXE"));
    assert_eq!(order.arguments[2], "127.0.0.1:0");
    assert_eq!(source.install.expect("a command")[0], "go");
    let Err(Missing::Debugger(name, _)) = look("a.rb") else {
        panic!("a debugger is missing");
    };
    assert_eq!(name, "rdbg");
    // A start makes the folder that Delve builds into, and a look does not.
    let file = place.0.join("work").join("a.go");
    let folder = place.0.join("bracefly-run");
    let folder = folder.join(format!("{:016x}", number_of(&file)));
    assert!(!folder.exists());
    let plan = Plan::new(start(&place, "a.go"), around(&place, true), &known(), true);
    assert!(plan.is_ok() && folder.is_dir());
}
