use super::*;
use crate::debug::peer::Peer;
use crate::testing::{LONGEST, TestPlatform};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver};

/// A session with the debugger that a test plays.
struct Debugged {
    session: Session,
    peer: Peer,
    news: Receiver<()>,
}

fn file(path: &str, lines: &[usize]) -> FilePoints {
    FilePoints {
        path: PathBuf::from(path),
        lines: lines.to_vec(),
    }
}

/// What opens lines to those whose ends are here, the last one first.
type Waiting = Arc<Mutex<Vec<(u16, crate::debug::line::Ends)>>>;

fn begun(points: Vec<FilePoints>, address: Option<Address>, waiting: &Waiting) -> Debugged {
    let (peer, ends) = Peer::new();
    let (tell, news) = mpsc::channel();
    let tell: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        let _ = tell.send(());
    });
    let waiting = Arc::clone(waiting);
    let connector: Connector = Arc::new(move |address, _| {
        let (wanted, ends) = waiting.lock().expect("no panic").pop().expect("a line");
        assert_eq!(*address, Address::Port(wanted));
        Ok(ends)
    });
    let lines = Lines {
        names: ("debugpy".to_owned(), "de"),
        address,
        connector,
        tell: Arc::clone(&tell),
    };
    let line = Line::over_pipes(ends, None, move || tell()).expect("a line");
    let start = (Kind::Launch, Json::object([("program", "a.py".into())]));
    Debugged {
        session: Session::new(lines, line, None, start, points),
        peer,
        news,
    }
}

impl Debugged {
    /// The program begins and stops in `calls`, whose first one has these
    /// `variables`.
    fn stopped(&mut self, calls: &[(&str, &str, i64)], variables: &str) -> Vec<Wish> {
        // Both ends wait for each other, so each has a thread.
        std::thread::scope(|scope| {
            let peer = &mut self.peer;
            scope.spawn(move || {
                let scopes = peer.stops(calls);
                peer.shows(scopes, variables);
            });
            let (session, news) = (&mut self.session, &self.news);
            let mut wishes = Vec::new();
            while session
                .standing()
                .is_none_or(|stand| stand.variables.own().next().is_none())
            {
                news.recv_timeout(LONGEST).expect("news");
                wishes.extend(session.take());
            }
            wishes
        })
    }

    /// Has the debugger do what `plays` says while the window takes news until
    /// `is_done` holds.
    fn while_it(
        &mut self,
        plays: impl FnOnce(&mut Peer) + Send,
        is_done: impl Fn(&Session, &[Wish]) -> bool,
    ) -> Vec<Wish> {
        std::thread::scope(|scope| {
            let peer = &mut self.peer;
            let played = scope.spawn(move || plays(peer));
            let mut wishes = Vec::new();
            let begun = Instant::now();
            while !(is_done(&self.session, &wishes) && played.is_finished()) {
                assert!(begun.elapsed() < LONGEST, "it never comes");
                match self.news.recv_timeout(Duration::from_millis(5)) {
                    Ok(()) => wishes.extend(self.session.take()),
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(error) => panic!("{error}"),
                }
            }
            wishes
        })
    }

    /// The rows of the variables, each as its depth, its name and its value,
    /// with a sign for what is fresh.
    fn rows(&self) -> Vec<String> {
        let stand = self.session.stand().expect("a stand");
        let row = |row: Row| {
            let sign = if row.is_fresh { " *" } else { "" };
            format!(
                "{}{} = {}{sign}",
                "  ".repeat(row.depth),
                row.name,
                row.value
            )
        };
        stand.variables.rows().into_iter().map(row).collect()
    }
}

const X: &str = r#"{"variables":[{"name":"x","value":"1","type":"int"},{"name":"list","value":"[1, 2]","type":"list","variablesReference":7}]}"#;

