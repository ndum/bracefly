//! The dialog for signing in at GitHub or GitLab, also at a server of one's own. It says
//! what runs at the server before a token is asked for, what the token has to reach, and
//! beside which field something is wrong. It also comes when an act lacks a sign-in,
//! which goes on after it.
//!
//! What signs in is in [`super::super::repository::accounts`].

use std::borrow::Cow;

use super::super::Workspace;
use super::super::input::Input;
use super::super::repository::accounts::{Server, Then, Trouble, With, shown};
use super::super::slot::Slot;
use super::form::{Button, Field, Form, Tone};
use super::{Dialog, Kind, Target};
use crate::git::hosts::{Project, Service};
use crate::git::service::{Refusal, found_at};
use crate::git::sites::Site;
use crate::system_error::SystemError;
use crate::ui::{Event, Platform};

/// Why the dialog is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Why {
    /// The user called it.
    Asked,
    /// An act lacked a sign-in.
    Lacking,
}

/// What is known of the server in the field.
#[derive(Debug)]
enum Found {
    /// Nobody looked.
    Nothing,
    Looking(Slot<Result<(Site, Service), Refusal>>),
    Here(Site, Service),
    /// There is none, or it does not answer.
    No(Refusal),
}

/// The state of the dialog.
#[derive(Debug)]
pub(in crate::workspace) struct SignIn {
    service: Service,
    server: Input,
    token: Input,
    /// Whether one signs in at GitHub with a token as well, and not in the browser.
    with_token: bool,
    /// Whether the user allows a connection without encryption.
    allows_plain: bool,
    found: Found,
    /// Whether the page that makes a token opens once the server is found.
    wants_page: bool,
    trouble: Option<Trouble>,
    why: Why,
    /// The server in the field when the dialog opened, where the user has never signed in
    /// there and not typed it either: only the repository or `git` names it. Whoever wrote
    /// that can have a server of their own and give it any name.
    foreign: Option<String>,
    then: Then,
    /// The server at which the user is signed in now.
    done: Option<Server>,
}

/// The server that everybody knows for `service`.
const fn usual(service: Service) -> &'static str {
    match service {
        Service::GitHub => "github.com",
        Service::GitLab => "gitlab.com",
    }
}

impl SignIn {
    /// For `service` at `site`, or at the one that everybody knows.
    fn new(service: Service, site: Option<&Site>, why: Why, then: Then) -> Self {
        let site = site.map_or_else(|| usual(service).to_owned(), Site::shown);
        Self {
            service,
            server: Input::starting_with(&site),
            token: Input::default(),
            with_token: false,
            allows_plain: false,
            found: Found::Nothing,
            wants_page: false,
            trouble: None,
            why,
            foreign: None,
            then,
            done: None,
        }
    }

    /// Whether the server in the field is one that the user neither knows nor typed.
    fn is_foreign(&self) -> bool {
        self.foreign.as_deref() == Some(&*self.server.text())
    }

    pub(super) const fn field(&self, target: Target) -> Option<&Input> {
        match target {
            _ if self.done.is_some() => None,
            Target::Server => Some(&self.server),
            Target::Token if self.has_token() => Some(&self.token),
            _ => None,
        }
    }

    pub(super) const fn field_mut(&mut self, target: Target) -> Option<&mut Input> {
        match target {
            _ if self.done.is_some() => None,
            Target::Server => Some(&mut self.server),
            Target::Token if self.has_token() => Some(&mut self.token),
            _ => None,
        }
    }

    /// Whether it takes a token.
    const fn has_token(&self) -> bool {
        self.with_token || matches!(self.service, Service::GitLab)
    }

    /// Whether it still holds what was typed as a token.
    #[cfg(test)]
    pub(super) fn holds_token(&self) -> bool {
        !self.token.is_empty()
    }

    /// Notes that something was typed into the field `at`.
    pub(super) fn typed(&mut self, at: Target) {
        self.trouble = None;
        if at == Target::Server {
            self.found = Found::Nothing;
            self.wants_page = false;
            self.allows_plain = false;
        }
    }

