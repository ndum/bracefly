use std::cell::LazyCell;
use std::path::PathBuf;

use super::{By, Choice, Foreign, Known, Order, Subject, choose};
use crate::formatting::tools::{self, Tool};
use crate::indentation::Level;
use crate::programs::Environment;
use crate::testing::Place;

/// A folder with a project in `work` and the programs of the computer in
/// `tools`.
struct Computer {
    place: Place,
    own: Vec<Tool>,
    environment: Environment,
    is_macos: bool,
}

impl Computer {
    fn new(name: &str) -> Self {
        let place = Place::new(name);
        let environment = Environment {
            path: vec![place.0.join("tools")],
            endings: [".exe", ".cmd"].map(str::to_owned).to_vec(),
            ..Environment::default()
        };
        Self {
            place,
            own: Vec::new(),
            environment,
            is_macos: false,
        }
    }

    fn with(self, files: &[&str]) -> Self {
        for file in files {
            self.place.write(file, "");
        }
        self
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.place.0.join(relative).components().collect()
    }

    /// What formats the file `file` of the project, which is in `language`.
    fn choice(&self, file: &str, language: &'static str) -> Choice {
        self.choice_with(file, language, Level::Spaces(4))
    }

    fn choice_with(&self, file: &str, language: &'static str, level: Level) -> Choice {
        let subject = Subject {
            language,
            is_prose: language == "markdown",
            file: match file.strip_prefix("../") {
                Some(beside) => self.path(beside),
                None => self.path("work").join(file).components().collect(),
            },
            level,
            root: self.path("work"),
        };
        let environment = self.environment.clone();
        let known = Known {
            own: self.own.clone(),
            built_in: tools::built_in(),
            environment: LazyCell::new(Box::new(move || environment)),
            is_macos: self.is_macos,
        };
        choose(&subject, &known)
    }

    fn order(&self, file: &str, language: &'static str) -> Order {
        match self.choice(file, language) {
            Choice::Tool(order) => order,
            other => panic!("no tool: {other:?}"),
        }
    }
}

/// The tool that is missing, and what installs it.
fn missing(choice: Choice) -> (String, Option<String>) {
    match choice {
        Choice::Missing(name, source) => (name, source.install.map(|words| words.join(" "))),
        other => panic!("not missing: {other:?}"),
    }
}

#[test]
fn a_tool_of_the_computer_gets_the_file_and_its_indentation() {
    let computer = Computer::new("choice").with(&["tools/prettier.cmd", "work/src/a.ts"]);
    let order = computer.order("src/a.ts", "typescript");
    assert_eq!(order.program, computer.path("tools/prettier.cmd"));
    let file = computer
        .path("work/src/a.ts")
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        order.arguments,
        ["--stdin-filepath", file.as_str(), "--tab-width", "4"]
    );
    assert_eq!(
        (order.foreign, order.folder),
        (None, computer.path("work/src"))
    );
    // Nothing of the project runs by a side way.
    let variable = |name: &str| {
        let mut all = order.variables.iter().rev();
        all.find(|(own, _)| own == name)
            .and_then(|(_, value)| value.clone())
    };
    assert_eq!(
        variable("NoDefaultCurrentDirectoryInExePath").as_deref(),
        Some("1")
    );
    assert_eq!(variable("PYTHONSAFEPATH").as_deref(), Some("1"));
    let tabs = computer.choice_with("src/a.ts", "typescript", Level::Tab(8));
    let Choice::Tool(tabs) = tabs else {
        panic!("no tool")
    };
    assert_eq!(tabs.arguments[2..], ["--use-tabs", "--tab-width", "8"]);
    // In prose a level means something else.
    assert_eq!(computer.order("README.md", "markdown").arguments.len(), 2);
}

