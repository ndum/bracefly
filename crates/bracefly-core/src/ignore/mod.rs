//! Git's ignore rules, written in-house: what the folder features skip, so that
//! the editor agrees with `git status`.
//!
//! The sources come in Git's order: the `.gitignore` files from the folder of
//! an entry up to the top of the working tree, the deeper file winning, then
//! `info/exclude` of the repository, then the global excludes file that
//! `core.excludesFile` names, by default `git/ignore` in the XDG configuration
//! folder. Within one file the last matching pattern decides, and an entry in
//! an ignored folder is ignored whatever the patterns say. A folder that is no
//! repository gets the same rules from its own `.gitignore` files and the
//! global file. A folder opened inside an ignored folder of its repository,
//! such as `target`, starts its rules afresh, as a folder outside a repository;
//! a repository inside the opened folder has rules of its own.
//!
//! Letters match without regard to case unless the repository's
//! `core.ignoreCase` is false, since both systems of the editor compare names
//! that way.

mod config;
pub(crate) mod glob;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::git;
use crate::near::{self, Content};
use crate::spelling::composed;
use config::Core;
use glob::{Steps, wildmatch};

/// The largest ignore file that is read, in bytes. Each of its patterns is held against
/// each name of a folder.
const LARGEST: u64 = 256 << 10;
/// The most steps that all patterns may take together with one name, and with the names of
/// one folder. A thousand patterns that somebody wrote take some thousand for a name. An
/// entry of which nobody can say it after these is not ignored, so that it shows.
const OF_NAME: u32 = 200_000;
const OF_FOLDER: u64 = 100_000_000;

/// The names that every folder feature skips.
pub(crate) const ALWAYS_SKIPPED: &[&str] =
    &[".git", ".hg", ".svn", ".jj", ".DS_Store", "Thumbs.db"];

/// The folders that quick open and the folder search also skip, and that the
/// file tree shows dimmed.
pub(crate) const HEAVY: &[&str] = &["node_modules", "target"];

/// One pattern of an ignore file.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pattern {
    /// The pattern without its `!`, its trailing slash and the leading
    /// slash of a pattern matched against a path.
    text: Vec<char>,
    /// A leading `!`: the pattern includes again what another excluded.
    negative: bool,
    /// A trailing `/`: the pattern matches folders only.
    folders_only: bool,
    /// No `/` but a trailing one: the pattern is matched against the name
    /// of an entry at any depth, otherwise against its path from the
    /// pattern file's folder.
    name_only: bool,
}

impl Pattern {
    /// The pattern of `line`, a line of an ignore file without its line
    /// break; `None` for a blank line or a comment.
    fn parse(line: &str) -> Option<Self> {
        if line.starts_with('#') {
            return None;
        }
        let mut text: Vec<char> = line.chars().collect();
        trim_trailing_spaces(&mut text);
        let negative = text.first() == Some(&'!');
        if negative {
            text.remove(0);
        }
        let folders_only = text.last() == Some(&'/');
        if folders_only {
            text.pop();
        }
        let name_only = !text.contains(&'/');
        if !name_only && text.first() == Some(&'/') {
            text.remove(0);
        }
        (!text.is_empty()).then_some(Self {
            text,
            negative,
            folders_only,
            name_only,
        })
    }

    /// Whether the pattern matches the entry at `path`, relative to the
    /// folder of the pattern's file, whose name is `name`.
    fn matches(&self, entry: &Named<'_>, path: &[char]) -> bool {
        if self.folders_only && !entry.is_folder {
            return false;
        }
        let subject = if self.name_only { entry.name } else { path };
        wildmatch(
            &self.text,
            subject,
            !self.name_only,
            entry.fold,
            entry.steps,
        )
    }
}

/// Drops the spaces that end `text` unless a backslash escapes them, as
/// Git's `trim_trailing_spaces` does.
fn trim_trailing_spaces(text: &mut Vec<char>) {
    let mut last_space = None;
    let mut index = 0;
    while index < text.len() {
        match text[index] {
            ' ' => {
                if last_space.is_none() {
                    last_space = Some(index);
                }
            }
            '\\' => {
                index += 1;
                if index >= text.len() {
                    return;
                }
                last_space = None;
            }
            _ => last_space = None,
        }
        index += 1;
    }
    if let Some(space) = last_space {
        text.truncate(space);
    }
}

