//! What the tests of the core share: a folder of its own for a test, a
//! platform with fixed answers and a viewport with round measures.

mod disk;
mod git;
mod platform;

use std::ops::Deref;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use crate::fonts::Widths;
use crate::frame::{Fill, FontMetrics, Frame, Glyph, Quad, Rect, TextFont, Viewport};
use crate::rope::Rope;
use crate::terminal::{Between, Launch, Program, Running, Size};
use crate::ui::{Event, Starter, Wheel, WheelUnit};
use crate::view::TextView;
pub(crate) use disk::{Disk, Gate, Held};
pub(crate) use git::{Trial, environment_for_git};
pub(crate) use platform::{Later, TestPlatform, TestProgram, let_all_end};

/// Composes the letters that the tests have in names of files, as the layer for macOS does
/// with all of them ([`crate::spelling`]).
pub(crate) fn composed(name: &str) -> String {
    let letters = [
        ("A", "Ä"),
        ("O", "Ö"),
        ("U", "Ü"),
        ("a", "ä"),
        ("o", "ö"),
        ("u", "ü"),
    ];
    letters
        .iter()
        .fold(name.to_owned(), |name, (letter, whole)| {
            name.replace(&format!("{letter}\u{308}"), whole)
        })
}

/// How long a test waits for a thread before it says that this never comes.
pub(crate) const LONGEST: Duration = Duration::from_secs(20);

/// A folder of its own for one test below the system's temporary folder,
/// removed at the end of the test.
pub(crate) struct Place(pub(crate) PathBuf);

impl Place {
    /// An empty folder with `name` in its name and a number, so that tests
    /// with the same name do not share one.
    pub(crate) fn new(name: &str) -> Self {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let process = std::process::id();
        let folder = std::env::temp_dir().join(format!("bracefly-test-{name}-{process}-{number}"));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a temporary folder");
        Self(folder)
    }

