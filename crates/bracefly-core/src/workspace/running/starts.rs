//! What the button starts, and the list to choose from: the entries of the
//! folder's own file, the file in front or the project that it belongs to, and
//! what else the projects around it start. It is looked for on a thread
//! whenever another file is in front or files changed, as long as it shows
//! somewhere. Who asks for a start in the meantime means the file that is in
//! front by then, so the start waits for the end of the look.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::super::settings_file::Trouble;
use super::super::{Workspace, naming, own_files};
use crate::debug::runs::{self, FILE, FOLDER};
use crate::debug::start::{Start, read_small};
use crate::frame::Viewport;
use crate::lang::Language;
use crate::near;
use crate::programs::command;
use crate::toml::{self, Problem};
use crate::ui::{Command, Event, MenuEntry, Platform};
use crate::workspace::slot::Slot;

/// The most lines of the question about such a start, and the most characters of
/// one: more would push the end of the question out of the screen.
const LINES: usize = 12;
const LENGTH: usize = 300;
/// And the most of the name that the file gives it.
const NAME: usize = 80;

/// What the user chose from the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Choice {
    /// Whatever is in front.
    Front,
    /// What has this name.
    Named(String),
}

/// What can be started depends on this.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Front {
    /// The file in front with its language.
    file: Option<(PathBuf, Language)>,
    /// The folder of the window or, without one, of the file.
    root: PathBuf,
}

/// What a look found.
#[derive(Debug, Default)]
struct Found {
    /// The entries of the folder's own file.
    own: Vec<Start>,
    /// What is wrong in that.
    problems: Option<Result<Vec<Problem>, toml::Error>>,
    /// The file in front or what its project starts.
    front: Option<Start>,
    others: Vec<Start>,
}

/// What can be started.
#[derive(Debug, Default)]
pub(in crate::workspace) struct Starts {
    /// What was looked at last.
    of: Option<Front>,
    looking: Option<Slot<Found>>,
    /// Whether files changed since the look began.
    is_old: bool,
    found: Found,
    /// What is wrong with the folder's own file, until the user closes the bar
    /// about it.
    trouble: Option<Rc<Trouble>>,
    is_closed: bool,
    pub(in crate::workspace) choice: Option<Choice>,
    /// Whether somebody asked for them, who may not see the button.
    is_wanted: bool,
    /// The start that waits for the look, and whether it is with a debugger.
    waiting: Option<bool>,
}

/// Looks for what can be started around `front`.
fn look(front: &Front) -> Found {
    let folder = near::reached(&front.root, FOLDER);
    let bytes = folder.and_then(|folder| read_small(&folder.join(FILE)).bytes());
    let read = bytes.map(|bytes| runs::read(toml::text_of(&bytes)?, &front.root));
    let (own, problems) = match read {
        Some(Ok((own, problems))) => (own, (!problems.is_empty()).then_some(Ok(problems))),
        Some(Err(error)) => (Vec::new(), Some(Err(error))),
        None => (Vec::new(), None),
    };
    // Without a file in front the folder itself says what there is.
    let (file, language) = match &front.file {
        Some((path, language)) => (path.clone(), *language),
        None => (front.root.join("."), Language::PlainText),
    };
    let (front, others) = runs::of_front(&file, language, &front.root);
    Found {
        own,
        problems,
        front,
        others,
    }
}

impl Starts {
    /// Files changed, so there can be something else to start.
    pub(in crate::workspace) const fn files_changed(&mut self) {
        self.is_old = true;
    }

    /// What the button starts now.
    pub(super) fn current(&self) -> Option<&Start> {
        let Found {
            own, front, others, ..
        } = &self.found;
        let named = |name: &String| {
            let mut all = own.iter().chain(front).chain(others);
            all.find(|start| start.name == *name)
        };
        match &self.choice {
            Some(Choice::Named(name)) => named(name).or(own.first()).or(front.as_ref()),
            Some(Choice::Front) => front.as_ref().or(own.first()),
            None => own.first().or(front.as_ref()),
        }
    }

    /// Whether `start` is one of the folder's own file.
    pub(super) fn is_own(&self, start: &Start) -> bool {
        self.found.own.contains(start)
    }

    /// The choices of the list in their order, each with the start that it
    /// leads to.
    fn choices(&self) -> Vec<(Choice, &Start)> {
        let Found {
            own, front, others, ..
        } = &self.found;
        let named = |start: &'_ Start| Choice::Named(start.name.clone());
        let front = front.iter().map(|start| (Choice::Front, start));
        let rest = own.iter().chain(others).map(|start| (named(start), start));
        front.chain(rest).collect()
    }

