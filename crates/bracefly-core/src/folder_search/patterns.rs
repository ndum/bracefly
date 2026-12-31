//! The file patterns of the folder search: the field holds entries separated by
//! commas or, pasted from a list, on lines of their own, such as `*.rs,
//! !*.test.ts`. `*` stands for any characters but a slash, `**` for any with
//! slashes and `?` for one character; upper and lower case are alike, and `\`
//! counts as a slash.
//!
//! An entry matches a file, or a folder and with it everything inside: by
//! its name, or with a slash in the entry by its path from the window's
//! folder. An entry with `!` leaves out what it matches. One that ends in a
//! slash names a folder to stay in, so `/src/, *.rs` finds the Rust files
//! in `src`; without such an entry the whole folder is searched, and with
//! no other entry every file.

use crate::ignore::glob::{Steps, wildmatch};

/// What separates the entries of the field.
const SEPARATORS: [char; 2] = [',', '\n'];

/// One entry of the field.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pattern {
    /// The entry as written, without its marks and with slashes only.
    written: String,
    /// The same for matching: in lower case.
    text: Vec<char>,
    /// Whether it is matched against names rather than paths.
    name_only: bool,
}

impl Pattern {
    /// The pattern of `entry`, which has neither its `!` nor its slash at
    /// the end any more; `None` when nothing is left of it.
    fn new(entry: &str) -> Option<Self> {
        let written = entry
            .strip_prefix("./")
            .or_else(|| entry.strip_prefix('/'))
            .unwrap_or(entry);
        if written.is_empty() {
            return None;
        }
        // Brackets stand for themselves here, unlike in ignore files, so
        // that a folder named `[id]` can be written down.
        let text = written
            .to_lowercase()
            .chars()
            .flat_map(|character| {
                let escape = matches!(character, '[' | ']').then_some('\\');
                escape.into_iter().chain([character])
            })
            .collect();
        Some(Self {
            text,
            name_only: !entry.contains('/'),
            written: written.to_owned(),
        })
    }

    /// Whether the pattern matches the entry `name` at `path`, both in
    /// lower case.
    fn matches(&self, path: &str, name: &str) -> bool {
        let subject: Vec<char> = if self.name_only { name } else { path }.chars().collect();
        // The user wrote it, and a slip can take its time as well.
        let steps = Steps::new(1_000_000);
        wildmatch(&self.text, &subject, !self.name_only, false, &steps)
    }

    /// Whether the pattern is the path of one folder, without wildcards.
    fn is_path(&self) -> bool {
        !self.name_only && !self.written.contains(['*', '?'])
    }
}

/// The entries of the field.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Patterns {
    /// The folders to stay in.
    places: Vec<Pattern>,
    /// The files to search.
    kinds: Vec<Pattern>,
    /// What is left out, each with whether it means folders only.
    excluded: Vec<(Pattern, bool)>,
}

/// What the folders down to one say about the files in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Scope {
    /// Whether it lies in a folder to stay in.
    placed: bool,
    /// Whether an entry matched one of the folders, and so everything in
    /// it.
    kind: bool,
}

impl Patterns {
    /// The patterns that `field` holds.
    #[must_use]
    pub fn parse(field: &str) -> Self {
        let mut patterns = Self::default();
        for entry in field.split(SEPARATORS) {
            let mut entry = entry.trim().replace('\\', "/");
            while entry.contains("//") {
                entry = entry.replace("//", "/");
            }
            let (entry, excluded) = match entry.strip_prefix('!') {
                Some(rest) => (rest.trim_start(), true),
                None => (entry.as_str(), false),
            };
            let (entry, folders) = match entry.strip_suffix('/') {
                Some(rest) => (rest, true),
                None => (entry, false),
            };
            let Some(pattern) = Pattern::new(entry) else {
                continue;
            };
            if excluded {
                patterns.excluded.push((pattern, folders));
            } else if folders {
                patterns.places.push(pattern);
            } else {
                patterns.kinds.push(pattern);
            }
        }
        patterns
    }

    /// The entry of the field that keeps the search in the folder at
    /// `path`, relative to the window's folder. A comma would end the
    /// entry, so any character stands for it.
    #[must_use]
    pub fn place(path: &str) -> String {
        format!("/{}/", path.replace(SEPARATORS, "?"))
    }

