//! A program that is debugged, as the window sees it: what the debugger tells
//! and wants, the calls in which the program stands and the tree of their
//! variables.
//!
//! Usually there is one talk with the debugger. That of JavaScript asks for
//! another one, over a line of its own, for each process of the program, and
//! the one that stopped last is the one that shows and that a step is for. The
//! others that stand wait for their turn.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::debug::client::{
    Client, FilePoints, Frame, InTerminal, Kind, News, Scope, Step, Variable, Voice,
};
use crate::debug::line::{Address, Connector, Line};
use crate::json::Json;
use crate::terminal::Program;
use crate::view::TextView;
use crate::workspace::breakpoints::Followed;
use crate::workspace::running::beside::is_same;

/// How long the place of the last stand still shows after a step: most are at
/// the next line long before that, and nothing flickers.
const LINGER: Duration = Duration::from_millis(200);

/// How long the window waits at the most for a debugger that it leaves, and in which steps.
const PARTING: Duration = Duration::from_millis(if cfg!(test) { 0 } else { 500 });
const LOOK: Duration = Duration::from_millis(5);

/// What stands between the names of a path in the tree.
const BELOW: char = '\u{1}';

/// What the window does for a debugger.
#[derive(Debug, PartialEq)]
pub(super) enum Wish {
    /// Starts this program in the terminal and says so with
    /// [`Session::started`], to the talk with this number.
    Terminal(u64, InTerminal),
    /// Shows the place where the program stands.
    Show {
        /// Whether it stands there after a step and not at a breakpoint.
        by_step: bool,
    },
    /// Shows a text of the program or of the debugger.
    Say(Voice, String),
    /// Tells that the program did not start, and why; the debugger is not
    /// there at all when it never greeted.
    Failed {
        /// What the debugger says of it.
        reason: String,
        /// Whether it ever greeted.
        is_there: bool,
    },
    /// Tells that the debugger itself ended in the middle of its work, and its last words.
    Broken(String),
    /// The program has ended, and the debugger has gone.
    Ended,
}

/// A talk with the line that it goes over.
#[derive(Debug)]
struct Talk {
    number: u64,
    client: Client,
    line: Line,
    has_left: bool,
    /// Whether its program stopped last because of a step, and the error that stopped it.
    stopped: (bool, String),
}

/// Where a program stands.
#[derive(Clone, Debug, Default)]
pub(super) struct Stand {
    /// The talk that it was told in.
    talk: u64,
    /// The calls, the innermost one first.
    pub(super) calls: Vec<Frame>,
    /// The place of the innermost one of the user's own, and of the one whose
    /// variables show.
    pub(super) own: usize,
    pub(super) chosen: usize,
    pub(super) variables: Variables,
    /// Whether it stands because of a step, and the error that stopped it.
    by_step: bool,
    pub(super) trouble: String,
    /// Since when the program goes on.
    left: Option<Instant>,
    /// The lines of the calls, which go along with what the user changes above them, and
    /// the versions of the texts that they are of.
    lines: Vec<Followed>,
    seen: HashMap<PathBuf, u64>,
}

impl Stand {
    /// Has the calls in the file at `path` go along with its text in `view`.
    fn follow(&mut self, path: &Path, view: &TextView) {
        let version = view.text_version();
        if self.seen.get(path) == Some(&version) {
            return;
        }
        self.seen.insert(path.to_owned(), version);
        for (call, line) in self.calls.iter_mut().zip(&mut self.lines) {
            let is_there = |own: &Path| call.line > 0 && is_same(own, path);
            if call.path.as_deref().is_some_and(is_there)
                && let Some(now) = line.follow(view)
            {
                call.line = now + 1;
            }
        }
    }
}

