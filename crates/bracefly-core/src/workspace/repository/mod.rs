//! The repository of a window: that in which its folder lies or, where that lies in
//! none, the one of the active file. The window knows what became of its files since
//! the last commit, which the tree shows by the colours of their names, and its
//! branch, which stands in the status bar.
//!
//! It looks at the repository on a thread, whenever something changed in the folder or
//! in the state that Git keeps, and rests after each look for a multiple of what that
//! took, so that a large repository does not keep the processor busy.

pub(super) mod accounts;
pub(super) mod acting;
mod base;
pub(super) mod branches;
mod server;

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

pub(super) use accounts::{Server, Servers};
pub(super) use acting::Acting;
pub(super) use base::Base;

use super::overlay::{beside_icon, icon_in};
use super::slot::Slot;
use super::{Keys, Workspace, label};
use crate::frame::{Layer, Rect, Viewport};
use crate::git::look::{self, Known, Look};
use crate::git::status::{Kind, Status};
use crate::git::{Failure, Git, Repository, State};
use crate::icons::Icon;
use crate::spelling::composed;
use crate::theme::Palette;
use crate::ui::{Event, Language, MouseAction, Platform};
use crate::watch::{Scope, Watch};

/// The least pause between two looks, that of a window that nobody works in, and how
/// many times as long as the last look a pause is.
const PAUSE: Duration = Duration::from_millis(250);
const LONG_PAUSE: Duration = Duration::from_secs(2);
const TIMES: u32 = 4;

/// What a window knows of its repository.
#[derive(Debug, Default)]
pub(super) struct Versions {
    /// The folders around one of which it lies, the first one before the others.
    places: Vec<PathBuf>,
    /// The last look, or why there is nothing to know.
    look: Option<Result<Rc<Look>, Failure>>,
    /// What became of the files that differ from the last commit, by their paths.
    kinds: HashMap<PathBuf, Kind>,
    /// The look that goes on, with how long it takes.
    looking: Option<Slot<(Result<Look, Failure>, Duration)>>,
    /// Whether the settings had the window follow it at the last event.
    is_on: bool,
    /// Whether something changed since the last one began, and from when on there can
    /// be another one.
    is_stale: bool,
    rests: Option<Instant>,
}

impl Versions {
    /// The last look at the repository.
    pub(super) fn look(&self) -> Option<&Rc<Look>> {
        self.look.as_ref()?.as_ref().ok()
    }

    /// Why there is nothing to know of it.
    pub(super) fn failure(&self) -> Option<&Failure> {
        self.look.as_ref()?.as_ref().err()
    }

    /// How its files stand.
    pub(super) fn status(&self) -> Option<&Status> {
        self.look().map(|look| &look.status)
    }

    /// What became of the file at `path` since the last commit.
    pub(super) fn kind_of(&self, path: &Path) -> Option<Kind> {
        if self.kinds.is_empty() {
            return None;
        }
        self.kinds.get(&*in_one_spelling(path)).copied()
    }

    /// Lets the pause after the last look be over.
    #[cfg(test)]
    pub(super) const fn has_rested(&mut self) {
        self.rests = None;
    }

    /// The files of the folder are not as they were, and the state of the repository is
    /// looked at again.
    pub(super) const fn note_change(&mut self) {
        self.is_stale = true;
    }

    /// Whether nothing changed since the last look, and none goes on.
    #[cfg(test)]
    pub(super) const fn is_settled(&self) -> bool {
        !self.is_stale && self.looking.is_none()
    }

    /// Whether the repository around `places` is the one that is known already.
    fn has(&self, places: &[PathBuf]) -> bool {
        let same_first = self.places.first() == places.first();
        let root = self.look().map(|look| &look.known.repository.root);
        let is_around = |place: &PathBuf| root.is_some_and(|root| place.starts_with(root));
        self.places == places || (same_first && places.first().is_some_and(is_around))
    }

    /// Takes what the look found that went on; returns whether anything is another
    /// thing than before.
    fn take(&mut self, now: Instant, is_active: bool) -> bool {
        let Some((found, took)) = self.looking.as_ref().and_then(Slot::take) else {
            return false;
        };
        self.looking = None;
        let least = if is_active { PAUSE } else { LONG_PAUSE };
        self.rests = Some(now + least.max(took * TIMES));
        let has_changed = match (&self.look, &found) {
            (Some(Ok(before)), Ok(found)) => {
                before.status != found.status || before.known.repository != found.known.repository
            }
            (Some(Err(before)), Err(found)) => before != found,
            _ => true,
        };
        self.look = Some(found.map(Rc::new));
        if has_changed {
            self.kinds = self.look().map_or_default(|look| kinds_of(look));
        }
        has_changed
    }
}

