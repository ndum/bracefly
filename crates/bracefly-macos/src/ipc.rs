//! The channel between a later start of Bracefly and the editor that runs on
//! macOS: a Unix domain socket in the user's Application Support folder, which
//! only the user can reach. The editor claims the socket through a lock file
//! before its windows, so that of two starts at the same moment only one
//! becomes the editor, and listens once its windows stand. A later start hands
//! its folders and files over the socket and ends, or with `--wait` waits until
//! the editor reports that the tabs of its files closed.
//!
//! A request is a list of fields, each ending in a zero byte: the header
//! `bracefly 1`, `wait` or `go`, the absolute paths, and an empty field. The
//! editor answers `taken` once a window takes the paths, which can wait for the
//! answer to a question that is open. When the editor ends before, the
//! connection does without a word, and the start tries again until it can
//! become the editor itself.
//!
//! macOS lets no program come to the front by itself while another one is
//! there, and the terminal is. So the start asks the system for it, which
//! knows the editor by its bundle.

use crate::apple::DispatchQueue;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs::{File, Permissions};
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bracefly_core::ui::HandOver;

/// The most bytes a request may have.
const LONGEST: usize = 1 << 20;
/// How long the editor waits when the system has no room for another start, before it
/// listens again.
const PAUSE: Duration = Duration::from_millis(100);
/// The most bytes macOS allows in the path of a socket, with its closing
/// zero.
const SOCKET_PATH: usize = 104;
/// What the editor answers once a window takes the paths.
const TAKEN: &[u8] = b"taken";

/// The connections of the command line tools that wait, by their numbers.
static WAITING: Mutex<Option<HashMap<u64, UnixStream>>> = Mutex::new(None);
/// The number of the last waiting tool.
static WAITS: AtomicU64 = AtomicU64::new(0);

/// The folders and files that a later start or the system hands over. When the
/// value goes before a window took them, the start hears that nobody has them.
pub(crate) struct Request {
    paths: Vec<PathBuf>,
    /// The start, and whether it waits until their tabs close.
    from: Option<(UnixStream, bool)>,
}

impl Request {
    /// What Finder or the Dock hands over.
    pub(crate) const fn of_the_system(paths: Vec<PathBuf>) -> Self {
        Self { paths, from: None }
    }

    /// Tells the start that a window takes its paths now, and returns them,
    /// with the number of a tool that waits.
    pub(crate) fn taken(self) -> (Vec<PathBuf>, Option<u64>) {
        let number = self.from.and_then(|(mut start, wait)| {
            let _ = start.write_all(TAKEN);
            wait.then(|| {
                let number = WAITS.fetch_add(1, Ordering::SeqCst) + 1;
                let mut waiting = locked(&WAITING);
                let waiting = waiting.get_or_insert_with(HashMap::new);
                waiting.insert(number, start);
                number
            })
        });
        (self.paths, number)
    }
}

/// What `mutex` guards; no thread leaves it half changed.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The socket of this editor, claimed before its windows.
pub struct Channel {
    listener: UnixListener,
    /// The lock that makes this editor the one of its socket while it runs.
    lock: File,
}

/// The socket of the editor `instance` (empty for the user's editor), in
/// Application Support, or in the user's temporary folder when that path is
/// too long for a socket.
fn socket_path(instance: &str) -> Option<PathBuf> {
    let name = format!("bracefly{instance}.sock");
    let path = crate::local_data_folder()?.join("Bracefly").join(&name);
    if path.as_os_str().len() < SOCKET_PATH {
        Some(path)
    } else {
        Some(std::env::temp_dir().join(name))
    }
}

/// The request for `paths`.
fn encode(paths: &[PathBuf], wait: bool) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut field = |text: &OsStr| {
        bytes.extend_from_slice(text.as_bytes());
        bytes.push(0);
    };
    field("bracefly 1".as_ref());
    field(if wait { "wait" } else { "go" }.as_ref());
    for path in paths {
        field(path.as_os_str());
    }
    bytes.push(0);
    bytes
}

