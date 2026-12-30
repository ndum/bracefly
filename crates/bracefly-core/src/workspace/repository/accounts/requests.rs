//! The open requests of the project in the window: which ones there are, when their
//! server is asked for them, and what one can do with one.
//!
//! A server at which the user is signed in is asked by itself: when the view of the changes
//! opens, after Fetch, Pull and Push, and every five minutes while the view shows. No other
//! one is asked for anything.

use std::time::{Duration, Instant};

use super::super::super::Workspace;
use super::super::super::dialog::Why;
use super::super::acting::Plan;
use super::{Asked, Note, Server, Then, account_at};
use crate::git::acts::{Act, Wanted};
use crate::git::hosts::{Project, Service};
use crate::git::service::Opened;
use crate::ui::Platform;

/// How long it takes until a server is asked once more, and the least time between an
/// answer and a view that opens again.
const PAUSE: Duration = Duration::from_mins(5);
const LEAST: Duration = Duration::from_secs(15);

/// The open requests of a project.
#[derive(Debug)]
pub(in crate::workspace) struct Requests {
    pub(in crate::workspace) project: Project,
    pub(in crate::workspace) service: Service,
    asked: Asked<Opened>,
    /// When the server was asked last.
    at: Option<Instant>,
    /// Whether the user did something since that can change them.
    is_stale: bool,
}

impl Requests {
    const fn of(project: Project, service: Service) -> Self {
        Self {
            project,
            service,
            asked: Asked::new(),
            at: None,
            is_stale: false,
        }
    }

    /// The requests, the ones that changed last first.
    pub(in crate::workspace) fn all(&self) -> &[Opened] {
        &self.asked.all
    }

    /// What there is to say of the list besides what it has.
    pub(in crate::workspace) fn note(&self) -> Option<Note<'_>> {
        self.asked.note()
    }

    /// Whether the server is to be asked at `now`; `opens` when the view just opened.
    fn is_due(&self, opens: bool, now: Instant) -> bool {
        self.at.is_none_or(|at| {
            let age = now.saturating_duration_since(at);
            self.is_stale || age >= PAUSE || (opens && age >= LEAST)
        })
    }
}

impl Workspace {
    /// The requests of the project in the window, as far as its server was asked.
    pub(in crate::workspace) const fn requests(&self) -> Option<&Requests> {
        self.servers.requests.as_ref()
    }

    /// The open request with this number.
    pub(in crate::workspace) fn request(&self, number: u64) -> Option<(&Requests, &Opened)> {
        let requests = self.requests()?;
        let request = requests.all().iter().find(|own| own.number == number)?;
        Some((requests, request))
    }

    /// The server of the project in the window, if the user is signed in there.
    pub(in crate::workspace) fn server_of_project(&self) -> Option<Server> {
        let (project, _) = self.project()?;
        self.server_at(&project.site)
    }

    /// Whether the project in the window can have requests: its server is known, or is one
    /// of a kind that has them.
    pub(in crate::workspace) fn can_have_requests(&self) -> bool {
        let Some((project, _)) = self.project() else {
            return false;
        };
        Service::of(project.site.host()).is_some() || self.server_of_project().is_some()
    }

    /// The round of questions about requests: another one is due on their pages when this is
    /// another number.
    pub(in crate::workspace) const fn round_of_requests(&self) -> u64 {
        self.servers.round
    }

    /// Notes that something was handed to the server or fetched from there.
    pub(in crate::workspace) const fn requests_changed(&mut self) {
        self.servers.round += 1;
        if let Some(requests) = &mut self.servers.requests {
            requests.is_stale = true;
        }
    }

    /// After an event: takes what the server said of the requests, and asks it when it is
    /// time. Returns whether the window changed.
    pub(super) fn follow_requests(&mut self, platform: &mut dyn Platform) -> bool {
        let shows = self.changes.is_open && self.versions.status().is_some();
        let opens = !std::mem::replace(&mut self.servers.shows_requests, shows) && shows;
        let project = self.project().filter(|_| self.uses_git());
        let server = project.as_ref().and(self.server_of_project());
        let Some(((project, service), server)) = project.zip(server) else {
            return self.servers.requests.take().is_some();
        };
        let had = self.servers.requests.take();
        let had = had.filter(|own| own.project == project);
        let is_other = had.is_none();
        let mut requests = had.unwrap_or_else(|| Requests::of(project, service));
        let changed = requests.asked.follow().0 || is_other;
        let now = Instant::now();
        if shows && requests.asked.reading.is_none() && requests.is_due(opens, now) {
            let (git, asker) = (self.git(platform), platform.asker());
            let path = requests.project.path.clone();
            requests.at = Some(now);
            // What just made the list stale has begun a round already.
            self.servers.round += u64::from(!requests.is_stale);
            requests.is_stale = false;
            requests.asked.ask(platform, move || {
                let account = account_at(git(), &server, asker)?;
                let requests = account.requests(&path)?;
                Ok((account, requests))
            });
        }
        self.servers.requests = Some(requests);
        changed
    }

    /// How long it takes from `now` until the server is asked once more, while the view
    /// shows.
    pub(in crate::workspace) fn requests_wait(&self, now: Instant) -> Option<Duration> {
        let requests = self.requests().filter(|_| self.servers.shows_requests)?;
        let is_free = requests.asked.reading.is_none();
        let at = requests.at.filter(|_| is_free)?;
        Some((at + PAUSE).saturating_duration_since(now))
    }

    /// Lets the time until the next asking be over.
    #[cfg(test)]
    pub(in crate::workspace) fn requests_have_rested(&mut self) {
        let requests = self.servers.requests.as_mut();
        if let Some(requests) = requests.filter(|own| own.at.is_some()) {
            requests.at = Instant::now().checked_sub(PAUSE);
        }
    }

    /// Asks for a sign-in at the server of the project, after which the requests show.
    pub(in crate::workspace) fn sign_in_for_requests(&mut self) -> bool {
        let Some((project, service)) = self.project() else {
            return false;
        };
        let at = Some((service, project.site));
        self.ask_for_sign_in(at, Why::Asked, Then::Requests);
        true
    }

    /// The request that belongs to the branch that is checked out.
    pub(in crate::workspace) fn request_of_branch(&self) -> Option<&Opened> {
        let branch = self.versions.status()?.branch.as_ref()?;
        let requests = self.requests()?;
        let mut all = requests.all().iter();
        all.find(|own| branch_for(requests.service, own) == *branch)
    }

    /// Checks out the request `own` of `project`; returns whether that begins.
    pub(in crate::workspace) fn check_out_request(
        &mut self,
        (project, service, own): (&Project, Service, &Opened),
        platform: &mut dyn Platform,
    ) -> bool {
        let Some(remote) = self.remote_of(project) else {
            return false;
        };
        let from = if own.is_of_fork {
            service.reference_of(own.number)
        } else {
            format!("refs/heads/{}", own.branch)
        };
        let act = Act::CheckOut(Wanted {
            remote,
            from,
            branch: branch_for(service, own),
            is_tracked: !own.is_of_fork,
        });
        self.begin_act(Plan::of(act), platform)
    }
}

/// The branch that the request `own` has in the repository: its own, or for one of another
/// project a branch with its number, because the names of others mean something else here.
pub(in crate::workspace) fn branch_for(service: Service, own: &Opened) -> String {
    if own.is_of_fork {
        let short = match service {
            Service::GitHub => "pr",
            Service::GitLab => "mr",
        };
        format!("{short}-{}", own.number)
    } else {
        own.branch.clone()
    }
}