    /// `field` without the entries that keep the search in a folder.
    #[must_use]
    pub fn without_places(field: &str) -> String {
        let kept: Vec<&str> = field
            .split(SEPARATORS)
            .map(str::trim)
            .filter(|entry| entry.starts_with('!') || !entry.ends_with(['/', '\\']))
            .filter(|entry| !entry.is_empty())
            .collect();
        kept.join(", ")
    }

    /// The scope of the window's folder itself.
    pub(super) const fn whole(&self) -> Scope {
        Scope {
            placed: self.places.is_empty(),
            kind: self.kinds.is_empty(),
        }
    }

    /// The folders to start in, as paths from the window's folder in the
    /// order of the file tree, when each folder to stay in is given by its
    /// path; so nothing beside them is read, and a folder that the search
    /// skips by itself is searched when it is named. `None` when the walk
    /// starts at the window's folder.
    pub(super) fn starts(&self) -> Option<Vec<&str>> {
        (!self.places.is_empty() && self.places.iter().all(Pattern::is_path)).then(|| {
            let mut starts: Vec<&str> = self.places.iter().map(|place| &*place.written).collect();
            // Folder by folder: what stands between two of them comes before
            // every character of a name.
            starts.sort_by_cached_key(|start| start.to_lowercase().replace('/', "\0"));
            starts.dedup_by_key(|start| start.to_lowercase());
            starts
        })
    }

    /// Whether an entry leaves out what is at `path` with `name`.
    fn excludes(&self, path: &str, name: &str, folder: bool) -> bool {
        self.excluded
            .iter()
            .any(|(pattern, folders)| (folder || !folders) && pattern.matches(path, name))
    }

    /// The scope inside the folder `name` at `path`, both in lower case,
    /// which lies in a folder of `scope`; `None` when it is left out.
    pub(super) fn enter(&self, scope: Scope, path: &str, name: &str) -> Option<Scope> {
        let matches = |patterns: &[Pattern]| patterns.iter().any(|found| found.matches(path, name));
        (!self.excludes(path, name, true)).then(|| Scope {
            placed: scope.placed || matches(&self.places),
            kind: scope.kind || matches(&self.kinds),
        })
    }

    /// Whether the file `name` at `path`, both in lower case, in a folder of
    /// `scope` is searched.
    pub(super) fn takes(&self, scope: Scope, path: &str, name: &str) -> bool {
        scope.placed
            && (scope.kind || self.kinds.iter().any(|kind| kind.matches(path, name)))
            && !self.excludes(path, name, false)
    }
}

#[cfg(test)]
mod tests {
    use super::Patterns;

    /// Whether `field` takes the file at `path`, asked folder by folder as
    /// the walk does.
    fn takes(field: &str, path: &str) -> bool {
        let patterns = Patterns::parse(field);
        let path = path.to_lowercase();
        let mut scope = patterns.whole();
        let mut end = 0;
        while let Some(slash) = path[end..].find('/') {
            let folder = &path[..end + slash];
            let Some(inner) = patterns.enter(scope, folder, &path[end..end + slash]) else {
                return false;
            };
            scope = inner;
            end += slash + 1;
        }
        patterns.takes(scope, &path, &path[end..])
    }

    /// Checks `field` against the files it takes and those it leaves.
    fn check(field: &str, taken: &[&str], left: &[&str]) {
        for path in taken {
            assert!(takes(field, path), "{field:?} takes {path:?}");
        }
        for path in left {
            assert!(!takes(field, path), "{field:?} leaves {path:?}");
        }
    }

    #[test]
    fn names_choose_files_at_any_depth_and_an_exclamation_mark_leaves_them_out() {
        check("", &["a.rs", "x/y/b.txt"], &[]);
        check(" , ,", &["a.rs"], &[]);
        check("*.rs", &["a.rs", "x/y/B.RS"], &["a.rst", "rs", "x/a.toml"]);
        check(
            "*.ts, !*.test.ts",
            &["a.ts", "x/b.ts"],
            &["a.test.ts", "x/b.test.ts", "c.js"],
        );
        // Only entries to leave out: everything else.
        check("!*.log", &["a.rs", "log"], &["x/a.LOG"]);
        check("?.md,read*", &["a.md", "README.md"], &["ab.md"]);
        // A pasted list has an entry on each line.
        check("*.md\n!read*\n", &["a.md"], &["README.md", "a.rs"]);
        check("ÜBER*", &["x/über uns.txt"], &["uber.txt"]);
    }