/// The paths and the wish to wait of a whole request, if it is one.
fn decode(bytes: &[u8]) -> Option<(Vec<PathBuf>, bool)> {
    let mut fields = bytes.split(|byte| *byte == 0);
    if fields.next()? != b"bracefly 1" {
        return None;
    }
    let wait = match fields.next()? {
        b"wait" => true,
        b"go" => false,
        _ => return None,
    };
    let paths = fields
        .take_while(|field| !field.is_empty())
        .map(|field| PathBuf::from(OsStr::from_bytes(field)))
        .collect();
    Some((paths, wait))
}

/// Claims the socket of the editor `instance` (empty for the user's
/// editor); `None` when another editor holds it.
#[must_use]
pub fn claim(instance: &str) -> Option<Channel> {
    let socket = socket_path(instance)?;
    std::fs::create_dir_all(socket.parent()?).ok()?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(socket.with_extension("lock"))
        .ok()?;
    lock.try_lock().ok()?;
    // A socket left by an editor that ended goes.
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).ok()?;
    std::fs::set_permissions(&socket, Permissions::from_mode(0o600)).ok()?;
    Some(Channel { listener, lock })
}

/// Listens on `channel` for later starts, in a thread of its own; each
/// start is served in a thread of its own too, so that one that sends
/// nothing holds up no other.
pub(crate) fn serve(channel: Channel) {
    std::thread::spawn(move || {
        let Channel { listener, lock } = channel;
        for stream in listener.incoming() {
            // A start that nobody can serve now hears the end of its line. Without this
            // pause the thread would ask again and again for what the system lacks.
            let begun = stream.and_then(|stream| {
                let own = std::thread::Builder::new();
                own.spawn(move || take(stream))
            });
            if begun.is_err() {
                std::thread::sleep(PAUSE);
            }
        }
        drop(lock);
    });
}

/// Reads the request of the start on `stream` and hands it to the editor on
/// the main thread.
fn take(mut stream: UnixStream) {
    let Some((paths, wait)) = read_request(&mut stream) else {
        return;
    };
    let from = Some((stream, wait));
    let request = Request { paths, from };
    DispatchQueue::main().exec_async(move || crate::window::open_from_outside(request));
}

/// Reads a whole request from `stream`, at most [`LONGEST`] bytes.
fn read_request(stream: &mut UnixStream) -> Option<(Vec<PathBuf>, bool)> {
    let mut bytes = Vec::new();
    let mut buffer = [0_u8; 4096];
    loop {
        let read = stream.read(&mut buffer).ok()?;
        if read == 0 {
            return None;
        }
        bytes.extend_from_slice(&buffer[..read]);
        if bytes.len() > LONGEST {
            return None;
        }
        // A request ends with an empty field after its last one.
        if bytes.ends_with(&[0, 0])
            && let Some(request) = decode(&bytes)
        {
            return Some(request);
        }
    }
}

/// Tells the command line tool that waits with the number `number` that it
/// may end, by a word and the end of its connection.
pub(crate) fn release(number: u64) {
    // The word can take its time, and nobody else waits for that.
    let stream = locked(&WAITING)
        .as_mut()
        .and_then(|waiting| waiting.remove(&number));
    if let Some(mut stream) = stream {
        let _ = stream.write_all(b"done");
    }
}

/// The app bundle in which `program` lies, if it lies in one.
fn bundle_of(program: &Path) -> Option<&Path> {
    let bundle = program.ancestors().nth(3)?;
    let is_bundle = bundle
        .extension()
        .is_some_and(|extension| extension == "app");
    is_bundle.then_some(bundle)
}

/// The app bundle that this program lies in.
pub(crate) fn own_bundle() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    bundle_of(&program).map(Path::to_owned)
}

