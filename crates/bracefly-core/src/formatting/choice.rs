//! Which tool formats a file: the one that the user describes for its language,
//! or else the one that its project uses or brings along, or else one of the
//! computer. Looking for programs can take a moment, above all where a drive is
//! slow, so this is for a thread.

use std::cell::LazyCell;
use std::path::{Path, PathBuf};

use super::tools::{Pattern, Tool};
use crate::debug::projects;
use crate::debug::start::read_small;
use crate::indentation::Level;
use crate::near::{self, Content};
use crate::programs::Environment;
use crate::programs::command;
use crate::programs::sources::Source;

/// Where the package managers of the languages put the programs of a project.
const PLACES: [&str; 6] = [
    "node_modules/.bin",
    ".venv/Scripts",
    ".venv/bin",
    "venv/Scripts",
    "venv/bin",
    "vendor/bin",
];

/// What every tool finds in its environment: messages without colours, texts in
/// UTF-8, and nothing of the project that would run unasked. The command prompt
/// and Python would otherwise look into the current folder for programs and
/// modules, and rustup would load a missing version of Rust from the network.
const VARIABLES: [(&str, &str); 5] = [
    ("NO_COLOR", "1"),
    ("PYTHONUTF8", "1"),
    ("PYTHONSAFEPATH", "1"),
    ("NoDefaultCurrentDirectoryInExePath", "1"),
    ("RUSTUP_AUTO_INSTALL", "0"),
];

/// A text that is to be formatted.
#[derive(Clone, Debug)]
pub(crate) struct Subject {
    /// The word of its language.
    pub(crate) language: &'static str,
    /// Whether that is prose, in which an indentation means something else.
    pub(crate) is_prose: bool,
    /// Its file, or the one that it could have.
    pub(crate) file: PathBuf,
    /// A level of its indentation.
    pub(crate) level: Level,
    /// The folder of the window, or that of the file.
    pub(crate) root: PathBuf,
}

/// What programs find around them, asked for when somebody needs it.
pub(crate) type Surroundings = LazyCell<Environment, Box<dyn FnOnce() -> Environment>>;

/// What is known of the tools and of the computer.
pub(crate) struct Known {
    /// The tools of the user, and those of the program.
    pub(crate) own: Vec<Tool>,
    pub(crate) built_in: Vec<Tool>,
    pub(crate) environment: Surroundings,
    pub(crate) is_macos: bool,
}

/// What formats a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    /// The editor itself.
    Itself,
    Tool(Order),
    /// This tool, which is not there.
    Missing(String, Source),
    /// The settings name another program for this one, and that is not there.
    Named(String, String),
    /// Nothing that the editor knows of.
    Nothing,
}

/// A tool that is ready to start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Order {
    pub(crate) name: String,
    pub(crate) program: PathBuf,
    pub(crate) arguments: Vec<String>,
    /// The folder that it runs in, and what its environment gets.
    pub(crate) folder: PathBuf,
    pub(crate) variables: Vec<(String, Option<String>)>,
    /// The numbers besides zero with which it ends when all went well.
    pub(crate) codes: Vec<i32>,
    /// What of a project runs with it, if anything does.
    pub(crate) foreign: Option<Foreign>,
}

/// Something of a project that runs when a text is formatted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Foreign {
    /// The folder of the project, for which the user is asked once.
    pub(crate) folder: PathBuf,
    /// The tool, or its configuration.
    pub(crate) path: PathBuf,
    pub(crate) by: By,
}

/// What of a project the user is asked about before a tool runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum By {
    /// The tool itself.
    Tool,
    /// A file of its settings that can have it run programs.
    Programs,
    /// One that can have it go to another computer, where Windows signs in by itself.
    Paths,
}

/// A file of a project that says something of a tool.
#[derive(Clone, Debug)]
struct Mark {
    /// The folder of the project in which it was looked for.
    folder: PathBuf,
    /// The file itself, which can lie in a folder in that one, as `.config`.
    path: PathBuf,
}

