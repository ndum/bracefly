//! Watching folders for changes made by other programs: a thread per folder
//! reads the folder's changes through `ReadDirectoryChangesW`, for a whole tree
//! or for the folder's own entries, and hands the window the event of the watch
//! once per burst of changes: 75 milliseconds after the last change of the
//! burst, at most half a second after its first. A change that does not count
//! for the watch, as one inside `node_modules` and `target` in a tree, wakes
//! nothing. A full buffer, which loses the records, counts as a change, and the
//! core then checks every open file. Windows neither renames nor moves a folder
//! while one below it is watched, so the watches end while the editor does that
//! ([`without`]).
//!
//! A folder that goes is looked for once a second, so that one that is made
//! again is watched again. Some file systems, such as those of some servers,
//! tell of no changes: there the window looks at its files every ten seconds.

use std::cell::RefCell;
use std::ffi::{OsString, c_void};
use std::fs::File;
use std::mem::offset_of;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use bracefly_core::ui::Event;
use bracefly_core::watch::Watch;

use crate::win32::{
    CancelIoEx, CreateEventW, CreateFileW, ERROR_NOTIFY_ENUM_DIR, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_ATTRIBUTES,
    FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
    FILE_NOTIFY_CHANGE_SIZE, FILE_NOTIFY_INFORMATION, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, GetOverlappedResult, HANDLE, HWND, INFINITE, OPEN_EXISTING, OVERLAPPED,
    PCWSTR, ReadDirectoryChangesW, ResetEvent, SetEvent, WAIT_EVENT, WAIT_OBJECT_0, WAIT_TIMEOUT,
    WaitForMultipleObjects, WaitForSingleObject,
};
use crate::{handle_of, wide};

/// How long a burst must be quiet before it is reported.
const QUIET: Duration = Duration::from_millis(75);
/// The longest a change waits to be reported while the burst goes on.
const LONGEST: Duration = Duration::from_millis(500);
/// How long until a folder that is gone is looked for again.
const SOON: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 1_000 });
/// How long until the window looks again at the files of a folder that tells
/// of no changes.
const RARELY: Duration = Duration::from_secs(10);
/// How long the end of a watch waits for its thread while that opens the
/// folder, which takes longer only where a server does not answer, and while it closes the
/// folder.
const MOMENT: Duration = Duration::from_millis(100);
const LONG: Duration = Duration::from_secs(2);
/// The size of the buffer for the records, in 32-bit words: 64 KB, the most
/// a folder on the network allows.
const BUFFER_WORDS: usize = 16 * 1024;

thread_local! {
    /// The watches of the windows, on the thread that has the windows.
    static WATCHERS: RefCell<Vec<Watcher>> = const { RefCell::new(Vec::new()) };
}

/// A handle of the system, which closes with the value.
struct Handle(OwnedHandle);

impl Handle {
    fn get(&self) -> HANDLE {
        handle_of(&self.0)
    }

    /// An unnamed event that stays set until somebody resets it.
    fn event() -> Option<Self> {
        // SAFETY: a new event that belongs to the value.
        let event = unsafe {
            let event = CreateEventW(None, true, false, PCWSTR::null());
            event.map(|event| OwnedHandle::from_raw_handle(event.0))
        };
        event.ok().map(Self)
    }

    /// The folder at `path`, whose changes can be read. A file in its place is none.
    fn folder(path: &Path) -> Option<Self> {
        let folder = File::from(Self::open(path)?.0);
        let is_file = folder.metadata().is_ok_and(|about| about.is_file());
        (!is_file).then(|| Self(folder.into()))
    }

    /// What lies at `path`, a folder or a file.
    fn open(path: &Path) -> Option<Self> {
        let path = wide(path);
        // SAFETY: the path ends in a null; the handle belongs to the value.
        let opened = unsafe {
            let opened = CreateFileW(
                PCWSTR(path.as_ptr()),
                FILE_LIST_DIRECTORY.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                None,
            );
            opened.map(|opened| OwnedHandle::from_raw_handle(opened.0))
        };
        opened.ok().map(Self)
    }
}

