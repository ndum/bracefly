//! Git. The editor runs the user's own `git` and reads the output that it has for
//! programs, so a repository works as on the command line: the configuration, the
//! hooks, the signatures and the stored credentials of the user all count. Every call
//! waits for the program, so all of this is for threads.
//!
//! The configuration of a repository can name programs, and a repository that came in an
//! archive or lies on a shared drive can have it from somebody else ([`config`]). Calls
//! that only read never run those. Calls that change something do once the user has
//! agreed.

pub(crate) mod acts;
pub(crate) mod branches;
pub(crate) mod config;
pub(crate) mod credentials;
pub(crate) mod fetched;
pub(crate) mod hosts;
mod inside;
pub(crate) mod log;
pub(crate) mod look;
mod reach;
pub(crate) mod service;
pub(crate) mod sites;
pub(crate) mod status;

use std::ffi::OsString;
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::Duration;

use crate::near::{self, Content};
use crate::programs::sources::Source;
use crate::programs::{Environment, command};
use crate::streams::{self, Said};
use crate::system_error::SystemError;
use crate::terminal::{Launch, Program, Running};
use crate::ui::Starter;

/// How long a call that only reads may take, and the most that it may write. The tests
/// do with less, so that they are done with it sooner.
const PATIENCE: Duration = Duration::from_secs(60);
const MOST: u64 = if cfg!(test) { 4 << 20 } else { 64 << 20 };

/// The variables that tie `git` to one repository. An editor that `git` started for a
/// message has them, and what it starts itself is about any other repository.
const TIES: [&str; 15] = [
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_CONFIG",
    "GIT_CONFIG_COUNT",
    "GIT_CONFIG_PARAMETERS",
    "GIT_DIR",
    "GIT_GRAFT_FILE",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_OBJECT_DIRECTORY",
    "GIT_PREFIX",
    "GIT_REPLACE_REF_BASE",
    "GIT_SHALLOW_FILE",
    "GIT_WORK_TREE",
];

/// The variables that every call gets: nothing asks on a terminal, opens an editor or
/// waits for somebody who turns a page, and what `git` says has its English words, by
/// which some of it is known.
const QUIET: [(&str, &str); 6] = [
    ("GIT_EDITOR", ":"),
    ("GIT_MERGE_AUTOEDIT", "no"),
    ("GIT_PAGER", "cat"),
    ("GIT_SEQUENCE_EDITOR", ":"),
    ("GIT_TERMINAL_PROMPT", "0"),
    ("LANGUAGE", "en"),
];

/// Those that a call gets besides when it only reads. A repository can lack a file on
/// purpose, which `git` would then fetch from a server that it names, by a program that
/// it names.
const ALONE: [(&str, &str); 2] = [("GIT_ALLOW_PROTOCOL", "none"), ("GIT_NO_LAZY_FETCH", "1")];

/// The settings that every call gets. Whatever watches the files would end with the call,
/// and repositories inside of this one, with settings of their own, are left alone: also by
/// the message of a merge, for which `git` would look into them. No file of a commit gets
/// into the folder of the repository by a name that the disk takes for that. A folder with
/// files is no repository only because it looks like the inside of one. And with several
/// threads `git` reads its index from places that this names itself.
const SETTINGS: [&str; 9] = [
    "commit.status=false",
    "core.fsmonitor=false",
    "core.protectHFS=true",
    "core.protectNTFS=true",
    "fetch.recurseSubmodules=false",
    "index.threads=1",
    "push.recurseSubmodules=no",
    "safe.bareRepository=explicit",
    "submodule.recurse=false",
];

/// Those of a call that only reads besides. Two lists that `git` keeps to be faster hold names
/// of files, and it goes to these as they stand there: that of all packs and that of the
/// folders with new files. A call that changes something would throw the second one away, which
/// it does not read itself.
const WITHOUT_LISTS: [&str; 2] = [WITHOUT_PACKS, "core.untrackedCache=false"];
const WITHOUT_PACKS: &str = "core.multiPackIndex=false";

