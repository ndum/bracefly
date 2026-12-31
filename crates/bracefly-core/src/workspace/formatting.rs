//! Formatting the texts of a window: by the command Format File, and with a
//! setting before a save by hand. The automatic saving never does it, because
//! the text would move under the user's hands in every pause.
//!
//! A text goes through two stages, each on a thread: the tool for it is looked
//! for ([`choice`]), and it works on the text ([`run`]). Between them the user
//! is asked, once for each folder, before something of a project runs. What
//! comes of it goes into the text as one step of undo, unless that changed
//! meanwhile: then it is formatted again. Why there is nothing shows on the bar
//! above the text, with a way to the line.

use std::cell::{LazyCell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use super::Workspace;
use super::document::{Document, Shared};
use super::installing::Absent;
use super::own_files::Described;
use super::running::start_with_pipes;
use super::slot::Slot;
use crate::file::LineEnding;
use crate::formatting::choice::{self, By, Choice, Foreign, Known, Order, Subject};
use crate::formatting::run::{self, Reason, Trouble};
use crate::formatting::tools::Tool;
use crate::formatting::{json, tools};
use crate::frame::Viewport;
use crate::indentation::Level;
use crate::lang::Language as FileLanguage;
use crate::programs::command::brief;
use crate::toml::{self, Problem};
use crate::ui::{Command, Event, Platform};
use crate::view::Reformed;

/// How often a text is formatted that changes meanwhile, and the largest one,
/// in bytes.
const TRIES: usize = 3;
const LARGEST: usize = 16 << 20;
/// The most signs of a path in a question.
const SIGNS: usize = 200;
/// How long a tool has for it, and how long when a save waits.
const PATIENCE: Duration = Duration::from_secs(30);
const FOR_SAVE: Duration = Duration::from_secs(5);
/// After how long the status bar says that a tool is at work.
const SLOW: Duration = Duration::from_millis(500);

impl Described for Tool {
    const FOLDER: &'static str = "formatters";

    fn read(_: &str, text: &str) -> Result<(Option<Self>, Vec<Problem>), toml::Error> {
        let (tool, problems) = tools::read(text)?;
        Ok((Some(tool), problems))
    }
}

/// What kept a text from being formatted, for the bar above it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Unformatted {
    /// What the tool is called.
    pub(super) name: String,
    pub(super) reason: Reason,
    /// The line of the text that it is about, counted from one.
    pub(super) line: Option<usize>,
}

/// The texts that are being formatted.
#[derive(Debug, Default)]
pub(super) struct Formatting {
    jobs: Vec<Job>,
    /// The tool that has worked for longer than one would expect, which the status bar
    /// names.
    slow: Option<String>,
    /// The folders of the projects of which the user wants nothing to run while
    /// they save.
    refused: Vec<PathBuf>,
}

/// One of them.
#[derive(Debug)]
struct Job {
    document: Weak<RefCell<Document>>,
    /// Whether the user asked for it by the command. Otherwise it is part of a
    /// save, and nobody is told of a tool that is not there.
    is_asked: bool,
    /// Whether the text is saved afterwards.
    saves: bool,
    /// How often it was begun, and the version of the text then.
    tries: usize,
    version: u64,
    stage: Stage,
}

#[derive(Debug)]
enum Stage {
    /// The tool is looked for.
    Looking(Slot<Choice>),
    /// The one with this name works on the text, since then.
    Working(String, Slot<Result<Option<Reformed>, Trouble>>, Instant),
}

impl Stage {
    /// The one with `name` begins now, and `made` gets what comes of it.
    fn working(name: String, made: Slot<Result<Option<Reformed>, Trouble>>) -> Self {
        Self::Working(name, made, Instant::now())
    }
}

impl Formatting {
    /// When the first of the tools began that are at work, with its name.
    fn first(&self) -> Option<(Instant, &str)> {
        let stages = self.jobs.iter().filter_map(|job| match &job.stage {
            Stage::Working(name, _, since) => Some((*since, name.as_str())),
            Stage::Looking(_) => None,
        });
        stages.min_by_key(|(since, _)| *since)
    }

    /// The tool that the status bar names.
    pub(super) fn slow(&self) -> Option<&str> {
        self.slow.as_deref()
    }

