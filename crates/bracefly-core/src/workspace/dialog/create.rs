//! The dialog for a repository on a server that the one of the window has not yet: a new
//! one with its server, its owner, its name and who can see it, or an address that exists
//! already. The branch is pushed there afterwards.
//!
//! What the server makes and what follows is in [`super::super::repository::accounts`].

use std::borrow::Cow;

use super::super::Workspace;
use super::super::input::Input;
use super::super::repository::accounts::{Server, Then, address_in, shown};
use super::form::{Button, Field, Form, Tone};
use super::list::{List, Row};
use super::{Dialog, Kind, Target};
use crate::completing::rank;
use crate::git::hosts::Service;
use crate::git::service::{NewProject, Owner, Visibility};
use crate::git::sites::Site;
use crate::icons::Icon;
use crate::ui::Platform;

/// The state of the dialog.
#[derive(Debug)]
pub(in crate::workspace) struct Create {
    /// The servers at which the user is signed in, and the place of the chosen one.
    servers: Vec<Server>,
    at: usize,
    /// To whom it belongs, if that is not the user.
    owner: Option<Owner>,
    name: Input,
    visibility: Visibility,
    /// The address of a repository that exists already, and whether it takes that.
    address: Input,
    has_address: bool,
    /// The list that is open in the place of a value, and which value that is.
    open: Option<(Target, List)>,
    /// What is wrong, and beside which field; `Target::Main` where it is about all of it.
    trouble: Option<(Target, String)>,
}

impl Create {
    /// The server that is chosen.
    fn server(&self) -> Option<&Server> {
        self.servers.get(self.at)
    }

    pub(super) const fn field(&self, target: Target) -> Option<&Input> {
        match (target, &self.open) {
            (Target::Find, Some((_, list))) => Some(&list.find),
            (Target::Name, _) if !self.has_address => Some(&self.name),
            (Target::Address, _) if self.has_address => Some(&self.address),
            _ => None,
        }
    }

    pub(super) const fn field_mut(&mut self, target: Target) -> Option<&mut Input> {
        match (target, &mut self.open) {
            (Target::Find, Some((_, list))) => Some(&mut list.find),
            (Target::Name, _) if !self.has_address => Some(&mut self.name),
            (Target::Address, _) if self.has_address => Some(&mut self.address),
            _ => None,
        }
    }

    /// The list that is open.
    pub(super) fn list(&self) -> Option<&List> {
        self.open.as_ref().map(|(_, list)| list)
    }

    pub(super) fn list_mut(&mut self) -> Option<&mut List> {
        self.open.as_mut().map(|(_, list)| list)
    }

    /// Notes that something was typed into the field `at`.
    pub(super) fn typed(&mut self, at: Target) {
        self.trouble = None;
        if let Some(list) = self.list_mut().filter(|_| at == Target::Find) {
            list.start_again();
        }
    }

    /// Who can see a project there, from the fewest on. A project is never more visible
    /// than its group, and gitlab.com has nothing between private and public.
    pub(super) fn visibilities(&self) -> Vec<Visibility> {
        let has_internal = self.server().is_some_and(|server| {
            server.service == Service::GitLab && server.site.host() != "gitlab.com"
        });
        let widest = self.owner.as_ref().map(|owner| owner.widest);
        let widest = widest.unwrap_or(Visibility::Public);
        let all = [
            Visibility::Private,
            Visibility::Internal,
            Visibility::Public,
        ];
        let is_there =
            |own: &Visibility| *own <= widest && (has_internal || *own != Visibility::Internal);
        all.into_iter().filter(is_there).collect()
    }

    /// Has nobody see it but the members, where the server or the group allow no more.
    fn settle(&mut self) {
        if !self.visibilities().contains(&self.visibility) {
            self.visibility = Visibility::Private;
        }
    }
}

impl Workspace {
    /// Opens the dialog for a repository on a server: on the one at `at`, where the user just
    /// signed in, or else on the last one. `new` is what it was to be so far, and where.
    pub(in crate::workspace) fn open_create(
        &mut self,
        at: Option<&Site>,
        new: Option<&(Site, NewProject)>,
        platform: &mut dyn Platform,
    ) -> bool {
        if !self.has_repository() {
            return false;
        }
        let servers = self.known_servers();
        let place = at.and_then(|at| servers.iter().position(|own| own.site == *at));
        let place = place.unwrap_or(servers.len().saturating_sub(1));
        let site = servers.get(place).map(|own| own.site.clone());
        let (own, new) = new.map(|(own, new)| (own, new)).unzip();
        let name = new.map_or_else(|| self.name_of_repository(), |new| new.name.clone());
        // A group is one of its own server alone.
        let owner = new.filter(|_| own == site.as_ref());
        let mut own = Create {
            at: place,
            has_address: servers.is_empty(),
            servers,
            owner: owner.and_then(|new| new.owner.clone()),
            name: Input::starting_with(&name),
            visibility: new.map(|new| new.visibility).unwrap_or_default(),
            address: Input::default(),
            open: None,
            trouble: None,
        };
        own.settle();
        let first = if own.has_address {
            Target::Address
        } else {
            Target::Name
        };
        self.open_dialog(Dialog::new(Kind::Create(Box::new(own)), first));
        self.read_owners_there(platform);
        true
    }

