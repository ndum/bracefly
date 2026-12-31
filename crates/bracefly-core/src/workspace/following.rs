//! Links on the way to a file or a folder that lead to another computer. Windows signs in
//! there as soon as somebody asks for something behind one, and that computer can be
//! anybody's. So the user is asked before the editor follows one, and the answer is kept with
//! the place that the link led to: one that leads elsewhere later is asked about again. Who
//! names a path themself, in a dialog or on the command line, has agreed to its links.
//!
//! Such a link can also come while the editor runs, in the place of an open file, of a folder
//! or of the one of the window, by a pull or by somebody who can write there. What lies
//! behind it counts as gone until the user agrees.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::{Workspace, editor};
use crate::near::word_for;
use crate::programs::command::brief;
use crate::ui::Platform;

impl Workspace {
    /// Whether the way to `path` leads by a link to another computer, and the user has not
    /// agreed to that.
    pub(super) fn leads_away(&self, path: &Path) -> bool {
        !self.followed.reaches(path)
    }

    /// The folder of the window, for whoever goes into it: `None` as well while the way there
    /// leads away.
    pub(super) fn folder(&self) -> Option<&Path> {
        let tree = self.tree.as_ref().filter(|tree| !tree.is_away);
        tree.map(|tree| tree.root.as_path())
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

    /// The user has named `path` themself, as [`editor::Editor::follow`] has it.
    pub(super) fn follow_chosen(&self, path: &Path) {
        self.editor.borrow_mut().follow(path);
    }

    /// Whether the editor may go to `path`: the user is asked about every link on the way
    /// that leads to another computer.
    pub(super) fn may_follow(&self, path: &Path, platform: &mut dyn Platform) -> bool {
        while let Some((link, end)) = self.followed.far_link(path, &mut HashSet::new()) {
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
        }
        true
    }
}
