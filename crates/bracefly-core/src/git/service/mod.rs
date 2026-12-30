//! What GitHub and GitLab tell a program: the projects of the user, those to whom a new
//! one can belong, and the open requests of a project with the state of their checks. A
//! server of one's own has the same at its own address. The sign-in goes to nobody but
//! the server that it is for. All of this waits for answers, so it is for threads.
//!
//! What a server says is read as text and as numbers only. The addresses that the editor
//! opens or clones come from its own rules, so no server can lead it anywhere else.
//!
//! What each of the two is asked for and how its answers read stands in a module of its
//! own; sending it and what a refusal means are the same for both.

mod github;
mod gitlab;
mod requests;

pub(crate) use requests::{Check, Checks, Details, Opened, Opinion, Stage, Standing};

use std::fmt;

use super::credentials::SignIn;
use super::hosts::{Project, Service};
use super::sites::Site;
use crate::chronicle::calendar::seconds_in;
use crate::json::Json;
use crate::system_error::SystemError;
use crate::web::{Asker, Request};

/// The most that a list of a server can have at once.
const MOST: usize = 100;
/// How many projects a list has at once, and the most such lists that are asked for.
const AT_ONCE: usize = if cfg!(test) { 3 } else { MOST };
const LISTS: usize = 5;
/// How many a server finds at most for a few letters.
const FOUND: usize = 20;

/// Why a server gives nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// There was no answer.
    Silent(SystemError),
    /// It does not take the sign-in.
    SignIn,
    /// The sign-in does not reach as far as that.
    Reach,
    /// It knows no such thing, or is not of the kind that was meant.
    Unknown,
    /// It says why in its own words.
    Said(String),
}

/// Who can see a project.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Visibility {
    /// Those who are invited.
    #[default]
    Private,
    /// Everybody who is signed in, which a GitLab of one's own knows.
    Internal,
    /// Everybody.
    Public,
}

/// A project of the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Listed {
    /// The path of it on the server, such as `owner/name`.
    pub(crate) path: String,
    pub(crate) visibility: Visibility,
    /// When something changed in it last, in seconds from the start of 1970.
    pub(crate) at: Option<i64>,
}

/// To whom a new project can belong besides the user: a group of a GitLab, or an
/// organization at GitHub.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Owner {
    /// Its number at a GitLab.
    number: Option<i64>,
    pub(crate) path: String,
    /// How visible its projects can be at most.
    pub(crate) widest: Visibility,
}

impl Owner {
    /// The organization at GitHub with the name `name`; `None` if none can have it.
    pub(crate) fn named(name: &str) -> Option<Self> {
        (!name.contains('/') && is_owner(name)).then(|| Self {
            number: None,
            path: name.to_owned(),
            widest: Visibility::Public,
        })
    }
}

/// What a new project is to be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NewProject {
    pub(crate) name: String,
    /// To whom it belongs, if that is not the user.
    pub(crate) owner: Option<Owner>,
    pub(crate) visibility: Visibility,
}

/// What a server says of itself and of the user who signs in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Facts {
    /// The name of the user there.
    pub(crate) name: String,
    /// The version of a GitLab, such as `17.6`.
    pub(crate) version: Option<String>,
    /// The last day of the token, such as `2027-03-12`, where the server tells it.
    pub(crate) last_day: Option<String>,
    /// The name of its host for SSH, where that is another one than for its pages.
    pub(crate) shell: Option<String>,
}

/// The user at a server.
#[derive(Clone)]
pub(crate) struct Account {
    service: Service,
    site: Site,
    sign_in: SignIn,
    asker: Asker,
}

impl fmt::Debug for Account {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(to, "Account({:?} at {})", self.sign_in, self.site.shown())
    }
}

