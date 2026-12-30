//! The debuggers that the editor knows, and those that the user adds. Each is
//! described by a TOML file: for which languages it is, how it is started, what
//! it has to be told, and how the user gets it. Those of the program are such
//! files too, in the folder `debuggers` beside this one.

use super::client::Kind;
use super::start::{Start, Words};
use crate::described::{self, Both, Field, System, commands, languages, text};
use crate::json::Json;
use crate::programs::command::{self, ARGUMENTS};
use crate::toml::{self, Problem, Table, Value};
use crate::ui;

/// The files of the program, in the order in which they are asked.
const BUILT_IN: [&str; 8] = [
    include_str!("debuggers/debugpy.toml"),
    include_str!("debuggers/js-debug.toml"),
    include_str!("debuggers/lldb-dap-windows.toml"),
    include_str!("debuggers/lldb-dap-macos.toml"),
    include_str!("debuggers/delve.toml"),
    include_str!("debuggers/netcoredbg.toml"),
    include_str!("debuggers/rdbg.toml"),
    include_str!("debuggers/dart.toml"),
];

/// A debugger.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Debugger {
    pub(crate) name: String,
    /// The words of the languages that it knows.
    pub(crate) languages: Vec<String>,
    /// The commands that start it: the first one counts whose program is there,
    /// and whose files, where it names some in the folder of the debuggers. One
    /// with `{socket}` or `{pipe}` is talked to over a socket of macOS or a
    /// named pipe of Windows, which only the user reaches, one with `{port}`
    /// over that port of this computer, and every other one over its pipes.
    pub(crate) commands: Vec<String>,
    /// Whether the program that is debugged runs in the command itself, which
    /// has the terminal then.
    pub(crate) has_terminal: bool,
    /// The commands that install it, of which the first one counts whose
    /// program is there, or else the page where it is.
    pub(crate) install: Vec<String>,
    pub(crate) page: Option<String>,
    /// The only system that it is for.
    system: Option<System>,
    /// What it is told at the start.
    request: (Kind, Table),
    /// What it is told in the place of that for a command that starts the
    /// program itself, such as a script of npm.
    script: Option<Table>,
}

impl Default for Debugger {
    fn default() -> Self {
        Self {
            name: String::new(),
            languages: Vec::new(),
            commands: Vec::new(),
            has_terminal: false,
            install: Vec::new(),
            page: None,
            system: None,
            request: (Kind::Launch, Table::new()),
            script: None,
        }
    }
}

const A_LINE: Both = (
    "a command, for example \"mine --port {port}\"",
    "ein Befehl, zum Beispiel \"mine --port {port}\"",
);
const A_TABLE: Both = ("a table", "eine Tabelle");

