//! What a repository can have `git` run. The configuration of the user and of the
//! computer is trusted; that in the folder of the repository can come from somebody
//! else, with an archive or on a shared drive. It can name programs for reading files,
//! for signing in and for signatures, and scripts that run at a commit or a push.
//!
//! The list of the settings can be read without any of them being run. A list of the
//! dangerous ones would have holes, because new ones come and other programs read
//! settings of their own. So the harmless ones are known here, and every other one counts
//! as able to run something. Where that could happen while the repository is only read, it
//! is not read before the user agrees; the others are asked for before the first act.
//!
//! Files that the repository names for more settings can come later than the first look,
//! and so can scripts in a folder that it names. So the settings that name these count
//! themselves, even when nothing lies there yet.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::branches::Remote;
use super::reach::Reach;
use super::{Failure, Git, Repository};
use crate::near;

/// When a setting of a repository can run something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Matters {
    Never,
    /// Only when something is changed or a server is asked.
    WhenActing,
    /// Perhaps already when the repository is read.
    Always,
}

/// The sections whose settings run nothing in the calls of the editor, whatever they say:
/// those of `git`, and those of other programs that keep something beside them.
const HARMLESS: [&str; 78] = [
    "advice",
    "am",
    "apply",
    "author",
    "blame",
    "browser",
    "bugtraq",
    "checkout",
    "clean",
    "clone",
    "color",
    "column",
    "commit",
    "commitgraph",
    "commitizen",
    "committer",
    "completion",
    "difftool",
    "feature",
    "format",
    "fsck",
    "gh",
    "gitbutler",
    "gitcvs",
    "gitflow",
    "github",
    "gitk",
    "gitkraken",
    "gitlab",
    "gitlens",
    "gitweb",
    "gk",
    "glab",
    "graphite",
    "grep",
    "gui",
    "help",
    "hub",
    "i18n",
    "imap",
    "index",
    "init",
    "instaweb",
    "interactive",
    "log",
    "mailinfo",
    "mailmap",
    "maintenance",
    "man",
    "mergetool",
    "notes",
    "pack",
    "pager",
    "push",
    "rebase",
    "receive",
    "repack",
    "rerere",
    "revert",
    "safe",
    "sendemail",
    "sequence",
    "showbranch",
    "smartgit",
    "sourcetree",
    "sparse",
    "splitindex",
    "ssh",
    "stash",
    "status",
    "submodule",
    "tag",
    "tgit",
    "transfer",
    "user",
    "versionsort",
    "vscode",
    "worktree",
];

/// The harmless settings of the section `core`. The calls of the editor have a say of
/// their own on `core.editor`, `core.pager`, `core.fsmonitor` and what keeps the folder of
/// the repository safe from its files.
const CORE: [&str; 54] = [
    "abbrev",
    "attributesfile",
    "autocrlf",
    "bare",
    "bigfilethreshold",
    "checkroundtripencoding",
    "checkstat",
    "commentchar",
    "commentstring",
    "commitgraph",
    "compression",
    "createobject",
    "deltabasecachelimit",
    "disambiguate",
    "editor",
    "eol",
    "excludesfile",
    "filemode",
    "filesreflocktimeout",
    "fscache",
    "fsmonitor",
    "fsmonitorhookversion",
    "fsync",
    "fsyncmethod",
    "fsyncobjectfiles",
    "hidedotfiles",
    "ignorecase",
    "ignorestat",
    "logallrefupdates",
    "longpaths",
    "loosecompression",
    "maxtreedepth",
    "multipackindex",
    "notesref",
    "packedgitlimit",
    "packedgitwindowsize",
    "packedrefstimeout",
    "pager",
    "precomposeunicode",
    "preloadindex",
    "protecthfs",
    "protectntfs",
    "quotepath",
    "repositoryformatversion",
    "restrictinheritedhandles",
    "safecrlf",
    "sharedrepository",
    "sparsecheckout",
    "sparsecheckoutcone",
    "symlinks",
    "trustctime",
    "untrackedcache",
    "whitespace",
    "worktree",
];

