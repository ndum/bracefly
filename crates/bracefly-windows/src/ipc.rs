//! The channel between a later start of Bracefly and the editor that runs: a
//! named pipe of the user and the session. The editor makes the pipe before its
//! windows, so that of two starts at the same moment only one becomes the
//! editor, and listens on it once its windows stand. A later start hands its
//! folders and files over the pipe and ends, or with `--wait` waits until the
//! editor reports that the tabs of its files closed, as Git needs for a commit
//! message. The pipe refuses clients of other machines, and a later start talks
//! only to an editor of its own user. Before it hands over, it lets the editor
//! take the foreground, so that the editor can bring its window to the front,
//! as VS Code and Zed do.
//!
//! A request is a list of UTF-16 fields, each ending in a zero: the header
//! `bracefly 1`, `wait` or `go`, the absolute paths, and an empty field. The
//! editor answers `taken` once a window takes the paths, which can wait for the
//! answer to a question that is open. When no window takes them, because the
//! last one closes, it closes the pipe without a word, and the start tries
//! again until it can become the editor itself.
//!
//! The name of the pipe is known to everybody. So nobody but the user can open the
//! pipe of an editor, and a start looks who owns the one that it found before it
//! says anything: another program can have made one of this name first.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString, c_void};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bracefly_core::ui::HandOver;

use crate::file::for_owner_alone;
use crate::guard::is_elevated;
use crate::win32::{
    AllowSetForegroundWindow, CloseHandle, ConnectNamedPipe, CreateFileW, CreateNamedPipeW,
    ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, ERROR_SUCCESS, EqualSid,
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_SHARE_MODE, GENERIC_READ, GENERIC_WRITE, GetCurrentProcess,
    GetCurrentProcessId, GetNamedPipeServerProcessId, GetSecurityInfo, GetTokenInformation, HANDLE,
    HLOCAL, HWND, LocalFree, MSG, OPEN_EXISTING, OWNER_SECURITY_INFORMATION, OpenProcess,
    OpenProcessToken, PCWSTR, PIPE_ACCESS_DUPLEX, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT, PM_REMOVE,
    PROCESS_QUERY_LIMITED_INFORMATION, PSECURITY_DESCRIPTOR, PSID, PeekMessageW,
    ProcessIdToSessionId, ReadFile, SE_KERNEL_OBJECT, SECURITY_IDENTIFICATION,
    SECURITY_SQOS_PRESENT, TOKEN_INFORMATION_CLASS, TOKEN_QUERY, TokenOwner, TokenUser, WM_APP,
    WaitNamedPipeW, WriteFile,
};
use crate::window::{opened, post_box};
use crate::{handle_of, wide};

/// The message that hands a window what a later start asks for: `lparam` holds
/// the boxed [`Request`].
pub(crate) const OPEN_REQUEST: u32 = WM_APP + 8;

/// The most bytes a request may have.
const LONGEST: usize = 1 << 21;
/// How long the editor waits when the system has no thread or no pipe for it, before it
/// tries again.
const PAUSE: Duration = Duration::from_secs(1);

/// A window of the editor that takes the paths of later starts, as a
/// number; zero while there is none.
static TARGET: Mutex<isize> = Mutex::new(0);
/// The pipes of the command line tools that wait, by their numbers.
static WAITING: Mutex<Option<HashMap<u64, Pipe>>> = Mutex::new(None);
/// The number of the last waiting tool.
static WAITS: AtomicU64 = AtomicU64::new(0);

/// The pipe of this editor, made before its windows.
pub struct Channel {
    /// The name of the pipe, ending in a zero.
    name: Vec<u16>,
    /// The first instance of the pipe.
    first: Pipe,
}

/// An instance of the pipe, which closes with the value.
struct Pipe(OwnedHandle);

impl Pipe {
    fn handle(&self) -> HANDLE {
        handle_of(&self.0)
    }

