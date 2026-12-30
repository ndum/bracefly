//! A look at the repository that a folder lies in: where it is, what it names itself,
//! and how its files stand. Nothing of the repository runs for it ([`config`]).
//!
//! The settings are read again only when one of their files is another, because each call
//! of `git` starts a program.

use std::path::PathBuf;
use std::sync::Arc;

use super::config::Own;
use super::status::Status;
use super::{Failure, Git, Repository, State};
use crate::near;
use crate::save::FileStamp;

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
    /// The state of the files that say what is known, in their order.
    stamps: Vec<Option<FileStamp>>,
}

/// What a look found.
#[derive(Clone, Debug)]
pub(crate) struct Look {
    pub(crate) known: Known,
    pub(crate) status: Status,
    /// The message that `git` prepared for what the repository is in the middle of.
    pub(crate) prepared: Option<String>,
}

fn stamps_of(own: &Own) -> Vec<Option<FileStamp>> {
    // A folder is another one when an entry comes or goes.
    let files = own.files.iter();
    files.map(|path| FileStamp::of(path).ok()).collect()
}

impl Known {
    /// What the repository sets and brings now, looked at again with `git` where one of the
    /// files that say so is another since. `agreed` is what the user has agreed to so far.
    ///
    /// # Errors
    ///
    /// As [`Own::of`].
    pub(super) fn own_now(&self, git: &Git, agreed: &[String]) -> Result<Arc<Own>, Failure> {
        if self.stamps == stamps_of(&self.own) {
            return Ok(Arc::clone(&self.own));
        }
        let is_agreed = |word: &str| agreed.iter().any(|own| own == word);
        Own::of(git, &self.repository, &is_agreed).map(Arc::new)
    }

    /// What there is to know of `repository`.
    fn of(repository: Repository, git: Git, agreed: &[String]) -> Result<Self, Failure> {
        let is_agreed = |word: &str| agreed.iter().any(|own| own == word);
        let own = Own::of(&git, &repository, &is_agreed)?;
        Ok(Self {
            stamps: stamps_of(&own),
            git,
            own: Arc::new(own),
            repository,
        })
    }
}

#[cfg(test)]
impl Known {
    /// The repository `repository` with what is known of it.
    pub(crate) fn for_a_test(repository: Repository, git: Git, own: Own) -> Self {
        Self {
            stamps: stamps_of(&own),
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
    repository: Repository,
    before: Option<Known>,
    agreed: &[String],
    git: impl FnOnce() -> Result<Git, Failure>,
) -> Result<Look, Failure> {
    let known = match before.filter(|known| known.repository == repository) {
        Some(known) if known.stamps == stamps_of(&known.own) => Ok(known),
        Some(known) => Known::of(repository, known.git, agreed),
        None => git().and_then(|git| Known::of(repository, git, agreed)),
    };
    let known = known?;
    let status = Status::of(&known.git, &known.repository)?;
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
    use super::prepared_in;
    use crate::testing::Trial;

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
