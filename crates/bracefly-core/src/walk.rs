//! Walking a folder for quick open and the folder search: every file below the
//! folder without the names that every folder feature skips, and, unless
//! ignored files are asked for, without what the ignore rules exclude and
//! without the folders `node_modules` and `target`. [`list`] reads one folder;
//! quick open walks with [`files`], the folder search in an order of its own.

use std::fs::DirEntry;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::file::is_online_only;
use crate::ignore::{ALWAYS_SKIPPED, HEAVY, Rules};
use crate::near;
use crate::spelling::composed;

/// The most files one walk gathers, so that a folder such as a whole disk
/// cannot fill the memory.
pub(crate) const LIMIT: usize = 500_000;

/// The ignore rules for a folder that is about to be read.
#[derive(Clone, Debug)]
pub(crate) enum Ignoring {
    /// None: ignored files are included.
    Nothing,
    /// The rules of the folder itself, as where a walk starts.
    Own(Rules),
    /// The rules of the folder above and the folder's name in it; the
    /// folder's own `.gitignore` joins them once its entries are known.
    Below(Arc<Rules>, String),
}

/// An entry of a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) name: String,
    /// Whether it is a folder; a link counts as what it points to.
    pub(crate) folder: bool,
    /// Whether it is a symbolic link.
    pub(crate) link: bool,
    /// Whether the folder says that it is a file that lies only on a server,
    /// which it does on Windows.
    pub(crate) online: bool,
}

impl Entry {
    /// The entry that `found` is; `None` for a broken link, for one that
    /// leads to another computer, for a name that means another entry, and
    /// for what is neither a file nor a folder, such as a pipe, which could
    /// let its reader wait for good.
    fn of(found: &DirEntry) -> Option<Self> {
        let kind = found.file_type().ok()?;
        if near::means_another(Path::new(&found.file_name())) {
            return None;
        }
        let link = kind.is_symlink();
        let target = if link {
            near::found(&found.path())?.file_type()
        } else {
            kind
        };
        // Windows gives the marks of a file with its name; elsewhere that would
        // be another question for each.
        let is_marked = || found.metadata().is_ok_and(|found| is_online_only(&found));
        (target.is_dir() || target.is_file()).then(|| Self {
            name: name_of(found),
            folder: target.is_dir(),
            link,
            online: cfg!(windows) && kind.is_file() && is_marked(),
        })
    }
}

/// The name of `found` as somebody types it, which leads to the entry all the same.
fn name_of(found: &DirEntry) -> String {
    let own = found.file_name().to_string_lossy().into_owned();
    let name = composed(&own);
    // Some network drives tell the two spellings apart.
    let is_other = || {
        found
            .path()
            .with_file_name(&*name)
            .symlink_metadata()
            .is_err()
    };
    if name == own || is_other() {
        return own;
    }
    name.into_owned()
}

/// The path of the file at `path` as [`files`] writes it when it lies below `root`.
pub(crate) fn as_listed(root: &Path, path: &Path) -> PathBuf {
    let rest = path.strip_prefix(root).ok();
    let rest = rest.map(|rest| root.join(&*composed(&rest.to_string_lossy())));
    rest.unwrap_or_else(|| path.to_path_buf())
}

/// How an entry of a folder stands in the order of the file tree, in which the
/// folder search lists its results as well: folders first, then files, each by
/// name without regard to case, and names that differ in nothing else as they
/// are written. `lower` is the name in lower case.
pub(crate) const fn rank<'a>(
    folder: bool,
    lower: &'a str,
    name: &'a str,
) -> (bool, &'a str, &'a str) {
    (!folder, lower, name)
}

/// What is in a folder.
pub(crate) struct Listing {
    /// The entries that the folder features do not skip, in no particular
    /// order.
    pub(crate) entries: Vec<Entry>,
    /// The ignore rules for the folders among them.
    pub(crate) rules: Option<Arc<Rules>>,
    /// Whether the system let the whole folder be read.
    pub(crate) complete: bool,
}

/// Whether the folder features skip the entry `name` under `rules`, `None`
/// where ignored files are included.
pub(crate) fn skips(rules: Option<&Rules>, name: &str, folder: bool) -> bool {
    ALWAYS_SKIPPED.contains(&name)
        || rules
            .is_some_and(|rules| (folder && HEAVY.contains(&name)) || rules.ignored(name, folder))
}

