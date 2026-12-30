//! The settings in force in every window, and the file that keeps them. The
//! file is read at the start and whenever it changes, by whichever program. A
//! line that is wrong costs only itself, and a file that is no TOML changes
//! nothing; the bar above the text tells of both ([`super::notice`]). The
//! languages and the debuggers of the user lie beside it and are followed with
//! it ([`super::own_files`]).
//!
//! A change by a command counts in every window at once and is written in the
//! background. The write reads the file anew and replaces only the values that
//! changed, so that everything else stays as somebody wrote it. What changes
//! while a write runs waits for its end. A change that cannot be written
//! counts until the editor ends or the file changes.

use std::cell::OnceCell;
use std::fs;
use std::io::{self, ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::document::{Document, Tab};
use super::editor::Editor;
use super::own_files::OwnFiles;
use super::unread::Wanted;
use super::{Workspace, languages, naming, notice};
use crate::debug::debuggers::{self, Debugger};
use crate::editorconfig::Conventions;
use crate::file::{self, Lock, WriteError};
use crate::formatting::tools::{self, Tool};
use crate::frame::Viewport;
use crate::lang;
use crate::save::{FileStamp, Writer};
use crate::settings::{self, Change, Settings};
use crate::system_error::SystemError;
use crate::toml::{self, Problem};
use crate::ui::{Event, Language, Platform, SettingsWrite};
use crate::watch::{Scope, Watch};

/// What is wrong with the settings file or with that of a language or a
/// debugger.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Trouble {
    /// These lines, one or more, do not count.
    Lines(Vec<Problem>),
    /// It is no TOML, so nothing in it counts.
    Broken(toml::Error),
    /// The system could not read it.
    Unread(SystemError),
    /// It could not take a change.
    Unwritten(WriteError),
}

impl Trouble {
    /// What the bar says in `language`; the file has the name `name`.
    pub(super) fn text(&self, name: &str, language: Language) -> String {
        let pick = |english: &str, german: &str| language.pick(english, german).into_owned();
        let on_line = |line: usize, text: &str| {
            let word = pick("line", "Zeile");
            format!("{name}, {word} {line}: {text}")
        };
        match self {
            Self::Lines(problems) => {
                let first = problems.first();
                let first = first.map(|first| on_line(first.line, &first.text(language)));
                let others = match problems.len().saturating_sub(1) {
                    0 => String::new(),
                    1 => pick(
                        " 1 more line is ignored.",
                        " 1 weitere Zeile wird ignoriert.",
                    ),
                    count => pick(
                        &format!(" {count} more lines are ignored."),
                        &format!(" {count} weitere Zeilen werden ignoriert."),
                    ),
                };
                first.unwrap_or_default() + &others
            }
            Self::Broken(error) => {
                let rest = pick(
                    "The file is ignored until this is fixed.",
                    "Die Datei wird ignoriert, bis der Fehler behoben ist.",
                );
                on_line(error.line, &error.reason(language)) + " " + &rest
            }
            Self::Unread(error) => {
                let failed = pick(
                    &format!("{name} could not be read:"),
                    &format!("{name} konnte nicht gelesen werden:"),
                );
                error.after(&failed, language)
            }
            Self::Unwritten(error) => {
                let failed = pick(
                    "The settings could not be saved:",
                    "Die Einstellungen konnten nicht gespeichert werden:",
                );
                format!("{failed} {}", notice::reason(error, language))
            }
        }
    }

    /// The line of the file to look at first, counted from one.
    fn line(&self) -> Option<usize> {
        match self {
            Self::Lines(problems) => problems.first().map(|problem| problem.line),
            Self::Broken(error) => Some(error.line),
            Self::Unread(_) | Self::Unwritten(_) => None,
        }
    }
}

