//! What the view of the changes commits: the files with a tick and the message, or the
//! last commit once more, and what is asked before.

use super::super::Workspace;
use super::super::repository::acting::{Next, Plan};
use crate::git::State;
use crate::git::acts::{Act, Named, Order, has_marks};
use crate::git::status::{Change, Kind};
use crate::near::{self};
use crate::ui::Platform;
use crate::view::TextView;
use std::path::Path;

impl Workspace {
    /// The file of `change` as a commit names it.
    pub(super) fn named(&self, change: &Change) -> Named {
        let lies_there = || {
            let look = self.versions.look();
            let file = look.map(|look| look.known.repository.file(&change.path));
            file.is_some_and(|file| {
                let is_near = { file.parent() }.is_none_or(|folder| !self.leads_away(folder));
                is_near && file.symlink_metadata().is_ok()
            })
        };
        let is_out_of_index = change.kind == Kind::Deleted && !change.is_open;
        Named {
            path: change.path.clone(),
            from: change.from.clone(),
            is_known: change.is_known,
            is_open: change.is_open || change.kind == Kind::Conflicted,
            is_left: is_out_of_index && lies_there(),
        }
    }

    /// The commit that the view describes; `None` while there is none to make.
    fn order(&self) -> Option<Order> {
        let status = self.versions.status()?;
        let message = self.changes.text();
        if message.trim().is_empty() {
            return None;
        }
        let ticked = status.changes.iter();
        let ticked = ticked.filter(|change| self.changes.is_ticked(change, status.state));
        let files: Vec<Named> = ticked.map(|change| self.named(change)).collect();
        let amends = self.changes.amends.is_some();
        let has_any = !files.is_empty() || amends || status.state != State::Usual;
        has_any.then_some(Order {
            message,
            files,
            amends,
            state: status.state,
        })
    }

    /// Whether the buttons for a commit can do something.
    pub(in crate::workspace) fn can_commit(&self) -> bool {
        !self.is_acting() && self.order().is_some()
    }

    /// Commits the ticked files, and with `pushes` hands the branch to the server then.
    /// Returns whether the window changed.
    pub(super) fn commit(&mut self, pushes: bool, platform: &mut dyn Platform) -> bool {
        let Some(order) = self.order() else {
            return false;
        };
        if !self.may_commit_conflicts(platform) {
            return false;
        }
        if order.goes_by_index()
            && let Some(other) = self.staged_besides()
            && let Some(left) = order.files.iter().find(|file| file.is_left)
        {
            let (left, language) = (&left.path, self.language);
            let english = format!(
                "{left} was removed from the index but still exists in the folder. Git can only \
                 commit this together with all staged files, and {other} is staged as well. \
                 Select {other} too, or commit on the command line."
            );
            let german = format!(
                "{left} wurde aus dem Index entfernt, ist im Ordner aber noch vorhanden. Git \
                 kann das nur zusammen mit allen vorgemerkten Dateien committen, und {other} ist \
                 ebenfalls vorgemerkt. {other} auch auswählen oder den Commit auf der \
                 Kommandozeile ausführen."
            );
            platform.show_error(&language.pick(&english, &german));
            return false;
        }
        // Without a server the address of one is asked for once the commit is there.
        let push = || self.push_act().map_or(Next::Address, Next::Act);
        let plan = Plan {
            next: pushes.then(push),
            act: Act::Commit(order),
        };
        self.begin_act(plan, platform)
    }

    /// A file that is staged and not ticked.
    fn staged_besides(&self) -> Option<&str> {
        let status = self.versions.status()?;
        let mut changes = status.changes.iter();
        let besides = changes
            .find(|change| change.is_staged && !self.changes.is_ticked(change, status.state));
        besides.map(|change| change.path.as_str())
    }

    /// Whether somebody has resolved every ticked file that is in conflict, or the user
    /// wants them in the commit as they are. In a text the marks of `git` tell it; a file
    /// without any, because it is no text or only one side has it, says nothing.
    pub(super) fn may_commit_conflicts(&self, platform: &mut dyn Platform) -> bool {
        let Some(look) = self.versions.look() else {
            return false;
        };
        let changes = look.status.changes.iter();
        let open = changes.filter(|change| {
            let is_meant = change.kind == Kind::Conflicted
                && self.changes.is_ticked(change, look.status.state);
            let is_unclear = || {
                let file = look.known.repository.file(&change.path);
                let bytes = { !self.leads_away(&file) }.then(|| near::read(&file));
                bytes.flatten().is_some_and(|bytes| {
                    bytes.contains(&0) || has_marks(&String::from_utf8_lossy(&bytes))
                })
            };
            is_meant && (change.is_one_sided || is_unclear())
        });
        let open: Vec<&str> = open.map(|change| change.path.as_str()).collect();
        if open.is_empty() {
            return true;
        }
        let list = open.join("\n");
        let question = self.language.pick(
            "Commit files that still contain conflicts?",
            "Dateien mit offenen Konflikten committen?",
        );
        let action = self.language.pick("Commit", "Commit");
        let cancel = self.language.pick("Cancel", "Abbrechen");
        platform.confirm(&format!("{question}\n\n{list}"), &action, &cancel)
    }

    /// The commit `order` was made in the repository in `root`: its message is of use no
    /// more.
    pub(in crate::workspace) fn committed(&mut self, root: &Path, order: &Order) {
        if self.changes.of.as_deref() != Some(root) {
            self.changes.drafts.remove(root);
            return;
        }
        if self.changes.text() == order.message {
            self.changes.message = TextView::field("");
        }
        self.changes.amends = None;
        for file in &order.files {
            self.changes.ticked.remove(&file.path);
        }
        self.changes.state = State::Usual;
    }

    /// The next commit adds to the last one again, and the message before comes back.
    /// Returns whether it did otherwise.
    pub(super) fn stop_amending(&mut self) -> bool {
        let before = self.changes.amends.take();
        if let Some((_, before)) = &before {
            self.changes.message = TextView::field(before);
        }
        before.is_some()
    }

    /// Whether the last commit may get another one in its place: where the server has it
    /// already, both have different commits then.
    fn may_amend(&self, platform: &mut dyn Platform) -> bool {
        let status = self.versions.status();
        let upstream = status.and_then(|status| status.upstream.as_ref()?.apart);
        if !matches!(upstream, Some((0, _))) {
            return true;
        }
        let question = self.language.pick(
            "Amend a commit that has already been pushed?\n\
             \n\
             The local branch and the server will then diverge.",
            "Bereits gepushten Commit ändern?\n\
             \n\
             Der lokale Branch und der Server weichen danach voneinander ab.",
        );
        let action = self.language.pick("Amend", "Ändern");
        let cancel = self.language.pick("Cancel", "Abbrechen");
        platform.confirm(&question, &action, &cancel)
    }

    /// Amend: the next commit takes the place of the last one, whose message comes into
    /// the field; or no longer, and the message before comes back.
    pub(super) fn toggle_amend(&mut self, platform: &mut dyn Platform) -> bool {
        if self.stop_amending() {
            return true;
        }
        let state = self.state_of_repository();
        let last = self
            .changes
            .log
            .commits
            .first()
            .filter(|_| state == State::Usual);
        let Some((id, message)) = last.map(|last| (last.id.clone(), last.message())) else {
            self.changes.wants_to_amend = self.changes.log.is_being_read();
            return false;
        };
        if !self.may_amend(platform) {
            return false;
        }
        let before = self.changes.text();
        self.changes.message = TextView::field(&message);
        self.changes.amends = Some((id, before));
        true
    }
}
