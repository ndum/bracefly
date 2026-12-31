//! One talk with a debugger by the Debug Adapter Protocol: what is asked in
//! which order, and what the answers and the news of the debugger mean. It
//! neither reads nor writes anything itself; whoever has it sends what it
//! wants to say and hands it what comes back.
//!
//! The debuggers differ in when they say that they are ready for the
//! breakpoints, right after the greeting or only after the start of the
//! program, and in when they answer that start. So the start is asked for
//! right after the greeting, the breakpoints go out when the debugger says that
//! it is ready, and nothing waits for the answer to the start.

use std::path::{Path, PathBuf};

use crate::json::Json;

/// The most calls that are asked for at once.
const CALLS: usize = 200;

/// How a program comes to the debugger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// The debugger starts it.
    Launch,
    /// It runs already.
    Attach,
}

/// The breakpoints of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FilePoints {
    pub(crate) path: PathBuf,
    /// Their lines, counted from one.
    pub(crate) lines: Vec<usize>,
}

/// A call that a program is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Frame {
    pub(crate) id: i64,
    pub(crate) name: String,
    /// The file of its code, if that has one.
    pub(crate) path: Option<PathBuf>,
    /// The line that runs, counted from one.
    pub(crate) line: usize,
    /// Whether it is no code of the user's, as far as the debugger tells.
    pub(crate) is_foreign: bool,
}

/// A group of the variables of a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Scope {
    pub(crate) name: String,
    pub(crate) reference: i64,
    /// Whether they are those of the call itself, as far as the debugger tells.
    pub(crate) is_local: bool,
}

/// A variable, or a part of the value of one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Variable {
    pub(crate) name: String,
    pub(crate) value: String,
    /// Its type, as the language writes it; empty when the debugger tells
    /// none.
    pub(crate) kind: String,
    /// What its parts are asked for by; zero when it has none.
    pub(crate) reference: i64,
}

/// Where a text comes from that a program or its debugger says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Voice {
    Program,
    Errors,
    Debugger,
}

/// A program that the debugger wants to have started in a terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct InTerminal {
    /// By which it is answered.
    pub(crate) number: i64,
    pub(crate) folder: PathBuf,
    pub(crate) command: Vec<String>,
    /// The variables that it gets, without a value those that it is not to
    /// have.
    pub(crate) variables: Vec<(String, Option<String>)>,
}

/// What a debugger tells.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum News {
    /// The breakpoints are set and the program runs.
    Runs,
    /// The program stands.
    Stopped {
        /// Whether that is the end of a step.
        by_step: bool,
        /// The error that stopped it, in the words of the debugger; empty
        /// without one.
        trouble: String,
    },
    /// It goes on, though nobody here asked for that.
    Continued,
    /// It does not go on, though somebody asked for that, and why. Its calls come next.
    Refused(String),
    /// The calls that it stands in, the innermost one first.
    Calls(Vec<Frame>),
    /// The groups of the variables of the call with this number.
    Scopes(i64, Vec<Scope>),
    /// What was asked for by this reference.
    Variables(i64, Vec<Variable>),
    /// Whether the debugger found code for the breakpoints on these lines of a
    /// file.
    Points(PathBuf, Vec<(usize, bool)>),
    /// The program or the debugger says something.
    Says(Voice, String),
    RunInTerminal(InTerminal),
    /// Another talk is wanted over a connection of its own, for a part of the
    /// program such as a process of Node: the number to answer it by, and how
    /// it begins.
    Another(i64, Kind, Json),
    /// The program could not be started, and why.
    Failed(String),
    /// The program ended with this number.
    Exited(i64),
    /// There is nothing more to debug.
    Ended,
    /// The debugger has taken leave.
    Left,
}

/// How a program goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// To the next breakpoint.
    Resume,
    /// To the next line, over what it calls.
    Over,
    /// Into what the line calls.
    Into,
    /// Out of the call that it is in.
    Out,
}