    /// What is wrong with the folder's own file, and where it lies.
    pub(in crate::workspace) fn trouble(&self) -> Option<(Rc<Trouble>, PathBuf)> {
        let trouble = self.trouble.clone().filter(|_| !self.is_closed)?;
        let root = &self.of.as_ref()?.root;
        Some((trouble, root.join(FOLDER).join(FILE)))
    }

    /// Closes the bar about it until there is something else to tell; returns
    /// whether that was the one that shows.
    pub(in crate::workspace) const fn close_bar(&mut self) -> bool {
        self.trouble.is_some() && !std::mem::replace(&mut self.is_closed, true)
    }
}

impl Workspace {
    /// What starts depend on now; `None` in a window without anything.
    fn front(&self) -> Option<Front> {
        let file = self.active_text().and_then(|tab| {
            let document = tab.doc();
            Some((document.view.path.clone()?, document.view.language()))
        });
        let root = self.tree.as_ref().map(|tree| tree.root.clone());
        let beside = || Some(file.as_ref()?.0.parent()?.to_path_buf());
        let root = root.or_else(beside)?;
        Some(Front { file, root })
    }

    /// Whether what was found is about what is in front now.
    fn knows_starts(&self) -> bool {
        let starts = &self.running.starts;
        starts.looking.is_none() && !starts.is_old && starts.of == self.front()
    }

    /// Has a start wait for the look when one is needed; returns whether it
    /// does.
    pub(super) fn waits_for_starts(&mut self, is_debugged: bool) -> bool {
        self.running.starts.is_wanted = true;
        let waits = !self.knows_starts();
        if waits {
            self.running.starts.waiting = Some(is_debugged);
        }
        waits
    }

    /// Takes the start that waited, once the look has ended.
    pub(super) fn take_waiting_start(&mut self) -> Option<bool> {
        let is_known = self.running.starts.waiting.is_some() && self.knows_starts();
        is_known.then(|| self.running.starts.waiting.take())?
    }

    /// Looks for what can be started when something else is in front or files
    /// changed, and takes what was found. Returns whether that shows.
    pub(super) fn follow_starts(
        &mut self,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        // The button is in the title bar, or beside the tabs where the system
        // draws that.
        if viewport.chrome.rail <= 0.0 && !self.running.starts.is_wanted {
            return false;
        }
        let front = self.front();
        let starts = &mut self.running.starts;
        let mut changed = false;
        if let Some(found) = starts.looking.as_ref().and_then(Slot::take) {
            starts.looking = None;
            let before = (self.running.starts.shown(), self.running.starts.trouble());
            self.running.starts.take(found);
            changed = before != (self.running.starts.shown(), self.running.starts.trouble());
        }
        let starts = &mut self.running.starts;
        let is_other = starts.of != front;
        if starts.looking.is_some() || !(is_other || starts.is_old) {
            return changed;
        }
        starts.is_old = false;
        starts.of.clone_from(&front);
        // Nothing can be started where a link leads to another computer.
        let is_near = |path: &Path| self.followed.reaches(path);
        let front = front.filter(|front| is_near(&front.root));
        let front = front.map(|front| Front {
            file: front.file.filter(|(file, _)| is_near(file)),
            ..front
        });
        let Some(front) = front else {
            changed |= starts.shown().is_some();
            starts.take(Found::default());
            return changed;
        };
        let look = move || look(&front);
        self.running.starts.looking = Some(Slot::of(Event::Run(0), platform, look));
        changed
    }

    /// The menu with what can be started, for the name beside the button.
    pub(super) fn starts_menu(&self) -> Vec<MenuEntry> {
        let starts = &self.running.starts;
        let current = starts.current();
        let entry = |(index, (choice, start)): (u8, (Choice, &Start))| {
            let name = match choice {
                Choice::Front => {
                    let front = self.language.pick("Current File", "Aktuelle Datei");
                    format!("{front}: {}", start.name)
                }
                Choice::Named(_) => start.name.clone(),
            };
            let is_chosen = match &starts.choice {
                Some(chosen) => *chosen == choice,
                None => current == Some(start),
            };
            MenuEntry::Command {
                command: Command::ChooseRun(index),
                name,
                is_on: is_chosen,
                can_run: true,
            }
        };
        let list = (0..).zip(starts.choices()).map(entry).collect();
        super::super::menus::joined([list, self.entries(&[Command::EditRuns])])
    }

    /// Starts number `index` of the list from now on; returns whether there is
    /// such a one.
    pub(super) fn choose_start(&mut self, index: u8) -> bool {
        let starts = &mut self.running.starts;
        let choice = starts.choices().into_iter().nth(index.into());
        let choice = choice.map(|(choice, _)| choice);
        let is_there = choice.is_some();
        starts.choice = choice.or(starts.choice.take());
        is_there
    }

