//! What differs in a repository from its last commit: the branch with its place beside
//! that of the server, and every file that is new, changed, gone or in conflict. The
//! form is `git status --porcelain=v2 -z`, which `git` keeps stable for programs.

use std::collections::HashMap;

use super::inside::Inside;
use super::{Failure, Git, Repository, State};

/// The most files that are listed. A folder with files of a build that nobody ignores can
/// have any number of them.
const MOST: usize = 20_000;

/// What lies inside of another repository is that one's own business: its settings could
/// name programs as well. On Windows the editor looks for new files itself ([`super::inside`]).
const ARGUMENTS: [&str; 6] = [
    "status",
    "--porcelain=v2",
    "--branch",
    if cfg!(windows) {
        "--untracked-files=no"
    } else {
        "--untracked-files=all"
    },
    "--ignore-submodules=dirty",
    "-z",
];

/// What became of a file since the last commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind {
    /// Two branches changed it, and nobody has decided yet.
    Conflicted,
    Modified,
    /// `git` does not know it yet, or the last commit has no such file.
    New,
    Deleted,
    Renamed,
}

/// A file that differs from the last commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Change {
    /// Its path inside the repository, with slashes.
    pub(crate) path: String,
    /// The path that it had, when it got another name.
    pub(crate) from: Option<String>,
    pub(crate) kind: Kind,
    /// Whether `git` knows it, so that a commit can name it.
    pub(crate) is_known: bool,
    /// Whether it is another repository inside this one.
    pub(crate) is_module: bool,
    /// Whether the index has it otherwise than the last commit, because somebody staged it
    /// or a merge brought it.
    pub(crate) is_staged: bool,
    /// Whether the file is another one than in the index.
    pub(crate) is_open: bool,
    /// Whether only one side of a conflict has the file, which has no marks of `git` then.
    pub(crate) is_one_sided: bool,
}

/// The branch on a server that the current one goes with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Upstream {
    /// Its name, such as `origin/main`.
    pub(crate) name: String,
    /// How many commits only this repository has and how many only the server; `None`
    /// when the server has no such branch any more.
    pub(crate) apart: Option<(usize, usize)>,
}

/// The state of a repository.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Status {
    /// The last commit; `None` in a repository without one.
    pub(crate) commit: Option<String>,
    /// The current branch; `None` when a commit is checked out and no branch.
    pub(crate) branch: Option<String>,
    pub(crate) upstream: Option<Upstream>,
    pub(crate) changes: Vec<Change>,
    /// Whether there are more changes than these.
    pub(crate) is_cut: bool,
    /// What the repository is in the middle of.
    pub(crate) state: State,
}

/// What `code`, the letters for the index and for the file, says of a file.
fn kind_of(code: &str) -> Kind {
    let mut letters = code.chars();
    let (index, file) = (letters.next().unwrap_or('.'), letters.next().unwrap_or('.'));
    match (index, file) {
        (_, 'D') | ('D', _) => Kind::Deleted,
        ('A' | 'C', _) | (_, 'A') => Kind::New,
        ('R', _) | (_, 'R') => Kind::Renamed,
        _ => Kind::Modified,
    }
}

/// The field `at` of `entry`, whose fields stand between blanks, and all that follows it.
fn from_field(entry: &str, at: usize) -> Option<&str> {
    entry.splitn(at + 1, ' ').nth(at)
}