/// The variables of a call as a tree.
#[derive(Clone, Debug, Default)]
pub(super) struct Variables {
    scopes: Vec<Scope>,
    /// What is in a group or a variable, by its reference.
    parts: HashMap<i64, Vec<Variable>>,
    /// What was asked for and has not come.
    asked: HashSet<i64>,
    /// The paths of the variables that are open, over all steps.
    open: HashSet<String>,
    /// The values of the last stand in the same call, by their paths.
    before: Option<HashMap<String, String>>,
}

/// A row of the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Row {
    pub(super) depth: usize,
    pub(super) name: String,
    pub(super) value: String,
    pub(super) kind: String,
    /// What is in it, zero for nothing.
    reference: i64,
    pub(super) is_open: bool,
    /// Whether the last step gave it this value.
    pub(super) is_fresh: bool,
    path: String,
}

impl Row {
    pub(super) const fn has_parts(&self) -> bool {
        self.reference != 0
    }
}

impl Variables {
    /// Whether the variables of `scope`, number `index`, stand in the tree
    /// themselves and not below its name.
    const fn is_flat(index: usize, scope: &Scope) -> bool {
        scope.is_local || index == 0
    }

    /// The rows that show.
    pub(super) fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        for (index, scope) in self.scopes.iter().enumerate() {
            if Self::is_flat(index, scope) {
                self.add(scope.reference, 0, &scope.name, &mut rows);
                continue;
            }
            let is_open = self.open.contains(&scope.name);
            rows.push(Row {
                depth: 0,
                name: scope.name.clone(),
                value: String::new(),
                kind: String::new(),
                reference: scope.reference,
                is_open,
                is_fresh: false,
                path: scope.name.clone(),
            });
            if is_open {
                self.add(scope.reference, 1, &scope.name, &mut rows);
            }
        }
        rows
    }

    /// Adds what is in `reference`, whose path is `above`, to `rows`.
    fn add(&self, reference: i64, depth: usize, above: &str, rows: &mut Vec<Row>) {
        let parts = self.parts.get(&reference).into_iter().flatten();
        let mut names: HashMap<&str, usize> = HashMap::new();
        for variable in parts {
            // Two can have one name, such as those that hide each other.
            let count = names.entry(&variable.name).or_default();
            *count += 1;
            let path = format!("{above}{BELOW}{}{BELOW}{count}", variable.name);
            let has_value = !variable.value.is_empty();
            let before = self.before.as_ref();
            let is_open = variable.reference != 0 && self.open.contains(&path);
            rows.push(Row {
                depth,
                name: variable.name.clone(),
                value: variable.value.clone(),
                kind: variable.kind.clone(),
                reference: variable.reference,
                is_open,
                is_fresh: has_value
                    && before.is_some_and(|before| before.get(&path) != Some(&variable.value)),
                path: path.clone(),
            });
            // Nothing is deeper than what somebody opened, so this ends.
            if is_open {
                self.add(variable.reference, depth + 1, &path, rows);
            }
        }
    }

    /// The variables of the call itself, with their values.
    pub(super) fn own(&self) -> impl Iterator<Item = &Variable> {
        let scopes = self.scopes.iter().enumerate();
        let flat = scopes.filter(|(index, scope)| Self::is_flat(*index, scope));
        let parts = flat.filter_map(|(_, scope)| self.parts.get(&scope.reference));
        parts.flatten()
    }

    /// What has to be asked for so that every open one has its parts.
    fn wanted(&mut self) -> Vec<i64> {
        let flat = self.scopes.iter().enumerate();
        let flat = flat.filter(|(index, scope)| Self::is_flat(*index, scope));
        let mut wanted: Vec<i64> = flat.map(|(_, scope)| scope.reference).collect();
        wanted.extend(
            self.rows()
                .iter()
                .filter(|row| row.is_open)
                .map(|row| row.reference),
        );
        wanted.retain(|reference| {
            *reference != 0 && !self.parts.contains_key(reference) && self.asked.insert(*reference)
        });
        wanted
    }

    /// The values by their paths, for the next stand.
    fn values(&self) -> HashMap<String, String> {
        let rows = self.rows().into_iter();
        rows.map(|row| (row.path, row.value)).collect()
    }
}

