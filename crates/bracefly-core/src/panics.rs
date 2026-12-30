//! Errors of the editor itself. A panic is a defect of the program. Each one is
//! noted in a file on this computer: when it happened, in which version on
//! which system, where in the code, and its message as far as nothing of the
//! user's texts can be in it. Nothing is sent anywhere.
//!
//! What a thread meets in its work for a window goes on in that window
//! ([`crate::work`]), and what it meets in one file of a replacing becomes the
//! outcome of that file. A panic on the thread of the windows ends the editor,
//! because no function that the system calls can let one through. A box says
//! so before, and where the file is; the texts that are not saved come back at
//! the next start (`workspace::copies`).

use std::any::Any;
use std::backtrace::Backtrace;
use std::cell::Cell;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::panic::{self, AssertUnwindSafe, PanicHookInfo};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::thread::{self, ThreadId};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::ui::Language;

/// From how many bytes on the file begins anew.
const MOST: u64 = 100_000;

/// What the editor does about its panics.
struct Watch {
    /// The file that they are noted in.
    file: PathBuf,
    /// The thread of the windows.
    windows: ThreadId,
    language: fn() -> Language,
    tell: fn(&str),
    end: fn() -> !,
}

static WATCH: OnceLock<Watch> = OnceLock::new();

thread_local! {
    /// Whether whoever called this thread's work deals with a panic of it.
    static CONTAINED: Cell<bool> = const { Cell::new(false) };
}

/// From now on every panic is noted in `file`. One on this thread, that of the
/// windows, ends the editor: `tell` shows a text in the language that
/// `language` gives in a box, and returns when that is closed, and `end` ends
/// the process.
pub fn watch(file: PathBuf, language: fn() -> Language, tell: fn(&str), end: fn() -> !) {
    let watch = Watch {
        file,
        windows: thread::current().id(),
        language,
        tell,
        end,
    };
    if WATCH.set(watch).is_err() {
        return;
    }
    panic::set_hook(Box::new(|info| {
        let note = note(info, SystemTime::now());
        crate::report!("{note}");
        // For whoever works on the editor the whole message, and with
        // RUST_BACKTRACE the way there.
        if cfg!(debug_assertions) {
            crate::report!("{info}\n{}", Backtrace::capture());
        }
        if let Some(watch) = WATCH.get() {
            let noted = write(&watch.file, &note);
            watch.end_editor(noted.err().map(|_| note.as_str()));
        }
    }));
}

impl Watch {
    /// Ends the editor when this is the thread of the windows and nobody deals
    /// with the panic; `unwritten` is the note that its file did not take.
    fn end_editor(&self, unwritten: Option<&str>) {
        if thread::current().id() == self.windows && !CONTAINED.get() {
            (self.tell)(&farewell(&self.file, unwritten, (self.language)()));
            (self.end)();
        }
    }
}

/// Does `work`, whose panic the caller deals with.
pub(crate) fn contained<T>(work: impl FnOnce() -> T) -> thread::Result<T> {
    let before = CONTAINED.replace(true);
    let outcome = panic::catch_unwind(AssertUnwindSafe(work));
    CONTAINED.set(before);
    outcome
}

/// Goes on in this thread with the panic `reason` of another one, which is
/// noted already.
pub(crate) fn go_on(reason: Box<dyn Any + Send>) -> ! {
    if let Some(watch) = WATCH.get() {
        watch.end_editor(None);
    }
    panic::resume_unwind(reason)
}

/// What the box says before the editor ends.
fn farewell(file: &Path, unwritten: Option<&str>, language: Language) -> String {
    let ends = language.pick(
        "Bracefly has to close because of an internal error.",
        "Bracefly muss wegen eines internen Fehlers beendet werden.",
    );
    let error = match unwritten {
        None => {
            let where_to = language.pick(
                "Details were written to this file (it contains no document text):",
                "Details stehen in dieser Datei (sie enthält keine Dokumentinhalte):",
            );
            format!("{where_to}\n{}", file.display())
        }
        Some(note) => note.trim_end().to_owned(),
    };
    let texts = language.pick(
        "Unsaved changes up to the last pause in typing will be restored at the next start.",
        "Ungespeicherte Änderungen bis zur letzten Eingabepause werden beim nächsten Start \
         wiederhergestellt.",
    );
    format!("{ends}\n\n{error}\n\n{texts}")
}

