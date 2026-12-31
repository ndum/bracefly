//! A look at the repository that a folder lies in: where it is, what it names itself,
//! and how its files stand. Nothing of the repository runs for it ([`config`]).
//!
//! The settings are read again only when one of their files holds something else, because
//! each call of `git` starts a program.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::config::{Judged, Own, has_word, hooks_in};
use super::inside::Inside;
use super::reach::Links;
use super::status::Status;
use super::{Failure, Git, Repository, State};
use crate::near::{self, Content};

/// The largest file that is held against what it was, in bytes. A larger one counts as
/// another one each time.
const LARGEST: u64 = 16 << 20;
/// How often the settings are read again when they change while they are read.
const TRIES: usize = 3;

/// In which commit and at which path a text is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Origin {
    /// The folder of the repository.
    pub(crate) root: PathBuf,
    pub(crate) commit: String,
    pub(crate) path: String,
}

/// What a look knows of the one before.
#[derive(Clone, Debug)]
pub(crate) struct Known {
    pub(crate) repository: Repository,
    pub(crate) git: Git,
    pub(crate) own: Arc<Own>,
    /// What the files held that say what is known, in their order.
    seen: Vec<Seen>,
    /// The links in the folders of `git`, and what the folders with the files lead to.
    links: Links,
    inside: Inside,
}

/// What one of the files held that say what is known of a repository. Its time and its size
/// would say nothing: whoever can write it can choose both.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Seen {
    File(Content),
    /// The entries of a folder, and the scripts among them, where anybody can say that.
    Folder(Vec<PathBuf>, Option<Vec<String>>),
}

impl Seen {
    /// What the file at `path` holds, which says something of the repository in `root`.
    fn of(root: &Path, path: &Path) -> Self {
        // A link can stand in the place of any folder on the way by now.
        if !near::is_near(root, path) {
            return Self::File(Content::Unread);
        }
        if near::found(path).is_some_and(|found| found.is_dir()) {
            let mut entries: Vec<PathBuf> = near::entries(path).collect();
            entries.sort_unstable();
            return Self::Folder(entries, hooks_in(path));
        }
        Self::File(Content::up_to(path, LARGEST))
    }
}

/// What counts in a repository right before something is done there.
#[derive(Clone, Debug)]
pub(super) struct Now {
    pub(super) own: Arc<Own>,
    has_plain_packs: bool,
}

impl Now {
    /// `git` as it does it.
    pub(super) fn acting(&self, git: &Git) -> Git {
        // The one for ssh is the one that was agreed to, and not that of an earlier look.
        let mut git = git.unasked(self.own.ssh.as_deref());
        // Where there are no scripts, none can come meanwhile, as with the files of a commit.
        if !self.own.has_hooks {
            git = git.without_hooks();
        }
        if !self.has_plain_packs {
            git = git.without_packs();
        }
        git
    }
}

/// What a look found.
#[derive(Clone, Debug)]
pub(crate) struct Look {
    pub(crate) known: Known,
    pub(crate) status: Status,
    /// The message that `git` prepared for what the repository is in the middle of.
    pub(crate) prepared: Option<String>,
}

impl Known {
    /// What the repository sets and brings now, looked at again with `git` where one of the
    /// files that say so is another since. `agreed` is what the user has agreed to so far.
    ///
    /// # Errors
    ///
    /// As [`Own::of`].
    pub(super) fn own_now(
        &self,
        git: &Git,
        agreed: &[String],
        writes_files: bool,
    ) -> Result<Now, Failure> {
        let (own, links) = if self.is_current() {
            (Arc::clone(&self.own), self.links.clone())
        } else {
            let known = Self::of(&self.repository, git, agreed)?;
            (known.own, known.links)
        };
        // Another commit can have a repository where an ignored folder lies.
        let inside = if writes_files {
            Some(Inside::everywhere(&self.repository, &own))
        } else {
            let is_old = self.inside.is_old();
            is_old.then(|| Inside::around(&self.repository, &own))
        };
        if let Some(inside) = inside {
            has_word(&self.repository, &inside.far, &is_in(agreed))?;
        }
        let has_plain_packs = links.have_plain_packs();
        Ok(Now {
            own,
            has_plain_packs,
        })
    }