/// What the thread of a watcher does with the folder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Hold {
    /// Nothing.
    #[default]
    Closed,
    /// It opens the folder.
    Opening,
    /// It has the folder open.
    Open,
}

/// What a watcher and its thread share.
struct Shared {
    /// The event that tells the thread to stop.
    stop: Handle,
    hold: Mutex<Hold>,
    /// Tells whoever waits that `hold` has changed.
    changed: Condvar,
}

impl Shared {
    fn new() -> Option<Self> {
        Some(Self {
            stop: Handle::event()?,
            hold: Mutex::default(),
            changed: Condvar::new(),
        })
    }

    fn set(&self, hold: Hold) {
        *self.hold.lock().unwrap_or_else(PoisonError::into_inner) = hold;
        self.changed.notify_all();
    }

    /// Tells the thread to stop and waits until it has let go of the folder.
    /// One that is still opening it may wait long for a server, and nobody
    /// waits for that.
    fn stop(&self) {
        // SAFETY: a live event.
        unsafe {
            let _ = SetEvent(self.stop.get());
        }
        let hold = self.hold.lock().unwrap_or_else(PoisonError::into_inner);
        let is_opening = |hold: &mut Hold| *hold == Hold::Opening;
        let waited = self.changed.wait_timeout_while(hold, MOMENT, is_opening);
        let (hold, _) = waited.unwrap_or_else(PoisonError::into_inner);
        let is_open = |hold: &mut Hold| *hold == Hold::Open;
        drop(self.changed.wait_timeout_while(hold, LONG, is_open));
    }
}

/// Says that the folder is closed when it goes, however the thread ends.
struct Closing<'a>(&'a Shared);

impl Drop for Closing<'_> {
    fn drop(&mut self) {
        self.0.set(Hold::Closed);
    }
}

/// One watched folder of a window and its thread.
struct Watcher {
    window: HWND,
    watch: Watch,
    shared: Arc<Shared>,
}

/// Watches the folders of `watches` for `window` and no others for it.
pub(crate) fn set(window: HWND, watches: &[Watch]) {
    WATCHERS.with_borrow_mut(|watchers| {
        watchers.retain(|watcher| watcher.window != window || watches.contains(&watcher.watch));
        for watch in watches {
            begin(watchers, window, watch);
        }
    });
}

/// Runs `change`, which gives the entry at `path` another place. The watches
/// that could stand in its way, all but those of the folders above, end
/// before and begin again after it. Their windows look at their files once
/// more then, because what happened in between went unseen.
pub(crate) fn without<T>(path: &Path, change: impl FnOnce() -> T) -> T {
    let above = path.parent();
    let ended = WATCHERS.with_borrow_mut(|watchers| {
        let in_the_way = |watcher: &mut Watcher| {
            let folder = &watcher.watch.folder;
            !above.is_some_and(|above| above.starts_with(folder))
        };
        let ended = watchers.extract_if(.., in_the_way);
        // Each one is dropped here, which waits until its thread lets go of the
        // folder.
        let ended = ended.map(|watcher| (watcher.window, watcher.watch.clone()));
        ended.collect::<Vec<_>>()
    });
    let done = change();
    // While a box of the system was open, a window can have closed.
    let open = crate::window::open_windows();
    WATCHERS.with_borrow_mut(|watchers| {
        for (window, watch) in ended.iter().filter(|(window, _)| open.contains(window)) {
            begin(watchers, *window, watch);
            crate::window::post_event(*window, watch.event());
        }
    });
    done
}

/// Watches `watch` for `window`, unless `watchers` does so already.
fn begin(watchers: &mut Vec<Watcher>, window: HWND, watch: &Watch) {
    let is_it = |watcher: &Watcher| watcher.window == window && watcher.watch == *watch;
    if !watchers.iter().any(is_it) {
        watchers.extend(Watcher::start(window, watch.clone()));
    }
}

impl Watcher {
    /// Starts the thread that watches `watch` for `window`; `None` when the
    /// stop event or the thread cannot be made.
    fn start(window: HWND, watch: Watch) -> Option<Self> {
        let shared = Arc::new(Shared::new()?);
        // A window handle is a number that any thread may use.
        let number = window.0 as isize;
        let (watched, known) = (watch.clone(), Arc::clone(&shared));
        let run = move || run(&watched, HWND(number as *mut c_void), &known);
        std::thread::Builder::new().spawn(run).ok()?;
        Some(Self {
            window,
            watch,
            shared,
        })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.shared.stop();
    }
}

