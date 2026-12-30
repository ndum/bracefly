//! What a start comes to on this computer: the programs behind its commands,
//! the debugger for it, and what each of them is told. Looking for programs
//! can take a moment, above all where a drive is slow, so this is for a thread.

use std::fs;
use std::hash::{BuildHasher as _, Hasher as _, RandomState};
use std::io;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::client::Kind;
use super::debuggers::{self, Debugger, Given};
use super::line::Address;
use super::start::{Start, Words};
use crate::json::Json;
use crate::near;
use crate::programs::command;
use crate::programs::sources::Source;
use crate::programs::{Environment, needs_shell, usual_name};

/// A command whose program is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Order {
    pub(crate) program: PathBuf,
    pub(crate) arguments: Words,
    /// The command as somebody would type it.
    pub(crate) shown: String,
}

/// Why something cannot be started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Missing {
    /// There is no program of one of these names, and how one gets it.
    Program(Vec<String>, Source),
    /// The settings name another one for this program, and that is not there.
    Named(String, String),
    /// This debugger is not there.
    Debugger(String, Source),
    /// No debugger is known for the language of the start.
    Language,
    /// The system does not let the editor write where a compiler puts its
    /// program, or gives no port.
    System(String),
}

/// What is known when something is about to start.
#[derive(Clone, Debug, Default)]
pub(crate) struct Surroundings {
    /// The folder of the window or that of the file.
    pub(crate) root: PathBuf,
    pub(crate) environment: Environment,
    /// Where the debuggers of the user are described.
    pub(crate) debuggers: Option<PathBuf>,
    pub(crate) is_macos: bool,
}

/// A start with its programs.
#[derive(Clone, Debug)]
pub(crate) struct Plan {
    pub(crate) start: Start,
    around: Surroundings,
    /// The program that a compiler makes, without an ending.
    built: PathBuf,
    address: Option<Address>,
    /// The folder of the socket, if the debugger has one.
    socket: Option<Arc<OwnFolder>>,
    /// What runs in the terminal, one after the other: to the end what builds
    /// the program and the program itself, or for a debugger what builds it.
    pub(crate) steps: Vec<Order>,
    /// What says where the program is that was built.
    pub(crate) find: Option<Order>,
    pub(crate) debugger: Option<(Debugger, Order)>,
    /// The command that starts the program itself, with which the debugger goes
    /// along.
    script: Option<Order>,
}

/// A number for `path` that tells it from others in the folder of the programs
/// that were built.
fn number_of(path: &Path) -> u64 {
    // FNV-1a, which gives the same number in every run of the editor.
    let bytes = path.as_os_str().as_encoded_bytes().iter();
    bytes.fold(0xCBF2_9CE4_8422_2325, |number, byte| {
        (number ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01B3)
    })
}

/// The names in braces for the folder where the debuggers of the user lie, and
/// for the program that a compiler makes.
const DEBUGGERS: &str = "{debuggers}";
const BUILT: &str = "{built}";

/// Whose command it is, which says what a name in braces is that stands for
/// nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Whose {
    /// That of a start, where it means itself, as in `awk '{print}'`.
    Start,
    /// That of a debugger, which is not for this computer then.
    Debugger,
}

/// How a debugger can be talked with other than over its pipes. Its command has the name
/// in braces for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// At a port, which every user of the computer can reach.
    Port,
    /// At a socket in a folder of the user, which Windows does not have.
    Socket,
    /// At a named pipe of Windows.
    Pipe,
}

/// Each with its name in braces.
const WAYS: [(&str, Way); 3] = [
    ("{pipe}", Way::Pipe),
    ("{socket}", Way::Socket),
    ("{port}", Way::Port),
];

/// What gives an address for a debugger to wait at, with the folder of a socket.
type Addresses = fn(Way) -> io::Result<(Address, Option<OwnFolder>)>;

/// A folder that nobody but the user can open, which goes with this.
#[derive(Debug)]
struct OwnFolder(PathBuf);

impl Drop for OwnFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A name that nobody can guess. The keys of Rust's own tables come from the system by
/// chance, and what they make of nothing does not tell them.
fn secret() -> String {
    let number = || RandomState::new().build_hasher().finish();
    format!("bracefly-{:016x}{:016x}", number(), number())
}

/// An address that nobody else knows, or at which nobody listens.
fn free_address(way: Way) -> io::Result<(Address, Option<OwnFolder>)> {
    match way {
        Way::Port => {
            let listener = TcpListener::bind(("127.0.0.1", 0))?;
            Ok((Address::Port(listener.local_addr()?.port()), None))
        }
        Way::Pipe => {
            let name = format!(r"\\.\pipe\{}", secret());
            Ok((Address::Own(name.into()), None))
        }
        Way::Socket => {
            let folder = std::env::temp_dir().join(secret());
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt as _;
                fs::DirBuilder::new().mode(0o700).create(&folder)?;
            }
            #[cfg(not(unix))]
            fs::create_dir(&folder)?;
            // The system knows only short paths for them.
            let address = Address::Own(folder.join("s"));
            Ok((address, Some(OwnFolder(folder))))
        }
    }
}