/// What a file can say, in the order of a new one.
static FIELDS: [Field<Debugger>; 10] = [
    Field {
        name: "name",
        about: ("Display name", "Anzeigename"),
        takes: ("a name", "ein Name"),
        example: "\"My Debugger\"",
        is_usual: true,
        set: |debugger, value| {
            let name = text(value);
            name.map(|name| debugger.name = name).is_some()
        },
    },
    Field {
        name: "languages",
        about: ("Supported languages", "Unterstützte Sprachen"),
        takes: (
            "a list of languages, for example [\"c\", \"rust\"]",
            "eine Liste von Sprachen, zum Beispiel [\"c\", \"rust\"]",
        ),
        example: "[\"c\"]",
        is_usual: true,
        set: |debugger, value| {
            let ids = languages(value);
            ids.map(|ids| debugger.languages = ids).is_some()
        },
    },
    Field {
        name: "command",
        about: (
            "Command that starts the debugger. With {pipe} (Windows) or {socket} (macOS) the \
             editor connects to a named pipe or socket that other users cannot access, with \
             {port} to a port. Otherwise it uses standard input and output. {debuggers} is the \
             folder of this file. In a list, the first command whose program and files are \
             found is used.",
            "Befehl zum Starten des Debuggers. Mit {pipe} (Windows) oder {socket} (macOS) \
             verbindet sich der Editor über eine Named Pipe oder einen Socket, auf die andere \
             Benutzer keinen Zugriff haben, mit {port} über einen Port. Sonst verwendet er \
             Standardeingabe und -ausgabe. {debuggers} ist der Ordner dieser Datei. Bei einer \
             Liste gilt der erste Befehl, dessen Programm und Dateien gefunden werden.",
        ),
        takes: A_LINE,
        example: "\"lldb-dap\"",
        is_usual: true,
        set: |debugger, value| {
            let lines = commands(value);
            lines.map(|lines| debugger.commands = lines).is_some()
        },
    },
    Field {
        name: "terminal",
        about: (
            "Whether the command runs the program itself and is therefore started in the terminal",
            "Ob der Befehl das Programm selbst ausführt und deshalb im Terminal gestartet wird",
        ),
        takes: ("true or false", "true oder false"),
        example: "false",
        is_usual: false,
        set: |debugger, value| {
            let is_on = value.as_bool();
            is_on.map(|is_on| debugger.has_terminal = is_on).is_some()
        },
    },
    Field {
        name: "install",
        about: (
            "Command that installs it. It is inserted into the terminal when the program is \
             missing. In a list, the first command whose program is found is used.",
            "Befehl zur Installation. Er wird ins Terminal eingefügt, wenn das Programm fehlt. \
             Bei einer Liste gilt der erste Befehl, dessen Programm gefunden wird.",
        ),
        takes: A_LINE,
        example: "\"mine install\"",
        is_usual: false,
        set: |debugger, value| {
            debugger.install = commands(value).unwrap_or_default();
            !debugger.install.is_empty()
        },
    },
    Field {
        name: "page",
        about: (
            "Or the address of its download page",
            "Oder die Adresse der Downloadseite",
        ),
        takes: ("an address", "eine Adresse"),
        example: "\"https://example.com\"",
        is_usual: false,
        set: |debugger, value| {
            debugger.page = text(value);
            debugger.page.is_some()
        },
    },
    Field {
        name: "system",
        about: System::ABOUT,
        takes: System::TAKES,
        example: System::EXAMPLE,
        is_usual: false,
        set: |debugger, value| {
            debugger.system = System::of(value);
            debugger.system.is_some()
        },
    },
    Field {
        name: "launch",
        about: ("", ""),
        takes: A_TABLE,
        example: "",
        is_usual: false,
        set: |debugger, value| debugger.is_told(Kind::Launch, value),
    },
    Field {
        name: "attach",
        about: ("", ""),
        takes: A_TABLE,
        example: "",
        is_usual: false,
        set: |debugger, value| debugger.is_told(Kind::Attach, value),
    },
    Field {
        name: "script",
        about: ("", ""),
        takes: A_TABLE,
        example: "",
        is_usual: false,
        set: |debugger, value| {
            debugger.script = value.as_table().cloned();
            debugger.script.is_some()
        },
    },
];

/// The tables among the fields, whose names are those of the debugger.
const TABLES: [&str; 3] = ["launch", "attach", "script"];

/// What the names in braces stand for in the parameters of a debugger.
pub(crate) struct Given<'a> {
    pub(crate) value: &'a dyn Fn(&str) -> Option<String>,
    pub(crate) arguments: &'a [String],
    pub(crate) variables: &'a [(String, String)],
    /// What a command gets that starts the program itself; `None` where the
    /// debugger starts it.
    pub(crate) words: Option<&'a [String]>,
}

