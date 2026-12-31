//! The dialog for a clone: the repositories of the user at all servers where they are
//! signed in, found by a few letters of their names, or an address; and the folder that
//! the clone gets, before anything begins.
//!
//! The lists come from [`super::super::repository::accounts`], and the clone itself runs
//! in [`super::super::repository::branches`].

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use super::super::Workspace;
use super::super::input::Input;
use super::super::repository::accounts::{Note, Then, address_in, is_address, shown};
use super::form::{Button, Field, Form, Tone};
use super::list::{List, Row};
use super::{Dialog, Kind, Target, Why};
use crate::git::acts;
use crate::icons::Icon;
use crate::ui::Platform;

/// The state of the dialog.
#[derive(Debug, Default)]
pub(in crate::workspace) struct CloneDialog {
    /// The repositories, and what is typed: a part of a name, or an address.
    pub(super) list: List,
    /// The folder that the clone gets.
    folder: Input,
    /// The name of that folder that the chosen repository gave it.
    name: String,
    /// What is wrong, and beside which field.
    trouble: Option<(Target, String)>,
}

/// The path of `folder` as something in it begins with it.
fn as_start(folder: &Path) -> String {
    let mut text = folder.to_string_lossy().into_owned();
    if !text.is_empty() && !text.ends_with(['/', '\\']) {
        text.push(std::path::MAIN_SEPARATOR);
    }
    text
}

impl CloneDialog {
    pub(super) const fn field(&self, target: Target) -> Option<&Input> {
        match target {
            Target::Find => Some(&self.list.find),
            Target::Folder => Some(&self.folder),
            _ => None,
        }
    }

    pub(super) const fn field_mut(&mut self, target: Target) -> Option<&mut Input> {
        match target {
            Target::Find => Some(&mut self.list.find),
            Target::Folder => Some(&mut self.folder),
            _ => None,
        }
    }

    /// Notes that something was typed into the field `at`.
    pub(super) fn typed(&mut self, at: Target) {
        self.trouble = None;
        if at == Target::Find {
            self.list.start_again();
        }
    }

    /// Gives the folder the name of the chosen repository, unless the user typed another
    /// one.
    pub(super) fn follow_choice(&mut self) {
        let address = self.list.chosen().and_then(Row::address);
        let name = address.as_deref().and_then(acts::folder_of);
        let name = name.unwrap_or_default();
        if name == self.name {
            return;
        }
        let typed = self.folder.text();
        let start = typed.strip_suffix(&*self.name);
        if let Some(start) = start.filter(|own| own.is_empty() || own.ends_with(['/', '\\'])) {
            self.folder.set(&format!("{start}{name}"));
            self.name = name;
        }
    }

    /// Has the clone lie in the folder `parent`, under the name that stands there.
    fn move_to(&mut self, parent: &Path) {
        let typed = self.folder.text();
        let name = typed.rsplit(['/', '\\']).next().unwrap_or_default();
        self.folder.set(&format!("{}{name}", as_start(parent)));
        self.trouble = None;
    }
}

impl Workspace {
    /// Clone Repository: opens the dialog with `typed` in its field.
    pub(in crate::workspace) fn open_clone(
        &mut self,
        typed: &str,
        platform: &mut dyn Platform,
    ) -> bool {
        if !self.can_clone() {
            return false;
        }
        let mut own = CloneDialog {
            list: List::finding(typed),
            ..CloneDialog::default()
        };
        own.folder.set(&as_start(&self.folder_for_clones()));
        self.changes.look_at_clock(platform);
        self.open_dialog(Dialog::new(Kind::Clone(Box::new(own)), Target::Find));
        self.read_projects(platform);
        self.dialog_changed(platform);
        true
    }

    /// Where a clone goes unless the user says something else: beside the one before, or
    /// beside the folder of the window.
    fn folder_for_clones(&self) -> PathBuf {
        let last = self.editor.borrow().clones.clone();
        let beside = || Some(self.tree.as_ref()?.root.parent()?.to_path_buf());
        let folder = last.or_else(beside).or_else(std::env::home_dir);
        folder.unwrap_or_default()
    }