    /// How long until the status bar names the one that is at work.
    pub(super) fn wait(&self, now: Instant) -> Option<Duration> {
        let (since, _) = self.first().filter(|_| self.slow.is_none())?;
        Some(SLOW.saturating_sub(now.saturating_duration_since(since)))
    }

    /// Finds out which one is slow by now. Returns whether that is another one than before.
    fn follow(&mut self, now: Instant) -> bool {
        let is_slow = |(since, _): &(Instant, &str)| now.saturating_duration_since(*since) >= SLOW;
        let slow = self
            .first()
            .filter(is_slow)
            .map(|(_, name)| name.to_owned());
        std::mem::replace(&mut self.slow, slow.clone()) != slow
    }
}

/// `text` with `ending` at the end of every line.
fn with_ending(text: String, ending: LineEnding) -> String {
    let text = if text.contains('\r') {
        text.replace("\r\n", "\n")
    } else {
        text
    };
    match ending {
        LineEnding::Lf => text,
        LineEnding::CrLf => text.replace('\n', "\r\n"),
    }
}

/// Whether the editor knows what formats a text in `language`, a tool among
/// `known` or itself.
fn is_known(language: FileLanguage, known: &[&[Tool]]) -> bool {
    let id = language.id();
    let mut tools = known.iter().flat_map(|tools| tools.iter());
    choice::is_json(id) || tools.any(|tool| tool.languages.iter().any(|own| own == id))
}

impl Workspace {
    /// Whether the command can do something for the active text. For one in a
    /// language without a tool it offers to describe one.
    pub(super) fn can_format(&self) -> bool {
        self.active_text().is_some_and(|tab| {
            let language = tab.doc().view.language();
            language != FileLanguage::PlainText || self.knows_formatter(language)
        })
    }

    fn knows_formatter(&self, language: FileLanguage) -> bool {
        let editor = self.editor.borrow();
        let (own, built_in) = editor.settings.formatters();
        is_known(language, &[own, built_in])
    }

    /// Format File: formats the active text, whoever has the keys. Returns
    /// whether the window changed.
    pub(super) fn format_active(&mut self, platform: &mut dyn Platform) -> bool {
        let document = self.active_text().map(|tab| Rc::clone(&tab.doc));
        let Some(document) = document.filter(|_| self.can_format()) else {
            return false;
        };
        if document.borrow_mut().refuses() {
            return true;
        }
        let path = document.borrow().view.path.clone();
        if path.is_some_and(|path| !self.may_follow(&path, platform)) {
            return true;
        }
        self.begin_format(&document, true, false, platform);
        false
    }

    /// Save by hand: with the setting for it, the active text and every other
    /// one with changes is formatted first, if a tool for it is known. The rest
    /// is saved at once, as [`Self::save_all`] does, and a new text gets its name
    /// first. Returns whether the window changed.
    pub(super) fn save_by_hand(&mut self, platform: &mut dyn Platform) -> bool {
        if !self.settings().formats_on_save() {
            return self.save_all(platform);
        }
        let mut due = Vec::new();
        for (index, tab) in self.tabs.iter().enumerate() {
            if tab.doc().view.modified || index == self.tabs.active_index() {
                due.push(Rc::clone(&tab.doc));
            }
        }
        let has_file = |document: &Shared| document.borrow().view.path.is_some();
        let (named, new): (Vec<Shared>, Vec<Shared>) = due.into_iter().partition(has_file);
        self.format_to_save(&named, platform);
        let changed = self.save_all(platform);
        self.format_to_save(&new, platform);
        changed
    }

    /// Has those of `documents` formatted and then saved for which a tool is
    /// known, and in whose way nothing is.
    fn format_to_save(&mut self, documents: &[Shared], platform: &mut dyn Platform) {
        for document in documents {
            let is_meant = {
                let doc = document.borrow();
                let path = doc.view.path.as_deref();
                let has_file = path.is_some_and(|path| !self.leads_away(path));
                let has_file = has_file && doc.outside.is_none();
                let is_free = doc.is_text() && doc.locked().is_none();
                has_file && is_free && self.knows_formatter(doc.view.language())
            };
            if is_meant {
                self.begin_format(document, false, true, platform);
            }
        }
    }

    /// Whether `document` is saved once it is formatted.
    pub(super) fn formats_first(&self, document: &Shared) -> bool {
        let mut jobs = self.formatting.jobs.iter();
        jobs.any(|job| job.saves && std::ptr::eq(job.document.as_ptr(), Rc::as_ptr(document)))
    }