/// The settings that the windows share, and their file.
#[derive(Debug, Default)]
pub(super) struct SettingsFile {
    /// Where the file lies or is to lie; without one the settings last as long
    /// as the editor runs.
    path: Option<PathBuf>,
    /// The file as it was when it was read last; `None` while there is none.
    stamp: Option<FileStamp>,
    /// What counts in every window.
    in_force: Settings,
    /// What is wrong with the file.
    trouble: Option<Rc<Trouble>>,
    /// Whether the user closed the bar that tells of that.
    is_closed: bool,
    /// The changes that the file does not have yet, one for each setting.
    waiting: Vec<Change>,
    /// The write that runs, with its number and what it writes.
    writing: Option<(u64, Vec<Change>)>,
    /// What has to be watched to hear of a change of the file.
    watches: Vec<Watch>,
    /// Grows with everything that the windows have to follow.
    revision: u64,
    /// The revision that the windows were told of last.
    told: u64,
    /// The languages of the user, and how often they changed.
    languages: (OwnFiles<lang::Language>, u64),
    /// The debuggers of the user, and all that the editor knows, once somebody
    /// asked for them.
    debuggers: (OwnFiles<Debugger>, OnceCell<Vec<Debugger>>),
    /// The tools for formatting of the user, once somebody asked for them, and
    /// those of the program.
    formatters: (OwnFiles<Tool>, OnceCell<[Vec<Tool>; 2]>),
}

/// The bytes of the settings file at `path`, none when there is no file yet.
fn bytes_of(path: &Path) -> io::Result<Vec<u8>> {
    match fs::read(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        read => read,
    }
}

/// The settings that a file with `bytes` gives, and what is wrong in it.
fn read(bytes: &[u8]) -> Result<(Settings, Vec<Problem>), toml::Error> {
    Settings::read(toml::text_of(bytes)?)
}

/// Writes `changes` into the settings file at `path` as write `number` of
/// `writer`.
fn write(writer: &Writer, path: &Path, number: u64, changes: &[Change]) -> SettingsWrite {
    let failed = |error: io::Error| SettingsWrite::Failed(WriteError::System(error.into()));
    let written = writer.alone(path, number, |replace| {
        let bytes = bytes_of(path).map_err(failed)?;
        let text = toml::text_of(&bytes).map_err(|_| SettingsWrite::Refused)?;
        let changed = settings::changed(text, changes).map_err(|_| SettingsWrite::Refused)?;
        if changed == text {
            return Ok(());
        }
        if let Some(lock) = Lock::of(path) {
            return Err(SettingsWrite::Failed(WriteError::Locked(lock)));
        }
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).map_err(failed)?;
        }
        replace.write_file(path, &changed).map_err(failed)
    });
    match written {
        Ok(Some(())) => SettingsWrite::Done,
        Ok(None) => SettingsWrite::Late,
        Err(outcome) => outcome,
    }
}

/// The watch of what lies at `path`, if its folder is there.
fn watch_of(path: &Path) -> Option<Watch> {
    let (folder, name) = (path.parent()?, path.file_name()?);
    folder.is_dir().then(|| Watch {
        folder: folder.to_path_buf(),
        scope: Scope::Entry(name.to_owned()),
    })
}

/// What has to be watched to hear of a change of the file at `path`: the file
/// or, as long as its folder is missing, that folder; where a link lies there,
/// the file behind it as well.
fn watches_of(path: &Path) -> Vec<Watch> {
    let own = watch_of(path).or_else(|| watch_of(path.parent()?));
    let behind = file::behind_link(path).and_then(|path| watch_of(&path));
    own.into_iter().chain(behind).collect()
}

impl SettingsFile {
    /// The settings that the file at `path` gives now.
    pub(super) fn new(path: Option<PathBuf>) -> Self {
        let mut settings = Self {
            languages: (OwnFiles::beside(path.as_deref()), 0),
            debuggers: (OwnFiles::beside(path.as_deref()), OnceCell::new()),
            formatters: (OwnFiles::beside(path.as_deref()), OnceCell::new()),
            path,
            ..Self::default()
        };
        languages::offer(&settings.languages.0);
        settings.read();
        settings.look_where();
        // The windows to come take them as they are.
        settings.told = settings.revision;
        settings
    }

    /// What counts now.
    pub(super) const fn in_force(&self) -> &Settings {
        &self.in_force
    }

    /// What has to be watched to hear of a change of the file.
    pub(super) fn watches(&self) -> &[Watch] {
        &self.watches
    }

    /// What the bar tells of a file, and which one that is, unless the user
    /// closed it: of the settings, or else of the first language, debugger or
    /// formatter that has something wrong.
    pub(super) fn trouble(&self) -> Option<(Rc<Trouble>, PathBuf)> {
        let own = self.trouble.clone().zip(self.path.clone());
        let trouble = own.or_else(|| self.trouble_beside());
        trouble.filter(|_| !self.is_closed)
    }