/// The patterns of one ignore file.
#[derive(Debug, Default)]
struct List {
    /// The folder of the file, relative to the top of the working tree,
    /// with a slash at its end; empty at the top.
    base: Vec<char>,
    patterns: Vec<Pattern>,
}

impl List {
    /// The patterns of `text` for a file in the folder `base`.
    fn parse(text: &str, base: &[char]) -> Self {
        let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
        let patterns = text
            .split('\n')
            .filter_map(|line| Pattern::parse(line.strip_suffix('\r').unwrap_or(line)))
            .collect();
        Self {
            base: base.to_vec(),
            patterns,
        }
    }

    /// The patterns of the file at `file`, `None` when it is missing or
    /// has none. Git does not follow a `.gitignore` that is a symbolic
    /// link, so `links` says whether a link counts.
    fn read(file: &Path, base: &[char], links: bool) -> Option<Self> {
        if !links
            && std::fs::symlink_metadata(file)
                .ok()?
                .file_type()
                .is_symlink()
        {
            return None;
        }
        let text = Content::up_to(file, LARGEST).text()?;
        let list = Self::parse(&text, base);
        (!list.patterns.is_empty()).then_some(list)
    }

    /// What the last pattern that matches the entry at `path`, relative to
    /// the top, says: `Some(true)` ignored, `Some(false)` included again,
    /// `None` when none matches.
    fn decide(&self, path: &[char], entry: &Named<'_>) -> Option<bool> {
        let rest = path.get(self.base.len()..)?;
        let mut last = self.patterns.iter().rev();
        let found = last.find(|pattern| pattern.matches(entry, rest) || entry.steps.left() == 0)?;
        // The one that nobody could hold against it to the end says nothing.
        Some(!found.negative && entry.steps.left() > 0)
    }
}

/// An entry of a folder, as the patterns are held against it.
struct Named<'a> {
    name: &'a [char],
    is_folder: bool,
    /// Whether letters match without regard to case.
    fold: bool,
    /// What is left for all patterns together.
    steps: &'a Steps,
}

/// Where Git looks for the user's files, from the environment.
#[derive(Clone, Debug, Default)]
pub(crate) struct Environment {
    /// The home folder: `HOME`, or `USERPROFILE` on Windows without it.
    pub(crate) home: Option<PathBuf>,
    /// `XDG_CONFIG_HOME` when it is set and not empty.
    pub(crate) xdg_config: Option<PathBuf>,
}

