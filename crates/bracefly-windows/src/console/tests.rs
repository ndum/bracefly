//! Programs in a real console of Windows, which nobody sees.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::*;

/// How long a test waits for a program, which takes a moment.
const PATIENCE: Duration = Duration::from_secs(15);

const SIZE: Size = Size {
    columns: 60,
    rows: 10,
};

/// A program with its arguments, in a folder.
struct Order {
    program: PathBuf,
    arguments: Vec<OsString>,
    variables: Vec<(String, Option<String>)>,
    folder: Option<PathBuf>,
}

fn order(program: &str, arguments: &[&str]) -> Order {
    Order {
        program: program.into(),
        arguments: arguments.iter().map(OsString::from).collect(),
        variables: vec![("ADDED".to_owned(), Some("one two".to_owned()))],
        folder: None,
    }
}

/// The command prompt with `arguments`.
fn cmd(arguments: &[&str]) -> Order {
    let root = std::env::var("SystemRoot").expect("a folder");
    order(&format!(r"{root}\System32\cmd.exe"), arguments)
}

/// Starts `order` in a console.
fn start(order: &Order) -> Result<Running> {
    let launch = Launch {
        program: &order.program,
        arguments: &order.arguments,
        is_shell: true,
        folder: order.folder.as_deref(),
        variables: &order.variables,
        size: Some(SIZE),
    };
    crate::process::start(&launch)
}

/// What `output` says until it has said `end`, or all of it.
fn said(output: &mut Box<dyn Read + Send>, end: Option<&'static str>) -> String {
    let (news, wait) = mpsc::channel();
    // The thread has it meanwhile, so that a program that says nothing holds up
    // no test for ever.
    let mut own = std::mem::replace(output, Box::new(std::io::empty()));
    std::thread::spawn(move || {
        let (mut all, mut bytes) = (Vec::new(), [0; 4096]);
        loop {
            let count = own.read(&mut bytes).unwrap_or(0);
            all.extend(&bytes[..count]);
            let text = String::from_utf8_lossy(&all).into_owned();
            if count == 0 || end.is_some_and(|end| text.contains(end)) {
                let _ = news.send((text, own));
                return;
            }
        }
    });
    let said = wait.recv_timeout(PATIENCE);
    let (text, own) = said.unwrap_or_else(|_| panic!("it does not say {end:?}"));
    *output = own;
    text
}

#[test]
fn a_program_runs_in_its_folder_with_its_variables_and_ends() {
    let mut shell = cmd(&["/d", "/c", "cd & echo %ADDED%.& exit 7"]);
    let root = std::env::var("SystemRoot").expect("a folder");
    shell.folder = Some(PathBuf::from(&root));
    let mut running = start(&shell).expect("a program");
    let text = said(&mut running.output, None);
    assert_eq!(running.program.code(), Some(7));
    assert!(text.contains(&root), "{text:?}");
    assert!(text.contains("one two."), "{text:?}");
}

#[test]
fn a_program_gets_its_keys_and_its_size() {
    let shell = cmd(&["/d", "/q", "/k", "prompt $g"]);
    let mut running = start(&shell).expect("a program");
    said(&mut running.output, Some(">"));
    assert_eq!(
        (running.program.runs(), running.program.code()),
        (None, None)
    );
    running.input.write_all(b"set /a 6*7\r").expect("input");
    said(&mut running.output, Some("42"));
    running.program.resize(Size {
        columns: 77,
        rows: 12,
    });
    running.input.write_all(b"mode con\r").expect("input");
    said(&mut running.output, Some("77"));
    // A program in the shell has a name, and ends with it.
    let wait = b"ping -n 60 127.0.0.1\r";
    running.input.write_all(wait).expect("input");
    wait_for(&running, "ping", true);
    running.program.end();
    said(&mut running.output, None);
    // Its number can belong to another one by now.
    assert_ne!(running.program.runs().as_deref(), Some("PING"));
}

/// Waits until the program `name` runs in `running`, or none of that name.
fn wait_for(running: &Running, name: &str, runs: bool) {
    let begun = Instant::now();
    let is_it = |other: String| other.eq_ignore_ascii_case(name);
    while running.program.runs().is_some_and(is_it) != runs {
        assert!(begun.elapsed() < PATIENCE, "{name} {runs}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn control_c_ends_a_program_also_where_the_editor_ignores_it() {
    // Some shells have what they start in the background ignore it, and that
    // goes on to all that comes from there.
    // SAFETY: it changes how this process and its children take the key.
    unsafe { SetConsoleCtrlHandler(None, true) }.expect("a setting");
    let shell = cmd(&["/d", "/q", "/k", "prompt $g"]);
    let mut running = start(&shell).expect("a program");
    said(&mut running.output, Some(">"));
    let wait = b"ping -n 60 127.0.0.1\r";
    running.input.write_all(wait).expect("input");
    // It listens once it has said something, the same in every language.
    said(&mut running.output, Some("TTL"));
    running.input.write_all(b"\x03").expect("input");
    wait_for(&running, "ping", false);
    running.program.end();
    said(&mut running.output, None);
}

#[test]
fn a_program_that_is_not_there_does_not_start() {
    let missing = order(r"C:\no such\program.exe", &[]);
    let Err(error) = start(&missing) else {
        panic!("it started");
    };
    // ERROR_FILE_NOT_FOUND.
    assert_eq!(error.code().0.cast_unsigned(), 0x8007_0002);
}

#[test]
fn a_shell_in_the_shell_is_none_of_the_users_programs() {
    let process = |id, by, name: &str| (id, by, name.to_owned());
    let mut all = vec![
        process(0, 0, "[System Process]"),
        process(6, 3, "conhost"),
        process(7, 3, "bash"),
        process(8, 7, "BASH"),
        process(9, 1, "cargo"),
    ];
    assert_eq!(running_in(&all, 3, "bash"), None);
    all.push(process(10, 8, "vim"));
    assert_eq!(running_in(&all, 3, "bash").as_deref(), Some("vim"));
    assert_eq!(running_in(&all, 1, "bash").as_deref(), Some("cargo"));
    // Two that name each other are no reason to look for ever.
    let ring = [process(1, 2, "bash"), process(2, 1, "bash")];
    assert_eq!(running_in(&ring, 1, "bash"), None);
}