/// Whether `error` says that the file or folder at `path` went since its
/// folder was read. It says the same of a name with parts that are not
/// Unicode, which `path` does not hold.
pub(crate) fn went(error: &io::Error, path: &Path) -> bool {
    error.kind() == io::ErrorKind::NotFound
        && !path.to_string_lossy().contains(char::REPLACEMENT_CHARACTER)
}

/// What is in the folder at `path`.
pub(crate) fn list(path: &Path, ignoring: &Ignoring) -> Listing {
    let mut entries: Vec<Entry> = Vec::new();
    let mut read = || -> io::Result<()> {
        for found in std::fs::read_dir(path)? {
            entries.extend(Entry::of(&found?));
        }
        Ok(())
    };
    let complete = read().map_or_else(|error| went(&error, path), |()| true);
    let holds = |wanted: &str| {
        entries
            .iter()
            .any(|entry| entry.name.eq_ignore_ascii_case(wanted))
    };
    let rules = match ignoring {
        Ignoring::Nothing => None,
        Ignoring::Own(rules) => Some(Arc::new(rules.clone())),
        Ignoring::Below(above, name) => Some(Arc::new(above.enter_listed(
            name,
            path,
            holds(".git"),
            holds(".gitignore"),
        ))),
    };
    entries.retain(|entry| !skips(rules.as_deref(), &entry.name, entry.folder));
    Listing {
        entries,
        rules,
        complete,
    }
}

/// The files below `root`, as paths relative to it with `/` between the
/// folders, in no particular order, and whether the walk listed them all
/// before `limit` stopped it. A folder that is a symbolic link is not
/// entered, so that no link leads the walk in a circle; a file that is one
/// is listed, unless the link is broken.
#[must_use]
pub(crate) fn files(root: &Path, include_ignored: bool, limit: usize) -> (Vec<String>, bool) {
    let mut found = Vec::new();
    let ignoring = if include_ignored {
        Ignoring::Nothing
    } else {
        Ignoring::Own(Rules::for_folder(root))
    };
    let mut folders: Vec<(PathBuf, String, Ignoring)> =
        vec![(root.to_path_buf(), String::new(), ignoring)];
    while let Some((folder, prefix, ignoring)) = folders.pop() {
        let Listing { entries, rules, .. } = list(&folder, &ignoring);
        for entry in entries {
            let relative = format!("{prefix}{}", entry.name);
            if entry.folder {
                if !entry.link {
                    let path = folder.join(&entry.name);
                    let inner = match &rules {
                        Some(rules) => Ignoring::Below(Arc::clone(rules), entry.name),
                        None => Ignoring::Nothing,
                    };
                    folders.push((path, relative + "/", inner));
                }
            } else {
                if found.len() >= limit {
                    return (found, false);
                }
                found.push(relative);
            }
        }
    }
    (found, true)
}

#[cfg(test)]
mod tests {
    use super::{files, rank};
    use crate::testing::Place;

    fn sorted(mut paths: Vec<String>) -> Vec<String> {
        paths.sort();
        paths
    }

    #[test]
    fn folders_come_first_and_names_that_differ_in_case_alone_have_an_order() {
        let entries = [
            (true, "b"),
            (false, "A.txt"),
            (false, "a.txt"),
            (false, "B"),
        ];
        let ranks = entries.map(|(folder, name)| (folder, name.to_lowercase(), name));
        let ranks = ranks.each_ref();
        let ranks = ranks.map(|(folder, lower, name)| rank(*folder, lower, name));
        assert!(ranks.is_sorted() && ranks[1] != ranks[2]);
    }

    /// Links to another computer, which lead back here, and a name that Windows takes for
    /// that of the file beside it.
    #[test]
    #[cfg(windows)]
    fn the_walk_leaves_out_what_means_something_else() {
        let place = Place::new("walk-away");
        place.write("work/a.txt", "");
        place.write("home/b.txt", "");
        std::fs::write(place.exact("work\\a.txt."), "").expect("a file");
        let made = place.link_away("work/file.txt", "home/b.txt")
            && place.link_away("work/folder", "home");
        let count = std::fs::read_dir(place.join("work")).expect("a folder");
        assert_eq!(count.count(), if made { 4 } else { 2 });
        assert_eq!(files(&place.join("work"), true, 99).0, ["a.txt"]);
    }