impl Plan {
    /// One of `start` that knows of no program yet.
    fn empty(start: Start, around: Surroundings) -> Self {
        let file = start.file.clone().unwrap_or_else(|| start.folder.clone());
        // What a test makes goes with its folder, in which that of the project lies.
        let beside = around.root.parent().filter(|_| cfg!(test));
        let built = beside
            .map_or_else(std::env::temp_dir, Path::to_path_buf)
            .join("bracefly-run")
            .join(format!("{:016x}", number_of(&file)));
        let stem = file.file_stem().unwrap_or(file.as_os_str());
        Self {
            built: built.join(stem),
            address: None,
            socket: None,
            steps: Vec::new(),
            find: None,
            debugger: None,
            script: None,
            start,
            around,
        }
    }

    /// The command of the one of `known` that would debug `start`, and how one gets
    /// that debugger. Nothing is made for it, neither a folder nor a port.
    ///
    /// # Errors
    ///
    /// What is missing for it.
    pub(crate) fn debugger_for(
        start: Start,
        around: Surroundings,
        known: &[Debugger],
    ) -> Result<(Order, Source), Missing> {
        let mut plan = Self::empty(start, around);
        let (debugger, order) = plan.debugger_among(known, |_| Ok((Address::Port(0), None)))?;
        Ok((order, plan.source_of(&debugger)))
    }

    /// What `start` comes to, with one of `known` when it `is_debugged`.
    ///
    /// # Errors
    ///
    /// What is missing for it.
    pub(crate) fn new(
        start: Start,
        around: Surroundings,
        known: &[Debugger],
        is_debugged: bool,
    ) -> Result<Self, Missing> {
        let mut plan = Self::empty(start, around);
        let mut steps = plan.start.run.clone();
        if is_debugged {
            plan.debugger = Some(plan.debugger_among(known, free_address)?);
            let last = steps.pop().filter(|_| plan.start.program.is_none());
            if let Some(words) = last {
                plan.script = Some(plan.order(&words, Whose::Start, false)?);
            } else {
                steps.clone_from(&plan.start.build);
            }
        }
        let uses = |words: &Words| words.iter().any(|word| word.contains(BUILT));
        let debugger = plan.debugger.as_ref();
        let folder = plan.built.parent().filter(|_| {
            steps.iter().any(uses) || debugger.is_some_and(|(own, _)| own.is_told_of(BUILT))
        });
        if let Some(folder) = folder {
            fs::create_dir_all(folder).map_err(|error| Missing::System(error.to_string()))?;
        }
        // What a step before it builds need not be there yet.
        let steps = { steps.iter().enumerate() }
            .map(|(index, words)| plan.order(words, Whose::Start, index > 0));
        let steps = steps.collect::<Result<Vec<_>, _>>()?;
        plan.steps = steps;
        if let Some(words) = plan.start.find.clone().filter(|_| is_debugged) {
            plan.find = Some(plan.order(&words, Whose::Start, false)?);
        }
        Ok(plan)
    }

    /// What `name` in braces stands for, once the program was `found`. For the
    /// eyes of the user it is as short as they would type it.
    fn value(&self, name: &str, found: Option<&str>, is_short: bool) -> Option<String> {
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let start = &self.start;
        let short = |path: &Path| {
            let inside = path.strip_prefix(&start.folder).ok();
            text(inside.filter(|_| is_short).unwrap_or(path))
        };
        match name {
            "name" => Some(start.name.clone()),
            "file" => Some(short(start.file.as_deref()?)),
            "folder" => Some(text(&start.folder)),
            "project" => Some(text(self.project())),
            "command" => Some(text(&self.script.as_ref()?.program)),
            "built" => Some(text(&self.built)),
            "found" => found.map(str::to_owned),
            "port" | "socket" | "pipe" => match self.address.as_ref()? {
                Address::Port(port) => Some(port.to_string()),
                Address::Own(path) => Some(text(path)),
            },
            "debuggers" => self.around.debuggers.as_deref().map(text),
            "program" => {
                let program = start.program.as_deref()?;
                let program = if program == BUILT {
                    self.with_ending()
                } else {
                    let value = |name: &str| self.value(name, found, is_short);
                    command::filled(program, &value).ok()?
                };
                // A path as the system writes it.
                let path: PathBuf = Path::new(&program).components().collect();
                Some(text(&path))
            }
            tool if usual_name(tool).is_some() => {
                let around = &self.around;
                let path = around.environment.tool(tool, &start.folder, &around.root)?;
                let stem = path.file_stem().unwrap_or_default().to_string_lossy();
                // The usual one goes by its name.
                let is_usual = around.environment.find(&stem).as_ref() == Some(&path);
                Some(if is_short && is_usual {
                    stem.into_owned()
                } else {
                    text(&path)
                })
            }
            other => self.around.environment.variable(other),
        }
    }

