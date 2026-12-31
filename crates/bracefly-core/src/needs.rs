//! What runs, formats and debugs each language on this computer, and what of it is
//! missing, for the page of the settings. It goes by the same functions as a
//! start, a debugger and the formatting do, for a file as it could lie in the
//! folder of the window, so that the page says what would happen there.
//!
//! [`look`] only looks at files, and that can take a moment, so it is for a
//! thread. What only a program itself can say, such as its version, it is asked
//! once by [`Answers`]. None that belongs to the project is started for that,
//! because nobody allowed it yet.

use std::cell::LazyCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use crate::debug::debuggers::Debugger;
use crate::debug::plan::{Missing, Plan, Surroundings};
use crate::debug::projects;
use crate::debug::start::Start;
use crate::formatting::choice::{self, By, Choice, Known, Subject};
use crate::formatting::tools::Tool;
use crate::indentation::Level;
use crate::lang::{self, Language};
use crate::near;
use crate::programs::sources::Source;
use crate::programs::{Environment, virtual_python};
use crate::streams;
use crate::terminal::Launch;
use crate::ui::Starter;

/// What a language needs a program for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Purpose {
    Run,
    Format,
    Debug,
}

/// Whose a program is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Whose {
    /// The first one in the search path.
    Computer,
    /// The project in the window brings it along.
    Project,
    /// The settings name it.
    Settings,
}

/// What there is of a program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum State {
    There(PathBuf, Whose),
    /// The settings name this one, and it is not there.
    Wrong(String),
    Missing(Source),
    /// It needs this program first, which is missing.
    Waits(String),
    /// The editor does it by itself.
    Itself,
}

/// A program that a language needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Need {
    pub(crate) purpose: Purpose,
    /// What it is called; for one that is missing all names that would do.
    pub(crate) names: Vec<String>,
    /// What the settings call it; `None` for one that is no program of its own.
    pub(crate) key: Option<String>,
    pub(crate) state: State,
    /// Its version, once it said that.
    pub(crate) version: Option<String>,
    /// How a file and a project run with it, as somebody would type it; nothing for
    /// what is not the first program of a language.
    pub(crate) file: Vec<String>,
    pub(crate) projects: &'static [&'static str],
    /// The module of Python that it is.
    module: Option<String>,
    /// How one gets it, where only its answer tells that it is missing.
    source: Source,
}

impl Need {
    /// One for `purpose` that says nothing yet.
    const fn of(purpose: Purpose) -> Self {
        Self {
            purpose,
            names: Vec::new(),
            key: None,
            state: State::Itself,
            version: None,
            file: Vec::new(),
            projects: &[],
            module: None,
            source: Source {
                install: None,
                page: None,
                place: None,
            },
        }
    }
}

/// Languages that need the same programs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) languages: Vec<Language>,
    /// Whether their files run.
    pub(crate) runs: bool,
    /// The names of the tools and the debuggers that the editor knows for them.
    pub(crate) helpers: Vec<String>,
}

/// What is known when somebody looks.
pub(crate) struct Around {
    /// The programs of the computer, best with a list of them, because many are
    /// looked for.
    pub(crate) environment: Environment,
    /// The folder of the window.
    pub(crate) root: PathBuf,
    /// The tools for formatting of the user and of the program, and all debuggers.
    pub(crate) tools: (Vec<Tool>, Vec<Tool>),
    pub(crate) debuggers: Vec<Debugger>,
    /// Where the debuggers of the user lie.
    pub(crate) folder: Option<PathBuf>,
    pub(crate) is_macos: bool,
}

/// A file in `language` as it could lie in `folder`; `None` for a language that has
/// no files of its own.
fn file_in(folder: &Path, language: Language) -> Option<PathBuf> {
    let definition = language.definition();
    let mut endings = definition.run.only.iter().chain(definition.extensions);
    let ending = endings.next()?;
    Some(folder.join(format!("main.{ending}")))
}