/// The words in `answer` in which a server says what is wrong. GitHub has a list of
/// objects with a message each, GitLab a list of words for each field that is wrong. A few
/// of them are enough for a box, whatever a server sends.
fn words_in(answer: &Json) -> Vec<String> {
    const MOST: usize = 8;
    const LONGEST: usize = 200;
    /// Adds what `answer` says of `field` to `told`.
    fn gather(answer: &Json, field: Option<&str>, told: &mut Vec<String>) {
        if told.len() == MOST {
            return;
        }
        match answer {
            Json::Text(text) => {
                let field = field.map(|field| format!("{field} ")).unwrap_or_default();
                let words = field.chars().chain(text.chars());
                let words: String = words.take(LONGEST).collect();
                if !told.contains(&words) {
                    told.push(words);
                }
            }
            Json::List(items) => {
                for item in items {
                    gather(item, field, told);
                }
            }
            Json::Object(fields) => {
                for (name, value) in fields {
                    match (&**name, value) {
                        ("message", Json::Object(of_fields)) => {
                            for (field, value) in of_fields {
                                gather(value, Some(field), told);
                            }
                        }
                        ("message" | "errors" | "error" | "error_description", value) => {
                            gather(value, field, told);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    let mut told = Vec::new();
    gather(answer, None, &mut told);
    told
}

/// What `value` says of `name`, without the signs that are none of a text, and no more of it
/// than a name or a title can have.
fn text(value: &Json, name: &str) -> String {
    const LONGEST: usize = 1_000;
    let text = value.get(name).as_text().unwrap_or_default();
    // Two signs in the place of each one that shows is far more than there is of the others.
    let end = text.floor_char_boundary(LONGEST * 8);
    crate::streams::without_sequences(&text[..end])
        .chars()
        .filter(|sign| !sign.is_control())
        .take(LONGEST)
        .collect()
}

/// Whether both services have `sign` in the path of a project.
const fn is_sign(sign: char) -> bool {
    sign.is_ascii_alphanumeric() || matches!(sign, '-' | '.' | '_')
}

/// Whether `path` can be that of an owner of projects, such as a group in another one.
fn is_owner(path: &str) -> bool {
    path.split('/')
        .all(|part| !part.is_empty() && !part.starts_with(['-', '.']) && part.chars().all(is_sign))
}

/// Whether `path` can be the path of a project, as both services make them.
fn is_path(path: &str) -> bool {
    // A name can begin with a point, that of an owner cannot.
    let is_name =
        |part: &str| !part.is_empty() && !matches!(part, "." | "..") && part.chars().all(is_sign);
    path.rsplit_once('/')
        .is_some_and(|(owner, name)| is_owner(owner) && is_name(name))
}

/// The path of a project that `item` has in its field `name`.
fn path_of(item: &Json, name: &str) -> Option<String> {
    let path = text(item, name);
    is_path(&path).then_some(path)
}

/// The moment that `item` has in its field `name`.
fn moment_of(item: &Json, name: &str) -> Option<i64> {
    seconds_in(item.get(name).as_text()?)
}

impl Service {
    /// A request for `path` of the interface for programs that this one has at `site`.
    fn request(self, site: &Site, path: &str) -> Option<Request> {
        let request = match self {
            Self::GitHub => github::request(site, path),
            Self::GitLab => gitlab::request(site, path),
        };
        Some(request?.with("User-Agent", "Bracefly"))
    }

    /// Whether this one runs at `site`, as the server says to somebody who is not signed
    /// in: it answers in the way of a program, if only that one has to sign in.
    fn runs_at(self, site: &Site, asker: &Asker) -> Result<bool, SystemError> {
        let path = match self {
            Self::GitHub => "/meta",
            Self::GitLab => "/version",
        };
        let Some(request) = self.request(site, path) else {
            return Ok(false);
        };
        let answer = asker(&request)?;
        let body = String::from_utf8_lossy(&answer.body);
        let is_told = matches!(answer.status, 200 | 401 | 403);
        Ok(is_told && matches!(Json::read(body.trim()), Some(Json::Object(_))))
    }
}

/// What runs at `site`, and where: the address of a page lies below that of its server.
/// Nobody is signed in for that.
///
/// # Errors
///
/// If there is no answer, or neither GitHub nor GitLab gives one.
pub(crate) fn found_at(site: &Site, asker: &Asker) -> Result<(Site, Service), Refusal> {
    // Everybody knows these two, and what they tell a program without a sign-in changes.
    for (host, service) in [
        ("github.com", Service::GitHub),
        ("gitlab.com", Service::GitLab),
    ] {
        if site.host() == host {
            let own = Site::of(host).ok_or(Refusal::Unknown)?;
            return Ok((own, service));
        }
    }
    for own in site.candidates() {
        // Most servers of one's own have GitLab.
        for service in [Service::GitLab, Service::GitHub] {
            if service.runs_at(&own, asker).map_err(Refusal::Silent)? {
                return Ok((own, service));
            }
        }
    }
    Err(Refusal::Unknown)
}

impl Account {
    /// The user with `sign_in` at the server at `site`, on which `service` runs.
    pub(crate) const fn new(service: Service, site: Site, sign_in: SignIn, asker: Asker) -> Self {
        Self {
            service,
            site,
            sign_in,
            asker,
        }
    }

    /// Asks for `path` of the interface for programs, or with `body` sends that there.
    fn ask(&self, path: &str, body: Option<&Json>) -> Result<Json, Refusal> {
        let request = self.service.request(&self.site, path);
        let request = request.ok_or(Refusal::Unknown)?;
        let sign_in = format!("Bearer {}", self.sign_in.secret());
        let mut request = request.with("Authorization", &sign_in);
        if let Some(body) = body {
            request = request.with("Content-Type", "application/json");
            request.body = Some(body.to_string());
        }
        let answer = (self.asker)(&request).map_err(Refusal::Silent)?;
        let body = String::from_utf8_lossy(&answer.body);
        let body = Json::read(body.trim());
        let told = || {
            let words = body.as_ref().map(words_in).unwrap_or_default();
            if words.is_empty() {
                format!("HTTP {}", answer.status)
            } else {
                words.join("\n")
            }
        };
        match answer.status {
            // A page for people is no answer to a program.
            200..=299 => body.ok_or(Refusal::Unknown),
            300..=399 | 404 => Err(Refusal::Unknown),
            401 => Err(Refusal::SignIn),
            // Too many requests in an hour are told this way as well.
            403 if !told().contains("rate limit") => Err(Refusal::Reach),
            _ => Err(Refusal::Said(told())),
        }
    }

    /// What the server says of the user and of itself.
    ///
    /// # Errors
    ///
    /// If it does not take the sign-in, or that does not reach far enough.
    pub(crate) fn facts(&self) -> Result<Facts, Refusal> {
        let field = match self.service {
            Service::GitHub => "login",
            Service::GitLab => "username",
        };
        let name = text(&self.ask("/user", None)?, field);
        if name.is_empty() {
            return Err(Refusal::Unknown);
        }
        let mut facts = Facts {
            name,
            ..Facts::default()
        };
        // Older servers and other kinds of a sign-in say nothing of what follows.
        if self.service == Service::GitLab {
            if let Ok(token) = self.ask("/personal_access_tokens/self", None) {
                if !gitlab::reaches(&token) {
                    return Err(Refusal::Reach);
                }
                facts.last_day = gitlab::last_day(&token);
            }
            let version = self.ask("/version", None).ok();
            facts.version = version.as_ref().and_then(gitlab::version);
        }
        if !matches!(self.site.host(), "github.com" | "gitlab.com") {
            facts.shell = self.host_of_shell();
        }
        Ok(facts)
    }

    /// The host that the server names for SSH in the address of one of its projects, where
    /// that is another one than that of its pages.
    fn host_of_shell(&self) -> Option<String> {
        let (path, field) = match self.service {
            Service::GitHub => (github::projects(1, 1), "ssh_url"),
            Service::GitLab => (gitlab::projects(1, 1), "ssh_url_to_repo"),
        };
        let answer = self.ask(&path, None).ok()?;
        let project = Project::of(answer.items().first()?.get(field).as_text()?)?;
        let name = project.site.name();
        // Nobody else speaks for the two that everybody knows.
        let is_other = !matches!(name, "github.com" | "gitlab.com") && name != self.site.name();
        is_other.then(|| name.to_owned())
    }

    /// The projects that the user can work on, the ones that changed last first.
    ///
    /// # Errors
    ///
    /// Why the server does not list them.
    pub(crate) fn projects(&self) -> Result<Vec<Listed>, Refusal> {
        let path = |list| match self.service {
            Service::GitHub => github::projects(list, AT_ONCE),
            Service::GitLab => gitlab::projects(list, AT_ONCE),
        };
        self.all(path, |item| self.listed(item))
    }

    /// What `read` takes from the lists that lie at the paths of `path`, one behind the
    /// other.
    fn all<T>(
        &self,
        path: impl Fn(usize) -> String,
        read: impl Fn(&Json) -> Option<T>,
    ) -> Result<Vec<T>, Refusal> {
        let mut all = Vec::new();
        for list in 1..=LISTS {
            let answer = self.ask(&path(list), None)?;
            // What a server puts into it beyond that does not count.
            let items = answer.items();
            all.extend(items.iter().take(MOST).filter_map(&read));
            if items.len() < AT_ONCE {
                break;
            }
        }
        Ok(all)
    }

    fn listed(&self, item: &Json) -> Option<Listed> {
        match self.service {
            Service::GitHub => github::listed(item),
            Service::GitLab => gitlab::listed(item),
        }
    }

    /// The projects at a GitLab whose name or group has `typed` in it, also those that the
    /// user can see without being a member. At gitlab.com, where that is half the world,
    /// only their own. GitHub finds nothing that way, since its search knows no members.
    ///
    /// # Errors
    ///
    /// Why the server finds none.
    pub(crate) fn search(&self, typed: &str) -> Result<Vec<Listed>, Refusal> {
        if self.service == Service::GitHub {
            return Ok(Vec::new());
        }
        let is_of_user = self.site.host() == "gitlab.com";
        let answer = self.ask(&gitlab::search(typed, is_of_user, FOUND), None)?;
        let items = answer.items().iter().take(FOUND);
        Ok(items.filter_map(|item| self.listed(item)).collect())
    }

    /// To whom a new project can belong besides the user. A server lists more than the
    /// ones that let the user make one, and says so then.
    ///
    /// # Errors
    ///
    /// Why the server does not list them.
    pub(crate) fn owners(&self) -> Result<Vec<Owner>, Refusal> {
        match self.service {
            // A sign-in for the projects does not reach the list of the organizations, so
            // the projects of these say which ones there are.
            Service::GitHub => {
                let path = |list| github::projects_of_owners(list, AT_ONCE);
                let mut owners: Vec<Owner> = Vec::new();
                for owner in self.all(path, github::owner)? {
                    if !owners.contains(&owner) {
                        owners.push(owner);
                    }
                }
                Ok(owners)
            }
            Service::GitLab => self.all(|list| gitlab::groups(list, AT_ONCE), gitlab::owner),
        }
    }

    /// Makes the project `new`.
    ///
    /// # Errors
    ///
    /// Why the server does not make it.
    pub(crate) fn create(&self, new: &NewProject) -> Result<Listed, Refusal> {
        let (path, asked) = match self.service {
            Service::GitHub => github::creation(new),
            Service::GitLab => gitlab::creation(new),
        };
        let made = self.ask(&path, Some(&asked))?;
        self.listed(&made).ok_or(Refusal::Unknown)
    }
}

#[cfg(test)]
mod tests;
