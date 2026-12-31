//! What a folder says itself that is started in it: the file
//! `.bracefly/run.toml`, with a table `[[run]]` for each start. It names a file,
//! which the editor runs as it runs the one in front, or a command as somebody
//! would type it.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::projects::{self, Around};
use super::start::{Start, first_line};
use crate::described::{self, Both, Field, commands, text, texts};
use crate::lang::Language;
use crate::near;
use crate::programs::command::{self, ARGUMENTS};
use crate::toml::{self, Problem, Value};
use crate::ui;

/// Where the file lies, from the folder that it is about.
pub(crate) const FOLDER: &str = ".bracefly";
pub(crate) const FILE: &str = "run.toml";

const A_LINE: Both = (
    "a command, for example \"npm run dev\", or a list of commands",
    "ein Befehl, zum Beispiel \"npm run dev\", oder eine Liste von Befehlen",
);

/// An entry while it is read.
#[derive(Debug, Default)]
struct Draft {
    name: String,
    file: Option<String>,
    command: Vec<String>,
    arguments: Vec<String>,
    folder: Option<String>,
    build: Vec<String>,
    program: Option<String>,
    language: Option<Language>,
    environment: Vec<(String, String)>,
}

/// What an entry can say, in the order of a new file.
static FIELDS: [Field<Draft>; 9] = [
    Field {
        name: "name",
        about: ("Display name", "Anzeigename"),
        takes: ("a name", "ein Name"),
        example: "\"App\"",
        is_usual: false,
        set: |draft, value| {
            let name = text(value);
            name.map(|name| draft.name = name).is_some()
        },
    },
    Field {
        name: "file",
        about: (
            "File to run with the default command of its language",
            "Auszuführende Datei; verwendet wird der Standardbefehl ihrer Sprache",
        ),
        takes: ("the path of a file", "der Pfad einer Datei"),
        example: "\"src/app.py\"",
        is_usual: false,
        set: |draft, value| {
            draft.file = text(value);
            draft.file.is_some()
        },
    },
    Field {
        name: "command",
        about: (
            "Or a command, as entered in a terminal",
            "Oder ein Befehl, wie er im Terminal eingegeben wird",
        ),
        takes: A_LINE,
        example: "\"npm run dev\"",
        is_usual: false,
        set: |draft, value| {
            let lines = commands(value);
            lines.map(|lines| draft.command = lines).is_some()
        },
    },
    Field {
        name: "arguments",
        about: ("Command-line arguments", "Befehlszeilenargumente"),
        takes: (
            "a string or a list of strings",
            "eine Zeichenkette oder eine Liste von Zeichenketten",
        ),
        example: "\"--verbose 'two words'\"",
        is_usual: false,
        set: |draft, value| {
            let words = value.as_str().map(command::words);
            let words = words.or_else(|| texts(value.as_array()?));
            words.map(|words| draft.arguments = words).is_some()
        },
    },
    Field {
        name: "folder",
        about: (
            "Working directory, relative to the project folder",
            "Arbeitsverzeichnis, relativ zum Projektordner",
        ),
        takes: ("the path of a folder", "der Pfad eines Ordners"),
        example: "\".\"",
        is_usual: false,
        set: |draft, value| {
            draft.folder = text(value);
            draft.folder.is_some()
        },
    },
    Field {
        name: "environment",
        about: ("Environment variables", "Umgebungsvariablen"),
        takes: (
            "a table, for example { PORT = \"8080\" }",
            "eine Tabelle, zum Beispiel { PORT = \"8080\" }",
        ),
        example: "{ PORT = \"8080\" }",
        is_usual: false,
        set: |draft, value| {
            let pairs = value.as_table().map(|table| {
                let pair = |(name, value): &(String, Value)| {
                    let value = match value {
                        Value::String(text) => text.clone(),
                        Value::Integer(number) => number.to_string(),
                        Value::Float(number) => number.to_string(),
                        Value::Boolean(is_on) => is_on.to_string(),
                        Value::Array(_) | Value::Table(_) => return None,
                    };
                    let is_name = !name.is_empty() && !name.contains(['=', '\0']);
                    (is_name && !value.contains('\0')).then(|| (name.clone(), value))
                };
                table.iter().map(pair).collect::<Option<Vec<_>>>()
            });
            let pairs = pairs.flatten();
            pairs.map(|pairs| draft.environment = pairs).is_some()
        },
    },
    Field {
        name: "build",
        about: (
            "Build command that is run first",
            "Build-Befehl, der zuvor ausgeführt wird",
        ),
        takes: A_LINE,
        example: "\"make\"",
        is_usual: false,
        set: |draft, value| {
            let lines = commands(value);
            lines.map(|lines| draft.build = lines).is_some()
        },
    },
    Field {
        name: "program",
        about: (
            "For debugging a command (not required for npm and Node.js): path of the built \
             program",
            "Zum Debuggen eines Befehls (nicht nötig bei npm und Node.js): Pfad des erstellten \
             Programms",
        ),
        takes: ("the path of a program", "der Pfad eines Programms"),
        example: "\"build/app\"",
        is_usual: false,
        set: |draft, value| {
            draft.program = text(value);
            draft.program.is_some()
        },
    },
    Field {
        name: "language",
        about: (
            "And its programming language",
            "Und dessen Programmiersprache",
        ),
        takes: (
            "a supported language, for example \"c\"",
            "eine unterstützte Sprache, zum Beispiel \"c\"",
        ),
        example: "\"c\"",
        is_usual: false,
        set: |draft, value| {
            draft.language = value.as_str().and_then(Language::from_fence);
            draft.language.is_some()
        },
    },
];