/// The languages in rows: first those whose files run, and then those that a tool
/// formats, each by their names. Languages with the same tools and debuggers share
/// a row.
pub(crate) fn rows(tools: (&[Tool], &[Tool]), debuggers: &[Debugger]) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for language in lang::offered() {
        let id = language.id();
        let runs = !language.definition().run.steps.is_empty();
        let is_own = |languages: &[String]| languages.iter().any(|own| own == id);
        let tools = tools.0.iter().chain(tools.1);
        let tools = tools.filter(|tool| is_own(&tool.languages));
        let mut helpers: Vec<String> = tools.map(|tool| tool.name.clone()).collect();
        let known = debuggers.iter().filter(|own| is_own(&own.languages));
        helpers.extend(known.map(|debugger| debugger.name.clone()));
        if (helpers.is_empty() && !runs) || file_in(Path::new(""), language).is_none() {
            continue;
        }
        // JSON is formatted by the editor itself.
        let is_json = choice::is_json(id);
        let is_like = |row: &&mut Row| {
            let of_json = row.languages.iter().any(|own| choice::is_json(own.id()));
            !helpers.is_empty() && (row.runs, of_json, &row.helpers) == (runs, is_json, &helpers)
        };
        if let Some(row) = rows.iter_mut().find(is_like) {
            row.languages.push(language);
        } else {
            rows.push(Row {
                languages: vec![language],
                runs,
                helpers,
            });
        }
    }
    rows.sort_by_key(|row| !row.runs);
    rows
}

impl Around {
    /// Whose the program at `path` is, which the editor calls `key`. Of a project
    /// comes only the Python of its virtual environment here: the folder of the window
    /// can be one in which all programs of the user lie.
    fn whose(&self, key: &str, path: &Path) -> Whose {
        let is = |own: Option<PathBuf>| own.as_deref() == Some(path);
        if is(virtual_python(&self.root, &self.root)) {
            Whose::Project
        } else if self.environment.named(key).is_some() && is(self.environment.find(key)) {
            Whose::Settings
        } else {
            Whose::Computer
        }
    }

    /// The need for the program that the editor calls `key`, or for the one that a
    /// name in braces stands for.
    fn need(&self, word: &str) -> Need {
        let key = word.trim_matches(['{', '}']).to_owned();
        let environment = &self.environment;
        let path = if word.starts_with('{') {
            environment.tool(&key, &self.root, &self.root)
        } else {
            environment.find(&key)
        };
        let names = environment.names_of(&key);
        let source = environment.source_of(&names);
        let (names, state) = match (path, environment.named(&key)) {
            (Some(path), _) => {
                let stem = path.file_stem().unwrap_or(path.as_os_str());
                let name = stem.to_string_lossy().into_owned();
                let whose = self.whose(&key, &path);
                (vec![name], State::There(path, whose))
            }
            (None, Some(program)) => (names, State::Wrong(program.to_owned())),
            (None, None) => (names, State::Missing(source.clone())),
        };
        Need {
            names,
            key: Some(key),
            state,
            source,
            ..Need::of(Purpose::Run)
        }
    }

    /// The need of the windows for `git`, which belongs to no language.
    pub(crate) fn git(&self) -> Need {
        self.need("git")
    }

    /// What runs a file in `language`: the programs of its commands, but not the one
    /// that they build.
    fn running(&self, language: Language) -> Vec<Need> {
        let start = file_in(&self.root, language);
        let Some(start) = start.and_then(|file| Start::of_file(&file, language)) else {
            return Vec::new();
        };
        let programs = start.run.iter().filter_map(|words| words.first());
        let programs = programs.filter(|word| !word.contains("{built}"));
        let mut needs: Vec<Need> = programs.map(|word| self.need(word)).collect();
        if let Some(first) = needs.first_mut() {
            first.file = start.told(&self.root);
            first.projects = projects::told(language.id());
        }
        needs
    }