/// The variable with the folder above which `git` looks for no repository.
const CEILING: &str = "GIT_CEILING_DIRECTORIES";

/// The variable with the command that `git` runs for ssh.
const SSH: &str = "GIT_SSH_COMMAND";

/// What the variables of the user say of ssh.
#[derive(Clone, Default)]
struct Ssh {
    /// The command that goes before the one of the configuration, and the program that
    /// goes after it.
    command: Option<String>,
    program: Option<String>,
    /// Whether another program asks in its place.
    asks_elsewhere: bool,
}

/// The command `command` for ssh with the option that keeps it from asking; `None` for
/// another program, which has options of its own.
fn without_questions(command: &str) -> Option<String> {
    let words = command::words(command);
    let name = words.first()?.rsplit(['/', '\\']).next()?;
    let is_ssh = ["ssh", "ssh.exe"]
        .iter()
        .any(|own| name.eq_ignore_ascii_case(own));
    is_ssh.then(|| format!("{command} -o BatchMode=yes"))
}

/// A repository with its files checked out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Repository {
    /// The folder with the files.
    pub(crate) root: PathBuf,
    /// The folder with the state of this working tree, in most cases `.git`.
    pub(crate) folder: PathBuf,
    /// The folder that all working trees of the repository share.
    pub(crate) common: PathBuf,
}

impl Repository {
    /// The repository that the folder `place` lies in.
    pub(crate) fn around(place: &Path) -> Option<Self> {
        let root = root_of(place)?;
        let folder = folder_of(root)?;
        Some(Self {
            root: root.to_path_buf(),
            common: common_of(&folder),
            folder,
        })
    }

    /// The path of `file` inside the repository, as `git` writes it, but with the accents as
    /// the disk has them: `git` puts them together itself where its settings say so.
    pub(crate) fn inside(&self, file: &Path) -> Option<String> {
        let rest = file.strip_prefix(&self.root).ok()?;
        let parts = rest
            .components()
            .map(|part| part.as_os_str().to_string_lossy());
        let path = parts.collect::<Vec<_>>().join("/");
        (!path.is_empty()).then_some(path)
    }

    /// The file or the folder at `path`, one that `git` wrote. A commit can hold names that
    /// this system has no files for and that would lead out of the folder: they lead to
    /// nothing here.
    pub(crate) fn file(&self, path: &str) -> PathBuf {
        const NOTHING: &str = "\u{FFFD}";
        let parts = path.split('/').filter(|part| !part.is_empty());
        parts.fold(self.root.clone(), |file, part| {
            let is_out = matches!(part, "." | "..") || cfg!(windows) && part.contains(['\\', ':']);
            file.join(if is_out { NOTHING } else { part })
        })
    }

    /// The commands that a rebase still has before it, which run when it goes on. The file
    /// with them can have come with the repository.
    pub(crate) fn commands_of_rebase(&self) -> Vec<String> {
        let list = self.folder.join("rebase-merge").join("git-rebase-todo");
        let list = match Content::up_to(&list, MOST) {
            Content::Nothing => return Vec::new(),
            Content::Unread => return vec!["Rebase: ?".to_owned()],
            content @ Content::Bytes(_) => content.text().unwrap_or_default(),
        };
        let lines = list.lines().map(str::trim);
        let runs = lines.filter(|line| {
            let word = line.split_whitespace().next();
            matches!(word, Some("exec" | "x"))
        });
        runs.map(|line| format!("Rebase: {line}")).collect()
    }