impl Given<'_> {
    /// `value` for a debugger; `None` when it names something that there is
    /// not.
    fn json(&self, value: &Value) -> Option<Json> {
        Some(match value {
            Value::String(text) => match text.as_str() {
                ARGUMENTS => self.arguments.to_vec().into(),
                "{words}" => self.words.unwrap_or_default().to_vec().into(),
                // As a table, and as a list of `NAME=value`.
                "{environment}" => {
                    let field =
                        |(name, value): &(String, String)| (name.clone(), value.as_str().into());
                    Json::Object(self.variables.iter().map(field).collect())
                }
                "{variables}" => {
                    let line = |(name, value): &(String, String)| format!("{name}={value}");
                    self.variables.iter().map(line).collect::<Vec<_>>().into()
                }
                text => command::filled(text, self.value).ok()?.into(),
            },
            Value::Integer(number) => (*number).into(),
            Value::Float(number) => Json::Float(*number),
            Value::Boolean(is_on) => (*is_on).into(),
            Value::Array(values) => {
                Json::List(values.iter().filter_map(|value| self.json(value)).collect())
            }
            Value::Table(table) => {
                let field =
                    |(name, value): &(String, Value)| Some((name.clone(), self.json(value)?));
                Json::Object(table.iter().filter_map(field).collect())
            }
        })
    }
}

impl Debugger {
    fn is_told(&mut self, kind: Kind, value: &Value) -> bool {
        let table = value.as_table().cloned();
        table.map(|table| self.request = (kind, table)).is_some()
    }

    /// The commands that start it as their words, with their names in braces.
    pub(crate) fn commands(&self) -> impl Iterator<Item = Words> {
        self.commands.iter().map(|line| command::words(line))
    }

    /// The name of the program that it is, by which the settings can name another
    /// one; `None` for one that a program of the language runs, and for that of
    /// macOS, which only a tool of the system starts.
    pub(crate) fn program(&self) -> Option<String> {
        let words = self.commands().next()?;
        let is_run = words.iter().any(|word| word.contains("{debuggers}"));
        let program = words.into_iter().next()?;
        let is_own = !is_run && !program.contains('{') && program != "xcrun";
        is_own.then_some(program)
    }

    /// How it is told to begin.
    pub(crate) fn begin(&self, given: &Given<'_>) -> (Kind, Json) {
        let (kind, table) = &self.request;
        let (kind, table) = match &self.script {
            Some(table) if given.words.is_some() => (Kind::Launch, table),
            _ => (*kind, table),
        };
        let request = given.json(&Value::Table(table.clone()));
        (kind, request.unwrap_or_default())
    }

    /// Whether `name` in braces stands in what it is told.
    pub(crate) fn is_told_of(&self, name: &str) -> bool {
        fn has(value: &Value, name: &str) -> bool {
            match value {
                Value::String(text) => text.contains(name),
                Value::Array(values) => values.iter().any(|value| has(value, name)),
                Value::Table(table) => table.iter().any(|(_, value)| has(value, name)),
                _ => false,
            }
        }
        let tables = std::iter::once(&self.request.1).chain(&self.script);
        { tables }.any(|table| table.iter().any(|(_, value)| has(value, name)))
    }

    /// Whether it can stop what `start` starts: a program that it starts
    /// itself, or a command that starts one, if it goes along with those.
    pub(crate) fn can_start(&self, start: &Start) -> bool {
        let is_known = self.languages.contains(&start.language);
        is_known && (start.program.is_some() || self.script.is_some())
    }

    /// Whether it is for a system that `is_macos` or is Windows.
    pub(crate) fn is_for(&self, is_macos: bool) -> bool {
        self.system.is_none_or(|system| system.is_it(is_macos))
    }
}

/// Reads the file of a debugger: what `text` says of it, and the lines that do
/// not count.
///
/// # Errors
///
/// As [`toml::parse`].
pub(crate) fn read(text: &str) -> Result<(Debugger, Vec<Problem>), toml::Error> {
    let (table, entries) = toml::read(text)?;
    let mut debugger = Debugger::default();
    let mut problems = Vec::new();
    let mut in_table = false;
    for entry in entries {
        let name = entry.key.first().map(String::as_str).unwrap_or_default();
        if entry.is_header() {
            in_table = true;
        } else if in_table {
            continue;
        }
        let field = FIELDS.iter().find(|field| field.name == name);
        // The tables are written in lines of their own.
        let field = field.filter(|_| !entry.is_header() || TABLES.contains(&name));
        let found = field.zip(toml::get(&table, name));
        if !found.is_some_and(|(field, value)| (field.set)(&mut debugger, value)) {
            let name = entry.key.join(".");
            problems.push(described::problem(&FIELDS, entry.line, &name));
        }
    }
    Ok((debugger, problems))
}