/// What an answer is to.
#[derive(Clone, Debug, PartialEq)]
enum Asked {
    Greeting,
    Start,
    /// The breakpoints of a file on these lines.
    Points(PathBuf, Vec<usize>),
    Threads,
    Calls,
    Scopes(i64),
    Variables(i64),
    /// How the program is to go on.
    Step,
    Leave,
    /// Something whose answer says nothing.
    Other,
}

/// How far the talk has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Phase {
    /// The debugger has not greeted back.
    Greeting,
    /// It was asked to start the program.
    Started,
    /// It gets the breakpoints.
    Setting,
    Running,
}

/// A talk.
#[derive(Debug)]
pub(crate) struct Client {
    phase: Phase,
    /// How the program is started.
    start: (Kind, Json),
    /// What is to be sent, and the number of the last one.
    out: Vec<Json>,
    last: i64,
    /// What waits for an answer: its number, what it is, and in which turn it
    /// was asked.
    asked: Vec<(i64, Asked, u64)>,
    /// How often the program stopped or went on. An answer about one stand says
    /// nothing of the next.
    turn: u64,
    /// The thread that stopped last.
    thread: i64,
    points: Vec<FilePoints>,
    /// The breakpoints that the debugger knows by numbers.
    known: Vec<(i64, PathBuf, usize)>,
    /// Whether it said that it is ready before it greeted back.
    is_ready: bool,
    /// Whether it wants to hear when all breakpoints are set.
    wants_end: bool,
}

impl Client {
    /// Greets the debugger that calls itself `name`, which is to start a
    /// program as `start` says, with `points`. `language` is the tag of the
    /// language that its messages may have.
    pub(crate) fn new(
        name: &str,
        language: &str,
        start: (Kind, Json),
        points: Vec<FilePoints>,
    ) -> Self {
        let mut client = Self {
            phase: Phase::Greeting,
            start,
            out: Vec::new(),
            last: 0,
            asked: Vec::new(),
            turn: 0,
            thread: 0,
            points,
            known: Vec::new(),
            is_ready: false,
            wants_end: false,
        };
        let about = Json::object([
            ("clientID", "bracefly".into()),
            ("clientName", "Bracefly".into()),
            ("adapterID", name.into()),
            ("locale", language.into()),
            ("linesStartAt1", true.into()),
            ("columnsStartAt1", true.into()),
            ("pathFormat", "path".into()),
            ("supportsVariableType", true.into()),
            ("supportsRunInTerminalRequest", true.into()),
            ("supportsStartDebuggingRequest", true.into()),
        ]);
        client.ask("initialize", about, Asked::Greeting);
        client
    }

    /// Whether the debugger has greeted back.
    pub(crate) fn has_greeted(&self) -> bool {
        self.phase > Phase::Greeting
    }

    /// Takes what is to be sent.
    pub(crate) fn take_out(&mut self) -> Vec<Json> {
        std::mem::take(&mut self.out)
    }

    fn send(&mut self, kind: &str, fields: impl IntoIterator<Item = (&'static str, Json)>) -> i64 {
        self.last += 1;
        let mut message = Json::object([("seq", self.last.into()), ("type", kind.into())]);
        for (name, value) in fields {
            message.set(name, value);
        }
        self.out.push(message);
        self.last
    }

    fn ask(&mut self, command: &str, arguments: Json, what: Asked) {
        let number = self.send(
            "request",
            [("command", command.into()), ("arguments", arguments)],
        );
        self.asked.push((number, what, self.turn));
    }

    /// Answers a wish of the debugger with the number `number`.
    pub(crate) fn answer(&mut self, number: i64, command: &str, result: Result<Json, String>) {
        let mut fields = vec![
            ("request_seq", number.into()),
            ("command", command.into()),
            ("success", result.is_ok().into()),
        ];
        match result {
            Ok(body) => fields.push(("body", body)),
            Err(why) => fields.push(("message", why.into())),
        }
        self.send("response", fields);
    }

    /// Sets the breakpoints of a file in the place of those that it had.
    pub(crate) fn set_points(&mut self, points: &FilePoints) {
        self.points.retain(|known| known.path != points.path);
        if !points.lines.is_empty() {
            self.points.push(points.clone());
        }
        if self.phase >= Phase::Setting {
            self.send_points(points);
        }
    }

    fn send_points(&mut self, FilePoints { path, lines }: &FilePoints) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let source = Json::object([
            ("name", name.into_owned().into()),
            ("path", path.to_string_lossy().into_owned().into()),
        ]);
        let line = |line: &usize| Json::object([("line", (*line).into())]);
        let points: Vec<Json> = lines.iter().map(line).collect();
        let arguments = Json::object([
            ("source", source),
            ("breakpoints", points.into()),
            ("lines", lines.clone().into()),
            ("sourceModified", false.into()),
        ]);
        self.known.retain(|(_, known, _)| known != path);
        let what = Asked::Points(path.clone(), lines.clone());
        self.ask("setBreakpoints", arguments, what);
    }