    /// What formats one.
    fn formatting(&self, language: Language, known: &Known) -> Option<Need> {
        let subject = Subject {
            language: language.id(),
            is_prose: language.definition().is_prose,
            file: file_in(&self.root, language)?,
            level: Level::Spaces(4),
            root: self.root.clone(),
        };
        let mut tools = self.tools.0.iter().chain(&self.tools.1);
        let mut key_of = |name: &str| tools.find(|tool| tool.name == name)?.program();
        let (name, key, state) = match choice::choose(&subject, known) {
            Choice::Nothing => return None,
            Choice::Itself => (String::new(), None, State::Itself),
            Choice::Tool(order) => {
                let key = key_of(&order.name);
                let is_brought = order.foreign.is_some_and(|foreign| foreign.by == By::Tool);
                let whose = if is_brought {
                    Whose::Project
                } else {
                    self.whose(key.as_deref().unwrap_or_default(), &order.program)
                };
                (order.name, key, State::There(order.program, whose))
            }
            Choice::Missing(name, source) => {
                let key = key_of(&name);
                (name, key, State::Missing(source))
            }
            Choice::Named(key, program) => {
                let own = tools.find(|tool| tool.program().as_ref() == Some(&key));
                let name = own.map_or_else(|| key.clone(), |tool| tool.name.clone());
                (name, Some(key), State::Wrong(program))
            }
        };
        Some(Need {
            names: vec![name],
            key,
            state,
            ..Need::of(Purpose::Format)
        })
    }

    /// What stops one at breakpoints; `running` has what runs it.
    fn debugging(&self, language: Language, running: &[Need]) -> Option<Need> {
        let start = Start::of_file(&file_in(&self.root, language)?, language)?;
        let around = Surroundings {
            root: self.root.clone(),
            environment: self.environment.clone(),
            debuggers: self.folder.clone(),
            is_macos: self.is_macos,
        };
        let debugger = self.debuggers.iter().find(|own| own.can_start(&start))?;
        let key = debugger.program().filter(|own| {
            let is_it = |need: &Need| need.key.as_ref() == Some(own);
            !running.iter().any(is_it)
        });
        let (mut module, mut from) = (None, Source::default());
        let found = Plan::debugger_for(start, around, std::slice::from_ref(debugger));
        let state = match found {
            Err(Missing::Language | Missing::System(_)) => return None,
            Err(Missing::Debugger(_, source)) => State::Missing(source),
            Err(Missing::Program(names, _)) => State::Waits(names.join(", ")),
            Err(Missing::Named(name, program)) if Some(&name) == key.as_ref() => {
                State::Wrong(program)
            }
            Err(Missing::Named(name, _)) => State::Waits(name),
            Ok((order, source)) => {
                let is_module = order.arguments.first().is_some_and(|word| word == "-m");
                if let Some(name) = order.arguments.get(1).filter(|_| is_module) {
                    let name = name.split('.').next().unwrap_or(name);
                    module = Some(name.to_owned());
                    from = source;
                }
                // One that another program runs lies in the folder of the debuggers.
                let is_own = |word: &&String| {
                    let folder = self.folder.as_deref();
                    folder.is_some_and(|folder| Path::new(word).starts_with(folder))
                };
                let own = order.arguments.iter().find(is_own).map(PathBuf::from);
                let path = own.unwrap_or(order.program);
                let whose = self.whose(key.as_deref().unwrap_or_default(), &path);
                State::There(path, whose)
            }
        };
        Some(Need {
            names: vec![debugger.name.clone()],
            key,
            state,
            module,
            source: from,
            ..Need::of(Purpose::Debug)
        })
    }
}

/// What the languages of each of `rows` need, and what of it is there.
pub(crate) fn look(rows: &[Row], around: &Around) -> Vec<Vec<Need>> {
    let environment = around.environment.clone();
    let known = Known {
        own: around.tools.0.clone(),
        built_in: around.tools.1.clone(),
        environment: LazyCell::new(Box::new(move || environment)),
        is_macos: around.is_macos,
    };
    let of = |row: &Row| {
        let mut needs: Vec<Need> = Vec::new();
        for language in &row.languages {
            for mut need in around.running(*language) {
                if needs.iter().any(|own| own.key == need.key) {
                    continue;
                }
                // What both start alike is told once.
                if needs.iter().any(|own| own.projects == need.projects) {
                    need.projects = &[];
                }
                needs.push(need);
            }
        }
        // They have the same tools and debuggers.
        let first = row.languages.first().copied();
        let debugging = first.and_then(|language| around.debugging(language, &needs));
        needs.extend(first.and_then(|language| around.formatting(language, &known)));
        needs.extend(debugging);
        needs
    };
    rows.iter().map(of).collect()
}

