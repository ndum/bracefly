//! Newer versions of the editor in its windows. Some seconds after the start and once a
//! day after that a thread asks for the newest release. By the setting `updates` a newer
//! one is fetched and lies ready, or the status bar only tells of it. It takes the place
//! of the program when the editor has ended, or at once when the user wants it, and then
//! the editor starts again with everything that was open.
//!
//! [`crate::updates`] says what counts as a release of the project. Only a build for a
//! release knows where to ask.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::Workspace;
use super::editor::Editor;
use super::slot::Slot;
use crate::ui::{Event, Language, Platform};
use crate::updates::{Fault, Release, Source, Update, Verifier, Version};
use crate::web::Asker;

/// How long the start is left alone, and how long an answer counts.
const PAUSE: Duration = if cfg!(test) {
    Duration::ZERO
} else {
    Duration::from_secs(5)
};
const DAY: Duration = Duration::from_hours(24);
/// The folder for what was fetched, beside the session.
const FOLDER: &str = "update";

/// What is known of a newer version.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum State {
    /// Nobody asked yet.
    #[default]
    Unknown,
    /// There is none.
    Newest,
    /// One is there, and nobody fetched it.
    Newer(Release),
    /// One lies in this file, from which it can be put in place.
    Ready(Release, PathBuf),
    /// Nobody could say.
    Failed(Fault),
}

/// What the windows share of it.
#[derive(Debug, Default)]
pub(super) struct Updates {
    state: State,
    /// What a thread finds out.
    look: Option<Slot<State>>,
    /// When it began the last time.
    looked: Option<Instant>,
    /// Whether the editor ends for the new version, which starts then.
    pub(super) starts_again: bool,
    /// Whether the system ends the editor, which is no time for anything new.
    pub(super) system_ends: bool,
    /// What says whether the project signed something, from the platform.
    verifier: Option<Verifier>,
}

/// What a look for a newer version needs.
struct Look {
    source: Source,
    /// Where what is fetched goes, and whether anything is to be.
    folder: Option<PathBuf>,
    fetches: bool,
    ask: Asker,
    verify: Verifier,
}

impl Look {
    /// What there is, for a thread.
    fn found(&self) -> State {
        self.release().unwrap_or_else(State::Failed)
    }

    fn release(&self) -> Result<State, Fault> {
        let Self {
            source,
            folder,
            fetches,
            ask,
            verify,
        } = self;
        let release = source.newer(Version::own(), ask, *verify)?;
        if let Some(folder) = folder {
            let kept = release.as_ref().map(|release| release.file.as_str());
            tidy(folder, kept);
        }
        let Some(release) = release else {
            return Ok(State::Newest);
        };
        let Some(folder) = folder.as_ref().filter(|_| *fetches) else {
            return Ok(State::Newer(release));
        };
        let place = folder.join(&release.file);
        // It can lie there since the last time.
        let known = std::fs::read(&place).unwrap_or_default();
        if !source.is_of(&release, &known, *verify) {
            let data = source.fetched(&release, ask, *verify)?;
            keep(&place, &data).map_err(|error| Fault::NotKept(error.into()))?;
        }
        Ok(State::Ready(release, place))
    }
}

/// Writes `data` to `place`. Half of it, after a loss of power, has no signature that fits.
fn keep(place: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = place.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(place, data)
}