/// Whether the records in the first `length` bytes of `buffer` hold a change
/// that counts for `watch`.
fn counts(buffer: &[u32], length: usize, watch: &Watch) -> bool {
    // A name of one letter ends before the structure of the bindings does.
    let head = offset_of!(FILE_NOTIFY_INFORMATION, FileName);
    let bytes = buffer.as_ptr().cast::<u8>();
    let mut offset = 0;
    loop {
        if offset + head > length {
            return false;
        }
        #[expect(
            clippy::cast_ptr_alignment,
            reason = "it is read as if it lay anywhere"
        )]
        // SAFETY: the head of the record lies within the first `length` bytes, which are
        // whole u32.
        let (next, size) = unsafe {
            let record = bytes.add(offset).cast::<FILE_NOTIFY_INFORMATION>();
            let next = (&raw const (*record).NextEntryOffset).read_unaligned();
            let size = (&raw const (*record).FileNameLength).read_unaligned();
            (next as usize, size as usize)
        };
        let name = offset + head..(offset + head).saturating_add(size);
        // The records come from the server on a shared drive, which can write anything
        // there. Whatever it means, something changed. A name that reaches into the next
        // record could have the same bytes read again and again.
        let is_wrong = next != 0 && name.end > offset.saturating_add(next);
        if name.end > length || !next.is_multiple_of(4) || is_wrong {
            return true;
        }
        // SAFETY: the name lies within the first `length` bytes.
        let name = unsafe { std::slice::from_raw_parts(bytes.add(name.start), name.len()) };
        let name: Vec<u16> = { name.as_chunks::<2>().0.iter() }
            .map(|unit| u16::from_ne_bytes(*unit))
            .collect();
        if watch.counts(Path::new(&OsString::from_wide(&name))) {
            return true;
        }
        if next == 0 {
            return false;
        }
        offset = offset.saturating_add(next);
    }
}

/// Whether `shared` is told to stop within `time`.
fn stops_within(shared: &Shared, time: Duration) -> bool {
    let time = u32::try_from(time.as_millis()).unwrap_or(INFINITE);
    // SAFETY: a live event.
    unsafe { WaitForSingleObject(shared.stop.get(), time) == WAIT_OBJECT_0 }
}

/// Keeps `watch` until `shared` is told to stop, posting to `window`.
fn run(watch: &Watch, window: HWND, shared: &Shared) {
    let Some(done) = Handle::event() else {
        return;
    };
    let mut untold = watch.first_event();
    loop {
        let end = open_and_follow(watch, window, shared, done.get(), untold);
        let Some(pause) = pause_after(end, watch) else {
            return;
        };
        if stops_within(shared, pause) {
            return;
        }
        // What came with the folder or in the meantime went unseen. Where the
        // system tells of no changes, the end of each try says so already.
        let begins = || watch.first_event().unwrap_or_else(|| watch.event());
        untold = (pause == SOON).then(begins);
    }
}

/// How long until the folder of `watch` is opened again after this `end`, and `None` when
/// nobody wants it any more. The folder is closed by now, so nobody waits for this one while a
/// server says nothing.
fn pause_after(end: End, watch: &Watch) -> Option<Duration> {
    let is_there = || watch.is_free() && watch.folder.is_dir();
    match end {
        End::Stopped => None,
        End::Refused if is_there() => Some(RARELY),
        End::Gone | End::Refused => Some(SOON),
    }
}

/// How watching a folder ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    /// Nobody wants it any more.
    Stopped,
    /// The folder is gone, or its drive.
    Gone,
    /// Its file system tells of no changes.
    Refused,
}