#[test]
fn the_tool_of_the_project_comes_before_that_of_the_computer() {
    let computer = Computer::new("choice-brought").with(&[
        "tools/prettier.cmd",
        "tools/ruff.exe",
        "work/node_modules/.bin/prettier.cmd",
        "work/.venv/Scripts/black.exe",
    ]);
    let order = computer.order("src/deep/a.css", "css");
    let own = computer.path("work/node_modules/.bin/prettier.cmd");
    assert_eq!(order.program, own);
    assert_eq!(
        order.foreign,
        Some(Foreign {
            folder: computer.path("work"),
            path: own,
            by: By::Tool,
        })
    );
    // Also where the computer has the one that is asked first.
    assert_eq!(computer.order("a.py", "python").name, "Black");
    assert_eq!(computer.order("../other/a.py", "python").name, "Ruff");
    // One of a project around the folder of the window belongs to that.
    let around = Computer::new("choice-around").with(&["node_modules/.bin/prettier.cmd"]);
    let order = around.order("a.css", "css");
    let foreign = order.foreign.expect("of a project");
    assert_eq!(
        foreign.folder,
        around.place.0.components().collect::<PathBuf>()
    );
}

#[test]
fn a_project_says_by_its_files_which_tool_it_uses() {
    let computer = Computer::new("choice-marked").with(&[
        "tools/prettier.cmd",
        "tools/biome.cmd",
        "tools/ruff.exe",
        "tools/black.exe",
        "work/web/biome.json",
        "work/web/src/a.ts",
        "work/old/.prettierrc.toml",
    ]);
    computer.place.write(
        "work/pyproject.toml",
        "[project]\n[tool.black]\nline-length = 100\n",
    );
    let order = computer.order("web/src/a.ts", "typescript");
    assert_eq!((order.name.as_str(), order.arguments.len()), ("Biome", 2));
    // It runs where its file lies, and is not told of an indentation.
    assert_eq!(order.folder, computer.path("work/web"));
    assert_eq!(computer.order("old/a.ts", "typescript").arguments.len(), 2);
    // Without such a file Biome is none.
    assert_eq!(computer.order("a.ts", "typescript").name, "Prettier");
    assert_eq!(computer.order("a.py", "python").name, "Black");
    assert_eq!(computer.order("../a.py", "python").name, "Ruff");
    // One that a project uses and that is not there is missing, whatever else
    // the computer has.
    computer.place.write("work/sub/ruff.toml", "[format]\n");
    std::fs::remove_file(computer.path("tools/ruff.exe")).expect("gone");
    assert_eq!(computer.order("sub/a.py", "python").name, "Black");
    std::fs::remove_file(computer.path("tools/black.exe")).expect("gone");
    assert_eq!(missing(computer.choice("sub/a.py", "python")).0, "Ruff");
    std::fs::remove_file(computer.path("work/sub/ruff.toml")).expect("gone");
    assert_eq!(missing(computer.choice("a.py", "python")).0, "Black");
}

#[test]
fn a_configuration_that_can_be_a_program_is_asked_about() {
    let computer =
        Computer::new("choice-program").with(&["tools/prettier.cmd", "tools/rustfmt.exe"]);
    assert_eq!(computer.order("a.ts", "typescript").foreign, None);
    computer
        .place
        .write("work/package.json", "{ \"prettier\": \"@company/config\" }");
    let foreign = computer
        .order("src/a.ts", "typescript")
        .foreign
        .expect("a program");
    assert_eq!(foreign.path, computer.path("work/package.json"));
    assert_eq!(
        (foreign.folder, foreign.by),
        (computer.path("work"), By::Programs)
    );
    // The version of Rust is no program, and a folder with one is.
    computer.place.write(
        "work/rust-toolchain.toml",
        "[toolchain]\nchannel = \"1.80\"\n",
    );
    assert_eq!(computer.order("a.rs", "rust").foreign, None);
    computer.place.write(
        "work/rust-toolchain.toml",
        "[toolchain]\npath = \"./here\"\n",
    );
    assert!(computer.order("a.rs", "rust").foreign.is_some());
}