/// The setting by which a tool takes over those of another file, by the name of its program.
/// That one can take over others in turn, and its path can be written in many ways, so
/// nobody follows it here.
const TAKE_OVER: [(&str, &str); 4] = [
    ("biome", "extends"),
    ("clang-format", "inheritparentconfig"),
    ("dart", "include"),
    ("ruff", "extend"),
];
/// How JSON, TOML and YAML begin the number of a letter.
const LETTERS: [&str; 3] = ["\\u", "\\U", "\\x"];
/// How they go on in the next line, and how some tools take in a variable. Both can part what
/// belongs together.
const PARTS: [&str; 3] = ["\\\n", "\\\r\n", "${"];

/// Whether the settings `text` of the tool `program` can have it go to another computer: they
/// name a path there, take over what nobody has looked at, or say something in a way that
/// hides it.
fn can_lead_away(program: &str, text: &str) -> bool {
    let is_part = |sign: char| sign.is_alphanumeric() || "-_".contains(sign);
    let small = text.to_ascii_lowercase();
    let mut own = TAKE_OVER.iter().filter(|(tool, _)| *tool == program);
    let takes_over = own.any(|(_, word)| {
        small.match_indices(word).any(|(at, _)| {
            let before = small[..at].chars().next_back();
            let behind = small[at + word.len()..].trim_start_matches(['"', '\'', ' ', '\t']);
            let value = behind.strip_prefix(['=', ':']).map(str::trim_start);
            // One of a package lies where the list of these says, which is looked at as well.
            let is_other = value.is_some_and(|value| {
                let value = value.trim_start_matches(['"', '\'']);
                program != "dart" || !value.starts_with("package:")
            });
            is_other && !before.is_some_and(is_part)
        })
    });
    let hides = LETTERS.iter().chain(&PARTS).any(|own| text.contains(own));
    takes_over || hides || near::names_another(text)
}

/// What is looked at for one text.
struct Look<'a> {
    subject: &'a Subject,
    known: &'a Known,
    /// The folder of the file and those above it.
    folders: Vec<&'a Path>,
    /// The folders with programs of the project.
    places: Vec<PathBuf>,
}

/// Whether a text in the language `id` is JSON, which needs no tool.
pub(crate) fn is_json(id: &str) -> bool {
    matches!(id, "json" | "jsonc")
}

/// The tool for `subject`.
pub(crate) fn choose(subject: &Subject, known: &Known) -> Choice {
    let folders: Vec<&Path> = subject.file.ancestors().skip(1).collect();
    let places = folders.iter().flat_map(|folder| {
        let place = |place: &&str| -> Option<PathBuf> {
            let place = near::reached(folder, place).filter(|place| place.is_dir())?;
            Some(place.components().collect())
        };
        PLACES.iter().filter_map(place)
    });
    let look = Look {
        subject,
        known,
        places: places.collect(),
        folders,
    };
    look.choose()
}