    /// The open dialog, if it is this one.
    fn clone_mut(&mut self) -> Option<&mut CloneDialog> {
        match &mut self.dialog.as_mut()?.kind {
            Kind::Clone(own) => Some(own),
            _ => None,
        }
    }

    /// The rows for what is `typed`: the repositories that fit it, by their servers, and
    /// what it stands for as an address.
    pub(super) fn rows_to_clone(&self, typed: &str) -> Vec<Row> {
        let typed = typed.trim();
        if is_address(typed) {
            return vec![Row::Typed(typed.to_owned())];
        }
        let note = |text: String| Row::Note {
            text,
            is_wrong: false,
        };
        let mut rows = Vec::new();
        for projects in self.projects() {
            let server = &projects.server;
            let mut own: Vec<Row> = { projects.fitting(typed).into_iter() }
                .map(|listed| Row::Project {
                    site: server.site.clone(),
                    listed,
                })
                .collect();
            let note_of = |own| self.row_of_note(own, server);
            own.extend(projects.note().map(note_of));
            if own.is_empty() && projects.is_searching() {
                own.push(self.row_of_note(Note::Loads, server));
            }
            if own.is_empty() {
                // A server with nothing for it takes no room from the others.
                if !typed.is_empty() {
                    continue;
                }
                own.push(note(self.word("No repositories", "Keine Repositorys")));
            }
            rows.push(Row::Heading {
                host: shown(&server.site),
                user: server.name().to_owned(),
            });
            rows.append(&mut own);
        }
        if let Some(address) = address_in(typed) {
            rows.push(Row::Typed(address));
        } else if rows.is_empty() && !typed.is_empty() {
            rows.push(note(self.word("No matches", "Keine Treffer")));
        }
        rows
    }

    /// Does what a press on `target` stands for.
    pub(super) fn press_in_clone(&mut self, target: Target, platform: &mut dyn Platform) -> bool {
        let Some(own) = self.clone_mut() else {
            return false;
        };
        match target {
            Target::Row(index) => {
                if !own.list.choose(index) {
                    return false;
                }
                own.trouble = None;
                own.follow_choice();
                // There is nothing to say of it before.
                if matches!(own.list.chosen(), Some(Row::Again(_))) {
                    return self.clone_now(platform);
                }
                if let Some(dialog) = &mut self.dialog {
                    dialog.go_to(Target::Find);
                }
                true
            }
            Target::Change => {
                let Some(chosen) = platform.choose_to_open() else {
                    return false;
                };
                self.follow_chosen(&chosen);
                // On macOS the dialog of the system can choose a file as well.
                let parent = if chosen.is_file() {
                    chosen.parent().map_or_default(Path::to_path_buf)
                } else {
                    chosen
                };
                if let Some(own) = self.clone_mut() {
                    own.move_to(&parent);
                }
                true
            }
            Target::Link => {
                let typed = own.list.find.text();
                self.ask_for_new_sign_in(Then::ChooseClone(typed))
            }
            Target::Main => self.clone_now(platform),
            _ => false,
        }
    }