    /// The name of the folder of the repository, which a new one gets on the server.
    fn name_of_repository(&self) -> String {
        let known = self.known_repository();
        let root = known.map(|known| known.repository.root);
        let name = root.as_ref().and_then(|root| root.file_name());
        name.unwrap_or_default().to_string_lossy().into_owned()
    }

    /// Asks the chosen server to whom a project can belong there.
    fn read_owners_there(&mut self, platform: &mut dyn Platform) {
        let server = self.create_mut().and_then(|own| own.server().cloned());
        if let Some(server) = server {
            self.read_owners(server, platform);
        }
    }

    /// The open dialog, if it is this one.
    pub(super) fn create_mut(&mut self) -> Option<&mut Create> {
        match &mut self.dialog.as_mut()?.kind {
            Kind::Create(own) => Some(own),
            _ => None,
        }
    }

    /// The rows of the list that is open in the dialog.
    pub(super) fn rows_to_create(&self, own: &Create) -> Vec<Row> {
        let Some((value, list)) = &own.open else {
            return Vec::new();
        };
        let typed = list.find.text();
        let typed = typed.trim();
        let fits = |name: &str| typed.is_empty() || rank(typed, name).is_some();
        let mut rows: Vec<Row> = Vec::new();
        if *value == Target::At {
            let servers = own.servers.iter();
            let servers = servers.filter(|server| fits(&server.site.shown()));
            rows.extend(servers.map(|server| Row::Server(Box::new(server.clone()))));
        } else if let Some(server) = own.server() {
            let user = Some(server.name()).filter(|name| fits(name));
            rows.extend(user.map(|name| Row::User(name.to_owned())));
            let (owners, note) = self.owners(server);
            let fitting = owners.iter().filter(|owner| fits(&owner.path));
            rows.extend(fitting.map(|owner| Row::Owner(owner.clone())));
            // GitHub lists no organization in which the user has no repository yet.
            let is_listed = |owner: &Owner| {
                let mut paths = owners.iter().map(|own| &own.path);
                paths.any(|path| path.eq_ignore_ascii_case(&owner.path))
                    || server.name().eq_ignore_ascii_case(&owner.path)
            };
            let named = Owner::named(typed).filter(|_| server.service == Service::GitHub);
            rows.extend(named.filter(|owner| !is_listed(owner)).map(Row::Owner));
            rows.extend(note.map(|own| self.row_of_note(own, server)));
        }
        if rows.is_empty() {
            rows.push(Row::Note {
                text: self.word("No matches", "Keine Treffer"),
                is_wrong: false,
            });
        }
        rows
    }

    /// Does what a press on `target` stands for.
    pub(super) fn press_in_create(&mut self, target: Target, platform: &mut dyn Platform) -> bool {
        let is_making = self.is_signing_in();
        let Some(own) = self.create_mut().filter(|_| !is_making) else {
            return false;
        };
        let at = match target {
            Target::At | Target::Owner => {
                own.trouble = None;
                own.open = Some((target, List::default()));
                Target::Find
            }
            Target::Row(index) => {
                let is_there = own.list_mut().is_some_and(|list| list.choose(index));
                return is_there && self.take_row(platform);
            }
            Target::Visible(visibility) => {
                own.visibility = visibility;
                target
            }
            Target::Link if own.servers.is_empty() => {
                return self.ask_for_new_sign_in(Then::NewRepository(None));
            }
            Target::Link => {
                own.has_address = !own.has_address;
                own.open = None;
                own.trouble = None;
                if own.has_address {
                    Target::Address
                } else {
                    Target::Name
                }
            }
            Target::Main if own.open.is_some() => return self.take_row(platform),
            Target::Main if own.has_address => return self.take_address(platform),
            Target::Main => return self.create_now(platform),
            _ => return false,
        };
        if let Some(dialog) = &mut self.dialog {
            dialog.go_to(at);
        }
        self.dialog_changed(platform);
        true
    }

