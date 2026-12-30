//! The tools for formatting that the editor knows, and those that the user
//! adds. Each is described by a TOML file: for which languages it is, how it is
//! started, which files say that a project uses it, and how the user gets it.
//! Those of the program are such files too, in the folder `tools` beside this
//! one.

use crate::described::{self, Both, Field, System, commands, languages, text, texts};
use crate::programs::command;
use crate::toml::{self, Problem, Value};
use crate::ui;

/// The files of the program, in the order in which they are asked.
const BUILT_IN: [&str; 20] = [
    include_str!("tools/rustfmt.toml"),
    include_str!("tools/gofmt.toml"),
    include_str!("tools/biome.toml"),
    include_str!("tools/prettier.toml"),
    include_str!("tools/ruff.toml"),
    include_str!("tools/black.toml"),
    include_str!("tools/google-java-format.toml"),
    include_str!("tools/clang-format.toml"),
    include_str!("tools/swift-format.toml"),
    include_str!("tools/csharpier.toml"),
    include_str!("tools/ktfmt.toml"),
    include_str!("tools/shfmt.toml"),
    include_str!("tools/stylua.toml"),
    include_str!("tools/taplo.toml"),
    include_str!("tools/terraform.toml"),
    include_str!("tools/php-cs-fixer.toml"),
    include_str!("tools/rubocop.toml"),
    include_str!("tools/sqlfluff.toml"),
    include_str!("tools/air.toml"),
    include_str!("tools/dart.toml"),
];

/// A tool that takes a text on its standard input and gives it back formatted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tool {
    pub(crate) name: String,
    /// The words of the languages that it formats.
    pub(crate) languages: Vec<String>,
    /// The commands that start it, of which the first one counts whose program
    /// is there: in the project first, then on the computer.
    pub(crate) commands: Vec<String>,
    /// The files of a project that uses it, as [`Pattern`]s, and whether it is
    /// only for those projects.
    pub(crate) files: Vec<Pattern>,
    pub(crate) is_only_with_files: bool,
    /// The files of a project that can be programs or name some.
    pub(crate) programs: Vec<Pattern>,
    /// What the command gets besides in a project without one of its files, for
    /// a text that is indented with spaces and for one with tabs.
    pub(crate) spaces: Vec<Extra>,
    pub(crate) tabs: Vec<Extra>,
    /// The numbers besides zero with which it ends when all went well.
    pub(crate) codes: Vec<i32>,
    /// The commands that install it, of which the first one counts whose
    /// program is there, or else the page where it is.
    pub(crate) install: Vec<String>,
    pub(crate) page: Option<String>,
    /// The only system that it is for.
    pub(crate) system: Option<System>,
}

impl Tool {
    /// The name of its program, by which the settings can name another one.
    pub(crate) fn program(&self) -> Option<String> {
        let words = command::words(self.commands.first()?);
        words.into_iter().next()
    }
}

/// `name` in one spelling for all that are one name for a file system: without regard to
/// the case, and without the signs that some drives of macOS leave out.
fn folded(name: &str) -> String {
    let is_seen = |sign: &char| !matches!(sign, '\u{200C}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{206A}'..='\u{206F}' | '\u{FEFF}');
    let seen: String = name.chars().filter(is_seen).collect();
    seen.to_uppercase().to_lowercase()
}

/// Which files are meant: by their name, in which a star at either end stands
/// for anything, and by what stands in them, behind a colon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pattern {
    pub(crate) name: String,
    pub(crate) content: Option<String>,
}

impl Pattern {
    fn of(text: &str) -> Self {
        let (name, content) = match text.split_once(": ") {
            Some((name, content)) => (name, Some(content.to_owned())),
            None => (text, None),
        };
        Self {
            name: name.trim().to_owned(),
            content,
        }
    }

    /// Whether its name is that of one file alone.
    pub(crate) fn is_plain(&self) -> bool {
        !self.name.contains('*')
    }