    /// Sends `word` to the start at the other end.
    fn say(&self, word: &[u8]) {
        // SAFETY: a connected pipe of this process, whose other end reads what
        // comes until the pipe ends.
        unsafe {
            let _ = WriteFile(self.handle(), word, None, None);
        }
    }
}

/// The folders and files that a later start hands over. When the value goes
/// before a window took them, the start hears that nobody has them.
pub(crate) struct Request {
    paths: Vec<PathBuf>,
    /// Whether the start waits until their tabs close.
    wait: bool,
    pipe: Pipe,
}

impl Request {
    /// Tells the start that a window takes its paths now, and returns them,
    /// with the number of a tool that waits.
    pub(crate) fn taken(self) -> (Vec<PathBuf>, Option<u64>) {
        self.pipe.say(b"taken");
        let number = self.wait.then(|| {
            let number = WAITS.fetch_add(1, Ordering::SeqCst) + 1;
            let mut waiting = locked(&WAITING);
            let waiting = waiting.get_or_insert_with(HashMap::new);
            waiting.insert(number, self.pipe);
            number
        });
        (self.paths, number)
    }
}

/// What `mutex` guards; no thread leaves it half changed.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The name of the pipe of this user in this session for the editor
/// `instance` (empty for the user's editor), ending in a zero.
fn pipe_name(instance: &str) -> Vec<u16> {
    let user: String = std::env::var("USERNAME")
        .unwrap_or_default()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    let mut session = 0_u32;
    // SAFETY: a query of this process's session.
    unsafe {
        let _ = ProcessIdToSessionId(GetCurrentProcessId(), &raw mut session);
    }
    wide(format!(r"\\.\pipe\bracefly-{user}-{session}{instance}"))
}

/// The request for `paths`.
fn encode(paths: &[PathBuf], wait: bool) -> Vec<u8> {
    let mut units: Vec<u16> = Vec::new();
    let mut field = |text: &OsStr| {
        units.extend(text.encode_wide());
        units.push(0);
    };
    field("bracefly 1".as_ref());
    field(if wait { "wait" } else { "go" }.as_ref());
    for path in paths {
        field(path.as_os_str());
    }
    units.push(0);
    units.iter().flat_map(|unit| unit.to_le_bytes()).collect()
}

/// The paths and the wish to wait of a whole request, if it is one.
fn decode(units: &[u16]) -> Option<(Vec<PathBuf>, bool)> {
    let mut fields = units.split(|unit| *unit == 0);
    if fields.next()? != "bracefly 1".encode_utf16().collect::<Vec<_>>().as_slice() {
        return None;
    }
    let wait = match String::from_utf16(fields.next()?).ok()?.as_str() {
        "wait" => true,
        "go" => false,
        _ => return None,
    };
    let paths = fields
        .take_while(|field| !field.is_empty())
        .map(|field| PathBuf::from(OsString::from_wide(field)))
        .collect();
    Some((paths, wait))
}

/// The UTF-16 units of `bytes`, which must be whole.
fn units_of(bytes: &[u8]) -> Vec<u16> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect()
}

/// Names a window of the editor that takes the paths of later starts; none
/// when the editor has no window left. From then on no request comes to the one
/// named before.
pub(crate) fn set_target(window: Option<HWND>) {
    *locked(&TARGET) = window.map_or(0, |window| window.0 as isize);
}

/// The window named last, for any thread.
pub(crate) fn target() -> Option<HWND> {
    let target = *locked(&TARGET);
    (target != 0).then_some(HWND(target as *mut c_void))
}

/// The requests that wait in the queue of `window`, which is closing, for
/// another one.
pub(crate) fn waiting_for(window: HWND) -> Vec<Request> {
    let mut requests = Vec::new();
    let mut message = MSG::default();
    let place = &raw mut message;
    // SAFETY: a window of this thread, whose messages of this kind hold a boxed
    // request.
    unsafe {
        while PeekMessageW(place, Some(window), OPEN_REQUEST, OPEN_REQUEST, PM_REMOVE).as_bool() {
            requests.extend(opened::<Request>(OPEN_REQUEST, message.lParam));
        }
    }
    requests
}

