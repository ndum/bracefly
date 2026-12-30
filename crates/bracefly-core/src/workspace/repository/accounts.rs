//! The servers at which the user is signed in, and what the window asks them for: one's
//! own projects for a clone and a new one for a repository without a server
//! ([`projects`]), and the open requests of the project ([`requests`]).
//!
//! The sign-in itself stays in the store of the user's own Git ([`signing`]). The editor
//! keeps which servers there are and what the user is called there ([`known`]).

mod known;
mod projects;
mod requests;
mod signing;

pub(in crate::workspace) use known::{Server, held_by};
pub(in crate::workspace) use projects::Projects;
pub(in crate::workspace) use requests::{Requests, branch_for};
pub(in crate::workspace) use signing::With;

use std::path::PathBuf;

use super::super::Workspace;
use super::super::slot::Slot;
use super::acting::Plan;
use super::told;
use crate::completing::rank;
use crate::frame::Viewport;
use crate::git::credentials;
use crate::git::look::Known;
use crate::git::service::{Account, NewProject, Owner, Refusal};
use crate::git::sites::Site;
use crate::git::{Failure, Git, Task};
use crate::programs::command::open_to_see;
use crate::ui::{Event, Language, Platform};
use crate::web::Asker;

/// Why nothing came of what a server was asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Trouble {
    /// Git has no sign-in, and the user gave none.
    NoSignIn,
    /// Git took one and did not keep it.
    NotKept,
    /// Git has one of the user with this name, which goes when another one takes its place.
    Another(String),
    Git(Failure),
    Refused(Refusal),
}

impl From<Failure> for Trouble {
    fn from(failure: Failure) -> Self {
        Self::Git(failure)
    }
}

impl From<Refusal> for Trouble {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

impl Trouble {
    /// Whether another sign-in helps.
    pub(in crate::workspace) const fn is_about_sign_in(&self) -> bool {
        matches!(
            self,
            Self::NoSignIn | Self::Refused(Refusal::SignIn | Refusal::Reach)
        )
    }

    /// What to say of it for the server that shows as `host`.
    pub(in crate::workspace) fn told(&self, host: &str, language: Language) -> String {
        let (english, german) = match self {
            Self::NoSignIn => (
                format!("No credentials are stored for {host}."),
                format!("Für {host} sind keine Anmeldedaten gespeichert."),
            ),
            Self::NotKept => {
                let helper = if cfg!(windows) {
                    "manager"
                } else {
                    "osxkeychain"
                };
                let command = format!("git config --global credential.helper {helper}");
                (
                    format!(
                        "The credentials were not stored because Git has no credential helper \
                         configured. To set one up, run:\n\n{command}"
                    ),
                    format!(
                        "Die Anmeldedaten wurden nicht gespeichert, weil in Git kein Credential \
                         Helper konfiguriert ist. Dieser Befehl richtet ihn ein:\n\n{command}"
                    ),
                )
            }
            Self::Another(name) => (
                format!(
                    "Git has stored credentials for the account {name} on {host}. They are \
                     replaced when you sign in with this token."
                ),
                format!(
                    "Git hat für {host} Anmeldedaten des Kontos {name} gespeichert. Sie werden \
                     bei der Anmeldung mit diesem Token ersetzt."
                ),
            ),
            Self::Git(failure) => return told(failure, language),
            Self::Refused(Refusal::Silent(error)) => {
                return format!("{host}: {}.", error.message(language));
            }
            Self::Refused(Refusal::SignIn) => (
                format!("{host} rejected the credentials."),
                format!("{host} hat die Anmeldedaten abgelehnt."),
            ),
            Self::Refused(Refusal::Reach) => (
                format!("The credentials for {host} do not have the required permissions."),
                format!("Den Anmeldedaten für {host} fehlen die erforderlichen Berechtigungen."),
            ),
            Self::Refused(Refusal::Unknown) => (
                format!(
                    "The repository was not found on {host}, or the account has no access to it."
                ),
                format!(
                    "Das Repository wurde auf {host} nicht gefunden, oder das Konto hat keinen \
                     Zugriff darauf."
                ),
            ),
            Self::Refused(Refusal::Said(text)) => {
                let lines: Vec<String> = text.lines().map(open_to_see).collect();
                return format!("{host}: {}", lines.join("\n"));
            }
        };
        language.pick(&english, &german).into_owned()
    }
}

/// What a server gives: the user there, for more questions, and what was asked for.
type Given<T> = Result<(Account, Vec<T>), Trouble>;

/// What a server was asked for: what it said last, and what is on its way.
#[derive(Debug)]
struct Asked<T> {
    all: Vec<T>,
    trouble: Option<Trouble>,
    reading: Option<Slot<Given<T>>>,
}

/// What there is to say of a list of a server besides what it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Note<'a> {
    /// It is on its way.
    Loads,
    /// The user has to sign in once more.
    Again,
    Trouble(&'a Trouble),
}

impl<'a> Note<'a> {
    const fn of(trouble: &'a Trouble) -> Self {
        if trouble.is_about_sign_in() {
            Self::Again
        } else {
            Self::Trouble(trouble)
        }
    }
}

impl<T: Send + 'static> Asked<T> {
    const fn new() -> Self {
        Self {
            all: Vec::new(),
            trouble: None,
            reading: None,
        }
    }