    /// Begins to format `document`, or has the end of what goes on with it do
    /// what this wants as well.
    fn begin_format(
        &mut self,
        document: &Shared,
        is_asked: bool,
        saves: bool,
        platform: &mut dyn Platform,
    ) {
        let weak = Rc::downgrade(document);
        let known = { self.formatting.jobs.iter_mut() }.find(|job| job.document.ptr_eq(&weak));
        if let Some(job) = known {
            job.is_asked |= is_asked;
            job.saves |= saves;
            return;
        }
        let stage = self.look_for_tool(document, platform);
        self.formatting.jobs.push(Job {
            document: weak,
            is_asked,
            saves,
            tries: 0,
            version: 0,
            stage,
        });
    }

    /// What is to be formatted in `doc`, and where. A text without a file
    /// counts as one in the folder of the window or in that of the user.
    fn subject(&self, doc: &Document) -> Subject {
        let definition = doc.view.language().definition();
        let folder = self.folder().map(Path::to_path_buf);
        let file = doc.view.path.clone().unwrap_or_else(|| {
            let folder = folder.clone().or_else(std::env::home_dir);
            let name = PathBuf::from("untitled");
            let name = name.with_extension(definition.extensions.first().unwrap_or(&""));
            folder.unwrap_or_default().join(name)
        });
        let beside = || file.parent().map_or_default(PathBuf::from);
        let root = folder.filter(|folder| file.starts_with(folder));
        Subject {
            language: definition.id,
            is_prose: definition.is_prose,
            level: doc.view.indentation().level(),
            root: root.unwrap_or_else(beside),
            file,
        }
    }

    fn look_for_tool(&self, document: &Shared, platform: &mut dyn Platform) -> Stage {
        let subject = self.subject(&document.borrow());
        let (own, built_in) = {
            let editor = self.editor.borrow();
            let (own, built_in) = editor.settings.formatters();
            (own.to_vec(), built_in.to_vec())
        };
        let environment = self.environment(platform);
        let is_macos = platform.has_keys_of_macos();
        Stage::Looking(Slot::of(Event::Formatted, platform, move || {
            let known = Known {
                own,
                built_in,
                // The shell of the user takes a moment to tell it.
                environment: LazyCell::new(Box::new(environment)),
                is_macos,
            };
            choice::choose(&subject, &known)
        }))
    }

    /// Goes on with the texts that are being formatted, as far as nothing has to
    /// be waited for. Runs after every event; returns whether the window
    /// changed.
    pub(super) fn follow_formatting(
        &mut self,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        if self.formatting.jobs.is_empty() {
            return false;
        }
        let mut changed = false;
        // A question lets other events through, which can begin others.
        let mut jobs = std::mem::take(&mut self.formatting.jobs);
        jobs.retain_mut(|job| {
            let Some(document) = job.document.upgrade() else {
                return false;
            };
            while let Some((goes_on, has_changed)) =
                self.go_on_formatting(job, &document, viewport, platform)
            {
                changed |= has_changed;
                if !goes_on {
                    if job.saves && document.borrow().view.modified {
                        changed |= self.write_soon(&document, platform);
                    }
                    return false;
                }
            }
            true
        });
        jobs.append(&mut self.formatting.jobs);
        self.formatting.jobs = jobs;
        changed | self.formatting.follow(Instant::now())
    }