/// Makes the pipe of the editor `instance` (empty for the user's editor);
/// `None` when another editor made it first.
#[must_use]
pub fn claim(instance: &str) -> Option<Channel> {
    let name = pipe_name(instance);
    let first = create_instance(&name, true)?;
    Some(Channel { name, first })
}

/// Listens on `channel` for later starts, in a thread of its own; each
/// start is served in a thread of its own too, so that one that sends
/// nothing holds up no other.
pub(crate) fn serve(channel: Channel) {
    let listen = move || {
        let mut pipe = channel.first;
        loop {
            pipe = connect(pipe, &channel.name, |pipe| {
                // A start that nobody can serve now hears the end of its pipe.
                let _ = std::thread::Builder::new().spawn(move || take(pipe));
            });
        }
    };
    // Without a thread the pipe goes, and a later start becomes an editor of its own.
    let _ = std::thread::Builder::new().spawn(listen);
}

/// Waits for a start at the instance `pipe` of the pipe `name`, gives it to `serve` and
/// returns the instance for the next one. That is there before `serve` can end the first
/// one: a start that comes when there is none finds no editor and becomes a second one.
fn connect(pipe: Pipe, name: &[u16], serve: impl FnOnce(Pipe)) -> Pipe {
    // SAFETY: a pipe instance of this process.
    let connected = unsafe { ConnectNamedPipe(pipe.handle(), None) };
    let next = create_instance(name, false);
    match connected {
        Err(error) if !ERROR_PIPE_CONNECTED.is(&error) => drop(pipe),
        _ => serve(pipe),
    }
    next.unwrap_or_else(|| {
        loop {
            std::thread::sleep(PAUSE);
            // There can be none of this editor by now, and nobody joins the pipe that
            // somebody else made with this name meanwhile.
            if let Some(next) = create_instance(name, true) {
                break next;
            }
        }
    })
}

/// A new instance of the pipe `name`, which only the user can open; with
/// `first`, only if no other process made the pipe.
fn create_instance(name: &[u16], first: bool) -> Option<Pipe> {
    let mode = if first {
        PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE
    } else {
        PIPE_ACCESS_DUPLEX
    };
    let made = for_owner_alone(|attributes| {
        // SAFETY: the name ends in a zero; the new handle belongs to the value.
        unsafe {
            let handle = CreateNamedPipeW(
                PCWSTR(name.as_ptr()),
                mode,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                4096,
                65536,
                0,
                Some(&raw const *attributes),
            );
            (!handle.is_invalid()).then(|| Pipe(OwnedHandle::from_raw_handle(handle.0)))
        }
    });
    made.ok().flatten()
}

/// Reads the request of the start connected to `pipe` and hands it to a window
/// of the editor, if there is one.
fn take(pipe: Pipe) {
    let Some((paths, wait)) = read_request(pipe.handle()) else {
        return;
    };
    let request = Request { paths, wait, pipe };
    // Held until the message is in the queue, where the window finds it when it
    // closes. Without a window the message would go to this thread.
    let target = locked(&TARGET);
    if *target != 0 {
        post_box(HWND(*target as *mut c_void), OPEN_REQUEST, request);
    }
}

