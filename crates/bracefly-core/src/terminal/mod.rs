//! The terminal: shells of the user that run beside each other in a part of the
//! window.
//!
//! The layer of the system starts a shell and hands over its output and its
//! input as streams of bytes ([`Running`]). Everything else is here: [`parser`]
//! takes the output apart, [`screen`] does what it says, and [`keys`] turns
//! what the user does into bytes. A thread reads the output and fills the
//! screen, so that the window never waits for a program, and another one writes
//! the input, because a program that does not read would hold up the writer.

mod keys;
mod parser;
mod past;
pub(crate) mod row;
pub(crate) mod screen;

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

pub(crate) use self::keys::{Mouse, key, mouse, pasted};
use self::screen::{Emulator, Tones};
use crate::streams;

/// How many characters fit into a terminal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Size {
    /// The characters beside each other.
    pub columns: u16,
    /// The lines below each other.
    pub rows: u16,
}

/// A shell that the user can choose for a terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shell {
    /// What it is called, such as "PowerShell".
    pub name: String,
    /// The program.
    pub program: PathBuf,
    /// What it gets on its command line.
    pub arguments: Vec<OsString>,
}

/// What the layer of the system is asked to start: a program in a terminal, or
/// one that the editor talks to itself.
#[derive(Clone, Copy, Debug)]
pub struct Launch<'a> {
    /// The program.
    pub program: &'a Path,
    /// What it gets on its command line.
    pub arguments: &'a [OsString],
    /// Whether it is a shell in which the user works, which macOS starts as one
    /// that begins a session.
    pub is_shell: bool,
    /// The folder that it begins in; that of the user without one.
    pub folder: Option<&'a Path>,
    /// What its environment has in the place of what that of the editor has. A
    /// variable without a value is taken away.
    pub variables: &'a [(String, Option<String>)],
    /// The size of its terminal; `None` for one with pipes and no window.
    pub size: Option<Size>,
}

/// A program that runs, with the streams that lead to it.
pub struct Running {
    /// What the user types goes there.
    pub input: Box<dyn Write + Send>,
    /// What the program shows comes from there; it ends when the program does.
    pub output: Box<dyn Read + Send>,
    /// What it writes as errors, where that comes on a way of its own: through
    /// a pipe and not in a terminal.
    pub errors: Option<Box<dyn Read + Send>>,
    /// The program itself.
    pub program: Arc<dyn Program>,
    /// What stands between it and the terminal.
    pub between: Between,
}

/// What stands between a program and its terminal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Between {
    /// Nothing that changes what the two say: a pseudo terminal or a pipe.
    #[default]
    Nothing,
    /// The console of Windows. It keeps a screen of its own, which it draws again
    /// after every change of its size, and there every character takes at least
    /// one cell, also a mark over another one.
    Console,
    /// The older one of Windows 10. It ends a line that it breaks like any other one,
    /// and at another width it leaves the lines where they are. It drops the marks
    /// around a text that is pasted, and takes an answer in words for keys.
    OldConsole,
}

/// A program that the editor started, for the time that it runs.
pub trait Program: Send + Sync {
    /// Tells it that its terminal has the size `size` now.
    fn resize(&self, size: Size);

    /// The name of another program that runs in it at the moment, such as
    /// "cargo" in a shell, and nothing for one that the system does not name;
    /// `None` when it waits for a command.
    fn runs(&self) -> Option<String>;

    /// The number that it ended with; `None` as long as it runs. It can come a
    /// moment later than the end of its output.
    fn code(&self) -> Option<i32>;

    /// Ends it with all that runs in it; its output ends soon after.
    fn end(&self);
}

/// What the window and the thread that reads share.
struct Shared {
    emulator: Mutex<Emulator>,
    /// Whether the window waits for the emulator. The thread, which wants it
    /// again at once, then lets the window go first.
    is_wanted: AtomicBool,
    /// Whether the window knows of something new that it has not shown yet. It
    /// is told once for each frame at the most.
    is_told: AtomicBool,
    has_ended: AtomicBool,
    /// How many bytes the program has not read yet.
    unread: AtomicUsize,
}