    /// Whether a file called `name` can be meant.
    pub(crate) fn fits(&self, name: &str) -> bool {
        let (own, name) = (folded(&self.name), folded(name));
        match (own.strip_prefix('*'), own.strip_suffix('*')) {
            (Some(end), _) => name.ends_with(end),
            (None, Some(start)) => name.starts_with(start),
            (None, None) => name == own,
        }
    }
}

/// What a command gets besides, for a level of so many cells or for any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Extra {
    width: Option<usize>,
    pub(crate) line: String,
}

impl Extra {
    fn of(text: &str) -> Self {
        let only = text.split_once(": ").and_then(|(width, line)| {
            let width = width.trim().parse().ok()?;
            Some((Some(width), line))
        });
        let (width, line) = only.unwrap_or((None, text));
        Self {
            width,
            line: line.to_owned(),
        }
    }

    /// Whether it is for a level of `width` cells.
    pub(crate) fn is_for(&self, width: usize) -> bool {
        self.width.is_none_or(|own| own == width)
    }
}

const A_LINE: Both = (
    "a command, for example \"mine --stdin {file}\"",
    "ein Befehl, zum Beispiel \"mine --stdin {file}\"",
);
const FILES: Both = (
    "a list of files, for example [\"mine.toml\", \"pyproject.toml: [tool.mine\"]",
    "eine Liste von Dateien, zum Beispiel [\"mine.toml\", \"pyproject.toml: [tool.mine\"]",
);
const ARGUMENTS: Both = (
    "arguments, for example \"--indent {width}\"",
    "Argumente, zum Beispiel \"--indent {width}\"",
);

/// The files that `value` names.
fn patterns(value: &Value) -> Option<Vec<Pattern>> {
    let names = value.as_array().and_then(texts)?;
    Some(names.iter().map(|name| Pattern::of(name)).collect())
}

/// The arguments that `value` has.
fn extras(value: &Value) -> Option<Vec<Extra>> {
    let lines = commands(value)?;
    Some(lines.iter().map(|line| Extra::of(line)).collect())
}