/// Those of sections of which some settings run something.
const DIFF: [&str; 29] = [
    "algorithm",
    "autorefreshindex",
    "binary",
    "cachetextconv",
    "colormoved",
    "colormovedws",
    "context",
    "dirstat",
    "dstprefix",
    "funcname",
    "guitool",
    "ignoresubmodules",
    "indentheuristic",
    "interhunkcontext",
    "mnemonicprefix",
    "noprefix",
    "orderfile",
    "relative",
    "renamelimit",
    "renames",
    "srcprefix",
    "statgraphwidth",
    "submodule",
    "suppressblankempty",
    "tool",
    "trustexitcode",
    "wordregex",
    "wserrorhighlight",
    "xfuncname",
];
const MERGE: [&str; 17] = [
    "autostash",
    "branchdesc",
    "conflictstyle",
    "defaulttoupstream",
    "directoryrenames",
    "ff",
    "guitool",
    "log",
    "name",
    "recursive",
    "renamelimit",
    "renames",
    "renormalize",
    "stat",
    "tool",
    "verbosity",
    "verifysignatures",
];
const REMOTE: [&str; 15] = [
    "fetch",
    "followremotehead",
    "gh-resolved",
    "glab-resolved",
    "mirror",
    "partialclonefilter",
    "promisor",
    "prune",
    "prunetags",
    "push",
    "pushdefault",
    "serveroption",
    "skipdefaultupdate",
    "skipfetchall",
    "tagopt",
];
const HTTP: [&str; 9] = [
    "followredirects",
    "lowspeedlimit",
    "lowspeedtime",
    "maxrequestbuffer",
    "maxrequests",
    "minsessions",
    "postbuffer",
    "useragent",
    "version",
];
const EXTENSIONS: [&str; 9] = [
    "compatobjectformat",
    "noop",
    "objectformat",
    "partialclone",
    "preciousobjects",
    "refstorage",
    "relativeworktrees",
    "submodulepathconfig",
    "worktreeconfig",
];
/// How both sides of a merge can come together without a program of somebody else.
const STRATEGIES: [&str; 6] = ["octopus", "ort", "ours", "recursive", "resolve", "subtree"];
/// The ways to a server on another computer that `git` has itself. For any other one it
/// looks for a program of that name, or for a setting that stands for one.
const SCHEMES: [&str; 8] = [
    "ftp", "ftps", "git", "git+ssh", "http", "https", "ssh", "ssh+git",
];
const LFS: [&str; 6] = [
    "access",
    "concurrenttransfers",
    "fetchexclude",
    "fetchinclude",
    "locksverify",
    "repositoryformatversion",
];

/// A setting with its name, whose first and last part are in small letters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Setting<'a> {
    name: &'a str,
    value: &'a str,
    /// The file that it stands in, where that is one.
    file: Option<&'a str>,
    /// Whether it is one of the repository itself.
    is_own: bool,
}

/// The settings in `output`, the list with the scope and the origin of each.
fn settings_in(output: &str) -> Vec<Setting<'_>> {
    let mut parts = output.split('\0');
    let mut settings = Vec::new();
    while let (Some(scope), Some(origin), Some(setting)) =
        (parts.next(), parts.next(), parts.next())
    {
        let (name, value) = setting.split_once('\n').unwrap_or((setting, "true"));
        settings.push(Setting {
            name,
            value,
            file: origin.strip_prefix("file:"),
            is_own: matches!(scope, "local" | "worktree"),
        });
    }
    settings
}

/// Whether `value` can name a path on another computer. Asking for one tells that computer
/// who asks, because Windows signs in there by itself. `git` takes signs off some paths,
/// such as `:(optional)` and `%(prefix)/`, so one can also begin behind such a sign.
fn can_be_far(value: &str) -> bool {
    let is_name = |sign: char| sign.is_alphanumeric() || "._-+~@:/\\".contains(sign);
    let mut before = None;
    value.char_indices().any(|(at, sign)| {
        let begins = before.replace(sign).is_none_or(|before| !is_name(before));
        begins && near::is_far(&value[at..])
    })
}

/// Whether `address` leads to a folder, whose scripts a push runs, or names the program
/// that brings the commits.
fn is_of_this_computer(address: &str) -> bool {
    if let Some((program, _)) = address.split_once("::") {
        let is_name = |sign: char| sign.is_ascii_alphanumeric() || "-_.+".contains(sign);
        if !program.is_empty() && program.chars().all(is_name) {
            return true;
        }
    }
    match address.split_once("://") {
        Some((scheme, _)) => {
            let mut known = SCHEMES.iter();
            !known.any(|known| scheme.eq_ignore_ascii_case(known))
        }
        // The short form of SSH. A single letter before the colon is a drive.
        None => match address.split_once(':') {
            Some((host, _)) => host.len() < 2 || host.contains(['/', '\\']),
            None => true,
        },
    }
}