    /// The server in the field.
    fn site(&self) -> Option<Site> {
        Site::read(&self.server.text())
    }

    /// Whether the user has still to allow that the connection is not encrypted.
    fn waits_for_tick(&self) -> bool {
        !self.allows_plain && self.site().is_some_and(|site| site.is_open())
    }

    /// Where the keys go when it opens, or when a part went that had them.
    fn first(&self) -> Target {
        if self.has_token() && self.site().is_some() {
            Target::Token
        } else {
            Target::Server
        }
    }
}

impl Workspace {
    /// Opens the dialog for a server at which the user is not signed in yet: that of the
    /// repository, or one of the two that everybody knows. `then` follows the sign-in.
    pub(in crate::workspace) fn ask_for_new_sign_in(&mut self, then: Then) -> bool {
        let known = self.known_servers();
        let project = self
            .project()
            .map(|(project, service)| (service, project.site));
        let usual = [Service::GitHub, Service::GitLab]
            .into_iter()
            .filter_map(|service| Some((service, Site::of(usual(service))?)));
        let new = project
            .into_iter()
            .chain(usual)
            .find(|(_, site)| known.iter().all(|own| own.site != *site));
        let Some((service, site)) = new else {
            let mut own = SignIn::new(Service::GitLab, None, Why::Asked, then);
            own.server = Input::default();
            self.open_dialog(Dialog::new(Kind::SignIn(Box::new(own)), Target::Server));
            return true;
        };
        self.ask_for_sign_in(Some((service, site)), Why::Asked, then);
        true
    }

    /// Opens the dialog for the server `at`, because of `why`; `then` follows the sign-in.
    pub(in crate::workspace) fn ask_for_sign_in(
        &mut self,
        at: Option<(Service, Site)>,
        why: Why,
        then: Then,
    ) {
        let (service, site) = at.unzip();
        let is_known = site.as_ref().is_some_and(|at| self.server_at(at).is_some());
        // Without encryption is only what the user once typed so.
        let site = site.map(|site| if is_known { site } else { site.encrypted() });
        let is_typed = |site: &Site| match &then {
            Then::Clone(address, _) => {
                Project::of(address).is_some_and(|own| own.site.host() == site.host())
            }
            _ => false,
        };
        let foreign = site.as_ref().filter(|site| {
            let is_usual = matches!(site.host(), "github.com" | "gitlab.com");
            !is_usual && !is_known && !is_typed(site)
        });
        let foreign = foreign.map(Site::shown);
        let service = service.unwrap_or(Service::GitHub);
        let mut own = SignIn::new(service, site.as_ref(), why, then);
        own.foreign = foreign;
        let first = own.first();
        self.open_dialog(Dialog::new(Kind::SignIn(Box::new(own)), first));
    }

    /// The open dialog, if it is this one.
    fn sign_in_mut(&mut self) -> Option<&mut SignIn> {
        match &mut self.dialog.as_mut()?.kind {
            Kind::SignIn(own) => Some(own),
            _ => None,
        }
    }

    /// Whether the open dialog has a server that only the repository names. It is asked for
    /// nothing until the user presses a button.
    pub(super) fn has_foreign_server(&self) -> bool {
        let kind = self.dialog.as_ref().map(|dialog| &dialog.kind);
        matches!(kind, Some(Kind::SignIn(own)) if own.is_foreign())
    }

    /// Asks the server in the field what runs there, unless that is known. Nobody is
    /// signed in for that.
    pub(super) fn look_at_server(&mut self, platform: &mut dyn Platform) {
        let Some(own) = self.sign_in_mut() else {
            return;
        };
        let Some(site) = own.site().filter(|_| matches!(own.found, Found::Nothing)) else {
            return;
        };
        let asker = platform.asker();
        let work = move || found_at(&site, &asker);
        let is_known = |own: &SignIn| own.server.text() == usual(own.service);
        let slot = if is_known(own) {
            Slot::with(work())
        } else {
            Slot::of(Event::Repository, platform, work)
        };
        own.found = Found::Looking(slot);
        self.follow_look(platform);
    }