impl Status {
    /// Reads what `git` wrote.
    fn read(output: &str) -> Self {
        let mut status = Self::default();
        let mut parts = output.split('\0');
        // A file that was taken out of the index and lies there still comes twice.
        let mut places: HashMap<String, usize> = HashMap::new();
        while let Some(part) = parts.next() {
            if let Some(header) = part.strip_prefix("# ") {
                status.take_header(header);
                continue;
            }
            let is_module = part
                .split(' ')
                .nth(2)
                .is_some_and(|sub| sub.starts_with('S'));
            let code = part.split(' ').nth(1).unwrap_or_default();
            let letter = |at: usize| code.as_bytes().get(at).copied().unwrap_or(b'.');
            let change = |path: Option<&str>, kind| {
                Some(Change {
                    path: path?.to_owned(),
                    from: None,
                    kind,
                    is_known: true,
                    is_module,
                    is_staged: letter(0) != b'.',
                    is_open: letter(1) != b'.',
                    is_one_sided: false,
                })
            };
            let change = match part.as_bytes().first() {
                Some(b'1') => change(from_field(part, 8), kind_of(code)),
                Some(b'2') => {
                    // One that was copied leaves the other file as it is.
                    let from = parts.next().filter(|_| code.contains('R'));
                    let own = change(from_field(part, 9), kind_of(code));
                    own.map(|own| Change {
                        from: from.map(str::to_owned),
                        ..own
                    })
                }
                Some(b'u') => {
                    let own = change(from_field(part, 10), Kind::Conflicted);
                    own.map(|own| Change {
                        is_one_sided: !matches!(code, "UU" | "AA"),
                        ..own
                    })
                }
                Some(b'?') => change(part.get(2..), Kind::New).map(|own| Change {
                    is_known: false,
                    is_module: own.path.ends_with('/'),
                    is_staged: false,
                    is_open: true,
                    ..own
                }),
                _ => None,
            };
            let Some(change) = change.filter(|change| !change.path.is_empty()) else {
                continue;
            };
            if let Some(place) = places.get(&change.path) {
                let known = &mut status.changes[*place];
                (known.kind, known.is_open) = (Kind::Modified, true);
                continue;
            }
            if status.changes.len() >= MOST {
                status.is_cut = true;
                break;
            }
            places.insert(change.path.clone(), status.changes.len());
            status.changes.push(change);
        }
        // Where a file with the old name of another one is there again, nothing was
        // renamed: that one is new, and this one changed.
        for index in 0..status.changes.len() {
            let from = status.changes[index].from.as_ref();
            let Some(place) = from.and_then(|from| places.get(from)).copied() else {
                continue;
            };
            let renamed = &mut status.changes[index];
            (renamed.kind, renamed.from) = (Kind::New, None);
            let again = &mut status.changes[place];
            if again.kind == Kind::New {
                again.kind = Kind::Modified;
            }
        }
        status.changes.sort_by_cached_key(|change| {
            let is_settled = change.kind != Kind::Conflicted;
            (is_settled, change.path.to_lowercase())
        });
        status
    }

    fn take_header(&mut self, header: &str) {
        let (name, value) = header.split_once(' ').unwrap_or((header, ""));
        match name {
            "branch.oid" => {
                self.commit = Some(value)
                    .filter(|own| *own != "(initial)")
                    .map(str::to_owned);
            }
            "branch.head" => {
                self.branch = Some(value)
                    .filter(|own| *own != "(detached)")
                    .map(str::to_owned);
            }
            "branch.upstream" => {
                self.upstream = Some(Upstream {
                    name: value.to_owned(),
                    apart: None,
                });
            }
            "branch.ab" => {
                let mut numbers = value
                    .split(' ')
                    .filter_map(|own| own.trim_start_matches(['+', '-']).parse().ok());
                if let Some(upstream) = &mut self.upstream {
                    upstream.apart = numbers.next().zip(numbers.next());
                }
            }
            _ => {}
        }
    }

    /// The state of `repository`, where `inside` has the new files as far as `git` is not
    /// asked for them.
    ///
    /// # Errors
    ///
    /// Why `git` does not tell it.
    pub(super) fn of(git: &Git, repository: &Repository, inside: &Inside) -> Result<Self, Failure> {
        let (mut output, is_whole) = git.read_start(&repository.root, &ARGUMENTS, None)?;
        if !is_whole {
            // The last path is cut as well.
            let end = output.iter().rposition(|byte| *byte == 0);
            output.truncate(end.map_or(0, |end| end + 1));
        }
        // They come as `git` tells them.
        for path in &inside.new {
            output.extend([b"? ", path.as_bytes(), b"\0"].concat());
        }
        let mut status = Self::read(&String::from_utf8_lossy(&output));
        status.is_cut |= !is_whole || inside.is_cut;
        status.state = repository.state();
        Ok(status)
    }