    /// The folder of the package of npm that the start belongs to, and of all
    /// packages where they lie in one of another; without any its own folder.
    fn project(&self) -> &Path {
        let folder = self.start.folder.as_path();
        let is_inside = |above: &&Path| above.starts_with(&self.around.root);
        let above = folder.ancestors().take_while(is_inside);
        let has_package = |above: &&Path| near::is_file(&above.join("package.json"));
        above.filter(has_package).last().unwrap_or(folder)
    }

    /// The program that a compiler makes, as the system calls it.
    fn with_ending(&self) -> String {
        let ending = if self.around.environment.endings.is_empty() {
            ""
        } else {
            ".exe"
        };
        format!("{}{ending}", self.built.to_string_lossy())
    }

    /// `words` of a command with what their names in braces stand for.
    ///
    /// # Errors
    ///
    /// The programs of which one has to be there.
    fn filled(&self, words: &[String], whose: Whose, is_short: bool) -> Result<Words, Vec<String>> {
        let value = |name: &str| {
            let is_itself = whose == Whose::Start && usual_name(name).is_none();
            let value = self.value(name, None, is_short);
            value.or_else(|| is_itself.then(|| format!("{{{name}}}")))
        };
        command::with_arguments(words, &self.start.arguments, |word| {
            if word == BUILT {
                return Ok(self.with_ending());
            }
            let missing = |name: String| self.around.environment.names_of(&name);
            let filled = command::filled(word, &value).map_err(missing)?;
            Ok(if word.starts_with(DEBUGGERS) {
                // A path as the system writes it.
                let path: PathBuf = Path::new(&filled).components().collect();
                path.to_string_lossy().into_owned()
            } else {
                filled
            })
        })
    }

    /// Number `index` of its steps, whose program the one before it can have built
    /// just now.
    pub(crate) fn step(&self, index: usize) -> Option<Order> {
        let mut order = self.steps.get(index)?.clone();
        let found = self.find_named(&order.program.to_string_lossy());
        order.program = found.unwrap_or(order.program);
        Some(order)
    }

    /// The command with these `words`. The program at a path need not be there
    /// where it `can_be_built` before.
    fn order(&self, words: &[String], whose: Whose, can_be_built: bool) -> Result<Order, Missing> {
        let filled = |is_short: bool| self.filled(words, whose, is_short);
        let mut all = filled(false).map_err(|names| self.absent(names))?;
        let shown = filled(true).map_err(|names| self.absent(names))?;
        if all.is_empty() {
            return Err(self.absent(Vec::new()));
        }
        let name = all.remove(0);
        let own = Path::new(&name);
        // A path is one from the folder of the start, as the system writes it.
        let from_folder: PathBuf = self.start.folder.join(own).components().collect();
        let is_path = own.components().count() > 1;
        let place = if is_path {
            from_folder.to_string_lossy().into_owned()
        } else {
            name.clone()
        };
        let found = self.around.environment.find(&place);
        let built = (can_be_built && is_path).then_some(from_folder);
        let program = found.or(built);
        let mut program = program.ok_or_else(|| self.absent(vec![name]))?;
        if needs_shell(&program) {
            all.insert(0, program.to_string_lossy().into_owned());
            program = PathBuf::from("/bin/sh");
        }
        Ok(Order {
            program,
            arguments: all,
            shown: command::shown(&shown),
        })
    }

    /// What there is to say when none of these programs is there.
    fn absent(&self, names: Vec<String>) -> Missing {
        let environment = &self.around.environment;
        if let [name] = names.as_slice()
            && let Some(program) = environment.named(name)
        {
            return Missing::Named(name.clone(), program.to_owned());
        }
        let source = environment.source_of(&names);
        Missing::Program(names, source)
    }