impl Look<'_> {
    fn choose(&self) -> Choice {
        let of = |tools: &'_ [Tool]| -> Vec<Tool> {
            let is_for = |tool: &&Tool| {
                let system = tool.system;
                let is_here = system.is_none_or(|system| system.is_it(self.known.is_macos));
                let language = self.subject.language;
                is_here && tool.languages.iter().any(|own| own == language)
            };
            tools.iter().filter(is_for).cloned().collect()
        };
        let is_json = is_json(self.subject.language);
        if let Some(own) = of(&self.known.own).first() {
            return self.order(own, None).unwrap_or_else(|| self.missing(own));
        }
        let mut tools = of(&self.known.built_in);
        let mark = |tool: &Tool| Some((tool.clone(), self.file_of(&tool.files, false)?));
        let marked: Vec<(Tool, Mark)> = tools.iter().filter_map(mark).collect();
        let order = |(tool, mark): &(Tool, Mark)| self.order(tool, Some(mark));
        if let Some(found) = marked.iter().find_map(order) {
            return found;
        }
        if let Some((tool, _)) = marked.first().filter(|_| !is_json) {
            return self.missing(tool);
        }
        tools.retain(|tool| !tool.is_only_with_files);
        let found: Vec<Choice> = tools
            .iter()
            .filter_map(|tool| self.order(tool, None))
            .collect();
        let is_brought = |choice: &&Choice| match choice {
            Choice::Tool(order) => {
                { order.foreign.as_ref() }.is_some_and(|foreign| foreign.by == By::Tool)
            }
            _ => false,
        };
        if let Some(brought) = found.iter().find(is_brought) {
            return brought.clone();
        }
        if is_json {
            return Choice::Itself;
        }
        let first = found.into_iter().next();
        first.unwrap_or_else(|| {
            tools
                .first()
                .map_or(Choice::Nothing, |tool| self.missing(tool))
        })
    }

    /// The words of `line`; `None` when a name in it stands for nothing.
    fn filled(&self, line: &str) -> Option<Vec<String>> {
        let value = |name: &str| self.value(name);
        let words = command::words(line).into_iter();
        words
            .map(|word| command::filled(&word, &value).ok())
            .collect()
    }

    fn missing(&self, tool: &Tool) -> Choice {
        let environment = &self.known.environment;
        if let Some(name) = tool.program()
            && let Some(program) = environment.named(&name)
        {
            return Choice::Named(name, program.to_owned());
        }
        let commands = tool.install.iter().filter_map(|line| self.filled(line));
        let source = environment.source(commands.collect(), tool.page.clone());
        Choice::Missing(tool.name.clone(), source)
    }

    /// The nearest file that one of `patterns` means. Where the user is to be asked about
    /// what it could run, one that `can_be` meant counts as well: one that is not read
    /// here, but perhaps by the tool, and one that writes some of its letters in another
    /// way.
    fn file_of(&self, patterns: &[Pattern], can_be: bool) -> Option<Mark> {
        let is_it = |path: &Path, pattern: &Pattern| {
            let Some(content) = &pattern.content else {
                return near::is_file(path) || can_be && Content::is_at(path);
            };
            match read_small(path) {
                Content::Bytes(bytes) => {
                    let text = String::from_utf8_lossy(&bytes);
                    let has_letters = || LETTERS.iter().any(|letter| text.contains(letter));
                    text.contains(content.as_str()) || can_be && has_letters()
                }
                Content::Nothing => false,
                Content::Unread => can_be,
            }
        };
        self.folders.iter().find_map(|folder| {
            let mark = |path: PathBuf| Mark {
                folder: folder.to_path_buf(),
                path,
            };
            let mut plain = patterns.iter().filter(|pattern| pattern.is_plain());
            let plain = plain.find_map(|pattern| {
                let path: PathBuf = folder.join(&pattern.name).components().collect();
                // A folder in the name can be a link to another computer.
                let is_near = near::reached(folder, &pattern.name).is_some();
                let is_meant = if is_near {
                    is_it(&path, pattern)
                } else {
                    can_be
                };
                is_meant.then_some(path)
            });
            if let Some(path) = plain {
                return Some(mark(path));
            }
            let others: Vec<_> = patterns
                .iter()
                .filter(|pattern| !pattern.is_plain())
                .collect();
            if others.is_empty() {
                return None;
            }
            let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
            let mut paths: Vec<PathBuf> = Vec::new();
            for entry in entries {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                let mut fitting = others.iter().filter(|pattern| pattern.fits(&name));
                if fitting.any(|pattern| is_it(&entry.path(), pattern)) {
                    paths.push(entry.path());
                }
            }
            // The system gives them in no order that means anything.
            paths.into_iter().min().map(mark)
        })
    }

    /// The program called `name`: one of the project, or else one of the
    /// computer.
    fn program(&self, name: &str) -> Option<PathBuf> {
        let environment = &self.known.environment;
        if name.contains(['/', '\\']) {
            return environment.find(name);
        }
        let find = |place: &PathBuf| environment.find(&place.join(name).to_string_lossy());
        let mut brought = self.places.iter().filter_map(find);
        brought.next().or_else(|| environment.find(name))
    }

    /// `tool` ready to start; `None` when its program is not there. `mark` is
    /// the file that says that the project uses it.
    fn order(&self, tool: &Tool, mark: Option<&Mark>) -> Option<Choice> {
        let (program, mut arguments) = tool.commands.iter().find_map(|line| {
            let mut words = self.filled(line)?;
            let program = self.program(words.first()?)?;
            words.remove(0);
            Some((program, words))
        })?;
        // One of the user can have files as well.
        let mark = mark.cloned().or_else(|| self.file_of(&tool.files, false));
        if mark.is_none() && !self.subject.is_prose {
            let (width, extras) = match self.subject.level {
                Level::Spaces(width) => (width, &tool.spaces),
                Level::Tab(width) => (width, &tool.tabs),
            };
            let extra = extras.iter().find(|extra| extra.is_for(width));
            let more = extra
                .and_then(|extra| self.filled(&extra.line))
                .unwrap_or_default();
            // Before what stands for the input.
            let end =
                arguments.len() - usize::from(arguments.last().is_some_and(|last| last == "-"));
            arguments.splice(end..end, more);
        }
        let folder = mark.as_ref().map(|mark| mark.folder.as_path());
        let folder =
            folder.unwrap_or_else(|| self.folders.first().copied().unwrap_or(&self.subject.root));
        let environment = &self.known.environment;
        let own = environment.variables.iter();
        let safe = VARIABLES.map(|(name, value)| (name.to_owned(), Some(value.to_owned())));
        let variables = own.map(|(name, value)| (name.clone(), Some(value.clone())));
        let variables = variables.chain(environment.path_for_others());
        Some(Choice::Tool(Order {
            foreign: self.foreign(&program, tool),
            name: tool.name.clone(),
            program,
            arguments,
            folder: folder.to_path_buf(),
            variables: variables.chain(safe).collect(),
            codes: tool.codes.clone(),
        }))
    }

    /// What of a project runs when `program` does, that of `tool`.
    fn foreign(&self, program: &Path, tool: &Tool) -> Option<Foreign> {
        let is_brought = |place: &&PathBuf| program.starts_with(place);
        let (path, by) = if self.places.iter().any(|place| is_brought(&place)) {
            (program.to_path_buf(), By::Tool)
        } else if let Some(mark) = self.file_of(&tool.programs, true) {
            (mark.path, By::Programs)
        } else {
            (self.leading_away(tool)?, By::Paths)
        };
        // The folder of the window, or that in which it lies.
        let root = Some(self.subject.root.as_path()).filter(|root| path.starts_with(root));
        let mut above = self
            .folders
            .iter()
            .copied()
            .filter(|folder| path.starts_with(folder));
        let folder = root.or_else(|| above.next())?;
        Some(Foreign {
            folder: folder.to_path_buf(),
            path,
            by,
        })
    }

    /// The nearest file with settings of `tool` that can have it go to another computer, or
    /// that lies on one itself.
    fn leading_away(&self, tool: &Tool) -> Option<PathBuf> {
        /// What Dart reads. It says of no project that this uses the tool. The second one has
        /// the folders of the packages, by whose names the first one can take over settings.
        const OF_DART: [&str; 2] = ["analysis_options.yaml", ".dart_tool/package_config.json"];
        let program = tool.program().unwrap_or_default();
        let files = tool.files.iter().filter(|pattern| pattern.is_plain());
        let mut names: Vec<&str> = files.map(|pattern| pattern.name.as_str()).collect();
        if program == "dart" {
            names.extend(OF_DART);
        }
        self.folders.iter().find_map(|folder| {
            names.iter().find_map(|name| {
                let leads_away = match near::reached(folder, name).map(|path| read_small(&path)) {
                    Some(Content::Bytes(bytes)) => {
                        can_lead_away(&program, &String::from_utf8_lossy(&bytes))
                    }
                    Some(Content::Nothing) => false,
                    Some(Content::Unread) | None => true,
                };
                leads_away.then(|| folder.join(name).components().collect())
            })
        })
    }

    /// What `name` in braces stands for.
    fn value(&self, name: &str) -> Option<String> {
        let folder = self.folders.first().copied().unwrap_or(&self.subject.root);
        match name {
            "file" => Some(self.subject.file.to_string_lossy().into_owned()),
            "folder" => Some(folder.to_string_lossy().into_owned()),
            "width" => match self.subject.level {
                Level::Spaces(width) | Level::Tab(width) => Some(width.to_string()),
            },
            "edition" => Some(projects::edition(folder)),
            "python" => {
                let python = self
                    .known
                    .environment
                    .tool(name, folder, &self.subject.root)?;
                Some(python.to_string_lossy().into_owned())
            }
            other => self.known.environment.variable(other),
        }
    }
}

#[cfg(test)]
mod tests;