    /// Takes what the server said it is; returns whether it did.
    pub(in crate::workspace) fn follow_look(&mut self, platform: &mut dyn Platform) -> bool {
        let Some(own) = self.sign_in_mut() else {
            return false;
        };
        let Found::Looking(slot) = &own.found else {
            return false;
        };
        let Some(found) = slot.take() else {
            return false;
        };
        let wants_page = std::mem::take(&mut own.wants_page);
        own.found = match found {
            Ok((site, service)) => {
                own.service = service;
                Found::Here(site, service)
            }
            Err(refusal) => Found::No(refusal),
        };
        let page = match &own.found {
            Found::Here(site, service) if wants_page => Some(service.page_for_token(site)),
            _ => None,
        };
        if let Some(page) = page {
            self.open_page(&page, platform);
        }
        true
    }

    /// Does what a press on `target` stands for.
    pub(super) fn press_in_sign_in(&mut self, target: Target, platform: &mut dyn Platform) -> bool {
        let is_signing = self.is_signing_in();
        let Some(own) = self.sign_in_mut() else {
            return false;
        };
        if own.done.is_some() {
            return self.end_sign_in(target, platform);
        }
        if is_signing {
            return false;
        }
        let at = match target {
            Target::Service(service) => {
                if own.service != service {
                    // What stands there for the other one is not for this one.
                    if own.server.is_empty() || own.server.text() == usual(own.service) {
                        own.server = Input::starting_with(usual(service));
                    }
                    own.service = service;
                    own.with_token = false;
                    own.token = Input::default();
                    own.typed(Target::Server);
                }
                target
            }
            Target::Link => {
                own.with_token = !own.with_token;
                own.trouble = None;
                if own.with_token {
                    Target::Token
                } else {
                    Target::Main
                }
            }
            Target::Plain => {
                own.allows_plain = !own.allows_plain;
                target
            }
            Target::MakeToken => {
                if own.waits_for_tick() {
                    Target::Plain
                } else {
                    own.wants_page = true;
                    let is_new = !matches!(own.found, Found::Here(..) | Found::Looking(_));
                    let page = match &own.found {
                        Found::Here(site, service) => Some(service.page_for_token(site)),
                        _ => None,
                    };
                    if is_new {
                        own.found = Found::Nothing;
                    }
                    if let Some(page) = page {
                        own.wants_page = false;
                        self.open_page(&page, platform);
                    } else {
                        self.look_at_server(platform);
                    }
                    Target::Token
                }
            }
            Target::Main => return self.sign_in_now(platform),
            _ => return false,
        };
        if let Some(dialog) = &mut self.dialog {
            dialog.go_to(at);
        }
        true
    }

    /// The main button: signs in with what the dialog has.
    fn sign_in_now(&mut self, platform: &mut dyn Platform) -> bool {
        let Some(own) = self.sign_in_mut() else {
            return false;
        };
        let token = own.token.text().trim().to_owned();
        let with = if own.has_token() && !token.is_empty() {
            // The dialog has just said what goes for it.
            let replaces = matches!(own.trouble, Some(Trouble::Another(_)));
            With::Token { token, replaces }
        } else {
            let may_ask = !own.has_token();
            With::Store { may_ask }
        };
        let (site, waits) = (own.site(), own.waits_for_tick());
        let at = if site.is_none() {
            Target::Server
        } else if waits {
            Target::Plain
        } else {
            Target::Main
        };
        own.trouble = None;
        let then = own.then.clone();
        // What was not found before can be there now.
        if matches!(own.found, Found::No(_)) {
            own.found = Found::Nothing;
        }
        if let Some(dialog) = &mut self.dialog {
            dialog.go_to(at);
        }
        if let (Some(site), Target::Main) = (site, at) {
            self.begin_sign_in(site, with, then, platform);
        }
        true
    }

