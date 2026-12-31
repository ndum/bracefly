//! Running a program and debugging it: what happens from the press of the
//! button to the end of the program.
//!
//! A start goes through stages, each of which waits for something that comes
//! as news: the files are saved, the programs are looked for, what builds the
//! program runs, and then the program itself or its debugger. One program at a
//! time runs so; its terminal and the place where it stands show in a panel
//! below the text ([`panel`]). What can be started is found in [`starts`], and
//! the talk with the debugger is in [`session`].

mod beside;
mod buttons;
mod panel;
mod session;
pub(super) mod starts;
#[cfg(test)]
mod tests;

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::installing::Absent;
use super::lower::Lower;
use super::slot::Slot;
use super::unread::Wanted;
use super::{Keys, Workspace};
use crate::debug::client;
use crate::debug::client::{InTerminal, Step, Voice};
use crate::debug::line::{Address, Line};
use crate::debug::plan::{Missing, Order, Plan, Surroundings, found_in};
use crate::debug::start::Start;
use crate::frame::Viewport;
use crate::lang::Language as FileLanguage;
use crate::programs::command;
use crate::programs::sources::Source;
use crate::system_error::SystemError;
use crate::terminal::Launch;
use crate::ui::{Command, Event, Platform};
use beside::Values;
pub(super) use buttons::{StartPart, Starter};
use panel::Lists;
pub(super) use panel::Target;
use session::{Held, Lines, Session, Wish};
use starts::Starts;

/// How long a debugger has to end a program and to go when it is asked to, and
/// a program to end once its debugger has gone.
const GRACE: Duration = Duration::from_secs(3);
const LAST: Duration = Duration::from_secs(1);
/// How much is read of what a command answers that says where a program is, in bytes.
const ANSWER: u64 = 64 << 20;

/// Which part of the panel shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Page {
    /// The calls and the variables.
    #[default]
    Debugger,
    /// The terminal of the program.
    Output,
}

/// How a run ended.
#[derive(Clone, Debug, PartialEq, Eq)]
enum End {
    /// With this number, if somebody knows it.
    Code(Option<i64>),
    /// The user ended it.
    Stopped,
    /// What builds the program ended with an error.
    NotBuilt,
    /// It did not begin, for this reason.
    Failed(String),
}

/// How far a run has come.
#[derive(Debug)]
enum Stage {
    /// The files are written.
    Saving,
    /// The programs for it are looked for.
    Looking(Slot<Result<Plan, Missing>>),
    /// Step number so and so of the plan runs in the terminal.
    Building(Box<Plan>, usize),
    /// A command says where the program is that was built.
    Finding {
        plan: Box<Plan>,
        found: Slot<Option<String>>,
        _command: Held,
    },
    /// The program runs in the terminal.
    Running,
    /// It is debugged.
    Debugging(Box<Plan>, Box<Session>),
    /// The debugger has gone, and the program in the terminal is about to end
    /// as well, by then at the latest.
    Closing(End, Instant),
    Ended(End),
}

/// A program from the press of the button to the next one.
#[derive(Debug)]
struct Run {
    /// By which its news comes.
    number: u64,
    start: Start,
    is_debugged: bool,
    /// The command that runs in the terminal now.
    shown: String,
    stage: Stage,
    /// Whether the user wants it to end, and until when the debugger has time
    /// for that.
    is_stopped: bool,
    stop_by: Option<Instant>,
}

impl Run {
    const fn has_ended(&self) -> bool {
        matches!(self.stage, Stage::Ended(_))
    }

    fn session(&self) -> Option<&Session> {
        match &self.stage {
            Stage::Debugging(_, session) => Some(session),
            _ => None,
        }
    }

    fn session_mut(&mut self) -> Option<&mut Session> {
        match &mut self.stage {
            Stage::Debugging(_, session) => Some(session),
            _ => None,
        }
    }
}

/// What runs or is debugged, and what can be started.
#[derive(Debug, Default)]
pub(super) struct Running {
    pub(super) starts: Starts,
    page: Page,
    lists: Lists,
    values: Values,
    run: Option<Run>,
    /// How often the breakpoints had changed when the debugger learned of them
    /// last.
    points_seen: u64,
}

impl Running {
    /// The program that is debugged.
    fn session(&self) -> Option<&Session> {
        self.run.as_ref()?.session()
    }

