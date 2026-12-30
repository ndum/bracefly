//! Watching folders for changes made by other programs: an FSEvents stream per
//! watched folder, with events per file, whose callback runs on a serial queue
//! of its own. FSEvents collects a burst for 75 milliseconds and calls back
//! once for it; when anything in the burst counts for the watch, the window
//! gets the event of the watch once through the main queue. A stream always
//! watches the whole tree, so what happens below a folder whose own entries
//! alone count reaches the callback, too. Lost events, a rescan that FSEvents
//! asks for and a moved or deleted folder count as changes, and the core then
//! checks every open file.

use std::cell::RefCell;
use std::ffi::{CStr, OsStr, c_char, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;

use bracefly_core::watch::Watch;
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2_core_foundation::{CFArray, CFString};
use objc2_core_services::{
    ConstFSEventStreamRef, FSEventStreamContext, FSEventStreamCreate, FSEventStreamEventFlags,
    FSEventStreamEventId, FSEventStreamInvalidate, FSEventStreamRef, FSEventStreamRelease,
    FSEventStreamSetDispatchQueue, FSEventStreamStart, FSEventStreamStop,
    kFSEventStreamCreateFlagFileEvents, kFSEventStreamCreateFlagWatchRoot,
    kFSEventStreamEventFlagKernelDropped, kFSEventStreamEventFlagMustScanSubDirs,
    kFSEventStreamEventFlagRootChanged, kFSEventStreamEventFlagUserDropped,
};

/// `kFSEventStreamEventIdSinceNow` of FSEvents.h: the events from now on.
const SINCE_NOW: FSEventStreamEventId = u64::MAX;
/// How long FSEvents collects a burst before it calls back, in seconds.
const LATENCY: f64 = 0.075;
/// The flags of an event that make it count whatever its path.
const EVERYTHING: FSEventStreamEventFlags = kFSEventStreamEventFlagMustScanSubDirs
    | kFSEventStreamEventFlagUserDropped
    | kFSEventStreamEventFlagKernelDropped
    | kFSEventStreamEventFlagRootChanged;

thread_local! {
    /// The streams of the windows, on the main thread.
    static WATCHERS: RefCell<Vec<Watcher>> = const { RefCell::new(Vec::new()) };
}

/// What the callback of a stream knows.
struct Context {
    /// The watched folder as FSEvents spells it, with links resolved.
    folder: PathBuf,
    watch: Watch,
    /// The window to tell.
    window: u64,
}

/// One watched folder of a window and its stream.
struct Watcher {
    window: u64,
    watch: Watch,
    stream: FSEventStreamRef,
    queue: DispatchRetained<DispatchQueue>,
    context: *mut Context,
}

/// Watches the folders of `watches` for window `window` and no others for
/// it.
pub(crate) fn set(window: u64, watches: &[Watch]) {
    WATCHERS.with(|watchers| {
        let mut watchers = watchers.borrow_mut();
        watchers.retain(|watcher| watcher.window != window || watches.contains(&watcher.watch));
        for watch in watches {
            if watchers
                .iter()
                .any(|watcher| watcher.window == window && watcher.watch == *watch)
            {
                continue;
            }
            if let Some(watcher) = Watcher::start(window, watch.clone()) {
                watchers.push(watcher);
            }
        }
    });
}

impl Watcher {
    /// Starts the stream of `watch` for `window`; `None` when FSEvents
    /// refuses it.
    fn start(window: u64, watch: Watch) -> Option<Self> {
        let folder = std::fs::canonicalize(&watch.folder).unwrap_or_else(|_| watch.folder.clone());
        let path = CFString::from_str(&folder.to_string_lossy());
        let paths = CFArray::from_objects(&[&*path]);
        let context = Box::into_raw(Box::new(Context {
            folder,
            watch: watch.clone(),
            window,
        }));
        let mut stream_context = FSEventStreamContext {
            version: 0,
            info: context.cast(),
            retain: None,
            release: None,
            copyDescription: None,
        };
        // SAFETY: the callback has the signature FSEvents calls; the context
        // is copied by the call, and its `info` lives until the drop of the
        // watcher has ended every callback.
        let stream = unsafe {
            FSEventStreamCreate(
                None,
                Some(callback),
                &raw mut stream_context,
                paths.as_opaque(),
                SINCE_NOW,
                LATENCY,
                kFSEventStreamCreateFlagFileEvents | kFSEventStreamCreateFlagWatchRoot,
            )
        };
        if stream.is_null() {
            // SAFETY: no stream uses the context.
            drop(unsafe { Box::from_raw(context) });
            return None;
        }
        let queue = DispatchQueue::new("bracefly.watch", None);
        // SAFETY: a new stream, scheduled once on a serial queue.
        let started = unsafe {
            FSEventStreamSetDispatchQueue(stream, Some(&queue));
            FSEventStreamStart(stream)
        };
        if started && watch.tells_its_start() {
            crate::window::post(window, watch.event());
        }
        let watcher = Self {
            window,
            watch,
            stream,
            queue,
            context,
        };
        // A stream that did not start is stopped and freed by the drop.
        started.then_some(watcher)
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        // SAFETY: the stream is valid until it is released here.
        unsafe {
            FSEventStreamStop(self.stream);
            FSEventStreamInvalidate(self.stream);
            FSEventStreamRelease(self.stream);
        }
        // A callback that still runs on the stream's serial queue ends before
        // this block frees the context there.
        let context = self.context as usize;
        self.queue.exec_async(move || {
            // SAFETY: the stream is gone, and the queue has run its last
            // callback.
            drop(unsafe { Box::from_raw(context as *mut Context) });
        });
    }
}

/// Whether the change at `path` counts for the stream of `context`.
fn counts(context: &Context, path: &Path) -> bool {
    path.strip_prefix(&context.folder)
        // A path spelt otherwise is looked at by the core.
        .map_or(true, |relative| context.watch.counts(relative))
}

/// The callback of a stream, on its queue: one event to the window when a
/// change of the burst counts.
unsafe extern "C-unwind" fn callback(
    _stream: ConstFSEventStreamRef,
    info: *mut c_void,
    count: usize,
    paths: NonNull<c_void>,
    flags: NonNull<FSEventStreamEventFlags>,
    _ids: NonNull<FSEventStreamEventId>,
) {
    // SAFETY: `info` is the context of the stream, which lives until the
    // stream's queue has run this callback; without the flag for CF types,
    // the paths are `count` C strings, and the flags `count` numbers.
    let (changed, context) = unsafe {
        let context = &*info.cast::<Context>();
        let paths = paths.cast::<*const c_char>().as_ptr();
        let flags = flags.as_ptr();
        let changed = (0..count).any(|index| {
            if *flags.add(index) & EVERYTHING != 0 {
                return true;
            }
            let path = CStr::from_ptr(*paths.add(index));
            counts(context, Path::new(OsStr::from_bytes(path.to_bytes())))
        });
        (changed, context)
    };
    if changed {
        crate::window::post(context.window, context.watch.event());
    }
}