/// Starts the editor in a process of its own: its bundle through the system
/// when the program lies in one, which brings an editor that runs already to
/// the front, and else this program in a process group of its own.
///
/// # Errors
///
/// If the system starts no process.
pub fn start_editor() -> std::io::Result<()> {
    let mut command = if let Some(bundle) = own_bundle() {
        let mut command = Command::new("/usr/bin/open");
        command.arg("-a").arg(bundle);
        command
    } else {
        let mut command = Command::new(std::env::current_exe()?);
        command.process_group(0);
        command
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
}

/// Brings the user's editor to the front, which has just taken paths. One that
/// runs without a bundle asks for it itself.
fn bring_to_front() {
    if own_bundle().is_some() {
        let _ = start_editor();
    }
}

/// Hands `paths` to the editor `instance` (empty for the user's editor) if
/// one runs; with `wait`, returns only when the editor reports that the tabs
/// of the files closed, or ends.
#[must_use]
pub fn hand_over(instance: &str, paths: &[PathBuf], wait: bool) -> HandOver {
    let socket = socket_path(instance);
    let Some(socket) = socket else {
        return HandOver::NoEditor;
    };
    let mut stream = match UnixStream::connect(socket) {
        Ok(stream) => stream,
        // The socket of an editor that root started.
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return HandOver::Refused,
        Err(_) => return HandOver::NoEditor,
    };
    if paths.is_empty() && !wait && !started_from_terminal() && own_bundle().is_some() {
        return hand_over_opened(stream);
    }
    if !ask(&mut stream, paths, wait) {
        return HandOver::NoEditor;
    }
    // Only for a person who asked: a start by the system would have it start the
    // bundle once more, and so on, while the editor that took the paths is
    // another copy of the program.
    if instance.is_empty() && (wait || started_from_terminal()) {
        bring_to_front();
    }
    // The editor closes the connection of a request without `wait` at once, and
    // of one with `wait` when the tabs of the files closed.
    let _ = stream.read_to_end(&mut Vec::new());
    HandOver::Done
}

/// Asks the editor at the other end of `stream` to open `paths`; returns
/// whether a window takes them.
fn ask(stream: &mut UnixStream, paths: &[PathBuf], wait: bool) -> bool {
    stream.write_all(&encode(paths, wait)).is_ok()
        && stream.read_exact(&mut [0; TAKEN.len()]).is_ok()
}

/// Hands over what the system started this bundle for, while another copy of
/// the program is the editor: the system tells it to an application, and not
/// on the command line.
fn hand_over_opened(mut stream: UnixStream) -> HandOver {
    let paths = crate::window::paths_of_launch();
    if !ask(&mut stream, &paths, false)
        && let Ok(program) = std::env::current_exe()
    {
        // That editor has just ended. This process has launched once and
        // cannot do so again, so another one becomes the next editor.
        let _ = Command::new(program).args(paths).spawn();
    }
    HandOver::Done
}

/// Whether this program was started from a terminal: then its input is the
/// terminal's.
#[must_use]
pub fn started_from_terminal() -> bool {
    use std::io::IsTerminal;
    std::io::stdin().is_terminal()
}

#[cfg(test)]
mod tests {
    use super::{HandOver, bundle_of, claim, decode, encode, hand_over, socket_path};
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    #[test]
    fn a_program_knows_its_bundle() {
        let of = |program: &'static str| bundle_of(Path::new(program));
        let program = "/Applications/Bracefly.app/Contents/MacOS/bracefly";
        let bundle = Path::new("/Applications/Bracefly.app");
        assert_eq!(of(program), Some(bundle));
        assert_eq!(of("/work/target/debug/bracefly"), None);
        assert_eq!(of("/bracefly"), None);
    }

    /// Of two editors one gets the channel, which only the user reaches, and when
    /// it ends, the next one does.
    #[test]
    fn one_editor_at_a_time_has_the_channel() {
        let instance = format!("-test-{}", std::process::id());
        assert_eq!(hand_over(&instance, &[], false), HandOver::NoEditor);
        for _ in 0..2 {
            let channel = claim(&instance).expect("nobody has it");
            assert!(claim(&instance).is_none());
            let socket = socket_path(&instance).expect("its place");
            let data = std::fs::metadata(&socket).expect("the socket");
            assert_eq!(data.permissions().mode() & 0o777, 0o600);
            drop(channel);
            assert_eq!(hand_over(&instance, &[], false), HandOver::NoEditor);
        }
        let socket = socket_path(&instance).expect("its place");
        for left in [socket.with_extension("lock"), socket] {
            std::fs::remove_file(left).expect("it goes");
        }
    }

    #[test]
    fn a_request_reads_back_as_it_was_written() {
        let paths = vec![PathBuf::from("/srv/a b.txt"), PathBuf::from("/srv/ü/c")];
        let bytes = encode(&paths, true);
        assert_eq!(decode(&bytes), Some((paths, true)));
        assert_eq!(decode(&encode(&[], false)), Some((Vec::new(), false)));
        assert_eq!(decode(b"a\0\0"), None);
    }
}
