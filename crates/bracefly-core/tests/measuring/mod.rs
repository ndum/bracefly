//! What the measurements of a window share: a platform that writes nothing,
//! the text of the lexers' samples, the size of the window, and the time that
//! an event takes with the frame after it.

#![allow(dead_code, reason = "no measurement needs all of it")]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use bracefly_core::file::{ReplaceFile, WriteOut};
use bracefly_core::frame::{FontMetrics, TextFont, Viewport};
use bracefly_core::system_error::SystemError;
use bracefly_core::terminal::Launch;
use bracefly_core::theme::Appearance;
use bracefly_core::ui::{
    App, Event, Key, Modifiers, Platform, SaveChoice, SaveQuestion, Starter, Task,
};
use bracefly_core::web::{Asker, Request};
use bracefly_core::workspace::Workspace;

/// Writes nothing, so that the measured file stays as it is.
struct Nowhere;

impl ReplaceFile for Nowhere {
    fn replace_file(&self, _path: &Path, _contents: &dyn WriteOut) -> std::io::Result<()> {
        Ok(())
    }
}

/// What the tasks on their threads report when they end, and how many have
/// not ended yet.
struct Threads {
    tell: Sender<Option<Event>>,
    told: Receiver<Option<Event>>,
    running: usize,
}

/// A platform that writes nothing and shows nothing. It keeps the last task
/// that would have run in the background, or runs each one on a thread of its
/// own, as the platforms of the systems do.
#[derive(Default)]
pub(crate) struct Still {
    pub(crate) task: Option<Task>,
    /// How long the window asked to be left alone after the last event.
    pub(crate) wait: Option<Duration>,
    threads: Option<Threads>,
}

impl Still {
    fn with_threads() -> Self {
        let (tell, told) = mpsc::channel();
        let threads = Threads {
            tell,
            told,
            running: 0,
        };
        Self {
            threads: Some(threads),
            ..Self::default()
        }
    }

    /// The next event of a task or, after `wait`, a tick; `None` when neither
    /// comes.
    fn next_event(&mut self, wait: Option<Duration>) -> Option<Event> {
        let threads = self.threads.as_mut()?;
        loop {
            let told = match wait {
                Some(wait) => threads.told.recv_timeout(wait).ok(),
                None if threads.running == 0 => return None,
                None => threads.told.recv().ok(),
            };
            let Some(event) = told else {
                return Some(Event::Tick);
            };
            threads.running -= 1;
            if event.is_some() {
                return event;
            }
        }
    }
}

impl ReplaceFile for Still {
    fn replace_file(&self, path: &Path, contents: &dyn WriteOut) -> std::io::Result<()> {
        Nowhere.replace_file(path, contents)
    }
}

impl Platform for Still {
    fn show_folder(&mut self, _folder: &Path) -> Result<(), SystemError> {
        Err(SystemError::Missing)
    }

    fn open_address(&mut self, _address: &str) -> Result<(), SystemError> {
        Err(SystemError::Missing)
    }