/// `path` as Git has it and the disk may have it otherwise.
fn in_one_spelling(path: &Path) -> Cow<'_, Path> {
    match path.to_str().map(composed) {
        Some(Cow::Owned(path)) => Cow::Owned(path.into()),
        _ => Cow::Borrowed(path),
    }
}

/// What became of each file that differs from the last commit.
fn kinds_of(look: &Look) -> HashMap<PathBuf, Kind> {
    let changes = look.status.changes.iter();
    let kinds = changes.filter(|change| change.kind != Kind::Deleted);
    let repository = &look.known.repository;
    kinds
        .map(|change| {
            let path = repository.file(&change.path);
            (in_one_spelling(&path).into_owned(), change.kind)
        })
        .collect()
}

/// The letter for what became of a file.
const fn letter_of(kind: Kind) -> &'static str {
    match kind {
        Kind::Conflicted => "!",
        Kind::Modified => "M",
        Kind::New => "N",
        Kind::Deleted => "D",
        Kind::Renamed => "R",
    }
}

/// Draws the row `row` of the file `path`, of which `kind` became, or of a repository
/// inside this one: from `left` on its icon, its name and its folder, and at the end the
/// letter for what became of it.
pub(super) fn draw_changed_file(
    (path, kind, is_module): (&str, Kind, bool),
    left: f32,
    row: &Rect,
    viewport: &Viewport,
    layer: &mut Layer,
) {
    let (palette, chrome, font) = (viewport.palette(), viewport.chrome, &viewport.interface);
    let baseline = label::baseline_in(font, row.y, row.height);
    let mut write = |text: &str, x: f32, right: f32, color| {
        let text = label::fitted(font, text, ((right - x) / font.cell_width).max(0.0));
        label::put(&mut layer.glyphs, font, &text, x, baseline, color, f32::MAX)
    };
    let letter = letter_of(kind);
    let end = row.x + row.width - chrome.inset;
    let end = (end - label::width(font, letter) * font.cell_width).round();
    write(letter, end, f32::MAX, color_of(kind, palette));
    let path = path.trim_end_matches('/');
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    let color = if kind == Kind::Deleted {
        palette.dim
    } else {
        palette.name
    };
    let limit = end - chrome.inset;
    let x = write(name, left + beside_icon(viewport), limit, color) + chrome.inset;
    // A folder of which only a letter would show says nothing.
    if !folder.is_empty() && limit - x >= 3.0 * font.cell_width {
        write(folder, x, limit, palette.dim);
    }
    let icon = if is_module {
        Icon::Folder
    } else {
        Icon::of_file(name)
    };
    let place = Rect {
        x: left,
        width: chrome.icon,
        ..*row
    };
    layer.icons.push(icon_in(&place, icon, chrome.icon, color));
}

/// The colour of a name of which `kind` became.
pub(super) const fn color_of(kind: Kind, palette: &Palette) -> crate::frame::Color {
    match kind {
        Kind::Conflicted => palette.failed,
        Kind::New => palette.added,
        Kind::Modified | Kind::Deleted | Kind::Renamed => palette.modified,
    }
}

/// The version of `git` from which it knows the option that `text` complains about.
fn version_for(text: &str) -> Option<&'static str> {
    let options = [("show-scope", "2.26"), ("no-write-fetch-head", "2.29")];
    let mut options = options.into_iter();
    let option = options.find(|(option, _)| text.contains(option));
    option.map(|(_, version)| version)
}