    /// Writes `contents` to the file at `relative`, with its folders. A file
    /// that is there already always gets a later time than it had: those of
    /// the system go in steps of a millisecond or more, and a second change
    /// within one step would not show.
    pub(crate) fn write(&self, relative: &str, contents: impl AsRef<[u8]>) {
        let path = self.0.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("a folder");
        }
        let time = || std::fs::metadata(&path).and_then(|found| found.modified());
        let before = time().ok();
        std::fs::write(&path, contents).expect("a file");
        if let Some(before) = before
            && time().expect("a time") <= before
        {
            let file = std::fs::File::options().write(true).open(&path);
            let later = before + Duration::from_millis(1);
            let set = file.and_then(|file| file.set_modified(later));
            set.expect("another time");
        }
    }

    /// Makes `folder` the folder of a repository, by the signs that `git` knows one by.
    pub(crate) fn repository(&self, folder: &str) {
        self.write(&format!("{folder}/HEAD"), "ref: refs/heads/main\n");
        for name in ["objects", "refs"] {
            let path = self.join(folder).join(name);
            std::fs::create_dir_all(path).expect("a folder");
        }
    }

    /// Lets the access list of the file at `relative` deny everyone writing
    /// it, or takes that away again.
    #[cfg(windows)]
    pub(crate) fn deny_writing(&self, relative: &str, denies: bool) {
        // Everyone, by the number that has no language.
        let arguments = if denies {
            ["/deny", "*S-1-1-0:(WD,AD)"]
        } else {
            ["/remove:d", "*S-1-1-0"]
        };
        let made = std::process::Command::new("icacls")
            .arg(self.0.join(relative))
            .args(arguments)
            .output()
            .expect("icacls runs");
        assert!(made.status.success(), "{made:?}");
    }

    /// Makes the empty folder `relative`, in which names that differ only in
    /// their case are different ones; returns whether the system has such
    /// folders, as Windows does and a disk of macOS only as a whole.
    pub(crate) fn folder_with_case(&self, relative: &str) -> bool {
        let folder: PathBuf = self.0.join(relative).components().collect();
        std::fs::create_dir_all(&folder).expect("a folder");
        #[cfg(windows)]
        std::process::Command::new("fsutil")
            .args(["file", "setCaseSensitiveInfo"])
            .arg(&folder)
            .arg("enable")
            .output()
            .expect("fsutil runs");
        std::fs::write(folder.join("a"), "").expect("a file");
        let tells = !folder.join("A").exists();
        std::fs::remove_file(folder.join("a")).expect("removed");
        tells
    }

    /// Makes a link to the folder `target` at `relative`: a symbolic link,
    /// on Windows a junction, which needs no rights and counts as one.
    pub(crate) fn link(&self, relative: &str, target: &Path) {
        // `mklink` takes no slashes.
        let link: PathBuf = self.0.join(relative).components().collect();
        #[cfg(windows)]
        {
            let made = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .args([link.as_path(), target])
                .output()
                .expect("cmd runs");
            assert!(made.status.success(), "{made:?}");
        }
        #[cfg(not(windows))]
        std::os::unix::fs::symlink(target, link).expect("a link");
    }

    /// Makes a link at `relative` to the entry `target` of this place, by a name of the
    /// kernel that counts as a way to another computer. This one leads back, so whoever
    /// follows it finds something. `false` where Windows allows no links.
    #[cfg(windows)]
    pub(crate) fn link_away(&self, relative: &str, target: &str) -> bool {
        let (link, away) = (self.0.join(relative), self.away(target));
        let made = if self.0.join(target).is_dir() {
            std::os::windows::fs::symlink_dir(away, link)
        } else {
            std::os::windows::fs::symlink_file(away, link)
        };
        made.is_ok()
    }

    /// The entry `target` of this place by such a name.
    #[cfg(windows)]
    pub(crate) fn away(&self, target: &str) -> String {
        let end: PathBuf = self.0.join(target).components().collect();
        format!("\\\\?\\GLOBALROOT\\??\\{}", end.display())
    }

    /// The path of the file at `relative` in the way that lets Windows take its name as it
    /// is, also with a point at its end.
    #[cfg(windows)]
    pub(crate) fn exact(&self, relative: &str) -> PathBuf {
        let folder: PathBuf = self.0.components().collect();
        format!("\\\\?\\{}\\{relative}", folder.display()).into()
    }

    /// Makes a symbolic link to the file `target` at `relative`, for which
    /// Windows asks for its developer mode or for the rights of an
    /// administrator.
    pub(crate) fn link_file(&self, relative: &str, target: &Path) {
        let link = self.0.join(relative);
        #[cfg(windows)]
        std::os::windows::fs::symlink_file(target, link).expect("a link");
        #[cfg(not(windows))]
        std::os::unix::fs::symlink(target, link).expect("a link");
    }
}

impl Deref for Place {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A xorshift generator for random tests, so that every run does the same.
pub(crate) struct Random(pub(crate) u64);

/// Whether the random numbers are the usual ones, with which one can count on it that also
/// what is rare comes up.
pub(crate) fn has_usual_numbers() -> bool {
    mixed(1) == 1
}

/// `number`, or another one in its place where the variable `BRACEFLY_SEED` has a number: all
/// tests with random numbers take others then. What they hold is to hold for any.
pub(crate) fn mixed(number: u64) -> u64 {
    static SEED: LazyLock<u64> = LazyLock::new(|| {
        let seed = std::env::var("BRACEFLY_SEED").ok();
        seed.and_then(|seed| seed.parse().ok()).unwrap_or(0)
    });
    if *SEED == 0 {
        return number;
    }
    let own = number ^ SEED.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let own = own.wrapping_mul(0x2545_F491_4F6C_DD1D);
    own ^ (own >> 29)
}

impl Random {
    /// A number below `limit`.
    pub(crate) fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(mixed(self.0) % limit as u64).unwrap_or(0)
    }

    /// One of `all`.
    pub(crate) fn pick<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())]
    }
}

