//! A debugger as a test plays it: it hears what the editor says and answers
//! what the test has it answer.

use std::io::{PipeReader, PipeWriter, Read, Write};
use std::sync::mpsc::{self, Receiver};

use super::line::Ends;
use super::wire::{Decoder, encode};
use crate::json::Json;
use crate::testing::LONGEST;

/// The end of a line that a test holds.
pub(crate) struct Peer {
    /// What the editor said, from a thread that listens, so that a test does
    /// not wait for ever for what never comes.
    heard: Receiver<Json>,
    to_editor: PipeWriter,
    last: i64,
}

pub(crate) fn json(text: &str) -> Json {
    Json::read(text).unwrap_or_else(|| panic!("no JSON: {text}"))
}

impl Peer {
    /// A debugger with the ends of its line for the editor.
    pub(crate) fn new() -> (Self, Ends) {
        let (from_editor, writer) = std::io::pipe().expect("a pipe");
        let (reader, to_editor) = std::io::pipe().expect("a pipe");
        let peer = Self::over(from_editor, to_editor);
        (peer, (Box::new(reader), Box::new(writer)))
    }

    /// One over pipes that are there already.
    pub(crate) fn over(mut from_editor: PipeReader, to_editor: PipeWriter) -> Self {
        let (tells, heard) = mpsc::channel();
        std::thread::spawn(move || {
            let mut decoder = Decoder::default();
            let mut bytes = [0; 4096];
            while let Ok(count @ 1..) = from_editor.read(&mut bytes) {
                for message in decoder.feed(&bytes[..count]) {
                    if tells.send(message).is_err() {
                        return;
                    }
                }
            }
        });
        Self {
            heard,
            to_editor,
            last: 0,
        }
    }

    /// The next message of the editor.
    pub(crate) fn hears(&mut self) -> Json {
        let heard = self.heard.recv_timeout(LONGEST);
        heard.unwrap_or_else(|why| panic!("the editor says nothing: {why}"))
    }

    /// The next message, which asks for `command`: its number and its
    /// arguments.
    pub(crate) fn asked(&mut self, command: &str) -> (i64, Json) {
        let message = self.hears();
        assert_eq!(message.get("command").as_text(), Some(command), "{message}");
        let number = message.get("seq").as_integer().expect("a number");
        (number, message.get("arguments").clone())
    }

    fn says(&mut self, mut message: Json) {
        self.last += 1;
        message.set("seq", self.last.into());
        self.to_editor.write_all(&encode(&message)).expect("a line");
    }

    /// Answers request `number` with `body`.
    pub(crate) fn answers(&mut self, number: i64, body: &str) {
        self.says(Json::object([
            ("type", "response".into()),
            ("request_seq", number.into()),
            ("success", true.into()),
            ("body", json(body)),
        ]));
    }

    /// Refuses it, for this reason.
    pub(crate) fn refuses(&mut self, number: i64, reason: &str) {
        self.says(Json::object([
            ("type", "response".into()),
            ("request_seq", number.into()),
            ("success", false.into()),
            ("message", reason.into()),
        ]));
    }

    /// Hears `command` and answers with `body`; returns its arguments.
    pub(crate) fn serves(&mut self, command: &str, body: &str) -> Json {
        let (number, arguments) = self.asked(command);
        self.answers(number, body);
        arguments
    }

    pub(crate) fn tells(&mut self, event: &str, body: &str) {
        self.says(Json::object([
            ("type", "event".into()),
            ("event", event.into()),
            ("body", json(body)),
        ]));
    }

    /// Wants `command` from the editor.
    pub(crate) fn wants(&mut self, command: &str, arguments: &str) {
        self.says(Json::object([
            ("type", "request".into()),
            ("command", command.into()),
            ("arguments", json(arguments)),
        ]));
    }

    /// Greets, hears the start and the breakpoints, and has the program run;
    /// returns what it was told to start.
    pub(crate) fn begins(&mut self) -> Json {
        self.begins_as("launch")
    }

    /// The same for a talk that begins with `command`.
    pub(crate) fn begins_as(&mut self, command: &str) -> Json {
        self.serves("initialize", r#"{"supportsConfigurationDoneRequest":true}"#);
        let (start, arguments) = self.asked(command);
        self.tells("initialized", "{}");
        loop {
            let message = self.hears();
            let number = message.get("seq").as_integer().expect("a number");
            match message.get("command").as_text() {
                Some("setBreakpoints") => {
                    let points = message.get("arguments").get("breakpoints").items();
                    let state = |_| json(r#"{"verified":true}"#);
                    let states: Vec<Json> = points.iter().map(state).collect();
                    let body = Json::object([("breakpoints", states.into())]);
                    self.answers(number, &body.to_string());
                }
                Some("configurationDone") => {
                    self.answers(number, "{}");
                    self.answers(start, "{}");
                    return arguments;
                }
                other => panic!("{other:?}"),
            }
        }
    }

    /// Stops the program in these calls, each with its name, its file and its
    /// line, and hears that the variables of the first one are asked for: the
    /// number of that.
    pub(crate) fn stops(&mut self, calls: &[(&str, &str, i64)]) -> i64 {
        self.tells("stopped", r#"{"reason":"breakpoint","threadId":1}"#);
        let frame = |(id, (name, path, line)): (i64, &(&str, &str, i64))| {
            Json::object([
                ("id", id.into()),
                ("name", (*name).into()),
                ("line", (*line).into()),
                ("source", Json::object([("path", (*path).into())])),
            ])
        };
        let frames: Vec<Json> = (1..).zip(calls).map(frame).collect();
        let body = Json::object([("stackFrames", frames.into())]);
        self.serves("stackTrace", &body.to_string());
        self.asked("scopes").0
    }

    /// Says that the call has one group of variables, which are these.
    pub(crate) fn shows(&mut self, scopes: i64, variables: &str) {
        self.answers(
            scopes,
            r#"{"scopes":[{"name":"Locals","variablesReference":100}]}"#,
        );
        self.serves("variables", variables);
    }
}
