//! The branches of a repository and of its servers, the latest first.

use super::{Failure, Git, Repository};

/// The fields of a branch, with a null behind each but the last, which ends the line.
const FORMAT: &str = "--format=%(HEAD)%00%(refname)%00%(symref)%00%(upstream:short)%00\
                      %(upstream:track,nobracket)%00%(committerdate:unix)%00%(contents:subject)";

/// A branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Branch {
    /// Its name, without that of the server.
    pub(crate) name: String,
    /// The server that has it; `None` for a branch of this repository.
    pub(crate) remote: Option<String>,
    pub(crate) is_current: bool,
    /// The branch on a server that it goes with.
    pub(crate) upstream: Option<String>,
    /// How many commits only it has and how many only that one.
    pub(crate) ahead: usize,
    pub(crate) behind: usize,
    /// Whether the server has that branch no more.
    pub(crate) is_gone: bool,
    /// When its last commit was made, in seconds since 1970, and what that says.
    pub(crate) at: i64,
    pub(crate) subject: String,
}

impl Branch {
    /// Its name with that of the server.
    pub(crate) fn whole_name(&self) -> String {
        match &self.remote {
            Some(remote) => format!("{remote}/{}", self.name),
            None => self.name.clone(),
        }
    }

    /// The name that nothing else has: a tag can be called as a branch.
    pub(crate) fn reference(&self) -> String {
        let folder = if self.remote.is_some() {
            "remotes"
        } else {
            "heads"
        };
        format!("refs/{folder}/{}", self.whole_name())
    }
}

/// The servers of a repository, each with its address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Remote {
    pub(crate) name: String,
    pub(crate) address: String,
}

/// The branches in `output`, the list that [`FORMAT`] asks for, of a repository with the
/// servers `remotes`.
fn read(output: &str, remotes: &[Remote]) -> Vec<Branch> {
    let branch = |line: &str| {
        let mut fields = line.splitn(7, '\0');
        let mut field = || fields.next();
        let is_current = field()? == "*";
        let name = field()?;
        // What only stands for another one, such as `origin/HEAD`.
        if !field()?.is_empty() {
            return None;
        }
        let (remote, name) = match name.strip_prefix("refs/remotes/") {
            None => (None, name.strip_prefix("refs/heads/")?),
            Some(rest) => {
                // The name of a server can have a slash as well.
                let known = remotes.iter().map(|remote| remote.name.as_str());
                let known = known.filter_map(|name| {
                    let rest = rest.strip_prefix(name)?.strip_prefix('/')?;
                    Some((name, rest))
                });
                let own = known.max_by_key(|(name, _)| name.len());
                let (remote, name) = own.or_else(|| rest.split_once('/'))?;
                (Some(remote.to_owned()), name)
            }
        };
        // `git` makes none of these, and in a command it would be something else.
        if name.starts_with('-') {
            return None;
        }
        let upstream = field()?;
        let track = field()?;
        let count = |word: &str| {
            let mut parts = track.split(", ").filter_map(|part| part.strip_prefix(word));
            let number = parts.next().and_then(|rest| rest.trim().parse().ok());
            number.unwrap_or(0)
        };
        Some(Branch {
            name: name.to_owned(),
            remote,
            is_current,
            upstream: (!upstream.is_empty()).then(|| upstream.to_owned()),
            ahead: count("ahead"),
            behind: count("behind"),
            is_gone: track == "gone",
            at: field()?.parse().unwrap_or(0),
            subject: field()?.to_owned(),
        })
    };
    output.lines().filter_map(branch).collect()
}

/// The branches of `repository` with the servers `remotes`, the latest first.
///
/// # Errors
///
/// Why `git` does not tell them.
pub(crate) fn all(
    git: &Git,
    repository: &Repository,
    remotes: &[Remote],
) -> Result<Vec<Branch>, Failure> {
    let list = [
        "for-each-ref",
        "--sort=-committerdate",
        FORMAT,
        "refs/heads",
        "refs/remotes",
    ];
    let output = git.read(&repository.root, &list)?;
    Ok(read(&String::from_utf8_lossy(&output), remotes))
}

