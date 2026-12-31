//! Signing in at a server and out again. A sign-in comes from the store of the user's own
//! Git and stays there: the editor keeps none itself. Where Git has none, or one that does
//! not reach far enough, the dialog takes a token, which this module hands to that store.
//!
//! What failed for want of a sign-in goes on after it ([`Then`]).

use std::fmt;
use std::sync::Arc;

use super::super::super::Workspace;
use super::super::super::dialog::Why;
use super::super::super::slot::Slot;
use super::{Server, Then, Trouble, shown};
use crate::chronicle::seconds_now;
use crate::frame::Viewport;
use crate::git::credentials::{self, SignIn, server_in};
use crate::git::hosts::Service;
use crate::git::service::{Account, Facts, Refusal, found_at};
use crate::git::sites::Site;
use crate::git::{Failure, Git, Task};
use crate::ui::{Event, Platform};
use crate::web::Asker;

/// A sign-in that goes on.
#[derive(Debug)]
pub(super) struct Signing {
    pub(super) site: Site,
    task: Arc<Task>,
    done: Slot<Signed>,
    then: Then,
}

/// How a sign-in ended.
#[derive(Debug)]
struct Signed {
    /// The server, which is found by what was typed, and what runs there.
    site: Site,
    service: Option<Service>,
    outcome: Result<Facts, Trouble>,
}

/// What one signs in with.
#[derive(Clone)]
pub(in crate::workspace) enum With {
    /// What the store of Git has, or gets from the user if it `may_ask`.
    Store { may_ask: bool },
    /// A token, which takes the place of that: also of what another user has there, once
    /// one knows.
    Token { token: String, replaces: bool },
}

/// Without the token, which shows nowhere.
impl fmt::Debug for With {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        to.write_str(match self {
            Self::Store { .. } => "Store",
            Self::Token { .. } => "Token",
        })
    }
}

/// Signs in at `site` with `with`.
fn signed_in(
    git: Result<Git, Failure>,
    site: Site,
    with: &With,
    asker: &Asker,
    task: &Task,
) -> Signed {
    let git = match git {
        Ok(git) => git,
        Err(failure) => {
            return Signed {
                site,
                service: None,
                outcome: Err(failure.into()),
            };
        }
    };
    match found_at(&site, asker) {
        Ok((site, service)) => Signed {
            outcome: facts_with(&git, (service, &site), with, asker, task),
            site,
            service: Some(service),
        },
        Err(refusal) => Signed {
            site,
            service: None,
            outcome: Err(refusal.into()),
        },
    }
}

/// What the server at `site`, on which `service` runs, says to this sign-in.
fn facts_with(
    git: &Git,
    (service, site): (Service, &Site),
    with: &With,
    asker: &Asker,
    task: &Task,
) -> Result<Facts, Trouble> {
    let facts = |sign_in| Account::new(service, site.clone(), sign_in, Asker::clone(asker)).facts();
    let (token, replaces) = match with {
        With::Token { token, replaces } => (token, *replaces),
        With::Store { may_ask } => {
            // What the programs of Git get from a GitLab reaches the files alone. The user
            // is not asked for that in vain; a token is what it takes.
            let may_ask = *may_ask && service == Service::GitHub;
            let find = || credentials::find(git, site, may_ask, task)?.ok_or(Trouble::NoSignIn);
            let sign_in = find()?;
            return match facts(sign_in.clone()) {
                // As Git does it: what the server does not take any more goes out of the
                // store, which asks for a new one then.
                Err(Refusal::SignIn) if may_ask => {
                    credentials::forget(git, site, &sign_in)?;
                    Ok(facts(find()?)?)
                }
                facts => Ok(facts?),
            };
        }
    };
    let sign_in = SignIn::of("token", token).ok_or(Refusal::SignIn)?;
    let facts = facts(sign_in)?;
    let sign_in = SignIn::of(&facts.name, token).ok_or(Refusal::SignIn)?;
    // Git takes the first one that the store has, so none stays beside it.
    let had = credentials::find(git, site, false, task)?;
    if let Some(had) = had.filter(|had| *had != sign_in) {
        if had.has_user() && had.name() != sign_in.name() && !replaces {
            return Err(Trouble::Another(had.name().to_owned()));
        }
        credentials::forget(git, site, &had)?;
    }
    credentials::keep(git, site, &sign_in)?;
    if credentials::find_of(git, site, sign_in.name(), task)? != Some(sign_in) {
        return Err(Trouble::NotKept);
    }
    Ok(facts)
}

impl Workspace {
    /// The server that `git` means by `named`, an address of it or of a project on it:
    /// one that the user knows, or one whose name says what runs there. One without
    /// encryption has to be known.
    fn server_behind(&self, named: &Site) -> Option<(Site, Service)> {
        let servers = &self.editor.borrow().servers;
        let is_it = |own: &Site| (own.host(), own.is_plain()) == (named.host(), named.is_plain());
        let known = servers.iter().find(|own| is_it(&own.site));
        if let Some(known) = known {
            return Some((known.site.clone(), known.service));
        }
        // The address can be that of a project, which its server does not need.
        let service = Service::of(named.host()).filter(|_| !named.is_plain())?;
        Some((Site::of(named.host())?, service))
    }

