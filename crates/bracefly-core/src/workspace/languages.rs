//! The languages that the user adds: a file for each in the folder `languages`
//! beside the settings file ([`super::own_files`]).

use super::Workspace;
use super::own_files::{Described, OwnFiles};
use crate::lang::{self, Language, added};
use crate::toml::{self, Problem};
use crate::ui::Platform;

impl Described for Language {
    const FOLDER: &'static str = "languages";

    fn read(id: &str, text: &str) -> Result<(Option<Self>, Vec<Problem>), toml::Error> {
        let (definition, problems) = added::read(id, text)?;
        Ok((added::add(definition), problems))
    }
}

/// Has the languages of `files` count, and no others of the user.
pub(super) fn offer(files: &OwnFiles<Language>) {
    added::offer(&files.items());
}

impl Workspace {
    /// Has the texts of the window follow the languages, when those changed
    /// since the last time; returns whether they did.
    pub(super) fn follow_languages(&mut self) -> bool {
        let revision = self.editor.borrow().settings.languages_revision();
        if std::mem::replace(&mut self.languages_seen, revision) == revision {
            return false;
        }
        for tab in self.tabs.iter() {
            tab.doc_mut().view.follow_languages();
        }
        true
    }

    /// Add a Language: a new file that describes one, with everything that it
    /// can say, as a tab. Returns whether the window changed.
    pub(super) fn add_language(&mut self, platform: &mut dyn Platform) -> bool {
        let folder = self.editor.borrow().settings.languages_folder();
        let text = lang::added::new_file(self.language);
        self.add_own_file(folder, "my-language", &text, platform)
    }
}

#[cfg(test)]
mod tests;