/// The tool reads each of these as its configuration, and the first look for its name
/// would miss them.
#[test]
fn a_configuration_does_not_hide_that_it_can_be_a_program() {
    let tools = [
        "tools/prettier.cmd",
        "tools/rustfmt.exe",
        "tools/sqlfluff.exe",
    ];
    let long = format!("{}{{ \"prettier\": \"x\" }}", " ".repeat(1 << 20));
    for (index, (name, text, file, language)) in [
        (".PRETTIERRC", "plugins: [./x.js]", "a.ts", "typescript"),
        ("Prettier.Config.mjs", "", "a.ts", "typescript"),
        (
            "package.json",
            "{ \"pr\\u0065ttier\": \"x\" }",
            "a.ts",
            "typescript",
        ),
        ("package.json", &long, "a.ts", "typescript"),
        ("package.yaml", "\"pre\\x74tier\": x", "a.ts", "typescript"),
        (
            "rust-toolchain.toml",
            "[toolchain]\n\"p\\u0061th\" = \"x\"",
            "a.rs",
            "rust",
        ),
        ("rust-toolchain", "/work/x", "a.rs", "rust"),
        ("rust-toolchain", "C:\\work", "a.rs", "rust"),
        ("rust-toolchain", "\\\\server\\share", "a.rs", "rust"),
        ("pyproject.toml", "[ tool . sqlfluff ]", "a.sql", "sql"),
        ("pyproject.toml", "tool.sqlfluff.core.x = 1", "a.sql", "sql"),
        (
            "pyproject.toml",
            "[tool.\"\\U00000073qlfluff\"]",
            "a.sql",
            "sql",
        ),
        ("Setup.CFG", "[sqlfluff:templater:jinja]", "a.sql", "sql"),
    ]
    .into_iter()
    .enumerate()
    {
        let computer = Computer::new(&format!("choice-hidden-{index}")).with(&tools);
        assert_eq!(computer.order(file, language).foreign, None, "{name}");
        computer.place.write(&format!("work/{name}"), text);
        let foreign = computer.order(file, language).foreign;
        assert!(
            foreign.is_some_and(|foreign| foreign.by == By::Programs),
            "{name}: {text:.40}"
        );
    }
    // What says nothing of the tool asks for nothing.
    let computer = Computer::new("choice-plain").with(&tools);
    computer
        .place
        .write("work/package.json", "{ \"name\": \"x\" }");
    computer
        .place
        .write("work/rust-toolchain", "nightly-2026-12-01");
    computer.place.write("work/pyproject.toml", "[tool.black]");
    for (file, language) in [("a.ts", "typescript"), ("a.rs", "rust"), ("a.sql", "sql")] {
        assert_eq!(computer.order(file, language).foreign, None, "{file}");
    }
    // A comment in the text itself can name programs for SQLFluff.
    let arguments = computer.order("a.sql", "sql").arguments;
    assert_eq!(
        arguments[3..],
        ["--dialect", "ansi", "--library-path", "none", "-"]
    );
}

#[test]
fn a_project_can_keep_its_configurations_in_a_folder() {
    let computer = Computer::new("choice-folder").with(&[
        "tools/rubocop.cmd",
        "work/.config/rubocop/config.yml",
        "work/old/.rubocop",
    ]);
    let order = computer.order("lib/a.rb", "ruby");
    let of = |foreign: Option<Foreign>| foreign.map(|foreign| (foreign.folder, foreign.path));
    let work = computer.path("work");
    // It runs in the folder of the project, as from the command line.
    assert_eq!(order.folder, work);
    let configuration = computer.path("work/.config/rubocop/config.yml");
    assert_eq!(of(order.foreign), Some((work.clone(), configuration)));
    // RuboCop reads its options from a file, too, and they can name programs.
    let order = computer.order("old/a.rb", "ruby");
    assert_eq!(order.folder, computer.path("work/old"));
    let options = computer.path("work/old/.rubocop");
    assert_eq!(of(order.foreign), Some((work, options)));
}

#[test]
fn json_needs_no_tool() {
    let computer = Computer::new("choice-json").with(&["tools/prettier.cmd"]);
    assert_eq!(computer.choice("a.json", "json"), Choice::Itself);
    computer.place.write("work/biome.json", "{}");
    // That of the project is not there.
    assert_eq!(computer.choice("a.json", "jsonc"), Choice::Itself);
    computer.place.write("work/.prettierrc", "{}");
    assert_eq!(computer.order("a.json", "json").name, "Prettier");
    let brought = Computer::new("choice-json-own").with(&["work/node_modules/.bin/prettier.cmd"]);
    assert_eq!(brought.order("a.json", "json").name, "Prettier");
}