/// What starts Node, with which the debugger of JavaScript goes along.
const OF_NODE: [&str; 6] = ["node", "npm", "npx", "pnpm", "yarn", "bun"];

/// The language of what a command starts, as far as its program tells.
fn language_of_command(words: &[String]) -> Option<Language> {
    let name = Path::new(words.first()?).file_stem()?.to_str()?;
    let mut known = OF_NODE.iter();
    let is_of_node = known.any(|known| known.eq_ignore_ascii_case(name));
    is_of_node.then_some(Language::JavaScript)
}

/// The language of the file at `path`, by its name and its first line.
pub(crate) fn language_of(path: &Path) -> Language {
    Language::detect(path, &first_line(path))
}

/// How the file at `path` in `language` is started: by the project that it
/// belongs to, or by itself; and what else the projects around it start.
pub(crate) fn of_front(
    path: &Path,
    language: Language,
    root: &Path,
) -> (Option<Start>, Vec<Start>) {
    let around = Around {
        front: Some(path),
        root,
    };
    let (mut own, others) = projects::around(&around, language.id());
    // A file beside a project whose program it is not part of runs as well, and so
    // does one of a project by a program that needs nothing of that. What a compiler
    // makes of a single file of a project is seldom what is meant.
    let runs_alone = |start: &Start| start.build.is_empty() && language != Language::CSharp;
    let is_of_project = !own.is_empty();
    let alone = Start::of_file(path, language);
    own.extend(alone.filter(|start| !is_of_project || runs_alone(start)));
    own.extend(others);
    let first = (!own.is_empty()).then(|| own.remove(0));
    (first, own)
}