/// What a session needs to open a line.
pub(super) struct Lines {
    /// What the debugger goes by, and the tag of the language of the interface.
    pub(super) names: (String, &'static str),
    /// Where the debugger waits for further talks.
    pub(super) address: Option<Address>,
    pub(super) connector: Connector,
    /// Tells the window of news, from any thread.
    pub(super) tell: Arc<dyn Fn() + Send + Sync>,
}

impl std::fmt::Debug for Lines {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut lines = formatter.debug_struct("Lines");
        lines.field("names", &self.names);
        lines.field("address", &self.address);
        lines.finish_non_exhaustive()
    }
}

/// A program that is debugged.
#[derive(Debug)]
pub(super) struct Session {
    lines: Lines,
    talks: Vec<Talk>,
    /// The number of the last talk.
    last: u64,
    /// The debugger, if it is a program of its own.
    debugger: Option<Held>,
    /// The breakpoints that it knows, and for each file what the talks say of
    /// its lines.
    points: Vec<FilePoints>,
    found: HashMap<PathBuf, Vec<Found>>,
    stand: Option<Stand>,
    /// Where other processes of the program stand, the one that stopped last at the end.
    waiting: Vec<Stand>,
    /// Whether anything came since somebody asked for that, and how often
    /// anything changed.
    has_changed: bool,
    changes: u64,
    /// Whether the program runs or stands, and has not ended.
    pub(super) has_begun: bool,
    /// Whether the debugger had it started in the terminal, where it says
    /// itself what it has to.
    has_terminal: bool,
    /// The number that it ended with.
    pub(super) code: Option<i64>,
    /// Whether the debugger was asked to go.
    is_leaving: bool,
    has_ended: bool,
}

/// What a talk says of the breakpoint on a line. Each process of a program has files of its
/// own, and one that never loads a file finds nothing in it.
#[derive(Clone, Copy, Debug)]
struct Found {
    line: usize,
    talk: u64,
    has_code: bool,
}

/// A program that ends with this.
pub(super) struct Held(pub(super) Arc<dyn Program>);

impl std::fmt::Debug for Held {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Held")
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.0.end();
    }
}

/// The line of `said`, the last words of a debugger, that says why it ended:
/// the last one that speaks of an error, or else the last one.
fn why(said: &str) -> &str {
    const SIGNS: [&str; 7] = [
        "error",
        "no module",
        "not found",
        "cannot",
        "no such",
        "refused",
        "denied",
    ];
    let lines = said.lines().rev().map(str::trim);
    let mut lines = lines.filter(|line| !line.is_empty()).peekable();
    let last = lines.peek().copied().unwrap_or_default();
    let is_reason = |line: &&str| {
        let line = line.to_lowercase();
        SIGNS.iter().any(|sign| line.contains(sign))
    };
    lines.find(is_reason).unwrap_or(last)
}

impl Drop for Session {
    /// The window goes while the program runs or stands. On macOS a debugger that is ended
    /// then leaves the program to its breakpoints, and the system reports that it crashed.
    /// One at the end of a pipe ends the program and itself once nobody has the other end,
    /// for which it gets a moment. One that waits at an address does not notice.
    fn drop(&mut self) {
        self.talks.clear();
        let is_at_pipe = cfg!(target_os = "macos") && self.lines.address.is_none();
        let Some(Held(debugger)) = self.debugger.as_ref().filter(|_| is_at_pipe) else {
            return;
        };
        let begun = Instant::now();
        while debugger.code().is_none() && begun.elapsed() < PARTING {
            std::thread::sleep(LOOK);
        }
    }
}