    /// The last run, if it has not ended.
    fn active(&self) -> Option<&Run> {
        self.run.as_ref().filter(|run| !run.has_ended())
    }

    /// Ends what runs, because the window closed.
    pub(super) fn end(&mut self) {
        self.run = None;
    }
}

/// Why nothing of a language can be debugged.
pub(super) const NO_DEBUGGER: (&str, &str) = (
    "No debugger is available for this language.",
    "Für diese Sprache ist kein Debugger verfügbar.",
);

impl Workspace {
    /// The commands that start a program and have it go on; `None` for every
    /// other one, otherwise whether anything changed.
    pub(super) fn run_command(
        &mut self,
        command: Command,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        Some(match command {
            Command::Run => self.start_run(false, viewport, platform),
            Command::Debug => self.start_run(true, viewport, platform),
            Command::Stop => self.stop_run(),
            Command::Resume => self.step_run(Step::Resume),
            Command::StepOver => self.step_run(Step::Over),
            Command::StepInto => self.step_run(Step::Into),
            Command::StepOut => self.step_run(Step::Out),
            // It waits for a text that is still being read.
            Command::ToggleBreakpoint if self.active_text().is_none() => return None,
            Command::ToggleBreakpoint => self.toggle_breakpoint(None, platform),
            Command::RemoveBreakpoints => self.remove_breakpoints(platform),
            Command::AddDebugger => self.add_debugger(platform),
            Command::ToggleDebugger => self.toggle_run(),
            Command::ChooseRun(index) => self.choose_start(index),
            Command::EditRuns => self.edit_runs(platform),
            _ => return None,
        })
    }

    /// Whether `command`, one of those, can do something now.
    pub(super) fn can_run_command(&self, command: Command) -> bool {
        match command {
            Command::Run => self.running.starts.current().is_some(),
            Command::Debug => { self.running.starts.current() }
                .is_some_and(|start| self.editor.borrow().can_debug(start)),
            Command::Stop => self.running.active().is_some(),
            Command::Resume | Command::StepOver | Command::StepInto | Command::StepOut => {
                self.is_standing()
            }
            Command::ToggleBreakpoint => self.takes_breakpoints() && self.keys == Keys::Text,
            Command::RemoveBreakpoints => !self.editor.borrow().breakpoints.is_empty(),
            Command::EditRuns => self.usual_folder().is_some(),
            Command::AddDebugger => self.editor.borrow().settings.debuggers_folder().is_some(),
            _ => true,
        }
    }

    /// Whether a program stands and waits for a step.
    pub(super) fn is_standing(&self) -> bool {
        let session = self.running.session();
        session.is_some_and(|session| session.standing().is_some())
    }

    /// Shows the panel with `page`. Whoever has the keys keeps them.
    fn show_run(&mut self, page: Page) {
        self.running.page = page;
        self.show_lower(Lower::Run);
        self.follow_page_of_run();
    }

    /// Has the terminal of the program show when its page does.
    pub(super) fn follow_page_of_run(&mut self) {
        let shows = self.shows(Lower::Run) && self.running.page == Page::Output;
        self.show_output(shows);
    }

    /// Shows the panel with the keys, or hides it when it shows.
    pub(super) fn toggle_run(&mut self) -> bool {
        if self.shows(Lower::Run) {
            return self.hide_lower();
        }
        self.show_run(self.running.page);
        self.enter_lower();
        true
    }

    /// Starts what the title bar names, with a debugger or without. What runs
    /// already ends for it, after a question when it is something else.
    fn start_run(
        &mut self,
        is_debugged: bool,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        if self.waits_for_starts(is_debugged) {
            return true;
        }
        let command = if is_debugged {
            Command::Debug
        } else {
            Command::Run
        };
        let Some(start) = self.running.starts.current().cloned() else {
            return false;
        };
        // What runs ends last, once nothing speaks against the start.
        if !self.can_run_command(command)
            || !self.may_start(&start, platform)
            || !self.may_replace(&start, platform)
        {
            return false;
        }
        // The program works with what the user sees.
        for index in 0..self.tabs.len() {
            let is_ready = {
                let document = self.tabs[index].doc();
                let has_file = document.view.path.is_some() && document.outside.is_none();
                document.view.modified && has_file
            };
            if is_ready {
                self.start_save(index, platform);
            }
        }
        let number = self.editor.borrow_mut().next_id();
        let name = start.name.clone();
        self.running.run = Some(Run {
            number,
            start,
            is_debugged,
            shown: String::new(),
            stage: Stage::Saving,
            is_stopped: false,
            stop_by: None,
        });
        self.begin_output(&name, viewport);
        self.show_run(if is_debugged {
            Page::Debugger
        } else {
            Page::Output
        });
        true
    }