    /// The locks that calls of `git` here hold, or left behind.
    fn locks(&self) -> Vec<PathBuf> {
        /// How deep the folders with the branches are looked at.
        const DEEP: usize = 8;
        fn gather(folder: &Path, deep: usize, found: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let path = entry.path();
                let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
                if is_folder && deep > 0 {
                    gather(&path, deep - 1, found);
                } else if !is_folder && path.extension().is_some_and(|ending| ending == "lock") {
                    found.push(path);
                }
            }
        }
        let mut found = Vec::new();
        gather(&self.folder, 0, &mut found);
        if self.common != self.folder {
            gather(&self.common, 0, &mut found);
            // The index there is the one of another folder with files of this repository.
            found.retain(|lock| !is_of_index(lock, &self.common));
        }
        gather(&self.common.join("refs"), DEEP, &mut found);
        found
    }

    /// What the repository is in the middle of.
    pub(crate) fn state(&self) -> State {
        let has = |name: &str| near::exists(&self.folder.join(name));
        if has("rebase-merge") || has("rebase-apply") {
            State::Rebase
        } else if has("MERGE_HEAD") {
            State::Merge
        } else if has("CHERRY_PICK_HEAD") {
            State::CherryPick
        } else if has("REVERT_HEAD") {
            State::Revert
        } else {
            State::Usual
        }
    }
}

/// Whether `lock` is one of the index in `folder`, or of what is checked out with it.
fn is_of_index(lock: &Path, folder: &Path) -> bool {
    let name = lock.strip_prefix(folder).unwrap_or(lock).to_string_lossy();
    matches!(&*name, "index.lock" | "HEAD.lock") || name.starts_with("next-index-")
}

/// What a repository can be in the middle of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum State {
    #[default]
    Usual,
    Merge,
    Rebase,
    CherryPick,
    Revert,
}

/// The nearest folder at or above `place` that holds a repository; `None` when that leads to
/// another computer. `git` goes on looking above a folder `.git` that holds none, and gives
/// up at a file of this name that leads to none.
pub(crate) fn root_of(place: &Path) -> Option<&Path> {
    for folder in place.ancestors() {
        let dot = folder.join(".git");
        if near::leads_far(&dot) {
            return None;
        }
        if near::exists(&dot) {
            let own = folder_of(folder)?;
            if holds_repository(&own) {
                return Some(folder);
            }
            if !dot.is_dir() {
                return None;
            }
        }
    }
    None
}

/// Whether another repository begins in `folder`, as far as that says it here.
fn holds_one(folder: &Path) -> bool {
    folder_of(folder).is_some_and(|own| holds_repository(&own))
}

/// Whether `folder` holds a repository, by the same signs as for `git`: what is checked out,
/// and the folders for objects and references. Where these are no matter of this computer
/// the look at the repository says so ([`reach`]).
fn holds_repository(folder: &Path) -> bool {
    let head = near::read_text(&folder.join("HEAD")).unwrap_or_default();
    let named = head.strip_prefix("ref:").map(str::trim_start);
    let is_commit = head.len() >= 40 && head.bytes().take(40).all(|sign| sign.is_ascii_hexdigit());
    if !is_commit && !named.is_some_and(|name| name.starts_with("refs/")) {
        return false;
    }
    let named = near::read_text(&folder.join("commondir")).unwrap_or_default();
    near::reached(folder, named.trim()).is_none_or(|common| {
        let mut both = ["objects", "refs"].iter().map(|name| common.join(name));
        both.all(|path| near::exists(&path) || near::leads_far(&path))
    })
}

/// The folder with the state of the repository whose files lie in `root`: its `.git`, or
/// the folder that a file of this name leads to, as in further working trees and in
/// submodules.
pub(crate) fn folder_of(root: &Path) -> Option<PathBuf> {
    let dot = root.join(".git");
    if dot.is_dir() {
        return Some(dot);
    }
    let text = near::read_text(&dot)?;
    let named = text.lines().next()?.strip_prefix("gitdir:")?.trim();
    near::reached(root, named)
}