    /// The end of a sign-in at `site` that did not come about: the dialog says why, beside
    /// the field that it is about.
    pub(in crate::workspace) fn sign_in_failed(
        &mut self,
        (site, service): (Site, Option<Service>),
        trouble: Trouble,
        then: Then,
    ) {
        if self.sign_in_mut().is_none() {
            let at = Some((service.unwrap_or(Service::GitLab), site.clone()));
            self.ask_for_sign_in(at, Why::Lacking, then);
        }
        let Some(own) = self.sign_in_mut() else {
            return;
        };
        if let Some(service) = service {
            own.service = service;
            own.found = Found::Here(site, service);
        }
        let at = match &trouble {
            Trouble::NoSignIn | Trouble::Refused(Refusal::SignIn | Refusal::Reach) => {
                own.with_token = true;
                Target::Token
            }
            Trouble::Refused(refusal @ (Refusal::Silent(_) | Refusal::Unknown)) => {
                own.found = Found::No(refusal.clone());
                Target::Server
            }
            Trouble::Refused(Refusal::Said(_))
            | Trouble::NotKept
            | Trouble::Another(_)
            | Trouble::Git(_) => Target::Main,
        };
        own.trouble = Some(trouble);
        if let Some(dialog) = &mut self.dialog {
            dialog.go_to(at);
        }
    }

    /// The end of a sign-in for which the dialog was called alone: it says so, and leads to
    /// what one can do now. Returns whether the dialog is there for that.
    pub(in crate::workspace) fn sign_in_done(&mut self, server: &Server) -> bool {
        let Some(own) = self.sign_in_mut() else {
            return false;
        };
        own.token = Input::default();
        own.done = Some(server.clone());
        if let Some(dialog) = &mut self.dialog {
            dialog.go_to(Target::Main);
        }
        true
    }

    /// A press once the user is signed in.
    fn end_sign_in(&mut self, target: Target, platform: &mut dyn Platform) -> bool {
        match target {
            Target::Main => self.close_dialog(),
            Target::Link => {
                self.close_dialog();
                self.open_clone("", platform)
            }
            _ => false,
        }
    }

    /// Lays out the dialog.
    pub(super) fn lay_sign_in(&self, own: &SignIn, form: &mut Form<'_>) {
        form.title(&self.word("Sign In", "Anmelden"));
        if let Some(server) = &own.done {
            self.lay_signed_in(server, form);
            return;
        }
        let is_signing = self.is_signing_in();
        let what = match own.why {
            Why::Lacking => (
                "Git could not sign in. The operation continues after you sign in.",
                "Git konnte sich nicht anmelden. Der Vorgang wird nach der Anmeldung fortgesetzt.",
            ),
            Why::Asked => (
                "Clone and create your own repositories, and view pull and merge requests.",
                "Eigene Repositorys klonen und erstellen, Pull und Merge Requests anzeigen.",
            ),
        };
        form.about(&self.word(what.0, what.1));
        let services = [Service::GitHub, Service::GitLab];
        let words = services.map(|own| (Cow::Borrowed(own.name()), Target::Service(own)));
        let chosen = usize::from(own.service == Service::GitLab);
        let name = self.word("Service", "Dienst");
        form.words((&name, false), &words, chosen);
        self.lay_server(own, form);
        if own.has_token() {
            self.lay_token(own, form);
        } else if is_signing {
            form.help(
                &self.word(
                    "Complete the sign-in in the browser or in the window of your credential \
                     manager.",
                    "Die Anmeldung im Browser oder im Fenster des Credential Managers abschließen.",
                ),
                Tone::Good,
            );
        }
        let tone = match &own.trouble {
            Some(Trouble::Refused(Refusal::Said(_)) | Trouble::NotKept | Trouble::Git(_)) => {
                Some(Tone::Wrong)
            }
            Some(Trouble::Another(_)) => Some(Tone::Careful),
            _ => None,
        };
        if let Some((trouble, tone)) = own.trouble.as_ref().zip(tone) {
            let host = own.site().as_ref().map(shown).unwrap_or_default();
            form.note(&trouble.told(&host, self.language), tone, None);
        }
        let main = match (is_signing, own.has_token()) {
            (true, _) => ("Signing In\u{2026}", "Anmeldung läuft \u{2026}"),
            (false, true) if matches!(own.trouble, Some(Trouble::Another(_))) => {
                ("Replace and Sign In", "Ersetzen und anmelden")
            }
            (false, true) => ("Sign In", "Anmelden"),
            (false, false) => ("Sign In with Browser", "Im Browser anmelden"),
        };
        let link = (own.service == Service::GitHub && !is_signing).then(|| {
            let text = if own.with_token {
                self.word("Sign In with Browser", "Im Browser anmelden")
            } else {
                self.word("Use Access Token", "Zugriffstoken verwenden")
            };
            (Cow::Owned(text), Target::Link)
        });
        form.buttons(
            link,
            &[
                self.cancel_button(),
                Button {
                    target: Target::Main,
                    text: Cow::Owned(self.word(main.0, main.1)),
                    is_main: true,
                    is_enabled: !is_signing,
                },
            ],
        );
    }