/// When the setting `name` of a repository with these `servers` can run something with
/// `value`.
fn matters(name: &str, value: &str, servers: &[&str]) -> Matters {
    use Matters::{Always, Never, WhenActing};
    let (section, rest) = name.split_once('.').unwrap_or((name, ""));
    let key = rest.rsplit('.').next().unwrap_or_default();
    let acts_unless = |is_harmless: bool| if is_harmless { Never } else { WhenActing };
    // A command that `git` runs in the place of one that it does not have.
    if section == "alias" {
        return WhenActing;
    }
    if section == "remote" && matches!(key, "url" | "pushurl") {
        return acts_unless(!is_of_this_computer(value));
    }
    if can_be_far(value) {
        return Always;
    }
    // In the place of a server an address can stand, or this folder itself.
    let is_server = || value == "." || servers.contains(&value) || !is_of_this_computer(value);
    match section {
        _ if HARMLESS.contains(&section) => Never,
        "core" if CORE.contains(&key) => Never,
        "core" => match key {
            "alternaterefscommand" | "askpass" | "gitproxy" | "hookspath" | "sshcommand" => {
                WhenActing
            }
            _ => Always,
        },
        "branch" if matches!(key, "remote" | "pushremote") => acts_unless(is_server()),
        "branch" => acts_unless(key != "mergeoptions"),
        "include" | "includeif" => WhenActing,
        "pull" if matches!(key, "twohead" | "octopus") => {
            let mut names = value.split_whitespace();
            acts_unless(names.all(|name| STRATEGIES.contains(&name)))
        }
        "pull" => Never,
        "remote" if key == "pushdefault" => acts_unless(is_server()),
        "credential" => acts_unless(matches!(
            key,
            "interactive" | "provider" | "usehttppath" | "username"
        )),
        "diff" if DIFF.contains(&key) => Never,
        "diff" => match key {
            "command" | "external" | "textconv" => WhenActing,
            _ => Always,
        },
        "extensions" if EXTENSIONS.contains(&key) => Never,
        "fetch" => acts_unless(key != "bundleuri"),
        "filter" if key == "required" || value.trim().is_empty() => Never,
        "gc" => acts_unless(!key.contains("hook")),
        "gpg" => acts_unless(matches!(
            key,
            "allowedsignersfile" | "format" | "mintrustlevel" | "revocationfile"
        )),
        "bundle" | "hook" | "url" => WhenActing,
        "http" => acts_unless(HTTP.contains(&key)),
        "lfs" if LFS.contains(&key) => Never,
        "merge" => acts_unless(MERGE.contains(&key)),
        "protocol" => acts_unless(key == "version"),
        "remote" => acts_unless(REMOTE.contains(&key)),
        "trailer" => acts_unless(!matches!(key, "cmd" | "command")),
        _ => Always,
    }
}

/// Whether `name` says how the commits of both sides come together at a pull.
fn is_of_pull(name: &str) -> bool {
    let is_of_branch = name.starts_with("branch.") && name.ends_with(".rebase");
    matches!(name, "pull.rebase" | "pull.ff") || is_of_branch
}

/// The command for ssh in `settings`, of which a later one goes before.
fn ssh_in(settings: &[Setting<'_>]) -> Option<String> {
    let mut last = settings.iter().rev();
    let own = last.find(|own| own.name == "core.sshcommand");
    own.map(|own| own.value.to_owned())
}

/// The servers in `settings`, each with the first of its addresses, as `git` writes them
/// anew where the settings have it do so.
fn remotes_in(settings: &[Setting<'_>]) -> Vec<Remote> {
    let mut remotes: Vec<Remote> = Vec::new();
    for setting in settings {
        let name = setting.name.strip_prefix("remote.");
        let name = name.and_then(|name| name.strip_suffix(".url"));
        let Some(name) = name.filter(|name| !remotes.iter().any(|own| own.name == *name)) else {
            continue;
        };
        let bases = settings.iter().filter_map(|own| {
            let base = own.name.strip_prefix("url.")?.strip_suffix(".insteadof")?;
            let rest = setting.value.strip_prefix(own.value)?;
            Some((own.value.len(), format!("{base}{rest}")))
        });
        let address = bases.max_by_key(|(length, _)| *length);
        let address = address.map_or_else(|| setting.value.to_owned(), |(_, address)| address);
        remotes.push(Remote {
            name: name.to_owned(),
            address,
        });
    }
    remotes
}

/// The list of the settings that count in `folder`.
fn list(git: &Git, folder: &Path) -> Result<String, Failure> {
    let list = [
        "config",
        "--list",
        "--show-scope",
        "--show-origin",
        "--includes",
        "-z",
    ];
    let output = git.read(folder, &list)?;
    Ok(String::from_utf8_lossy(&output).into_owned())
}

/// The command for ssh in the user's own configuration, for a call in `folder` that is
/// about no repository. One that this folder lies in has no say.
pub(super) fn ssh_of_user(git: &Git, folder: &Path) -> Option<String> {
    let list = list(&git.apart(&[]), folder).ok()?;
    let mut settings = settings_in(&list);
    settings.retain(|own| !own.is_own);
    ssh_in(&settings)
}

/// The names of the scripts in `folder` that `git` can run: every program whose name has
/// no ending, because an example has one. `None` when nobody can say which there are.
fn hooks_in(folder: &Path) -> Option<Vec<String>> {
    if near::is_far(&folder.to_string_lossy()) || near::leads_far(folder) {
        return None;
    }
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Some(Vec::new()),
        Err(_) => return None,
    };
    let mut hooks: Vec<String> = Vec::new();
    for entry in entries {
        let entry = entry.ok()?;
        let name = entry.file_name().to_string_lossy().into_owned();
        // Windows finds a program with and without this ending, in large letters too.
        let end = name.len().saturating_sub(".exe".len());
        let ending = name.get(end..).filter(|_| cfg!(windows));
        let has_ending = ending.is_some_and(|ending| ending.eq_ignore_ascii_case(".exe"));
        let name = if has_ending { &name[..end] } else { &name };
        if !name.contains('.') && is_script(&entry.path()) {
            hooks.push(name.to_owned());
        }
    }
    hooks.sort_unstable();
    hooks.dedup();
    Some(hooks)
}

#[cfg(unix)]
fn is_script(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    let file = path.metadata();
    file.is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0)
}

