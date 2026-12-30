//! Where the files of a repository lead `git` as soon as it is called, before anybody can
//! judge its settings: to other files with settings, to the folder that further working
//! trees share, to that of the files, and to objects that lie elsewhere. Windows signs in
//! at every computer that it is asked for a file, so none of these is followed to another
//! one before the user agrees.
//!
//! `git` itself reads the settings here, out of a single file and outside of any
//! repository, so that both mean the same.

use std::fs;
use std::path::{Path, PathBuf};

use super::{Failure, Git, Repository};
use crate::near::{self, Content};

/// The largest file with settings, in bytes, and the most that one leads to.
const LARGEST: u64 = 16 << 20;
const MOST: usize = 100;
/// How often one file leads to the next, as `git` has it for settings and for objects.
const DEEPEST: usize = 10;
const OBJECTS: usize = 5;

/// What the files of a repository name that `git` follows at once.
#[derive(Debug, Default)]
pub(super) struct Reach {
    /// What leads to another computer, as the user is shown it.
    pub(super) far: Vec<String>,
    /// The files with more settings, whether they are there or not.
    pub(super) files: Vec<PathBuf>,
}

impl Reach {
    /// Where the files of `repository` lead.
    ///
    /// # Errors
    ///
    /// If `git` cannot read a file with settings.
    pub(super) fn of(git: &Git, repository: &Repository) -> Result<Self, Failure> {
        let mut reach = Self::default();
        if cfg!(windows) {
            reach.follow_links(repository, &repository.folder, 2);
            if repository.common != repository.folder {
                reach.follow_links(repository, &repository.common, 2);
            }
            let named = repository.folder.join("commondir");
            let common = Content::up_to(&named, LARGEST).text().unwrap_or_default();
            if near::reached(&repository.folder, common.trim()).is_none() {
                reach.add(repository, &named, common.trim());
            }
            reach.follow_objects(repository, &repository.common.join("objects"), 0);
        }
        // `git` reads the settings of a working tree beside those of all.
        for file in [
            repository.common.join("config"),
            repository.folder.join("config.worktree"),
        ] {
            reach.follow_settings(git, repository, &file, 0)?;
        }
        Ok(reach)
    }

    /// Notes that `file` names `told` on another computer.
    fn add(&mut self, repository: &Repository, file: &Path, told: &str) {
        let name = repository.inside(file);
        let name = name.unwrap_or_else(|| file.display().to_string());
        self.far.push(format!("{name}: {told}"));
    }

    /// Looks for links to another computer in `folder`, so many folders deep. Nobody makes
    /// them by a clone, but an archive can bring them.
    fn follow_links(&mut self, repository: &Repository, folder: &Path, deep: usize) {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_symlink() {
                if let Some(end) = near::far_end(&path) {
                    self.add(repository, &path, &end);
                }
            } else if kind.is_dir() && deep > 0 {
                self.follow_links(repository, &path, deep - 1);
            }
        }
    }

    /// Follows the list of further folders with objects in `folder`.
    fn follow_objects(&mut self, repository: &Repository, folder: &Path, deep: usize) {
        let Some(list) = near::reached(folder, "info/alternates") else {
            // The link itself is told of already.
            return;
        };
        let text = match Content::up_to(&list, LARGEST) {
            Content::Nothing => return,
            Content::Unread => return self.add(repository, &list, "?"),
            content => content.text().unwrap_or_default(),
        };
        let lines = text.lines().map(str::trim);
        for line in lines.filter(|line| !line.is_empty() && !line.starts_with('#')) {
            // One in quotation marks can write its signs in another way.
            let is_plain = !line.starts_with('"');
            match near::reached(folder, line).filter(|_| is_plain && deep < OBJECTS) {
                Some(next) => self.follow_objects(repository, &next, deep + 1),
                None => self.add(repository, &list, line),
            }
        }
    }

    /// Follows the settings in `file` that name others or the folder of the files.
    fn follow_settings(
        &mut self,
        git: &Git,
        repository: &Repository,
        file: &Path,
        deep: usize,
    ) -> Result<(), Failure> {
        let text = match Content::up_to(file, LARGEST) {
            Content::Nothing => return Ok(()),
            Content::Unread => {
                self.add(repository, file, "?");
                return Ok(());
            }
            content => content.text().unwrap_or_default().to_ascii_lowercase(),
        };
        // Most have neither, and `git` need not be asked.
        if !text.contains("include") && !text.contains("worktree") {
            return Ok(());
        }
        let name = file.to_string_lossy();
        let list = ["config", "--no-includes", "--list", "-z", "--file", &*name];
        let list = git.apart(&[]).read(&repository.root, &list)?;
        let list = String::from_utf8_lossy(&list).into_owned();
        for setting in list.split('\0') {
            let (name, value) = setting.split_once('\n').unwrap_or((setting, ""));
            let is_file = name.starts_with("include") && name.ends_with(".path");
            let folder = if is_file {
                file.parent().unwrap_or(Path::new(""))
            } else if name == "core.worktree" {
                &repository.folder
            } else {
                continue;
            };
            // One that need not be there.
            let path = value.strip_prefix(":(optional)").unwrap_or(value);
            // The user's own folder and that of `git` are no matter of the repository.
            let is_of_user = path.starts_with('~');
            let of_git = path.strip_prefix("%(prefix)/");
            if is_of_user || of_git.is_some_and(|path| !near::is_far(path)) {
                continue;
            }
            let next = near::reached(folder, of_git.unwrap_or(path));
            match next.filter(|_| self.files.len() < MOST) {
                None => self.add(repository, file, &format!("{name} = {value}")),
                Some(next) if is_file && !self.files.contains(&next) => {
                    self.files.push(next.clone());
                    // Beyond this `git` gives up.
                    if deep < DEEPEST {
                        self.follow_settings(git, repository, &next, deep + 1)?;
                    }
                }
                Some(_) => {}
            }
        }
        Ok(())
    }
}