#[test]
fn a_stop_shows_the_calls_and_the_variables() {
    let mut debugged = begun(vec![file("/a.py", &[3])], None, &Waiting::default());
    let started = debugged.while_it(
        |peer| {
            peer.begins();
        },
        |session, _| session.has_begun,
    );
    assert_eq!(started, []);
    let calls = [("tide", "/a.py", 3), ("<module>", "/a.py", 9)];
    assert_eq!(debugged.stopped(&calls, X), [Wish::Show { by_step: false }]);
    let stand = debugged.session.standing().expect("a stand");
    assert_eq!((stand.calls.len(), stand.chosen), (2, 0));
    assert_eq!(stand.calls[0].line, 3);
    // Nothing is fresh at the first stop in a call.
    assert_eq!(debugged.rows(), ["x = 1", "list = [1, 2]"]);
    // What is in a variable is asked for when somebody opens it.
    assert!(!debugged.session.toggle(0), "a number has no parts");
    assert!(debugged.session.toggle(1));
    let parts = r#"{"variables":[{"name":"0","value":"1"},{"name":"1","value":"2"}]}"#;
    debugged.while_it(
        |peer| {
            let asked = peer.serves("variables", parts);
            assert_eq!(asked.get("variablesReference").as_integer(), Some(7));
        },
        |session, _| {
            session
                .stand()
                .is_some_and(|stand| stand.variables.rows().len() == 4)
        },
    );
    assert_eq!(
        debugged.rows(),
        ["x = 1", "list = [1, 2]", "  0 = 1", "  1 = 2"]
    );
}