impl Environment {
    /// The environment of the running program.
    fn current() -> Self {
        let variable = |name: &str| {
            std::env::var_os(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        Self {
            home: variable("HOME").or_else(|| variable("USERPROFILE")),
            xdg_config: variable("XDG_CONFIG_HOME"),
        }
    }

    /// Git's folder in the XDG configuration folder.
    fn xdg_git(&self) -> Option<PathBuf> {
        self.xdg_config
            .clone()
            .or_else(|| self.home.as_ref().map(|home| home.join(".config")))
            .map(|config| config.join("git"))
    }

    /// The global excludes file, with `~` read as the home folder and a
    /// relative path read from `top`: the one that the repository names in
    /// `own`, which does not lead to another computer, or else that of the
    /// user in `core`.
    fn excludes_file(&self, core: &Core, own: &Core, top: &Path) -> Option<PathBuf> {
        let (value, is_foreign) = match (&own.excludes_file, &core.excludes_file) {
            (Some(value), _) => (value, true),
            (None, Some(value)) => (value, false),
            (None, None) => return self.xdg_git().map(|git| git.join("ignore")),
        };
        if value == "~" {
            return self.home.clone();
        }
        let of_home = { value.strip_prefix("~/") }.or_else(|| value.strip_prefix("~\\"));
        // Another user's home and Git's own installation folder are not
        // looked up.
        if of_home.is_none() && (value.starts_with('~') || value.starts_with("%(")) {
            return None;
        }
        let (folder, named) = match of_home {
            Some(rest) => (self.home.as_deref()?, rest),
            None => (top, value.as_str()),
        };
        if is_foreign {
            near::reached(folder, named)
        } else {
            Some(folder.join(named))
        }
    }
}

/// The ignore rules that apply in one folder.
#[derive(Clone, Debug)]
pub(crate) struct Rules {
    /// The `.gitignore` files from the top of the working tree down to the
    /// folder.
    lists: Vec<Arc<List>>,
    /// `info/exclude` of the repository and the global excludes file, in
    /// that order.
    excludes: Vec<Arc<List>>,
    /// The folder, relative to the top of the working tree, with a slash at
    /// its end; empty at the top.
    here: Vec<char>,
    /// Whether letters match without regard to case.
    fold: bool,
    /// Where Git's files of the user are, for a repository met inside.
    environment: Arc<Environment>,
    /// The steps that are left for the names of the folder.
    left: Arc<AtomicU64>,
}

impl Rules {
    /// The rules of the folder at `root`, opened in a window.
    #[must_use]
    pub(crate) fn for_folder(root: &Path) -> Self {
        Self::for_folder_in(root, &Environment::current())
    }

    /// The rules of the folder at `root`, with Git's files found through
    /// `environment`.
    pub(crate) fn for_folder_in(root: &Path, environment: &Environment) -> Self {
        let top = git::root_of(root);
        let git = top.and_then(git::folder_of).map(|dir| git::common_of(&dir));
        let mut core = Core::default();
        let globals = [
            environment.xdg_git().map(|git| git.join("config")),
            environment
                .home
                .as_ref()
                .map(|home| home.join(".gitconfig")),
        ];
        for file in globals.into_iter().flatten() {
            if let Ok(text) = std::fs::read_to_string(file) {
                core.read(&text);
            }
        }
        // Somebody else can have written that of the repository.
        let mut own = Core::default();
        let file = git.as_ref().map(|git| git.join("config"));
        if let Some(text) = file.and_then(|file| near::read_text(&file)) {
            own.read(&text);
        }
        let fold = own.ignore_case.or(core.ignore_case).unwrap_or(true);
        let global = environment
            .excludes_file(&core, &own, top.unwrap_or(root))
            .and_then(|file| List::read(&file, &[], true))
            .map(Arc::new);
        let environment = Arc::new(environment.clone());
        let fresh = || Self::fresh(root, global.clone(), fold, Arc::clone(&environment));
        let Some(top) = top else {
            return fresh();
        };
        let exclude = git
            .and_then(|git| near::reached(&git, "info/exclude"))
            .and_then(|file| List::read(&file, &[], true))
            .map(Arc::new);
        let mut rules = Self {
            lists: Vec::new(),
            excludes: exclude.into_iter().chain(global.clone()).collect(),
            here: Vec::new(),
            fold,
            environment: Arc::clone(&environment),
            left: steps_of_folder(),
        };
        rules.add_list(top);
        let Ok(rest) = root.strip_prefix(top) else {
            return rules;
        };
        let mut folder = top.to_path_buf();
        for component in rest.components() {
            let name = component.as_os_str().to_string_lossy();
            folder.push(&*name);
            if rules.ignored(&name, true) {
                return fresh();
            }
            rules.here.extend(name.chars());
            rules.here.push('/');
            rules.add_list(&folder);
        }
        rules
    }

    /// The rules at the top of the working tree `top` of a repository whose working trees
    /// share the folder `common`, where `git` itself has told its settings: the file with
    /// what is ignored everywhere, and whether the repository names that; and whether
    /// letters of both cases are told apart.
    pub(crate) fn for_repository(
        top: &Path,
        common: &Path,
        excludes: Option<&(String, bool)>,
        is_exact: bool,
    ) -> Self {
        let environment = Environment::current();
        let core = |is_foreign: bool| {
            let named = excludes.filter(|(_, own)| *own == is_foreign);
            Core {
                excludes_file: named.map(|(value, _)| value.clone()),
                ignore_case: None,
            }
        };
        let global = environment.excludes_file(&core(false), &core(true), top);
        let exclude = near::reached(common, "info/exclude");
        let lists = exclude.into_iter().chain(global);
        let lists = lists.filter_map(|file| List::read(&file, &[], true));
        let mut rules = Self {
            lists: Vec::new(),
            excludes: lists.map(Arc::new).collect(),
            here: Vec::new(),
            fold: !is_exact,
            environment: Arc::new(environment),
            left: steps_of_folder(),
        };
        rules.add_list(top);
        rules
    }

    /// The rules of a folder at `root` taken as the top of its own tree,
    /// without a repository's `info/exclude`.
    fn fresh(
        root: &Path,
        global: Option<Arc<List>>,
        fold: bool,
        environment: Arc<Environment>,
    ) -> Self {
        let mut rules = Self {
            lists: Vec::new(),
            excludes: global.into_iter().collect(),
            here: Vec::new(),
            fold,
            environment,
            left: steps_of_folder(),
        };
        rules.add_list(root);
        rules
    }

    /// Adds the `.gitignore` of `folder`, which is the folder of these
    /// rules, if it has one.
    fn add_list(&mut self, folder: &Path) {
        if let Some(list) = List::read(&folder.join(".gitignore"), &self.here, false) {
            self.lists.push(Arc::new(list));
        }
    }

    /// Whether the entry `name` of the folder is ignored; `folder` says
    /// whether it is a folder.
    #[must_use]
    pub(crate) fn ignored(&self, name: &str, folder: bool) -> bool {
        let name: Vec<char> = name.chars().collect();
        let mut path = self.here.clone();
        path.extend_from_slice(&name);
        let left = self.left.load(Ordering::Relaxed);
        let most = u32::try_from(left).unwrap_or(u32::MAX).min(OF_NAME);
        let steps = Steps::new(most);
        let entry = Named {
            name: &name,
            is_folder: folder,
            fold: self.fold,
            steps: &steps,
        };
        let mut lists = self.lists.iter().rev().chain(&self.excludes);
        let found = lists.find_map(|list| list.decide(&path, &entry));
        // Several threads can ask at once, and then it is a little more than that.
        let taken = u64::from(most - steps.left());
        self.left
            .store(left.saturating_sub(taken), Ordering::Relaxed);
        found.unwrap_or(false)
    }

    /// The rules inside the folder `name` of this folder, which lies at
    /// `path`: its `.gitignore` joins them, and a repository there starts
    /// rules of its own.
    #[must_use]
    pub(crate) fn enter(&self, name: &str, path: &Path) -> Self {
        self.enter_listed(name, path, near::exists(&path.join(".git")), true)
    }

    /// As [`Self::enter`] for a folder whose entries are known, which saves
    /// asking the system for each file: `repository` says whether `.git` is
    /// among them, `list` whether `.gitignore` is.
    #[must_use]
    pub(crate) fn enter_listed(
        &self,
        name: &str,
        path: &Path,
        repository: bool,
        list: bool,
    ) -> Self {
        if repository {
            return Self::for_folder_in(path, &self.environment);
        }
        let mut rules = self.clone();
        rules.left = steps_of_folder();
        rules.here.extend(name.chars());
        rules.here.push('/');
        if list {
            rules.add_list(path);
        }
        rules
    }
}

fn steps_of_folder() -> Arc<AtomicU64> {
    Arc::new(AtomicU64::new(OF_FOLDER))
}

/// Whether Git ignores the file at `path` or a folder that it lies in. Outside a
/// repository nothing is ignored.
pub(crate) fn is_ignored(path: &Path) -> bool {
    let Some(top) = path.parent().and_then(git::root_of) else {
        return false;
    };
    let Ok(rest) = path.strip_prefix(top) else {
        return false;
    };
    let mut rules = Rules::for_folder(top);
    let mut folder = top.to_path_buf();
    let mut names = rest.components().peekable();
    while let Some(name) = names.next() {
        let own = name.as_os_str().to_string_lossy();
        let name = composed(&own);
        let is_folder = names.peek().is_some();
        if rules.ignored(&name, is_folder) {
            return true;
        }
        if is_folder {
            folder.push(&*own);
            rules = rules.enter(&name, &folder);
        }
    }
    false
}

#[cfg(test)]
mod tests;
