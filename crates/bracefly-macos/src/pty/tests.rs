//! Programs behind real pseudo terminals.

use std::io::{Read, Write};
use std::sync::mpsc;
use std::time::Instant;

use super::*;

/// How long a test waits for a program, which takes a moment.
const PATIENCE: Duration = Duration::from_secs(15);

const SIZE: Size = Size {
    columns: 60,
    rows: 10,
};

fn sh(arguments: &[&str]) -> Shell {
    Shell {
        name: "sh".to_owned(),
        program: "/bin/sh".into(),
        arguments: arguments.iter().map(OsString::from).collect(),
    }
}

fn start(shell: &Shell) -> io::Result<Running> {
    // The commands of a test are no history of the user.
    let variables = [
        ("ADDED", "one two"),
        ("PS1", "ready> "),
        ("HISTFILE", "/dev/null"),
    ];
    let variable = |(name, value): (&str, &str)| (name.to_owned(), Some(value.to_owned()));
    let launch = Launch {
        program: &shell.program,
        arguments: &shell.arguments,
        is_shell: true,
        folder: Some(Path::new("/usr")),
        variables: &variables.map(variable),
        size: Some(SIZE),
    };
    super::start(&launch, SIZE)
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

/// Waits until the program in the shell is `name`.
fn wait_for(running: &Running, name: Option<&str>) {
    let begun = Instant::now();
    while running.program.runs().as_deref() != name {
        assert!(begun.elapsed() < PATIENCE, "{name:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_program_runs_in_its_folder_with_its_variables_and_ends() {
    let shell = sh(&[
        "-c",
        "pwd; echo \"$ADDED.$TERM.$0\"; tty; stty size; exit 7",
    ]);
    let mut running = start(&shell).expect("a program");
    let text = said(&mut running.output, None);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[..2], ["/usr", "one two.xterm-256color.-sh"]);
    assert!(lines[2].starts_with("/dev/ttys"), "{text:?}");
    assert_eq!(lines[3], "10 60");
    let begun = Instant::now();
    while running.program.code().is_none() {
        assert!(begun.elapsed() < PATIENCE);
    }
    assert_eq!(running.program.code(), Some(7));
}

#[test]
fn a_program_gets_its_keys_its_size_and_control_c() {
    // The files of the system would give it another line to type at.
    let shell = sh(&["--noprofile", "-i"]);
    let mut running = start(&shell).expect("a program");
    said(&mut running.output, Some("ready> "));
    assert_eq!(running.program.runs(), None);
    running.program.resize(Size {
        columns: 77,
        rows: 12,
    });
    running.input.write_all(b"stty size\r").expect("input");
    said(&mut running.output, Some("12 77"));
    running.input.write_all(b"sleep 60\r").expect("input");
    wait_for(&running, Some("sleep"));
    running.input.write_all(b"\x03").expect("input");
    wait_for(&running, None);
    // The shell loses what comes before it has its next line, faster than anybody types.
    said(&mut running.output, Some("^C\r\nready> "));
    // The first one of a pipe has ended, and the other one runs.
    running
        .input
        .write_all(b"true | sleep 60\r")
        .expect("input");
    wait_for(&running, Some("sleep"));
    running.input.write_all(b"\x03").expect("input");
    wait_for(&running, None);
    running.program.end();
    said(&mut running.output, None);
}

/// A script that starts the editor in the background has it ignore Control C, and that
/// goes on to whatever a program starts.
#[test]
fn a_program_ignores_nothing_because_the_editor_does() {
    /// `SIGUSR1` and `SIG_IGN` of `sys/signal.h`; no other test needs the signal.
    const OWN: c_int = 30;
    const IGNORED: usize = 1;
    // SAFETY: nothing in this program waits for the signal.
    unsafe { signal(OWN, IGNORED) };
    let shell = sh(&["-c", "kill -USR1 $$; echo still here"]);
    let mut running = start(&shell).expect("a program");
    let text = said(&mut running.output, None);
    // SAFETY: as above.
    unsafe { signal(OWN, BY_ITSELF) };
    assert!(!text.contains("still here"), "{text:?}");
    let begun = Instant::now();
    while running.program.code().is_none() {
        assert!(begun.elapsed() < PATIENCE);
    }
    assert_eq!(running.program.code(), Some(128 + OWN));
}

#[test]
fn a_program_ends_with_its_terminal_also_when_it_does_not_listen() {
    let shell = sh(&["-c", "trap '' HUP; echo deaf; while :; do sleep 1; done"]);
    let mut running = start(&shell).expect("a program");
    said(&mut running.output, Some("deaf"));
    let begun = Instant::now();
    running.program.end();
    said(&mut running.output, None);
    assert!(begun.elapsed() >= GRACE / 2);
}

/// With as many at once macOS refuses some, each of which gets one a moment later.
#[test]
fn a_terminal_opens_also_when_many_do_at_once() {
    std::thread::scope(|scope| {
        for _ in 0..32 {
            scope.spawn(|| {
                for _ in 0..10 {
                    open(SIZE).expect("a terminal");
                }
            });
        }
    });
}

#[test]
fn a_program_that_is_not_there_does_not_start() {
    let shell = Shell {
        program: "/no/such/program".into(),
        ..sh(&[])
    };
    let error = start(&shell).err().expect("an error");
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
}

#[test]
fn the_shells_are_there_each_with_its_own_name() {
    let shells = shells();
    let names: Vec<&str> = shells.iter().map(|shell| &*shell.name).collect();
    assert!(names.contains(&"zsh"), "{names:?}");
    for (index, shell) in shells.iter().enumerate() {
        assert!(!names[..index].contains(&&*shell.name), "{shell:?}");
        assert!(shell.program.is_file(), "{shell:?}");
    }
}