/// What to say of `failure`.
pub(super) fn told(failure: &Failure, language: Language) -> String {
    let (english, german) = match failure {
        Failure::Missing(_) => (
            "Git was not found. It is not installed or not in PATH.",
            "Git wurde nicht gefunden. Es ist nicht installiert oder nicht im PATH.",
        ),
        Failure::Named(program) => {
            let told = language.pick(
                "The Git program specified in the settings was not found:",
                "Das in den Einstellungen angegebene Git-Programm wurde nicht gefunden:",
            );
            return format!("{told}\n\n{program}");
        }
        Failure::Elsewhere => (
            "The Git repository in this folder is damaged or has an unsupported layout.",
            "Das Git-Repository in diesem Ordner ist beschädigt oder hat einen nicht \
             unterstützten Aufbau.",
        ),
        Failure::Distrusted(..) => (
            "The configuration of this repository can make Git run programs or contact other \
             servers. The repository is only read once this is allowed.",
            "Die Konfiguration dieses Repositorys kann Git veranlassen, Programme auszuführen \
             oder andere Server zu kontaktieren. Das Repository wird erst nach Zustimmung \
             gelesen.",
        ),
        Failure::NotStarted(error) => {
            let failed = language.pick(
                "Git could not be started:",
                "Git konnte nicht gestartet werden:",
            );
            return error.after(&failed, language);
        }
        Failure::Late => (
            "Git did not respond in time.",
            "Zeitüberschreitung bei Git.",
        ),
        Failure::TooMuch => (
            "The output of Git is too large to be read.",
            "Die Ausgabe von Git ist zu groß, um gelesen zu werden.",
        ),
        Failure::Changing => (
            "The settings of the repository changed while Git was reading them.",
            "Die Einstellungen des Repositorys haben sich geändert, während Git sie gelesen hat.",
        ),
        Failure::Stopped => ("Cancelled.", "Abgebrochen."),
        Failure::Said(_, text) if let Some(version) = version_for(text) => {
            let english = format!("Git {version} or later is required.");
            let german = format!("Git {version} oder neuer ist erforderlich.");
            return language.pick(&english, &german).into_owned();
        }
        Failure::Said(code, text) if text.trim().is_empty() => {
            let english = format!("Git ended with exit code {code} and without a message.");
            let german = format!("Git wurde mit dem Exitcode {code} und ohne Meldung beendet.");
            return language.pick(&english, &german).into_owned();
        }
        Failure::Said(_, text) => return text.clone(),
    };
    language.pick(english, german).into_owned()
}

impl Workspace {
    /// The folders around which the repository of the window lies.
    fn places_of_repository(&self) -> Vec<PathBuf> {
        let folder = self.tree.as_ref().map(|tree| tree.root.clone());
        let file = self.shown_path();
        let file = file.and_then(|file| file.parent().map(Path::to_path_buf));
        let mut places: Vec<PathBuf> = folder.into_iter().chain(file).collect();
        places.dedup();
        places
    }

    /// Something changed in the state of the repository.
    pub(super) const fn repository_changed(&mut self) {
        self.versions.is_stale = true;
    }

    /// After an event: takes what the last look at the repository found, and begins
    /// another one when something can be otherwise by now. Returns whether the window
    /// changed.
    pub(super) fn follow_repository(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let now = Instant::now();
        let mut changed = self.follow_acting(viewport, platform);
        changed |= self.follow_branches(viewport, platform);
        changed |= self.follow_servers(viewport, platform);
        changed |= self.versions.take(now, self.has_focus);
        let places = self.places_of_repository();
        let is_on = self.uses_git();
        if self.versions.is_on != is_on {
            // Nothing of before counts, nor what a look says that still goes on.
            self.versions = Versions {
                is_on,
                is_stale: is_on,
                ..Versions::default()
            };
            // The files come back in the place of the view.
            self.changes.is_open &= is_on;
            if !is_on && self.keys == Keys::Changes {
                self.keys = Keys::Text;
            }
            changed |= !is_on;
        }
        if !self.versions.has(&places) {
            // Another folder is waited for by nobody.
            self.versions.rests = None;
            self.versions.is_stale = true;
        }
        self.versions.places = places;
        self.versions.is_stale |= matches!(event, Event::FilesChanged | Event::Focus(true));
        // A missing Git can be there by now, installed in the terminal below.
        let is_press = matches!(
            event,
            Event::Mouse {
                action: MouseAction::Press { .. },
                ..
            }
        );
        let is_missing = matches!(self.versions.failure(), Some(Failure::Missing(_)));
        self.versions.is_stale |= is_press && is_missing;
        let is_due = self.versions.rests.is_none_or(|until| until <= now);
        if self.versions.is_stale && self.versions.looking.is_none() && is_due {
            self.versions.is_stale = false;
            changed |= self.begin_look(platform);
        }
        changed | self.follow_bases(platform) | self.follow_log(viewport, platform)
    }

