//! The commits of a repository, what each of them changed, and the text that a file had
//! in one of them.

use super::status::Kind;
use super::{Failure, Git, Repository, Task};
use crate::near;
use crate::spelling::composed;

/// The fields of a commit, each with a null behind it; the option `-z` puts the last one.
const FORMAT: &str = "--format=%H%x00%P%x00%an%x00%ae%x00%at%x00%D%x00%s%x00%b";
const FIELDS: usize = 8;

/// A commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Commit {
    /// Its number, 40 or 64 digits long.
    pub(crate) id: String,
    /// The commits that it follows: none for the first one, two for a merge.
    pub(crate) parents: Vec<String>,
    pub(crate) author: String,
    pub(crate) mail: String,
    /// When it was written, in seconds since 1970.
    pub(crate) at: i64,
    /// The branches and the tags that end with it.
    pub(crate) names: Vec<String>,
    /// The first line of its message, and the rest.
    pub(crate) subject: String,
    pub(crate) body: String,
}

impl Commit {
    /// The first digits of its number, as people write it.
    pub(crate) fn short(&self) -> &str {
        self.id.get(..7).unwrap_or(&self.id)
    }

    /// The whole message.
    pub(crate) fn message(&self) -> String {
        let body = self.body.trim_end();
        if body.is_empty() {
            self.subject.clone()
        } else {
            format!("{}\n\n{body}", self.subject)
        }
    }
}

impl Commit {
    /// The one with the fields that [`FORMAT`] names.
    fn of(own: [&str; FIELDS]) -> Self {
        let [id, parents, author, mail, at, names, subject, body] = own;
        Self {
            id: id.to_owned(),
            parents: parents.split_whitespace().map(str::to_owned).collect(),
            author: author.to_owned(),
            mail: mail.to_owned(),
            at: at.parse().unwrap_or(0),
            names: { names.split(", ") }
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .collect(),
            subject: subject.to_owned(),
            body: body.to_owned(),
        }
    }
}

/// The commits in `output`, the list that [`FORMAT`] asks for.
fn read(output: &str) -> Vec<Commit> {
    let fields: Vec<&str> = output.split('\0').collect();
    let (commits, _) = fields.as_chunks::<FIELDS>();
    commits.iter().map(|own| Commit::of(*own)).collect()
}

/// What every list of commits is asked for with.
const LIST: [&str; 7] = [
    "log",
    "-z",
    "--no-color",
    "--no-show-signature",
    "--encoding=UTF-8",
    "--decorate=short",
    FORMAT,
];

/// `count` commits of `repository` from `from` on, the latest first, without the first
/// `skip` ones.
///
/// # Errors
///
/// Why `git` does not tell them.
pub(crate) fn commits(
    git: &Git,
    repository: &Repository,
    from: &str,
    (skip, count): (usize, usize),
) -> Result<Vec<Commit>, Failure> {
    let (skip, count) = (format!("--skip={skip}"), format!("--max-count={count}"));
    let mut arguments = LIST.to_vec();
    arguments.extend([&*skip, &*count, "--end-of-options", from, "--"]);
    let output = git.read(&repository.root, &arguments)?;
    Ok(read(&String::from_utf8_lossy(&output)))
}

/// A commit that changed a file, and the path that the file has in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OfFile {
    pub(crate) commit: Commit,
    pub(crate) path: String,
    /// Whether the commit removed it.
    pub(crate) is_gone: bool,
}

/// The commits in `output`, each with what it did to one file.
fn read_of_file(output: &str) -> Vec<OfFile> {
    let mut parts = output.split('\0').peekable();
    let mut found = Vec::new();
    loop {
        let mut own = [""; FIELDS];
        for field in &mut own {
            let Some(part) = parts.next() else {
                return found;
            };
            *field = part;
        }
        // What it did stands on a line of its own; a merge can say nothing.
        let Some(code) = parts.next_if(|part| part.starts_with('\n')) else {
            continue;
        };
        let code = code.trim_start();
        let mut path = parts.next();
        if code.starts_with(['R', 'C']) {
            path = parts.next();
        }
        found.extend(path.filter(|path| !path.is_empty()).map(|path| OfFile {
            commit: Commit::of(own),
            path: path.to_owned(),
            is_gone: code.starts_with('D'),
        }));
    }
}