    /// Whether what runs may end for `start`; it has then.
    fn may_replace(&mut self, start: &Start, platform: &mut dyn Platform) -> bool {
        let Some(run) = self.running.active() else {
            return true;
        };
        if !run.start.is_like(start) {
            let language = self.language;
            let (old, new) = (
                language.quoted(&run.start.name),
                language.quoted(&start.name),
            );
            let english = format!("Stop {old} and start {new}?\n\n{old} is still running.");
            let german = format!(
                "{old} beenden und {new} starten?\n\
                 \n\
                 {old} wird noch ausgeführt."
            );
            let question = language.pick(&english, &german);
            let action = language.pick("Stop", "Beenden");
            let cancel = language.pick("Cancel", "Abbrechen");
            if !platform.confirm(&question, &action, &cancel) {
                return false;
            }
        }
        // The terminal and the debugger end with what holds them.
        self.running.run = None;
        true
    }

    /// Ends what runs; a second time without waiting for the debugger.
    fn stop_run(&mut self) -> bool {
        let Some(run) = self.running.run.as_mut().filter(|run| !run.has_ended()) else {
            return false;
        };
        run.is_stopped = true;
        match &mut run.stage {
            Stage::Saving | Stage::Looking(_) | Stage::Finding { .. } => {
                run.stage = Stage::Ended(End::Stopped);
                self.finish_run(&End::Stopped);
            }
            Stage::Building(..) | Stage::Running | Stage::Closing(..) => self.end_output(),
            Stage::Debugging(_, session) => {
                let was_asked = session.is_leaving();
                session.leave();
                let now = Instant::now();
                run.stop_by = Some(if was_asked { now } else { now + GRACE });
            }
            Stage::Ended(_) => {}
        }
        true
    }

    fn step_run(&mut self, step: Step) -> bool {
        let session = self.running.run.as_mut().and_then(Run::session_mut);
        session.is_some_and(|session| session.step(step))
    }

    /// Goes on with what was begun, as far as nothing has to be waited for.
    /// Runs after every event; returns whether the window changed.
    pub(super) fn follow_run(&mut self, viewport: &Viewport, platform: &mut dyn Platform) -> bool {
        let mut changed = self.follow_starts(viewport, platform);
        if let Some(is_debugged) = self.take_waiting_start() {
            changed |= self.start_run(is_debugged, viewport, platform);
        }
        self.tell_points();
        // Nothing that it does asks what runs.
        let Some(mut run) = self.running.run.take() else {
            return changed;
        };
        while self.go_on(&mut run, viewport, platform) {
            changed = true;
        }
        self.running.run = Some(run);
        self.follow_page_of_run();
        self.follow_stand();
        changed
    }

    /// Has the place where a program stands go along with what the user changes in the texts
    /// meanwhile. Such a change has the window drawn anyway.
    fn follow_stand(&mut self) {
        let Some(session) = self.running.run.as_mut().and_then(Run::session_mut) else {
            return;
        };
        let editor = self.editor.borrow();
        for document in editor.documents() {
            let document = document.borrow();
            if let Some(path) = document.view.path.as_ref().filter(|_| document.is_text()) {
                session.follow_text(path, &document.view);
            }
        }
    }

    /// Whether a text is on its way to its file.
    fn is_writing(&self) -> bool {
        let editor = self.editor.borrow();
        let mut documents = editor.documents();
        documents.any(|document| document.borrow().saving.is_some())
    }