/// How long a program has to say its version, and how much of that is read.
const PATIENCE: Duration = Duration::from_secs(10);
const MOST: u64 = 8 * 1024;
/// How many are asked at once.
const AT_ONCE: usize = 4;

/// A program with the time of its last change, and its arguments.
type Question = (PathBuf, Option<SystemTime>, Vec<String>);
/// What it wrote, and whether it ended well; `None` when it did not start or did not
/// come to its end.
type Answer = Option<(String, bool)>;

/// What programs said, by their file as it was then and what they were asked.
#[derive(Debug, Default)]
pub(crate) struct Answers(Mutex<Vec<(Question, Answer)>>);

/// What the program called `name` is asked for its version; `None` for one that has
/// no such question.
fn question_for(name: &str) -> Option<&'static str> {
    Some(match name.to_ascii_lowercase().as_str() {
        "go" => "version",
        "lua" => "-v",
        "kotlinc" => "-version",
        // That of Windows would run it as a command.
        "powershell" => return None,
        _ => "--version",
    })
}

/// The version that a program said with `text`: at most two numbers of it, and only
/// one where the second is zero.
fn version_in(text: &str) -> Option<String> {
    let numbers = |word: &str| -> Vec<String> {
        let start = word.find(|sign: char| sign.is_ascii_digit());
        let word = start.map_or("", |start| &word[start..]);
        let end = word.find(|sign: char| !sign.is_ascii_digit() && sign != '.');
        let word = &word[..end.unwrap_or(word.len())];
        { word.split('.') }
            .take_while(|part| !part.is_empty())
            .map(str::to_owned)
            .collect()
    };
    // A number with a point is one; one without stands alone.
    let words = || text.split_whitespace();
    let with_point = words().map(numbers).find(|parts| parts.len() > 1);
    let is_alone = |word: &&str| word.bytes().all(|byte| byte.is_ascii_digit());
    let parts = with_point.or_else(|| words().find(is_alone).map(numbers))?;
    Some(match parts.as_slice() {
        [first, second, ..] if second != "0" => format!("{first}.{second}"),
        [first, ..] => first.clone(),
        [] => return None,
    })
}

/// The version of the Python at `path` in a virtual environment, which says it in a
/// file.
fn version_of_virtual(path: &Path) -> Option<String> {
    let file = path.ancestors().nth(2)?.join("pyvenv.cfg");
    let text = near::read_text(&file)?;
    let line = text.lines().find(|line| line.starts_with("version"))?;
    version_in(line.split_once('=')?.1)
}

/// Whether the virtual environment of the Python at `path` has `module`.
fn has_module(path: &Path, module: &str) -> bool {
    let Some(home) = path.ancestors().nth(2) else {
        return false;
    };
    let lib = home.join("lib");
    let mut folders = near::entries(&lib).chain([home.join("Lib")]);
    folders.any(|folder| {
        near::reached(&folder, "site-packages").is_some_and(|own| near::exists(&own.join(module)))
    })
}

/// What the program at `path` is asked with `arguments`.
fn question(path: &Path, arguments: &[&str]) -> Question {
    let time = fs::metadata(path).and_then(|file| file.modified()).ok();
    let arguments = arguments.iter().map(|word| (*word).to_owned()).collect();
    (path.to_path_buf(), time, arguments)
}

impl Need {
    /// What its program is asked: whether Python has the module that it is, or the
    /// version of what runs a language. `None` for one of the project.
    fn question(&self) -> Option<Question> {
        let State::There(path, Whose::Computer | Whose::Settings) = &self.state else {
            return None;
        };
        if let Some(module) = &self.module {
            return Some(question(path, &["-c", &format!("import {module}")]));
        }
        let name = path.file_stem()?.to_string_lossy().into_owned();
        let asked = question_for(&name).filter(|_| self.purpose == Purpose::Run)?;
        Some(question(path, &[asked]))
    }