    #[test]
    fn the_walk_skips_ignored_files_and_heavy_folders_unless_asked() {
        let root = Place::new("walk-skips");
        for file in [
            "src/main.rs",
            "src/lib.rs",
            "README.md",
            "debug.log",
            "node_modules/pkg/index.js",
            "web/target/out.js",
            "build/app.exe",
            ".git/HEAD",
            "src/.DS_Store",
        ] {
            root.write(file, "x");
        }
        root.write(".gitignore", "*.log\nbuild/\n");
        let (shown, complete) = files(&root, false, 100);
        assert!(complete);
        assert_eq!(
            sorted(shown),
            [".gitignore", "README.md", "src/lib.rs", "src/main.rs"]
        );
        let (all, _) = files(&root, true, 100);
        assert_eq!(
            sorted(all),
            [
                ".gitignore",
                "README.md",
                "build/app.exe",
                "debug.log",
                "node_modules/pkg/index.js",
                "src/lib.rs",
                "src/main.rs",
                "web/target/out.js",
            ]
        );
        let (some, complete) = files(&root, true, 3);
        assert_eq!((some.len(), complete), (3, false));
    }

    #[test]
    fn a_link_leads_nowhere() {
        let root = Place::new("walk-link");
        root.write("a/b.txt", "x");
        root.link("a/circle", &root);
        let (found, complete) = files(&root, false, 100);
        assert_eq!((found, complete), (vec!["a/b.txt".to_owned()], true));
    }

    /// Compares the walk with Git's own list of the files it does not
    /// ignore, on a folder full of rules that are easy to get wrong. It
    /// runs Git, so it runs only on request:
    /// `cargo test -p bracefly-core -- --ignored`.
    #[test]
    #[ignore = "runs the git program"]
    fn the_walk_agrees_with_git() {
        let root = Place::new("walk-git");
        let git = |arguments: &[&str]| {
            let output = std::process::Command::new("git")
                .args(arguments)
                .current_dir(&*root)
                .output()
                .expect("git runs");
            assert!(output.status.success(), "git {arguments:?} failed");
            String::from_utf8(output.stdout).expect("git writes UTF-8")
        };
        git(&["init", "--quiet"]);
        let files_and_rules: &[(&str, &str)] = &[
            (
                ".gitignore",
                "*.o\n!keep.o\n/top.txt\ndoc/frotz/\nfoo/*\n!foo/bar.c\n**/cache/\na/**/b.txt\n[Tt]emp*\n*~\n\\#hash\n",
            ),
            ("keep.o", ""),
            ("x.o", ""),
            ("top.txt", ""),
            ("sub/top.txt", ""),
            ("doc/frotz/a.txt", ""),
            ("x/doc/frotz/a.txt", ""),
            ("foo/bar.c", ""),
            ("foo/baz.c", ""),
            ("foo/deep/z.c", ""),
            ("p/cache/c.bin", ""),
            ("cache.txt", ""),
            ("a/b.txt", ""),
            ("a/x/y/b.txt", ""),
            ("a/x/c.txt", ""),
            ("Temp1.txt", ""),
            ("temporary/t.txt", ""),
            ("notes.txt~", ""),
            ("#hash", ""),
            ("lib/.gitignore", "*.txt\n!keep.txt\n"),
            ("lib/a.txt", ""),
            ("lib/keep.txt", ""),
            ("lib/inner/b.txt", ""),
            ("lib/inner/.gitignore", "!b.txt\n"),
            ("lib/inner/c.txt", ""),
            ("node_modules/m.js", ""),
        ];
        for (file, text) in files_and_rules {
            root.write(file, text);
        }
        root.write(".git/info/exclude", "excluded.txt\n");
        root.write("excluded.txt", "");
        // Git lists the files it does not ignore; the walk also skips
        // node_modules by name.
        let mut expected: Vec<String> = git(&["ls-files", "--others", "--exclude-standard"])
            .lines()
            .map(str::to_owned)
            .filter(|path| !path.starts_with("node_modules/"))
            .collect();
        expected.sort();
        assert_eq!(sorted(files(&root, false, 1000).0), expected);
    }
}