    /// Whether files are in conflict.
    pub(crate) fn has_conflicts(&self) -> bool {
        // They come first.
        let first = self.changes.first();
        first.is_some_and(|change| change.kind == Kind::Conflicted)
    }
}

#[cfg(test)]
mod tests {
    use super::{Change, Kind, MOST, Status, Upstream};

    /// The path of each change with what became of it and the path that it had.
    fn renamed(status: &Status) -> Vec<(&str, Kind, Option<&str>)> {
        let changes = status.changes.iter();
        changes
            .map(|change| (&*change.path, change.kind, change.from.as_deref()))
            .collect()
    }

    /// The old name belongs to the new file that has it by now.
    #[test]
    fn a_file_whose_old_name_is_taken_again_is_a_new_one() {
        let status = read(&[
            &format!("2 R. N... 100644 100644 100644 {HASH} {HASH} R100 b.example"),
            "b",
            &format!("2 R. N... 100644 100644 100644 {HASH} {HASH} R090 d"),
            "c",
            "? b",
        ]);
        let expected = [
            ("b", Kind::Modified, None),
            ("b.example", Kind::New, None),
            ("d", Kind::Renamed, Some("c")),
        ];
        assert_eq!(renamed(&status), expected);
        assert!(!status.changes[0].is_known && status.changes[1].is_known);
    }

    #[test]
    fn a_copy_leaves_the_other_file_as_it_is() {
        let status = read(&[
            &format!("2 C. N... 100644 100644 100644 {HASH} {HASH} C100 copy"),
            "one",
        ]);
        assert_eq!(renamed(&status), [("copy", Kind::New, None)]);
    }

    #[test]
    fn what_is_staged_and_what_is_not_is_told_apart() {
        let entry = |code: &str, path: &str| {
            format!("1 {code} N... 100644 100644 100644 {HASH} {HASH} {path}")
        };
        let conflict = |code: &str, path: &str| {
            format!("u {code} N... 100644 100644 100644 100644 {HASH} {HASH} {HASH} {path}")
        };
        let parts = [
            entry(".M", "a"),
            entry("M.", "b"),
            entry("MM", "c"),
            "? d".to_owned(),
            conflict("UU", "e"),
            conflict("UD", "f"),
        ];
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        let status = read(&parts);
        let told: Vec<_> = { status.changes.iter() }
            .map(|own| (&*own.path, own.is_staged, own.is_open, own.is_one_sided))
            .collect();
        let expected = [
            ("e", true, true, false),
            ("f", true, true, true),
            ("a", false, true, false),
            ("b", true, false, false),
            ("c", true, true, false),
            ("d", false, true, false),
        ];
        assert_eq!(told, expected);
    }

    fn read(parts: &[&str]) -> Status {
        let parts = parts.iter().map(|part| format!("{part}\0"));
        Status::read(&parts.collect::<String>())
    }

    const HASH: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

    /// Each change with the letter of its kind.
    fn told(status: &Status) -> Vec<String> {
        let change = |change: &Change| {
            let kind = match change.kind {
                Kind::Conflicted => 'C',
                Kind::Modified => 'M',
                Kind::New => 'N',
                Kind::Deleted => 'D',
                Kind::Renamed => 'R',
            };
            let from = change.from.as_ref();
            let from = from.map_or(String::new(), |from| format!(" from {from}"));
            let known = if change.is_known { "" } else { " unknown" };
            let module = if change.is_module { " module" } else { "" };
            format!("{kind} {}{from}{known}{module}", change.path)
        };
        status.changes.iter().map(change).collect()
    }