/// How much goes on the screen before the window can look at it.
const PORTION: usize = 1024;
/// How much a program may leave unread and still get answers. One can ask any number of
/// times and never listen.
const UNREAD: usize = 64 * 1024;

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Emulator> {
        self.emulator.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A shell that runs, with the screen that it fills. It ends with this.
pub(crate) struct Terminal {
    shared: Arc<Shared>,
    /// What goes to the program, in the order in which it was typed.
    input: Sender<Vec<u8>>,
    /// The program, and whether there is one at all.
    program: Arc<dyn Program>,
    has_program: bool,
    size: Size,
}

impl Terminal {
    /// Takes over a program that runs in a terminal of `size`. `tell` is called
    /// from another thread when it has something new to show or has ended.
    ///
    /// # Errors
    ///
    /// If the system gives no thread.
    pub(crate) fn new(
        running: Running,
        size: Size,
        tones: Tones,
        tell: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let Running {
            input: to_program,
            output,
            program,
            between,
            ..
        } = running;
        let ended = Arc::clone(&program);
        let shared = Arc::new(Shared {
            emulator: Mutex::new(Emulator::new(size, tones, between)),
            is_wanted: AtomicBool::new(false),
            is_told: AtomicBool::new(false),
            has_ended: AtomicBool::new(false),
            unread: AtomicUsize::new(0),
        });
        let (input, typed) = mpsc::channel::<Vec<u8>>();
        let written = Arc::clone(&shared);
        let terminal = Self {
            shared: Arc::clone(&shared),
            input: input.clone(),
            program,
            has_program: true,
            size,
        };
        streams::thread(move || {
            streams::write(to_program, &typed, |count| {
                written.unread.fetch_sub(count, Ordering::AcqRel);
            });
        })?;
        streams::thread(move || {
            read(output, &shared, &input, &tell);
            streams::code_of(&*ended);
            shared.has_ended.store(true, Ordering::Release);
            tell();
        })?;
        Ok(terminal)
    }

    /// A terminal of `size` without a program, into which the editor writes
    /// itself, as long as it has not [`Self::finish`]ed.
    pub(crate) fn without_program(size: Size, tones: Tones) -> Self {
        Self {
            shared: Arc::new(Shared {
                emulator: Mutex::new(Emulator::new(size, tones, Between::Nothing)),
                is_wanted: AtomicBool::new(false),
                is_told: AtomicBool::new(false),
                has_ended: AtomicBool::new(false),
                unread: AtomicUsize::new(0),
            }),
            // Nobody hears what is typed.
            input: mpsc::channel().0,
            program: Arc::new(Nobody),
            has_program: false,
            size,
        }
    }

    /// Writes `text` on the screen as a program would, with line feeds alone at
    /// the ends of its lines.
    pub(crate) fn show(&self, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
        self.look().feed(text.as_bytes());
    }

    /// Notes that nobody writes into it any more.
    pub(crate) fn finish(&self) {
        self.shared.has_ended.store(true, Ordering::Release);
    }

    /// The screen, which nothing changes as long as one holds it.
    pub(crate) fn look(&self) -> MutexGuard<'_, Emulator> {
        self.shared.is_wanted.store(true, Ordering::Release);
        let emulator = self.shared.lock();
        self.shared.is_wanted.store(false, Ordering::Release);
        emulator
    }

    /// Notes that the window is about to show what there is, and wants to know
    /// of what comes after that.
    pub(crate) fn begin_frame(&self) {
        self.shared.is_told.store(false, Ordering::Release);
    }

    /// How long the window waits with what there is to show, because the program says that
    /// its frame is not whole yet. It hears of the end of the frame like of anything new.
    pub(crate) fn hold(&self) -> Option<Duration> {
        self.look().screen.hold().filter(|_| !self.has_ended())?;
        // From now on it does; the frame can have ended just before.
        self.begin_frame();
        self.look().screen.hold()
    }

    /// Sends `bytes` to the program as if they were typed.
    pub(crate) fn send(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            self.shared.unread.fetch_add(bytes.len(), Ordering::AcqRel);
            // Nobody listens once the program has ended.
            let _ = self.input.send(bytes);
        }
    }

    /// Gives the terminal another size; returns whether its lines have other
    /// numbers now.
    pub(crate) fn resize(&mut self, size: Size) -> bool {
        let before = std::mem::replace(&mut self.size, size);
        if size == before {
            return false;
        }
        let has_moved = {
            let screen = &mut self.look().screen;
            let top = screen.top();
            screen.resize(size);
            // The lines of the second screen are counted from the end of the past, which
            // the first one makes longer or shorter behind it.
            screen.is_second() && screen.top() != top
        };
        self.program.resize(size);
        has_moved || size.columns != before.columns
    }

    pub(crate) const fn size(&self) -> Size {
        self.size
    }

    pub(crate) fn has_ended(&self) -> bool {
        self.shared.has_ended.load(Ordering::Acquire)
    }

    /// Whether a program writes into it, and not the editor itself.
    pub(crate) const fn has_program(&self) -> bool {
        self.has_program
    }

    /// The number that its program ended with.
    pub(crate) fn code(&self) -> Option<i32> {
        self.program.code()
    }

    /// Ends its program; that it has ended comes as news.
    pub(crate) fn end(&self) {
        self.program.end();
    }

    /// The name of a program that runs in the shell at the moment.
    pub(crate) fn runs(&self) -> Option<String> {
        if self.has_ended() {
            return None;
        }
        self.program.runs()
    }
}

/// The program of a terminal that has none.
struct Nobody;

impl Program for Nobody {
    fn resize(&self, _size: Size) {}

    fn runs(&self) -> Option<String> {
        None
    }

    fn code(&self) -> Option<i32> {
        None
    }

    fn end(&self) {}
}

impl std::fmt::Debug for Terminal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut terminal = formatter.debug_struct("Terminal");
        terminal.field("size", &self.size);
        terminal.field("has_ended", &self.has_ended());
        terminal.finish_non_exhaustive()
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.program.end();
    }
}

/// Fills the screen with what comes out of `output` until that ends, sends the
/// answers that the program gets to `input`, and tells the window of news.
fn read(output: impl Read, shared: &Shared, input: &Sender<Vec<u8>>, tell: &impl Fn()) {
    streams::read(output, |bytes| {
        let mut answers = Vec::new();
        // A few bytes can fill the whole screen, so the window gets its turn between them.
        for part in bytes.chunks(PORTION) {
            while shared.is_wanted.load(Ordering::Acquire) {
                std::thread::yield_now();
            }
            answers.extend(shared.lock().feed(part));
        }
        if !answers.is_empty() && shared.unread.load(Ordering::Acquire) < UNREAD {
            shared.unread.fetch_add(answers.len(), Ordering::AcqRel);
            let _ = input.send(answers);
        }
        if !shared.is_told.swap(true, Ordering::AcqRel) {
            tell();
        }
    });
}

#[cfg(test)]
mod tests;