    /// Takes the chosen row of the open list as the value that the list is for.
    fn take_row(&mut self, platform: &mut dyn Platform) -> bool {
        let Some(own) = self.create_mut() else {
            return false;
        };
        let Some(row) = own.list().and_then(List::chosen).cloned() else {
            return false;
        };
        let Some((value, _)) = own.open.take() else {
            return false;
        };
        match row {
            Row::Server(server) => {
                let at = own.servers.iter().position(|own| *own == *server);
                let at = at.unwrap_or(own.at);
                if at != own.at {
                    own.at = at;
                    own.owner = None;
                }
            }
            Row::User(_) => own.owner = None,
            Row::Owner(owner) => own.owner = Some(owner),
            Row::Again(server) => {
                let new = Box::new((server.site.clone(), own.wanted()));
                let at = Some((server.service, server.site));
                let then = Then::NewRepository(Some(new));
                self.ask_for_sign_in(at, super::Why::Asked, then);
                return true;
            }
            _ => {}
        }
        own.settle();
        if let Some(dialog) = &mut self.dialog {
            dialog.go_to(value);
        }
        if value == Target::At {
            self.read_owners_there(platform);
        }
        true
    }

    /// Closes the open list without taking anything from it; returns whether there was one.
    pub(super) fn fold_list(&mut self) -> bool {
        let Some((value, _)) = self.create_mut().and_then(|own| own.open.take()) else {
            return false;
        };
        if let Some(dialog) = &mut self.dialog {
            dialog.go_to(value);
        }
        true
    }

    /// Notes the address in the field as the server of the repository, and pushes there.
    fn take_address(&mut self, platform: &mut dyn Platform) -> bool {
        let Some(own) = self.create_mut() else {
            return false;
        };
        let Some(address) = address_in(&own.address.text()) else {
            let text = self.word(
                "Enter the address of the repository on the server, for example \
                 https://github.com/name/project.git",
                "Adresse des Repositorys auf dem Server eingeben, zum Beispiel \
                 https://github.com/name/projekt.git",
            );
            return self.create_failed(Target::Address, text);
        };
        self.close_dialog();
        self.add_server(address, platform);
        true
    }

    /// The main button: has the server make what the dialog says.
    fn create_now(&mut self, platform: &mut dyn Platform) -> bool {
        let Some(own) = self.create_mut() else {
            return false;
        };
        own.trouble = None;
        let new = own.wanted();
        let Some(server) = own.server().cloned() else {
            return false;
        };
        if new.name.is_empty() {
            let text = self.word("Enter a name.", "Namen eingeben.");
            return self.create_failed(Target::Name, text);
        }
        // Whoever does not want a public one after all comes to where that is changed.
        let seen = Target::Visible(new.visibility);
        let is_begun = self.create_project(server, new, platform);
        if let Some(dialog) = &mut self.dialog {
            dialog.go_to(if is_begun { Target::Main } else { seen });
        }
        true
    }

    /// Says in the open dialog what went wrong, beside the field `at`; returns whether it is
    /// open.
    pub(in crate::workspace) fn create_failed(&mut self, at: Target, text: String) -> bool {
        let Some(own) = self.create_mut() else {
            return false;
        };
        own.trouble = Some((at, text));
        if let Some(dialog) = &mut self.dialog {
            dialog.go_to(at);
        }
        true
    }

    /// Lays out the dialog.
    pub(super) fn lay_create(&self, own: &Create, form: &mut Form<'_>) {
        let pushes = self.pushes_new_branch();
        let (title, about) = if own.has_address {
            (
                self.word("Add Remote", "Remote hinzufügen"),
                (
                    "This repository has no remote yet.",
                    "Dieses Repository hat noch kein Remote.",
                ),
            )
        } else if pushes.is_some() {
            (
                self.word("New Repository", "Neues Repository"),
                (
                    "This repository has no remote yet. A new one is created on the server, \
                     and the branch is pushed to it.",
                    "Dieses Repository hat noch kein Remote. Auf dem Server wird ein neues \
                     erstellt und der Branch dorthin gepusht.",
                ),
            )
        } else {
            (
                self.word("New Repository", "Neues Repository"),
                (
                    "This repository has no remote yet. A new one is created on the server.",
                    "Dieses Repository hat noch kein Remote. Auf dem Server wird ein neues \
                     erstellt.",
                ),
            )
        };
        form.title(&title);
        form.about(&self.word(about.0, about.1));
        if own.has_address {
            self.lay_address(own, form);
        } else {
            self.lay_new(own, form);
        }
        if let Some((_, text)) = own.trouble.as_ref().filter(|(at, _)| *at == Target::Main) {
            form.note(text, Tone::Wrong, None);
        }
        let is_making = self.is_signing_in();
        let main = match (is_making, own.has_address, pushes.is_some()) {
            (true, ..) => ("Creating\u{2026}", "Wird erstellt \u{2026}"),
            (false, true, true) => ("Add and Push", "Hinzufügen und pushen"),
            (false, true, false) => ("Add", "Hinzufügen"),
            (false, false, true) => ("Create and Push", "Erstellen und pushen"),
            (false, false, false) => ("Create", "Erstellen"),
        };
        // Without an account the way to a new one leads over the sign-in.
        let link = if own.has_address {
            (
                "Create New Repository\u{2026}",
                "Neues Repository erstellen \u{2026}",
            )
        } else {
            (
                "Use Existing Address\u{2026}",
                "Vorhandene Adresse verwenden \u{2026}",
            )
        };
        let link = (Cow::Owned(self.word(link.0, link.1)), Target::Link);
        form.buttons(
            (!is_making).then_some(link),
            &[
                self.cancel_button(),
                Button {
                    target: Target::Main,
                    text: Cow::Owned(self.word(main.0, main.1)),
                    is_main: true,
                    is_enabled: !is_making,
                },
            ],
        );
    }