/// The folder that the repository folder `folder` shares with its other working trees. One
/// on another computer is told of before `git` is called ([`reach`]).
pub(crate) fn common_of(folder: &Path) -> PathBuf {
    let text = near::read_text(&folder.join("commondir"));
    let common = text.and_then(|text| near::reached(folder, text.trim()));
    common.unwrap_or_else(|| folder.to_path_buf())
}

/// Why a call came to nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    /// The computer has no `git`; with how one gets it.
    Missing(Source),
    /// The settings name this program for it, and it is not there.
    Named(String),
    /// `git` finds another repository in this folder than the one that lies there.
    Elsewhere,
    /// The repository in this folder can have `git` run something as soon as it is read,
    /// and the user has not agreed yet. The lines say what.
    Distrusted(PathBuf, Vec<String>),
    /// The system did not start it.
    NotStarted(SystemError),
    /// It did not end in time.
    Late,
    /// It wrote more than anybody reads, and a part could be taken for the whole.
    TooMuch,
    /// The files with the settings became others while it read them, again and again.
    Changing,
    /// The user stopped it.
    Stopped,
    /// It ended with this number and these words.
    Said(i32, String),
}

/// A call that takes its time, as the window and the thread share it.
#[derive(Default)]
pub(crate) struct Task {
    /// The last line that `git` wrote about how far it is.
    line: Mutex<String>,
    program: Mutex<Option<Arc<dyn Program>>>,
    is_stopped: AtomicBool,
}

impl std::fmt::Debug for Task {
    fn fmt(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(to, "Task({:?})", self.progress())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Task {
    /// How far it is, in the words of `git`.
    pub(crate) fn progress(&self) -> String {
        lock(&self.line).clone()
    }

    /// Ends it.
    pub(crate) fn stop(&self) {
        self.is_stopped.store(true, Ordering::Relaxed);
        // Whoever ends a program can wait for it, and nobody else waits for that.
        let program = lock(&self.program).take();
        if let Some(program) = program {
            program.end();
        }
    }

    fn is_stopped(&self) -> bool {
        self.is_stopped.load(Ordering::Relaxed)
    }

    /// Notes the program that does it, or ends that at once when nobody waits any more.
    fn begin(&self, program: &Arc<dyn Program>) {
        *lock(&self.program) = Some(Arc::clone(program));
        if self.is_stopped() {
            self.stop();
        }
    }
}

/// What a call that changed something said.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Told {
    pub(crate) output: String,
    /// What it wrote for the user besides.
    pub(crate) notes: String,
}

/// The user's `git`, and how it is started.
#[derive(Clone)]
pub(crate) struct Git {
    program: PathBuf,
    variables: Vec<(String, Option<String>)>,
    starter: Starter,
    ssh: Ssh,
    runs_no_hooks: bool,
    /// Whether it leaves the list of all packs alone.
    skips_packs: bool,
}

impl std::fmt::Debug for Git {
    fn fmt(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(to, "Git({})", self.program.display())
    }
}

impl Git {
    /// The `git` that the user has.
    ///
    /// # Errors
    ///
    /// If there is none.
    pub(crate) fn of(environment: &Environment, starter: Starter) -> Result<Self, Failure> {
        let program = environment.find("git").ok_or_else(|| {
            let named = environment.named("git").map(str::to_owned);
            let missing = || Failure::Missing(environment.source_of(&["git".to_owned()]));
            named.map_or_else(missing, Failure::Named)
        })?;
        let set = |(name, value): (&str, &str)| (name.to_owned(), Some(value.to_owned()));
        let own = { environment.variables.iter() }
            .map(|(name, value)| (name.clone(), Some(value.clone())));
        let ties = TIES.iter().map(|name| ((*name).to_owned(), None));
        let own = own.chain(environment.path_for_others());
        let variables = own.chain(ties).chain(QUIET.map(set)).collect();
        Ok(Self {
            program,
            variables,
            starter,
            ssh: Ssh {
                command: environment.variable(SSH),
                program: environment.variable("GIT_SSH"),
                asks_elsewhere: environment.variable("SSH_ASKPASS_REQUIRE").is_some(),
            },
            runs_no_hooks: false,
            skips_packs: false,
        })
    }