/// Takes away the files of older releases in `folder`, all but `kept`.
fn tidy(folder: &Path, kept: Option<&str>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
        if is_file && kept.is_none_or(|kept| entry.file_name() != kept) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

impl Editor {
    /// What takes the place of the program now that it has ended: the version that lies
    /// ready, if the settings or the user want it. It is looked at once more, because it
    /// can lie there for days.
    #[must_use]
    pub(super) fn newer_version(&self) -> Option<Update> {
        let updates = &self.updates;
        let is_wanted = updates.starts_again || self.settings.in_force().installs_updates();
        let State::Ready(release, file) = &updates.state else {
            return None;
        };
        if updates.system_ends || !is_wanted {
            return None;
        }
        let source = Source::of(&self.build)?;
        let verifier = updates.verifier?;
        Update::of(file, updates.starts_again, |data| {
            source.is_of(release, data, verifier)
        })
    }

    /// Whether this build knows where newer ones are.
    pub(super) fn has_updates(&self) -> bool {
        Source::of(&self.build).is_some()
    }

    /// Whether a newer version lies ready.
    pub(super) const fn has_ready_update(&self) -> bool {
        matches!(self.updates.state, State::Ready(..))
    }

    /// What the status bar says of a newer version; `None` without one.
    pub(super) fn update_note(&self, language: Language) -> Option<String> {
        match &self.updates.state {
            State::Newer(release) => {
                let word = language.pick("available", "verfügbar");
                Some(format!("Update {} {word}", release.version))
            }
            State::Ready(release, _) => {
                let word = language.pick("ready", "bereit");
                Some(format!("Update {} {word}", release.version))
            }
            _ => None,
        }
    }

    /// What the page About says of updates; `None` in a build of one's own.
    pub(super) fn update_text(&self, language: Language) -> Option<String> {
        if !self.has_updates() {
            return None;
        }
        let pick = |english, german| language.pick(english, german).into_owned();
        if self.updates.look.is_some() {
            return Some(pick("Checking…", "Wird gesucht …"));
        }
        Some(match &self.updates.state {
            State::Unknown if !self.settings.in_force().looks_for_updates() => pick("Off", "Aus"),
            State::Unknown => pick("Not checked yet", "Noch nicht gesucht"),
            State::Newest => pick("Up to date", "Auf dem neuesten Stand"),
            State::Newer(release) => {
                let word = pick("available", "verfügbar");
                format!("Version {} {word}", release.version)
            }
            State::Ready(release, _) => {
                let word = pick("ready to install", "bereit zur Installation");
                format!("Version {} {word}", release.version)
            }
            State::Failed(fault) => fault.message(language),
        })
    }
}

impl Workspace {
    /// Takes what a look for a newer version found, and begins one when it is time; runs
    /// after every event. Returns whether the window changed.
    pub(super) fn follow_updates(&self, platform: &mut dyn Platform) -> bool {
        let found = {
            let mut editor = self.editor.borrow_mut();
            let updates = &mut editor.updates;
            let found = updates.look.as_ref().and_then(Slot::take);
            if let Some(state) = &found {
                (updates.state, updates.look) = (state.clone(), None);
            }
            found.is_some()
        };
        if found {
            self.tell_of_updates(platform);
        }
        let (is_due, pause) = {
            let editor = self.editor.borrow();
            let looked = editor.updates.looked;
            let is_old = looked.is_none_or(|looked| looked.elapsed() > DAY);
            let is_due = is_old && editor.settings.in_force().looks_for_updates();
            (is_due, looked.map_or(PAUSE, |_| Duration::ZERO))
        };
        found | (is_due && self.look_for_updates(false, pause, platform))
    }

    /// Has a thread look for a newer version after `pause`, and fetch one that is there if
    /// the settings say so or it is `wanted`. Returns whether it does.
    fn look_for_updates(&self, wanted: bool, pause: Duration, platform: &mut dyn Platform) -> bool {
        let mut editor = self.editor.borrow_mut();
        let source = Source::of(&editor.build);
        let (Some(source), None) = (source, &editor.updates.look) else {
            return false;
        };
        let can_be_updated = platform.can_be_updated();
        let folder = editor.session().and_then(Path::parent);
        let is_wanted = wanted || editor.settings.in_force().installs_updates();
        let look = Look {
            source,
            // Where nothing is to be fetched nothing is tidied up either.
            folder: { folder.map(|folder| folder.join(FOLDER)) }.filter(|_| can_be_updated),
            fetches: is_wanted && can_be_updated,
            ask: platform.asker(),
            verify: platform.verifier(),
        };
        let updates = &mut editor.updates;
        (updates.looked, updates.verifier) = (Some(Instant::now()), Some(look.verify));
        updates.look = Some(Slot::of(Event::Updates, platform, move || {
            std::thread::sleep(pause);
            look.found()
        }));
        drop(editor);
        self.tell_of_updates(platform);
        true
    }

    /// Has every window draw what is known of a newer version now.
    fn tell_of_updates(&self, platform: &mut dyn Platform) {
        let windows = &self.editor.borrow().windows;
        let others = windows.iter().filter(|(id, _)| *id != self.id);
        for (window, _) in others {
            platform.post_to_window(*window, Event::Updates);
        }
    }

    /// Check for Updates: the section About shows what comes of it.
    pub(super) fn check_for_updates(&mut self, platform: &mut dyn Platform) -> bool {
        self.look_for_updates(false, Duration::ZERO, platform);
        self.open_about(platform)
    }

    /// Restart and Update, or a press on the note in the status bar: the editor ends as
    /// with Quit, and the new version starts. One that is only told of is fetched first,
    /// and where the editor cannot put it in place its page opens.
    pub(super) fn install_update(&mut self, platform: &mut dyn Platform) -> bool {
        let state = self.editor.borrow().updates.state.clone();
        match state {
            State::Ready(..) => {
                self.editor.borrow_mut().updates.starts_again = true;
                self.quit(platform)
            }
            State::Newer(_) if platform.can_be_updated() => {
                self.look_for_updates(true, Duration::ZERO, platform);
                self.open_about(platform)
            }
            State::Newer(_) => {
                let source = Source::of(&self.editor.borrow().build);
                if let Some(source) = source {
                    self.open_page(&source.page(), platform);
                }
                false
            }
            _ => self.check_for_updates(platform),
        }
    }
}

#[cfg(test)]
pub(super) mod tests;