impl Session {
    /// Begins the talk over `line` with a debugger that is to start a program
    /// as `start` says, with breakpoints at `points`.
    pub(super) fn new(
        lines: Lines,
        line: Line,
        debugger: Option<Arc<dyn Program>>,
        start: (Kind, Json),
        points: Vec<FilePoints>,
    ) -> Self {
        let mut session = Self {
            lines,
            talks: Vec::new(),
            last: 0,
            debugger: debugger.map(Held),
            points,
            found: HashMap::new(),
            stand: None,
            waiting: Vec::new(),
            has_changed: false,
            changes: 0,
            has_begun: false,
            has_terminal: false,
            code: None,
            is_leaving: false,
            has_ended: false,
        };
        session.add(line, start);
        session
    }

    fn add(&mut self, line: Line, start: (Kind, Json)) {
        let (name, language) = &self.lines.names;
        let client = Client::new(name, language, start, self.points.clone());
        self.last += 1;
        self.talks.push(Talk {
            number: self.last,
            client,
            line,
            has_left: false,
            stopped: (false, String::new()),
        });
        self.send();
    }

    /// Sends what the talks have to say.
    fn send(&mut self) {
        for talk in &mut self.talks {
            talk.line.send(&talk.client.take_out());
        }
    }

    /// Where the program stands.
    pub(super) const fn stand(&self) -> Option<&Stand> {
        self.stand.as_ref()
    }

    /// Has the place where the program stands go along with the text in `view` of the file
    /// at `path`.
    pub(super) fn follow_text(&mut self, path: &Path, view: &TextView) {
        for stand in self.stand.iter_mut().chain(&mut self.waiting) {
            stand.follow(path, view);
        }
    }

    /// The same while it does not go on.
    pub(super) fn standing(&self) -> Option<&Stand> {
        self.stand.as_ref().filter(|stand| stand.left.is_none())
    }

    /// Whether the debugger that runs knows no code for the breakpoint on
    /// `line` of the file at `path`, counted from one.
    pub(super) fn is_unfound(&self, path: &Path, line: usize) -> bool {
        let states = self.found.get(path).into_iter().flatten();
        let mut states = states.filter(|own| own.line == line).peekable();
        self.has_begun && states.peek().is_some() && !states.any(|own| own.has_code)
    }

    /// Takes what has come over the lines; returns what the window has to do.
    pub(super) fn take(&mut self) -> Vec<Wish> {
        let mut wishes = Vec::new();
        for number in self
            .talks
            .iter()
            .map(|talk| talk.number)
            .collect::<Vec<_>>()
        {
            let Some(talk) = self.talk(number) else {
                continue;
            };
            // Before the messages, so that none that come between are lost.
            let has_ended = talk.line.has_ended();
            let mut news = Vec::new();
            let messages = talk.line.take();
            for message in &messages {
                news.extend(talk.client.receive(message));
            }
            self.has_changed |= !messages.is_empty();
            self.changes += u64::from(!messages.is_empty());
            for news in news {
                self.take_news(number, news, &mut wishes);
            }
            if has_ended {
                self.line_ended(number, &mut wishes);
            }
        }
        self.send();
        self.talks.retain(|talk| !talk.has_left);
        if self.talks.is_empty() && !self.has_ended {
            self.end(&mut wishes);
        }
        wishes
    }

    /// How often anything changed, which tells one stand from another.
    pub(super) const fn changes(&self) -> u64 {
        self.changes
    }

    /// Whether anything came since this was asked last.
    pub(super) const fn has_changed(&mut self) -> bool {
        std::mem::replace(&mut self.has_changed, false)
    }

    fn talk(&mut self, number: u64) -> Option<&mut Talk> {
        self.talks.iter_mut().find(|talk| talk.number == number)
    }

    fn end(&mut self, wishes: &mut Vec<Wish>) {
        self.has_ended = true;
        self.has_begun = false;
        self.stand = None;
        self.waiting.clear();
        self.debugger = None;
        self.talks.clear();
        wishes.push(Wish::Ended);
    }

