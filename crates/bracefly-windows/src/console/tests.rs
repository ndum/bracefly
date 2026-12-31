//! Programs in a real console of Windows, which nobody sees.

use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::*;
use crate::win32::ERROR_FILE_NOT_FOUND;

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

/// Starts `order` in a console, as a shell.
fn start(order: &Order) -> Result<Running> {
    start_as(order, true)
}

fn start_as(order: &Order, is_shell: bool) -> Result<Running> {
    let launch = Launch {
        program: &order.program,
        arguments: &order.arguments,
        is_shell,
        folder: order.folder.as_deref(),
        variables: &order.variables,
        size: Some(SIZE),
    };
    crate::process::start(&launch)
}

/// What `output` says until it has said `end`, or all of it.
fn said(output: &mut Box<dyn Read + Send>, end: Option<&'static str>) -> String {
    said_until(output, move |text| {
        end.is_some_and(|end| text.contains(end))
    })
}

/// What `output` says until that `is_enough`, or all of it.
fn said_until(
    output: &mut Box<dyn Read + Send>,
    is_enough: impl Fn(&str) -> bool + Send + 'static,
) -> String {
    let (news, wait) = mpsc::channel();
    let so_far = Arc::new(Mutex::new(String::new()));
    let known = Arc::clone(&so_far);
    // The thread has it meanwhile, so that a program that says nothing holds up
    // no test for ever.
    let mut own = std::mem::replace(output, Box::new(std::io::empty()));
    std::thread::spawn(move || {
        let (mut all, mut bytes) = (Vec::new(), [0; 4096]);
        loop {
            let count = own.read(&mut bytes).unwrap_or(0);
            all.extend(&bytes[..count]);
            let text = String::from_utf8_lossy(&all).into_owned();
            known.lock().expect("no panic").clone_from(&text);
            if count == 0 || is_enough(&text) {
                let _ = news.send((text, own));
                return;
            }
        }
    });
    let said = wait.recv_timeout(PATIENCE);
    let (text, own) = said.unwrap_or_else(|_| panic!("it says only {so_far:?}"));
    *output = own;
    text
}

/// Whether a text has `answer` and the prompt after it, so that the shell waits for a line.
/// Before that a program that still runs could take it.
fn is_back(answer: &'static str) -> impl Fn(&str) -> bool {
    move |text| {
        let rest = text.split_once(answer);
        rest.is_some_and(|(_, rest)| rest.contains('>'))
    }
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
    said_until(&mut running.output, is_back("42"));
    running.program.resize(Size {
        columns: 77,
        rows: 12,
    });
    running.input.write_all(b"mode con\r").expect("input");
    said_until(&mut running.output, is_back("77"));
    // A program in the shell has a name, and ends with it. One that is only just starting
    // can miss the end of its console, so this one has said something before.
    let wait = b"ping -n 60 127.0.0.1\r";
    running.input.write_all(wait).expect("input");
    said(&mut running.output, Some("TTL"));
    wait_for(&running, "ping", true);
    running.program.end();
    said(&mut running.output, None);
    // It can stand in the list for a moment longer than its console is open.
    wait_for(&running, "ping", false);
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

/// Which flags [`starts_one_without_a_console`] gives what it starts, in the program of
/// the test below; without them it does nothing.
const FLAGS: &str = "BRACEFLY_TEST_FLAGS";

/// Starts a program without a console that runs for some seconds, and says its number.
#[test]
fn starts_one_without_a_console() {
    let Ok(flags) = std::env::var(FLAGS) else {
        return;
    };
    let root = std::env::var("SystemRoot").expect("a folder");
    let mut program = std::process::Command::new(format!(r"{root}\System32\ping.exe"));
    program.args(["-n", "8", "127.0.0.1"]).stdout(Stdio::null());
    program.creation_flags(flags.parse().expect("a number"));
    let mut started = program.spawn().expect("a program");
    println!("\nstarted {} .", started.id());
    started.wait().expect("its end");
}

/// Closing the console ends what has it, and nothing else. Stop is to end all that a
/// program has started; what somebody started in a shell may stay.
#[test]
fn what_a_program_started_without_a_console_ends_with_it() {
    const DETACHED_PROCESS: u32 = 8;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    let own = std::env::current_exe().expect("this program");
    let helper = "console::tests::starts_one_without_a_console";
    let arguments = ["--exact", helper, "--nocapture"];
    let ends = |flags: u32, is_shell: bool| {
        let mut own = order(own.to_str().expect("a path"), &arguments);
        let flags = Some(flags.to_string());
        own.variables.push((FLAGS.to_owned(), flags));
        let mut running = start_as(&own, is_shell).expect("a program");
        let text = said(&mut running.output, Some(" ."));
        let (_, number) = text.split_once("started ").expect("a number");
        let number = number.split(' ').next().and_then(|own| own.parse().ok());
        let number: u32 = number.expect("a number");
        let runs = || {
            let all = processes();
            let mut same = all.iter().filter(|(own, _, _)| *own == number);
            same.any(|(_, _, name)| name.eq_ignore_ascii_case("ping"))
        };
        assert!(runs(), "{text:?}");
        running.program.end();
        said(&mut running.output, None);
        let begun = Instant::now();
        while runs() && begun.elapsed() < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_millis(10));
        }
        !runs()
    };
    assert!(ends(DETACHED_PROCESS, false));
    assert!(!ends(DETACHED_PROCESS, true));
    // One that is started to leave the job starts there as well.
    ends(DETACHED_PROCESS | CREATE_BREAKAWAY_FROM_JOB, false);
}

#[test]
fn a_program_that_is_not_there_does_not_start() {
    let missing = order(r"C:\no such\program.exe", &[]);
    let Err(error) = start(&missing) else {
        panic!("it started");
    };
    assert!(ERROR_FILE_NOT_FOUND.is(&error));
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
    // They have their numbers in the order in which they began.
    let began = |id: u32| Some(u64::from(id));
    let found = |all: &[Process], id| running_in(all, id, "bash", began);
    assert_eq!(found(&all, 3), None);
    // One that is older than the shell was started by another one, whose number the shell
    // has now.
    all.push(process(2, 3, "vctip"));
    assert_eq!(found(&all, 3), None);
    all.push(process(10, 8, "vim"));
    assert_eq!(found(&all, 3).as_deref(), Some("vim"));
    assert_eq!(found(&all, 1).as_deref(), Some("cargo"));
    // Nobody may ask about some.
    let hidden = running_in(&all[..6], 3, "bash", |_| None);
    assert_eq!(hidden.as_deref(), Some("vctip"));
    // Two that name each other are no reason to look for ever.
    let ring = [process(1, 2, "bash"), process(2, 1, "bash")];
    assert_eq!(found(&ring, 1), None);
    assert_eq!(running_in(&ring, 1, "bash", |_| None), None);
}