#[test]
fn what_is_missing_says_how_it_is_installed() {
    let computer = Computer::new("choice-missing").with(&["tools/pipx.exe"]);
    let ruff = missing(computer.choice("a.py", "python"));
    assert_eq!(
        ruff,
        ("Ruff".to_owned(), Some("pipx install ruff".to_owned()))
    );
    // Without any of the programs the first command is offered.
    let (name, install) = missing(computer.choice("a.sh", "shell"));
    assert_eq!(name, "shfmt");
    assert_eq!(install.as_deref(), Some("winget install --id mvdan.shfmt"));
    let Choice::Missing(_, gofmt) = computer.choice("a.go", "go") else {
        panic!("gofmt is missing");
    };
    assert!(gofmt.install.is_none() && gofmt.page.is_some());
    assert_eq!(computer.choice("Makefile", "makefile"), Choice::Nothing);
}

#[test]
fn a_tool_of_the_user_comes_first_whatever_the_project_has() {
    let mut computer = Computer::new("choice-own").with(&[
        "tools/mine.exe",
        "work/node_modules/.bin/prettier.cmd",
        "work/mine.toml",
        "work/src/a.css",
    ]);
    let text = "name = \"Mine\"\nlanguages = [\"css\", \"makefile\"]\n\
                command = [\"other {none}\", \"mine -x {USER_WORD} -\"]\nfiles = [\"mine.toml\"]\n\
                spaces = \"--wide\"\n";
    let (mine, problems) = tools::read(text).expect("TOML");
    assert_eq!(problems, []);
    computer.own = vec![mine];
    computer.environment.variables = vec![("user_word".to_owned(), "a b".to_owned())];
    let order = computer.order("src/a.css", "css");
    assert_eq!(
        (order.name.as_str(), &*order.arguments),
        ("Mine", &["-x", "a b", "-"].map(str::to_owned)[..])
    );
    assert_eq!((order.folder, order.foreign), (computer.path("work"), None));
    // What a command gets besides stands before the sign for the input.
    std::fs::remove_file(computer.path("work/mine.toml")).expect("gone");
    assert_eq!(
        computer.order("Makefile", "makefile").arguments,
        ["-x", "a b", "--wide", "-"]
    );
    std::fs::remove_file(computer.path("tools/mine.exe")).expect("gone");
    assert_eq!(
        missing(computer.choice("a.css", "css")),
        ("Mine".to_owned(), None)
    );
}

#[test]
fn rustfmt_learns_the_edition_of_the_package() {
    let computer = Computer::new("choice-edition").with(&["tools/rustfmt.exe"]);
    let edition = |file: &str| computer.order(file, "rust").arguments[1].clone();
    assert_eq!(edition("a.rs"), "2024");
    computer.place.write(
        "work/Cargo.toml",
        "[workspace.package]\nedition = \"2021\"\n[package]\nname = \"x\"\n",
    );
    assert_eq!(edition("src/a.rs"), "2015");
    computer.place.write(
        "work/one/Cargo.toml",
        "[package]\nedition.workspace = true\n",
    );
    assert_eq!(edition("one/src/a.rs"), "2021");
    computer
        .place
        .write("work/one/Cargo.toml", "[package]\nedition = \"2018\"\n");
    assert_eq!(edition("one/src/a.rs"), "2018");
}

#[test]
fn a_tool_can_be_for_one_system_alone() {
    let mut computer = Computer::new("choice-system").with(&["tools/mine.exe"]);
    let mine = |system: &str| -> Tool {
        let text = format!(
            "name = \"Mine\"\nlanguages = [\"ini\"]\ncommand = \"mine\"\nsystem = \"{system}\"\n"
        );
        tools::read(&text).expect("TOML").0
    };
    computer.own = vec![mine("macos")];
    assert_eq!(computer.choice("a.ini", "ini"), Choice::Nothing);
    computer.is_macos = true;
    assert_eq!(computer.order("a.ini", "ini").name, "Mine");
    computer.own = vec![mine("windows")];
    assert_eq!(computer.choice("a.ini", "ini"), Choice::Nothing);
}

