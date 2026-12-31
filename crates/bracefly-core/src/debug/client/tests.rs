use super::{Client, FilePoints, Frame, InTerminal, Kind, News, Scope, Step, Variable, Voice};
use crate::json::Json;
use std::path::PathBuf;

/// A debugger that says what a test wants.
struct Talk {
    client: Client,
    seq: i64,
}

fn json(text: &str) -> Json {
    Json::read(text).expect("JSON")
}

fn points(path: &str, lines: &[usize]) -> FilePoints {
    FilePoints {
        path: PathBuf::from(path),
        lines: lines.to_vec(),
    }
}

/// The news that the program stands, after a step or because of `trouble`.
fn stopped(by_step: bool, trouble: &str) -> News {
    News::Stopped {
        by_step,
        trouble: trouble.to_owned(),
    }
}

impl Talk {
    fn new(points: Vec<FilePoints>) -> Self {
        let start = (Kind::Launch, json(r#"{"program":"a.py"}"#));
        Self {
            client: Client::new("debugpy", "de", start, points),
            seq: 0,
        }
    }

    /// What the client says, as its commands with their arguments.
    fn said(&mut self) -> Vec<(String, Json)> {
        let out = self.client.take_out().into_iter();
        out.map(|message| {
            let command = message.get("command").as_text().expect("a command");
            (command.to_owned(), message.get("arguments").clone())
        })
        .collect()
    }

    /// The commands alone.
    fn commands(&mut self) -> Vec<String> {
        self.said()
            .into_iter()
            .map(|(command, _)| command)
            .collect()
    }

    /// Answers the last request of `command` with `body`.
    fn answers(&mut self, command: &str, body: &str) -> Vec<News> {
        self.answer(command, true, &format!(r#""body":{body}"#))
    }

    fn answer(&mut self, command: &str, is_done: bool, rest: &str) -> Vec<News> {
        let numbers = self.client.asked.iter();
        // The client gave the requests their numbers in turn.
        let number = numbers
            .map(|(number, _, _)| *number)
            .find(|number| self.asked_as(*number) == command);
        let number = number.unwrap_or_else(|| panic!("nothing asked with {command}"));
        self.seq += 1;
        let text = format!(
            r#"{{"seq":{},"type":"response","request_seq":{number},"command":"{command}","success":{is_done},{rest}}}"#,
            self.seq
        );
        self.client.receive(&json(&text))
    }

    /// The command of the request `number`, by what the client waits for.
    fn asked_as(&self, number: i64) -> &'static str {
        use super::Asked;
        let mut asked = self.client.asked.iter();
        let (_, what, _) = asked.find(|(own, _, _)| *own == number).expect("asked");
        match what {
            Asked::Greeting => "initialize",
            Asked::Start => "launch",
            Asked::Points(..) => "setBreakpoints",
            Asked::Threads => "threads",
            Asked::Calls => "stackTrace",
            Asked::Scopes(_) => "scopes",
            Asked::Variables(_) => "variables",
            Asked::Step => "step",
            Asked::Leave => "disconnect",
            Asked::Other => "other",
        }
    }

    fn tells(&mut self, event: &str, body: &str) -> Vec<News> {
        self.seq += 1;
        let text = format!(
            r#"{{"seq":{},"type":"event","event":"{event}","body":{body}}}"#,
            self.seq
        );
        self.client.receive(&json(&text))
    }

    /// Brings the talk to where the program runs.
    fn begin(&mut self) {
        self.answers("initialize", r#"{"supportsConfigurationDoneRequest":true}"#);
        self.tells("initialized", "{}");
        while self.commands().contains(&"setBreakpoints".to_owned()) {
            self.answers("setBreakpoints", r#"{"breakpoints":[]}"#);
        }
        self.client.take_out();
    }
}

#[test]
fn the_breakpoints_go_out_before_the_program_begins() {
    let mut talk = Talk::new(vec![points("/a.py", &[3, 17]), points("/b.py", &[1])]);
    let said = talk.said();
    assert_eq!(said[0].0, "initialize");
    assert_eq!(said[0].1.get("adapterID").as_text(), Some("debugpy"));
    assert_eq!(said[0].1.get("locale").as_text(), Some("de"));
    // debugpy: ready only after the start, which it answers at the end.
    assert!(
        talk.answers("initialize", r#"{"supportsConfigurationDoneRequest":true}"#)
            .is_empty()
    );
    let said = talk.said();
    assert_eq!((said[0].0.as_str(), said.len()), ("launch", 1));
    assert_eq!(said[0].1, json(r#"{"program":"a.py"}"#));
    assert!(talk.tells("initialized", "{}").is_empty());
    let said = talk.said();
    let names: Vec<&str> = said.iter().map(|(command, _)| command.as_str()).collect();
    assert_eq!(names, ["setBreakpoints", "setBreakpoints"]);
    assert_eq!(said[0].1.get("source").get("path").as_text(), Some("/a.py"));
    assert_eq!(
        said[0].1.get("breakpoints"),
        &json(r#"[{"line":3},{"line":17}]"#)
    );
    // The answer to one file, in which one line has no code.
    let news = talk.answers(
        "setBreakpoints",
        r#"{"breakpoints":[{"id":1,"verified":true},{"id":2,"verified":false}]}"#,
    );
    let file = PathBuf::from("/a.py");
    assert_eq!(
        news,
        [News::Points(file.clone(), vec![(3, true), (17, false)])]
    );
    assert!(talk.commands().is_empty(), "the other file is still open");
    let news = talk.answers("setBreakpoints", r#"{"breakpoints":[{"verified":true}]}"#);
    assert_eq!(news[1], News::Runs);
    assert_eq!(talk.commands(), ["configurationDone"]);
    assert!(talk.answers("launch", "null").is_empty());
    // Code for the other line came with a module.
    let body = r#"{"reason":"changed","breakpoint":{"id":2,"verified":true,"line":17}}"#;
    assert_eq!(
        talk.tells("breakpoint", body),
        [News::Points(file, vec![(17, true)])]
    );
    let body = r#"{"reason":"new","breakpoint":{"id":9,"verified":true}}"#;
    assert!(talk.tells("breakpoint", body).is_empty());
}

#[test]
fn a_debugger_can_be_ready_before_it_greets_and_need_no_end() {
    let mut talk = Talk::new(vec![points("/a.py", &[3])]);
    talk.client.take_out();
    assert!(talk.tells("initialized", "{}").is_empty());
    assert!(talk.commands().is_empty());
    talk.answers("initialize", "{}");
    assert_eq!(talk.commands(), ["launch", "setBreakpoints"]);
    // One that refuses them does not hold up the program.
    let news = talk.answer("setBreakpoints", false, r#""message":"no""#);
    assert_eq!(news[1], News::Runs);
    assert!(talk.commands().is_empty());
    // Without breakpoints there is nothing to wait for.
    let mut talk = Talk::new(Vec::new());
    talk.answers("initialize", "null");
    assert_eq!(talk.tells("initialized", "{}"), [News::Runs]);
    // A second time says nothing.
    assert!(talk.tells("initialized", "{}").is_empty());
}

#[test]
fn a_stop_brings_the_calls_and_their_variables() {
    let mut talk = Talk::new(Vec::new());
    talk.begin();
    let news = talk.tells("stopped", r#"{"reason":"breakpoint","threadId":7}"#);
    assert_eq!(news, [stopped(false, "")]);
    let said = talk.said();
    assert_eq!(said[0].0, "stackTrace");
    assert_eq!(said[0].1.get("threadId").as_integer(), Some(7));
    let news = talk.answers(
        "stackTrace",
        r#"{"stackFrames":[
            {"id":1,"name":"f","line":3,"column":1,"source":{"path":"/a.py"}},
            {"id":2,"name":"run","line":9,"source":{"path":"/lib.py","presentationHint":"deemphasize"}},
            {"id":3,"name":"start","line":0,"source":{"name":"<boot>","path":"","sourceReference":4}}
        ]}"#,
    );
    let call = |id: i64, name: &str, path: Option<&str>, line: usize, is_foreign: bool| Frame {
        id,
        name: name.to_owned(),
        path: path.map(PathBuf::from),
        line,
        is_foreign,
    };
    let calls = vec![
        call(1, "f", Some("/a.py"), 3, false),
        call(2, "run", Some("/lib.py"), 9, true),
        call(3, "start", None, 0, false),
    ];
    assert_eq!(news, [News::Calls(calls)]);
    talk.client.ask_scopes(1);
    talk.client.ask_variables(5);
    assert_eq!(talk.commands(), ["scopes", "variables"]);
    let news = talk.answers("scopes", r#"{"scopes":[{"name":"Locals","variablesReference":5,"presentationHint":"locals"},{"name":"Globals","variablesReference":6,"expensive":true}]}"#);
    let scope = |name: &str, reference: i64| Scope {
        name: name.to_owned(),
        reference,
        is_local: name == "Locals",
    };
    let scopes = vec![scope("Locals", 5), scope("Globals", 6)];
    assert_eq!(news, [News::Scopes(1, scopes)]);
    let news = talk.answers("variables", r#"{"variables":[{"name":"x","value":"[1]","type":"list","variablesReference":8},{"name":"y","value":"2"}]}"#);
    let list = Variable {
        name: "x".to_owned(),
        value: "[1]".to_owned(),
        kind: "list".to_owned(),
        reference: 8,
    };
    let plain = Variable {
        name: "y".to_owned(),
        value: "2".to_owned(),
        ..Variable::default()
    };
    assert_eq!(news, [News::Variables(5, vec![list, plain])]);
}

#[test]
fn a_stop_says_which_error_it_is() {
    let mut talk = Talk::new(Vec::new());
    talk.begin();
    let mut news = |body: &str| talk.tells("stopped", body);
    let panic =
        r#"{"reason":"exception","threadId":1,"description":"panic","text":"index out of range"}"#;
    assert_eq!(news(panic), [stopped(false, "panic: index out of range")]);
    let signal = r#"{"reason":"exception","threadId":1,"description":"signal SIGSEGV"}"#;
    assert_eq!(news(signal), [stopped(false, "signal SIGSEGV")]);
    // What it says of any other stop is known already.
    let step = r#"{"reason":"step","threadId":1,"description":"Paused after step"}"#;
    assert_eq!(news(step), [stopped(true, "")]);
    let point = r#"{"reason":"breakpoint","threadId":1,"text":"1.1"}"#;
    assert_eq!(news(point), [stopped(false, "")]);
}

#[test]
fn an_answer_about_an_earlier_stand_says_nothing() {
    let mut talk = Talk::new(Vec::new());
    talk.begin();
    talk.tells("stopped", r#"{"reason":"step","threadId":1}"#);
    talk.client.ask_variables(5);
    for (step, command) in [
        (Step::Over, "next"),
        (Step::Into, "stepIn"),
        (Step::Out, "stepOut"),
        (Step::Resume, "continue"),
    ] {
        talk.client.take_out();
        talk.client.step(step);
        let said = talk.said();
        assert_eq!((said[0].0.as_str(), said.len()), (command, 1));
        assert_eq!(said[0].1, json(r#"{"threadId":1}"#));
    }
    assert!(
        talk.answers("stackTrace", r#"{"stackFrames":[{"id":1,"name":"f"}]}"#)
            .is_empty()
    );
    assert!(
        talk.answers("variables", r#"{"variables":[{"name":"x"}]}"#)
            .is_empty()
    );
    assert_eq!(
        talk.tells("continued", r#"{"threadId":1}"#),
        [News::Continued]
    );
}

#[test]
fn a_stop_without_a_thread_asks_which_ones_there_are() {
    let mut talk = Talk::new(Vec::new());
    talk.begin();
    talk.tells("stopped", r#"{"reason":"pause"}"#);
    assert_eq!(talk.commands(), ["threads"]);
    talk.answers(
        "threads",
        r#"{"threads":[{"id":4,"name":"main"},{"id":5}]}"#,
    );
    let said = talk.said();
    assert_eq!(said[0].1.get("threadId").as_integer(), Some(4));
}

#[test]
fn breakpoints_can_change_while_the_program_runs() {
    let mut talk = Talk::new(vec![points("/a.py", &[3])]);
    // Before the debugger is ready they only wait.
    talk.client.set_points(&points("/a.py", &[4]));
    assert_eq!(talk.commands(), ["initialize"]);
    talk.answers("initialize", "{}");
    talk.tells("initialized", "{}");
    let said = talk.said();
    assert_eq!(said[1].1.get("lines"), &json("[4]"));
    talk.answers(
        "setBreakpoints",
        r#"{"breakpoints":[{"id":1,"verified":true}]}"#,
    );
    talk.client.set_points(&points("/a.py", &[]));
    let said = talk.said();
    assert_eq!(said[0].1.get("breakpoints"), &json("[]"));
    assert_eq!(
        talk.answers("setBreakpoints", r#"{"breakpoints":[]}"#),
        [News::Points(PathBuf::from("/a.py"), Vec::new())]
    );
    // News of one that is gone.
    let body = r#"{"reason":"changed","breakpoint":{"id":1,"verified":false}}"#;
    assert!(talk.tells("breakpoint", body).is_empty());
    // A file that lost its last one before the debugger was ready is none that
    // it has to hear of.
    let mut talk = Talk::new(vec![points("/a.py", &[3])]);
    talk.client.set_points(&points("/a.py", &[]));
    talk.answers("initialize", r#"{"supportsConfigurationDoneRequest":true}"#);
    talk.tells("initialized", "{}");
    assert_eq!(talk.commands()[1..], ["launch", "configurationDone"]);
}

#[test]
fn a_debugger_can_change_its_mind_about_a_breakpoint() {
    let mut talk = Talk::new(vec![points("/a.py", &[3])]);
    talk.answers("initialize", "{}");
    talk.tells("initialized", "{}");
    let body = r#"{"breakpoints":[{"id":7,"verified":false}]}"#;
    talk.answers("setBreakpoints", body);
    for (reason, is_set) in [("changed", true), ("removed", false)] {
        let body = format!(r#"{{"reason":"{reason}","breakpoint":{{"id":7,"verified":true}}}}"#);
        let news = talk.tells("breakpoint", &body);
        assert_eq!(
            news,
            [News::Points(PathBuf::from("/a.py"), vec![(3, is_set)])],
            "{reason}"
        );
    }
}

#[test]
fn what_is_said_and_how_it_ends_is_told() {
    let mut talk = Talk::new(Vec::new());
    talk.begin();
    for (category, voice) in [
        (r#","category":"stdout""#, Voice::Program),
        (r#","category":"stderr""#, Voice::Errors),
        (r#","category":"important""#, Voice::Errors),
        (r#","category":"console""#, Voice::Debugger),
        ("", Voice::Debugger),
    ] {
        let news = talk.tells("output", &format!(r#"{{"output":"a\n"{category}}}"#));
        assert_eq!(news, [News::Says(voice, "a\n".to_owned())]);
    }
    // Only a notice is a line of its own in any case.
    for (category, said) in [("important", "a\n"), ("stderr", "a"), ("stdout", "a")] {
        let news = talk.tells(
            "output",
            &format!(r#"{{"output":"a","category":"{category}"}}"#),
        );
        let [News::Says(_, text)] = &news[..] else {
            panic!("{news:?}");
        };
        assert_eq!(text, said, "{category}");
    }
    let silent = talk.tells("output", r#"{"output":"x","category":"telemetry"}"#);
    assert!(silent.is_empty());
    assert_eq!(talk.tells("exited", r#"{"exitCode":3}"#), [News::Exited(3)]);
    assert_eq!(talk.tells("terminated", "null"), [News::Ended]);
    talk.client.leave();
    talk.client.leave();
    let said = talk.said();
    assert_eq!((said.len(), said[0].0.as_str()), (1, "disconnect"));
    assert!(said[0].1.get("terminateDebuggee").is_true());
    assert_eq!(talk.answers("disconnect", "null"), [News::Left]);
}

#[test]
fn a_start_that_fails_says_why() {
    let mut talk = Talk::new(Vec::new());
    talk.answers("initialize", "{}");
    let rest = r#""message":"failed","body":{"error":{"id":1,"format":"no {what} here","variables":{"what":"python"}}}"#;
    let news = talk.answer("launch", false, rest);
    assert_eq!(news, [News::Failed("no python here".to_owned())]);
    let mut talk = Talk::new(Vec::new());
    let news = talk.answer("initialize", false, r#""message":"too old""#);
    assert_eq!(news, [News::Failed("too old".to_owned())]);
    // What stands for a name can have names in it, which stay as they are, and a name that
    // stands for nothing as well.
    let failed = |format: &str, variables: &str| {
        let error = format!(r#"{{"format":"{format}","variables":{{{variables}}}}}"#);
        super::reason(&json(&format!(r#"{{"body":{{"error":{error}}}}}"#)))
    };
    let twice = r#""a":"{b}{b}","b":"{a}{a}""#;
    assert_eq!(
        failed("no {a} in {b}: {c} {", twice),
        "no {b}{b} in {a}{a}: {c} {"
    );
    let long = failed(
        &"{a}".repeat(40),
        &format!(r#""a":"{}""#, "\u{E4}".repeat(1_000)),
    );
    assert_eq!(long.chars().count(), 4_001);
    assert!(long.ends_with("\u{E4}\u{2026}"));
}

#[test]
fn a_debugger_can_want_a_terminal_and_another_talk() {
    let mut talk = Talk::new(Vec::new());
    talk.begin();
    let wish = json(
        r#"{"seq":40,"type":"request","command":"runInTerminal","arguments":{"kind":"integrated",
            "title":"a.py","cwd":"/w","args":["python","a.py","x y"],"env":{"A":"1","B":null}}}"#,
    );
    let wanted = InTerminal {
        number: 40,
        folder: PathBuf::from("/w"),
        command: ["python", "a.py", "x y"].map(str::to_owned).to_vec(),
        variables: vec![
            ("A".to_owned(), Some("1".to_owned())),
            ("B".to_owned(), None),
        ],
    };
    assert_eq!(talk.client.receive(&wish), [News::RunInTerminal(wanted)]);
    talk.client
        .answer(40, "runInTerminal", Ok(json(r#"{"processId":5}"#)));
    let answer = talk.client.take_out().remove(0);
    assert_eq!(answer.get("type").as_text(), Some("response"));
    assert_eq!(answer.get("request_seq").as_integer(), Some(40));
    assert!(answer.get("success").is_true());
    assert_eq!(answer.get("body").get("processId").as_integer(), Some(5));
    let wish = json(
        r#"{"seq":41,"type":"request","command":"startDebugging","arguments":{"request":"attach","configuration":{"a":1}}}"#,
    );
    let news = talk.client.receive(&wish);
    assert_eq!(news, [News::Another(41, Kind::Attach, json(r#"{"a":1}"#))]);
    // What nobody here knows is refused, and what is no message passed.
    let wish = json(r#"{"seq":42,"type":"request","command":"dance"}"#);
    assert!(talk.client.receive(&wish).is_empty());
    let answer = talk.client.take_out().remove(0);
    assert_eq!(answer.get("success"), &Json::Bool(false));
    assert!(talk.client.receive(&json("[1]")).is_empty());
    let stray = json(r#"{"type":"response","request_seq":999,"success":true}"#);
    assert!(talk.client.receive(&stray).is_empty());
}

/// A debugger is a program of somebody else, and what it debugs has a say in what it tells.
#[test]
fn damaged_messages_of_a_debugger_end_soon() {
    let answer = |command: &str, body: &str| {
        format!(
            "{{\"seq\":3,\"type\":\"response\",\"request_seq\":1,\"command\":\"{command}\",\"success\":\
             true,\"body\":{body}}}"
        )
    };
    let samples = [
        answer("initialize", r#"{"supportsConfigurationDoneRequest":true}"#),
        answer("stackTrace", r#"{"stackFrames":[{"id":1,"name":"f","line":3,"source":{"path":"/a.py"}}]}"#),
        answer("setBreakpoints", r#"{"breakpoints":[{"id":1,"verified":true,"line":3}]}"#),
        r#"{"seq":4,"type":"event","event":"stopped","body":{"threadId":1,"reason":"breakpoint"}}"#.to_owned(),
        r#"{"seq":5,"type":"event","event":"output","body":{"category":"stdout","output":"a\n"}}"#.to_owned(),
        r#"{"seq":6,"type":"request","command":"runInTerminal","arguments":{"cwd":"","args":["a"],"env":{"B":null}}}"#.to_owned(),
    ];
    let samples: Vec<&str> = samples.iter().map(String::as_str).collect();
    crate::testing::outlives(&samples, 0xDA9, |text| {
        let mut talk = Talk::new(vec![points("/a.py", &[3])]);
        for _ in 0..2 {
            if let Some(message) = Json::read(&String::from_utf8_lossy(text)) {
                let _ = talk.client.receive(&message);
            }
            for step in [Step::Over, Step::Resume] {
                talk.client.step(step);
            }
            let _ = talk.client.take_out();
        }
    });
}