/// What means something to one of those who read files: signs that open or close, numbers
/// beyond what fits, and characters that nobody sees.
const HARMFUL: &[&str] = &[
    "[",
    "]",
    "{",
    "}",
    "(",
    ")",
    "<",
    ">",
    "\"",
    "'",
    "`",
    "\\",
    "/",
    "*",
    "\n",
    "\r",
    "\0",
    "\t",
    "=",
    ":",
    ",",
    ";",
    "#",
    "|",
    "-",
    "--",
    "---",
    "..",
    "../",
    "[[",
    "%",
    "$",
    "&",
    "!",
    "-1",
    "0",
    "4294967296",
    "18446744073709551616",
    "99999999999999999999999999",
    "1e999",
    "nan",
    "null",
    "true",
    "\u{202E}",
    "\u{FEFF}",
    "\u{200B}",
    "\u{301}",
    "\u{1F469}\u{200D}\u{1F4BB}",
    "<!--",
    "```",
    "<svg",
    "<use",
    "~",
    "^",
    "@",
    "\u{1B}[",
];

/// `text` as a fault of the disk leaves it, or somebody who means harm: cut, with other
/// bytes, with parts that go, come again many times or change their places, and with signs
/// that mean something to whoever reads it, also one in the other thousands of times.
pub(crate) fn damaged(text: &[u8], random: &mut Random) -> Vec<u8> {
    const LONGEST: usize = 200_000;
    let mut own = text.to_vec();
    for _ in 0..=random.below(5) {
        // Many files have a head, and what matters most stands at their end.
        let first = random.pick(&[0, 0, own.len() * 3 / 4]);
        let at = first + random.below(own.len() - first + 1);
        let end = at + random.below((own.len() - at).min(300) + 1);
        match random.below(12) {
            0 => own.truncate(at),
            1 | 2 => {
                if let Some(byte) = own.get_mut(at) {
                    *byte = u8::try_from(random.below(256)).unwrap_or(0);
                }
            }
            3 => {
                own.drain(at..end);
            }
            4 => {
                let part = own[at..end].to_vec();
                let times = random.pick(&[1, 20, 400]);
                own.splice(at..at, part.repeat(times));
            }
            5..=7 => {
                let sign = random.pick(HARMFUL).as_bytes();
                own.splice(at..at, sign.iter().copied());
            }
            8 => {
                let sign = random.pick(HARMFUL).as_bytes();
                let times = random.pick(&[30, 3_000, 30_000]);
                own.splice(at..at, sign.repeat(times));
            }
            9 | 10 => {
                // A number becomes another one.
                let is_digit = |byte: &u8| byte.is_ascii_digit();
                let first = own[at..].iter().position(is_digit).map(|place| at + place);
                if let Some(first) = first {
                    let length = own[first..]
                        .iter()
                        .take_while(|byte| is_digit(byte))
                        .count();
                    let numbers = ["0", "-1", "7", "4294967295", "9223372036854775807", "1e300"];
                    let number = random.pick(&numbers).bytes();
                    own.splice(first..first + length, number);
                }
            }
            _ => {
                let part: Vec<u8> = own.drain(at..end).collect();
                let to = random.below(own.len() + 1);
                own.splice(to..to, part);
            }
        }
        own.truncate(LONGEST);
    }
    own
}

/// Has `read` take `samples` as a fault of the disk leaves them, or somebody who means harm.
/// What it makes of that is its own matter, but it comes to an end, and soon.
pub(crate) fn outlives(samples: &[&str], seed: u64, read: impl Fn(&[u8])) {
    const SOON: Duration = Duration::from_secs(5);
    let mut random = Random(seed);
    for round in 0..300 {
        let text = damaged(random.pick(samples).as_bytes(), &mut random);
        let begun = Instant::now();
        let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| read(&text)));
        let time = begun.elapsed();
        let start: String = String::from_utf8_lossy(&text).chars().take(2000).collect();
        assert!(
            outcome.is_ok() && time < SOON,
            "round {round} took {time:?} for {} bytes: {start:?}",
            text.len()
        );
    }
}

/// A turn of the wheel that scrolls `lines` lines down, with the pointer at
/// the point `x`, `y`.
pub(crate) const fn turn(lines: f32, x: f32, y: f32) -> Event {
    let wheel = Wheel {
        down: lines,
        right: 0.0,
        unit: WheelUnit::Notches(1.0),
    };
    Event::Scroll { wheel, x, y }
}