    /// Whether the files that say what is known hold what they did, and the links beside them
    /// lead where they did.
    fn is_current(&self) -> bool {
        // What nobody can read can be anything.
        let is_read = |seen: &Seen| *seen != Seen::File(Content::Unread);
        self.seen.iter().all(is_read) && self.links.are_current(&self.repository) && self.holds()
    }

    /// The same as far as they can be read.
    fn holds(&self) -> bool {
        let mut files = self.own.files.iter().zip(&self.seen);
        files.all(|(path, seen)| *seen == Seen::of(&self.repository.root, path))
    }

    /// What there is to know of `repository` before anybody looks into the folders with its
    /// files.
    fn of(repository: &Repository, git: &Git, agreed: &[String]) -> Result<Self, Failure> {
        for _ in 0..TRIES {
            let Judged { own, files, links } = Judged::of(git, repository, &is_in(agreed))?;
            let held = |path: &PathBuf| {
                let before = files.iter().find(|(own, _)| own == path);
                let before = before.map(|(_, content)| Seen::File(content.clone()));
                before.unwrap_or_else(|| Seen::of(&repository.root, path))
            };
            let known = Self {
                seen: own.files.iter().map(held).collect(),
                git: git.clone(),
                own: Arc::new(own),
                repository: repository.clone(),
                links,
                inside: Inside::default(),
            };
            // One that changed while `git` read it can hold what nobody has judged.
            if known.holds() {
                return Ok(known);
            }
        }
        Err(Failure::Changing)
    }
}

/// Whether something is among what the user has `agreed` to.
fn is_in(agreed: &[String]) -> impl Fn(&str) -> bool {
    move |word| agreed.iter().any(|own| own == word)
}

#[cfg(test)]
impl Known {
    /// The repository `repository` with what is known of it.
    pub(crate) fn for_a_test(repository: Repository, git: Git, own: Own) -> Self {
        Self {
            seen: { own.files.iter() }
                .map(|path| Seen::of(&repository.root, path))
                .collect(),
            links: Links::default(),
            inside: Inside::around(&repository, &own),
            git,
            own: Arc::new(own),
            repository,
        }
    }
}

/// Looks at `repository`. `before` is what the last look knew, `agreed` what the user has
/// agreed to so far, and `git` finds the program where the last look does not help.
///
/// # Errors
///
/// Why nothing can be said of the repository.
pub(crate) fn look(
    repository: &Repository,
    before: Option<Known>,
    agreed: &[String],
    git: impl FnOnce() -> Result<Git, Failure>,
) -> Result<Look, Failure> {
    let known = match before.filter(|known| known.repository == *repository) {
        Some(known) if known.is_current() => Ok(known),
        Some(known) => Known::of(repository, &known.git, agreed),
        None => git().and_then(|git| Known::of(repository, &git, agreed)),
    };
    let mut known = known?;
    let inside = Inside::around(repository, &known.own);
    has_word(repository, &inside.far, &is_in(agreed))?;
    let status = Status::of(&known.git, repository, &inside)?;
    known.inside = inside.without_files();
    let is_usual = status.state == State::Usual;
    let prepared = (!is_usual)
        .then(|| prepared_in(&known.repository))
        .flatten();
    Ok(Look {
        known,
        status,
        prepared,
    })
}

/// The message that `git` prepared in `repository`, without what is for the user only.
fn prepared_in(repository: &Repository) -> Option<String> {
    let text = near::read_text(&repository.folder.join("MERGE_MSG"))?;
    let lines = text.lines().filter(|line| !line.starts_with('#'));
    let text = lines.collect::<Vec<&str>>().join("\n");
    Some(text.trim().to_owned()).filter(|text| !text.is_empty())
}

/// What a commit has of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Held {
    Bytes(Vec<u8>),
    /// It has no such file.
    Nothing,
    /// The file is kept elsewhere, and the commit only says where.
    Pointer,
}