    /// The field for an address, and what is wrong with that.
    fn lay_address(&self, own: &Create, form: &mut Form<'_>) {
        let trouble = own.trouble_at(Target::Address);
        let project = self.word("project", "projekt");
        form.field(&Field {
            target: Target::Address,
            name: Cow::Owned(self.word("Address", "Adresse")),
            hint: Cow::Owned(format!("https://github.com/name/{project}.git")),
            input: &own.address,
            icon: None,
            is_secret: false,
            is_wrong: trouble.is_some(),
            button: None,
        });
        if let Some(text) = trouble {
            form.help(text, Tone::Wrong);
        }
    }

    /// What a new repository is to be: its server, its owner, its name and who can see it.
    fn lay_new(&self, own: &Create, form: &mut Form<'_>) {
        let Some(server) = own.server() else {
            return;
        };
        let owner = match server.service {
            Service::GitHub => self.word("Owner", "Besitzer"),
            Service::GitLab => "Namespace".to_owned(),
        };
        let belongs_to = own.owner.as_ref().map(|owner| &*owner.path);
        let belongs_to = belongs_to.unwrap_or_else(|| server.name()).to_owned();
        for (value, name, text, icon) in [
            (
                Target::At,
                "Server".to_owned(),
                shown(&server.site),
                Icon::Server,
            ),
            (Target::Owner, owner, belongs_to, Icon::People),
        ] {
            let list = own.open.as_ref().filter(|(open, _)| *open == value);
            let Some((_, list)) = list else {
                form.picker(&name, &text, Some(icon), value);
                continue;
            };
            form.field(&Field {
                target: Target::Find,
                name: Cow::Borrowed(&name),
                hint: Cow::Borrowed(&text),
                input: &list.find,
                icon: Some(Icon::Find),
                is_secret: false,
                is_wrong: false,
                button: None,
            });
            self.lay_list(list, &name, form);
        }
        let trouble = own.trouble_at(Target::Name);
        form.field(&Field {
            target: Target::Name,
            name: Cow::Owned(self.word("Name", "Name")),
            hint: Cow::Borrowed(""),
            input: &own.name,
            icon: None,
            is_secret: false,
            is_wrong: trouble.is_some(),
            button: None,
        });
        if let Some(text) = trouble {
            form.help(text, Tone::Wrong);
        }
        let all = own.visibilities();
        let words: Vec<(Cow<'_, str>, Target)> = { all.iter() }
            .map(|own| {
                let (english, german) = match own {
                    Visibility::Private => ("Private", "Privat"),
                    Visibility::Internal => ("Internal", "Intern"),
                    Visibility::Public => ("Public", "Öffentlich"),
                };
                let word = Cow::Owned(self.word(english, german));
                (word, Target::Visible(*own))
            })
            .collect();
        let chosen = all.iter().position(|one| *one == own.visibility);
        let name = self.word("Visibility", "Sichtbarkeit");
        form.words((&name, true), &words, chosen.unwrap_or(0));
        let (english, german) = match own.visibility {
            Visibility::Private => (
                "Only members and invited people have access.",
                "Nur Mitglieder und eingeladene Personen haben Zugriff.",
            ),
            Visibility::Internal => (
                "Everyone who is signed in to this server has access.",
                "Alle, die an diesem Server angemeldet sind, haben Zugriff.",
            ),
            Visibility::Public => (
                "The repository and all its commits are visible to everyone.",
                "Das Repository und alle Commits sind für alle sichtbar.",
            ),
        };
        let tone = if own.visibility == Visibility::Public {
            Tone::Careful
        } else {
            Tone::Plain
        };
        form.help(&self.word(english, german), tone);
    }
}

impl Create {
    /// What the dialog says that the repository is to be.
    fn wanted(&self) -> NewProject {
        NewProject {
            name: self.name.text().trim().to_owned(),
            owner: self.owner.clone(),
            visibility: self.visibility,
        }
    }

    /// What is wrong with the field `at`.
    fn trouble_at(&self, at: Target) -> Option<&str> {
        let own = self.trouble.as_ref().filter(|(target, _)| *target == at);
        own.map(|(_, text)| &**text)
    }
}