    /// The line of talk `number` has ended, whoever ended it.
    fn line_ended(&mut self, number: u64, wishes: &mut Vec<Wish>) {
        let Some(talk) = self.talk(number) else {
            return;
        };
        let was_there = talk.client.has_greeted();
        let said = talk.line.aside();
        talk.has_left = true;
        let reason = why(&said).to_owned();
        if !was_there && !self.has_begun {
            wishes.push(Wish::Say(Voice::Errors, format!("{said}\n")));
            wishes.push(Wish::Failed {
                reason,
                is_there: false,
            });
        } else if was_there && !self.is_leaving && self.code.is_none() && self.is_first(number) {
            // It said nothing of an end of the program, so it is the debugger that ended.
            wishes.push(Wish::Say(Voice::Errors, format!("{said}\n")));
            wishes.push(Wish::Broken(reason));
        } else {
            self.runs_again(number);
        }
    }

    /// Whether talk `number` is the first one, which is about all of the program.
    fn is_first(&self, number: u64) -> bool {
        self.talks.first().is_some_and(|talk| talk.number == number)
    }

    fn take_news(&mut self, number: u64, news: News, wishes: &mut Vec<Wish>) {
        match news {
            News::Runs => self.has_begun = true,
            // Its calls come next.
            News::Stopped { by_step, trouble } => {
                self.has_begun = true;
                if let Some(talk) = self.talk(number) {
                    talk.stopped = (by_step, trouble);
                }
            }
            News::Continued => self.runs_again(number),
            News::Refused(reason) => wishes.push(Wish::Say(Voice::Errors, format!("{reason}\n"))),
            News::Calls(calls) => self.stands(number, calls, wishes),
            News::Scopes(call, scopes) => {
                if let Some(stand) = self.stand.as_mut().filter(|stand| {
                    stand.talk == number
                        && stand
                            .calls
                            .get(stand.chosen)
                            .is_some_and(|own| own.id == call)
                }) {
                    stand.variables.scopes = scopes;
                    stand.variables.parts.clear();
                    stand.variables.asked.clear();
                }
                self.ask_parts();
            }
            News::Variables(reference, variables) => {
                if let Some(stand) = self.stand.as_mut().filter(|stand| stand.talk == number) {
                    stand.variables.parts.insert(reference, variables);
                }
                self.ask_parts();
            }
            News::Points(path, states) => {
                let known = self.found.entry(path).or_default();
                let is_new = |own: &Found| states.iter().any(|(line, _)| *line == own.line);
                known.retain(|own| own.talk != number || !is_new(own));
                known.extend(states.into_iter().map(|(line, has_code)| Found {
                    line,
                    talk: number,
                    has_code,
                }));
            }
            // Some debuggers hand on what the terminal shows already.
            News::Says(..) if self.has_terminal => {}
            News::Says(voice, text) => wishes.push(Wish::Say(voice, text)),
            News::RunInTerminal(wanted) => wishes.push(Wish::Terminal(number, wanted)),
            News::Another(wish, kind, configuration) => {
                self.begin_another(number, wish, kind, configuration);
            }
            News::Failed(reason) => {
                wishes.push(Wish::Failed {
                    reason,
                    is_there: true,
                });
                self.leave();
            }
            News::Exited(code) => self.code = Some(code),
            News::Ended => {
                if self.is_first(number) {
                    self.stand = None;
                    self.waiting.clear();
                    self.leave();
                } else if let Some(talk) = self.talk(number) {
                    talk.client.leave();
                    self.runs_again(number);
                }
            }
            News::Left => {
                if let Some(talk) = self.talk(number) {
                    talk.has_left = true;
                }
                self.runs_again(number);
            }
        }
    }