    #[test]
    fn the_branch_and_its_place_beside_the_server_are_read() {
        let status = read(&[
            &format!("# branch.oid {HASH}"),
            "# branch.head feature/a b",
            "# branch.upstream origin/feature/a b",
            "# branch.ab +2 -11",
        ]);
        assert_eq!(status.commit.as_deref(), Some(HASH));
        assert_eq!(status.branch.as_deref(), Some("feature/a b"));
        let upstream = |apart| {
            Some(Upstream {
                name: "origin/feature/a b".to_owned(),
                apart,
            })
        };
        assert_eq!(status.upstream, upstream(Some((2, 11))));
        // One whose branch on the server is gone has no numbers.
        let status = read(&["# branch.upstream origin/feature/a b"]);
        assert_eq!(status.upstream, upstream(None));
        // A new repository, and one with a commit instead of a branch.
        let status = read(&["# branch.oid (initial)", "# branch.head main"]);
        assert_eq!((status.commit, status.branch), (None, Some("main".into())));
        let status = read(&["# branch.head (detached)"]);
        assert_eq!((status.branch, status.upstream), (None, None));
    }

    #[test]
    fn every_kind_of_a_change_is_read() {
        let usual = |code: &str, path: &str| {
            format!("1 {code} N... 100644 100644 100644 {HASH} {HASH} {path}")
        };
        let renamed = format!("2 R. N... 100644 100644 100644 {HASH} {HASH} R100 new name.rs");
        let conflicted = format!("u UU N... 100644 100644 100644 100644 {HASH} {HASH} {HASH} z.rs");
        let module = format!("1 .M S.M. 160000 160000 160000 {HASH} {HASH} lib");
        let status = read(&[
            &usual(".M", "src/b.rs"),
            &usual("M.", "src/A.rs"),
            &usual("MM", "a b/c.rs"),
            &usual(".T", "t"),
            &usual("A.", "added"),
            &usual("AM", "added too"),
            &usual(".A", "meant"),
            &usual(".D", "gone"),
            &usual("D.", "gone too"),
            &renamed,
            "old name.rs",
            &conflicted,
            &module,
            "? un known.txt",
            "? inner/",
            "! ignored",
        ]);
        assert_eq!(
            told(&status),
            [
                "C z.rs",
                "M a b/c.rs",
                "N added",
                "N added too",
                "D gone",
                "D gone too",
                "N inner/ unknown module",
                "M lib module",
                "N meant",
                "R new name.rs from old name.rs",
                "M src/A.rs",
                "M src/b.rs",
                "M t",
                "N un known.txt unknown",
            ]
        );
        assert!(status.has_conflicts());
        // A file that only left the index is there still.
        let status = read(&[&usual("D.", "a.rs"), "? a.rs"]);
        assert_eq!(told(&status), ["M a.rs"]);
        assert!(!status.has_conflicts());
    }

    #[test]
    fn a_text_of_any_kind_is_read_without_harm() {
        let status = read(&[
            "",
            "1",
            "1 .M",
            "2 R. x",
            "u",
            "?",
            "? ",
            "# ",
            "# branch.ab",
            "9 a",
        ]);
        assert_eq!(told(&status), [""; 0]);
        let many: String = (0..MOST + 5)
            .map(|number| format!("? {number}\0"))
            .collect();
        let status = Status::read(&many);
        assert_eq!((status.changes.len(), status.is_cut), (MOST, true));
    }

    #[test]
    fn a_damaged_list_ends_soon() {
        let sample = format!(
            "# branch.oid {HASH}\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +1 -2\0\
             1 .M N... 100644 100644 100644 {HASH} {HASH} a b\0\
             2 R. N... 100644 100644 100644 {HASH} {HASH} R100 b\0c\0\
             u UU N... 100644 100644 100644 100644 {HASH} {HASH} {HASH} e\0? d\0! f\0"
        );
        crate::testing::outlives(&[&sample], 0x57A7, |text| {
            let _ = Status::read(&String::from_utf8_lossy(text));
        });
    }
}