/// All debuggers in the order in which they are asked: those of the user, which
/// are `own`, and those of the program.
pub(crate) fn all(own: &[Debugger]) -> Vec<Debugger> {
    let built_in = BUILT_IN.iter().filter_map(|text| Some(read(text).ok()?.0));
    own.iter().cloned().chain(built_in).collect()
}

/// The first of `debuggers` that is for `start`.
pub(crate) fn for_start<'a>(
    debuggers: &'a [Debugger],
    start: &Start,
    is_macos: bool,
) -> Option<&'a Debugger> {
    let is_it = |debugger: &&Debugger| debugger.is_for(is_macos) && debugger.can_start(start);
    debuggers.iter().find(is_it)
}

/// The text of a new file, with everything that it can say, in `language`.
pub(crate) fn new_file(language: ui::Language) -> String {
    let about = language.pick(
        "# Custom debugger that supports the Debug Adapter Protocol. This file is read at\n\
         # startup and whenever it changes. It takes precedence over the built-in\n\
         # debuggers.\n",
        "# Eigener Debugger, der das Debug Adapter Protocol unterstützt. Diese Datei wird\n\
         # beim Start und nach jeder Änderung eingelesen. Sie hat Vorrang vor den\n\
         # integrierten Debuggern.\n",
    );
    let mut text = about.into_owned();
    for field in FIELDS.iter().filter(|field| !TABLES.contains(&field.name)) {
        text.push_str(&field.written(language, None));
    }
    text.push_str(&language.pick(
        "\n\
         # Parameters of the launch request, as documented for the debugger. All available\n\
         # placeholders are listed here. Use [attach] instead of [launch] to attach to a\n\
         # running program.\n",
        "\n\
         # Parameter der Launch-Anfrage gemäß Dokumentation des Debuggers. Hier stehen alle\n\
         # verfügbaren Platzhalter. Mit [attach] statt [launch] wird an ein laufendes\n\
         # Programm angehängt.\n",
    ));
    text.push_str(
        "[launch]\n\
         program = \"{program}\"\n\
         args = \"{arguments}\"\n\
         cwd = \"{folder}\"\n\
         env = \"{environment}\"\n",
    );
    text.push_str(&language.pick(
        "\n\
         # The same for commands that start the program themselves, such as npm scripts, if\n\
         # the debugger supports them: {command} is the program of the command, {words} its\n\
         # arguments.\n",
        "\n\
         # Dasselbe für Befehle, die das Programm selbst starten, zum Beispiel npm-Skripts,\n\
         # sofern der Debugger sie unterstützt: {command} ist das Programm des Befehls,\n\
         # {words} sind seine Argumente.\n",
    ));
    text.push_str("# [script]\n");
    text
}

#[cfg(test)]
mod tests {
    use super::{BUILT_IN, Debugger, FIELDS, Given, all, for_start, new_file, read};
    use crate::debug::client::Kind;
    use crate::debug::start::Start;
    use crate::json::Json;
    use crate::lang::Language;
    use crate::ui;

    /// Something in `language` that a debugger starts, or that starts itself.
    fn start(language: &str, is_script: bool) -> Start {
        Start {
            language: language.to_owned(),
            program: (!is_script).then(|| "{file}".to_owned()),
            ..Start::default()
        }
    }