/// Reads a whole request from `handle`, at most [`LONGEST`] bytes.
fn read_request(handle: HANDLE) -> Option<(Vec<PathBuf>, bool)> {
    let mut bytes = Vec::new();
    let mut buffer = [0_u8; 4096];
    loop {
        let mut read = 0_u32;
        // SAFETY: a connected pipe and a buffer of its size.
        unsafe { ReadFile(handle, &mut buffer, Some(&raw mut read), None) }.ok()?;
        if read == 0 {
            return None;
        }
        bytes.extend_from_slice(&buffer[..read as usize]);
        if bytes.len() > LONGEST {
            return None;
        }
        // A request ends with an empty field after its last one.
        if bytes.len() % 2 == 0
            && bytes.ends_with(&[0, 0, 0, 0])
            && let Some(request) = decode(&units_of(&bytes))
        {
            return Some(request);
        }
    }
}

/// Tells the command line tool that waits with the number `number` that it
/// may end, by a word and the end of its pipe.
pub(crate) fn release(number: u64) {
    // The word can take its time, and nobody else waits for that.
    let pipe = locked(&WAITING)
        .as_mut()
        .and_then(|waiting| waiting.remove(&number));
    if let Some(pipe) = pipe {
        pipe.say(b"done");
    }
}

/// What the token of the process `process` says of `class`, one of the two that are a
/// single identifier with its security: the user, or who owns what the process makes.
/// The first field is the address of that within the rest.
fn identifier_of(process: HANDLE, class: TOKEN_INFORMATION_CLASS) -> Option<Vec<u64>> {
    let mut token = HANDLE::default();
    // SAFETY: a query of the token of a process handle the caller holds.
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) }.ok()?;
    let mut length = 0_u32;
    // SAFETY: the first call only asks for the length.
    let _ = unsafe { GetTokenInformation(token, class, None, 0, &raw mut length) };
    // Whole u64 keep the structure aligned.
    let mut buffer = vec![0_u64; (length as usize).div_ceil(8)];
    // SAFETY: a buffer of at least `length` bytes; the token is not used after it.
    let got = unsafe {
        let place = Some(buffer.as_mut_ptr().cast());
        let got = GetTokenInformation(token, class, place, length, &raw mut length);
        let _ = CloseHandle(token);
        got
    };
    got.ok().filter(|()| !buffer.is_empty()).map(|()| buffer)
}

/// Whether the identifier at `owner` is that of the user of this process, or of whom
/// this process makes things for: with the rights of an administrator these are the
/// administrators together.
///
/// # Safety
///
/// `owner` must be a whole identifier.
unsafe fn is_own(owner: PSID) -> bool {
    // SAFETY: the pseudo handle of this process, which needs no closing.
    let process = unsafe { GetCurrentProcess() };
    [TokenUser, TokenOwner].into_iter().any(|class| {
        let own = identifier_of(process, class);
        // SAFETY: both structures begin with the address of an identifier, which lies in
        // the buffer behind it.
        own.is_some_and(|own| unsafe { EqualSid(owner, PSID(own[0] as *mut c_void)) }.is_ok())
    })
}

/// Whether an editor of this user made the pipe at `handle`, and not somebody else who
/// gave theirs the same name.
fn is_own_pipe(handle: HANDLE) -> bool {
    let (mut owner, mut description) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
    // SAFETY: an open pipe; the description, in which the identifier lies, is freed after
    // its last use.
    unsafe {
        let known = GetSecurityInfo(
            handle,
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&raw mut owner),
            None,
            None,
            None,
            Some(&raw mut description),
        );
        let is_own = known == ERROR_SUCCESS && !owner.is_invalid() && is_own(owner);
        if !description.is_invalid() {
            LocalFree(Some(HLOCAL(description.0)));
        }
        is_own
    }
}

/// Whether the process numbered `process` runs as the user of this one, and with the rights
/// of an administrator as well where this one has them: any other program of the user could
/// come by them otherwise.
pub(crate) fn has_same_rights(process: u32) -> bool {
    // SAFETY: a handle for queries only, closed below.
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) })
    else {
        return false;
    };
    let theirs = identifier_of(handle, TokenUser);
    // SAFETY: the pseudo handle of this process, which needs no closing.
    let is_enough = !is_elevated(unsafe { GetCurrentProcess() }) || is_elevated(handle);
    // SAFETY: the handle is no longer used; the structure begins with the address of an
    // identifier, which lies in the buffer behind it.
    unsafe {
        let _ = CloseHandle(handle);
        is_enough && theirs.is_some_and(|theirs| is_own(PSID(theirs[0] as *mut c_void)))
    }
}