    /// Has the program go on.
    pub(crate) fn step(&mut self, step: Step) {
        let command = match step {
            Step::Resume => "continue",
            Step::Over => "next",
            Step::Into => "stepIn",
            Step::Out => "stepOut",
        };
        self.turn += 1;
        let thread = Json::object([("threadId", self.thread.into())]);
        self.ask(command, thread, Asked::Step);
    }

    /// Asks for the groups of the variables of the call `frame`.
    pub(crate) fn ask_scopes(&mut self, frame: i64) {
        let arguments = Json::object([("frameId", frame.into())]);
        self.ask("scopes", arguments, Asked::Scopes(frame));
    }

    /// Asks for what is in the group or the variable with `reference`.
    pub(crate) fn ask_variables(&mut self, reference: i64) {
        let arguments = Json::object([("variablesReference", reference.into())]);
        self.ask("variables", arguments, Asked::Variables(reference));
    }

    /// Takes leave, and has the program end.
    pub(crate) fn leave(&mut self) {
        if self.asked.iter().any(|(_, what, _)| *what == Asked::Leave) {
            return;
        }
        let arguments = Json::object([
            ("restart", false.into()),
            ("terminateDebuggee", true.into()),
        ]);
        self.ask("disconnect", arguments, Asked::Leave);
    }

    /// Takes a message of the debugger in; returns what it tells.
    pub(crate) fn receive(&mut self, message: &Json) -> Vec<News> {
        match message.get("type").as_text() {
            Some("response") => self.take_answer(message),
            Some("event") => self.take_event(message),
            Some("request") => self.take_wish(message),
            _ => Vec::new(),
        }
    }

    fn take_answer(&mut self, message: &Json) -> Vec<News> {
        let number = message.get("request_seq").as_integer();
        let mut asked = self.asked.iter();
        let Some(place) = asked.position(|(own, _, _)| Some(*own) == number) else {
            return Vec::new();
        };
        let (_, what, turn) = self.asked.remove(place);
        let (body, is_done) = (message.get("body"), message.get("success").is_true());
        // What was asked about an earlier stand.
        let is_old = turn != self.turn;
        match what {
            Asked::Greeting | Asked::Start if !is_done => {
                return vec![News::Failed(reason(message))];
            }
            Asked::Greeting => {
                self.wants_end = body.get("supportsConfigurationDoneRequest").is_true();
                self.phase = Phase::Started;
                let (kind, arguments) = self.start.clone();
                let command = match kind {
                    Kind::Launch => "launch",
                    Kind::Attach => "attach",
                };
                self.ask(command, arguments, Asked::Start);
                if self.is_ready {
                    return self.set_all();
                }
            }
            Asked::Points(path, lines) => return self.take_points(path, &lines, body, is_done),
            Asked::Threads if !is_old => {
                let first = body.get("threads").items().first();
                if let Some(thread) = first.and_then(|thread| thread.get("id").as_integer()) {
                    self.thread = thread;
                    self.ask_calls();
                }
            }
            Asked::Calls if !is_old => {
                let calls = body.get("stackFrames").items().iter().map(frame);
                return vec![News::Calls(calls.collect())];
            }
            Asked::Scopes(call) if !is_old => {
                let scopes = body.get("scopes").items().iter().map(|scope| Scope {
                    name: text(scope, "name"),
                    reference: scope.get("variablesReference").as_integer().unwrap_or(0),
                    is_local: {
                        let hint = scope.get("presentationHint").as_text();
                        matches!(hint, Some("locals" | "arguments"))
                    },
                });
                return vec![News::Scopes(call, scopes.collect())];
            }
            Asked::Variables(reference) if !is_old => {
                let variables = body.get("variables").items().iter();
                let variables = variables.map(|variable| Variable {
                    name: text(variable, "name"),
                    value: text(variable, "value"),
                    kind: text(variable, "type"),
                    reference: variable.get("variablesReference").as_integer().unwrap_or(0),
                });
                return vec![News::Variables(reference, variables.collect())];
            }
            Asked::Step if !is_done && !is_old => {
                self.ask_calls();
                return vec![News::Refused(reason(message))];
            }
            Asked::Leave => return vec![News::Left],
            _ => {}
        }
        Vec::new()
    }