    /// Asks for a sign-in at the server that `text` names, in which `git` says that it
    /// lacks one; `then` follows it. Returns whether that server is one of the kind that
    /// the editor knows, so that nothing else is to be offered.
    pub(in crate::workspace) fn offers_sign_in(&mut self, text: &str, then: Then) -> bool {
        // Over SSH it is the server that says such a thing, and `git` asks for no sign-in of
        // this kind.
        let is_web = |address: &str| {
            let scheme = address.trim().split_once("://").map(|(scheme, _)| scheme);
            scheme.is_some_and(|own| {
                ["http", "https"]
                    .iter()
                    .any(|web| own.eq_ignore_ascii_case(web))
            })
        };
        let goes_by_web = match &then {
            Then::Act(own) => { own.0.own.remotes.iter() }.any(|remote| is_web(&remote.address)),
            Then::Clone(address, _) => is_web(address),
            _ => true,
        };
        let named = server_in(text).filter(|_| goes_by_web);
        let Some((site, service)) = named.and_then(|named| self.server_behind(&named)) else {
            return false;
        };
        self.ask_for_sign_in(Some((service, site)), Why::Lacking, then);
        true
    }

    /// Ends a sign-in that goes on. A project that a server makes cannot be stopped any
    /// more; nothing follows it then.
    pub(in crate::workspace) fn stop_signing(&mut self) -> bool {
        if let Some(signing) = self.servers.signing.take() {
            signing.task.stop();
            return true;
        }
        self.servers.making.take().is_some()
    }

    /// Signs in at `site` with `with`; `then` follows. Returns whether the window changed.
    pub(in crate::workspace) fn begin_sign_in(
        &mut self,
        site: Site,
        with: With,
        then: Then,
        platform: &mut dyn Platform,
    ) -> bool {
        if self.is_signing_in() {
            return false;
        }
        let (git, asker) = (self.git(platform), platform.asker());
        let task = Arc::new(Task::default());
        let (own, at) = (Arc::clone(&task), site.clone());
        let done = Slot::of(Event::Repository, platform, move || {
            signed_in(git(), at, &with, &asker, &own)
        });
        self.servers.signing = Some(Signing {
            site,
            task,
            done,
            then,
        });
        true
    }

    /// Takes the end of a sign-in; returns whether there was one.
    pub(super) fn follow_signing(
        &mut self,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let signing = self.servers.signing.as_ref();
        let Some(signed) = signing.and_then(|signing| signing.done.take()) else {
            return false;
        };
        let Some(Signing { then, .. }) = self.servers.signing.take() else {
            return false;
        };
        let Signed {
            site,
            service,
            outcome,
        } = signed;
        match (outcome, service) {
            (Ok(facts), Some(service)) => {
                let server = Server {
                    site,
                    service,
                    facts,
                };
                self.editor.borrow_mut().signed_in(server.clone());
                self.go_on_after_sign_in(then, &server, platform);
            }
            (Err(Trouble::Git(Failure::Missing(source))), _) => {
                self.close_dialog();
                self.offer_git(source, viewport, platform);
            }
            (Err(trouble), service) => self.sign_in_failed((site, service), trouble, then),
            (Ok(_), None) => {}
        }
        true
    }

    /// Does what follows the sign-in at `server`.
    fn go_on_after_sign_in(&mut self, then: Then, server: &Server, platform: &mut dyn Platform) {
        // The server is asked again for what it refused before.
        self.requests_changed();
        // What follows shows that it worked; otherwise the dialog says so.
        if !matches!(then, Then::Told) {
            self.close_dialog();
        }
        match then {
            Then::Told => {
                self.sign_in_done(server);
            }
            Then::ChooseClone(typed) => {
                self.open_clone(&typed, platform);
            }
            Then::NewRepository(new) => {
                self.open_create(Some(&server.site), new.as_deref(), platform);
            }
            Then::Requests => {
                self.show_requests();
            }
            Then::Act(own) => {
                let (known, plan) = *own;
                self.begin_in(known, plan, platform);
            }
            Then::Clone(address, folder) => self.clone_into(address, folder, platform),
        }
    }

    /// Opens the dialog for the server of the place `index` if its token is over; returns
    /// whether it is.
    pub(in crate::workspace) fn sign_in_anew(&mut self, index: usize) -> bool {
        let server = self.known_servers().into_iter().nth(index);
        let Some(server) = server.filter(|own| own.has_ended(seconds_now())) else {
            return false;
        };
        let at = Some((server.service, server.site));
        self.ask_for_sign_in(at, Why::Asked, Then::Told);
        true
    }

    /// Signs out at the server of the place `index`, after a question: Git forgets the
    /// sign-in as well. Returns whether the window changed.
    pub(in crate::workspace) fn sign_out(
        &mut self,
        index: usize,
        platform: &mut dyn Platform,
    ) -> bool {
        let Some(server) = self.known_servers().into_iter().nth(index) else {
            return false;
        };
        let (name, site) = (server.name().to_owned(), server.site);
        let (language, host) = (self.language, shown(&site));
        let english = format!(
            "Sign out of {host}?\n\
             \n\
             The credentials are also removed from Git, so other programs will ask for them \
             again."
        );
        let german = format!(
            "Bei {host} abmelden?\n\
             \n\
             Die Anmeldedaten werden auch aus Git entfernt, sodass andere Programme erneut \
             danach fragen."
        );
        let question = language.pick(&english, &german);
        let action = language.pick("Sign Out", "Abmelden");
        let cancel = language.pick("Cancel", "Abbrechen");
        if !platform.confirm(&question, &action, &cancel) {
            return false;
        }
        self.editor.borrow_mut().signed_out(&site);
        let (git, at) = (self.git(platform), site.clone());
        let left = Slot::of(Event::Repository, platform, move || {
            let git = git()?;
            let had = credentials::find_of(&git, &at, &name, &Task::default())?;
            had.map_or(Ok(()), |had| credentials::forget(&git, &at, &had))
        });
        self.servers.leaving = Some((site, left));
        true
    }
}