/// On Windows a file has no mark for a program, and its name decides. A link to another
/// computer can be one as well.
#[cfg(not(unix))]
fn is_script(path: &Path) -> bool {
    near::Content::is_at(path)
}

/// Whether both are one folder.
fn is_same(one: &Path, other: &Path) -> bool {
    let whole = |path: &Path| std::fs::canonicalize(path).ok();
    if let (Some(one), Some(other)) = (whole(one), whole(other)) {
        return one == other;
    }
    // Some drives do not say what a path stands for.
    let plain = |path: &Path| path.to_string_lossy().replace('\\', "/").to_lowercase();
    plain(one).trim_end_matches('/') == plain(other).trim_end_matches('/')
}

/// What a repository sets and brings itself, and what else the settings say of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Own {
    /// What can run something, as the user is shown it: first what runs already when the
    /// repository is only read, then the scripts, then the rest in the order of the list.
    pub(crate) programs: Vec<String>,
    /// Whether some of that can run already when the repository is only read.
    needs_word: bool,
    /// Whether there are scripts that `git` runs, those of the user's own folder as well.
    pub(super) has_hooks: bool,
    /// Whether the configuration, the user's own as well, says how the commits of both
    /// sides come together at a pull.
    pub(crate) says_how_to_pull: bool,
    /// The command for ssh, that of the user's own configuration as well.
    pub(crate) ssh: Option<String>,
    pub(crate) remotes: Vec<Remote>,
    /// The servers that get the commits of a branch, or of all where the name is empty.
    pushes: Vec<(String, String)>,
    /// The files that say all this. It is asked for again when one of them is another.
    pub(crate) files: Vec<PathBuf>,
}