    /// Sends the breakpoints of all files, and says when that was all.
    fn set_all(&mut self) -> Vec<News> {
        self.phase = Phase::Setting;
        for points in self.points.clone() {
            self.send_points(&points);
        }
        self.end_setting()
    }

    /// Has the program begin once the debugger has taken every breakpoint.
    fn end_setting(&mut self) -> Vec<News> {
        let waits = |(_, what, _): &(i64, Asked, u64)| matches!(what, Asked::Points(..));
        if self.phase != Phase::Setting || self.asked.iter().any(waits) {
            return Vec::new();
        }
        self.phase = Phase::Running;
        if self.wants_end {
            self.ask("configurationDone", Json::object([]), Asked::Other);
        }
        vec![News::Runs]
    }

    fn take_points(
        &mut self,
        path: PathBuf,
        lines: &[usize],
        body: &Json,
        is_done: bool,
    ) -> Vec<News> {
        let states = body.get("breakpoints").items();
        let mut found = Vec::new();
        for (index, line) in lines.iter().enumerate() {
            let state = states.get(index).filter(|_| is_done);
            let is_set = state.is_some_and(|state| state.get("verified").is_true());
            if let Some(id) = state.and_then(|state| state.get("id").as_integer()) {
                self.known.push((id, path.clone(), *line));
            }
            found.push((*line, is_set));
        }
        let mut news = vec![News::Points(path, found)];
        news.extend(self.end_setting());
        news
    }

    fn ask_calls(&mut self) {
        let arguments = Json::object([
            ("threadId", self.thread.into()),
            ("startFrame", 0_usize.into()),
            ("levels", CALLS.into()),
        ]);
        self.ask("stackTrace", arguments, Asked::Calls);
    }

    fn take_event(&mut self, message: &Json) -> Vec<News> {
        let body = message.get("body");
        match message.get("event").as_text().unwrap_or_default() {
            "initialized" if self.phase == Phase::Greeting => self.is_ready = true,
            "initialized" if self.phase == Phase::Started => return self.set_all(),
            "stopped" => {
                self.turn += 1;
                if let Some(thread) = body.get("threadId").as_integer() {
                    self.thread = thread;
                    self.ask_calls();
                } else {
                    self.ask("threads", Json::object([]), Asked::Threads);
                }
                let reason = body.get("reason").as_text();
                let trouble = [text(body, "description"), text(body, "text")];
                let trouble = trouble.into_iter().filter(|part| !part.is_empty());
                let trouble = trouble.filter(|_| reason == Some("exception"));
                return vec![News::Stopped {
                    by_step: reason == Some("step"),
                    trouble: trouble.collect::<Vec<_>>().join(": "),
                }];
            }
            "continued" => {
                self.turn += 1;
                return vec![News::Continued];
            }
            "output" => {
                let category = body.get("category").as_text();
                let voice = match category {
                    // Numbers for whoever made the debugger.
                    Some("telemetry") => return Vec::new(),
                    Some("stdout") => Voice::Program,
                    Some("stderr" | "important") => Voice::Errors,
                    _ => Voice::Debugger,
                };
                let mut said = text(body, "output");
                // A notice by itself: what the program writes begins below it.
                if category == Some("important") && !said.ends_with('\n') {
                    said.push('\n');
                }
                return vec![News::Says(voice, said)];
            }
            "breakpoint" => {
                let point = body.get("breakpoint");
                let id = point.get("id").as_integer();
                let mut known = self.known.iter();
                if let Some((_, path, line)) = known.find(|(known, _, _)| Some(*known) == id) {
                    let is_set = point.get("verified").is_true();
                    let is_set = is_set && body.get("reason").as_text() != Some("removed");
                    return vec![News::Points(path.clone(), vec![(*line, is_set)])];
                }
            }
            "exited" => {
                let code = body.get("exitCode").as_integer();
                return code.map(News::Exited).into_iter().collect();
            }
            "terminated" => return vec![News::Ended],
            _ => {}
        }
        Vec::new()
    }