    /// The button that gives a dialog up.
    pub(super) fn cancel_button(&self) -> Button<'static> {
        Button {
            target: Target::Cancel,
            text: Cow::Owned(self.word("Cancel", "Abbrechen")),
            is_main: false,
            is_enabled: true,
        }
    }

    /// The field for the server, and what is known of that.
    fn lay_server(&self, own: &SignIn, form: &mut Form<'_>) {
        let is_wrong = matches!(own.found, Found::No(_));
        form.field(&Field {
            target: Target::Server,
            name: Cow::Borrowed("Server"),
            hint: Cow::Borrowed("gitlab.example.com"),
            input: &own.server,
            icon: None,
            is_secret: false,
            is_wrong,
            button: None,
        });
        let site = own.site();
        let host = site.as_ref().map(shown).unwrap_or_default();
        match &own.found {
            Found::Nothing => {
                let hint = match own.service {
                    Service::GitHub => (
                        "For GitHub Enterprise Server enter its address.",
                        "Für GitHub Enterprise Server dessen Adresse eingeben.",
                    ),
                    Service::GitLab => (
                        "For a self-hosted instance enter its address, for example \
                         gitlab.example.com or example.com/gitlab.",
                        "Für eine eigene Instanz deren Adresse eingeben, zum Beispiel \
                         gitlab.example.com oder example.com/gitlab.",
                    ),
                };
                form.help(&self.word(hint.0, hint.1), Tone::Plain);
            }
            Found::Looking(_) => {
                let text = self.word("Connecting\u{2026}", "Verbindung wird hergestellt \u{2026}");
                form.help(&text, Tone::Plain);
            }
            // Everybody knows what runs at these two.
            Found::Here(site, _) if matches!(site.host(), "github.com" | "gitlab.com") => {}
            Found::Here(site, service) => {
                let (name, place) = (service.name(), shown(site));
                let english = format!("{name} found at {place}.");
                let german = format!("{name} unter {place} gefunden.");
                form.help(&self.word(&english, &german), Tone::Good);
            }
            Found::No(Refusal::Silent(SystemError::Untrusted)) => {
                let system = if cfg!(windows) { "Windows" } else { "macOS" };
                let english = format!("{system} does not trust the certificate of this server.");
                let german = format!("{system} vertraut dem Zertifikat dieses Servers nicht.");
                form.help(&self.word(&english, &german), Tone::Wrong);
                let english = format!(
                    "The certificate, or the root certificate of the authority that issued it, \
                     must be installed as trusted in {system}. Administrators of the server can \
                     provide it."
                );
                let german = format!(
                    "Das Zertifikat oder das Stammzertifikat der ausstellenden \
                     Zertifizierungsstelle muss in {system} als vertrauenswürdig installiert \
                     sein. Die Administration des Servers kann es bereitstellen."
                );
                form.note(&self.word(&english, &german), Tone::Wrong, None);
            }
            Found::No(Refusal::Silent(error)) => {
                let text = format!("{host}: {}.", error.message(self.language));
                form.help(&text, Tone::Wrong);
            }
            Found::No(_) => {
                let english = format!("No GitHub or GitLab server was found at {host}.");
                let german =
                    format!("Unter {host} wurde kein GitHub- oder GitLab-Server gefunden.");
                form.help(&self.word(&english, &german), Tone::Wrong);
            }
        }
        if own.is_foreign() {
            let english = format!(
                "{host} is specified in the configuration of the repository. It receives the \
                 credentials that Git has stored for it or that are entered here."
            );
            let german = format!(
                "{host} ist in der Konfiguration des Repositorys angegeben. Der Server erhält \
                 die Anmeldedaten, die Git für ihn gespeichert hat oder die hier eingegeben \
                 werden."
            );
            form.note(&self.word(&english, &german), Tone::Careful, None);
        }
        if site.is_some_and(|site| site.is_open()) {
            let text = self.word(
                "The connection to this server is not encrypted. Others on the network can read \
                 the token and the source code.",
                "Die Verbindung zu diesem Server ist nicht verschlüsselt. Token und Quellcode \
                 können im Netzwerk mitgelesen werden.",
            );
            let allow = self.word(
                "Allow unencrypted connection",
                "Unverschlüsselte Verbindung zulassen",
            );
            let tick = Some((&*allow, own.allows_plain, Target::Plain));
            form.note(&text, Tone::Careful, tick);
        }
    }

    /// The field for the token, and what that has to reach.
    fn lay_token(&self, own: &SignIn, form: &mut Form<'_>) {
        let trouble = match &own.trouble {
            Some(Trouble::NoSignIn) => {
                Some(self.word("Enter an access token.", "Zugriffstoken eingeben."))
            }
            // What the store of Git has does not do.
            Some(Trouble::Refused(Refusal::SignIn | Refusal::Reach)) if own.token.is_empty() => {
                Some(self.word(
                    "The stored credentials are not sufficient. Enter an access token.",
                    "Die gespeicherten Anmeldedaten reichen nicht aus. Zugriffstoken eingeben.",
                ))
            }
            Some(Trouble::Refused(Refusal::SignIn)) => Some(self.word(
                "The server rejected the token. It may have expired or been revoked.",
                "Der Server hat das Token abgelehnt. Es ist möglicherweise abgelaufen oder \
                 widerrufen.",
            )),
            Some(Trouble::Refused(Refusal::Reach)) => Some(self.word(
                "The token does not have the required scopes.",
                "Dem Token fehlen die erforderlichen Scopes.",
            )),
            _ => None,
        };
        form.field(&Field {
            target: Target::Token,
            name: Cow::Owned(self.word("Access Token", "Zugriffstoken")),
            hint: Cow::Borrowed(""),
            input: &own.token,
            icon: None,
            is_secret: true,
            is_wrong: trouble.is_some(),
            button: Some((
                Cow::Owned(self.word("Create Token\u{2026}", "Token erstellen \u{2026}")),
                Target::MakeToken,
            )),
        });
        if let Some(trouble) = trouble {
            form.help(&trouble, Tone::Wrong);
        }
        let scopes = own.service.scopes();
        let english = format!("Required scopes: {scopes}. Git stores the token.");
        let german = format!("Erforderliche Scopes: {scopes}. Git speichert das Token.");
        form.help(&self.word(&english, &german), Tone::Plain);
    }

    /// What it says once the user is signed in at `server`.
    fn lay_signed_in(&self, server: &Server, form: &mut Form<'_>) {
        let (host, name) = (shown(&server.site), server.name());
        let english = format!("Signed in to {host} as {name}.");
        let german = format!("Anmeldung bei {host} als {name} erfolgreich.");
        form.help(&self.word(&english, &german), Tone::Good);
        let clone = self.word("Clone Repository\u{2026}", "Repository klonen \u{2026}");
        form.buttons(
            Some((Cow::Owned(clone), Target::Link)),
            &[Button {
                target: Target::Main,
                text: Cow::Owned(self.word("Done", "Fertig")),
                is_main: true,
                is_enabled: true,
            }],
        );
    }
}