    /// The debugger among `known` for the language of the start, with its command,
    /// which gets one of `addresses` if it waits at one.
    fn debugger_among(
        &mut self,
        known: &[Debugger],
        addresses: Addresses,
    ) -> Result<(Debugger, Order), Missing> {
        let found = debuggers::for_start(known, &self.start, self.around.is_macos);
        let debugger = found.ok_or(Missing::Language)?.clone();
        let mut first = None;
        let commands: Vec<Words> = debugger.commands().collect();
        let is_own = |word: &&String| word.starts_with(DEBUGGERS);
        let names_folder = commands.iter().flatten().any(|word| is_own(&word));
        for words in commands {
            // Each speaks its own way, and not every way is one of this system.
            let is_used = |(name, _): &&(&str, Way)| words.iter().any(|word| word.contains(name));
            let way = WAYS.iter().find(is_used).map(|(_, way)| *way);
            let other = if self.around.is_macos {
                Way::Pipe
            } else {
                Way::Socket
            };
            if way == Some(other) {
                continue;
            }
            let address = way.map(addresses).transpose();
            let address = address.map_err(|error| Missing::System(error.to_string()))?;
            let (address, folder) = address.unzip();
            (self.address, self.socket) = (address, folder.flatten().map(Arc::new));
            // What a command names in the folder of the debuggers is the
            // debugger itself.
            let own: Words = words.iter().skip(1).filter(is_own).cloned().collect();
            let own = self.filled(&own, Whose::Debugger, false);
            let Some(own) = own
                .ok()
                .filter(|own| own.iter().all(|path| Path::new(path).exists()))
            else {
                continue;
            };
            match self.order(&words, Whose::Debugger, false) {
                Ok(order) => return Ok((debugger, order)),
                // Nobody wants another one in the place of that.
                Err(named @ Missing::Named(..)) => return Err(named),
                Err(missing) => {
                    // The language itself is not there, or what runs the
                    // debugger, which is.
                    let name = words.first().map(|word| word.trim_matches(['{', '}']));
                    let is_tool = name.is_some_and(|name| usual_name(name).is_some());
                    let is_other = is_tool || !own.is_empty();
                    first = first.or_else(|| is_other.then_some(missing));
                }
            }
        }
        if let Some(missing) = first {
            return Err(missing);
        }
        let mut source = self.source_of(&debugger);
        source.place = self.around.debuggers.clone().filter(|_| names_folder);
        Err(Missing::Debugger(debugger.name, source))
    }

    /// How one gets `debugger`.
    fn source_of(&self, debugger: &Debugger) -> Source {
        let lines = debugger.install.iter().map(|line| command::words(line));
        let filled = lines.map(|words| self.filled(&words, Whose::Debugger, true));
        let all = filled.filter_map(Result::ok).collect();
        self.around.environment.source(all, debugger.page.clone())
    }

    /// How one gets the debugger, for one that is there and does not begin.
    pub(crate) fn source(&self) -> Source {
        let debugger = self.debugger.as_ref();
        debugger.map_or_else(Source::default, |(debugger, _)| self.source_of(debugger))
    }

    /// The program that is called `name`, or lies at that path.
    pub(crate) fn find_named(&self, name: &str) -> Option<PathBuf> {
        self.around.environment.find(name)
    }

    /// Where the debugger waits for the editor; nowhere for one with pipes.
    pub(crate) fn address(&self) -> Option<Address> {
        self.address.clone()
    }

    /// The folder in which all of it begins.
    pub(crate) fn folder(&self) -> &Path {
        &self.start.folder
    }

    /// The folder of the window, or that of the file.
    pub(crate) fn root(&self) -> &Path {
        &self.around.root
    }

    /// The variables that the programs get: those of the user's shell, and
    /// above them those of the start.
    pub(crate) fn variables(&self) -> Vec<(String, Option<String>)> {
        let own = self.around.environment.variables.iter();
        let all = own.chain(&self.start.variables);
        all.map(|(name, value)| (name.clone(), Some(value.clone())))
            .collect()
    }

    /// What the debugger is told, once the program was `found`.
    pub(crate) fn begin(&self, found: Option<&str>) -> (Kind, Json) {
        let value = |name: &str| self.value(name, found, false);
        let given = Given {
            value: &value,
            arguments: &self.start.arguments,
            variables: &self.start.variables,
            words: self.script.as_ref().map(|order| &*order.arguments),
        };
        let debugger = self.debugger.as_ref();
        debugger.map_or((Kind::Launch, Json::Null), |(debugger, _)| {
            debugger.begin(&given)
        })
    }
}

/// Where the program is that was built, by what the command for that said: the
/// last line, or the last line of Cargo that names a program.
pub(crate) fn found_in(answer: &str) -> Option<String> {
    let lines = { answer.lines().rev().map(str::trim) }.filter(|line| !line.is_empty());
    let message = |line: &str| {
        let message = Json::read(line).filter(|_| line.starts_with('{'))?;
        message.get("executable").as_text().map(str::to_owned)
    };
    let named = lines.clone().find_map(message);
    let mut plain = lines.filter(|line| !line.starts_with('{'));
    named.or_else(|| plain.next().map(str::to_owned))
}

#[cfg(test)]
mod tests;