    /// The same for calls that reach a server: with an ssh that gives up where it would
    /// ask for something. `configured` is the command for it in the configuration.
    ///
    /// Windows gives a program without a window a console all the same, and its own ssh
    /// waits there for an answer that nobody can give; the one that Git brings along does
    /// not. On macOS it has no terminal and gives up by itself.
    pub(crate) fn unasked(&self, configured: Option<&str>) -> Self {
        let mut git = self.clone();
        let own = self.ssh.command.as_deref().or(configured);
        let own = own.map(str::to_owned);
        let of_program = || self.ssh.program.as_ref().map(|path| format!("'{path}'"));
        let command = own.or_else(of_program).unwrap_or_else(|| "ssh".to_owned());
        if cfg!(windows)
            && !self.ssh.asks_elsewhere
            && let Some(command) = without_questions(&command)
        {
            let is_own = |name: &str| name.eq_ignore_ascii_case(SSH);
            git.variables.retain(|(name, _)| !is_own(name));
            git.variables.push((SSH.to_owned(), Some(command)));
        }
        git
    }

    /// The same outside of any repository, with the variables `own` besides: only the
    /// configuration of the user and of the computer counts.
    fn apart(&self, own: &[(&str, &str)]) -> Self {
        let mut git = self.clone();
        // A place below a file, where no repository can ever be.
        let nowhere = self.program.join("none");
        let nowhere = (
            "GIT_DIR".to_owned(),
            Some(nowhere.to_string_lossy().into_owned()),
        );
        let own = { own.iter() }
            .map(|(name, value)| ((*name).to_owned(), Some((*value).to_owned())))
            .chain([nowhere]);
        for (name, value) in own {
            let is_own = |known: &str| known.eq_ignore_ascii_case(&name);
            git.variables.retain(|(known, _)| !is_own(known));
            git.variables.push((name, value));
        }
        git
    }

    /// The same with no scripts, whatever comes into the folders where they lie.
    fn without_hooks(&self) -> Self {
        Self {
            runs_no_hooks: true,
            ..self.clone()
        }
    }

    /// The same without the list of all packs, which can name any file.
    fn without_packs(&self) -> Self {
        Self {
            skips_packs: true,
            ..self.clone()
        }
    }

    /// The commit that is checked out in `folder` without a branch, if that is so.
    fn commit_without_branch(&self, folder: &Path) -> Option<String> {
        let has_branch = self
            .read(folder, &["symbolic-ref", "--quiet", "HEAD"])
            .is_ok();
        let commit = self.read(folder, &["rev-parse", "--verify", "--quiet", "HEAD"]);
        let commit = commit.ok().filter(|_| !has_branch)?;
        Some(String::from_utf8_lossy(&commit).trim().to_owned())
    }

    fn start(
        &self,
        folder: &Path,
        arguments: &[OsString],
        variables: &[(String, Option<String>)],
    ) -> Result<Running, Failure> {
        let mut all: Vec<OsString> = vec!["--literal-pathspecs".into()];
        for setting in SETTINGS {
            all.extend(["-c".into(), setting.into()]);
        }
        if self.runs_no_hooks {
            // A place below a file, where nothing can ever lie.
            let mut nowhere = OsString::from("core.hooksPath=");
            nowhere.push(self.program.join("none"));
            all.extend(["-c".into(), nowhere]);
        }
        if self.skips_packs {
            all.extend(["-c".into(), WITHOUT_PACKS.into()]);
        }
        all.extend_from_slice(arguments);
        // What lies above the folder is another repository, of which nobody has looked at
        // the settings.
        let mut variables = variables.to_vec();
        if let Some(above) = folder.parent() {
            let above = above.to_string_lossy().into_owned();
            let above = if cfg!(windows) {
                above.replace('\\', "/")
            } else {
                above
            };
            variables.retain(|(name, _)| !name.eq_ignore_ascii_case(CEILING));
            variables.push((CEILING.to_owned(), Some(above)));
        }
        let launch = Launch {
            program: &self.program,
            arguments: &all,
            is_shell: false,
            folder: Some(folder),
            variables: &variables,
            size: None,
        };
        (self.starter)(&launch).map_err(Failure::NotStarted)
    }