/// What the commit of `origin` has of its file.
///
/// # Errors
///
/// Why `git` does not tell it.
pub(crate) fn held_at(known: &Known, origin: &Origin) -> Result<Held, Failure> {
    let Origin { commit, path, .. } = origin;
    let bytes = super::log::file(&known.git, &known.repository, commit, path)?;
    Ok(match bytes {
        Some(bytes) if is_pointer(&bytes) => Held::Pointer,
        Some(bytes) => Held::Bytes(bytes),
        None => Held::Nothing,
    })
}

/// Whether `bytes` are not the file itself but what Git LFS puts in its place.
fn is_pointer(bytes: &[u8]) -> bool {
    bytes.len() < 1_024 && bytes.starts_with(b"version https://git-lfs.github.com/spec/")
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    use super::look;
    use super::prepared_in;
    use crate::testing::Trial;

    /// What nobody can read can hold something else each time.
    #[test]
    fn settings_that_nobody_can_read_are_judged_each_time() {
        let Some(trial) = Trial::new("look-unread") else {
            return;
        };
        assert!(trial.known().is_current());
        let path = trial.root().join(".git/config");
        let config = std::fs::read_to_string(&path).expect("settings");
        let more = format!("#{}\n", "x".repeat(1_000)).repeat(17 << 10);
        std::fs::write(&path, config + &more).expect("written");
        assert!(!trial.known().is_current());
    }

    /// A link can come into the folder of `git` at any time, and none of the files that say
    /// what is known is another by that.
    #[test]
    #[cfg(windows)]
    fn a_link_that_comes_later_has_everything_judged_again() {
        use super::super::Failure;

        let Some(trial) = Trial::new("look-links") else {
            return;
        };
        trial.place.write("home/a", "far\n");
        let look = look(&trial.repository(), None, &[], || Ok(trial.git.clone()));
        let known = look.expect("a look").known;
        assert!(known.is_current());
        assert!(known.own_now(&trial.git, &[], false).is_ok());
        if !trial.place.link_away("work/.git/refs/tags/a", "home/a") {
            return;
        }
        assert!(!known.is_current());
        let end = trial.place.away("home/a");
        let told = vec![format!(".git/refs/tags/a: {end}")];
        let distrusted = Failure::Distrusted(trial.root(), told);
        let now = known.own_now(&trial.git, &[], false).map(|_| ());
        assert_eq!(now, Err(distrusted));
    }

    /// So can another repository come between the files, and whatever is done looks for one
    /// again when the last look is some time ago.
    #[test]
    #[cfg(windows)]
    fn a_repository_that_comes_later_is_seen_before_something_is_done() {
        use super::super::Failure;
        use std::time::{Duration, Instant};

        let Some(trial) = Trial::new("look-later") else {
            return;
        };
        let known = trial.known();
        trial.write("a/.git", "gitdir: //localhost/bracefly-none/x\n");
        let told = vec!["a/.git: //localhost/bracefly-none/x".to_owned()];
        let distrusted = Failure::Distrusted(trial.root(), told);
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            match known.own_now(&trial.git, &[], false) {
                Err(failure) => return assert_eq!(failure, distrusted),
                Ok(_) => assert!(Instant::now() < deadline, "nobody looks again"),
            }
        }
    }

    /// The file can have come with the folder, so it has a limit as every other one there.
    #[test]
    fn a_prepared_message_has_a_limit() {
        let Some(trial) = Trial::new("look-message") else {
            return;
        };
        let repository = trial.repository();
        let path = repository.folder.join("MERGE_MSG");
        let write = |text: &str| std::fs::write(&path, text).expect("a message");
        assert_eq!(prepared_in(&repository), None);
        write("Merge branch 'x'\n\n# Conflicts:\n#\ta.txt\n");
        let message = prepared_in(&repository);
        assert_eq!(message.as_deref(), Some("Merge branch 'x'"));
        write(&"x".repeat(17 << 20));
        assert_eq!(prepared_in(&repository), None);
    }
}
