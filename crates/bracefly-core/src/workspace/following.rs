//! Links in the folder of a window that lead to another computer. Windows signs in there
//! as soon as somebody asks for a file behind one, and that computer can be anybody's. So
//! the user is asked before the editor follows one, and the answer is kept with the place
//! that the link led to: one that leads elsewhere later is asked about again.
//!
//! Such a link can also come while the folder is open, in the place of a folder or of an
//! open file, by a pull or by somebody who can write there. What lies behind it counts as
//! gone until the user agrees.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::{Workspace, editor};
use crate::near;
use crate::programs::command::brief;
use crate::ui::Platform;

/// What the user has agreed to, as the session keeps it.
#[derive(Clone, Debug, Default)]
pub(super) struct Followed(Vec<String>);

/// The word of the user for `link`, which leads to `end`.
fn word_for(link: &Path, end: &str) -> String {
    // Its parts one by one, whichever slashes stand between them.
    let link: PathBuf = link.components().collect();
    format!("link\n{}\n{end}", link.display())
}

impl Followed {
    /// The first link on the way from the folder `root` to `path` that leads to another
    /// computer and that the user has not agreed to, with where it leads. What leads
    /// nowhere joins `seen` and is not looked at again.
    pub(super) fn far_link(
        &self,
        root: &Path,
        path: &Path,
        seen: &mut HashSet<PathBuf>,
    ) -> Option<(PathBuf, String)> {
        if !cfg!(windows) {
            return None;
        }
        let below = path.strip_prefix(root).ok()?.components().count();
        let parts: Vec<&Path> = path.ancestors().take(below).collect();
        parts.into_iter().rev().find_map(|part| {
            if seen.contains(part) {
                return None;
            }
            let end = near::far_end(part);
            let link = end.filter(|end| !self.0.contains(&word_for(part, end)));
            if link.is_none() {
                seen.insert(part.to_path_buf());
            }
            Some((part.to_path_buf(), link?))
        })
    }

    /// Whether nobody has to be asked about the entry at `path`, a link.
    pub(super) fn is_free(&self, path: &Path) -> bool {
        near::far_end(path).is_none_or(|end| self.0.contains(&word_for(path, &end)))
    }
}

impl Workspace {
    /// Whether the way to `path` leads by a link in the folder of the window to another
    /// computer, and the user has not agreed to that.
    pub(super) fn leads_away(&self, path: &Path) -> bool {
        self.far_link(path, &mut HashSet::new()).is_some()
    }

    /// That link, with where it leads. What leads nowhere joins `seen` and is not looked at
    /// again.
    pub(super) fn far_link(
        &self,
        path: &Path,
        seen: &mut HashSet<PathBuf>,
    ) -> Option<(PathBuf, String)> {
        let tree = self.tree.as_ref()?;
        tree.followed.far_link(&tree.root, path, seen)
    }

    /// `path` as [`editor::spelled`] has it, for which the disk is asked; as it is where it
    /// leads away.
    pub(super) fn spelled(&self, path: &Path) -> PathBuf {
        if self.leads_away(path) {
            path.to_path_buf()
        } else {
            editor::spelled(path)
        }
    }

    /// Has the folder of the window go by what the user has agreed to so far.
    pub(super) fn take_followed(&mut self) {
        let agreed = self.editor.borrow().approved.clone();
        if let Some(tree) = &mut self.tree {
            tree.followed = Followed(agreed);
        }
    }

    /// Whether the editor may go to `path`: the user is asked about every link on the way
    /// that leads to another computer.
    pub(super) fn may_follow(&mut self, path: &Path, platform: &mut dyn Platform) -> bool {
        while let Some((link, end)) = self.far_link(path, &mut HashSet::new()) {
            let name = link.file_name().unwrap_or_default().to_string_lossy();
            let (name, place) = (brief(&name, 80), brief(&end, 160));
            let english = format!(
                "Follow the link {name} to another computer?\n\
                 \n\
                 It leads to {place}. Windows signs in there with the current user account."
            );
            let german = format!(
                "Der Verknüpfung {name} zu einem anderen Computer folgen?\n\
                 \n\
                 Sie führt zu {place}. Windows meldet sich dort mit dem aktuellen Benutzerkonto \
                 an."
            );
            let question = self.language.pick(&english, &german);
            let follow = self.language.pick("Follow", "Folgen");
            let cancel = self.language.pick("Cancel", "Abbrechen");
            if !platform.confirm_with_care(&question, &follow, &cancel) {
                return false;
            }
            self.editor.borrow_mut().approve(word_for(&link, &end));
            self.take_followed();
        }
        true
    }
}