    /// Has `work` ask the server on a thread, unless it is being asked already.
    fn ask(
        &mut self,
        platform: &mut dyn Platform,
        work: impl FnOnce() -> Given<T> + Send + 'static,
    ) {
        if self.reading.is_none() {
            self.reading = Some(Slot::of(Event::Repository, platform, work));
        }
    }

    /// Takes what the server said; returns whether it said something, and the user there.
    fn follow(&mut self) -> (bool, Option<Account>) {
        let Some(said) = self.reading.as_ref().and_then(Slot::take) else {
            return (false, None);
        };
        self.reading = None;
        self.trouble = None;
        match said {
            Ok((account, all)) => {
                self.all = all;
                (true, Some(account))
            }
            Err(trouble) => {
                self.trouble = Some(trouble);
                (true, None)
            }
        }
    }

    /// What there is to say of it besides what it has.
    fn note(&self) -> Option<Note<'_>> {
        if self.reading.is_some() && self.all.is_empty() {
            return Some(Note::Loads);
        }
        self.trouble.as_ref().map(Note::of)
    }
}

/// What follows a sign-in.
#[derive(Clone, Debug)]
pub(in crate::workspace) enum Then {
    /// The dialog says that it worked.
    Told,
    /// The dialog for a clone opens, with this in its field.
    ChooseClone(String),
    /// That for a new repository, with what it is to be at which server.
    NewRepository(Option<Box<(Site, NewProject)>>),
    /// The open requests show.
    Requests,
    /// What lacked it is done again: an act in this repository with what follows it, or a
    /// clone of an address into a folder.
    Act(Box<(Known, Plan)>),
    Clone(String, PathBuf),
}

/// What the window asks servers for, and what they said.
#[derive(Debug, Default)]
pub(in crate::workspace) struct Servers {
    /// The projects of the user, by their servers.
    projects: Vec<Projects>,
    /// To whom a new project can belong at a server.
    owners: Option<(Site, Asked<Owner>)>,
    /// The open requests of the project in the window, and whether they are to be kept up.
    requests: Option<Requests>,
    shows_requests: bool,
    /// How often the server of the project was asked for them, or something changed there.
    round: u64,
    signing: Option<signing::Signing>,
    making: Option<projects::Making>,
    /// The end of a sign-in.
    leaving: Option<(Site, Slot<Result<(), Failure>>)>,
}

/// The name of a server for a row. What a host ends with says whose it is, so of a long
/// one that shows, and of a long path below it the beginning, which leaves the host its
/// room.
pub(in crate::workspace) fn shown(site: &Site) -> String {
    const HOST: usize = 40;
    const PATH: usize = 24;
    let whole = site.shown();
    let at = whole.find(site.host()).unwrap_or(0) + site.host().len();
    let (host, path) = whole.split_at(at);
    let host = match host.char_indices().rev().nth(HOST - 1) {
        Some((at, _)) if at > 0 => format!("\u{2026}{}", &host[at..]),
        _ => host.to_owned(),
    };
    match path.char_indices().nth(PATH) {
        Some((end, _)) => format!("{host}{}\u{2026}", &path[..end]),
        None => host + path,
    }
}