    /// The main button: clones what is chosen into the folder in the field.
    fn clone_now(&mut self, platform: &mut dyn Platform) -> bool {
        let Some(own) = self.clone_mut() else {
            return false;
        };
        let row = own.list.chosen().cloned();
        if let Some(Row::Again(server)) = row {
            let typed = own.list.find.text();
            let at = Some((server.service, server.site));
            self.ask_for_sign_in(at, Why::Asked, Then::ChooseClone(typed));
            return true;
        }
        let address = row.as_ref().and_then(Row::address);
        let address = address.filter(|address| acts::folder_of(address).is_some());
        let folder = PathBuf::from(own.folder.text().trim());
        let is_whole = folder.is_absolute() && folder.file_name().is_some();
        let (at, english, german) = match address {
            None => (
                Target::Find,
                "Choose a repository, or enter an address such as \
                 https://github.com/name/project.git.",
                "Repository auswählen oder eine Adresse wie \
                 https://github.com/name/projekt.git eingeben.",
            ),
            Some(_) if !is_whole => (
                Target::Folder,
                "Enter the full path of a new folder.",
                "Vollständigen Pfad eines neuen Ordners eingeben.",
            ),
            Some(_) if folder.exists() => (
                Target::Folder,
                "A file or folder with this name already exists.",
                "Eine Datei oder ein Ordner mit diesem Namen ist bereits vorhanden.",
            ),
            Some(address) => {
                self.close_dialog();
                if let Some(parent) = folder.parent() {
                    self.editor.borrow_mut().cloned_into(parent);
                }
                self.clone_into(address, folder, platform);
                return true;
            }
        };
        let text = self.word(english, german);
        if let Some(own) = self.clone_mut() {
            own.trouble = Some((at, text));
        }
        if let Some(dialog) = &mut self.dialog {
            dialog.go_to(at);
        }
        true
    }

    /// Lays out the dialog.
    pub(super) fn lay_clone(&self, own: &CloneDialog, form: &mut Form<'_>) {
        form.title(&self.word("Clone Repository", "Repository klonen"));
        let has_servers = !self.projects().is_empty();
        if !has_servers {
            form.about(&self.word(
                "After you sign in to GitHub or GitLab, your own repositories are listed here.",
                "Nach der Anmeldung bei GitHub oder GitLab sind hier die eigenen Repositorys \
                 aufgelistet.",
            ));
        }
        let trouble = |at: Target| {
            let own = own.trouble.as_ref().filter(|(target, _)| *target == at);
            own.map(|(_, text)| &**text)
        };
        let (name, hint) = if has_servers {
            let hint = self.word("Name or address", "Name oder Adresse");
            (String::new(), hint)
        } else {
            let project = self.word("project", "projekt");
            let hint = format!("https://github.com/name/{project}.git");
            (self.word("Address", "Adresse"), hint)
        };
        form.field(&Field {
            target: Target::Find,
            name: Cow::Owned(name),
            hint: Cow::Owned(hint),
            input: &own.list.find,
            icon: has_servers.then_some(Icon::Find),
            is_secret: false,
            is_wrong: trouble(Target::Find).is_some(),
            button: None,
        });
        if let Some(text) = trouble(Target::Find) {
            form.help(text, Tone::Wrong);
        }
        if has_servers {
            let name = self.word("Repositories", "Repositorys");
            self.lay_list(&own.list, &name, form);
        }
        form.field(&Field {
            target: Target::Folder,
            name: Cow::Owned(self.word("Folder", "Ordner")),
            hint: Cow::Borrowed(""),
            input: &own.folder,
            icon: None,
            is_secret: false,
            is_wrong: trouble(Target::Folder).is_some(),
            button: Some((
                Cow::Owned(self.word("Change\u{2026}", "Ändern \u{2026}")),
                Target::Change,
            )),
        });
        if let Some(text) = trouble(Target::Folder) {
            form.help(text, Tone::Wrong);
        }
        let link = if has_servers {
            self.word(
                "Add Another Account\u{2026}",
                "Weiteres Konto hinzufügen \u{2026}",
            )
        } else {
            self.word(
                "Sign In to GitHub or GitLab\u{2026}",
                "Bei GitHub oder GitLab anmelden \u{2026}",
            )
        };
        form.buttons(
            Some((Cow::Owned(link), Target::Link)),
            &[
                self.cancel_button(),
                Button {
                    target: Target::Main,
                    text: Cow::Owned(self.word("Clone", "Klonen")),
                    is_main: true,
                    is_enabled: true,
                },
            ],
        );
    }
}