/// The quads of `frame` below its overlay in the order they are drawn, those
/// of its layers as they are cut off.
pub(crate) fn quads_of(frame: &Frame) -> Vec<Quad> {
    let layers = frame.layers.iter().flat_map(|layer| {
        layer.quads.iter().filter_map(|quad| {
            let rect = part_in(quad.rect, layer.clip)?;
            Some(Quad { rect, ..*quad })
        })
    });
    layers.chain(frame.quads.iter().copied()).collect()
}

/// The glyphs of `frame` below its overlay in the order they are drawn, of
/// its layers those of whose cell in a [`viewport`] at least a part shows and
/// that nothing drawn later covers.
pub(crate) fn glyphs_of(frame: &Frame) -> Vec<Glyph> {
    let layers = frame.layers.iter().enumerate().flat_map(|(index, layer)| {
        layer.glyphs.iter().filter(move |glyph| {
            let cell = Rect {
                x: glyph.x,
                y: glyph.baseline - 12.0,
                width: 8.0,
                height: 16.0,
            };
            let later = frame.layers[index + 1..].iter();
            let later = later.flat_map(|layer| layer.quads.iter().map(|quad| (quad, layer.clip)));
            let mut later = later.chain(frame.quads.iter().map(|quad| (quad, None)));
            let is_covered = later.any(|(quad, clip)| covers(quad, clip, cell));
            part_in(cell, layer.clip).is_some() && !is_covered
        })
    });
    layers.chain(&frame.glyphs).copied().collect()
}

/// Whether nothing of the middle of `cell` shows through `quad`, of which
/// `clip` leaves a part.
fn covers(quad: &Quad, clip: Option<Rect>, cell: Rect) -> bool {
    let (x, y) = (cell.x + cell.width / 2.0, cell.y + cell.height / 2.0);
    let is_solid = quad.fill == Fill::Whole && quad.color.a == u8::MAX;
    is_solid
        && part_in(quad.rect, clip).is_some_and(|shown| {
            (shown.x..shown.x + shown.width).contains(&x)
                && (shown.y..shown.y + shown.height).contains(&y)
        })
}

/// The part of `rect` inside `clip`, if there is one.
fn part_in(rect: Rect, clip: Option<Rect>) -> Option<Rect> {
    let Some(clip) = clip else {
        return Some(rect);
    };
    let (x, y) = (rect.x.max(clip.x), rect.y.max(clip.y));
    let width = (rect.x + rect.width).min(clip.x + clip.width) - x;
    let height = (rect.y + rect.height).min(clip.y + clip.height) - y;
    (width > 0.0 && height > 0.0).then_some(Rect {
        x,
        y,
        width,
        height,
    })
}

/// A view of `text` whose long lines are not wrapped, which plain text does:
/// for what is about cells beyond the edge of the window.
pub(crate) fn unwrapped(text: &str) -> TextView {
    let mut view = TextView::new(Rope::from(text));
    view.set_wrapping(false);
    view
}

/// The widths of a font whose thin letters take half a cell and whose thick ones
/// one and a half; it has no Greek. Its bold letters are a fifth wider.
pub(crate) fn uneven() -> &'static Widths {
    fn measured(all: &[u32]) -> Vec<(u16, f32)> {
        let measure = |code: &u32| match char::from_u32(*code) {
            Some(' ' | 'i' | 'l' | '.') => (1, 0.3),
            Some('m' | 'W') => (1, 0.9),
            Some('\u{370}'..='\u{3FF}') => (0, 0.5),
            _ => (1, 0.6),
        };
        all.iter().map(measure).collect()
    }
    static UNEVEN: LazyLock<Widths> = LazyLock::new(|| {
        let bold = |all: &[u32]| {
            let bold = measured(all).into_iter();
            bold.map(|(glyph, width)| (glyph, 1.2 * width)).collect()
        };
        Widths::new(measured, bold)
    });
    &UNEVEN
}