    /// What is wrong with a file that lies beside that of the settings.
    fn trouble_beside(&self) -> Option<(Rc<Trouble>, PathBuf)> {
        let of_language = self.languages.0.trouble();
        let of_others = of_language.or_else(|| self.debuggers.0.trouble());
        of_others.or_else(|| self.formatters.0.trouble())
    }

    /// The debuggers that the editor knows for this system, those of the user first.
    pub(super) fn debuggers(&self) -> &[Debugger] {
        let (own, known) = &self.debuggers;
        known.get_or_init(|| {
            let mut known = debuggers::all(&own.items());
            known.retain(|debugger| debugger.is_for(cfg!(target_os = "macos")));
            known
        })
    }

    /// Where the debuggers of the user lie or are to lie.
    pub(super) fn debuggers_folder(&self) -> Option<PathBuf> {
        self.debuggers.0.folder()
    }

    /// The tools for formatting, those of the user and those of the program.
    pub(super) fn formatters(&self) -> (&[Tool], &[Tool]) {
        let (own, known) = &self.formatters;
        let [own, built_in] = known.get_or_init(|| [own.items(), tools::built_in()]);
        (own, built_in)
    }

    /// Where the tools for formatting of the user lie or are to lie.
    pub(super) fn formatters_folder(&self) -> Option<PathBuf> {
        self.formatters.0.folder()
    }

    /// Where the languages of the user lie or are to lie.
    pub(super) fn languages_folder(&self) -> Option<PathBuf> {
        self.languages.0.folder()
    }

    /// How often the languages of the user changed.
    pub(super) const fn languages_revision(&self) -> u64 {
        self.languages.1
    }

    /// Where the file lies or is to lie.
    pub(super) fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// How often something of the settings and what lies beside them changed.
    pub(super) const fn revision(&self) -> u64 {
        self.revision
    }

    /// Closes the bar in every window until there is something else to tell.
    pub(super) fn close_bar(&mut self) {
        self.is_closed = true;
        self.revision += 1;
    }

    /// Something happened to the file, to its folder, or to the languages, the
    /// debuggers and the formatters in it.
    pub(super) fn follow(&mut self) {
        self.check();
        let told = self.trouble_beside();
        let has_language = self.languages.0.follow();
        if has_language {
            languages::offer(&self.languages.0);
            self.languages.1 += 1;
        }
        let has_debugger = self.debuggers.0.follow();
        if has_debugger {
            self.debuggers.1.take();
        }
        let has_formatter = self.formatters.0.follow();
        if has_formatter {
            self.formatters.1.take();
        }
        if has_language || has_debugger || has_formatter {
            self.revision += 1;
            // The bar comes back only with something else to tell.
            self.is_closed &= self.trouble_beside() == told;
        }
        self.look_where();
    }

    /// Works out anew what has to be watched.
    fn look_where(&mut self) {
        self.watches = self.path.as_deref().map(watches_of).unwrap_or_default();
        self.watches.extend(self.languages.0.watch());
        self.watches.extend(self.debuggers.0.watch());
        self.watches.extend(self.formatters.0.watch());
    }

    /// Reads the file when somebody else wrote it since the last time.
    fn check(&mut self) {
        let Some(path) = &self.path else {
            return;
        };
        // The end of a write reads the file itself.
        if self.writing.is_some() {
            return;
        }
        let is_known = match (self.stamp, FileStamp::of(path).ok()) {
            (Some(known), Some(stamp)) => known.same_content(stamp),
            (known, stamp) => known.is_none() && stamp.is_none(),
        };
        if !is_known {
            // The file counts for what still waits to be written, too.
            self.waiting.clear();
        }
        // One that could not be read is tried again with every sign of it.
        let is_unread = matches!(self.trouble.as_deref(), Some(Trouble::Unread(_)));
        if !is_known || is_unread {
            self.read();
        }
    }