    /// Takes `run` to its next stage or handles its news; returns whether there
    /// was something to do.
    fn go_on(&mut self, run: &mut Run, viewport: &Viewport, platform: &mut dyn Platform) -> bool {
        // The terminal of what runs has ended, with this number.
        let ended = self.output_end();
        let stage = match &mut run.stage {
            Stage::Ended(_) => return false,
            Stage::Saving => {
                if self.is_writing() {
                    return false;
                }
                self.look_for_programs(run, platform)
            }
            Stage::Looking(slot) => match slot.take() {
                None => return false,
                Some(Ok(plan)) => self.begin_step(run, Box::new(plan), 0, viewport, platform),
                Some(Err(missing)) => self.tell_missing(run, missing, viewport, platform),
            },
            Stage::Building(plan, step) => {
                let Some(code) = ended else {
                    return false;
                };
                if code == Some(0) && !run.is_stopped {
                    let (plan, step) = (plan.clone(), *step + 1);
                    self.begin_step(run, plan, step, viewport, platform)
                } else {
                    Stage::Ended(if run.is_stopped {
                        End::Stopped
                    } else {
                        // What the compiler says is in the terminal.
                        self.show_run(Page::Output);
                        End::NotBuilt
                    })
                }
            }
            Stage::Finding { plan, found, .. } => match found.take() {
                None => return false,
                Some(found) => {
                    let plan = plan.clone();
                    self.begin_debugger(run, plan, found.as_deref(), viewport, platform)
                }
            },
            Stage::Running => {
                let Some(code) = ended else {
                    return false;
                };
                Stage::Ended(if run.is_stopped {
                    End::Stopped
                } else {
                    End::Code(code.map(i64::from))
                })
            }
            Stage::Debugging(..) => match self.debug_on(run, viewport, platform) {
                (changed, None) => return changed,
                (_, Some(end)) if self.has_program_in_output() => {
                    Stage::Closing(end, Instant::now() + LAST)
                }
                (_, Some(end)) => Stage::Ended(end),
            },
            Stage::Closing(end, by) => {
                if ended.is_none() {
                    if *by > Instant::now() {
                        return false;
                    }
                    // Without its debugger nobody else ends it.
                    self.end_output();
                }
                // The debugger does not always say the number.
                let code = ended.flatten().map(i64::from);
                Stage::Ended(match end {
                    End::Code(None) => End::Code(code),
                    end => end.clone(),
                })
            }
        };
        if let Stage::Ended(end) = &stage {
            self.finish_run(end);
        }
        run.stage = stage;
        true
    }

    /// Looks for the programs of `run` on a thread.
    fn look_for_programs(&self, run: &Run, platform: &mut dyn Platform) -> Stage {
        let environment = self.environment(platform);
        let (known, folder) = {
            let editor = self.editor.borrow();
            let settings = &editor.settings;
            (settings.debuggers().to_vec(), settings.debuggers_folder())
        };
        let root = self.near_folder().unwrap_or_default();
        let is_macos = platform.has_keys_of_macos();
        let (start, is_debugged) = (run.start.clone(), run.is_debugged);
        Stage::Looking(Slot::of(Event::Run(run.number), platform, move || {
            let around = Surroundings {
                root,
                environment: environment(),
                debuggers: folder,
                is_macos,
            };
            Plan::new(start, around, &known, is_debugged)
        }))
    }