    /// Looks at the repository on a thread, where there is one; returns whether the
    /// window changed.
    fn begin_look(&mut self, platform: &mut dyn Platform) -> bool {
        let mut places = self.versions.places.iter().filter(|_| self.uses_git());
        let around = |place: &PathBuf| {
            // A folder can have become a link to another computer.
            { !self.leads_away(place) }.then(|| Repository::around(place))?
        };
        let Some(repository) = places.find_map(around) else {
            self.versions.kinds.clear();
            return self.versions.look.take().is_some();
        };
        let before = self.known_repository();
        let agreed = self.editor.borrow().approved.clone();
        let git = self.git(platform);
        self.versions.looking = Some(Slot::of(Event::Repository, platform, move || {
            let begun = Instant::now();
            let found = look::look(&repository, before, &agreed, git);
            (found, begun.elapsed())
        }));
        false
    }

    /// Whether the repository is not read before the user agrees.
    pub(super) fn needs_trust(&self) -> bool {
        matches!(self.versions.failure(), Some(Failure::Distrusted(..)))
    }

    /// Asks whether the repository may be read that can have `git` run something then.
    /// Returns whether the window changed.
    pub(super) fn ask_for_trust(&mut self, platform: &mut dyn Platform) -> bool {
        let Some(Failure::Distrusted(root, programs)) = self.versions.failure().cloned() else {
            return false;
        };
        if self.agrees(&root, &programs, platform) {
            self.versions.is_stale = true;
            self.versions.rests = None;
        }
        true
    }

    /// Whether the window shows its repository and works with it.
    pub(super) fn uses_git(&self) -> bool {
        self.settings().uses_git()
    }

    /// What is known of the repository of the window.
    pub(super) fn known_repository(&self) -> Option<Known> {
        self.versions.look().map(|look| look.known.clone())
    }

    /// What finds the user's `git`, for a thread.
    pub(super) fn git(
        &self,
        platform: &dyn Platform,
    ) -> impl FnOnce() -> Result<Git, Failure> + Send + 'static {
        let environment = self.environment(platform);
        let starter = platform.starter();
        move || Git::of(&environment(), starter)
    }

    /// How long it takes from `now` until another look at the repository.
    pub(super) fn repository_wait(&self, now: Instant) -> Option<Duration> {
        let waits = self.versions.is_stale && self.versions.looking.is_none();
        let rests = self.versions.rests.filter(|_| waits);
        let rests = rests.map(|rests| rests.saturating_duration_since(now));
        let waits = [rests, self.acting_wait(), self.requests_wait(now)];
        waits.into_iter().flatten().min()
    }

    /// The folders in which Git keeps the state of the repository.
    pub(super) fn repository_watches(&self) -> Vec<Watch> {
        let Some(look) = self.versions.look() else {
            return Vec::new();
        };
        let repository = &look.known.repository;
        let mut folders = vec![&repository.folder];
        if repository.common != repository.folder {
            folders.push(&repository.common);
        }
        let watch =
            |folder: &PathBuf| Watch::new(folder.clone(), Scope::Repository).by(&self.followed);
        folders.into_iter().map(watch).collect()
    }

    /// What the status bar says of the repository: the branch, or the commit where there
    /// is none, how many commits only this side has and how many only the server, and
    /// what goes on.
    pub(super) fn branch_text(&self) -> Option<String> {
        let text = self.cloning_text().or_else(|| self.signing_text());
        if text.is_some() {
            return text;
        }
        if let Some(Failure::Distrusted(..)) = self.versions.failure() {
            let text = self
                .language
                .pick("Git: permission required", "Git: Zustimmung erforderlich");
            return Some(text.into_owned());
        }
        let status = self.versions.status()?;
        let mut text = match (&status.branch, &status.commit) {
            (Some(branch), _) => branch.clone(),
            (None, commit) => commit.as_ref()?.get(..7)?.to_owned(),
        };
        if let Some((ahead, behind)) = status.upstream.as_ref().and_then(|own| own.apart) {
            for (sign, count) in [('\u{2191}', ahead), ('\u{2193}', behind)] {
                if count > 0 {
                    let _ = write!(text, " {sign}{count}");
                }
            }
        }
        if let Some(act) = self.acting_text() {
            return Some(format!("{text}  {act}"));
        }
        let goes_on = match status.state {
            State::Usual => return Some(text),
            State::Merge => "Merge",
            State::Rebase => "Rebase",
            State::CherryPick => "Cherry-Pick",
            State::Revert => "Revert",
        };
        Some(format!("{text} ({goes_on})"))
    }
}

#[cfg(test)]
mod tests;