    /// The variables of a call that only reads.
    fn alone(&self) -> Vec<(String, Option<String>)> {
        let own = ALONE.map(|(name, value)| (name.to_owned(), Some(value.to_owned())));
        self.variables.iter().cloned().chain(own).collect()
    }

    /// Reads something of the repository in `folder`: what `git` writes for `arguments`.
    /// It takes no lock, so it is in nobody's way, and asks no server.
    ///
    /// # Errors
    ///
    /// Why there is nothing.
    pub(crate) fn read(&self, folder: &Path, arguments: &[&str]) -> Result<Vec<u8>, Failure> {
        self.read_for(folder, arguments, None)
    }

    /// The same for something that takes its time, which `task` can stop.
    pub(crate) fn read_for(
        &self,
        folder: &Path,
        arguments: &[&str],
        task: Option<&Task>,
    ) -> Result<Vec<u8>, Failure> {
        let (output, is_whole) = self.read_start(folder, arguments, task)?;
        is_whole.then_some(output).ok_or(Failure::TooMuch)
    }

    /// The same for something of which also the first part is worth something: with whether
    /// it is the whole.
    pub(crate) fn read_start(
        &self,
        folder: &Path,
        arguments: &[&str],
        task: Option<&Task>,
    ) -> Result<(Vec<u8>, bool), Failure> {
        let mut all: Vec<OsString> = vec!["--no-optional-locks".into()];
        // No other system signs in by itself where a name leads.
        for setting in WITHOUT_LISTS.iter().filter(|_| cfg!(windows)) {
            all.extend(["-c".into(), setting.into()]);
        }
        all.extend(arguments.iter().map(OsString::from));
        let running = self.start(folder, &all, &self.alone())?;
        if let Some(task) = task {
            task.begin(&running.program);
        }
        let said = streams::gather(running, |_: &mut dyn Write| {}, MOST + 1, PATIENCE);
        if task.is_some_and(Task::is_stopped) {
            return Err(Failure::Stopped);
        }
        let said = said.map_err(|error| Failure::NotStarted(error.into()))?;
        let Said {
            output,
            errors,
            code,
        } = said.ok_or(Failure::Late)?;
        if code == 0 {
            let is_whole = output.len() as u64 <= MOST;
            Ok((output, is_whole))
        } else {
            Err(Failure::Said(code, words_of(&errors, &output)))
        }
    }