impl Draft {
    /// The start that it describes in the folder `root`, or what it lacks.
    fn finish(self, root: &Path) -> Result<Start, Both> {
        let place = |path: &String| -> Result<PathBuf, Both> {
            let path = near::reached(root, path).ok_or((
                "A path of a run configuration cannot lead to another computer.",
                "Ein Pfad einer Startkonfiguration darf nicht zu einem anderen Computer führen.",
            ))?;
            // Its parts one by one, so that the path is spelled as others are.
            Ok(path.components().collect())
        };
        let words = |lines: &[String]| -> Vec<Vec<String>> {
            lines.iter().map(|line| command::words(line)).collect()
        };
        let mut start = if let Some(file) = &self.file {
            let path = place(file)?;
            let language = self.language.unwrap_or_else(|| language_of(&path));
            let known = of_front(&path, language, root).0;
            let mut known = known.ok_or((
                "No default command is available for this file type. Specify a command.",
                "Für diesen Dateityp gibt es keinen Standardbefehl. Einen Befehl angeben.",
            ))?;
            known.name.clone_from(file);
            known
        } else if self.command.is_empty() {
            return Err((
                "A run configuration requires a file or a command.",
                "Eine Startkonfiguration erfordert eine Datei oder einen Befehl.",
            ));
        } else {
            let mut run = words(&self.command);
            let language = { run.last() }.and_then(|last| language_of_command(last));
            if let Some(last) = run.last_mut()
                && !last.iter().any(|word| word.contains(ARGUMENTS))
            {
                last.push(ARGUMENTS.to_owned());
            }
            Start {
                name: self.command.join(", "),
                folder: root.to_path_buf(),
                // All but the last one, which is the program.
                build: run[..run.len() - 1].to_vec(),
                run,
                language: self
                    .language
                    .or(language)
                    .map_or_default(Language::id)
                    .to_owned(),
                ..Start::default()
            }
        };
        if !self.name.is_empty() {
            start.name = self.name;
        } else if !self.arguments.is_empty() {
            start.name = format!("{} {}", start.name, command::shown(&self.arguments));
        }
        if let Some(folder) = &self.folder {
            start.folder = place(folder)?;
        }
        let build = words(&self.build);
        start.run.splice(0..0, build.iter().cloned());
        start.build.splice(0..0, build);
        if let Some(program) = &self.program {
            start.program = Some(place(program)?.to_string_lossy().into_owned());
        }
        start.arguments = self.arguments;
        start.variables = self.environment;
        Ok(start)
    }
}

/// The most entries that are read, and the most lines that are told of.
const MOST: usize = 500;
/// How long they are read: for each file that one names all projects around it are looked at.
const PATIENCE: Duration = Duration::from_secs(if cfg!(debug_assertions) { 60 } else { 5 });

/// Reads the file with `text` of the folder `root`: what it starts, and the
/// lines that do not count.
///
/// # Errors
///
/// As [`toml::parse`].
pub(crate) fn read(text: &str, root: &Path) -> Result<(Vec<Start>, Vec<Problem>), toml::Error> {
    let (table, entries) = toml::read(text)?;
    let runs = toml::get(&table, "run").and_then(Value::as_array);
    let mut runs = runs.unwrap_or_default().iter().filter_map(Value::as_table);
    let mut problems = Vec::new();
    // The entry that the next lines belong to, with its own line.
    let mut open: Option<(usize, &toml::Table, Draft)> = None;
    let mut starts = Vec::new();
    let mut close = |open: Option<(usize, &toml::Table, Draft)>, problems: &mut Vec<Problem>| {
        if let Some((line, _, draft)) = open {
            match draft.finish(root) {
                Ok(start) => starts.push(start),
                Err((english, german)) => {
                    // The line of an entry comes before those of its fields.
                    let after = problems.iter().position(|known| known.line > line);
                    let problem = Problem::new(line, english.to_owned(), german.to_owned());
                    problems.insert(after.unwrap_or(problems.len()), problem);
                }
            }
        }
    };
    let (mut is_inside, mut count) = (false, 0);
    let begun = Instant::now();
    for entry in entries {
        let header = entry.is_header().then_some(entry.key.as_slice());
        if header.is_some_and(|name| name == ["run"]) {
            close(open.take(), &mut problems);
            count += 1;
            if count > MOST || begun.elapsed() > PATIENCE {
                break;
            }
            open = runs.next().map(|run| (entry.line, run, Draft::default()));
            is_inside = false;
            continue;
        }
        // `[run.environment]` in lines of its own is a field like the others.
        let name = match header {
            Some([first, name]) if first == "run" => {
                is_inside = true;
                name.clone()
            }
            None if is_inside => continue,
            _ => entry.key.join("."),
        };
        let mut set = || {
            let (_, run, draft) = open.as_mut()?;
            let field = FIELDS.iter().find(|field| field.name == name)?;
            Some((field.set)(draft, toml::get(run, &name)?))
        };
        if set() != Some(true) && problems.len() < MOST {
            problems.push(described::problem(&FIELDS, entry.line, &name));
        }
    }
    close(open.take(), &mut problems);
    Ok((starts, problems))
}