    /// The program stands in `calls`: the place of the innermost one of the
    /// user's own shows.
    fn stands(&mut self, talk: u64, calls: Vec<Frame>, wishes: &mut Vec<Wish>) {
        let is_own = |call: &Frame| call.path.is_some() && !call.is_foreign;
        let has_file = |call: &Frame| call.path.is_some();
        let chosen = calls.iter().position(is_own);
        let own = chosen
            .or_else(|| calls.iter().position(has_file))
            .unwrap_or(0);
        // Another process that stands waits until this one goes on.
        let is_other = |stand: &mut Stand| stand.talk != talk && stand.left.is_none();
        self.waiting.extend(self.stand.take_if(is_other));
        let place = self.waiting.iter().position(|stand| stand.talk == talk);
        let last = place.map(|place| self.waiting.remove(place));
        let last = last.or_else(|| self.stand.take()).unwrap_or_default();
        let stopped = self.talk(talk).map(|talk| talk.stopped.clone());
        let (by_step, trouble) = stopped.unwrap_or_default();
        // The values can be compared within the same call only.
        let call = |stand: &Stand| {
            let call = stand.calls.get(stand.chosen)?;
            Some((call.name.clone(), stand.calls.len() - stand.chosen))
        };
        let lines = calls.iter().map(|call| call.line.saturating_sub(1));
        let mut stand = Stand {
            talk,
            lines: lines.map(Followed::new).collect(),
            seen: HashMap::new(),
            calls,
            own,
            chosen: own,
            variables: Variables {
                open: last.variables.open.clone(),
                ..Variables::default()
            },
            by_step,
            trouble,
            left: None,
        };
        if call(&last).is_some() && call(&last) == call(&stand) {
            stand.variables.before = Some(last.variables.values());
        }
        self.stand = Some(stand);
        self.ask_scopes();
        wishes.push(Wish::Show { by_step });
    }

    fn ask_scopes(&mut self) {
        let Some(stand) = &self.stand else {
            return;
        };
        let (number, call) = (
            stand.talk,
            stand.calls.get(stand.chosen).map(|call| call.id),
        );
        if let Some((talk, call)) = self.talk(number).zip(call) {
            talk.client.ask_scopes(call);
        }
        self.send();
    }

    /// Asks for the parts of what is open and has none yet.
    fn ask_parts(&mut self) {
        let Some(stand) = &mut self.stand else {
            return;
        };
        let (number, wanted) = (stand.talk, stand.variables.wanted());
        if let Some(talk) = self.talk(number) {
            for reference in wanted {
                talk.client.ask_variables(reference);
            }
        }
        self.send();
    }

    /// Opens another talk, which the one with `number` asked for with `wish`.
    fn begin_another(&mut self, number: u64, wish: i64, kind: Kind, configuration: Json) {
        let tell = Arc::clone(&self.lines.tell);
        let connector = Arc::clone(&self.lines.connector);
        // The child of a Python program waits at a port of its own, on this
        // computer like every other one.
        let own = configuration.get("connect").get("port").as_integer();
        let own = own.and_then(|port| u16::try_from(port).ok());
        let address = own
            .map(Address::Port)
            .or_else(|| self.lines.address.clone());
        let line = address.map(|own| Line::over(connector, own, Vec::new(), move || tell()));
        let line = line.unwrap_or_else(|| Err(io::ErrorKind::Unsupported.into()));
        let answer = match &line {
            Ok(_) => Ok(Json::object([])),
            Err(error) => Err(error.to_string()),
        };
        if let Some(talk) = self.talk(number) {
            talk.client.answer(wish, "startDebugging", answer);
        }
        if let Ok(line) = line {
            self.add(line, (kind, configuration));
        }
    }

    /// Says to talk `number` what came of the program that it wanted to have
    /// started with the wish `wish`.
    pub(super) fn started(&mut self, number: u64, wish: i64, outcome: Result<(), String>) {
        self.has_terminal |= outcome.is_ok();
        if let Some(talk) = self.talk(number) {
            let outcome = outcome.map(|()| Json::object([]));
            talk.client.answer(wish, "runInTerminal", outcome);
        }
        self.send();
    }

    /// Has the program go on; returns whether it stood.
    pub(super) fn step(&mut self, step: Step) -> bool {
        let Some(number) = self.standing().map(|stand| stand.talk) else {
            return false;
        };
        if let Some(talk) = self.talk(number) {
            talk.client.step(step);
        }
        self.go_on();
        self.send();
        true
    }