impl Own {
    /// What the settings in `output` say of `repository`, whose scripts lie in `hooks`.
    fn read(output: &str, repository: &Repository, hooks: &Path) -> Self {
        let settings = settings_in(output);
        let mut own = Self {
            says_how_to_pull: settings.iter().any(|own| is_of_pull(own.name)),
            ssh: ssh_in(&settings),
            remotes: remotes_in(&settings),
            ..Self::default()
        };
        let servers = own.remotes.iter().map(|remote| remote.name.clone());
        let servers: Vec<String> = servers.collect();
        let servers: Vec<&str> = servers.iter().map(String::as_str).collect();
        let mut others = Vec::new();
        for setting in &settings {
            let file = setting.file.map(|file| repository.root.join(file));
            own.files
                .extend(file.filter(|file| !own.files.contains(file)));
            let branch = setting.name.strip_prefix("branch.");
            let branch = branch.and_then(|name| name.strip_suffix(".pushremote"));
            let branch = branch.or_else(|| (setting.name == "remote.pushdefault").then_some(""));
            if let Some(branch) = branch {
                own.pushes.retain(|(known, _)| known != branch);
                let push = (branch.to_owned(), setting.value.to_owned());
                own.pushes.push(push);
            }
            if !setting.is_own {
                continue;
            }
            let told = || format!("{} = {}", setting.name, setting.value);
            match matters(setting.name, setting.value, &servers) {
                Matters::Never => {}
                Matters::WhenActing => others.push(told()),
                Matters::Always => own.programs.push(told()),
            }
        }
        own.needs_word = !own.programs.is_empty();
        // Those of the user's own folder are the user's, but not where that is a folder of
        // each repository.
        let mut paths = settings
            .iter()
            .rev()
            .filter(|own| own.name == "core.hookspath");
        let is_of_user = paths.next().is_some_and(|path| !path.is_own);
        let of_repository = [&repository.root, &repository.common, &repository.folder];
        let is_inside = of_repository.iter().any(|folder| hooks.starts_with(folder));
        own.has_hooks = is_of_user && !is_inside;
        if !own.has_hooks {
            let names = hooks_in(hooks);
            own.has_hooks = names.as_ref().is_none_or(|names| !names.is_empty());
            if own.has_hooks {
                let place = repository.inside(hooks);
                let place = place.unwrap_or_else(|| hooks.display().to_string());
                let names = names.map(|names| format!(": {}", names.join(", ")));
                own.programs
                    .push(format!("Hooks in {place}{}", names.unwrap_or_default()));
            }
        }
        // Older versions of `git` have servers in files of their own as well.
        let servers = ["remotes", "branches"].map(|folder| repository.common.join(folder));
        for file in servers.iter().flat_map(|folder| near::entries(folder)) {
            let name = repository.inside(&file);
            others.push(name.unwrap_or_else(|| file.display().to_string()));
        }
        own.programs.append(&mut others);
        own.files.extend([
            repository.common.join("config"),
            repository.folder.join("config.worktree"),
            // Some settings count on one branch only.
            repository.folder.join("HEAD"),
            hooks.to_path_buf(),
        ]);
        own.files.extend(servers);
        own.files.sort_unstable();
        own.files.dedup();
        own
    }

    /// What `repository` sets and brings itself. Nothing of it runs for that. `agreed`
    /// says whether the user has agreed to something.
    ///
    /// # Errors
    ///
    /// If `git` does not tell it, if it finds another repository in this folder, or if the
    /// user has to agree before it is read.
    pub(crate) fn of(
        git: &Git,
        repository: &Repository,
        agreed: &dyn Fn(&str) -> bool,
    ) -> Result<Self, Failure> {
        let has_word = |programs: Vec<String>, needs_word: bool| {
            let is_agreed = !needs_word || agreed(&agreement(&repository.root, &programs));
            let distrusted = |programs| Failure::Distrusted(repository.root.clone(), programs);
            if is_agreed {
                Ok(programs)
            } else {
                Err(distrusted(programs))
            }
        };
        let Reach { far, files } = Reach::of(git, repository)?;
        let is_near = far.is_empty();
        has_word(far, !is_near)?;
        let places = [
            "rev-parse",
            "--absolute-git-dir",
            "--show-toplevel",
            "--git-path",
            "hooks",
        ];
        let places = git.read(&repository.root, &places)?;
        let places = String::from_utf8_lossy(&places).into_owned();
        let mut places = places.lines().map(|place| repository.root.join(place));
        let mut is_place = |own: &Path| places.next().is_some_and(|place| is_same(&place, own));
        if !is_place(&repository.folder) || !is_place(&repository.root) {
            return Err(Failure::Elsewhere);
        }
        let hooks = places.next().unwrap_or_default();
        let mut own = Self::read(&list(git, &repository.root)?, repository, &hooks);
        own.programs = has_word(own.programs, own.needs_word)?;
        // One that is not there yet counts from the moment on that it comes.
        own.files.extend(files);
        own.files.sort_unstable();
        own.files.dedup();
        Ok(own)
    }

    /// The server that the commits of `branch` go to when nobody has pushed it yet.
    pub(crate) fn server_for(&self, branch: &str) -> Option<&str> {
        let named = |name: &str| {
            let mut pushes = self.pushes.iter();
            pushes.find(|(own, _)| own == name)
        };
        let named = named(branch).or_else(|| named(""));
        let named = named.map(|(_, server)| server.as_str());
        let usual = || {
            let mut names = self.remotes.iter().map(|remote| remote.name.as_str());
            let origin = names.clone().find(|name| *name == "origin");
            origin.or_else(|| names.next())
        };
        named.or_else(usual)
    }
}

/// What the user agrees to when the repository in `root` may run `programs`, as the
/// session keeps it.
pub(crate) fn agreement(root: &Path, programs: &[String]) -> String {
    format!("git in\n{}\n{}", root.display(), programs.join("\n"))
}

#[cfg(test)]
mod tests;
