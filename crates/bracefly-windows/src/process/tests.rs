//! Programs behind real pipes, and what they find around them.

use std::io::{Read, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::*;

/// How long a test waits for a program, which takes a moment.
const PATIENCE: Duration = Duration::from_secs(15);

/// A folder for one test, which goes with it.
struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Self {
        let folder = format!("bracefly-test-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        Self(folder)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn prompt() -> PathBuf {
    let root = std::env::var_os("SystemRoot").expect("a folder");
    PathBuf::from(root).join(r"System32\cmd.exe")
}

fn piped(program: &Path, arguments: &[&str]) -> Result<Running> {
    let arguments: Vec<OsString> = arguments.iter().map(OsString::from).collect();
    start(&Launch {
        program,
        arguments: &arguments,
        is_shell: false,
        folder: None,
        variables: &[("ADDED".to_owned(), Some("one two".to_owned()))],
        size: None,
    })
}

/// All that `stream` says.
fn all_of(mut stream: Box<dyn Read + Send>) -> String {
    let (news, wait) = mpsc::channel();
    std::thread::spawn(move || {
        let mut all = Vec::new();
        let _ = stream.read_to_end(&mut all);
        let _ = news.send(String::from_utf8_lossy(&all).into_owned());
    });
    wait.recv_timeout(PATIENCE).expect("it ends")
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
    let line = "set /p WORD=& call echo %ADDED%, %^WORD%.& echo no 1>&2& exit 3";
    let mut running = piped(&prompt(), &["/d", "/q", "/c", line]).expect("a program");
    assert_eq!(running.program.code(), None);
    running.input.write_all(b"three\r\n").expect("input");
    assert_eq!(all_of(running.output), "one two, three.\r\n");
    let errors = running.errors.expect("a pipe of their own");
    assert_eq!(all_of(errors).trim(), "no");
    assert_eq!(code_of(&*running.program), 3);
    assert_eq!(running.program.runs(), None);
}

#[test]
fn a_program_ends_with_all_that_it_started() {
    // The one that it starts has the pipe as well, so that this ends only with
    // both.
    let line = "start /b ping -n 60 127.0.0.1& set /p WAIT=";
    let running = piped(&prompt(), &["/d", "/q", "/c", line]).expect("a program");
    std::thread::sleep(Duration::from_millis(300));
    running.program.end();
    all_of(running.output);
    assert_eq!(code_of(&*running.program), 1);
    // It does so too when nobody holds it any more.
    let Running {
        output,
        program,
        input,
        ..
    } = piped(&prompt(), &["/d", "/q", "/c", line]).expect("a program");
    std::thread::sleep(Duration::from_millis(300));
    drop(program);
    all_of(output);
    drop(input);
}

#[test]
fn a_batch_file_gets_its_arguments_as_they_are() {
    let place = Place::new("batch file");
    let file = place.0.join("say it.cmd");
    // Each argument as the file has it, on a line of its own.
    let text = "@echo off\r\n:next\r\nif [%1]==[] exit /b\r\necho(%1\r\nshift\r\ngoto next\r\n";
    std::fs::write(&file, text).expect("a file");
    let arguments = [
        "run",
        "a b",
        "%ADDED%",
        "x&whoami",
        "--name=1",
        r"C:\x y\",
        "a^b",
        "(c)",
        "!OS!",
        r#"say "x&whoami""#,
    ];
    let running = piped(&file, &arguments).expect("a program");
    let said = all_of(running.output);
    let lines: Vec<&str> = said.lines().collect();
    assert_eq!(
        lines,
        [
            "run",
            "\"a b\"",
            "\"%ADDED%\"",
            "\"x&whoami\"",
            // The prompt takes the sign for a space.
            "\"--name=1\"",
            r#""C:\x y\\""#,
            "\"a^b\"",
            "\"(c)\"",
            "\"!OS!\"",
            r#""say ""x&whoami""""#,
        ]
    );
    // No line can hold this one.
    assert!(piped(&file, &["a\r\nwhoami"]).is_err());
}

#[test]
fn an_argument_comes_as_it_is() {
    for (argument, expected) in [
        ("-i", "-i"),
        ("", "\"\""),
        (r"C:\one two\", r#""C:\one two\\""#),
        (r#"a "b\" c"#, r#""a \"b\\\" c""#),
        (r"a\\b", r"a\\b"),
    ] {
        let line = String::from_utf16(&quoted(OsStr::new(argument))).expect("a text");
        assert_eq!(line, expected);
    }
}

#[test]
fn the_variables_stand_in_order_and_each_once() {
    let block = environment(&[
        ("Path".to_owned(), Some("x".to_owned())),
        ("TERM_PROGRAM".to_owned(), Some("Bracefly".to_owned())),
        ("systemroot".to_owned(), None),
    ]);
    let text = String::from_utf16_lossy(&block);
    assert!(text.ends_with("\0\0"));
    let lines: Vec<&str> = text.trim_end_matches('\0').split('\0').collect();
    let own = lines.iter().filter(|line| !line.starts_with('='));
    let name = |line: &&str| line.split('=').next().expect("a name").to_uppercase();
    let names: Vec<String> = own.map(name).collect();
    assert!(names.is_sorted());
    let count = |name: &str| names.iter().filter(|own| *own == name).count();
    let counts = ["PATH", "TERM_PROGRAM", "SYSTEMROOT"].map(count);
    assert_eq!(counts, [1, 1, 0]);
    assert!(lines.contains(&"Path=x"));
}

#[test]
fn no_program_gets_what_is_for_the_checks_of_the_editor() {
    let all = ["B", "bracefly_capture", "BRACEFLY_TRACE", "a"];
    let all = all.map(|name| (OsString::from(name), OsString::from("1")));
    let changes = [
        ("C".to_owned(), Some("2".to_owned())),
        ("b".to_owned(), None),
    ];
    let block = block(all.to_vec(), changes.into_iter());
    assert_eq!(String::from_utf16_lossy(&block), "a=1\0C=2\0\0");
}

#[test]
fn what_was_added_since_the_start_is_new_and_nothing_else() {
    let kept =
        |name: &str, value: &str, kind: REG_VALUE_TYPE| (name.to_owned(), value.to_owned(), kind);
    let all = [
        kept("Path", r"%SystemRoot%\x;C:\new", REG_EXPAND_SZ),
        kept("GOROOT", r"C:\Go", REG_SZ),
        kept("OS", "another", REG_SZ),
        kept("Count", "1", REG_VALUE_TYPE(4)),
        kept("PATH", r"C:\mine;C:\NEW", REG_SZ),
        kept("goroot", r"%SystemRoot%\Go", REG_EXPAND_SZ),
    ];
    let own = |name: &str| match name {
        "PATH" => Some(r"C:\first;C:\mine".to_owned()),
        "OS" => Some("Windows_NT".to_owned()),
        _ => None,
    };
    let root = std::env::var("SystemRoot").expect("a folder");
    let path = format!(r"C:\first;C:\mine;{root}\x;C:\new");
    let variables = gained(all.into_iter(), own);
    let expected = [
        ("goroot".to_owned(), format!(r"{root}\Go")),
        ("Path".to_owned(), path.clone()),
    ];
    assert_eq!(variables, expected);
    // The programs are looked for in the path as it is now.
    let folders = |environment: &Environment| -> Vec<String> {
        let folders = environment.path.iter();
        folders.map(|folder| folder.display().to_string()).collect()
    };
    let own = OsString::from(r"C:\first;C:\mine");
    let now = around(variables, own.clone());
    assert_eq!(folders(&now).join(";"), path);
    assert_eq!(folders(&around(Vec::new(), own)), [r"C:\first", r"C:\mine"]);
}

#[test]
fn a_path_gains_the_folders_that_it_does_not_have() {
    let own = r"C:\a;C:\Tools\; ;C:\b";
    assert_eq!(
        with_folders(own, r"c:\tools;C:\c\;C:\B\;;C:\d"),
        r"C:\a;C:\Tools\;C:\b;C:\c\;C:\d"
    );
    assert_eq!(with_folders("", r"C:\a"), r"C:\a");
    assert_eq!(with_folders(own, ""), r"C:\a;C:\Tools\;C:\b");
    assert_eq!(expanded(r"%SystemRoot%\x;%NONE_OF_THIS%"), {
        let root = std::env::var("SystemRoot").expect("a folder");
        format!(r"{root}\x;%NONE_OF_THIS%")
    });
}

#[test]
fn the_programs_of_the_system_are_found() {
    let around = surroundings();
    let system = prompt();
    let system = system.parent().expect("a folder");
    let has = |folder: &Path| {
        let is_it = |known: &PathBuf| {
            let known = known
                .to_string_lossy()
                .trim_end_matches('\\')
                .to_lowercase();
            known == folder.to_string_lossy().to_lowercase()
        };
        around.path.iter().any(is_it)
    };
    assert!(has(system), "{:?}", around.path);
    assert_eq!(around.endings, ENDINGS);
    // What the editor has itself is no news.
    let names: Vec<&str> = around
        .variables
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert!(
        !names
            .iter()
            .any(|name| name.eq_ignore_ascii_case("SystemRoot")),
        "{names:?}"
    );
}