    fn starter(&self) -> Starter {
        Arc::new(|_: &Launch<'_>| Err(SystemError::Missing))
    }

    fn asker(&self) -> Asker {
        Arc::new(|_: &Request| Err(SystemError::Missing))
    }

    fn choose_file_to_open(&mut self) -> Option<PathBuf> {
        None
    }

    fn choose_file_to_save(&mut self, _suggested: &Path, _every_file: &str) -> Option<PathBuf> {
        None
    }

    fn system(&self) -> String {
        String::new()
    }

    fn ahead_of_greenwich(&self, _at: i64) -> i64 {
        0
    }

    fn ask_to_save(&mut self, _question: &SaveQuestion) -> SaveChoice {
        SaveChoice::Cancel
    }

    fn confirm(&mut self, _question: &str, _action: &str, _cancel: &str) -> bool {
        false
    }

    fn confirm_with_care(&mut self, _question: &str, _action: &str, _cancel: &str) -> bool {
        false
    }

    fn show_error(&mut self, message: &str) {
        eprintln!("error: {message}");
    }

    fn move_to_trash(&mut self, _path: &Path) -> Result<bool, SystemError> {
        Err(SystemError::Denied)
    }

    fn register(&mut self, _on: bool) -> Result<Option<bool>, SystemError> {
        Err(SystemError::Denied)
    }

    fn has_keys_of_macos(&self) -> bool {
        false
    }

    fn clipboard_text(&mut self) -> Option<String> {
        None
    }

    fn set_clipboard_text(&mut self, _text: &str) -> bool {
        true
    }

    fn run_in_background(&mut self, task: Task) {
        let Some(threads) = &mut self.threads else {
            self.task = Some(task);
            return;
        };
        threads.running += 1;
        let tell = threads.tell.clone();
        std::thread::spawn(move || tell.send(task()));
    }

    fn file_writer(&self) -> Arc<dyn ReplaceFile + Send + Sync> {
        Arc::new(Nowhere)
    }

    fn wake_after(&mut self, delay: Duration) {
        self.wait = Some(delay);
    }
}

/// How large a text is to be, in bytes: what the variable
/// `BRACEFLY_MEGABYTES` says, or `megabytes`.
pub(crate) fn bytes_or(megabytes: usize) -> usize {
    let asked = std::env::var("BRACEFLY_MEGABYTES").ok();
    let asked = asked.and_then(|text| text.parse().ok());
    asked.unwrap_or(megabytes) * 1_000_000
}

/// The samples of all languages repeated to just under `size` bytes.
pub(crate) fn samples(size: usize) -> String {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/lexer-samples");
    let mut all = String::new();
    for name in [
        "sample.jsx",
        "sample.ts",
        "sample.tsx",
        "sample.rs",
        "sample.json",
        "sample.yaml",
        "sample.toml",
        "sample.css",
        "sample.html",
        "sample.md",
        "sample.sh",
    ] {
        let sample = std::fs::read_to_string(folder.join(name)).expect("the sample can be read");
        all.push_str(&sample);
        if !sample.ends_with('\n') {
            all.push('\n');
        }
    }
    all.repeat(size / all.len())
}

/// The window of the measurement.
pub(crate) fn window() -> Viewport {
    let font = FontMetrics {
        size: 13.0,
        cell_width: 8.0,
        line_height: 16.0,
        ascent: 12.0,
        height: 15.0,
        widths: None,
        is_bold: false,
    };
    Viewport {
        width: 1920,
        height: 1080,
        scale: 1.0,
        text: font,
        text_font: TextFont::Chosen,
        terminal: font,
        terminal_font: TextFont::Chosen,
        interface: font,
        has_ligatures: false,
        appearance: Appearance::Dark,
        chrome: bracefly_core::frame::Chrome::default(),
        is_maximized: None,
        describes: false,
    }
}

/// The milliseconds that `event` and the frame after it take.
pub(crate) fn timed(workspace: &mut Workspace, event: &Event) -> f64 {
    timed_on(workspace, event, &mut Still::with_threads())
}

/// The same on `platform`.
pub(crate) fn timed_on(workspace: &mut Workspace, event: &Event, platform: &mut Still) -> f64 {
    let viewport = window();
    platform.wait = None;
    let start = Instant::now();
    workspace.handle(event, &viewport, platform);
    let frame = workspace.frame(&viewport);
    let elapsed = start.elapsed().as_secs_f64() * 1000.0;
    std::hint::black_box(frame);
    elapsed
}

/// A press of `key`.
pub(crate) const fn key(key: Key, shift: bool, control: bool) -> Event {
    Event::Key {
        key,
        modifiers: Modifiers {
            shift,
            control,
            alt: false,
        },
    }
}

/// Up to which wait the window is taken to follow something that runs beside
/// it, such as a search.
const SOON: Duration = Duration::from_millis(30);
/// How long a measurement follows it at the most.
const LONGEST: Duration = Duration::from_secs(30);

/// Hands `event` to the window and goes on with the events that follow while
/// something runs beside it. Returns the longest time that the window took at
/// once and the time until all was there, in milliseconds.
pub(crate) fn followed(workspace: &mut Workspace, event: &Event) -> (f64, f64) {
    let start = Instant::now();
    let since = |start: Instant| start.elapsed().as_secs_f64() * 1000.0;
    let mut platform = Still::with_threads();
    let mut longest = timed_on(workspace, event, &mut platform);
    let mut all = since(start);
    while start.elapsed() < LONGEST {
        let soon = platform.wait.filter(|wait| *wait <= SOON);
        let Some(event) = platform.next_event(soon) else {
            break;
        };
        longest = longest.max(timed_on(workspace, &event, &mut platform));
        all = since(start);
    }
    (longest, all)
}