/// A window of 400 pixels by `height` whose two fonts have cells of 8 by 16.
pub(crate) fn viewport(height: u32) -> Viewport {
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
        width: 400,
        height,
        scale: 1.0,
        text: font,
        text_font: TextFont::Chosen,
        terminal: FontMetrics {
            line_height: 18.0,
            ascent: 13.0,
            ..font
        },
        terminal_font: TextFont::Chosen,
        interface: font,
        has_ligatures: false,
        appearance: crate::theme::Appearance::Dark,
        chrome: crate::frame::Chrome::default(),
        is_maximized: None,
        describes: false,
    }
}

/// A program of this computer that a test runs, and not one that stands in for it.
struct RealProgram(Mutex<std::process::Child>);

impl Program for RealProgram {
    fn resize(&self, _size: Size) {}

    fn runs(&self) -> Option<String> {
        None
    }

    fn code(&self) -> Option<i32> {
        let mut child = self.0.lock().expect("no panic");
        let ended = child.try_wait().ok().flatten()?;
        Some(ended.code().unwrap_or(-1))
    }

    /// Ends it with all that it started, as the layers of the systems do: on Windows at
    /// once, on macOS after it was asked to.
    fn end(&self) {
        use std::process::{Command as Order, Stdio};
        let mut child = self.0.lock().expect("no panic");
        if !child.try_wait().is_ok_and(|ended| ended.is_none()) {
            return;
        }
        let done = |mut order: Order| {
            order.stdout(Stdio::null()).stderr(Stdio::null());
            order.status().is_ok_and(|status| status.success())
        };
        if cfg!(windows) {
            // The Git of the search path is often one that starts the real one.
            let mut order = Order::new("taskkill");
            order.args(["/F", "/T", "/PID", &child.id().to_string()]);
            done(order);
            let _ = child.kill();
        } else {
            let group = format!("-{}", child.id());
            let tell = move |signal: &str| {
                let mut order = Order::new("/bin/kill");
                order.args([signal, "--", &group]);
                done(order)
            };
            if !tell("-TERM") {
                // macOS refuses it when all of the group have ended by themselves meanwhile.
                let has_ended = child.try_wait().is_ok_and(|ended| ended.is_some());
                assert!(has_ended, "nobody could end it");
                return;
            }
            // A program that this one was just starting heard nothing of it.
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(1));
                tell("-KILL")
            });
        }
    }
}

/// Starts programs of this computer with pipes, as the layers of the systems do.
pub(crate) fn real_starter() -> Starter {
    use std::process::{Command as Order, Stdio};
    Arc::new(|launch: &Launch<'_>| {
        let mut order = Order::new(launch.program);
        order.args(launch.arguments);
        order.stdin(Stdio::piped());
        order.stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut order, 0);
        if let Some(folder) = launch.folder {
            order.current_dir(folder);
        }
        // What the computer says to Git counts for no test, such as that nobody may be asked.
        for (name, _) in std::env::vars_os() {
            let name = name.to_string_lossy().to_uppercase();
            if name.starts_with("GIT_") || name.starts_with("GCM_") {
                order.env_remove(name);
            }
        }
        for (name, value) in launch.variables {
            match value {
                Some(value) => order.env(name, value),
                None => order.env_remove(name),
            };
        }
        let mut child = order.spawn()?;
        let input = child.stdin.take().expect("a pipe");
        let output = child.stdout.take().expect("a pipe");
        let errors = child.stderr.take().expect("a pipe");
        Ok(Running {
            input: Box::new(input),
            output: Box::new(output),
            errors: Some(Box::new(errors)),
            program: Arc::new(RealProgram(Mutex::new(child))),
            between: Between::Nothing,
        })
    })
}

/// `bytes` in Base64.
pub(crate) fn in_base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for three in bytes.chunks(3) {
        let at = |index: usize| u32::from(three.get(index).copied().unwrap_or(0));
        let bits = at(0) << 16 | at(1) << 8 | at(2);
        for (index, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            text.push(if index > three.len() {
                '='
            } else {
                char::from(LETTERS[(bits >> shift & 63) as usize])
            });
        }
    }
    text
}