    fn take_wish(&mut self, message: &Json) -> Vec<News> {
        let number = message.get("seq").as_integer().unwrap_or(0);
        let (command, arguments) = (text(message, "command"), message.get("arguments"));
        match command.as_str() {
            "runInTerminal" => {
                let words = arguments.get("args").items().iter();
                let variables = arguments.get("env").fields().iter();
                let value = |value: &Json| value.as_text().map(str::to_owned);
                return vec![News::RunInTerminal(InTerminal {
                    number,
                    folder: PathBuf::from(text(arguments, "cwd")),
                    command: words.filter_map(value).collect(),
                    variables: variables
                        .map(|(name, own)| (name.clone(), value(own)))
                        .collect(),
                })];
            }
            "startDebugging" => {
                let kind = match arguments.get("request").as_text() {
                    Some("attach") => Kind::Attach,
                    _ => Kind::Launch,
                };
                let configuration = arguments.get("configuration").clone();
                return vec![News::Another(number, kind, configuration)];
            }
            _ => self.answer(number, &command, Err("not supported".to_owned())),
        }
        Vec::new()
    }
}

/// The text that `value` has for `name`; an empty one without it.
fn text(value: &Json, name: &str) -> String {
    value.get(name).as_text().unwrap_or_default().to_owned()
}

fn frame(call: &Json) -> Frame {
    let source = call.get("source");
    let hints = [call.get("presentationHint"), source.get("presentationHint")];
    let is_foreign =
        |hint: &Json| matches!(hint.as_text(), Some("label" | "subtle" | "deemphasize"));
    let path = source.get("path").as_text().filter(|path| !path.is_empty());
    let line = call.get("line").as_integer().unwrap_or(0);
    Frame {
        id: call.get("id").as_integer().unwrap_or(0),
        name: text(call, "name"),
        // One without a file has a number for its text instead.
        path: path.map(Path::new).map(Path::to_path_buf),
        line: usize::try_from(line).unwrap_or(0),
        is_foreign: hints.into_iter().any(is_foreign),
    }
}

/// Why the debugger did not do what it was asked for, in its own words.
fn reason(message: &Json) -> String {
    /// The most characters that show, and the most names in braces that stand for something.
    const LONGEST: usize = 4_000;
    const NAMES: usize = 50;
    let error = message.get("body").get("error");
    let variables = error.get("variables");
    let format = text(error, "format");
    let (mut why, mut rest) = (String::new(), format.as_str());
    // What stands for one of them can have braces as well, which mean themselves, and be as
    // long as anything.
    let cut = |value: &str| value.chars().take(LONGEST).collect::<String>();
    for _ in 0..NAMES {
        let Some((before, behind)) = rest.split_once('{') else {
            break;
        };
        let named = behind.split_once('}');
        let value = named.and_then(|(name, _)| variables.get(name).as_text());
        why.push_str(before);
        match value.zip(named) {
            Some((value, (_, behind))) => {
                why.push_str(&cut(value));
                rest = behind;
            }
            None => {
                why.push('{');
                rest = behind;
            }
        }
    }
    why.push_str(rest);
    if why.is_empty() {
        why = text(message, "message");
    }
    match why.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}\u{2026}", &why[..end]),
        None => why,
    }
}

#[cfg(test)]
mod tests;
