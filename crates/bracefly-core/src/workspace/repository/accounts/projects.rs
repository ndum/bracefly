//! The projects of the user at their servers: the lists for a clone, what a GitLab finds
//! for a few letters, to whom a new project can belong, and a new one for a repository
//! that has no server yet. No server is asked before the user opens a dialog that needs
//! this.

use super::super::super::Workspace;
use super::super::super::dialog::Target;
use super::super::super::slot::Slot;
use super::super::acting::{Next, Plan};
use super::{Asked, Note, Server, Then, Trouble, account_at, best_first, is_address, shown};
use crate::git::acts::Act;
use crate::git::hosts::Service;
use crate::git::look::Known;
use crate::git::service::{Account, Listed, NewProject, Owner, Refusal, Visibility};
use crate::ui::{Event, Platform};

/// The fewest letters that a server is asked to look for: more projects than one can read
/// have two of them.
const LETTERS: usize = 3;

/// Whether `typed` can be something in the name of a project, and not an address or the
/// beginning of one.
fn is_part_of_name(typed: &str) -> bool {
    typed.chars().count() >= LETTERS && !is_address(typed) && !"https:".starts_with(typed)
}

/// The projects at a server.
#[derive(Debug)]
pub(in crate::workspace) struct Projects {
    pub(in crate::workspace) server: Server,
    own: Asked<Listed>,
    /// The user there, for as long as the dialog is open.
    account: Option<Account>,
    /// What was typed last when the server looked for it, and what it found.
    searched: String,
    found: Vec<Listed>,
    searching: Option<Slot<Result<Vec<Listed>, Refusal>>>,
    /// Why the last search came to nothing.
    trouble: Option<Trouble>,
}

impl Projects {
    const fn of(server: Server) -> Self {
        Self {
            server,
            own: Asked::new(),
            account: None,
            searched: String::new(),
            found: Vec::new(),
            searching: None,
            trouble: None,
        }
    }

    /// Those that fit what is `typed`, the best ones first. What the server found for it
    /// belongs to them, also where the user is no member.
    pub(in crate::workspace) fn fitting(&self, typed: &str) -> Vec<Listed> {
        let own = &self.own.all;
        let is_new = |found: &&Listed| own.iter().all(|own| own.path != found.path);
        let found = self.found.iter().filter(|_| !typed.is_empty());
        let all = own.iter().chain(found.filter(is_new));
        best_first(all.map(|own| (own.path.clone(), own.clone())), typed)
    }

    /// Whether the user is still at hand there.
    #[cfg(test)]
    pub(in crate::workspace) const fn has_account(&self) -> bool {
        self.account.is_some()
    }

    /// What there is to say of the list besides what it has.
    pub(in crate::workspace) fn note(&self) -> Option<Note<'_>> {
        self.own.note().or(self.trouble.as_ref().map(Note::of))
    }

    /// Whether the server looks for something.
    pub(in crate::workspace) const fn is_searching(&self) -> bool {
        self.searching.is_some()
    }

    /// Takes what the server said; returns whether it said something.
    fn follow(&mut self) -> bool {
        let (mut has_news, account) = self.own.follow();
        if account.is_some() {
            self.account = account;
        }
        if let Some(found) = self.searching.as_ref().and_then(Slot::take) {
            self.searching = None;
            self.trouble = None;
            match found {
                Ok(found) => self.found = found,
                Err(refusal) => self.trouble = Some(refusal.into()),
            }
            has_news = true;
        }
        has_news
    }

    /// Has the server look for what is `typed`, unless it still looks for something else:
    /// then it is asked once that is there.
    fn search(&mut self, typed: &str, platform: &mut dyn Platform) {
        // GitHub has no such search.
        let is_asked = self.server.service == Service::GitLab
            && is_part_of_name(typed)
            && self.searched != typed
            && self.searching.is_none();
        let Some(account) = self.account.clone().filter(|_| is_asked) else {
            return;
        };
        typed.clone_into(&mut self.searched);
        let typed = typed.to_owned();
        self.searching = Some(Slot::of(Event::Repository, platform, move || {
            account.search(&typed)
        }));
    }
}

/// A project that a server makes for the repository `known`, whose branch `branch` goes
/// there.
#[derive(Debug)]
pub(super) struct Making {
    server: Server,
    pub(super) new: NewProject,
    known: Known,
    branch: Option<String>,
    done: Slot<Result<String, Trouble>>,
}

impl Making {
    /// The name of its server.
    pub(super) fn host(&self) -> String {
        shown(&self.server.site)
    }
}

#[cfg(test)]
impl super::Servers {
    /// Has the lists of projects be read from the start.
    pub(in crate::workspace) fn projects_are_gone(&mut self) {
        self.projects.clear();
    }
}

impl Workspace {
    /// The projects of the user, by their servers.
    pub(in crate::workspace) fn projects(&self) -> &[Projects] {
        &self.servers.projects
    }

    /// Asks every known server for the projects of the user. What it said before stays
    /// until then.
    pub(in crate::workspace) fn read_projects(&mut self, platform: &mut dyn Platform) {
        let servers = self.known_servers();
        let mut had = std::mem::take(&mut self.servers.projects);
        for server in servers {
            let known = had.iter().position(|own| own.server == server);
            let mut projects = known.map_or_else(
                || Projects::of(server.clone()),
                |index| had.swap_remove(index),
            );
            let (git, asker) = (self.git(platform), platform.asker());
            projects.own.ask(platform, move || {
                let account = account_at(git(), &server, asker)?;
                let projects = account.projects()?;
                Ok((account, projects))
            });
            self.servers.projects.push(projects);
        }
    }