/// Whether `name` can be that of a new branch, by the rules of `git check-ref-format`.
pub(crate) fn is_name(name: &str) -> bool {
    let is_wrong = |sign: char| sign.is_control() || " ~^:?*[\\\u{7F}".contains(sign);
    let mut parts = name.split('/');
    !name.is_empty()
        && !name.starts_with('-')
        && !name.ends_with('.')
        && name != "@"
        && name != "HEAD"
        && !name.contains("..")
        && !name.contains("@{")
        && !name.contains(is_wrong)
        && parts.all(|part| !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock"))
}

#[cfg(test)]
mod tests {
    use super::{Remote, is_name, read};

    #[test]
    fn branches_are_read_with_their_place_beside_the_server() {
        let remote = |name: &str| Remote {
            name: name.to_owned(),
            address: String::new(),
        };
        let lines = [
            "*\0refs/heads/main\0\0origin/main\0ahead 2, behind 11\x00100\0One: two",
            " \0refs/heads/feature/a\0\0origin/feature/a\0gone\x0090\0",
            " \0refs/heads/own\0\0\0\x0080\0c",
            " \0refs/remotes/origin/HEAD\0refs/remotes/origin/main\0\0\x0080\0c",
            " \0refs/remotes/origin/feature/a\0\0\0\x0070\0d",
            " \0refs/remotes/team/fork/b\0\0\0\x0060\0e",
            " \0refs/remotes/team/c\0\0\0\x0060\0e",
            " \0refs/remotes/unknown/b\0\0\0\x0060\0e",
            "nonsense",
            " \0refs/tags/v1\0\0\0\x0060\0e",
            " \0refs/heads/--orphan=x\0\0\0\x0060\0e",
            " \0refs/remotes/origin/--discard-changes\0\0\0\x0060\0e",
        ];
        let remotes = ["team", "origin", "team/fork"].map(remote);
        let branches = read(&lines.join("\n"), &remotes);
        let names: Vec<String> = branches.iter().map(super::Branch::whole_name).collect();
        assert_eq!(
            names,
            [
                "main",
                "feature/a",
                "own",
                "origin/feature/a",
                "team/fork/b",
                "team/c",
                "unknown/b"
            ]
        );
        let main = &branches[0];
        assert_eq!((main.ahead, main.behind, main.at), (2, 11, 100));
        assert!(main.is_current && !main.is_gone && !branches[1].is_current);
        assert_eq!(main.upstream.as_deref(), Some("origin/main"));
        assert_eq!(main.subject, "One: two");
        assert!(branches[1].is_gone && branches[2].upstream.is_none());
        assert_eq!(branches[4].remote.as_deref(), Some("team/fork"));
        assert_eq!(branches[5].remote.as_deref(), Some("team"));
    }

    #[test]
    fn a_name_follows_the_rules_for_branches() {
        for name in ["main", "feature/a-b", "fix_1.2", "\u{E4}", "a@b"] {
            assert!(is_name(name), "{name}");
        }
        for name in [
            "", "-a", "a b", "a..b", "a.", "a/", "/a", "a//b", ".a", "a/.b", "a.lock", "a~1",
            "a:b", "a?", "a*", "a[", "a\\b", "@", "HEAD", "a@{1}", "a\tb", "a^",
        ] {
            assert!(!is_name(name), "{name}");
        }
    }

    #[test]
    fn a_damaged_list_ends_soon() {
        let sample = "*\0refs/heads/main\0\0origin/main\0ahead 2, behind 11\x00100\0One: two\n \0refs/remotes/\
                      origin/HEAD\0refs/remotes/origin/main\0\0\x0080\0c\n";
        let remotes = ["origin", ""].map(|name| Remote {
            name: name.to_owned(),
            address: String::new(),
        });
        crate::testing::outlives(&[sample], 0xB7A, |text| {
            for branch in read(&String::from_utf8_lossy(text), &remotes) {
                let _ = (branch.whole_name(), is_name(&branch.whole_name()));
            }
        });
    }
}