/// The settings of many tools can take others over, by a path that can lead anywhere.
/// Windows signs in at another computer as soon as somebody asks for a file there.
#[test]
#[cfg(windows)]
fn a_configuration_that_names_another_computer_is_asked_about() {
    let tools = [
        "tools/ruff.exe",
        "tools/biome.cmd",
        "tools/dart.exe",
        "tools/clang-format.exe",
    ];
    let long = "# ".repeat(1 << 20);
    for (index, (name, text, file, language)) in [
        (
            "ruff.toml",
            "extend = \"//evil/share/ruff.toml\"",
            "a.py",
            "python",
        ),
        (
            "pyproject.toml",
            "[tool.ruff]\nextend = '\\\\evil\\a\\b'",
            "a.py",
            "python",
        ),
        ("ruff.toml", &long, "a.py", "python"),
        (
            "biome.jsonc",
            "{ \"extends\": \"\\u002f/evil/a/b\" }",
            "a.ts",
            "typescript",
        ),
        (
            "analysis_options.yaml",
            "include: file://evil/a/b.yaml",
            "a.dart",
            "dart",
        ),
        (
            "_clang-format",
            "BasedOnStyle: InheritParentConfig=//evil/a",
            "a.c",
            "c",
        ),
        // What another file says in turn nobody has looked at, and some ways to write it hide
        // what it says.
        ("ruff.toml", "\"extend\" = 'base.toml'", "a.py", "python"),
        (
            "ruff.toml",
            "cache-dir = \"\"\"/\\\n/evil/a/b\"\"\"",
            "a.py",
            "python",
        ),
        (
            "ruff.toml",
            "cache-dir = '${A:-/}/evil/a'",
            "a.py",
            "python",
        ),
        (
            "biome.jsonc",
            "{ \"extends\" : [\"./b.json\"] }",
            "a.ts",
            "typescript",
        ),
        (
            "analysis_options.yaml",
            "include:\n  - package:lints/a.yaml\n  - ../a.yaml",
            "a.dart",
            "dart",
        ),
        (
            ".dart_tool/package_config.json",
            "{\"packages\":[{\"name\":\"a\",\"rootUri\":\"file://evil/a/b\"}]}",
            "a.dart",
            "dart",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let computer = Computer::new(&format!("choice-away-{index}")).with(&tools);
        if name != "biome.jsonc" {
            assert_eq!(computer.order(file, language).foreign, None, "{name}");
        }
        computer.place.write(&format!("work/{name}"), text);
        let foreign = computer
            .order(file, language)
            .foreign
            .expect("it is asked about");
        assert_eq!(
            (foreign.by, foreign.path),
            (By::Paths, computer.path(&format!("work/{name}")))
        );
    }
    let computer = Computer::new("choice-near").with(&tools);
    computer.place.write(
        "work/ruff.toml",
        "line-length = 90\n[lint]\nextend-select = [\"E\"]\n",
    );
    computer.place.write(
        "work/.dart_tool/package_config.json",
        "{\"packages\":[{\"name\":\"a\",\"rootUri\":\"file:///C:/pub/a\"}]}",
    );
    computer
        .place
        .write("work/biome.jsonc", "// https://biomejs.dev\n{}");
    computer.place.write(
        "work/analysis_options.yaml",
        "include: package:lints/a.yaml",
    );
    computer
        .place
        .write("work/.clang-format", "BasedOnStyle: LLVM");
    for (file, language) in [
        ("a.py", "python"),
        ("a.ts", "typescript"),
        ("a.dart", "dart"),
        ("a.c", "c"),
    ] {
        assert_eq!(computer.order(file, language).foreign, None, "{file}");
    }
    // The file itself can be a link to one, and so can a folder on the way.
    let place = &computer.place;
    place.write("home/analysis_options.yaml", "");
    std::fs::remove_file(place.join("work/analysis_options.yaml")).expect("it goes");
    if place.link_away("work/analysis_options.yaml", "home/analysis_options.yaml") {
        let foreign = computer.order("a.dart", "dart").foreign;
        assert!(foreign.is_some_and(|foreign| foreign.by == By::Paths));
    }
}

/// A name with a folder in it does not lead through a link to another computer. This one
/// leads back to the test.
#[test]
#[cfg(windows)]
fn no_configuration_is_looked_for_behind_a_link_to_another_computer() {
    let computer = Computer::new("choice-behind").with(&["tools/rubocop.cmd"]);
    let place = &computer.place;
    place.write("home/rubocop/config.yml", "");
    if !place.link_away("work/.config", "home") {
        return;
    }
    let order = computer.order("a.rb", "ruby");
    // It says of no project that this uses the tool, but the tool would go there.
    assert_eq!(order.folder, computer.path("work"));
    let foreign = order.foreign.expect("it is asked about");
    assert_eq!(foreign.by, By::Programs);
}
