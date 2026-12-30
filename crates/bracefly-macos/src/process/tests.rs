//! Programs behind real pipes, and what the shell of the user says.

use std::ffi::OsString;
use std::io::{Read, Write};

use super::*;

fn piped(line: &str) -> Running {
    let arguments: Vec<OsString> = ["-c", line].iter().map(OsString::from).collect();
    let launch = Launch {
        program: Path::new("/bin/sh"),
        arguments: &arguments,
        is_shell: false,
        folder: Some(Path::new("/usr")),
        variables: &[
            ("ADDED".to_owned(), Some("one two".to_owned())),
            ("HOME".to_owned(), None),
        ],
        size: None,
    };
    start(&launch).expect("a program")
}

/// All that `stream` says.
fn all_of(mut stream: Box<dyn Read + Send>) -> String {
    let (news, wait) = mpsc::channel();
    std::thread::spawn(move || {
        let mut all = Vec::new();
        let _ = stream.read_to_end(&mut all);
        let _ = news.send(String::from_utf8_lossy(&all).into_owned());
    });
    wait.recv_timeout(2 * PATIENCE).expect("it ends")
}

/// The number that `program` ends with, which can come a moment after its
/// output.
fn code_of(program: &dyn Program) -> i32 {
    let begun = Instant::now();
    loop {
        if let Some(code) = program.code() {
            return code;
        }
        assert!(begun.elapsed() < PATIENCE, "it does not end");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_program_talks_over_pipes() {
    let line = "read word; pwd; echo \"$ADDED, $word.$HOME\"; echo no 1>&2; exit 3";
    let mut running = piped(line);
    assert_eq!(running.program.code(), None);
    running.input.write_all(b"three\n").expect("input");
    assert_eq!(all_of(running.output), "/usr\none two, three.\n");
    let errors = running.errors.expect("a pipe of their own");
    assert_eq!(all_of(errors), "no\n");
    assert_eq!(code_of(&*running.program), 3);
}

#[test]
fn a_program_ends_with_all_that_it_started() {
    // The one that it starts has the pipe as well, so that this ends only with
    // both, and it does not listen.
    let running = piped("(trap '' TERM; echo deaf; sleep 60; sleep 60) & sleep 60");
    std::thread::sleep(Duration::from_millis(300));
    running.program.end();
    assert!(all_of(running.output).starts_with("deaf"));
    assert_eq!(code_of(&*running.program), 128 + TERMINATE);
}

#[test]
fn a_shell_says_where_the_programs_of_the_user_are() {
    let answer = ask(Path::new("/bin/zsh")).expect("an answer");
    let environment = environment_of(&answer);
    assert!(
        environment.path.contains(&PathBuf::from("/usr/bin")),
        "{answer:?}"
    );
    assert!(environment.endings.is_empty());
    assert!(environment_of("").path.contains(&PathBuf::from("/usr/bin")));
    assert_eq!(ask(Path::new("/no/such/shell")), None);
}

#[test]
fn what_a_shell_leaves_running_does_not_keep_the_answer() {
    use std::os::unix::fs::PermissionsExt;
    let name = format!("bracefly-test-shell-{}", std::process::id());
    let shell = std::env::temp_dir().join(name);
    let text = "#!/bin/sh\nsleep 60 &\n/bin/sh -c \"$4\"\n";
    std::fs::write(&shell, text).expect("a file");
    let mode = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(&shell, mode).expect("a program");
    let begun = Instant::now();
    let answer = ask(&shell).expect("an answer");
    assert!(begun.elapsed() < PATIENCE / 2);
    assert!(answer.contains("PATH="), "{answer}");
    std::fs::remove_file(&shell).expect("it goes");
}

#[test]
fn only_what_the_editor_does_not_know_is_news() {
    let own = std::env::var("PATH").expect("a path");
    let answer = format!(
        "Hello!\n{SIGN}PATH={own}\nTIDE_TEST=a=b\nWORDS=one\ntwo words=x\nSHLVL=7\n{SIGN}Bye=1\n"
    );
    let environment = environment_of(&answer);
    let variables = [("TIDE_TEST", "a=b"), ("WORDS", "one")];
    let variables = variables.map(|(name, value)| (name.to_owned(), value.to_owned()));
    assert_eq!(environment.variables, variables);
}