    /// Reads the file and lays over it what still waits to be written.
    fn read(&mut self) {
        let Some(path) = &self.path else {
            return;
        };
        let before = (self.in_force.clone(), self.trouble.clone());
        // The stamp comes first, so that a change between the two shows.
        self.stamp = FileStamp::of(path).ok();
        let trouble = match bytes_of(path).map(|bytes| read(&bytes)) {
            Ok(Ok((settings, problems))) => {
                self.in_force = settings;
                self.in_force.apply(&self.waiting);
                (!problems.is_empty()).then_some(Trouble::Lines(problems))
            }
            Ok(Err(error)) => Some(Trouble::Broken(error)),
            Err(error) => Some(Trouble::Unread(error.into())),
        };
        self.trouble = trouble.map(Rc::new);
        // The bar comes back only with something else to tell.
        self.is_closed &= self.trouble == before.1;
        if (&before.0, &before.1) != (&self.in_force, &self.trouble) {
            self.revision += 1;
        }
    }

    /// Changes the settings with `change`; what the file does not have yet
    /// waits to be written. While the file is no TOML nothing changes, because
    /// it could not take that, and the bar shows again.
    fn change(&mut self, change: impl FnOnce(Settings) -> Settings) {
        if matches!(self.trouble.as_deref(), Some(Trouble::Broken(_))) {
            self.revision += u64::from(self.is_closed);
            self.is_closed = false;
            return;
        }
        let changed = change(self.in_force.clone());
        let changes = changed.changes_since(&self.in_force);
        if changes.is_empty() {
            return;
        }
        self.in_force = changed;
        self.revision += 1;
        let is_old = |(name, _): &Change| changes.iter().any(|(new, _)| new == name);
        self.waiting.retain(|waiting| !is_old(waiting));
        self.waiting.extend(changes);
    }

    /// Write `number` ended with `outcome`; returns whether what still waits
    /// is to be written now.
    fn written(&mut self, number: u64, outcome: SettingsWrite) -> bool {
        let is_running = |(running, _): &mut (u64, Vec<Change>)| *running == number;
        let Some((_, changes)) = self.writing.take_if(is_running) else {
            return false;
        };
        match outcome {
            SettingsWrite::Done => {
                self.waiting.retain(|change| !changes.contains(change));
                self.read();
                self.look_where();
                true
            }
            SettingsWrite::Late => true,
            SettingsWrite::Refused => {
                // The file itself tells what stands in the way.
                self.revision += u64::from(self.is_closed);
                self.is_closed = false;
                self.read();
                false
            }
            SettingsWrite::Failed(error) => {
                self.trouble = Some(Rc::new(Trouble::Unwritten(error)));
                self.is_closed = false;
                self.revision += 1;
                // Nobody looked at the file while the write ran.
                self.check();
                false
            }
        }
    }

    /// Whether the windows have something to follow that this did not tell
    /// yet.
    fn has_news(&mut self) -> bool {
        std::mem::replace(&mut self.told, self.revision) != self.revision
    }
}

impl Editor {
    /// Writes what waits for the settings file in the background, unless a
    /// write runs, whose end sees to it.
    fn write_settings(&mut self, platform: &mut dyn Platform) {
        if self.settings.writing.is_some() || self.settings.waiting.is_empty() {
            return;
        }
        let Some(path) = self.settings.path.clone() else {
            return;
        };
        let (writer, number) = (self.writer(platform), self.next_write());
        let changes = self.settings.waiting.clone();
        self.settings.writing = Some((number, changes.clone()));
        platform.run_in_background(Box::new(move || {
            let outcome = write(&writer, &path, number, &changes);
            Some(Event::SettingsWritten { number, outcome })
        }));
    }

    /// Write `number` of the settings ended with `outcome`.
    pub(super) fn settings_written(
        &mut self,
        number: u64,
        outcome: SettingsWrite,
        platform: &mut dyn Platform,
    ) {
        if self.settings.written(number, outcome) {
            self.write_settings(platform);
        }
    }

    /// Writes what waits for the settings file at once: a window closes, which
    /// may be the one that would be told of the end of a write.
    pub(super) fn write_settings_now(&mut self, platform: &dyn Platform) {
        let Some(path) = self.settings.path.clone() else {
            return;
        };
        if self.settings.waiting.is_empty() {
            return;
        }
        let (writer, number) = (self.writer(platform), self.next_write());
        let changes = self.settings.waiting.clone();
        let outcome = write(&writer, &path, number, &changes);
        self.settings.writing = Some((number, changes));
        self.settings.written(number, outcome);
    }
}

impl Workspace {
    /// What the settings say of the look, the texts and the saving now.
    pub(super) fn settings(&self) -> Settings {
        self.editor.borrow().settings.in_force().clone()
    }