/// Hands `paths` to the editor `instance` (empty for the user's editor) if
/// one runs; with `wait`, returns only when the editor that took them reports
/// that the tabs of the files closed, or ends.
#[must_use]
pub fn hand_over(instance: &str, paths: &[PathBuf], wait: bool) -> HandOver {
    let name = pipe_name(instance);
    let mut tries = 0;
    let handle = loop {
        // SAFETY: the name ends in a zero; the handle is closed below.
        let opened = unsafe {
            CreateFileW(
                PCWSTR(name.as_ptr()),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_MODE(0),
                None,
                OPEN_EXISTING,
                // Whoever listens learns who this is and cannot act in their name.
                SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                None,
            )
        };
        match opened {
            Ok(handle) => break handle,
            // Every instance is taken: wait for the next one, a few times.
            Err(error) if ERROR_PIPE_BUSY.is(&error) && tries < 5 => {
                tries += 1;
                // SAFETY: the name ends in a zero.
                unsafe {
                    let _ = WaitNamedPipeW(PCWSTR(name.as_ptr()), 2000);
                }
            }
            Err(error) if ERROR_ACCESS_DENIED.is(&error) => {
                return HandOver::Refused;
            }
            Err(_) => return HandOver::NoEditor,
        }
    };
    let outcome = if is_own_pipe(handle) {
        let mut server = 0_u32;
        // SAFETY: a connected pipe, whose editor of this user may take the foreground.
        unsafe {
            if GetNamedPipeServerProcessId(handle, &raw mut server).is_ok() {
                let _ = AllowSetForegroundWindow(server);
            }
        }
        if send(handle, paths, wait) {
            HandOver::Done
        } else {
            HandOver::NoEditor
        }
    } else {
        HandOver::Foreign
    };
    // SAFETY: the handle is no longer used.
    unsafe {
        let _ = CloseHandle(handle);
    }
    outcome
}