    /// The debugger of `known` for a program in `language`.
    fn for_language<'a>(
        known: &'a [Debugger],
        language: &str,
        is_macos: bool,
    ) -> Option<&'a Debugger> {
        for_start(known, &start(language, false), is_macos)
    }

    #[test]
    fn the_debuggers_of_the_program_are_right_and_know_their_languages() {
        for text in BUILT_IN {
            let (debugger, problems) = read(text).expect("TOML");
            assert_eq!(problems, [], "{text}");
            assert!(
                !debugger.name.is_empty() && !debugger.commands.is_empty(),
                "{text}"
            );
            assert!(
                debugger.install.is_empty() == debugger.page.is_some(),
                "{text}"
            );
            for id in &debugger.languages {
                let known = Language::from_id(id);
                assert!(known.is_some_and(|own| own.id() == id), "{id}");
            }
        }
        let known = all(&[]);
        for (language, windows, macos) in [
            ("python", "debugpy", "debugpy"),
            ("javascript", "js-debug", "js-debug"),
            ("typescript", "js-debug", "js-debug"),
            ("rust", "lldb-dap", "lldb-dap"),
            ("cpp", "lldb-dap", "lldb-dap"),
            ("swift", "lldb-dap", "lldb-dap"),
            ("go", "Delve", "Delve"),
            ("csharp", "netcoredbg", "netcoredbg"),
            ("ruby", "rdbg", "rdbg"),
            ("dart", "Dart", "Dart"),
        ] {
            let name = |is_macos: bool| {
                let found = for_language(&known, language, is_macos).expect("a debugger");
                found.name.clone()
            };
            assert_eq!(
                (name(false).as_str(), name(true).as_str()),
                (windows, macos)
            );
        }
        let of_c = |is_macos: bool| for_language(&known, "c", is_macos).expect("a debugger");
        assert_eq!(of_c(true).commands, ["xcrun lldb-dap"]);
        assert_eq!(of_c(false).commands[0], "lldb-dap");
        assert!(for_language(&known, "java", false).is_none());
        // With what starts the program itself only that of Node goes along.
        let script = |language: &str| {
            let found = for_start(&known, &start(language, true), false);
            found.map(|debugger| debugger.name.as_str())
        };
        assert_eq!(
            ["javascript", "typescript", "python", "go"].map(script),
            [Some("js-debug"), Some("js-debug"), None, None]
        );
    }

    #[test]
    fn what_a_debugger_is_told_has_the_values_of_the_start() {
        let text = "[launch]\nprogram = \"{program}\"\nargs = \"{arguments}\"\nenv = \"{environment}\"\n\
                    list = \"{variables}\"\nport = 5\nratio = 0.5\nall = [true, \"{found}\", \"x{folder}\"]\n\
                    gone = \"{none}\"\ndeep = { a = \"{folder}\" }\n";
        let (debugger, problems) = read(text).expect("TOML");
        assert_eq!(problems, []);
        let value = |name: &str| match name {
            "program" => Some("/work/a.py".to_owned()),
            "folder" => Some("/work".to_owned()),
            _ => None,
        };
        let given = Given {
            value: &value,
            arguments: &["a b".to_owned()],
            variables: &[("A".to_owned(), "1".to_owned())],
            words: None,
        };
        let (kind, request) = debugger.begin(&given);
        assert_eq!(kind, Kind::Launch);
        let expected = r#"{"program":"/work/a.py","args":["a b"],"env":{"A":"1"},"list":["A=1"],"port":5,"ratio":0.5,"all":[true,"x/work"],"deep":{"a":"/work"}}"#;
        assert_eq!(request.to_string(), expected);
        for name in ["{none}", "{found}", "{folder}"] {
            assert!(debugger.is_told_of(name), "{name}");
        }
        assert!(!debugger.is_told_of("{built}"));
        let (debugger, _) = read("[attach]\nlocalfs = true\n").expect("TOML");
        let (kind, request) = debugger.begin(&given);
        assert_eq!(
            (kind, request),
            (Kind::Attach, Json::object([("localfs", true.into())]))
        );
        // For a command that starts the program itself there are other words, if
        // the debugger has any.
        let words = ["run".to_owned(), "dev".to_owned()];
        let with = Given {
            words: Some(&words),
            ..given
        };
        assert_eq!(debugger.begin(&with).0, Kind::Attach);
        let text = "[attach]\nlocalfs = true\n[script]\nwith = \"{words}\"\nin = \"{folder}\"\n";
        let (debugger, problems) = read(text).expect("TOML");
        assert_eq!(problems, []);
        assert!(debugger.is_told_of("{words}"));
        let (kind, request) = debugger.begin(&with);
        assert_eq!(kind, Kind::Launch);
        assert_eq!(
            request.to_string(),
            r#"{"with":["run","dev"],"in":"/work"}"#
        );
    }

    #[test]
    fn a_debugger_of_the_user_comes_first_and_says_what_is_wrong() {
        let own = "name = \"Mine\"\nlanguages = [\"C++\", \"zig\"]\ncommand = [\"mine\", \"other {port}\"]\n";
        let (own, problems) = read(own).expect("TOML");
        assert_eq!(problems, []);
        assert_eq!(own.languages, ["cpp", "zig"]);
        let known = all(std::slice::from_ref(&own));
        assert_eq!(for_language(&known, "cpp", false), Some(&own));
        assert_eq!(for_language(&known, "zig", false), Some(&own));
        let wrong = "name = 1\nlanguages = \"c\"\ncommand = []\nsystem = \"linux\"\nother = 1\n\
                     launch = 1\nterminal = \"yes\"\n[else]\nx = 1\n[launch]\nany = 1\n";
        assert!(read(wrong).is_err(), "launch is there twice");
        let wrong = wrong.replace("launch = 1\n", "");
        let (debugger, problems) = read(&wrong).expect("TOML");
        let lines: Vec<usize> = problems.iter().map(|problem| problem.line).collect();
        assert_eq!(lines, [1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(debugger.request.1.len(), 1);
        let german = problems[4].text(ui::Language::German);
        assert_eq!(german, "Unbekanntes Feld: other.");
    }

    #[test]
    fn a_new_file_is_right_and_shows_every_field() {
        for language in [ui::Language::English, ui::Language::SwissGerman] {
            let text = new_file(language);
            let (debugger, problems) = read(&text).expect("TOML");
            assert_eq!(problems, []);
            assert_eq!(debugger.name, "My Debugger");
            assert_ne!(debugger, Debugger::default());
            // With every comment sign in front of a value gone.
            let named = |line: &str| {
                let value = line.strip_prefix("# ")?;
                let name = value.split_once(" = ")?.0;
                FIELDS
                    .iter()
                    .any(|field| field.name == name)
                    .then(|| value.to_owned())
            };
            let whole = text
                .lines()
                .map(|line| named(line).unwrap_or(line.to_owned()));
            let whole = whole.collect::<Vec<_>>().join("\n");
            let (debugger, problems) = read(&whole).expect("TOML");
            assert_eq!(problems, []);
            assert!(debugger.page.is_some() && debugger.system.is_some());
            assert!(!text.contains('\u{DF}') || language != ui::Language::SwissGerman);
        }
    }

    #[test]
    fn the_settings_name_another_one_only_for_a_program_of_its_own() {
        let own = |debugger: &Debugger| (debugger.name.clone(), debugger.program());
        let known: Vec<_> = all(&[]).iter().map(own).collect();
        let named = |name: &str, program: Option<&str>| {
            let program = program.map(str::to_owned);
            (name.to_owned(), program)
        };
        assert_eq!(
            known,
            [
                // Python runs the one and Node the other.
                named("debugpy", None),
                named("js-debug", None),
                named("lldb-dap", Some("lldb-dap")),
                // That of macOS is started by a tool that knows where it is.
                named("lldb-dap", None),
                named("Delve", Some("dlv")),
                named("netcoredbg", Some("netcoredbg")),
                named("rdbg", Some("rdbg")),
                named("Dart", Some("dart")),
            ]
        );
        // One of the user that a module of Python is.
        let text = "name = \"M\"\nlanguages = [\"python\"]\ncommand = \"{python} -m mine\"\n";
        let (module, _) = read(text).expect("TOML");
        assert_eq!(module.program(), None);
    }
}