    /// The language of the interface now: that of the settings, or the one that
    /// the user prefers in the system.
    pub(super) fn language_now(&self, platform: &dyn Platform) -> Language {
        platform.language(self.settings().language())
    }

    /// What the settings say of the files, for a look at their `.editorconfig`
    /// files.
    pub(super) fn conventions(&self) -> Conventions {
        Conventions::new(self.settings().for_files())
    }

    /// Changes the settings with `change`, in every window and in their file. A
    /// text of the file in a tab is saved first, as it would be a moment later,
    /// so that both changes are in it.
    pub(super) fn change_settings(
        &self,
        change: impl FnOnce(Settings) -> Settings,
        platform: &mut dyn Platform,
    ) {
        if self.settings().save_pause().is_some() {
            let unsaved = {
                let editor = self.editor.borrow();
                let path = editor.settings.path.as_deref();
                let is_unsaved = |doc: &Document| doc.view.modified && doc.outside.is_none();
                path.and_then(|path| editor.document_at(path, is_unsaved))
            };
            if let Some(document) = unsaved {
                self.save_by(&document, None, platform);
            }
        }
        let mut editor = self.editor.borrow_mut();
        editor.settings.check();
        editor.settings.change(change);
        editor.write_settings(platform);
    }

    /// Follows the settings when they changed, by this event or in another
    /// window, and has the other windows follow; returns whether this one
    /// changed.
    pub(super) fn follow_settings(
        &mut self,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let (revision, others) = {
            let mut editor = self.editor.borrow_mut();
            let others = if editor.settings.has_news() {
                editor.other_windows(self.id)
            } else {
                Vec::new()
            };
            (editor.settings.revision, others)
        };
        for window in others {
            platform.post_to_window(window, Event::SettingsChanged);
        }
        if self.settings_seen == revision {
            return false;
        }
        self.follow_languages();
        self.take_settings(platform);
        let for_files = self.settings().for_files();
        let has_other = |tab: &Tab| tab.doc().view.properties().settings != for_files;
        if self.tabs.iter().any(has_other) {
            let mut conventions = self.conventions();
            for index in 0..self.tabs.len() {
                self.follow_conventions(index, &mut conventions, viewport);
            }
        }
        true
    }

    /// Takes the settings for what the window as a whole shows. The texts have
    /// them from the moment that they open, and the saving and the look ask
    /// for them.
    pub(super) fn take_settings(&mut self, platform: &dyn Platform) {
        let language = self.language_now(platform);
        {
            let mut editor = self.editor.borrow_mut();
            editor.language = language;
            self.settings_seen = editor.settings.revision;
        }
        if std::mem::replace(&mut self.language, language) != language {
            self.retell_own();
        }
        self.learn_hints(platform);
        self.tip.forget_keys();
        self.learn_shortcuts(platform);
        self.learn_languages();
        self.keep_lines();
        let shows_ignored = self.settings().shows_ignored_files();
        let is_naming = self.field.is_some();
        if let Some(tree) = &mut self.tree
            && tree.show_ignored(shows_ignored)
            // The end of the name field reads the folders again.
            && !is_naming
        {
            tree.rebuild();
        }
    }

    /// Open Settings File: the file as a tab, made first when there is none
    /// yet, with every setting as a comment. Returns whether the window
    /// changed.
    pub(super) fn open_settings_file(&mut self, platform: &mut dyn Platform) -> bool {
        let Some(path) = self.editor.borrow().settings.path.clone() else {
            return false;
        };
        let folder = path.parent().map_or(Ok(()), fs::create_dir_all);
        let made = folder.and_then(|()| match fs::File::create_new(&path) {
            Ok(mut file) => file.write_all(settings::new_file(self.language).as_bytes()),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
            Err(error) => Err(error),
        });
        if let Err(error) = made {
            platform.show_error(&naming::not_created(error, self.language));
            return false;
        }
        self.editor.borrow_mut().settings.follow();
        self.open_path(path, platform)
    }

    /// Opens the file at `path` that the bar tells of at the line in question.
    pub(super) fn open_settings_trouble(
        &mut self,
        trouble: &Trouble,
        path: &Path,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let is_open = self.open_path(path.to_path_buf(), platform);
        if let Some(line) = trouble.line().filter(|_| is_open) {
            self.show_wanted(Wanted::Line(line), viewport);
        }
        is_open
    }
}

#[cfg(test)]
mod tests;