/// What is noted of `info` at the time `now`.
fn note(info: &PanicHookInfo<'_>, now: SystemTime) -> String {
    let thread = thread::current();
    let place = info.location().map(ToString::to_string);
    format!(
        "{}, Bracefly {}, {} {}, thread {}\nat {}: {}\n",
        utc(now),
        crate::VERSION,
        std::env::consts::OS,
        std::env::consts::ARCH,
        thread.name().unwrap_or("without a name"),
        place.as_deref().unwrap_or("an unknown place"),
        message(info.payload()),
    )
}

/// The message of a panic without what can be of the user's texts. Rust puts a
/// text that a message is about between quotation marks, so what comes after
/// the first one is left out, unless the whole message stands in the code.
fn message(payload: &(dyn Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&'static str>() {
        return (*text).to_owned();
    }
    let Some(text) = payload.downcast_ref::<String>() else {
        return "without a message".to_owned();
    };
    // Those of `unwrap` name the function so, and then the value.
    let is_unwrap = text.starts_with("called `");
    let value = " value: ";
    let start = text.find(value).filter(|_| is_unwrap);
    let start = start.map_or(0, |start| start + value.len());
    match text[start..].find(['\'', '"', '`']) {
        Some(quotation) => format!("{}…", &text[..start + quotation]),
        None => text.clone(),
    }
}

/// `time` as a date and a time of day in UTC.
fn utc(time: SystemTime) -> String {
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let (days, seconds) = (seconds / 86_400, seconds % 86_400);
    // The Gregorian calendar repeats after 146,097 days. Its years begin in
    // March here, so that a leap day is the last day of one.
    let days = days + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = era * 400 + year + u64::from(month <= 2);
    let (hour, minute, second) = (seconds / 3_600, seconds / 60 % 60, seconds % 60);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC")
}

/// Adds `note` to the file at `path`, which begins anew when it has grown
/// large.
fn write(path: &Path, note: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let is_large = fs::metadata(path).is_ok_and(|file| file.len() >= MOST);
    let mut file = if is_large {
        File::create(path)?
    } else {
        OpenOptions::new().create(true).append(true).open(path)?
    };
    writeln!(file, "{note}")
}

#[cfg(test)]
mod tests {
    use super::{MOST, Watch, contained, farewell, go_on, message, utc, write};
    use crate::testing::Place;
    use crate::ui::Language;
    use std::any::Any;
    use std::cell::RefCell;
    use std::panic::AssertUnwindSafe;
    use std::path::{Path, PathBuf};
    use std::thread;
    use std::time::{Duration, UNIX_EPOCH};