/// The items of which each has the text beside it, as far as they fit what is `typed`, the
/// best ones first.
fn best_first<T>(items: impl Iterator<Item = (String, T)>, typed: &str) -> Vec<T> {
    let mut found: Vec<(u8, usize, T)> = Vec::new();
    for (index, (text, item)) in items.enumerate() {
        let mut worst = 0;
        let fits = typed.split_whitespace().all(|part| {
            rank(part, &text).is_some_and(|rank| {
                worst = worst.max(rank);
                true
            })
        });
        if fits {
            found.push((worst, index, item));
        }
    }
    found.sort_by_key(|(rank, index, _)| (*rank, *index));
    found.into_iter().map(|(.., item)| item).collect()
}

/// Whether `typed` is an address as `git` takes it, a folder of this computer included.
pub(in crate::workspace) fn is_address(typed: &str) -> bool {
    typed.contains(':') || typed.starts_with(['/', '\\', '.', '~'])
}

/// The address that `typed` stands for: itself, or a project of GitHub for `owner/name`.
pub(in crate::workspace) fn address_in(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if is_address(typed) {
        return Some(typed.to_owned());
    }
    let (owner, name) = typed.split_once('/')?;
    let is_sign = |sign: char| sign.is_ascii_alphanumeric() || "-._".contains(sign);
    let is_part = |part: &str| !part.is_empty() && part.chars().all(is_sign);
    let is_short = is_part(owner) && is_part(name) && !name.starts_with('.');
    is_short.then(|| format!("https://github.com/{owner}/{name}.git"))
}

/// The user at `server` with the sign-in that the store of Git has.
pub(in crate::workspace) fn account_at(
    git: Result<Git, Failure>,
    server: &Server,
    asker: Asker,
) -> Result<Account, Trouble> {
    let sign_in = credentials::find_of(&git?, &server.site, server.name(), &Task::default())?;
    let sign_in = sign_in.ok_or(Trouble::NoSignIn)?;
    Ok(Account::new(
        server.service,
        server.site.clone(),
        sign_in,
        asker,
    ))
}

impl Workspace {
    /// The servers at which the user has signed in.
    pub(in crate::workspace) fn known_servers(&self) -> Vec<Server> {
        self.editor.borrow().servers.clone()
    }

    /// The one of them at `site`.
    pub(in crate::workspace) fn server_at(&self, site: &Site) -> Option<Server> {
        let editor = self.editor.borrow();
        let mut servers = editor.servers.iter();
        servers.find(|own| own.site == *site).cloned()
    }

    /// Whether a sign-in goes on, or a server makes a project.
    pub(in crate::workspace) const fn is_signing_in(&self) -> bool {
        self.servers.signing.is_some() || self.servers.making.is_some()
    }

    /// What the status bar says of that.
    pub(super) fn signing_text(&self) -> Option<String> {
        let language = self.language;
        let (english, german) = if let Some(signing) = &self.servers.signing {
            (
                format!("Signing in to {}", shown(&signing.site)),
                format!("Anmeldung bei {}", shown(&signing.site)),
            )
        } else {
            let making = self.servers.making.as_ref()?;
            let (host, name) = (making.host(), &making.new.name);
            (
                format!("Creating {name} on {host}"),
                format!("{name} wird auf {host} erstellt"),
            )
        };
        Some(language.going_on(&language.pick(&english, &german)))
    }

    /// What goes on, by its name.
    pub(super) fn name_of_signing(&self) -> String {
        let (english, german) = if self.servers.signing.is_some() {
            ("Sign In", "Anmeldung")
        } else {
            ("Create Repository", "Repository erstellen")
        };
        self.language.pick(english, german).into_owned()
    }

    /// Takes the end of a sign-in, and what servers said; returns whether the window
    /// changed.
    pub(super) fn follow_servers(
        &mut self,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let mut changed = self.follow_signing(viewport, platform);
        changed |= self.follow_making(platform);
        changed |= self.follow_look(platform);
        if let Some((site, left)) = &self.servers.leaving
            && let Some(outcome) = left.take()
        {
            if let Err(failure) = outcome {
                platform.show_error(&Trouble::Git(failure).told(&shown(site), self.language));
            }
            self.servers.leaving = None;
        }
        if self.follow_projects() {
            self.dialog_changed(platform);
            changed = true;
        }
        changed | self.follow_requests(platform)
    }
}

#[cfg(test)]
pub(in crate::workspace) mod played;
#[cfg(test)]
mod tests;