    /// Begins step `step` of `plan`, or the debugger behind the last one.
    fn begin_step(
        &mut self,
        run: &mut Run,
        plan: Box<Plan>,
        step: usize,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Stage {
        let Some(order) = plan.step(step) else {
            return self.find_program(run, plan, viewport, platform);
        };
        let name = (run.start.name.as_str(), &order);
        let (folder, variables) = (plan.folder().to_path_buf(), plan.variables());
        run.shown.clone_from(&order.shown);
        match self.run_in_output(name, &folder, variables, viewport, platform) {
            Ok(()) if step + 1 == plan.steps.len() && !run.is_debugged => Stage::Running,
            Ok(()) => Stage::Building(plan, step),
            Err(error) => Stage::Ended(End::Failed(self.not_started(&order.shown, &error))),
        }
    }

    /// Why `what` did not start.
    fn not_started(&self, what: &str, error: &SystemError) -> String {
        let english = format!("{what} could not be started:");
        let german = format!("{what} konnte nicht gestartet werden:");
        error.after(&self.language.pick(&english, &german), self.language)
    }

    /// Asks where the program is that was built, where that has to be asked.
    fn find_program(
        &mut self,
        run: &Run,
        plan: Box<Plan>,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Stage {
        let Some(order) = &plan.find else {
            return self.begin_debugger(run, plan, None, viewport, platform);
        };
        let command = (order.program.as_path(), order.arguments.as_slice());
        let started = start_with_pipes(command, plan.folder(), &plan.variables(), platform);
        let crate::terminal::Running {
            mut output,
            errors,
            program,
            ..
        } = match started {
            Ok(running) => running,
            Err(error) => {
                return Stage::Ended(End::Failed(self.not_started(&order.shown, &error)));
            }
        };
        let found = Slot::of(Event::Run(run.number), platform, move || {
            // It would wait for somebody who reads what else it says.
            let errors = errors.map(|mut errors| {
                std::thread::spawn(move || std::io::copy(&mut errors, &mut std::io::sink()))
            });
            let mut answer = Vec::new();
            let _ = output.by_ref().take(ANSWER).read_to_end(&mut answer);
            let _ = std::io::copy(&mut output, &mut std::io::sink());
            drop(errors);
            found_in(&String::from_utf8_lossy(&answer))
        });
        Stage::Finding {
            plan,
            found,
            _command: Held(program),
        }
    }

    /// Starts the debugger of `plan`, which is to start the program that was
    /// `found`.
    fn begin_debugger(
        &mut self,
        run: &Run,
        plan: Box<Plan>,
        found: Option<&str>,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Stage {
        let failed = |reason: String| Stage::Ended(End::Failed(reason));
        if plan.find.is_some() && found.is_none() {
            let nothing = self.language.pick(
                "The built program was not found.",
                "Das erstellte Programm wurde nicht gefunden.",
            );
            return failed(nothing.into_owned());
        }
        let Some((debugger, order)) = plan.debugger.clone() else {
            return failed(String::new());
        };
        let sender = platform.sender();
        let number = run.number;
        let tell: Arc<dyn Fn() + Send + Sync> = Arc::new(move || sender(Event::Run(number)));
        let connector = platform.connector();
        let own = Arc::clone(&tell);
        let own = move || own();
        let variables = plan.variables();
        let started = if debugger.has_terminal {
            let name = (run.start.name.as_str(), &order);
            let folder = plan.folder().to_path_buf();
            let begun = self.run_in_output(name, &folder, variables, viewport, platform);
            begun.map(|()| None)
        } else {
            let command = (order.program.as_path(), order.arguments.as_slice());
            start_with_pipes(command, plan.folder(), &variables, platform).map(Some)
        };
        let running = match started {
            Ok(running) => running,
            Err(error) => return failed(self.not_started(&debugger.name, &error)),
        };
        let mut program = None;
        let line = match (running, plan.address()) {
            (Some(running), None) => {
                program = Some(running.program);
                Line::over_pipes((running.output, running.input), running.errors, own)
            }
            (Some(running), Some(address)) => {
                program = Some(running.program);
                let aside = std::iter::once(running.output).chain(running.errors);
                Line::over(Arc::clone(&connector), address, aside.collect(), own)
            }
            (None, address) => {
                let address = address.unwrap_or(Address::Port(0));
                Line::over(Arc::clone(&connector), address, Vec::new(), own)
            }
        };
        let line = match line {
            Ok(line) => line,
            Err(error) => return failed(self.not_started(&debugger.name, &error.into())),
        };
        let lines = Lines {
            names: (debugger.name.clone(), self.language.tag()),
            address: plan.address(),
            connector,
            tell,
        };
        let points = self.points_for(&debugger.languages);
        let session = Session::new(lines, line, program, plan.begin(found), points);
        Stage::Debugging(plan, Box::new(session))
    }

    /// The breakpoints in the files of these languages.
    fn points_for(&mut self, languages: &[String]) -> Vec<client::FilePoints> {
        let breakpoints = &self.editor.borrow().breakpoints;
        self.running.points_seen = breakpoints.revision();
        let mut points = breakpoints.all();
        points.retain(|file| {
            let language = FileLanguage::detect(&file.path, "");
            let is_known = languages.iter().any(|known| *known == language.id());
            // One whose name says nothing can be of any language.
            is_known || language == FileLanguage::PlainText
        });
        points
    }

    /// Tells the debugger of breakpoints that the user set or took away.
    fn tell_points(&mut self) {
        let revision = self.editor.borrow().breakpoints.revision();
        if self.running.points_seen == revision || self.running.session().is_none() {
            return;
        }
        let run = self.running.run.as_ref();
        let languages = run.and_then(|run| match &run.stage {
            Stage::Debugging(plan, _) => Some(plan.debugger.as_ref()?.0.languages.clone()),
            _ => None,
        });
        let points = self.points_for(&languages.unwrap_or_default());
        if let Some(session) = self.running.run.as_mut().and_then(Run::session_mut) {
            session.set_points(points);
        }
    }

    /// Does what the debugger of `run` wants; returns whether that changed the
    /// window, and how the run ended if it did.
    fn debug_on(
        &mut self,
        run: &mut Run,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> (bool, Option<End>) {
        let now = Instant::now();
        let is_late = run.stop_by.is_some_and(|by| by <= now);
        let Stage::Debugging(plan, session) = &mut run.stage else {
            return (false, None);
        };
        let mut wishes = session.take();
        // Once the program has ended by itself, the debugger has as long to go
        // as after a stop.
        if session.is_leaving() && run.stop_by.is_none() {
            run.stop_by = Some(now + GRACE);
        }
        let ended = if run.is_stopped {
            End::Stopped
        } else {
            End::Code(session.code)
        };
        let (has_gone_on, other) = session.forget_stand(now);
        wishes.extend(other);
        let changed = session.has_changed() | has_gone_on;
        for wish in wishes {
            match wish {
                Wish::Terminal(talk, wanted) => {
                    let number = wanted.number;
                    let started = self.start_wanted(plan, wanted, viewport, platform);
                    session.started(talk, number, started);
                }
                Wish::Show { by_step } => {
                    let stand = session.standing();
                    let call = stand.and_then(|stand| stand.calls.get(stand.chosen));
                    let place = call.and_then(|call| Some((call.path.clone()?, call.line)));
                    if let Some((path, line)) = place {
                        self.show_place(&path, line, viewport, platform);
                    }
                    // Whoever hides the panel while they step wants to see more
                    // of the text.
                    if !by_step {
                        self.show_run(Page::Debugger);
                    }
                }
                Wish::Say(voice, text) => self.say(voice, &text),
                // Whoever stopped it did not want it to begin.
                Wish::Failed { .. } | Wish::Broken(_) if run.is_stopped => {
                    return (true, Some(End::Stopped));
                }
                Wish::Broken(reason) => {
                    let (english, german) = (
                        "The debugger ended unexpectedly",
                        "Der Debugger wurde unerwartet beendet",
                    );
                    let mut told = self.language.pick(english, german).into_owned();
                    if !reason.is_empty() {
                        told = format!("{told}: {reason}");
                    }
                    return (true, Some(End::Failed(told)));
                }
                Wish::Failed {
                    reason,
                    is_there: true,
                } => return (true, Some(End::Failed(reason))),
                Wish::Failed {
                    reason,
                    is_there: false,
                } => {
                    let name = plan
                        .debugger
                        .as_ref()
                        .map(|(debugger, _)| debugger.name.clone());
                    let missing = (name.unwrap_or_default(), plan.source());
                    let folder = plan.root().to_path_buf();
                    let end =
                        self.offer_debugger(missing, Some(&reason), folder, viewport, platform);
                    return (true, Some(end));
                }
                Wish::Ended => return (true, Some(ended)),
            }
        }
        if is_late {
            // It did not go by itself, so it goes with what holds it.
            self.end_output();
            return (true, Some(ended));
        }
        // Where the debugger runs the program itself in the terminal, it can end
        // there before anybody talked to it.
        let has_terminal = plan
            .debugger
            .as_ref()
            .is_some_and(|(own, _)| own.has_terminal);
        let ended = self.output_end();
        if let Some(code) = ended.filter(|_| has_terminal && !session.has_begun) {
            self.show_run(Page::Output);
            return (true, Some(End::Code(code.map(i64::from))));
        }
        (changed, None)
    }

    /// Starts in the terminal what a debugger `wanted` there.
    fn start_wanted(
        &mut self,
        plan: &Plan,
        wanted: InTerminal,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Result<(), String> {
        let shown = command::shown(&wanted.command);
        let mut words = wanted.command.into_iter();
        let program = words.next().unwrap_or_default();
        let found = plan.find_named(&program);
        let order = Order {
            program: found.unwrap_or_else(|| PathBuf::from(&program)),
            arguments: words.collect(),
            shown,
        };
        let folder = if wanted.folder.as_os_str().is_empty() {
            plan.folder().to_path_buf()
        } else {
            wanted.folder
        };
        let mut variables = plan.variables();
        variables.extend(wanted.variables);
        let name = (plan.start.name.as_str(), &order);
        self.run_in_output(name, &folder, variables, viewport, platform)
            .map_err(|error| error.message(self.language).into_owned())
    }

    /// Writes what the program or the debugger says into the terminal. What the
    /// debugger says of itself has no place beside a program that writes there.
    fn say(&self, voice: Voice, text: &str) {
        let has_program = self.has_program_in_output();
        let color = match voice {
            Voice::Program => "",
            Voice::Errors => "\x1B[31m",
            Voice::Debugger if has_program => return,
            Voice::Debugger => "\x1B[2m",
        };
        if color.is_empty() {
            self.say_in_output(text);
        } else {
            self.say_in_output(&format!("{color}{text}\x1B[0m"));
        }
    }

    /// Shows `line` of the file at `path`, counted from one, where the program
    /// stands, and gives the text the keys, unless somebody works in the panel.
    fn show_place(
        &mut self,
        path: &Path,
        line: usize,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) {
        let keys = self.keys;
        let in_panel = keys == Keys::Lower && self.shows(Lower::Run) && !self.shows_output();
        if self.show_path(path).is_err() {
            return;
        }
        if in_panel {
            self.keys = keys;
        }
        self.show_wanted(Wanted::Line(line), viewport);
        if !self.has_focus {
            platform.raise_window(self.id);
        }
    }

    /// A run has ended like this: its output says so below what the program
    /// wrote, and shows in the place of the calls and the variables, which have
    /// gone with the program.
    fn finish_run(&mut self, end: &End) {
        self.running.page = Page::Output;
        let text = self.end_text(end);
        let closes = self
            .language
            .pick("Press Enter to close.", "Mit Enter schließen.");
        self.finish_output(&format!("{text} {closes}"));
    }

    /// How a run ended, as a sentence.
    fn end_text(&self, end: &End) -> String {
        let pick = |english: &str, german: &str| self.language.pick(english, german).into_owned();
        match end {
            End::Code(None | Some(0)) => pick("Process finished.", "Prozess beendet."),
            End::Code(Some(code)) => pick(
                &format!("Process finished with exit code {code}."),
                &format!("Prozess mit Exitcode {code} beendet."),
            ),
            End::Stopped => pick("Process stopped.", "Prozess abgebrochen."),
            End::NotBuilt => pick("Build failed.", "Build fehlgeschlagen."),
            End::Failed(reason) => reason.clone(),
        }
    }

    /// Tells what is missing for `run`, and offers what brings it.
    fn tell_missing(
        &mut self,
        run: &Run,
        missing: Missing,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Stage {
        let pick = |english: &str, german: &str| self.language.pick(english, german).into_owned();
        let folder = self.near_folder();
        let folder = folder.unwrap_or_else(|| run.start.folder.clone());
        let text = match missing {
            Missing::Program(names, source) => {
                let told = self.programs_lack(&names);
                let absent = Absent {
                    told: told.clone(),
                    source,
                };
                self.offer_absent(absent, folder, viewport, platform);
                return Stage::Ended(End::Failed(told));
            }
            Missing::Debugger(name, source) => {
                let end = self.offer_debugger((name, source), None, folder, viewport, platform);
                return Stage::Ended(end);
            }
            Missing::Named(name, program) => self.named_lacks(&name, &program),
            Missing::Language => pick(NO_DEBUGGER.0, NO_DEBUGGER.1),
            Missing::System(reason) => reason,
        };
        platform.show_error(&text);
        Stage::Ended(End::Failed(text))
    }

    /// What to say when none of the programs `names` is there.
    pub(super) fn programs_lack(&self, names: &[String]) -> String {
        let (english, german) = if let [name] = names {
            let name = self.language.quoted(name);
            (
                format!("{name} was not found. It is not installed or not in PATH."),
                format!(
                    "{name} wurde nicht gefunden. Das Programm ist nicht installiert oder nicht \
                     im PATH."
                ),
            )
        } else {
            let names = names.join(", ");
            (
                format!("None of these programs was found in PATH: {names}."),
                format!("Keines dieser Programme wurde im PATH gefunden: {names}."),
            )
        };
        self.language.pick(&english, &german).into_owned()
    }

    /// Says that a debugger is missing or, with a `reason`, that it did not
    /// start, and with the user's word puts the command that installs it into a
    /// terminal, or names the page where it is.
    fn offer_debugger(
        &mut self,
        (name, source): (String, Source),
        reason: Option<&str>,
        folder: PathBuf,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> End {
        let told = self.debugger_lacks(&name, reason);
        let absent = Absent {
            told: told.clone(),
            source,
        };
        self.offer_absent(absent, folder, viewport, platform);
        End::Failed(told)
    }

    /// What to say of the debugger `name` that is not there or, for a `reason`,
    /// did not start.
    fn debugger_lacks(&self, name: &str, reason: Option<&str>) -> String {
        // Of a module nobody knows that it is missing until its language says
        // so, and what that says stands in the output.
        const ABSENT: [&str; 3] = ["no module", "cannot find", "not found"];
        let is_absent = |reason: &&str| {
            let reason = reason.to_lowercase();
            ABSENT.iter().any(|sign| reason.contains(sign))
        };
        let (english, german) = match reason.filter(|reason| !is_absent(reason)) {
            None => (
                format!("The debugger {name} is not installed."),
                format!("Der Debugger {name} ist nicht installiert."),
            ),
            Some("") => (
                format!("The debugger {name} could not be started."),
                format!("Der Debugger {name} konnte nicht gestartet werden."),
            ),
            Some(reason) => (
                format!("The debugger {name} could not be started: {reason}"),
                format!("Der Debugger {name} konnte nicht gestartet werden: {reason}"),
            ),
        };
        self.language.pick(&english, &german).into_owned()
    }

    /// How long it takes until something has to be done for what runs.
    pub(super) fn run_wait(&self, now: Instant) -> Option<Duration> {
        let run = self.running.run.as_ref()?;
        let by = match &run.stage {
            Stage::Closing(_, by) => Some(*by),
            Stage::Debugging(..) => run.stop_by,
            _ => None,
        };
        let stop = by.map(|by| by.saturating_duration_since(now));
        let stand = run.session().and_then(|session| session.wait(now));
        stop.into_iter().chain(stand).min()
    }

    /// What the panel says of the program.
    fn run_text(&self) -> String {
        let pick = |english: &str, german: &str| self.language.pick(english, german).into_owned();
        let with = |text: String, what: &str| format!("{text}: {what}");
        let Some(run) = &self.running.run else {
            return pick(
                "No active debug session. The Debug button starts the program.",
                "Keine aktive Debugsitzung. Die Schaltfläche Debuggen startet das Programm.",
            );
        };
        match &run.stage {
            Stage::Ended(end) => self.end_text(end),
            _ if run.is_stopped => pick("Stopping", "Wird beendet"),
            Stage::Saving | Stage::Looking(_) => pick("Starting", "Wird gestartet"),
            Stage::Building(..) => with(pick("Building", "Build läuft"), &run.shown),
            Stage::Finding { .. } => pick("Building", "Build läuft"),
            Stage::Running => with(pick("Running", "Wird ausgeführt"), &run.shown),
            Stage::Closing(..) => pick("Running", "Wird ausgeführt"),
            Stage::Debugging(_, session) => {
                let line = |stand: &session::Stand| {
                    let call = stand.calls.get(stand.chosen);
                    call.map(|call| call.line).filter(|line| *line > 0)
                };
                let trouble = session.stand().map(|stand| stand.trouble.as_str());
                let with_trouble = |text: String| match trouble {
                    None | Some("") => text,
                    Some(trouble) => with(text, &command::open_to_see(trouble)),
                };
                match session.stand().map(line) {
                    Some(Some(line)) => with_trouble(pick(
                        &format!("Paused at line {line}"),
                        &format!("Angehalten in Zeile {line}"),
                    )),
                    Some(None) => with_trouble(pick("Paused", "Angehalten")),
                    None if session.has_begun => pick("Running", "Wird ausgeführt"),
                    None => pick("Starting", "Wird gestartet"),
                }
            }
        }
    }
}

/// Starts `program` with its `arguments` in `folder` with pipes, and with what
/// `variables` change.
pub(super) fn start_with_pipes(
    (program, arguments): (&Path, &[String]),
    folder: &Path,
    variables: &[(String, Option<String>)],
    platform: &mut dyn Platform,
) -> Result<crate::terminal::Running, SystemError> {
    let arguments: Vec<_> = arguments.iter().map(std::ffi::OsString::from).collect();
    platform.start(&Launch {
        program,
        arguments: &arguments,
        is_shell: false,
        folder: Some(folder),
        variables,
        size: None,
    })
}