/// What a file can say, in the order of a new one.
static FIELDS: [Field<Tool>; 12] = [
    Field {
        name: "name",
        about: ("Display name", "Anzeigename"),
        takes: ("a name", "ein Name"),
        example: "\"My Formatter\"",
        is_usual: true,
        set: |tool, value| {
            let name = text(value);
            name.map(|name| tool.name = name).is_some()
        },
    },
    Field {
        name: "languages",
        about: ("Supported languages", "Unterstützte Sprachen"),
        takes: (
            "a list of languages, for example [\"css\", \"html\"]",
            "eine Liste von Sprachen, zum Beispiel [\"css\", \"html\"]",
        ),
        example: "[\"css\"]",
        is_usual: true,
        set: |tool, value| {
            let ids = languages(value);
            ids.map(|ids| tool.languages = ids).is_some()
        },
    },
    Field {
        name: "command",
        about: (
            "Command that starts the formatter. It receives the text on standard input and \
             writes the formatted text to standard output. {file} is the path of the file. The \
             program is looked up in the project first (node_modules, .venv, vendor) and then in \
             PATH. In a list, the first command whose program is found is used.",
            "Befehl zum Starten des Formatierers. Er erhält den Text über die Standardeingabe \
             und schreibt den formatierten Text auf die Standardausgabe. {file} ist der Pfad der \
             Datei. Das Programm wird zuerst im Projekt gesucht (node_modules, .venv, vendor), \
             dann im PATH. Bei einer Liste gilt der erste Befehl, dessen Programm gefunden wird.",
        ),
        takes: A_LINE,
        example: "\"mine --stdin {file}\"",
        is_usual: true,
        set: |tool, value| {
            let lines = commands(value);
            lines.map(|lines| tool.commands = lines).is_some()
        },
    },
    Field {
        name: "files",
        about: (
            "Configuration files that identify a project using this formatter. They are searched \
             in the folder of the file and above, and the formatter runs there. A folder may \
             precede the name (.config/mine.toml). Text after a colon must occur in the file. An \
             asterisk at the end of a name matches any characters.",
            "Konfigurationsdateien, an denen ein Projekt mit diesem Formatierer erkannt wird. \
             Gesucht wird im Ordner der Datei und darüber; dort wird der Formatierer ausgeführt. \
             Vor dem Namen kann ein Ordner stehen (.config/mine.toml). Text nach einem \
             Doppelpunkt muss in der Datei vorkommen. Ein Stern am Ende eines Namens steht für \
             beliebige Zeichen.",
        ),
        takes: FILES,
        example: "[\"mine.toml\", \"pyproject.toml: [tool.mine\"]",
        is_usual: false,
        set: |tool, value| {
            let files = patterns(value);
            files.map(|files| tool.files = files).is_some()
        },
    },
    Field {
        name: "only_with_files",
        about: (
            "Whether it is only used in projects with such a file",
            "Ob er nur in Projekten mit einer solchen Datei verwendet wird",
        ),
        takes: ("true or false", "true oder false"),
        example: "false",
        is_usual: false,
        set: |tool, value| {
            let is_on = value.as_bool();
            is_on.map(|is_on| tool.is_only_with_files = is_on).is_some()
        },
    },
    Field {
        name: "programs",
        about: (
            "Project files that can run programs. If one of them exists, the editor asks before \
             it starts the formatter.",
            "Projektdateien, die Programme ausführen können. Ist eine davon vorhanden, fragt der \
             Editor nach, bevor er den Formatierer startet.",
        ),
        takes: FILES,
        example: "[\"mine.js\"]",
        is_usual: false,
        set: |tool, value| {
            let files = patterns(value);
            files.map(|files| tool.programs = files).is_some()
        },
    },
    Field {
        name: "spaces",
        about: (
            "Additional arguments in projects without a configuration file, for text indented \
             with spaces. {width} is the number of spaces per level. \"4: --wide\" only applies \
             to a width of 4.",
            "Zusätzliche Argumente in Projekten ohne Konfigurationsdatei, bei Einrückung mit \
             Leerzeichen. {width} ist die Anzahl Leerzeichen pro Ebene. \"4: --wide\" gilt nur \
             für die Breite 4.",
        ),
        takes: ARGUMENTS,
        example: "\"--indent {width}\"",
        is_usual: false,
        set: |tool, value| {
            let lines = extras(value);
            lines.map(|lines| tool.spaces = lines).is_some()
        },
    },
    Field {
        name: "tabs",
        about: (
            "The same for text indented with tabs. {width} is the tab size",
            "Dasselbe bei Einrückung mit Tabulatoren. {width} ist die Tabulatorbreite",
        ),
        takes: ARGUMENTS,
        example: "\"--use-tabs\"",
        is_usual: false,
        set: |tool, value| {
            let lines = extras(value);
            lines.map(|lines| tool.tabs = lines).is_some()
        },
    },
    Field {
        name: "codes",
        about: (
            "Exit codes other than 0 that indicate success",
            "Exitcodes außer 0, die einen Erfolg anzeigen",
        ),
        takes: ("a list of numbers", "eine Liste von Zahlen"),
        example: "[1]",
        is_usual: false,
        set: |tool, value| {
            let number = |value: &Value| value.as_integer().and_then(|code| code.try_into().ok());
            let codes = value
                .as_array()
                .map(|codes| codes.iter().map(number).collect());
            let codes: Option<Vec<i32>> = codes.flatten();
            codes.map(|codes| tool.codes = codes).is_some()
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
        example: "\"npm install --global mine\"",
        is_usual: false,
        set: |tool, value| {
            tool.install = commands(value).unwrap_or_default();
            !tool.install.is_empty()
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
        set: |tool, value| {
            tool.page = text(value);
            tool.page.is_some()
        },
    },
    Field {
        name: "system",
        about: System::ABOUT,
        takes: System::TAKES,
        example: System::EXAMPLE,
        is_usual: false,
        set: |tool, value| {
            tool.system = System::of(value);
            tool.system.is_some()
        },
    },
];

/// Reads the file of a tool: what `text` says of it, and the lines that do not
/// count.
///
/// # Errors
///
/// As [`toml::parse`].
pub(crate) fn read(text: &str) -> Result<(Tool, Vec<Problem>), toml::Error> {
    described::read(text, &FIELDS)
}

/// The tools of the program in the order in which they are asked.
pub(crate) fn built_in() -> Vec<Tool> {
    let read = |text: &&str| Some(read(text).ok()?.0);
    BUILT_IN.iter().filter_map(read).collect()
}

/// The text of a new file, with everything that it can say, in `language`.
pub(crate) fn new_file(language: ui::Language) -> String {
    let about = (
        "# Custom formatter. This file is read at startup and whenever it changes. It takes\n\
         # precedence over the built-in formatters.\n",
        "# Eigener Formatierer. Diese Datei wird beim Start und nach jeder Änderung\n\
         # eingelesen. Sie hat Vorrang vor den integrierten Formatierern.\n",
    );
    described::new_file(about, &FIELDS, language)
}

#[cfg(test)]
mod tests {
    use super::{BUILT_IN, Extra, FIELDS, Pattern, Tool, built_in, new_file, read};
    use crate::lang::Language;
    use crate::programs::command;
    use crate::ui;

    #[test]
    fn the_tools_of_the_program_are_right_and_know_their_languages() {
        for text in BUILT_IN {
            let (tool, problems) = read(text).expect("TOML");
            assert_eq!(problems, [], "{text}");
            assert!(!tool.name.is_empty() && !tool.commands.is_empty(), "{text}");
            assert!(!tool.install.is_empty() || tool.page.is_some(), "{text}");
            for id in &tool.languages {
                let known = Language::from_id(id);
                assert!(known.is_some_and(|own| own.id() == id), "{id}");
            }
            for line in tool.commands.iter().chain(&tool.install) {
                assert!(
                    command::words(line).len() > usize::from(tool.name != "gofmt"),
                    "{line}"
                );
            }
        }
        assert_eq!(built_in().len(), BUILT_IN.len());
        // Which one is asked first for each language.
        let first = |id: &str| {
            let tools = built_in().into_iter();
            let mut known = tools.filter(|tool| tool.languages.iter().any(|own| own == id));
            known
                .find(|tool| !tool.is_only_with_files)
                .map(|tool| tool.name)
        };
        for (id, name) in [
            ("rust", "rustfmt"),
            ("go", "gofmt"),
            ("javascript", "Prettier"),
            ("tsx", "Prettier"),
            ("json", "Prettier"),
            ("yaml", "Prettier"),
            ("python", "Ruff"),
            ("java", "google-java-format"),
            ("cpp", "clang-format"),
            ("hcl", "Terraform"),
        ] {
            assert_eq!(first(id).as_deref(), Some(name));
        }
        assert_eq!(first("makefile"), None);
    }

    #[test]
    fn a_configuration_that_can_name_programs_can_do_so_in_every_place() {
        let tools = built_in().into_iter();
        let mut names = Vec::new();
        for tool in tools.filter(|tool| !tool.files.is_empty() && !tool.programs.is_empty()) {
            // Each file by which a project shows counts among those that can name some,
            // there by less of what stands in it.
            for file in &tool.files {
                let is_in = |more: &Option<String>| match (more, &file.content) {
                    (None, _) => true,
                    (Some(less), Some(content)) => content.contains(less.as_str()),
                    (Some(_), None) => false,
                };
                let mut programs = tool.programs.iter();
                let is_there = programs.any(|own| own.fits(&file.name) && is_in(&own.content));
                assert!(is_there, "{}: {}", tool.name, file.name);
            }
            names.push(tool.name);
        }
        names.sort();
        assert_eq!(names, ["PHP-CS-Fixer", "Prettier", "RuboCop", "SQLFluff"]);
    }

    /// The disk finds a file under each of these names.
    #[test]
    fn a_name_fits_in_every_spelling_that_the_disk_takes_for_the_same() {
        let pattern = |name: &str| Pattern {
            name: name.to_owned(),
            content: None,
        };
        for name in [
            ".prettierrc.js",
            ".PRETTIERRC",
            ".Prettierrc.TOML",
            ".prettier\u{200C}rc",
        ] {
            assert!(pattern(".prettierrc*").fits(name), "{name}");
        }
        // The long s and the sign for Kelvin.
        assert!(pattern("*.sks").fits("a.\u{17F}\u{212A}s"));
        assert!(!pattern(".prettierrc*").fits("prettierrc") && !pattern("*.sks").fits("sks"));
    }

    #[test]
    fn a_file_of_the_user_says_what_is_wrong_in_it() {
        let text = "name = \"Mine\"\nlanguages = [\"C++\", \"zig\"]\ncommand = [\"mine -\", \"other\"]\n\
                    files = [\"a.toml\", \"b*\", \"*c: [x\"]\nspaces = [\"4: --wide\", \"--indent {width}\"]\n\
                    codes = [1, 2]\nonly_with_files = true\n";
        let (tool, problems) = read(text).expect("TOML");
        assert_eq!(problems, []);
        assert_eq!(tool.languages, ["cpp", "zig"]);
        assert_eq!((tool.commands.len(), tool.codes), (2, vec![1, 2]));
        assert!(tool.is_only_with_files);
        assert_eq!(
            tool.files[2],
            Pattern {
                name: "*c".into(),
                content: Some("[x".into())
            }
        );
        assert_eq!(
            tool.spaces[0],
            Extra {
                width: Some(4),
                line: "--wide".into()
            }
        );
        let wrong = "name = \"\"\nlanguages = \"c\"\ncommand = \" \"\nfiles = [1]\nonly_with_files = 1\n\
                     programs = \"x\"\nspaces = 4\ntabs = []\ncodes = [\"1\"]\ninstall = 1\npage = 1\n\
                     system = \"linux\"\nother = 1\n[more]\nx = 1\n";
        let (tool, problems) = read(wrong).expect("TOML");
        assert_eq!(tool, Tool::default());
        let lines: Vec<usize> = problems.iter().map(|problem| problem.line).collect();
        assert_eq!(lines, (1..=15).collect::<Vec<_>>());
        let german = problems[12].text(ui::Language::German);
        assert_eq!(german, "Unbekanntes Feld: other.");
    }

    #[test]
    fn a_name_with_a_star_fits_many_files() {
        let fits = |pattern: &str, name: &str| Pattern::of(pattern).fits(name);
        assert!(fits(".prettierrc*", ".prettierrc") && fits(".prettierrc*", ".prettierrc.js"));
        assert!(fits("*.sln", "a.sln") && !fits("*.sln", "a.slnx"));
        assert!(fits("a.toml: [x", "a.toml") && !fits("a.toml", "b.toml"));
        // A colon without a space behind it is a part of a name.
        assert_eq!(Pattern::of("a:b").name, "a:b");
    }

    #[test]
    fn what_a_command_gets_can_be_for_one_width() {
        let of = |text: &str| (Extra::of(text).is_for(2), Extra::of(text).is_for(4));
        assert_eq!(of("4: --aosp"), (false, true));
        assert_eq!(of("--indent {width}"), (true, true));
        assert_eq!(of("--style=a: b"), (true, true));
    }

    #[test]
    fn a_new_file_is_right_and_shows_every_field() {
        for language in [ui::Language::English, ui::Language::SwissGerman] {
            let text = new_file(language);
            let (tool, problems) = read(&text).expect("TOML");
            assert_eq!(problems, []);
            assert_eq!(tool.name, "My Formatter");
            let named = |line: &str| {
                let value = line.strip_prefix("# ")?;
                let name = value.split_once(" = ")?.0;
                let is_field = FIELDS.iter().any(|field| field.name == name);
                is_field.then(|| value.to_owned())
            };
            let whole = text
                .lines()
                .map(|line| named(line).unwrap_or(line.to_owned()));
            let (tool, problems) = read(&whole.collect::<Vec<_>>().join("\n")).expect("TOML");
            assert_eq!(problems, []);
            assert!(tool.page.is_some() && tool.system.is_some() && !tool.spaces.is_empty());
            assert!(!text.contains('\u{DF}') || language != ui::Language::SwissGerman);
        }
    }
}