    /// Takes `answer`, or what the files of the project say.
    fn learn(&mut self, answer: Option<Answer>) {
        let State::There(path, whose) = &self.state else {
            return;
        };
        let is_foreign = *whose == Whose::Project;
        // One that nobody could ask shows with the start.
        let is_bad = matches!(answer, Some(Some((_, false))));
        if let Some(module) = &self.module {
            if is_bad || is_foreign && !has_module(path, module) {
                self.state = State::Missing(self.source.clone());
            }
        } else if self.purpose == Purpose::Run {
            // Windows has an entry for Python that only leads to its Store, and no
            // file stands behind it.
            if is_bad && !path.is_file() {
                self.state = State::Missing(self.source.clone());
                return;
            }
            let said = answer.flatten().filter(|(_, is_well)| *is_well);
            let said = said.and_then(|(text, _)| version_in(&text));
            self.version = said.or_else(|| version_of_virtual(path).filter(|_| is_foreign));
        }
    }
}

impl Answers {
    fn known(&self) -> MutexGuard<'_, Vec<(Question, Answer)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Tells `needs` what is known of them; returns whether a program is to be asked
    /// something yet.
    pub(crate) fn tell(&self, needs: &mut [Vec<Need>]) -> bool {
        let known = self.known();
        let mut is_open = false;
        for need in needs.iter_mut().flatten() {
            let question = need.question();
            let answer = question.as_ref().and_then(|question| {
                let answer = known.iter().find(|(own, _)| own == question);
                answer.map(|(_, answer)| answer.clone())
            });
            is_open |= question.is_some() && answer.is_none();
            need.learn(answer);
        }
        is_open
    }

    /// Asks the programs in `needs` what is not known yet, a few at once, and tells
    /// them.
    pub(crate) fn ask(&self, needs: &mut [Vec<Need>], around: &Environment, starter: &Starter) {
        let mut open: Vec<Question> = Vec::new();
        for question in needs.iter().flatten().filter_map(Need::question) {
            let is_known = self.known().iter().any(|(own, _)| *own == question);
            if !is_known && !open.contains(&question) {
                open.push(question);
            }
        }
        let variables = around.variables.iter();
        let variables = variables.map(|(name, value)| (name.clone(), Some(value.clone())));
        // They are asked in the folder for temporary files, in which anything can lie:
        // neither Python nor the command prompt looks there for a part of theirs.
        let safe = ["PYTHONSAFEPATH", "NoDefaultCurrentDirectoryInExePath"];
        let safe = safe.map(|name| (name.to_owned(), Some("1".to_owned())));
        let variables: Vec<_> = variables.chain(safe).collect();
        let next = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..AT_ONCE.min(open.len()) {
                scope.spawn(|| {
                    while let Some(question) = open.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let answer = answer(question, &variables, starter);
                        let mut known = self.known();
                        // A program that changed says something else.
                        let is_old =
                            |own: &Question| (&own.0, &own.2) == (&question.0, &question.2);
                        known.retain(|(own, _)| !is_old(own));
                        known.push((question.clone(), answer));
                    }
                });
            }
        });
        self.tell(needs);
    }
}

/// Starts the program of `question` and gathers what it says.
fn answer(
    (program, _, arguments): &Question,
    variables: &[(String, Option<String>)],
    starter: &Starter,
) -> Answer {
    let arguments: Vec<_> = arguments.iter().map(std::ffi::OsString::from).collect();
    let running = starter(&Launch {
        program,
        arguments: &arguments,
        is_shell: false,
        folder: Some(&std::env::temp_dir()),
        variables,
        size: None,
    });
    let said = streams::gather(running.ok()?, |_| {}, MOST, PATIENCE);
    let said = said.ok()??;
    // Some say it where errors stand.
    let is_empty = said.output.iter().all(u8::is_ascii_whitespace);
    let text = if is_empty { &said.errors } else { &said.output };
    Some((String::from_utf8_lossy(text).into_owned(), said.code == 0))
}

#[cfg(test)]
mod tests;
