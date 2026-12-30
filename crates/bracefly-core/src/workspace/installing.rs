//! What the editor needs for something and does not find: it says so, and with
//! the user's word puts the command that installs it into a terminal, where it
//! runs once they press Enter, or it names the page where it is. It installs and
//! downloads nothing.

use std::path::PathBuf;

use super::Workspace;
use crate::frame::Viewport;
use crate::programs::sources::Source;
use crate::programs::{Environment, command};
use crate::ui::Platform;

/// Something that is not there, and how one gets it.
#[derive(Debug, Default)]
pub(super) struct Absent {
    /// The sentence that says what is missing.
    pub(super) told: String,
    /// How one gets it.
    pub(super) source: Source,
}

impl Workspace {
    /// What tells which programs there are, with those that the settings name.
    /// It can take a moment, so it is for a thread.
    pub(super) fn environment(
        &self,
        platform: &dyn Platform,
    ) -> impl FnOnce() -> Environment + Send + 'static {
        let named = self.settings().programs().to_vec();
        let environment = platform.environment();
        move || environment().with(named)
    }

    /// Tells what `absent` says, and offers what brings it. The terminal begins
    /// in `folder`.
    pub(super) fn offer_absent(
        &mut self,
        absent: Absent,
        folder: PathBuf,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) {
        let Absent {
            told,
            source:
                Source {
                    install,
                    page,
                    place,
                },
        } = absent;
        let pick = |english: &str, german: &str| self.language.pick(english, german).into_owned();
        if let Some(words) = install {
            let line = command::shown(&words);
            let question = pick(
                &format!(
                    "{told}\n\
                     \n\
                     Installation command:\n\
                     {line}\n\
                     \n\
                     In the terminal, press Enter to run it."
                ),
                &format!(
                    "{told}\n\
                     \n\
                     Installationsbefehl:\n\
                     {line}\n\
                     \n\
                     Im Terminal wird er mit Enter ausgeführt."
                ),
            );
            let action = pick("Insert into Terminal", "In Terminal einfügen");
            let cancel = pick("Cancel", "Abbrechen");
            if platform.confirm(&question, &action, &cancel) {
                // What is only unpacked needs the folder. Whether it could be
                // made shows in the terminal.
                if let Some(place) = place {
                    let _ = std::fs::create_dir_all(place);
                }
                self.type_in_terminal(&words, folder, viewport, platform);
            }
        } else if let Some(page) = page {
            let there = pick(
                &format!(
                    "{told}\n\
                     \n\
                     Download:\n\
                     {page}"
                ),
                &format!(
                    "{told}\n\
                     \n\
                     Download:\n\
                     {page}"
                ),
            );
            let into = place.map(|place| {
                let place = place.display();
                pick(
                    &format!(
                        "\n\
                         \n\
                         Extract it to this folder:\n\
                         {place}"
                    ),
                    &format!(
                        "\n\
                         \n\
                         In diesen Ordner entpacken:\n\
                         {place}"
                    ),
                )
            });
            platform.show_info(&format!("{there}{}", into.unwrap_or_default()));
        } else {
            platform.show_error(&told);
        }
    }

    /// What to say when the settings name `program` for `name`, and it is not
    /// there.
    pub(super) fn named_lacks(&self, name: &str, program: &str) -> String {
        let english = format!("The program specified for {name} in the settings was not found:");
        let german = format!(
            "Das in den Einstellungen für {name} angegebene Programm wurde nicht gefunden:"
        );
        let told = self.language.pick(&english, &german);
        format!("{told}\n\n{program}")
    }
}
