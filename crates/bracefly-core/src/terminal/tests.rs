//! A program behind pipes in the place of a system: what it shows, what it is
//! told, and how it ends.

use std::io::{PipeReader, PipeWriter};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use super::*;

/// How long a test waits for a thread, which takes a moment.
const PATIENCE: Duration = Duration::from_secs(20);

/// What is asked of a program.
#[derive(Default)]
struct Asked {
    sizes: Mutex<Vec<Size>>,
    /// The writing end of its output, which its end closes.
    output: Mutex<Option<PipeWriter>>,
}

impl Program for Asked {
    fn resize(&self, size: Size) {
        self.sizes.lock().expect("a size").push(size);
    }

    fn runs(&self) -> Option<String> {
        Some("cargo".to_owned())
    }

    fn code(&self) -> Option<i32> {
        let has_ended = self.output.lock().expect("the output").is_none();
        has_ended.then_some(3)
    }

    fn end(&self) {
        self.output.lock().expect("the output").take();
    }
}

struct Run {
    terminal: Terminal,
    program: Arc<Asked>,
    /// What the program gets.
    input: PipeReader,
    news: Receiver<()>,
}

const SIZE: Size = Size {
    columns: 20,
    rows: 3,
};

fn run() -> Run {
    let (input, to_program) = std::io::pipe().expect("a pipe");
    let (from_program, output) = std::io::pipe().expect("a pipe");
    let program = Arc::new(Asked {
        output: Mutex::new(Some(output)),
        ..Asked::default()
    });
    let running = Running {
        input: Box::new(to_program),
        output: Box::new(from_program),
        errors: None,
        program: Arc::clone(&program) as Arc<dyn Program>,
        between: Between::Nothing,
    };
    let (tell, news) = mpsc::channel();
    let tell = move || {
        let _ = tell.send(());
    };
    let terminal = Terminal::new(running, SIZE, Tones::default(), tell).expect("threads");
    Run {
        terminal,
        program,
        input,
        news,
    }
}

impl Run {
    fn says(&self, text: &str) {
        let mut output = self.program.output.lock().expect("the output");
        let output = output.as_mut().expect("a program that runs");
        output.write_all(text.as_bytes()).expect("a reader");
    }

    fn waits(&self) {
        self.news.recv_timeout(PATIENCE).expect("news");
    }

    fn first_line(&self) -> String {
        let emulator = self.terminal.look();
        let end = screen::Place {
            line: 0,
            column: 20,
        };
        emulator.screen.text(screen::Place::default(), end)
    }

    /// The next `count` bytes that the program gets.
    fn gets(&mut self, count: usize) -> String {
        let mut bytes = vec![0; count];
        self.input.read_exact(&mut bytes).expect("input");
        String::from_utf8(bytes).expect("a text")
    }
}

#[test]
fn what_a_program_writes_shows_and_what_it_asks_is_answered() {
    let mut run = run();
    run.says("hello\x1B[6n");
    run.waits();
    assert_eq!(run.first_line(), "hello");
    assert_eq!(run.gets(6), "\x1B[1;6R");
    run.terminal.send(b"ls\r".to_vec());
    run.terminal.send(Vec::new());
    run.terminal.send(b"x".to_vec());
    assert_eq!(run.gets(4), "ls\rx");
    assert_eq!(run.terminal.runs().as_deref(), Some("cargo"));
}

#[test]
fn the_window_is_told_once_until_it_shows_the_news() {
    let run = run();
    run.says("a");
    run.waits();
    run.says("b");
    // The answer to a question shows that the output before it was read.
    while run.first_line() != "ab" {
        std::thread::yield_now();
    }
    assert!(run.news.try_recv().is_err());
    run.terminal.begin_frame();
    run.says("c");
    run.waits();
    // Of a frame that is not whole yet it learns how long it may wait, and it hears of the
    // rest, too.
    assert_eq!(run.terminal.hold(), None);
    run.terminal.begin_frame();
    run.says("\x1B[?2026h\rd");
    run.waits();
    assert!(
        run.terminal
            .hold()
            .is_some_and(|left| left < Duration::from_secs(1))
    );
    run.says("e\x1B[?2026l");
    run.waits();
    assert_eq!(run.terminal.hold(), None);
    assert_eq!(run.first_line(), "dec");
    // Nobody waits for a program that has ended in the middle of one.
    run.terminal.begin_frame();
    run.says("\x1B[?2026h");
    run.waits();
    run.terminal.finish();
    assert_eq!(run.terminal.hold(), None);
}

/// One can ask any number of times and never listen.
#[test]
fn a_program_that_does_not_listen_gets_only_so_many_answers() {
    let mut run = run();
    run.says(&"\x1B[6n".repeat(200_000));
    run.says("done");
    while run.first_line() != "done" {
        std::thread::yield_now();
    }
    let unread = |run: &Run| run.terminal.shared.unread.load(Ordering::Acquire);
    let left = unread(&run);
    assert!(left > 0 && left < 4 * UNREAD, "{left}");
    // Once it has read them, it is answered again.
    let (other, _) = std::io::pipe().expect("a pipe");
    let mut input = std::mem::replace(&mut run.input, other);
    let reader = std::thread::spawn(move || {
        let mut all = Vec::new();
        while !all.ends_with(b"\x1B[0n") {
            let mut part = [0; 4096];
            let count = input.read(&mut part).expect("input");
            all.extend_from_slice(&part[..count]);
        }
    });
    let begun = std::time::Instant::now();
    while unread(&run) > 0 {
        assert!(begun.elapsed() < PATIENCE, "{} left", unread(&run));
        std::thread::yield_now();
    }
    run.says("\x1B[5n");
    reader.join().expect("an answer");
}

#[test]
fn a_program_learns_its_size_once_for_each_change() {
    let mut run = run();
    let larger = Size {
        columns: 30,
        rows: 5,
    };
    for size in [SIZE, larger, larger, SIZE] {
        run.terminal.resize(size);
    }
    assert_eq!(*run.program.sizes.lock().expect("sizes"), [larger, SIZE]);
}

#[test]
fn a_terminal_knows_the_end_of_its_program_and_ends_it_with_itself() {
    let run = run();
    run.says("bye");
    assert!(!run.terminal.has_ended());
    run.program.end();
    while !run.terminal.has_ended() {
        run.waits();
    }
    assert_eq!(
        (run.first_line().as_str(), run.terminal.runs()),
        ("bye", None)
    );
    // Nobody hears it any more, and nothing stops.
    run.terminal.send(b"x".to_vec());
    let run = self::run();
    let program = Arc::clone(&run.program);
    drop(run.terminal);
    assert!(program.output.lock().expect("the output").is_none());
}