    /// Has the servers look for what is `typed`.
    pub(in crate::workspace) fn search_projects(
        &mut self,
        typed: &str,
        platform: &mut dyn Platform,
    ) {
        for projects in &mut self.servers.projects {
            projects.search(typed.trim(), platform);
        }
    }

    /// Lets go of what the servers were asked with, since the dialog is closed.
    pub(in crate::workspace) fn end_projects(&mut self) {
        for projects in &mut self.servers.projects {
            projects.account = None;
            projects.searching = None;
            projects.searched.clear();
            projects.found.clear();
        }
    }

    /// Asks `server` to whom a new project can belong besides the user.
    pub(in crate::workspace) fn read_owners(
        &mut self,
        server: Server,
        platform: &mut dyn Platform,
    ) {
        let site = server.site.clone();
        let had = self.servers.owners.take().filter(|(own, _)| *own == site);
        let mut owners = had.map_or_else(Asked::new, |(_, owners)| owners);
        let (git, asker) = (self.git(platform), platform.asker());
        owners.ask(platform, move || {
            let account = account_at(git(), &server, asker)?;
            let owners = account.owners()?;
            Ok((account, owners))
        });
        self.servers.owners = Some((site, owners));
    }

    /// To whom a new project can belong at `server` besides the user, and what there is to
    /// say of that list.
    pub(in crate::workspace) fn owners(&self, server: &Server) -> (&[Owner], Option<Note<'_>>) {
        let own = self.servers.owners.as_ref();
        let own = own.filter(|(site, _)| *site == server.site);
        own.map_or((&[], None), |(_, owners)| (&owners.all, owners.note()))
    }

    /// Takes what servers said of projects; returns whether they said something.
    pub(super) fn follow_projects(&mut self) -> bool {
        let mut has_news = false;
        for projects in &mut self.servers.projects {
            has_news |= projects.follow();
        }
        if let Some((_, owners)) = &mut self.servers.owners {
            has_news |= owners.follow().0;
        }
        has_news
    }

    /// The branch that is pushed to a new server of the repository; `None` while there is
    /// nothing to push.
    pub(in crate::workspace) fn pushes_new_branch(&self) -> Option<String> {
        let status = self.versions.status()?;
        status.commit.as_ref()?;
        status.branch.clone()
    }

    /// Notes `address` as the server of the repository, and pushes the branch there.
    pub(in crate::workspace) fn add_server(
        &mut self,
        address: String,
        platform: &mut dyn Platform,
    ) {
        let plan = Self::plan_for_server(address, self.pushes_new_branch());
        self.begin_act(plan, platform);
    }

    /// What notes `address` as the server of a repository, and pushes `branch` there.
    fn plan_for_server(address: String, branch: Option<String>) -> Plan {
        let push = |branch| Next::Act(Act::Push(Some(("origin".into(), branch))));
        Plan {
            act: Act::AddRemote(address),
            next: branch.map(push),
        }
    }

    /// Has `server` make the project `new`, which gets the branch then. Everybody can see one
    /// that is public, so the user is asked. Returns whether the window changed.
    pub(in crate::workspace) fn create_project(
        &mut self,
        server: Server,
        new: NewProject,
        platform: &mut dyn Platform,
    ) -> bool {
        let Some(known) = self.known_repository() else {
            return false;
        };
        if self.is_signing_in() {
            return false;
        }
        if new.visibility == Visibility::Public && !self.agrees_to_public(&server, &new, platform) {
            return false;
        }
        let branch = self.pushes_new_branch();
        let (git, asker) = (self.git(platform), platform.asker());
        let (at, asked) = (server.clone(), new.clone());
        let done = Slot::of(Event::Repository, platform, move || {
            let made = account_at(git(), &at, asker)?.create(&asked)?;
            Ok(at.site.address_of(&made.path))
        });
        self.servers.making = Some(Making {
            server,
            new,
            known,
            branch,
            done,
        });
        true
    }

    /// Whether the user wants the project `new` at `server`, which everybody can see.
    fn agrees_to_public(
        &self,
        server: &Server,
        new: &NewProject,
        platform: &mut dyn Platform,
    ) -> bool {
        let (language, host, name) = (self.language, shown(&server.site), &new.name);
        let english = format!(
            "Create the public repository {name}?\n\
             \n\
             A public repository on {host} is visible to everyone, including all commits of \
             this branch."
        );
        let german = format!(
            "Öffentliches Repository {name} erstellen?\n\
             \n\
             Ein öffentliches Repository auf {host} ist für alle sichtbar, einschließlich \
             aller Commits dieses Branches."
        );
        let question = language.pick(&english, &german);
        let action = language.pick("Create", "Erstellen");
        let cancel = language.pick("Cancel", "Abbrechen");
        platform.confirm_with_care(&question, &action, &cancel)
    }

    /// Takes what became of the project that a server makes; returns whether anything did.
    pub(super) fn follow_making(&mut self, platform: &mut dyn Platform) -> bool {
        // Its address can be noted once nothing else goes on in the repository.
        let is_busy = self.is_acting();
        let making = self.servers.making.as_ref().filter(|_| !is_busy);
        let Some(outcome) = making.and_then(|making| making.done.take()) else {
            return false;
        };
        let Some(Making {
            server,
            new,
            known,
            branch,
            ..
        }) = self.servers.making.take()
        else {
            return false;
        };
        match outcome {
            Ok(address) => {
                self.close_dialog();
                self.begin_in(known, Self::plan_for_server(address, branch), platform);
            }
            Err(trouble) if trouble.is_about_sign_in() => {
                let then = Then::NewRepository(Some(Box::new((server.site.clone(), new))));
                self.sign_in_failed((server.site, Some(server.service)), trouble, then);
            }
            Err(trouble) => {
                let text = trouble.told(&shown(&server.site), self.language);
                self.create_failed(Target::Main, text);
            }
        }
        true
    }
}