    /// Changes something: runs `git` with `arguments` in `folder` and hands it `input`.
    /// `task` tells how far it is and can stop it. Returns what it said.
    ///
    /// # Errors
    ///
    /// Why it did not come to a good end.
    pub(crate) fn act(
        &self,
        folder: &Path,
        arguments: &[OsString],
        input: Vec<u8>,
        task: &Task,
    ) -> Result<Told, Failure> {
        let Running {
            input: to,
            output,
            errors,
            program,
            ..
        } = self.start(folder, arguments, &self.variables)?;
        task.begin(&program);
        let (tell, told) = mpsc::channel();
        let begun = streams::thread(move || {
            let mut to = BufWriter::new(to);
            // It can end before it has read all of it.
            let _ = to.write_all(&input).and_then(|()| to.flush());
        })
        .and_then(|_| {
            streams::thread(move || {
                let mut bytes = Vec::new();
                let _ = output.take(MOST).read_to_end(&mut bytes);
                let _ = tell.send(bytes);
            })
        });
        if let Err(error) = begun {
            program.end();
            return Err(Failure::NotStarted(error.into()));
        }
        let mut lines = Lines::default();
        if let Some(errors) = errors {
            streams::read(errors, |bytes| {
                lines.add(bytes);
                if let Some(line) = lines.last() {
                    *lock(&task.line) = line;
                }
            });
        }
        let output = told.recv().unwrap_or_default();
        let code = streams::code_of(&*program);
        lock(&task.program).take();
        if task.is_stopped() {
            return Err(Failure::Stopped);
        }
        let notes = lines.whole();
        match code {
            Some(0) => Ok(Told {
                output: String::from_utf8_lossy(&output).into_owned(),
                notes,
            }),
            code => Err(Failure::Said(
                code.unwrap_or(-1),
                words_of(notes.as_bytes(), &output),
            )),
        }
    }
}

/// What a program writes about its progress: lines that it writes over with a carriage
/// return and others that stay.
#[derive(Debug, Default)]
struct Lines {
    /// The lines that stay.
    done: Vec<u8>,
    /// The one that is being written.
    open: Vec<u8>,
    /// The last one that had something in it.
    last: Vec<u8>,
}

impl Lines {
    /// The most that is kept, in bytes.
    const MOST: usize = 256 * 1024;

    fn add(&mut self, bytes: &[u8]) {
        for byte in bytes {
            match byte {
                b'\r' | b'\n' => {
                    let line = std::mem::take(&mut self.open);
                    if *byte == b'\n' && self.done.len() < Self::MOST {
                        self.done.extend_from_slice(&line);
                        self.done.push(b'\n');
                    }
                    if !line.trim_ascii().is_empty() {
                        self.last = line;
                    }
                }
                _ if self.open.len() < Self::MOST => self.open.push(*byte),
                _ => {}
            }
        }
    }

    /// The newest line, without the words that a server puts before its own.
    fn last(&self) -> Option<String> {
        let line = if self.open.trim_ascii().is_empty() {
            &self.last
        } else {
            &self.open
        };
        let line = String::from_utf8_lossy(line);
        let line = line.trim();
        let line = line.strip_prefix("remote:").unwrap_or(line).trim();
        (!line.is_empty()).then(|| line.to_owned())
    }

    /// All lines that stay.
    fn whole(mut self) -> String {
        self.done.append(&mut self.open);
        String::from_utf8_lossy(&self.done).into_owned()
    }
}

/// How many lines of an error are told.
const TOLD: usize = 16;

/// What a call that failed said, for the user: its errors, or its output where it has
/// none, without the hints for the command line and the words that begin such lines.
fn words_of(errors: &[u8], output: &[u8]) -> String {
    let told = |bytes: &[u8]| {
        let text = String::from_utf8_lossy(bytes);
        let text = streams::without_sequences(&text);
        let lines = text.lines().map(str::trim_end).filter(|line| {
            let line = line.trim_start();
            !line.is_empty() && !line.starts_with("hint:")
        });
        let lines = lines.map(|line| {
            let mut starts = ["fatal: ", "error: "].iter();
            let rest = starts.find_map(|start| line.strip_prefix(start));
            rest.unwrap_or(line).to_owned()
        });
        lines.collect::<Vec<String>>()
    };
    let mut lines = told(errors);
    if lines.is_empty() {
        lines = told(output);
    }
    if lines.len() > TOLD {
        // What went wrong stands at the end in most cases.
        lines.drain(..lines.len() - TOLD);
        lines.insert(0, "\u{2026}".to_owned());
    }
    lines.join("\n")
}

/// How the files of `repository` stand, for a user who has agreed to everything.
#[cfg(test)]
pub(crate) fn status_of(git: &Git, repository: &Repository) -> Result<status::Status, Failure> {
    let inside = inside::Inside::around(repository, &config::Own::default());
    status::Status::of(git, repository, &inside)
}

#[cfg(test)]
mod tests;