/// The last commits from `from` on, at most `count`, that changed the file with the
/// path `path` there, also under the names that it had before. All of the history can
/// have to be looked at for that, and `task` can stop it.
///
/// # Errors
///
/// Why `git` does not tell them.
pub(crate) fn of_file(
    git: &Git,
    repository: &Repository,
    (from, path): (&str, &str),
    count: usize,
    task: &Task,
) -> Result<Vec<OfFile>, Failure> {
    let count = format!("--max-count={count}");
    let mut arguments = LIST.to_vec();
    arguments.extend(["--follow", "--name-status", &count]);
    arguments.extend(["--end-of-options", from, "--", path]);
    let output = git.read_for(&repository.root, &arguments, Some(task))?;
    Ok(read_of_file(&String::from_utf8_lossy(&output)))
}

/// A file that a commit changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Changed {
    pub(crate) path: String,
    /// The path that it had before, when it got another name.
    pub(crate) from: Option<String>,
    pub(crate) kind: Kind,
}

/// The files in `output`, a list of `git diff-tree --name-status -z`.
fn read_changed(output: &str) -> Vec<Changed> {
    let mut parts = output.split('\0').filter(|part| !part.is_empty());
    let mut files = Vec::new();
    while let (Some(code), Some(path)) = (parts.next(), parts.next()) {
        let (kind, has_two) = match code.as_bytes()[0] {
            b'A' => (Kind::New, false),
            b'C' => (Kind::New, true),
            b'D' => (Kind::Deleted, false),
            b'R' => (Kind::Renamed, true),
            b'U' => (Kind::Conflicted, false),
            _ => (Kind::Modified, false),
        };
        let (path, from) = if has_two {
            let Some(new) = parts.next() else {
                break;
            };
            (new, (kind == Kind::Renamed).then(|| path.to_owned()))
        } else {
            (path, None)
        };
        files.push(Changed {
            path: path.to_owned(),
            from,
            kind,
        });
    }
    files
}

/// The files that `commit` changed, a merge against the branch that it was made on.
///
/// # Errors
///
/// Why `git` does not tell them.
pub(crate) fn changed(
    git: &Git,
    repository: &Repository,
    commit: &Commit,
) -> Result<Vec<Changed>, Failure> {
    let mut arguments = vec!["diff-tree", "-r", "-z", "-M", "--name-status", "--root"];
    arguments.push("--no-commit-id");
    arguments.push("--end-of-options");
    arguments.extend(commit.parents.first().map(String::as_str));
    arguments.push(&commit.id);
    let output = git.read(&repository.root, &arguments)?;
    Ok(read_changed(&String::from_utf8_lossy(&output)))
}

/// The bytes of the file at `path` in `commit`; `None` when that has no such file.
///
/// # Errors
///
/// Why `git` does not give them.
pub(crate) fn file(
    git: &Git,
    repository: &Repository,
    commit: &str,
    path: &str,
) -> Result<Option<Vec<u8>>, Failure> {
    let read = |path: &str| {
        let name = format!("{commit}:{path}");
        git.read(&repository.root, &["cat-file", "blob", &name])
    };
    let failure = match read(path) {
        Ok(bytes) => return Ok(Some(bytes)),
        Err(failure @ Failure::Said(128, _)) => failure,
        Err(failure) => return Err(failure),
    };
    // It has no such file, or it has one and cannot give it.
    match spelled(git, repository, commit, path)? {
        None => Ok(None),
        Some(own) if own == path => Err(failure),
        Some(own) => read(&own).map(Some),
    }
}

/// How `commit` writes the path of the file that lies at `path`: a disk that takes
/// capitals and small letters for the same, or accents in one piece and apart, can write it
/// otherwise. `None` when it has no such file.
fn spelled(
    git: &Git,
    repository: &Repository,
    commit: &str,
    path: &str,
) -> Result<Option<String>, Failure> {
    let folder = path
        .rsplit_once('/')
        .map(|(folder, _)| format!("{folder}/"));
    let mut arguments = vec!["ls-tree", "-z", "--name-only", "--full-tree", commit];
    arguments.extend(folder.as_deref());
    let output = git.read(&repository.root, &arguments)?;
    let output = String::from_utf8_lossy(&output);
    let mut names = output.split('\0').filter(|name| !name.is_empty());
    if names.clone().any(|name| name == path) {
        return Ok(Some(path.to_owned()));
    }
    let real = |name: &str| {
        let path = near::reached(&repository.root, name)?;
        std::fs::canonicalize(path).ok()
    };
    let here = real(path);
    let lower = |name: &str| composed(name).to_lowercase();
    let is_it = |name: &&str| lower(name) == lower(path) && here.is_some() && real(name) == here;
    Ok(names.find(is_it).map(str::to_owned))
}

