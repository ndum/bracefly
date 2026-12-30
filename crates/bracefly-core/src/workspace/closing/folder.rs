//! Close Folder: the folder of a window goes with its files, its terminals and the
//! program that runs, and so does what the window knows of its repository. The questions
//! are those of a window that closes. They come first, so that a cancelled one keeps all
//! of it open.
//!
//! The window stays, with the files from elsewhere, the texts without a file and the
//! settings. Without any of them it has the page of what was opened last, on which the
//! folder comes first. Reopen Closed Tab brings back its files one by one.

use std::path::Path;
use std::rc::Rc;

use super::super::document::{Shared, Tab};
use super::super::page::Page;
use super::super::repository::{Acting, Versions, branches::Branches};
use super::super::running::Running;
use super::super::{Bars, Completing, Keys, Workspace};
use super::Goes;
use crate::ui::Platform;

impl Workspace {
    /// Close Folder; returns whether the window changed.
    pub(in crate::workspace) fn close_folder(&mut self, platform: &mut dyn Platform) -> bool {
        let Some(root) = self.tree.as_ref().map(|tree| tree.root.clone()) else {
            return false;
        };
        let goes = Goes::Folder;
        if !self.settle_own(self.patience(), platform) {
            self.close_later(goes, platform);
            return true;
        }
        let has_its_repository = self.has_repository_of(&root);
        if !self.may_end_terminals(goes, platform)
            || has_its_repository && !self.may_end_git(goes, platform)
        {
            return true;
        }
        self.follow_closing(None, platform);
        let tabs = self.tabs_of(&root, has_its_repository);
        if !self.may_close_each(&tabs, platform) {
            return true;
        }
        for id in tabs.into_iter().rev() {
            if let Some(index) = self.place_of_tab(id) {
                self.remove(index, true);
            }
        }
        if has_its_repository {
            self.end_git(goes);
            self.acting = Acting::default();
            self.versions = Versions::default();
            self.branches = Branches::default();
            self.changes.leave_repository();
        }
        self.forget_folder(&root);
        true
    }

    /// Whether the repository that the window shows is that of the folder at `root`, and
    /// not the one of a file from elsewhere.
    fn has_repository_of(&self, root: &Path) -> bool {
        self.versions.look().is_none_or(|look| {
            let repository = &look.known.repository.root;
            root.starts_with(repository) || repository.starts_with(root)
        })
    }

    /// The numbers of the tabs that go with the folder at `root`: its files, the pages about
    /// them and, when it `has_repository`, those about that.
    fn tabs_of(&self, root: &Path, has_repository: bool) -> Vec<u64> {
        // A link can lead into the folder, or out of it.
        let below = self.editor.borrow().documents_below(root);
        let is_its = |document: &Shared| {
            let path = document.borrow().view.path.clone();
            path.is_some_and(|path| path.starts_with(root))
                || below.values().any(|own| Rc::ptr_eq(own, document))
        };
        let goes = |tab: &&Tab| match &tab.page {
            None => is_its(&tab.doc),
            Some(Page::Settings(_) | Page::News(_)) => false,
            Some(Page::Earlier(page)) if page.is_of_file() => {
                page.file().is_none_or(|file| is_its(&file))
            }
            Some(Page::Earlier(_) | Page::Request(_)) => has_repository,
        };
        self.tabs.iter().filter(goes).map(|tab| tab.id).collect()
    }

    /// Lets go of the folder at `root` and of everything that is about it but its tabs and
    /// its repository.
    fn forget_folder(&mut self, root: &Path) {
        // The searches are kept for the folder as long as the window has it.
        self.hide_lower();
        self.forget_folder_search();
        self.search_brought_back = false;
        self.terminals.end();
        self.running = Running::default();
        self.tree = None;
        self.field = None;
        self.chooser = None;
        self.recall = None;
        self.dialog = None;
        self.outlining = None;
        self.completing = Completing::default();
        self.forget_files();
        self.gathered.include_ignored = false;
        self.history.retain(|path| !path.starts_with(root));
        self.jumps.forget(root);
        self.pointer.held = None;
        self.bars = Bars::default();
        self.keys = Keys::Text;
        // What the session still has of it on a drive that was not there goes, too, and so
        // does the folder in whose place this one was opened.
        self.unreached.folder = None;
        self.unreached.open_folders.clear();
        let is_elsewhere = |path: &Path| !path.starts_with(root);
        self.unreached
            .tabs
            .retain(|(_, tab)| is_elsewhere(&tab.path));
        // Its files can have taken its place on the page since it was opened.
        self.remember(root);
    }
}

#[cfg(test)]
mod tests;
