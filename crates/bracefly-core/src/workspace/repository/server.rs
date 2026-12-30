//! The pages that the server has for the repository: the browser shows them, with the
//! sign-in that the user has there. A server whose name says nothing of what runs on
//! it counts as one with GitLab, which most servers of one's own have.

use std::path::PathBuf;

use super::super::Workspace;
use super::accounts::held_by;
use super::acting::{Next, Plan};
use crate::git::acts::Act;
use crate::git::branches::Remote;
use crate::git::hosts::{Project, Service};
use crate::spelling::composed;
use crate::ui::Platform;

impl Workspace {
    /// The server that the branch goes with, or else the usual one or the first.
    pub(super) fn remote(&self) -> Option<&Remote> {
        let remotes = self.remotes();
        let upstream = self
            .versions
            .status()
            .and_then(|status| status.upstream.as_ref());
        let of_branch = upstream.and_then(|upstream| {
            let mut known = remotes.iter();
            known.find(|remote| {
                let rest = upstream.name.strip_prefix(&remote.name);
                rest.is_some_and(|rest| rest.starts_with('/'))
            })
        });
        let usual = || remotes.iter().find(|remote| remote.name == "origin");
        of_branch.or_else(usual).or(remotes.first())
    }

    /// The project on the server, and what runs there.
    pub(in crate::workspace) fn project(&self) -> Option<(Project, Service)> {
        self.project_of(self.remote()?)
    }

    /// The name here of the server that holds `project`. The one that the branch goes with
    /// counts before others.
    pub(in crate::workspace) fn remote_of(&self, project: &Project) -> Option<String> {
        let mut all = self.remote().into_iter().chain(self.remotes());
        let has_it = |remote: &&Remote| {
            let own = self.project_of(remote);
            own.is_some_and(|(own, _)| own == *project)
        };
        all.find(has_it).map(|remote| remote.name.clone())
    }

    /// The project at `remote`, and what runs there.
    fn project_of(&self, remote: &Remote) -> Option<(Project, Service)> {
        let project = Project::of(&remote.address)?;
        let known = held_by(&self.editor.borrow().servers, &project);
        known.or_else(|| {
            let service = Service::of(project.site.host()).unwrap_or(Service::GitLab);
            Some((project, service))
        })
    }

    /// The name that the branch has on the server.
    fn branch_on_server(&self) -> Option<String> {
        let status = self.versions.status()?;
        let upstream = status.upstream.as_ref().filter(|own| own.apart.is_some())?;
        let rest = upstream.name.strip_prefix(&self.remote()?.name)?;
        rest.strip_prefix('/').map(str::to_owned)
    }

    /// Whether the repository has a server with pages.
    pub(in crate::workspace) fn has_server(&self) -> bool {
        self.versions.status().is_some() && self.project().is_some()
    }

    /// The page for what the user is at: the chosen commit, the active file with its
    /// selected lines, or the project.
    fn page_of_place(&self) -> Option<String> {
        let (project, service) = self.project()?;
        if let Some(page) = self.page_of_request_at_keys() {
            return Some(page);
        }
        if let Some(commit) = self.commit_at_keys() {
            return Some(project.page_of_commit(service, &commit));
        }
        let known = self.known_repository()?;
        let file = self.chosen_file_or_active();
        let path = file
            .as_ref()
            .and_then(|(file, _)| known.repository.inside(file));
        let place = path.zip(self.branch_on_server());
        Some(match place {
            Some((path, branch)) => {
                let lines = file.and_then(|(_, lines)| lines);
                project.page_of_file(service, &branch, &composed(&path), lines)
            }
            None => project.page(),
        })
    }

    /// The file that a command of the repository is about: the chosen one of the tree
    /// or of the changes, while these have the keys, or else the active one, with the
    /// lines that are selected in it, counted from one.
    fn chosen_file_or_active(&self) -> Option<(PathBuf, Option<(usize, usize)>)> {
        if let Some(path) = self.chosen_change() {
            return Some((path, None));
        }
        if self.keys == super::super::Keys::Tree {
            return self.chosen_file().map(|path| (path, None));
        }
        let path = self.shown_path()?;
        let tab = self.active_text();
        let lines = tab.and_then(|tab| {
            let mut document = tab.doc_mut();
            let view = document.view_of(tab.id);
            view.selected()?;
            let lines = view.lines_of_cursors();
            Some((lines.first()?.start + 1, lines.last()?.end))
        });
        Some((path, lines))
    }

    /// Open on GitHub or GitLab; returns whether the window changed.
    pub(in crate::workspace) fn open_on_server(&self, platform: &mut dyn Platform) -> bool {
        if let Some(page) = self.page_of_place() {
            self.open_page(&page, platform);
        }
        false
    }

    /// New Pull or Merge Request: the page that begins one for the branch. A branch that
    /// the server does not have goes there first.
    pub(in crate::workspace) fn new_request(&mut self, platform: &mut dyn Platform) -> bool {
        let Some((project, service)) = self.project() else {
            return false;
        };
        let status = self.versions.status();
        let Some(branch) = status.and_then(|status| status.branch.clone()) else {
            return false;
        };
        let is_ahead = |own: (usize, usize)| own.0 > 0;
        let upstream = status.and_then(|status| status.upstream.as_ref()?.apart);
        let name = self.branch_on_server();
        let page = project.page_for_request(service, name.as_ref().unwrap_or(&branch));
        if name.is_some() && !upstream.is_some_and(is_ahead) {
            self.open_page(&page, platform);
            return false;
        }
        let question = self.language.pick(
            "Push this branch first?\n\
             \n\
             It contains commits that have not been pushed yet.",
            "Diesen Branch zuerst pushen?\n\
             \n\
             Er enthält Commits, die noch nicht gepusht wurden.",
        );
        let action = self.language.pick("Push", "Push");
        let cancel = self.language.pick("Cancel", "Abbrechen");
        let Some(act) = self.push_act() else {
            return false;
        };
        if !platform.confirm(&question, &action, &cancel) {
            return false;
        }
        let plan = Plan {
            act,
            next: Some(Next::Page(page)),
        };
        self.begin_act(plan, platform)
    }

    /// Shows `page` in the browser.
    pub(in crate::workspace) fn open_page(&self, page: &str, platform: &mut dyn Platform) {
        if let Err(error) = platform.open_address(page) {
            let failed = self.language.pick(
                "The page could not be opened:",
                "Die Seite konnte nicht geöffnet werden:",
            );
            platform.show_error(&error.after(&failed, self.language));
        }
    }
}

impl Plan {
    /// `act` alone.
    pub(in crate::workspace) const fn of(act: Act) -> Self {
        Self { act, next: None }
    }
}