    fn go_on(&mut self) {
        if let Some(stand) = &mut self.stand {
            stand.left.get_or_insert_with(Instant::now);
        }
    }

    /// The process of talk `number` goes on or is gone, whether it shows or waits.
    fn runs_again(&mut self, number: u64) {
        self.waiting.retain(|stand| stand.talk != number);
        if self
            .stand
            .as_ref()
            .is_some_and(|stand| stand.talk == number)
        {
            self.go_on();
        }
    }

    /// Lets go of the last stand once the program runs for a while, and shows where another
    /// process of it stands. Returns whether anything of that shows, and what the window has
    /// to do for the other one.
    pub(super) fn forget_stand(&mut self, now: Instant) -> (bool, Option<Wish>) {
        let is_old = |stand: &mut Stand| {
            let left = stand.left;
            left.is_some_and(|left| now.saturating_duration_since(left) >= LINGER)
        };
        if self.stand.take_if(is_old).is_none() {
            return (false, None);
        }
        self.stand = self.waiting.pop();
        let other = self.stand.as_ref();
        self.changes += 1;
        (
            true,
            other.map(|stand| Wish::Show {
                by_step: stand.by_step,
            }),
        )
    }

    /// How long it takes until then.
    pub(super) fn wait(&self, now: Instant) -> Option<Duration> {
        let left = self.stand.as_ref()?.left?;
        Some((left + LINGER).saturating_duration_since(now))
    }

    /// Shows the variables of call `index`; returns whether there is such a
    /// one.
    pub(super) fn choose_call(&mut self, index: usize) -> bool {
        let Some(stand) = self.stand.as_mut().filter(|stand| stand.left.is_none()) else {
            return false;
        };
        if index >= stand.calls.len() {
            return false;
        }
        if stand.chosen != index {
            self.changes += 1;
            stand.chosen = index;
            stand.variables = Variables {
                open: std::mem::take(&mut stand.variables.open),
                ..Variables::default()
            };
            self.ask_scopes();
        }
        true
    }

    /// Opens the variable in `row` or closes it; returns whether it has parts.
    pub(super) fn toggle(&mut self, row: usize) -> bool {
        let Some(stand) = &mut self.stand else {
            return false;
        };
        let rows = stand.variables.rows();
        let Some(row) = rows.into_iter().nth(row).filter(Row::has_parts) else {
            return false;
        };
        let open = &mut stand.variables.open;
        if !open.remove(&row.path) {
            open.insert(row.path);
        }
        if stand.left.is_none() {
            self.ask_parts();
        }
        true
    }

    /// Tells the debugger of the breakpoints as they are now, for the files
    /// where they are others than it knows.
    pub(super) fn set_points(&mut self, points: Vec<FilePoints>) {
        let none = |known: &FilePoints| FilePoints {
            path: known.path.clone(),
            lines: Vec::new(),
        };
        let is_gone = |known: &&FilePoints| points.iter().all(|new| new.path != known.path);
        let gone: Vec<FilePoints> = self.points.iter().filter(is_gone).map(none).collect();
        let changed = points
            .iter()
            .filter(|new| !self.points.contains(new))
            .cloned();
        for file in gone.into_iter().chain(changed) {
            self.found.remove(&file.path);
            for talk in &mut self.talks {
                talk.client.set_points(&file);
            }
        }
        self.points = points;
        self.send();
    }

    /// Whether the debugger has nothing more to do than to go.
    pub(super) const fn is_leaving(&self) -> bool {
        self.is_leaving
    }

    /// Asks the debugger to end the program and to go.
    pub(super) fn leave(&mut self) {
        self.is_leaving = true;
        for talk in self.talks.iter_mut().rev() {
            talk.client.leave();
        }
        self.send();
    }
}

#[cfg(test)]
mod tests;