/// Writes the request for `paths` to the editor at `handle` and reads until
/// the end of the pipe: the editor closes it once a window takes the paths of a
/// request without `wait`, and for one with `wait` once the tabs of the files
/// closed. A start that closed its end at once could lose its request to an
/// editor that has not begun to listen yet. Returns whether the editor took the
/// paths, which it says by a word.
fn send(handle: HANDLE, paths: &[PathBuf], wait: bool) -> bool {
    let request = encode(paths, wait);
    // SAFETY: a connected pipe and the bytes of the request.
    if unsafe { WriteFile(handle, &request, None, None) }.is_err() {
        return false;
    }
    let mut buffer = [0_u8; 64];
    let mut is_taken = false;
    loop {
        let mut read = 0_u32;
        // SAFETY: a connected pipe and a buffer of its size; the read ends
        // with the editor's word or the end of the pipe.
        let ended = unsafe { ReadFile(handle, &mut buffer, Some(&raw mut read), None) }.is_err();
        if ended || read == 0 {
            return is_taken;
        }
        is_taken = true;
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CloseHandle, CreateNamedPipeW, FILE_FLAG_FIRST_PIPE_INSTANCE, HandOver, PCWSTR,
        PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, PIPE_WAIT, Request, WaitNamedPipeW, claim, connect,
        decode, encode, hand_over, pipe_name, release, serve, set_target, units_of, waiting_for,
    };
    use crate::hidden::HiddenWindow;
    use crate::win32::{
        ACL_REVISION, ConvertSecurityDescriptorToStringSecurityDescriptorW,
        DACL_SECURITY_INFORMATION, ERROR_SUCCESS, GetSecurityInfo, HLOCAL, InitializeAcl,
        InitializeSecurityDescriptor, LocalFree, PSECURITY_DESCRIPTOR, PWSTR, SDDL_REVISION_1,
        SE_KERNEL_OBJECT, SECURITY_ATTRIBUTES, SECURITY_DESCRIPTOR, SetSecurityDescriptorDacl,
    };
    use std::path::PathBuf;
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};

    /// The next request that comes to `window`.
    fn request_for(window: &HiddenWindow) -> Request {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Some(request) = waiting_for(window.0).pop() {
                return request;
            }
            std::thread::yield_now();
        }
        panic!("no request came");
    }

    /// A start that hands `paths` over.
    fn start(instance: &str, paths: &[PathBuf], wait: bool) -> JoinHandle<HandOver> {
        let (instance, paths) = (instance.to_owned(), paths.to_vec());
        std::thread::spawn(move || hand_over(&instance, &paths, wait))
    }

    /// What `start` learns, which it must within ten seconds.
    fn answer(start: JoinHandle<HandOver>) -> HandOver {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !start.is_finished() {
            assert!(Instant::now() < deadline, "the start waits for ever");
            std::thread::yield_now();
        }
        start.join().expect("an answer")
    }

    /// Everybody knows the name, so nobody else may open the pipe, not even to read.
    #[test]
    fn nobody_but_the_user_opens_the_pipe_of_an_editor() {
        let instance = format!("-rights-{}", std::process::id());
        let channel = claim(&instance).expect("a pipe");
        let handle = channel.first.handle();
        assert!(super::is_own_pipe(handle));
        let mut description = PSECURITY_DESCRIPTOR::default();
        let mut text = PWSTR::null();
        // SAFETY: an open pipe; both results are freed after their last use.
        let rights = unsafe {
            let known = GetSecurityInfo(
                handle,
                SE_KERNEL_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                None,
                None,
                Some(&raw mut description),
            );
            assert_eq!(known, ERROR_SUCCESS);
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                description,
                SDDL_REVISION_1,
                DACL_SECURITY_INFORMATION,
                &raw mut text,
                None,
            )
            .expect("a text");
            let rights = text.to_string().expect("a text");
            LocalFree(Some(HLOCAL(text.0.cast())));
            LocalFree(Some(HLOCAL(description.0)));
            rights
        };
        assert_eq!(rights, "D:P(A;;FA;;;OW)");
    }

    #[test]
    fn a_start_learns_whether_a_window_took_its_paths() {
        let instance = format!("-test-{}", std::process::id());
        assert_eq!(hand_over(&instance, &[], false), HandOver::NoEditor);
        serve(claim(&instance).expect("a pipe"));
        assert!(claim(&instance).is_none(), "there is one editor");
        let paths = [PathBuf::from(r"C:\work\a b.txt")];
        // An editor whose last window has closed takes nothing, and neither
        // does a window that closes just now.
        let closed = HiddenWindow::new().0;
        for target in [None, Some(closed)] {
            set_target(target);
            for wait in [false, true] {
                assert_eq!(answer(start(&instance, &paths, wait)), HandOver::NoEditor);
            }
        }
        let window = HiddenWindow::new();
        set_target(Some(window.0));
        for _ in 0..20 {
            let started = start(&instance, &paths, false);
            assert_eq!(request_for(&window).taken(), (paths.to_vec(), None));
            assert_eq!(answer(started), HandOver::Done);
        }
        // A window that is asking something takes it later, and one that closes
        // after that not at all.
        for wait in [false, true] {
            let started = start(&instance, &paths, wait);
            let request = request_for(&window);
            std::thread::sleep(Duration::from_millis(20));
            assert!(!started.is_finished());
            drop(request);
            assert_eq!(answer(started), HandOver::NoEditor);
        }
        // One that waits ends when the tabs of its files close.
        let waiting = start(&instance, &paths, true);
        let (taken, number) = request_for(&window).taken();
        assert_eq!(taken, paths);
        std::thread::sleep(Duration::from_millis(20));
        assert!(!waiting.is_finished());
        release(number.expect("a number"));
        assert_eq!(answer(waiting), HandOver::Done);
        set_target(None);
        assert_eq!(hand_over(&instance, &paths, false), HandOver::NoEditor);
    }

    /// One that comes while another one is served, or as that ends, finds the editor.
    #[test]
    fn there_is_an_instance_for_the_next_start_at_any_time() {
        let instance = format!("-next-{}", std::process::id());
        let channel = claim(&instance).expect("a pipe");
        let is_there = || {
            // SAFETY: the name ends in a zero.
            unsafe { WaitNamedPipeW(PCWSTR(channel.name.as_ptr()), 1) }.as_bool()
        };
        assert!(is_there());
        let started = start(&instance, &[PathBuf::from(r"C:\work\a.txt")], false);
        let mut was_there = false;
        let next = connect(channel.first, &channel.name, |_| was_there = is_there());
        assert!(was_there && is_there());
        assert_eq!(answer(started), HandOver::NoEditor);
        drop(next);
        assert!(!is_there());
    }

    /// The pipe of an editor that runs as administrator lets no other start
    /// in; one with an access list without entries does the same.
    #[test]
    fn a_start_learns_that_it_may_not_reach_the_editor() {
        let instance = format!("-closed-{}", std::process::id());
        let name = pipe_name(&instance);
        let mut list = [0_u32; 16];
        let mut descriptor = SECURITY_DESCRIPTOR::default();
        // SAFETY: the list and the descriptor live as long as the call that
        // reads them; the handle belongs to the value.
        let closed = unsafe {
            let size = u32::try_from(size_of_val(&list)).expect("a small list");
            InitializeAcl(list.as_mut_ptr().cast(), size, ACL_REVISION).expect("a list");
            let place = PSECURITY_DESCRIPTOR((&raw mut descriptor).cast());
            InitializeSecurityDescriptor(place, 1).expect("a descriptor");
            let list = Some(list.as_ptr().cast());
            SetSecurityDescriptorDacl(place, true, list, false).expect("a list for it");
            let attributes = SECURITY_ATTRIBUTES {
                nLength: crate::size::<SECURITY_ATTRIBUTES>(),
                lpSecurityDescriptor: place.0,
                bInheritHandle: false.into(),
            };
            let mode = PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE;
            let name = PCWSTR(name.as_ptr());
            let kind = PIPE_TYPE_BYTE | PIPE_WAIT;
            CreateNamedPipeW(name, mode, kind, 1, 16, 16, 0, Some(&raw const attributes))
        };
        assert!(!closed.is_invalid());
        let paths = [PathBuf::from(r"C:\work\a.txt")];
        let begun = Instant::now();
        assert_eq!(hand_over(&instance, &paths, false), HandOver::Refused);
        assert!(claim(&instance).is_none());
        assert!(begun.elapsed() < Duration::from_secs(1));
        // SAFETY: the handle of this test.
        unsafe { CloseHandle(closed) }.expect("closed");
        assert_eq!(hand_over(&instance, &paths, false), HandOver::NoEditor);
    }

    #[test]
    fn a_request_reads_back_as_it_was_written() {
        let paths = vec![PathBuf::from(r"C:\work\a b.txt"), PathBuf::from(r"D:\ü\c")];
        let bytes = encode(&paths, true);
        assert!(bytes.ends_with(&[0, 0, 0, 0]));
        assert_eq!(decode(&units_of(&bytes)), Some((paths, true)));
        let none = encode(&[], false);
        assert_eq!(decode(&units_of(&none)), Some((Vec::new(), false)));
        assert_eq!(decode(&[0x61, 0, 0]), None);
    }
}