    /// Opens the file that says what is started in the folder, which is made
    /// first when there is none yet: with what the button starts as its first
    /// entry. Returns whether the window changed.
    pub(super) fn edit_runs(&mut self, platform: &mut dyn Platform) -> bool {
        let Some(Front { root, .. }) = self.front() else {
            return false;
        };
        let text = runs::new_file(self.running.starts.current(), &root, self.language);
        let path = root.join(FOLDER).join(FILE);
        if let Err(error) = own_files::make_first(&path, &text) {
            platform.show_error(&naming::not_created(error, self.language));
            return false;
        }
        self.running.starts.files_changed();
        self.open_path(&path, platform)
    }

    /// Whether `start` may run: one of the folder's own file does so for the
    /// first time only when the user agrees, who sees its commands. Whoever
    /// wrote the folder wrote those as well.
    pub(super) fn may_start(&self, start: &Start, platform: &mut dyn Platform) -> bool {
        if !self.running.starts.is_own(start) {
            return true;
        }
        let language = self.language;
        let root = self.tree.as_ref().map(|tree| tree.root.as_path());
        let mut lines = start.told(root.unwrap_or(&start.folder));
        // One that the file names itself is a path and no name in braces. It
        // runs in the place of the command when that is debugged.
        let program = start.program.as_deref();
        if let Some(program) = program.filter(|program| !program.starts_with('{')) {
            let with = language.pick("When debugging:", "Beim Debuggen:");
            lines.push(format!("{with} {program}"));
        }
        for (name, value) in &start.variables {
            lines.push(format!("{name}={value}"));
        }
        let lines: Vec<String> = lines
            .iter()
            .map(|line| command::open_to_see(line))
            .collect();
        let folder = start.folder.display().to_string();
        let agreed = format!("{folder}\n{}", lines.join("\n"));
        if self.editor.borrow().approved.contains(&agreed) {
            return true;
        }
        let what = self.cut(&lines);
        // Whoever wrote the file could make this part look like the whole question.
        let name = language.quoted(&command::brief(&start.name, NAME));
        let folder = command::brief(&folder, LENGTH);
        let english = format!(
            "Run the configuration {name}?\n\
             \n\
             It is defined in {FILE} and runs this command:\n\
             {what}\n\
             \n\
             Working directory:\n\
             {folder}"
        );
        let german = format!(
            "Startkonfiguration {name} ausführen?\n\
             \n\
             Sie ist in {FILE} definiert und führt diesen Befehl aus:\n\
             {what}\n\
             \n\
             Arbeitsverzeichnis:\n\
             {folder}"
        );
        let question = language.pick(&english, &german);
        let action = language.pick("Run", "Ausführen");
        let cancel = language.pick("Cancel", "Abbrechen");
        if !platform.confirm_with_care(&question, &action, &cancel) {
            return false;
        }
        self.editor.borrow_mut().approve(agreed);
        true
    }
}

impl Workspace {
    /// `lines` for a question, which says how much of them it leaves out.
    fn cut(&self, lines: &[String]) -> String {
        let more = |count: usize| {
            let english = format!("\u{2026} and {count} more in the file");
            let german = format!("\u{2026} und {count} weitere in der Datei");
            self.language.pick(&english, &german).into_owned()
        };
        let line = |line: &String| {
            let count = line.chars().count();
            if count <= LENGTH {
                return line.clone();
            }
            let start: String = line.chars().take(LENGTH).collect();
            let signs = self.language.pick("characters", "Zeichen");
            format!("{start} {} ({signs})", more(count - LENGTH))
        };
        let mut shown: Vec<String> = lines.iter().take(LINES).map(line).collect();
        if lines.len() > LINES {
            let word = self.language.pick("lines", "Zeilen");
            shown.push(format!("{} ({word})", more(lines.len() - LINES)));
        }
        shown.join("\n")
    }
}

impl Starts {
    /// What shows of them: the name beside the button.
    pub(super) fn shown(&self) -> Option<String> {
        self.current().map(|start| start.name.clone())
    }

    fn take(&mut self, mut found: Found) {
        let trouble = found.problems.take().map(|problems| match problems {
            Ok(problems) => Trouble::Lines(problems),
            Err(error) => Trouble::Broken(error),
        });
        // The bar comes back only with something else to tell.
        self.is_closed &= self.trouble.as_deref() == trouble.as_ref();
        self.trouble = trouble.map(Rc::new);
        self.found = found;
    }
}

#[cfg(test)]
impl Starts {
    /// Has them looked for in a window without the button.
    pub(super) const fn want(&mut self) {
        self.is_wanted = true;
    }
}

/// The path of the folder's own file in `root`.
#[cfg(test)]
pub(super) fn own_file(root: &std::path::Path) -> PathBuf {
    root.join(FOLDER).join(FILE)
}