/// The text of a new file for the folder `root`, whose first entry is `start`,
/// in `language`. Everything else that an entry can say stands there as a
/// comment.
pub(crate) fn new_file(start: Option<&Start>, root: &Path, language: ui::Language) -> String {
    let quoted = |text: &str| {
        // Without an escape where that can be, so that a path of Windows reads
        // as one.
        if text.contains(['\'', '\n', '\r', '\t']) {
            format!("{text:?}")
        } else if text.contains(['\\', '"']) {
            format!("'{text}'")
        } else {
            format!("\"{text}\"")
        }
    };
    let about = language.pick(
        "# Run configurations of this folder. Each [[run]] adds an entry to the list next to\n\
         # the Run button. The editor asks for confirmation before it runs an entry for the\n\
         # first time.\n",
        "# Startkonfigurationen dieses Ordners. Jedes [[run]] ist ein Eintrag in der Liste\n# \
         neben der Schaltfläche Ausführen. Vor der ersten Ausführung eines Eintrags fragt der\n# \
         Editor nach.\n",
    );
    let mut text = format!("{about}\n[[run]]");
    let file = start.and_then(|start| start.file.as_deref());
    let file = file.and_then(|file| file.strip_prefix(root).ok());
    let file = file.map(|file| file.to_string_lossy().replace('\\', "/"));
    let line = start.map(|start| {
        // They come at the end by themselves, but for a word that they stand in.
        let mut words = start.run.last().cloned().unwrap_or_default();
        if words.pop_if(|last| last == ARGUMENTS).is_some() {
            words.pop_if(|last| last == "--");
        }
        command::shown(&words)
    });
    let folder = start.and_then(|start| start.folder.strip_prefix(root).ok());
    let folder = folder.map(|folder| folder.to_string_lossy().replace('\\', "/"));
    let folder = folder.filter(|folder| !folder.is_empty() && file.is_none());
    for field in &FIELDS {
        let value = match field.name {
            "name" => start.map(|start| start.name.clone()),
            "file" => file.clone(),
            "command" => line.clone().filter(|_| file.is_none()),
            "arguments" if start.is_some() => Some(String::new()),
            "folder" => folder.clone(),
            _ => None,
        };
        text.push_str(&field.written(language, value.as_deref().map(quoted).as_deref()));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::{ARGUMENTS, FIELDS, MOST, PathBuf, new_file, of_front, read};
    use crate::debug::start::Start;
    use crate::lang::Language;
    use crate::programs::command::shown;
    use crate::testing::Place;
    use crate::ui;
    use std::path::Path;

    fn runs(start: &Start) -> Vec<String> {
        start.run.iter().map(|words| shown(words)).collect()
    }

    /// Whoever wrote the file wrote what some names in braces stand for as well.
    #[test]
    fn a_command_shows_with_what_the_file_puts_into_it() {
        let place = Place::new("runs-told");
        place.write("work/package.json", "{}");
        let root = place.join("work");
        let text = "[[run]]\nname = \"x & calc\"\nfolder = \"app\"\nprogram = \"a {name}\"\n\
                    command = \"cmd /c echo {name} {program} {folder} {project} {PATH}\"\n\
                    [[run]]\nprogram = \"{program} {name}\"\ncommand = \"run {program}\"\n";
        let (starts, problems) = read(text, &root).expect("TOML");
        assert_eq!((starts.len(), problems.len()), (2, 0));
        let told = starts[0].told(&root);
        let folder = root.join("app").to_string_lossy().into_owned();
        assert_eq!(told.len(), 1);
        for part in [
            "x & calc",
            "a x & calc",
            &folder,
            &*root.to_string_lossy(),
            "{PATH}",
        ] {
            assert!(told[0].contains(part), "{part}: {told:?}");
        }
        assert!(!told[0].contains("{name}"), "{told:?}");
        // A program that names itself stands for nothing, and does not go on without end.
        assert!(starts[1].told(&root)[0].contains("{program}"));
    }

    /// Whoever wrote the file can write as much as they want.
    #[test]
    fn a_file_with_very_many_entries_ends_soon() {
        for (entry, count) in [
            ("[[run]]\ncommand = \"a\"\n", (MOST, 0)),
            ("[[run]]\n", (0, MOST)),
            ("[[run]]\nnone = 1\n", (0, 2 * MOST)),
        ] {
            let text = entry.repeat(40_000);
            let (starts, problems) = read(&text, Path::new("/work")).expect("TOML");
            assert!(
                starts.len() == count.0 && problems.len() <= count.1,
                "{entry}"
            );
        }
    }

    #[test]
    fn an_entry_starts_a_file_as_the_editor_does_or_a_command() {
        let place = Place::new("runs");
        place.write("src/tides.py", "");
        place.write("tool", "#!/usr/bin/env ruby\n");
        let text = "[[run]]\nfile = \"src/tides.py\"\narguments = \"hamburg 'two words'\"\n\n\
                    [[run]]\nname = \"Tool\"\nfile = \"tool\"\narguments = [\"a b\"]\nfolder = \"src\"\n\n\
                    [[run]]\ncommand = \"npm run dev\"\n[run.environment]\nPORT = 8080\nDEBUG = true\n\n\
                    [[run]]\nname = \"App\"\nbuild = [\"make clean\", \"make\"]\ncommand = \"build/app {arguments} -v\"\n\
                    program = \"build/app\"\nlanguage = \"C++\"\nenvironment = { A = \"b\" }\n";
        let (starts, problems) = read(text, &place.0).expect("TOML");
        assert_eq!(problems, []);
        let [tides, tool, dev, app] = starts.as_slice() else {
            panic!("{starts:?}");
        };
        // Without a name it is called by what it says.
        assert_eq!(tides.name, "src/tides.py hamburg \"two words\"");
        assert_eq!(runs(tides), ["{python} {file} {arguments}"]);
        assert_eq!(tides.arguments, ["hamburg", "two words"]);
        assert_eq!(tides.folder, place.0.join("src"));
        assert_eq!(tides.program.as_deref(), Some("{file}"));
        assert_eq!(
            (tool.name.as_str(), tool.language.as_str()),
            ("Tool", "ruby")
        );
        assert_eq!(tool.folder, place.0.join("src"));
        assert_eq!(runs(dev), ["npm run dev {arguments}"]);
        let variables = [("PORT", "8080"), ("DEBUG", "true")];
        let variables = variables.map(|(name, value)| (name.to_owned(), value.to_owned()));
        assert_eq!(dev.variables, variables);
        assert_eq!((dev.program.as_deref(), &dev.folder), (None, &place.0));
        // The debugger of JavaScript goes along with what starts Node.
        assert_eq!(dev.language, "javascript");
        assert_eq!(
            runs(app),
            ["make clean", "make", "build/app {arguments} -v"]
        );
        assert_eq!(app.build.len(), 2);
        assert_eq!(app.language, "cpp");
        let language = |line: &str| {
            let text = format!("[[run]]\ncommand = {line}\n");
            let (starts, _) = read(&text, &place.0).expect("TOML");
            starts[0].language.clone()
        };
        for (line, id) in [
            ("[\"make\", \"NODE.exe --import tsx a.ts\"]", "javascript"),
            ("[\"npm run build\", \"build/app\"]", ""),
            ("\"nodemon a.js\"", ""),
            ("\"node a.js\"\nlanguage = \"python\"", "python"),
        ] {
            assert_eq!(language(line), id, "{line}");
        }
        let program = place.0.join("build").join("app");
        assert_eq!(app.program.as_deref(), Some(&*program.to_string_lossy()));
        assert_eq!(app.variables, [("A".to_owned(), "b".to_owned())]);
    }

    #[test]
    fn a_debugger_builds_with_every_command_before_the_program() {
        let text = "[[run]]\nbuild = \"one\"\ncommand = [\"make clean\", \"make\", \"build/app\"]\n\
                    program = \"build/app\"\nlanguage = \"C\"\n";
        let (starts, _) = read(text, Path::new("/x")).expect("TOML");
        let build: Vec<String> = starts[0].build.iter().map(|words| shown(words)).collect();
        assert_eq!(build, ["one", "make clean", "make"]);
        let all = ["one", "make clean", "make", "build/app {arguments}"];
        assert_eq!(runs(&starts[0]), all);
    }

    /// Windows would sign in there as soon as somebody looks for the file.
    #[test]
    fn a_path_to_another_computer_is_told_and_starts_nothing() {
        let place = Place::new("runs-far");
        place.write("a.py", "");
        let text = "[[run]]\nfile = '//localhost/bracefly-none/a.py'\n\
                    [[run]]\nname = 'b'\nfile = 'a.py'\nfolder = '\\\\localhost\\bracefly-none'\n\
                    [[run]]\nname = 'c'\ncommand = 'c'\nprogram = '//localhost/bracefly-none/c'\n\
                    [[run]]\nname = 'd'\nfile = 'a.py'\n";
        let (starts, problems) = read(text, &place.0).expect("TOML");
        let names: Vec<&str> = starts.iter().map(|start| start.name.as_str()).collect();
        if !cfg!(windows) {
            assert_eq!((names.len(), problems.len()), (4, 0));
            return;
        }
        assert_eq!(names, ["d"]);
        let lines: Vec<usize> = problems.iter().map(|problem| problem.line).collect();
        assert_eq!(lines, [1, 3, 7]);
        for problem in &problems {
            let expected = "A path of a run configuration cannot lead to another computer.";
            assert_eq!(problem.text(ui::Language::English), expected);
        }
    }

    #[test]
    fn a_line_that_does_not_count_is_told_and_costs_only_itself() {
        let place = Place::new("runs-wrong");
        place.write("notes.md", "");
        let text = "other = 1\n[[run]]\nname = \"\"\nspeed = 5\ncommand = \"make\"\n\
                    [[run]]\nname = \"none\"\n[[run]]\nfile = \"notes.md\"\n\
                    [[run]]\ncommand = []\nenvironment = { A = [1] }\nlanguage = \"klingon\"\n[else]\nx = 1\n";
        let (starts, problems) = read(text, &place.0).expect("TOML");
        let names: Vec<&str> = starts.iter().map(|start| start.name.as_str()).collect();
        assert_eq!(names, ["make"]);
        let lines: Vec<usize> = problems.iter().map(|problem| problem.line).collect();
        assert_eq!(lines, [1, 3, 4, 6, 8, 10, 11, 12, 13, 14, 15]);
        let text = problems[3].text(ui::Language::German);
        assert_eq!(
            text,
            "Eine Startkonfiguration erfordert eine Datei oder einen Befehl."
        );
        assert_eq!(
            problems[2].text(ui::Language::English),
            "Unknown field: speed."
        );
        assert!(read("[[run]\n", &place.0).is_err());
        assert_eq!(read("run = 1\n", &place.0).expect("TOML").1.len(), 1);
    }

    #[test]
    fn a_new_file_starts_what_the_editor_would_start() {
        let place = Place::new("runs-new");
        place.write("src/tides.py", "");
        place.write("package.json", r#"{"scripts":{"dev":"vite"}}"#);
        place.write("app/Makefile", "run:\n");
        let front = place.0.join("src").join("tides.py");
        let (python, others) = of_front(&front, Language::Python, &place.0);
        let python = python.expect("a start");
        let make = of_front(
            &place.0.join("app").join("Makefile"),
            Language::Makefile,
            &place.0,
        );
        let make = make.0.expect("a start");
        assert_eq!(others[0].name, "npm run dev");
        place.write("tides/build.gradle", "plugins { id 'application' }");
        let main = place.0.join("tides").join("App.java");
        let gradle = of_front(&main, Language::Java, &place.0);
        let gradle = gradle.0.expect("a start");
        for language in [ui::Language::English, ui::Language::SwissGerman] {
            for start in [&python, &others[0], &make, &gradle] {
                let text = new_file(Some(start), &place.0, language);
                let (starts, problems) = read(&text, &place.0).expect("TOML");
                assert_eq!(problems, [], "{text}");
                let [own] = starts.as_slice() else {
                    panic!("{text}");
                };
                assert_eq!((&own.name, &own.folder), (&start.name, &start.folder));
                assert_eq!(own.run[0][0], start.run[0][0]);
                // The arguments stand where they did, or come at the end.
                let has_place = start.run[0].iter().any(|word| word.contains(ARGUMENTS));
                assert!(!has_place || own.run == start.run, "{:?}", own.run);
                assert!(!text.contains('\u{DF}') || language != ui::Language::SwissGerman);
                // Every field stands in it, once.
                for field in &FIELDS {
                    let begins = [
                        format!("\n{} = ", field.name),
                        format!("\n# {} = ", field.name),
                    ];
                    let count: usize = begins.iter().map(|line| text.matches(line).count()).sum();
                    assert_eq!(count, 1, "{}", field.name);
                }
            }
            // Without anything to start all of it is a comment, and each example
            // is right.
            let text = new_file(None, &place.0, language);
            assert_eq!(read(&text, &place.0).expect("TOML").0.len(), 0);
            for field in FIELDS
                .iter()
                .filter(|field| !matches!(field.name, "file" | "command"))
            {
                let line = format!(
                    "[[run]]\ncommand = \"x\"\n{} = {}\n",
                    field.name, field.example
                );
                assert_eq!(read(&line, &place.0).expect("TOML").1, [], "{line}");
            }
        }
    }

    /// Beside what a project starts, a file runs by itself where its program needs
    /// nothing of the project, and not where a compiler would.
    #[test]
    fn a_file_of_a_project_runs_by_itself_as_well() {
        let place = Place::new("runs-alone");
        let files = [
            ("java/build.gradle", "plugins { id 'application' }"),
            ("java/App.java", ""),
            ("go/go.mod", "module tides\n"),
            ("go/main.go", "package main\n"),
            ("rust/Cargo.toml", "[package]\nname = \"tides\"\n"),
            ("rust/src/main.rs", ""),
            ("net/Tides.csproj", "<OutputType>Exe</OutputType>"),
            ("net/Program.cs", ""),
        ];
        for (path, text) in files {
            place.write(path, text);
        }
        for (file, language, names) in [
            (
                "java/App.java",
                Language::Java,
                &["gradle run", "App.java"][..],
            ),
            ("go/main.go", Language::Go, &["go", "main.go"]),
            ("rust/src/main.rs", Language::Rust, &["tides"]),
            ("net/Program.cs", Language::CSharp, &["Tides"]),
        ] {
            let path: PathBuf = place.0.join(file).components().collect();
            let (first, others) = of_front(&path, language, &place.0);
            let found = first.iter().chain(&others).map(|start| start.name.as_str());
            assert_eq!(found.collect::<Vec<_>>(), names, "{file}");
        }
    }

    #[test]
    fn a_path_of_windows_can_be_read_in_a_new_file() {
        let start = Start {
            name: r#"C:\x "y""#.to_owned(),
            folder: "/work".into(),
            run: vec![vec![r"C:\x\y.exe".to_owned(), "it's".to_owned()]],
            ..Start::default()
        };
        let text = new_file(Some(&start), Path::new("/work"), ui::Language::English);
        assert!(text.contains(r#"name = 'C:\x "y"'"#), "{text}");
        let (starts, problems) = read(&text, Path::new("/work")).expect("TOML");
        assert_eq!(problems, []);
        assert_eq!(starts[0].name, start.name);
        assert_eq!(starts[0].run[0][..2], start.run[0]);
    }

    /// Any folder can have one.
    #[test]
    fn a_damaged_file_with_runs_is_read_soon() {
        let place = Place::new("runs-damaged");
        place.write("app/a.txt", "");
        let sample = "[[run]]\nname = \"Serve\"\ncommand = \"python a.py {name} {project}\"\nfolder = \"app\"\n\
                      environment = { MODE = \"{name}\", B = \"2\" }\n\n[[run]]\nname = \"All\"\nruns = [\"Serve\"]\n";
        crate::testing::outlives(&[sample], 0x2017, |text| {
            let _ = read(&String::from_utf8_lossy(text), &place).is_ok();
        });
    }
}