/// One try of [`run`]: opens the folder of `watch` and follows its changes,
/// with the event `done`.
fn open_and_follow(
    watch: &Watch,
    window: HWND,
    shared: &Shared,
    done: HANDLE,
    untold: Option<Event>,
) -> End {
    // Whoever ends the watch from here on waits until the folder is closed;
    // whoever did before is seen now.
    let _closing = Closing(shared);
    shared.set(Hold::Opening);
    if stops_within(shared, Duration::ZERO) {
        return End::Stopped;
    }
    if !watch.is_free() {
        return End::Gone;
    }
    let Some(folder) = Handle::folder(&watch.folder) else {
        return End::Gone;
    };
    shared.set(Hold::Open);
    follow(folder.get(), done, watch, window, shared, untold)
}

/// The loop of [`run`]: reads the changes of `handle`, the folder of `watch`,
/// with the event `done` and reports their bursts to `window`, its own beginning
/// with `untold`, until `shared` is told to stop or the folder can no longer be
/// read.
fn follow(
    handle: HANDLE,
    done: HANDLE,
    watch: &Watch,
    window: HWND,
    shared: &Shared,
    mut untold: Option<Event>,
) -> End {
    let stop = shared.stop.get();
    let (mut has_begun, mut has_read) = (false, false);
    let mut buffer = vec![0_u32; BUFFER_WORDS];
    let filter = FILE_NOTIFY_CHANGE_FILE_NAME
        | FILE_NOTIFY_CHANGE_DIR_NAME
        | FILE_NOTIFY_CHANGE_SIZE
        | FILE_NOTIFY_CHANGE_LAST_WRITE
        // The mark that protects a file from writing.
        | FILE_NOTIFY_CHANGE_ATTRIBUTES;
    // The first and the last change of the burst not yet reported.
    let mut burst: Option<(Instant, Instant)> = None;
    loop {
        let mut overlapped = OVERLAPPED {
            hEvent: done,
            ..OVERLAPPED::default()
        };
        // SAFETY: the buffer and the overlapped structure live until the read
        // has ended, which the waits below make sure of.
        let started = unsafe {
            let _ = ResetEvent(done);
            ReadDirectoryChangesW(
                handle,
                buffer.as_mut_ptr().cast(),
                u32::try_from(BUFFER_WORDS * 4).unwrap_or(u32::MAX),
                watch.is_deep(),
                filter,
                None,
                Some(&raw mut overlapped),
                None,
            )
        };
        if started.is_err() {
            // The folder is gone or cannot be read: the core looks at its
            // files once more.
            crate::window::post_event(window, watch.event());
            return if has_begun { End::Gone } else { End::Refused };
        }
        has_begun = true;
        if let Some(event) = untold.take() {
            // From now on nothing is missed.
            crate::window::post_event(window, event);
        }
        loop {
            let timeout = burst.map_or(INFINITE, |(first, last)| {
                let due = (last + QUIET).min(first + LONGEST);
                let wait = due.saturating_duration_since(Instant::now());
                u32::try_from(wait.as_millis()).unwrap_or(u32::MAX)
            });
            // SAFETY: two live event handles.
            let woke = unsafe { WaitForMultipleObjects(&[stop, done], false, timeout) };
            if woke == WAIT_TIMEOUT {
                crate::window::post_event(window, watch.event());
                burst = None;
                continue;
            }
            // Of two that are set the first one counts, so that no server that always has
            // something to say keeps the end of the watch waiting.
            if woke == WAIT_EVENT(WAIT_OBJECT_0.0 + 1) {
                break;
            }
            // Asked to stop, or the wait failed: the read is cancelled and
            // its end awaited, so that the buffer is free again.
            // SAFETY: the read of this handle with this structure is pending.
            unsafe {
                let _ = CancelIoEx(handle, Some(&raw const overlapped));
                let mut ignored = 0;
                let _ = GetOverlappedResult(handle, &raw const overlapped, &raw mut ignored, true);
            }
            return End::Stopped;
        }
        let mut length = 0_u32;
        // SAFETY: the read has ended, as its event says.
        let ended =
            unsafe { GetOverlappedResult(handle, &raw const overlapped, &raw mut length, false) };
        if let Err(error) = &ended
            && !ERROR_NOTIFY_ENUM_DIR.is(error)
        {
            // A server can refuse only here, and at once each time.
            crate::window::post_event(window, watch.event());
            return if has_read { End::Gone } else { End::Refused };
        }
        has_read = true;
        // A read whose records did not fit and were lost counts as a change of
        // everything.
        let change = ended.is_err() || length == 0 || counts(&buffer, length as usize, watch);
        if change {
            let now = Instant::now();
            burst = Some(burst.map_or((now, now), |(first, _)| (first, now)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Closing, End, HWND, Handle, Hold, MOMENT, RARELY, SOON, Shared, WATCHERS, counts, follow,
        open_and_follow, pause_after, set, without,
    };
    use crate::hidden::HiddenWindow;
    use crate::win32::{MSG, PM_REMOVE, PeekMessageW};
    use crate::window::{BACKGROUND_DONE, opened};
    use bracefly_core::ui::Event;
    use bracefly_core::watch::{Scope, Watch};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    /// Whether something keeps the folder at `path` from being renamed; it
    /// has its old name afterwards.
    fn is_held(path: &Path) -> bool {
        let other = path.with_extension("other");
        let renamed = std::fs::rename(path, &other).is_ok();
        if renamed {
            std::fs::rename(&other, path).expect("renamed back");
        }
        !renamed
    }

    /// On a shared drive the records come from the server, which can write anything there.
    #[test]
    fn a_record_that_reaches_beyond_its_buffer_is_not_followed() {
        let watch = Watch::new(PathBuf::from("C:\\work"), Scope::Tree);
        // The next record, what happened, the length of the name, and its letters.
        let record = |next: u32, length: u32| vec![next, 1, length, 0x0061_0061];
        let whole = 16;
        assert!(counts(&record(0, 4), whole, &watch));
        for (next, length) in [
            (0, 5),
            (0, 0x7FFF_FFFF),
            (0, u32::MAX),
            (3, 4),
            (u32::MAX, 4),
        ] {
            assert!(
                counts(&record(next, length), whole, &watch),
                "{next} {length}"
            );
        }
        // A name that counts for nothing leads to the next record, and that ends beyond.
        let watch = Watch::new(watch.folder, Scope::Entries);
        let deeper: Vec<u32> = "a\\bc"
            .encode_utf16()
            .collect::<Vec<_>>()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|two| u32::from(two[0]) | u32::from(two[1]) << 16)
            .collect();
        let record = |next: u32, length: u32| [&[next, 1, length][..], &deeper].concat();
        for next in [0, 20, 24, 0xFFFF_FFFC] {
            assert!(!counts(&record(next, 8), 20, &watch), "{next}");
        }
        // One byte too many, or a record that would begin at no whole number, and nobody
        // knows what happened: that counts as a change.
        for (next, length) in [(0, 9), (22, 8)] {
            assert!(counts(&record(next, length), 20, &watch), "{next} {length}");
        }
        assert!(!counts(&[], 0, &watch));
        // A name that reaches into the next record, where the same bytes say that there is no
        // further one: neither name counts, but nobody knows what happened.
        let both = [&[16, 1, 8, deeper[0], 0, 1, 8][..], &deeper].concat();
        assert!(counts(&both, 36, &watch));
    }

    #[test]
    fn a_folder_with_watched_folders_in_it_gets_another_name() {
        let place = std::env::temp_dir().join(format!("bracefly-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        std::fs::create_dir_all(place.join("a/b/c")).expect("a folder");
        let watch =
            |folder: &str, scope| Watch::new(place.join(folder).components().collect(), scope);
        let watches = [
            watch("", Scope::Tree),
            watch("a", Scope::Tree),
            watch("a/b/c", Scope::Entries),
        ];
        // No window: what is posted to it goes nowhere.
        let window = HWND(std::ptr::without_provenance_mut(1));
        let folder = place.join("a");
        assert!(!is_held(&folder));
        // The threads begin on their own time, and one that does not find its
        // folder, because it has the other name just then, ends.
        let mut pause = Duration::from_millis(20);
        loop {
            set(window, &watches);
            std::thread::sleep(pause);
            if is_held(&folder) {
                break;
            }
            set(window, &[]);
            pause *= 2;
            assert!(pause < Duration::from_secs(10), "nothing holds it");
        }
        let running = || WATCHERS.with_borrow(Vec::len);
        assert_eq!(running(), 3);
        let to = place.join("z");
        let renamed = without(&folder, || {
            // The one of the folder above stays.
            assert_eq!(running(), 1);
            std::fs::rename(&folder, &to)
        });
        renamed.expect("nothing holds the folder any more");
        assert!(to.join("b/c").is_dir());
        // The window is none of the open ones, so nothing begins again.
        assert_eq!(running(), 1);
        set(window, &[]);
        assert_eq!(running(), 0);
        std::fs::remove_dir_all(&place).expect("removed");
    }

    /// Also while the thread of the watch is just opening the folder.
    #[test]
    fn nothing_holds_a_folder_right_after_its_watch_has_ended() {
        let place = std::env::temp_dir().join(format!("bracefly-end-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        std::fs::create_dir_all(place.join("a/b")).expect("a folder");
        let window = HWND(std::ptr::without_provenance_mut(2));
        let watch = Watch::new(place.join("a/b"), Scope::Entries);
        let (from, to) = (place.join("a"), place.join("z"));
        let mut held = 0;
        for turn in 0..400_u32 {
            set(window, std::slice::from_ref(&watch));
            // From no pause at all to one in which the thread is there.
            let begun = Instant::now();
            while begun.elapsed() < Duration::from_micros(u64::from(turn)) {
                std::hint::spin_loop();
            }
            match without(&from, || std::fs::rename(&from, &to)) {
                Ok(()) => std::fs::rename(&to, &from).expect("renamed back"),
                Err(_) => held += 1,
            }
        }
        assert_eq!(held, 0);
        std::fs::remove_dir_all(&place).expect("removed");
    }

    /// Whoever ended the watch does not wait for the thread any more, so it
    /// must not open the folder: here it would find that there is none.
    #[test]
    fn a_thread_that_is_told_to_stop_opens_nothing() {
        let watch = Watch::new(
            std::env::temp_dir().join("bracefly-no-such-folder"),
            Scope::Entries,
        );
        let shared = Shared::new().expect("an event");
        let done = Handle::event().expect("an event");
        let window = HWND(std::ptr::without_provenance_mut(3));
        let tried = || open_and_follow(&watch, window, &shared, done.get(), None);
        assert_eq!(tried(), End::Gone);
        shared.stop();
        assert_eq!(tried(), End::Stopped);
    }

    /// A link can take the place of a folder at any time, and Windows signs in where it leads
    /// as soon as somebody opens it. This one leads back here by a name of the kernel, which
    /// counts as a way to another computer.
    #[test]
    fn a_folder_that_became_a_link_to_another_computer_is_not_opened() {
        let place = std::env::temp_dir().join(format!("bracefly-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        std::fs::create_dir_all(place.join("home")).expect("a folder");
        let away = format!("\\\\?\\GLOBALROOT\\??\\{}", place.join("home").display());
        let is_made = std::os::windows::fs::symlink_dir(away, place.join("a")).is_ok();
        let window = HWND(std::ptr::without_provenance_mut(4));
        let end = |name: &str| {
            let shared = Shared::new().expect("an event");
            let done = Handle::event().expect("an event");
            let watch = Watch::new(place.join(name), Scope::Entries);
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    std::thread::sleep(3 * MOMENT);
                    shared.stop();
                });
                open_and_follow(&watch, window, &shared, done.get(), None)
            })
        };
        // Not everybody may make a link.
        if is_made {
            assert!(Handle::folder(&place.join("a")).is_some());
            assert_eq!((end("home"), end("a")), (End::Stopped, End::Gone));
            let pause = |name: &str| {
                let watch = Watch::new(place.join(name), Scope::Entries);
                pause_after(End::Refused, &watch)
            };
            assert_eq!((pause("home"), pause("a")), (Some(RARELY), Some(SOON)));
        }
        std::fs::remove_dir_all(&place).expect("removed");
    }

    #[test]
    fn the_end_of_a_watch_waits_for_an_open_folder_and_only_a_moment_for_another() {
        let shared = Shared::new().expect("an event");
        // Nothing is open; a busy machine can hold a call or two.
        let waits = (0..5).map(|_| {
            let begun = Instant::now();
            shared.stop();
            begun.elapsed()
        });
        assert!(waits.min().is_some_and(|wait| wait < MOMENT));
        shared.set(Hold::Opening);
        let begun = Instant::now();
        shared.stop();
        let waited = begun.elapsed();
        assert!((MOMENT..20 * MOMENT).contains(&waited), "{waited:?}");
        // A thread that has the folder open by then is waited for to the end. A try in which a
        // busy machine held that thread up says nothing.
        let waits_for_it = || {
            shared.set(Hold::Opening);
            let begun = Instant::now();
            std::thread::scope(|scope| {
                let opens = scope.spawn(|| {
                    std::thread::sleep(MOMENT / 4);
                    shared.set(Hold::Open);
                    let opened = begun.elapsed();
                    std::thread::sleep(2 * MOMENT);
                    drop(Closing(&shared));
                    opened
                });
                shared.stop();
                let waited = begun.elapsed();
                let opened = opens.join().expect("no panic");
                (opened < MOMENT / 2).then_some(waited)
            })
        };
        let waited = (0..50).find_map(|_| waits_for_it());
        assert!(waited.is_some_and(|waited| waited >= 2 * MOMENT));
    }

    /// How often `window` is told of `expected`, and of nothing else, until `is_enough`, at
    /// most for ten seconds.
    fn heard(
        window: &HiddenWindow,
        expected: &Event,
        mut is_enough: impl FnMut(usize) -> bool,
    ) -> usize {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut count = 0;
        while !is_enough(count) {
            assert!(Instant::now() < deadline, "told {count} times");
            let mut message = MSG::default();
            let (place, kind) = (&raw mut message, BACKGROUND_DONE);
            // SAFETY: a window of this thread, whose messages of this kind hold
            // an event in a box.
            unsafe {
                if PeekMessageW(place, Some(window.0), kind, kind, PM_REMOVE).as_bool() {
                    let event = opened::<Event>(kind, message.lParam);
                    assert_eq!(event.as_ref(), Some(expected));
                    count += 1;
                }
            }
            std::thread::yield_now();
        }
        count
    }

    #[test]
    fn a_folder_that_comes_back_is_watched_again() {
        let place = std::env::temp_dir().join(format!("bracefly-back-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        let folder = place.join("a");
        std::fs::create_dir_all(&folder).expect("a folder");
        let window = HiddenWindow::new();
        let watch = Watch::new(folder.clone(), Scope::Entries);
        set(window.0, &[watch]);
        // The thread begins on its own time, and says so. From then on nothing is missed.
        heard(&window, &Event::Watched, |count| count > 0);
        std::fs::write(folder.join("b.txt"), "a").expect("a file");
        heard(&window, &Event::FilesChanged, |count| count > 0);
        for _ in 0..2 {
            std::fs::remove_dir_all(&folder).expect("removed");
            heard(&window, &Event::FilesChanged, |count| count > 0);
            // The bursts of the removal are over.
            std::thread::sleep(Duration::from_millis(200));
            heard(&window, &Event::FilesChanged, |_| true);
            std::fs::create_dir(&folder).expect("a folder");
            // What came with the folder or before the watch went unseen.
            heard(&window, &Event::Watched, |count| count > 0);
            std::fs::write(folder.join("b.txt"), "b").expect("a file");
            heard(&window, &Event::FilesChanged, |count| count > 0);
        }
        set(window.0, &[]);
        std::fs::remove_dir_all(&place).expect("removed");
    }

    /// The system refuses to tell of changes in a file, as some file systems do for every
    /// folder.
    #[test]
    fn where_the_system_tells_nothing_the_window_looks_now_and_then() {
        let place = std::env::temp_dir().join(format!("bracefly-mute-{}", std::process::id()));
        std::fs::write(&place, "a").expect("a file");
        let window = HiddenWindow::new();
        let watch = Watch::new(place.clone(), Scope::Entries);
        let shared = Shared::new().expect("an event");
        let done = Handle::event().expect("an event");
        let file = Handle::open(&place).expect("the file");
        for _ in 0..3 {
            let untold = watch.first_event();
            let end = follow(file.get(), done.get(), &watch, window.0, &shared, untold);
            assert_eq!(end, End::Refused);
        }
        // All that it was told is there by now.
        let mut looks = 0..20;
        let told = heard(&window, &Event::FilesChanged, |_| looks.next().is_none());
        assert_eq!(told, 3);
        drop(file);
        std::fs::remove_file(&place).expect("removed");
        // As long as such a folder is there, the next look can wait.
        let folder = Watch::new(std::env::temp_dir(), Scope::Entries);
        assert_eq!(pause_after(End::Refused, &folder), Some(RARELY));
        assert_eq!(pause_after(End::Refused, &watch), Some(SOON));
        assert_eq!(pause_after(End::Gone, &folder), Some(SOON));
        assert_eq!(pause_after(End::Stopped, &folder), None);
    }

    /// Windows opens a file for this just as it does a folder.
    #[test]
    fn a_file_in_the_place_of_a_folder_tells_nothing_until_the_folder_is_back() {
        let place = std::env::temp_dir().join(format!("bracefly-file-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        std::fs::create_dir_all(&place).expect("a folder");
        let folder = place.join("a");
        std::fs::write(&folder, "a").expect("a file");
        assert!(Handle::folder(&folder).is_none());
        let window = HiddenWindow::new();
        set(window.0, &[Watch::new(folder.clone(), Scope::Entries)]);
        // It is looked for a few times meanwhile.
        std::thread::sleep(4 * SOON);
        std::fs::remove_file(&folder).expect("removed");
        std::fs::create_dir(&folder).expect("a folder");
        assert!(Handle::folder(&folder).is_some());
        // Nothing else was said before.
        heard(&window, &Event::Watched, |count| count > 0);
        set(window.0, &[]);
        std::fs::remove_dir_all(&place).expect("removed");
    }

    /// The records of changes to `names`, as the system writes them, and how
    /// many bytes they have: each begins at a multiple of four, and the last
    /// one ends with its name.
    fn records(names: &[&str]) -> (Vec<u32>, usize) {
        let mut words: Vec<u32> = Vec::new();
        let mut end = 0;
        for (index, name) in names.iter().enumerate() {
            let name: Vec<u16> = name.encode_utf16().collect();
            let bytes = u32::try_from(name.len() * 2).expect("a short name");
            // The head: where the next record begins, what happened, and the
            // length of the name, which follows in 16-bit units.
            let length = 12 + bytes.next_multiple_of(4);
            let is_last = index + 1 == names.len();
            end = words.len() * 4 + 12 + name.len() * 2;
            words.extend([if is_last { 0 } else { length }, 1, bytes]);
            for pair in name.chunks(2) {
                let second = pair.get(1).copied().unwrap_or_default();
                words.push(u32::from(pair[0]) | u32::from(second) << 16);
            }
        }
        (words, end)
    }

    #[test]
    fn a_burst_counts_when_one_of_its_records_does() {
        let found = |scope: &Scope, names: &[&str]| {
            let watch = Watch::new(PathBuf::from("C:\\work"), scope.clone());
            let (records, end) = records(names);
            super::counts(&records, end, &watch)
        };
        let skipped = "crates\\x\\target\\debug\\a.o";
        for (scope, names, is_counted) in [
            (Scope::Tree, &["src\\main.rs"][..], true),
            (
                Scope::Tree,
                &["node_modules\\pkg\\index.js", skipped],
                false,
            ),
            (Scope::Tree, &[skipped, ".git\\index.lock", "a.txt"], true),
            // A skipped folder itself is an entry of the tree.
            (Scope::Tree, &["node_modules"], true),
            (Scope::Entries, &["a.txt"], true),
            // Names of one letter, alone and as the last one.
            (Scope::Entries, &["b"], true),
            (Scope::Tree, &[skipped, "b"], true),
            (Scope::Entry("settings.toml".into()), &["a.txt", "b"], false),
            (
                Scope::Entry("settings.toml".into()),
                &["a.txt", "Settings.toml"],
                true,
            ),
        ] {
            assert_eq!(found(&scope, names), is_counted, "{scope:?} {names:?}");
        }
        assert!(!found(&Scope::Tree, &[]), "no record");
    }
}