    thread_local! {
        static SAID: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    fn fails() -> std::io::Result<()> {
        Err(std::io::Error::other("secret"))
    }

    const fn nothing() -> Option<u8> {
        None
    }

    #[test]
    fn a_message_has_nothing_of_a_text() {
        let of = |payload: Box<dyn Any + Send>| message(&*payload);
        let formatted = |text: &str| of(Box::new(text.to_owned()));
        // What the messages of Rust look like is taken from Rust itself.
        let caught = |work: fn()| of(contained(work).expect_err("a panic"));
        let secret = "s\u{E9}cret";
        let slice = || drop("s\u{E9}cret"[..2].to_owned());
        let said = caught(slice);
        assert!(said.contains("char boundary"), "{said}");
        assert!(!said.contains(secret) && !said.contains('\u{E9}'), "{said}");
        let index = || _ = std::hint::black_box([1, 2].as_slice())[7];
        assert_eq!(
            caught(index),
            "index out of bounds: the len is 2 but the index is 7"
        );
        let said = caught(|| fails().unwrap());
        assert!(said.starts_with("called `Result::unwrap()` on an `Err` value: Custom"));
        assert!(!said.contains("secret"), "{said}");
        let expect = || _ = nothing().expect("a row, as `Rows` says");
        assert_eq!(caught(expect), "a row, as …");
        assert_eq!(formatted("7 is 'secret'"), "7 is …");
        assert_eq!(formatted("nothing"), "nothing");
        assert_eq!(formatted("called `f` with secret `g`"), "called …");
        assert_eq!(formatted("the 'secret' value: 7"), "the …");
        assert_eq!(of(Box::new(7)), "without a message");
        // What stands in the code as a whole is no text of the user.
        for text in ["no 'row' there", "no \"row\" there", "no `row` there"] {
            assert_eq!(of(Box::new(text)), text);
        }
    }

    #[test]
    fn a_panic_goes_on_with_its_reason() {
        let reason = contained(|| std::panic::panic_any(9_u8)).expect_err("a panic");
        let taken = contained(|| go_on(reason)).expect_err("a panic");
        assert_eq!(taken.downcast_ref::<u8>(), Some(&9));
        assert_eq!(contained(|| 3).ok(), Some(3));
    }

    /// Only a panic on the thread of the windows ends the editor, unless
    /// somebody deals with it.
    #[test]
    fn a_panic_ends_the_editor_on_the_thread_of_the_windows() {
        fn end() -> ! {
            std::panic::panic_any("ended")
        }
        let watch = Watch {
            file: PathBuf::from("errors.txt"),
            windows: thread::current().id(),
            language: Language::default,
            tell: |text| SAID.with_borrow_mut(|said| said.push(text.to_owned())),
            end,
        };
        let ends = || {
            let ended = std::panic::catch_unwind(AssertUnwindSafe(|| watch.end_editor(None)));
            ended.is_err()
        };
        assert!(ends());
        let said = SAID.take();
        assert_eq!(said, [farewell(&watch.file, None, Language::English)]);
        // One contained panic more or less inside another one changes nothing.
        let inside = contained(|| (ends(), contained(ends).ok(), ends()));
        assert_eq!(inside.ok(), Some((false, Some(false), false)));
        assert_eq!(SAID.take(), [""; 0]);
        assert!(ends());
        let elsewhere = thread::scope(|scope| scope.spawn(ends).join());
        assert_eq!(elsewhere.ok(), Some(false));
    }

    #[test]
    fn a_time_has_the_date_of_the_calendar() {
        let of = |seconds| utc(UNIX_EPOCH + Duration::from_secs(seconds));
        assert_eq!(of(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(of(951_782_399), "2000-02-28 23:59:59 UTC");
        assert_eq!(of(951_782_400), "2000-02-29 00:00:00 UTC");
        assert_eq!(of(951_868_800), "2000-03-01 00:00:00 UTC");
        assert_eq!(of(1_798_136_465), "2026-12-24 18:21:05 UTC");
        assert_eq!(of(4_107_542_400), "2100-03-01 00:00:00 UTC");
        assert_eq!(of(1_735_689_599), "2024-12-31 23:59:59 UTC");
    }

    #[test]
    fn the_file_takes_one_note_after_the_other_and_begins_anew() {
        let place = Place::new("panics");
        let path = place.join("own/errors.txt");
        let text = || std::fs::read_to_string(&path).expect("a file");
        write(&path, "one\n").expect("written");
        write(&path, "two\n").expect("written");
        assert_eq!(text(), "one\n\ntwo\n\n");
        let large = "x".repeat(usize::try_from(MOST).expect("a size"));
        place.write("own/errors.txt", large);
        write(&path, "three\n").expect("written");
        assert_eq!(text(), "three\n\n");
        assert!(write(&place.0, "a folder").is_err());
    }

    #[test]
    fn the_box_says_where_the_file_is_or_what_went_wrong() {
        let file = Path::new("errors.txt");
        for language in [Language::English, Language::German, Language::SwissGerman] {
            let text = farewell(file, None, language);
            assert!(text.contains(":\nerrors.txt\n"), "{text}");
            let text = farewell(file, Some("at a.rs:1:2: a defect\n"), language);
            assert!(text.contains("\n\nat a.rs:1:2: a defect\n\n"), "{text}");
            assert!(!text.contains("errors.txt"));
        }
    }
}