    /// Takes `job`, which is about `document`, to its next stage: whether there
    /// is another one, and whether the window changed. `None` while it waits.
    fn go_on_formatting(
        &mut self,
        job: &mut Job,
        document: &Shared,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<(bool, bool)> {
        match &job.stage {
            Stage::Looking(slot) => {
                let choice = slot.take()?;
                let Some(stage) = self.begin_work(job, document, choice, viewport, platform) else {
                    return Some((false, true));
                };
                job.tries += 1;
                job.stage = stage;
                Some((true, false))
            }
            Stage::Working(name, slot, _) => {
                let made = slot.take()?;
                let is_other = document.borrow().view.text_version() != job.version;
                if is_other && job.tries < TRIES {
                    job.stage = self.look_for_tool(document, platform);
                    return Some((true, false));
                }
                let mut doc = document.borrow_mut();
                let before = doc.unformatted.take();
                match made {
                    // Somebody types on, and what there is belongs to another
                    // text.
                    _ if is_other || doc.locked().is_some() => {}
                    Ok(None) => {}
                    Ok(Some(reformed)) => {
                        drop(doc);
                        self.take_formatted(document, reformed, viewport);
                        return Some((false, true));
                    }
                    Err((reason, line)) => {
                        let file = doc.view.path.clone().unwrap_or_default();
                        let (name, reason) = (name.clone(), reason.about(&file));
                        doc.unformatted = Some(Rc::new(Unformatted { name, reason, line }));
                    }
                }
                Some((false, before != doc.unformatted))
            }
        }
    }

    /// Has what was chosen for `job` work on the text of `document`; `None` when
    /// nothing does, which the user is told if they asked for it.
    fn begin_work(
        &mut self,
        job: &mut Job,
        document: &Shared,
        choice: Choice,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<Stage> {
        // A question comes first, in which the text can change.
        match &choice {
            Choice::Tool(order) => {
                if let Some(foreign) = &order.foreign
                    && !self.may_run_foreign(&order.name, foreign, job.is_asked, platform)
                {
                    return None;
                }
            }
            Choice::Itself => {}
            Choice::Missing(..) | Choice::Named(..) | Choice::Nothing if !job.is_asked => {
                return None;
            }
            Choice::Named(name, program) => {
                platform.show_error(&self.named_lacks(name, program));
                return None;
            }
            Choice::Missing(name, source) => {
                let english =
                    format!("{name} is required to format this file, but it is not installed.");
                let german = format!(
                    "Zum Formatieren dieser Datei wird {name} benötigt. Das Programm ist nicht \
                     installiert."
                );
                let absent = Absent {
                    told: self.language.pick(&english, &german).into_owned(),
                    source: source.clone(),
                };
                let folder = self.subject(&document.borrow()).root;
                self.offer_absent(absent, folder, viewport, platform);
                return None;
            }
            Choice::Nothing => {
                self.offer_formatter(document, platform);
                return None;
            }
        }
        let (text, ending, level) = {
            let doc = document.borrow();
            job.version = doc.view.text_version();
            let level = doc.view.indentation().level();
            (doc.view.text.clone(), doc.view.line_ending, level)
        };
        let failed = |name: String, reason: Reason| {
            Some(Stage::working(name, Slot::with(Err((reason, None)))))
        };
        if text.len_bytes() > LARGEST {
            return failed(String::new(), Reason::Large);
        }
        let Choice::Tool(order) = choice else {
            let work = move || {
                let (level, cells) = match level {
                    Level::Spaces(count) => (" ".repeat(count), count),
                    Level::Tab(width) => ("\t".to_owned(), width),
                };
                let made = json::formatted(&text.to_string(), &level, cells);
                let made = made.map_err(|(fault, at)| {
                    (Reason::Fault(fault), Some(text.byte_to_line(at) + 1))
                })?;
                Ok(Reformed::of(&text, &with_ending(made, ending)))
            };
            let slot = Slot::of(Event::Formatted, platform, work);
            return Some(Stage::working("JSON".to_owned(), slot));
        };
        let Order {
            name,
            program,
            arguments,
            folder,
            variables,
            codes,
            ..
        } = order;
        let started = start_with_pipes((&program, &arguments), &folder, &variables, platform);
        let running = match started {
            Ok(running) => running,
            Err(error) => return failed(name, Reason::NotStarted(error)),
        };
        let patience = if job.saves { FOR_SAVE } else { PATIENCE };
        let slot = Slot::of(Event::Formatted, platform, move || {
            let made = run::run(running, &text, &codes, patience)?;
            Ok(Reformed::of(&text, &with_ending(made, ending)))
        });
        Some(Stage::working(name, slot))
    }

    /// Puts what came of the text of `document` into it. A cursor that was in
    /// sight stays there.
    fn take_formatted(&self, document: &Shared, reformed: Reformed, viewport: &Viewport) {
        let side = self.tabs.side();
        let shown = [side, side.other()].into_iter().find_map(|side| {
            let tab = self.text_on(side)?;
            let (_, text) = self.text_area_on(&self.island(side, viewport))?;
            Rc::ptr_eq(&tab.doc, document).then_some((tab.id, text))
        });
        let mut doc = document.borrow_mut();
        match shown {
            Some((id, text)) => {
                let view = doc.view_of(id);
                let was_in_sight = view.shows_cursor(&text);
                view.reform(reformed);
                if was_in_sight {
                    view.reveal(&text);
                }
            }
            None => doc.view.reform(reformed),
        }
        doc.edited();
    }

    /// Whether `foreign`, which the tool `name` runs, may do so: the user is
    /// asked once for each folder. Whoever says no to it while they save is not
    /// asked again at the next save.
    fn may_run_foreign(
        &mut self,
        name: &str,
        foreign: &Foreign,
        is_asked: bool,
        platform: &mut dyn Platform,
    ) -> bool {
        let folder = foreign.folder.display().to_string();
        // What a folder may start begins with that folder, so this is nothing
        // else.
        let agreed = format!("formatting in\n{folder}");
        if self.editor.borrow().approved.contains(&agreed) {
            return true;
        }
        let is_refused = self.formatting.refused.contains(&foreign.folder);
        if is_refused && !is_asked {
            return false;
        }
        // A folder can have been called anything by whoever made it.
        let folder = brief(&folder, SIGNS);
        let path = brief(&foreign.path.to_string_lossy(), SIGNS);
        let (english, german) = match foreign.by {
            By::Tool => (
                format!("{name} is part of this project:\n{path}"),
                format!("{name} ist Teil dieses Projekts:\n{path}"),
            ),
            By::Programs => (
                format!(
                    "This configuration file of the project can make {name} run programs:\n\
                     {path}"
                ),
                format!(
                    "Über diese Konfigurationsdatei des Projekts kann {name} Programme ausführen:\n\
                     {path}"
                ),
            ),
            By::Paths => (
                format!(
                    "This configuration file of the project can make {name} contact another \
                     computer:\n\
                     {path}"
                ),
                format!(
                    "Über diese Konfigurationsdatei des Projekts kann {name} auf einen anderen \
                     Computer zugreifen:\n\
                     {path}"
                ),
            ),
        };
        let english = format!(
            "Allow the formatters of this folder?\n\
             \n\
             {folder}\n\
             \n\
             {english}"
        );
        let german = format!(
            "Formatierer dieses Ordners zulassen?\n\
             \n\
             {folder}\n\
             \n\
             {german}"
        );
        let question = self.language.pick(&english, &german);
        let action = self.language.pick("Allow", "Zulassen");
        let cancel = self.language.pick("Cancel", "Abbrechen");
        if !platform.confirm_with_care(&question, &action, &cancel) {
            if !is_refused {
                self.formatting.refused.push(foreign.folder.clone());
            }
            return false;
        }
        self.editor.borrow_mut().approve(agreed);
        true
    }

    /// Says that the editor knows no tool for the text of `document`, and offers
    /// to describe one.
    fn offer_formatter(&mut self, document: &Shared, platform: &mut dyn Platform) {
        let language = document.borrow().view.language().name(self.language);
        let pick = |english: &str, german: &str| self.language.pick(english, german).into_owned();
        let question = pick(
            &format!(
                "No formatter is available for {language}.\n\
                 \n\
                 Any formatter that reads from standard input can be added."
            ),
            &format!(
                "Für {language} ist kein Formatierer verfügbar.\n\
                 \n\
                 Jeder Formatierer, der von der Standardeingabe liest, kann hinzugefügt werden."
            ),
        );
        let action = pick("Add…", "Hinzufügen …");
        let cancel = pick("Cancel", "Abbrechen");
        if platform.confirm(&question, &action, &cancel) {
            self.add_formatter(platform);
        }
    }

    /// Add a Formatter: a new file that describes one, with everything that it
    /// can say, as a tab. Returns whether the window changed.
    pub(super) fn add_formatter(&mut self, platform: &mut dyn Platform) -> bool {
        let folder = self.editor.borrow().settings.formatters_folder();
        let text = tools::new_file(self.language);
        self.add_own_file(folder, "my-formatter", &text, platform)
    }

    /// Goes to line `line`, counted from one, about which the bar tells that it
    /// kept the active text from being formatted.
    pub(super) fn go_to_trouble(&mut self, line: usize, viewport: &Viewport) {
        let at = self.active_view().map(|view| view.place_at(line, 1));
        if let Some(at) = at {
            self.jump_to(at, Command::GoToLine, viewport);
        }
    }
}

#[cfg(test)]
mod tests;