#[test]
fn a_step_marks_what_it_changed_and_keeps_open_what_was() {
    let mut debugged = begun(Vec::new(), None, &Waiting::default());
    debugged.while_it(
        |peer| {
            peer.begins();
        },
        |session, _| session.has_begun,
    );
    let calls = [("tide", "/a.py", 3)];
    debugged.stopped(&calls, X);
    debugged.session.toggle(1);
    debugged.while_it(
        |peer| {
            peer.serves("variables", r#"{"variables":[{"name":"0","value":"1"}]}"#);
        },
        |session, _| {
            session
                .stand()
                .is_some_and(|stand| stand.variables.rows().len() == 3)
        },
    );
    assert!(debugged.session.step(Step::Over));
    // The place still shows for a moment, and no second step goes out.
    assert!(debugged.session.stand().is_some() && debugged.session.standing().is_none());
    assert!(!debugged.session.step(Step::Over));
    let later = X
        .replace("\"1\"", "\"2\"")
        .replace("[1, 2]", "[1, 2, 3]")
        .replace(":7", ":8");
    let later = later.replace("]}", r#",{"name":"new","value":"9"}]}"#);
    debugged.while_it(
        |peer| {
            peer.serves("next", "{}");
            let scopes = peer.stops(&[("tide", "/a.py", 4)]);
            peer.shows(scopes, &later);
            // The list was open, so its parts are wanted at once.
            let asked = peer.serves(
                "variables",
                r#"{"variables":[{"name":"0","value":"1"},{"name":"2","value":"3"}]}"#,
            );
            assert_eq!(asked.get("variablesReference").as_integer(), Some(8));
        },
        |session, _| {
            session
                .standing()
                .is_some_and(|stand| stand.variables.rows().len() == 5)
        },
    );
    assert_eq!(
        debugged.rows(),
        [
            "x = 2 *",
            "list = [1, 2, 3] *",
            "  0 = 1",
            "  2 = 3 *",
            "new = 9 *"
        ]
    );
    // In another call nothing can be compared.
    debugged.session.step(Step::Into);
    debugged.while_it(
        |peer| {
            peer.serves("stepIn", "{}");
            let scopes = peer.stops(&[("other", "/a.py", 9), ("tide", "/a.py", 4)]);
            peer.shows(scopes, X);
        },
        |session, _| {
            session
                .standing()
                .is_some_and(|stand| stand.variables.own().count() == 2)
        },
    );
    assert!(debugged.rows().iter().all(|row| !row.contains('*')));
}

#[test]
fn the_first_call_of_the_user_shows_and_another_one_can_be_chosen() {
    let mut debugged = begun(Vec::new(), None, &Waiting::default());
    debugged.while_it(
        |peer| {
            peer.begins();
        },
        |session, _| session.has_begun,
    );
    debugged.while_it(
        |peer| {
            peer.tells("stopped", r#"{"reason":"pause","threadId":1}"#);
            peer.serves("stackTrace", r#"{"stackFrames":[
                {"id":1,"name":"sleep","line":0},
                {"id":2,"name":"wait","line":5,"source":{"path":"/lib.py"},"presentationHint":"subtle"},
                {"id":3,"name":"tide","line":7,"source":{"path":"/a.py"}}]}"#);
            let asked = peer.serves("scopes", r#"{"scopes":[
                {"name":"Arguments","variablesReference":1,"presentationHint":"arguments"},
                {"name":"Locals","variablesReference":2,"presentationHint":"locals"},
                {"name":"Globals","variablesReference":3}]}"#);
            assert_eq!(asked.get("frameId").as_integer(), Some(3));
            peer.serves("variables", r#"{"variables":[{"name":"a","value":"1"}]}"#);
            peer.serves("variables", r#"{"variables":[{"name":"b","value":"2"}]}"#);
        },
        |session, _| session.stand().is_some_and(|stand| stand.variables.own().count() == 2),
    );
    // The groups of the call itself stand together, and another one by its
    // name.
    assert_eq!(debugged.rows(), ["a = 1", "b = 2", "Globals = "]);
    assert!(debugged.session.toggle(2));
    debugged.while_it(
        |peer| {
            let asked = peer.serves("variables", r#"{"variables":[{"name":"c","value":"3"}]}"#);
            assert_eq!(asked.get("variablesReference").as_integer(), Some(3));
        },
        |session, _| {
            session
                .stand()
                .is_some_and(|stand| stand.variables.rows().len() == 4)
        },
    );
    assert_eq!(debugged.rows()[3], "  c = 3");
    assert!(debugged.session.choose_call(1));
    assert!(!debugged.session.choose_call(3));
    debugged.while_it(
        |peer| {
            let (number, asked) = peer.asked("scopes");
            assert_eq!(asked.get("frameId").as_integer(), Some(2));
            peer.answers(
                number,
                r#"{"scopes":[{"name":"Locals","variablesReference":9}]}"#,
            );
            peer.serves("variables", r#"{"variables":[{"name":"d","value":"4"}]}"#);
        },
        |session, _| {
            session
                .stand()
                .is_some_and(|stand| stand.variables.own().count() == 1)
        },
    );
    assert_eq!(debugged.rows(), ["d = 4"]);
}

#[test]
fn the_debugger_learns_of_breakpoints_that_change() {
    let points = vec![file("/a.py", &[3]), file("/b.py", &[1])];
    let mut debugged = begun(points, None, &Waiting::default());
    debugged.while_it(
        |peer| {
            peer.begins();
        },
        |session, _| session.has_begun,
    );
    let path = |name: &str| PathBuf::from(name);
    assert!(!debugged.session.is_unfound(&path("/a.py"), 3));
    debugged
        .session
        .set_points(vec![file("/a.py", &[3, 4]), file("/c.py", &[2])]);
    debugged.while_it(
        |peer| {
            for (name, body) in [
                ("/b.py", r#"{"breakpoints":[]}"#),
                (
                    "/a.py",
                    r#"{"breakpoints":[{"id":1,"verified":true},{"id":2,"verified":false}]}"#,
                ),
                ("/c.py", r#"{"breakpoints":[{"verified":true}]}"#),
            ] {
                let asked = peer.serves("setBreakpoints", body);
                assert_eq!(asked.get("source").get("path").as_text(), Some(name));
            }
        },
        |session, _| session.is_unfound(&PathBuf::from("/a.py"), 4),
    );
    // News of one of them says nothing of the other one.
    let a = path("/a.py");
    let changed = |id: i64, is_set: bool| {
        format!(r#"{{"reason":"changed","breakpoint":{{"id":{id},"verified":{is_set}}}}}"#)
    };
    debugged.while_it(
        |peer| peer.tells("breakpoint", &changed(1, false)),
        |session, _| session.is_unfound(&a, 3),
    );
    assert!(debugged.session.is_unfound(&a, 4));
    debugged.while_it(
        |peer| peer.tells("breakpoint", &changed(2, true)),
        |session, _| !session.is_unfound(&a, 4),
    );
    assert!(debugged.session.is_unfound(&a, 3));
    // The same ones again are no news.
    debugged
        .session
        .set_points(vec![file("/a.py", &[3, 4]), file("/c.py", &[2])]);
    debugged.session.leave();
    debugged.while_it(
        |peer| {
            peer.serves("disconnect", "{}");
        },
        |_, wishes| wishes.contains(&Wish::Ended),
    );
}

#[test]
fn a_program_ends_with_its_number_and_the_debugger_goes() {
    let mut debugged = begun(Vec::new(), None, &Waiting::default());
    debugged.while_it(
        |peer| {
            peer.begins();
        },
        |session, _| session.has_begun,
    );
    debugged.stopped(&[("tide", "/a.py", 3)], X);
    debugged.session.step(Step::Resume);
    let wishes = debugged.while_it(
        |peer| {
            peer.serves("continue", "{}");
            peer.tells("output", r#"{"category":"stdout","output":"05:12\n"}"#);
            peer.tells("exited", r#"{"exitCode":3}"#);
            peer.tells("terminated", "{}");
            peer.serves("disconnect", "{}");
        },
        |_, wishes| wishes.contains(&Wish::Ended),
    );
    assert_eq!(
        wishes,
        [Wish::Say(Voice::Program, "05:12\n".to_owned()), Wish::Ended]
    );
    assert_eq!(debugged.session.code, Some(3));
    assert!(debugged.session.stand().is_none() && !debugged.session.has_begun);
}

#[test]
fn a_program_that_runs_on_lets_go_of_its_place() {
    let mut debugged = begun(Vec::new(), None, &Waiting::default());
    debugged.while_it(
        |peer| {
            peer.begins();
        },
        |session, _| session.has_begun,
    );
    debugged.stopped(&[("tide", "/a.py", 3)], X);
    let now = Instant::now();
    assert_eq!(debugged.session.wait(now), None);
    assert_eq!(debugged.session.forget_stand(now + LINGER), (false, None));
    debugged.session.step(Step::Resume);
    let wait = debugged.session.wait(Instant::now()).expect("a time");
    assert!(wait <= LINGER && wait > LINGER / 2);
    assert_eq!(debugged.session.forget_stand(now), (false, None));
    let later = Instant::now() + LINGER;
    assert_eq!(debugged.session.forget_stand(later), (true, None));
    assert!(debugged.session.stand().is_none());
}

#[test]
fn a_start_that_fails_is_told_with_its_reason() {
    let failed = |reason: &str, is_there: bool| Wish::Failed {
        reason: reason.to_owned(),
        is_there,
    };
    let mut debugged = begun(Vec::new(), None, &Waiting::default());
    let wishes = debugged.while_it(
        |peer| {
            peer.serves("initialize", "{}");
            let (number, _) = peer.asked("launch");
            peer.refuses(number, "no such program");
            peer.serves("disconnect", "{}");
        },
        |_, wishes| wishes.contains(&Wish::Ended),
    );
    assert_eq!(wishes, [failed("no such program", true), Wish::Ended]);
    // A debugger that is not there ends before it greets.
    let (tell, news) = mpsc::channel();
    let tell: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        let _ = tell.send(());
    });
    let ends: crate::debug::line::Ends = (Box::new(io::empty()), Box::new(io::sink()));
    let words = "Traceback:\n  one\nNo module named debugpy\n\n";
    let aside = Box::new(io::Cursor::new(words.as_bytes().to_vec()));
    let own = Arc::clone(&tell);
    let line = Line::over_pipes(ends, Some(aside), move || own()).expect("a line");
    let lines = Lines {
        names: ("debugpy".to_owned(), "en"),
        address: None,
        connector: Arc::new(|_, _| Err(io::ErrorKind::NotFound.into())),
        tell,
    };
    let mut session = Session::new(lines, line, None, (Kind::Launch, Json::Null), Vec::new());
    news.recv_timeout(LONGEST).expect("the end");
    // All of its words are there to read, and one line of them says why.
    let words = "Traceback:\n  one\nNo module named debugpy\n".to_owned();
    assert_eq!(
        session.take(),
        [
            Wish::Say(Voice::Errors, words),
            failed("No module named debugpy", false),
            Wish::Ended
        ]
    );
    // It is told once.
    assert_eq!(session.take(), []);
}

#[test]
fn the_line_that_says_why_is_found() {
    let node = "node:internal/modules/cjs/loader:1404\n  throw err;\n  ^\n\n\
                Error: Cannot find module 'C:\\x.js'\n    at one (y:1:2)\n  code: 'MODULE'\n}\n\n\
                Node.js v26.11.1\n";
    assert_eq!(why(node), "Error: Cannot find module 'C:\\x.js'");
    assert_eq!(why("one\n two \n\n"), "two");
    assert_eq!(why("listen: address in use\n"), "listen: address in use");
    assert_eq!(why(""), "");
}

#[test]
fn a_debugger_can_ask_for_a_line_for_each_process() {
    let (mut child, ends) = Peer::new();
    let waiting: Waiting = Arc::new(Mutex::new(vec![(4711, ends)]));
    let address = Some(Address::Port(4711));
    let mut debugged = begun(vec![file("/a.js", &[2])], address, &waiting);
    debugged.while_it(
        |peer| {
            peer.begins();
            peer.wants(
                "startDebugging",
                r#"{"request":"launch","configuration":{"type":"pwa-node","id":"1"}}"#,
            );
            let answer = peer.hears();
            assert!(answer.get("success").is_true(), "{answer}");
            // The other talk has the breakpoints as well.
            let start = child.begins();
            assert_eq!(start.get("id").as_text(), Some("1"));
            let scopes = child.stops(&[("tide", "/a.js", 2)]);
            child.shows(scopes, X);
        },
        |session, _| {
            session
                .standing()
                .is_some_and(|stand| stand.variables.own().count() == 2)
        },
    );
    // A step goes to the talk whose program stands.
    assert!(debugged.session.step(Step::Over));
    child.asked("next");
    child.tells("terminated", "{}");
    debugged.while_it(
        |_| {
            child.serves("disconnect", "{}");
        },
        |session, _| session.talks.len() == 1,
    );
    // The program as a whole has not ended, and nobody asked for that.
    assert!(debugged.session.has_begun);
    debugged.session.set_points(vec![file("/a.js", &[3])]);
    debugged.while_it(
        |peer| {
            peer.serves("setBreakpoints", r#"{"breakpoints":[]}"#);
        },
        |_, _| true,
    );
    let wishes = debugged.while_it(
        |peer| {
            peer.tells("terminated", "{}");
            peer.serves("disconnect", "{}");
        },
        |_, wishes| wishes.contains(&Wish::Ended),
    );
    assert_eq!(wishes, [Wish::Ended]);
}

/// Two processes of a program can stand at once. The one that stopped last shows, and the
/// other one once that goes on or ends, so that no process waits for ever.
#[test]
fn each_process_that_stands_gets_its_turn() {
    let ((mut one, first), (mut two, second)) = (Peer::new(), Peer::new());
    let waiting: Waiting = Arc::new(Mutex::new(vec![(4711, second), (4711, first)]));
    let mut debugged = begun(
        vec![file("/a.js", &[2])],
        Some(Address::Port(4711)),
        &waiting,
    );
    let another = |peer: &mut Peer, child: &mut Peer| {
        let wanted = r#"{"request":"launch","configuration":{}}"#;
        peer.wants("startDebugging", wanted);
        peer.hears();
        child.begins();
    };
    let line = |session: &Session| session.standing().map(|stand| stand.calls[0].line);
    let stops = |child: &mut Peer, line: i64| {
        let scopes = child.stops(&[("tide", "/a.js", line)]);
        child.shows(scopes, X);
    };
    debugged.while_it(
        |peer| {
            peer.begins();
            another(peer, &mut one);
            another(peer, &mut two);
            stops(&mut one, 2);
        },
        |session, _| line(session) == Some(2),
    );
    debugged.while_it(
        |_| stops(&mut two, 7),
        |session, _| line(session) == Some(7),
    );
    // The second one goes on, and stops again at the next line.
    assert!(debugged.session.step(Step::Over));
    two.asked("next");
    debugged.while_it(
        |_| stops(&mut two, 8),
        |session, _| line(session) == Some(8),
    );
    let forgotten = |session: &mut Session| session.forget_stand(Instant::now() + LINGER);
    assert_eq!(forgotten(&mut debugged.session), (false, None));
    // Once it runs, the first one shows, which stood all the time.
    assert!(debugged.session.step(Step::Resume));
    two.asked("continue");
    let show = Some(Wish::Show { by_step: false });
    assert_eq!(forgotten(&mut debugged.session), (true, show));
    assert_eq!(line(&debugged.session), Some(2));
    assert_eq!(debugged.rows(), ["x = 1", "list = [1, 2]"]);
    // What the second one says of itself does not let go of it.
    two.tells("continued", "{}");
    debugged.while_it(|_| (), |_, _| true);
    std::thread::sleep(Duration::from_millis(20));
    debugged.session.take();
    assert_eq!(line(&debugged.session), Some(2));
    assert!(debugged.session.step(Step::Resume));
    one.asked("continue");
    // One that ends while it stands leaves nothing behind.
    debugged.while_it(
        |_| stops(&mut two, 9),
        |session, _| line(session) == Some(9),
    );
    two.tells("terminated", "{}");
    debugged.while_it(
        |_| {
            two.serves("disconnect", "{}");
        },
        |session, _| session.talks.len() == 2,
    );
    assert_eq!(forgotten(&mut debugged.session), (true, None));
    assert!(debugged.session.stand().is_none() && debugged.session.has_begun);
}

/// A process that never loads a file finds no code in it, and another one stops there.
#[test]
fn a_breakpoint_is_unfound_only_where_no_process_has_its_code() {
    let (mut child, ends) = Peer::new();
    let waiting: Waiting = Arc::new(Mutex::new(vec![(4711, ends)]));
    let points = vec![file("/a.js", &[2, 5])];
    let mut debugged = begun(points, Some(Address::Port(4711)), &waiting);
    let nothing = r#"{"breakpoints":[{"verified":false},{"verified":false}]}"#;
    let first = r#"{"breakpoints":[{"verified":true},{"verified":false}]}"#;
    let begins = |peer: &mut Peer, states: &str| {
        peer.serves("initialize", "{}");
        peer.asked("launch");
        peer.tells("initialized", "{}");
        peer.serves("setBreakpoints", states);
    };
    debugged.while_it(
        |peer| {
            begins(peer, first);
            let wanted = r#"{"request":"launch","configuration":{}}"#;
            peer.wants("startDebugging", wanted);
            peer.hears();
            begins(&mut child, nothing);
        },
        |session, _| session.found.values().flatten().count() == 4,
    );
    let path = PathBuf::from("/a.js");
    let session = &debugged.session;
    assert!(session.has_begun);
    assert!(!session.is_unfound(&path, 2) && session.is_unfound(&path, 5));
}

/// The program still stands where it did, and the user learns why.
#[test]
fn a_step_that_the_debugger_refuses_leaves_the_program_where_it_stands() {
    let mut debugged = begun(Vec::new(), None, &Waiting::default());
    debugged.while_it(
        |peer| {
            peer.begins();
        },
        |session, _| session.has_begun,
    );
    let calls = [("tide", "/a.py", 3)];
    debugged.stopped(&calls, X);
    assert!(debugged.session.step(Step::Over));
    let wishes = debugged.while_it(
        |peer| {
            let (number, _) = peer.asked("next");
            peer.refuses(number, "not now");
            let frames =
                r#"{"stackFrames":[{"id":1,"name":"tide","line":3,"source":{"path":"/a.py"}}]}"#;
            peer.serves("stackTrace", frames);
            let (scopes, _) = peer.asked("scopes");
            peer.shows(scopes, X);
        },
        |session, _| {
            let stand = session.standing();
            stand.is_some_and(|stand| stand.variables.own().count() == 2)
        },
    );
    let said = Wish::Say(Voice::Errors, "not now\n".to_owned());
    assert_eq!(wishes, [said, Wish::Show { by_step: false }]);
    let later = Instant::now() + LINGER;
    assert_eq!(debugged.session.forget_stand(later), (false, None));
}

/// One that dies in the middle of its work has not told of an end of the program.
#[test]
fn a_debugger_that_ends_while_the_program_runs_is_told() {
    let mut debugged = begun(Vec::new(), None, &Waiting::default());
    debugged.while_it(
        |peer| {
            peer.begins();
        },
        |session, _| session.has_begun,
    );
    let Debugged {
        mut session,
        peer,
        news,
    } = debugged;
    drop(peer);
    let mut wishes = Vec::new();
    while !wishes.contains(&Wish::Ended) {
        news.recv_timeout(LONGEST).expect("the end");
        wishes.extend(session.take());
    }
    assert!(wishes.contains(&Wish::Broken(String::new())), "{wishes:?}");
}

#[test]
fn a_child_of_a_program_waits_at_a_port_of_its_own() {
    let (mut child, ends) = Peer::new();
    let waiting: Waiting = Arc::new(Mutex::new(vec![(4712, ends)]));
    // Its debugger itself is talked to over pipes.
    let mut debugged = begun(vec![file("/a.py", &[2])], None, &waiting);
    debugged.while_it(
        |peer| {
            peer.begins();
            peer.wants(
                "startDebugging",
                r#"{"request":"attach","configuration":{"connect":{"host":"127.0.0.1","port":4712},"id":"2"}}"#,
            );
            let answer = peer.hears();
            assert!(answer.get("success").is_true(), "{answer}");
            let start = child.begins_as("attach");
            assert_eq!(start.get("id").as_text(), Some("2"));
        },
        |session, _| session.talks.len() == 2,
    );
    // Without a port there is nobody to talk to.
    debugged.while_it(
        |peer| {
            peer.wants(
                "startDebugging",
                r#"{"request":"attach","configuration":{}}"#,
            );
            let answer = peer.hears();
            assert!(!answer.get("success").is_true(), "{answer}");
        },
        |session, _| session.talks.len() == 2,
    );
}

#[test]
fn a_program_can_be_wanted_in_the_terminal() {
    let mut debugged = begun(Vec::new(), None, &Waiting::default());
    let wishes = debugged.while_it(
        |peer| {
            peer.serves("initialize", "{}");
            peer.asked("launch");
            peer.wants("runInTerminal", r#"{"cwd":"/w","args":["python","a.py"]}"#);
        },
        |_, wishes| !wishes.is_empty(),
    );
    let [Wish::Terminal(talk, wanted)] = wishes.as_slice() else {
        panic!("{wishes:?}");
    };
    assert_eq!(wanted.command, ["python", "a.py"]);
    debugged
        .session
        .started(*talk, wanted.number, Err("no room".to_owned()));
    let answer = debugged.peer.hears();
    assert_eq!(answer.get("message").as_text(), Some("no room"));
    let says = |text: &str| {
        let body = format!(r#"{{"category":"stdout","output":"{text}"}}"#);
        move |peer: &mut Peer| {
            peer.tells("output", &body);
            peer.tells("exited", r#"{"exitCode":0}"#);
        }
    };
    let has_code = |session: &Session, _: &[Wish]| session.code.is_some();
    let said = Wish::Say(Voice::Program, "one".to_owned());
    assert_eq!(debugged.while_it(says("one"), has_code), [said]);
    // Once the program is there, it says itself what it has to.
    debugged.session.started(*talk, wanted.number, Ok(()));
    assert!(debugged.peer.hears().get("success").is_true());
    debugged.session.code = None;
    assert_eq!(debugged.while_it(says("two"), has_code), []);
}

#[test]
fn two_variables_of_one_name_are_two() {
    let mut debugged = begun(Vec::new(), None, &Waiting::default());
    debugged.while_it(
        |peer| {
            peer.begins();
        },
        |session, _| session.has_begun,
    );
    let twice = r#"{"variables":[{"name":"x","value":"a","variablesReference":5},{"name":"x","value":"b","variablesReference":6}]}"#;
    debugged.stopped(&[("f", "/a.rs", 1)], twice);
    assert!(debugged.session.toggle(1));
    debugged.while_it(
        |peer| {
            let asked = peer.serves("variables", r#"{"variables":[{"name":"0","value":"1"}]}"#);
            assert_eq!(asked.get("variablesReference").as_integer(), Some(6));
        },
        |session, _| {
            session
                .stand()
                .is_some_and(|stand| stand.variables.rows().len() == 3)
        },
    );
    let open: Vec<bool> = {
        let stand = debugged.session.stand().expect("a stand");
        stand
            .variables
            .rows()
            .iter()
            .map(|row| row.is_open)
            .collect()
    };
    assert_eq!(open, [false, true, false]);
}

/// The debugger ends with the session, also when that is only dropped.
#[test]
fn the_debugger_ends_with_its_session() {
    use crate::terminal::Launch;
    use crate::ui::Platform;
    let mut platform = TestPlatform::default();
    let launch = Launch {
        program: std::path::Path::new("debugger"),
        arguments: &[],
        is_shell: false,
        folder: None,
        variables: &[],
        size: None,
    };
    let running = platform.start(&launch).expect("a program");
    let line = Line::over_pipes((running.output, running.input), running.errors, || {});
    let lines = Lines {
        names: (String::new(), "en"),
        address: None,
        connector: Arc::new(|_, _| Err(io::ErrorKind::NotFound.into())),
        tell: Arc::new(|| {}),
    };
    let start = (Kind::Launch, Json::Null);
    let line = line.expect("a line");
    let session = Session::new(lines, line, Some(running.program), start, Vec::new());
    assert!(!platform.programs[0].has_ended());
    drop(session);
    assert!(platform.programs[0].has_ended());
}