    #[test]
    fn an_entry_that_matches_a_folder_means_everything_in_it() {
        check(
            "docs",
            &["docs/a.txt", "x/docs/y/b.md", "docs"],
            &["docs.txt", "x/mydocs/a.txt"],
        );
        check(
            "!dist, !*.min.js",
            &["src/a.js"],
            &["dist/a.js", "web/dist/x/b.js", "src/a.min.js"],
        );
        // With a slash at its end an exclusion means folders only.
        check("!log/", &["log"], &["log/a.txt", "x/log/b.txt"]);
    }

    #[test]
    fn a_slash_matches_paths_from_the_folder_of_the_window() {
        check(
            "src/*.rs",
            &["src/a.rs"],
            &["src/x/a.rs", "x/src/a.rs", "a.rs"],
        );
        check(
            "src/**/*.rs, ./web",
            &["src/a.rs", "src/x/y/a.rs", "web/a.css"],
            &["x/src/a.rs", "x/web/a.css"],
        );
        check("src\\main.rs", &["src/main.rs"], &["src/lib.rs"]);
        check("/readme.md", &["README.md"], &["x/README.md"]);
    }

    #[test]
    fn an_entry_ending_in_a_slash_names_a_folder_to_stay_in() {
        check(
            "/crates/core/, *.rs",
            &["crates/core/a.rs", "crates/core/src/b.rs"],
            &["crates/core/a.toml", "crates/other/a.rs", "a.rs"],
        );
        check(
            "/a/, /b/",
            &["a/x.txt", "b/c/y.txt"],
            &["x.txt", "c/a/x.txt"],
        );
        check(
            "tests/, *.rs, !old",
            &["tests/a.rs", "x/tests/y/b.rs"],
            &["tests/a.txt", "src/a.rs", "tests/old/a.rs"],
        );
        // Brackets stand for themselves.
        check(
            "/app/[id]/",
            &["app/[id]/page.tsx"],
            &["app/i/page.tsx", "app/d/page.tsx"],
        );
    }

    #[test]
    fn folders_given_by_their_paths_are_where_the_walk_starts() {
        let starts = |field: &str| {
            Patterns::parse(field)
                .starts()
                .map(|starts| starts.join(" | "))
        };
        assert_eq!(starts(""), None);
        assert_eq!(starts("*.rs"), None);
        assert_eq!(
            starts("/crates/Core/, *.rs").as_deref(),
            Some("crates/Core")
        );
        assert_eq!(starts("/src/").as_deref(), Some("src"));
        // A name could be anywhere, and so could what a wildcard matches.
        assert_eq!(starts("src/"), None);
        assert_eq!(starts("/src/, /a/*/"), None);
        // They come in the order of the tree, each once.
        assert_eq!(
            starts("/a-b/, /a/b/, /ab/, /a/, /AB/").as_deref(),
            Some("a | a/b | a-b | ab")
        );
        // Slashes too many do no harm.
        assert_eq!(starts("//src\\\\deep//").as_deref(), Some("src/deep"));
    }

    #[test]
    fn a_folder_becomes_an_entry_that_matches_it() {
        assert_eq!(Patterns::place("crates/core"), "/crates/core/");
        let field = Patterns::place("Meier, Hans/[x]");
        assert_eq!(field, "/Meier? Hans/[x]/");
        check(&field, &["Meier, Hans/[x]/a.txt"], &["Meier, Hans/a.txt"]);
        assert_eq!(
            Patterns::without_places("/src/, *.rs,, !dist/, tests\\"),
            "*.rs, !dist/"
        );
        assert_eq!(Patterns::without_places("/src/"), "");
        assert_eq!(Patterns::without_places("/src/\n*.rs\n*.md"), "*.rs, *.md");
        assert_eq!(Patterns::place("a\nb"), "/a?b/");
    }
}