#[cfg(test)]
mod tests {
    use super::{Kind, read, read_changed, read_of_file};

    #[test]
    fn commits_are_read_with_all_that_they_say() {
        let fields = |id: &str, parents: &str, names: &str, subject: &str, body: &str| {
            format!(
                "{id}\0{parents}\0An Author\0a@example.org\x001700000000\0{names}\0{subject}\0{body}\0"
            )
        };
        let text = [
            fields(
                "0123456789",
                "a b",
                "HEAD -> main, tag: v1, origin/main",
                "Merge",
                "",
            ),
            fields("abc", "", "", "First: one, two", "A body\nof two lines\n"),
        ];
        let commits = read(&text.concat());
        assert_eq!(commits.len(), 2);
        let (merge, first) = (&commits[0], &commits[1]);
        assert_eq!((merge.short(), merge.parents.len()), ("0123456", 2));
        assert_eq!(merge.names, ["HEAD -> main", "tag: v1", "origin/main"]);
        assert_eq!((merge.at, merge.message()), (1_700_000_000, "Merge".into()));
        assert_eq!((first.short(), first.names.len()), ("abc", 0));
        assert_eq!(first.message(), "First: one, two\n\nA body\nof two lines");
        assert_eq!(
            (first.author.as_str(), first.mail.as_str()),
            ("An Author", "a@example.org")
        );
        // What is cut off is no commit.
        assert_eq!(read("abc\0a\0b"), []);
    }

    #[test]
    fn the_commits_of_a_file_are_read_with_its_names() {
        let fields = |id: &str| format!("{id}\0\0A\0a@example.org\x001\0\0Subject\0Body\n\0");
        let text = [
            fields("1") + "\nM\0b c.rs\0",
            // A merge says nothing of the file.
            fields("2"),
            fields("3") + "\nR087\0a.rs\0b c.rs\0",
            fields("4") + "\nD\0a.rs\0",
            fields("5") + "\nA\0a.rs\0",
        ];
        let found = read_of_file(&text.concat());
        let told: Vec<_> = { found.iter() }
            .map(|own| (own.commit.id.as_str(), own.path.as_str(), own.is_gone))
            .collect();
        assert_eq!(
            told,
            [
                ("1", "b c.rs", false),
                ("3", "b c.rs", false),
                ("4", "a.rs", true),
                ("5", "a.rs", false)
            ]
        );
        assert_eq!(read_of_file(""), []);
        assert_eq!(read_of_file("1\0\0A\0a\x001\0\0S\0\0\nM\0"), found[..0]);
    }

    #[test]
    fn the_files_of_a_commit_are_read() {
        let text =
            "M\0src/a.rs\0A\0b c.rs\0D\0gone\0R087\0old\0new\0C100\0one\0copy\0T\0t\0R1\0cut";
        let files = read_changed(text);
        let told: Vec<_> = { files.iter() }
            .map(|file| (file.kind, file.path.as_str(), file.from.as_deref()))
            .collect();
        assert_eq!(
            told,
            [
                (Kind::Modified, "src/a.rs", None),
                (Kind::New, "b c.rs", None),
                (Kind::Deleted, "gone", None),
                (Kind::Renamed, "new", Some("old")),
                (Kind::New, "copy", None),
                (Kind::Modified, "t", None),
            ]
        );
    }

    /// Whoever made the repository has a say in what `git` lists.
    #[test]
    fn a_damaged_list_ends_soon() {
        let commit =
            "0123456789\0a b\0A\0a@example.org\x001700000000\0HEAD -> main, tag: v1\0One\0Two\n\0";
        let changed = "R087\0a.rs\0b c.rs\0M\0c\0A\0d\0";
        let of_file = format!("{commit}\nM\0b c.rs\0{commit}\nR087\0a.rs\0b c.rs\0");
        crate::testing::outlives(&[commit, changed, &of_file], 0x106, |text| {
            let text = String::from_utf8_lossy(text);
            for commit in read(&text) {
                let _ = (commit.short(), commit.message());
            }
            let _ = (read_changed(&text), read_of_file(&text));
        });
    }
}
