//! A program in a terminal on macOS: it runs behind a pseudo terminal, which
//! hands on what it writes and takes the keys.
//!
//! The shells start as login shells, as in the Terminal of the system: only
//! then they read the files in which macOS and Homebrew set the path, and a
//! program that Finder starts knows little of that. For the same reason the
//! programs are told here that they write UTF-8.

use crate::apple::{NSLocale, autoreleasepool};
use std::ffi::{OsStr, OsString, c_char, c_int, c_ulong, c_void};
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::ptr;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bracefly_core::terminal::{Between, Launch, Program, Running, Shell, Size};

/// `struct winsize` of `sys/ttycom.h`.
#[repr(C)]
struct WindowSize {
    rows: u16,
    columns: u16,
    width: u16,
    height: u16,
}

/// `struct termios` of `sys/termios.h`.
#[repr(C)]
struct Settings {
    input: c_ulong,
    output: c_ulong,
    control: c_ulong,
    local: c_ulong,
    signs: [u8; 20],
    speeds: [c_ulong; 2],
}

/// `TIOCSWINSZ` and `TIOCSCTTY` of `sys/ttycom.h`: another size, and the
/// terminal of a session.
const SET_SIZE: c_ulong = 0x8008_7467;
const TAKE_TERMINAL: c_ulong = 0x2000_7461;
/// `IUTF8` of `sys/termios.h`: taking back a character takes all its bytes.
const IS_UTF8: c_ulong = 0x4000;
/// `F_SETFD` and `FD_CLOEXEC` of `sys/fcntl.h`: other programs that the editor
/// starts do not get the file.
const SET_FLAGS: c_int = 2;
const FOR_ITSELF: c_int = 1;
/// `SIGHUP` and `SIGKILL` of `sys/signal.h`.
const HANG_UP: c_int = 1;
pub(crate) const KILL: c_int = 9;
/// `NSIG` and `SIG_DFL` of `sys/signal.h`: one more than the last signal has, and what a
/// signal does by itself.
const SIGNALS: c_int = 32;
const BY_ITSELF: usize = 0;

/// What macOS answers now and then, by a number that no header has, when many programs
/// open terminals at the same moment. The next try, a moment later, usually gets one.
const CROWDED: c_int = -6;
const TRIES: usize = 20;
const MOMENT: Duration = Duration::from_millis(1);

/// How long a shell has to end by itself when its terminal closes.
pub(crate) const GRACE: Duration = Duration::from_secs(1);
/// How much memory the thread that waits for the end of a program has.
pub(crate) const SMALL_STACK: usize = 64 * 1024;

/// Variables of the editor that are for its checks and for no program in it.
const OWN: &str = "BRACEFLY_";
/// The shell of a user for whom the system names none.
const USUAL: &str = "/bin/zsh";

/// The number that a program ended with, once it has.
pub(crate) type Code = Arc<OnceLock<c_int>>;

// The C library of macOS has all of these.
unsafe extern "C" {
    fn openpty(
        own: *mut c_int,
        other: *mut c_int,
        name: *mut c_char,
        settings: *mut Settings,
        size: *mut WindowSize,
    ) -> c_int;
    fn tcgetattr(terminal: c_int, settings: *mut Settings) -> c_int;
    fn tcsetattr(terminal: c_int, when: c_int, settings: *const Settings) -> c_int;
    fn tcgetpgrp(terminal: c_int) -> c_int;
    fn ioctl(file: c_int, request: c_ulong, ...) -> c_int;
    fn fcntl(file: c_int, command: c_int, ...) -> c_int;
    pub(crate) fn setsid() -> c_int;
    pub(crate) fn kill(process: c_int, signal: c_int) -> c_int;
    fn signal(signal: c_int, action: usize) -> usize;
    fn proc_name(process: c_int, name: *mut c_void, length: u32) -> c_int;
    fn proc_pidpath(process: c_int, path: *mut c_void, length: u32) -> c_int;
    fn proc_listpgrppids(group: c_int, processes: *mut c_void, length: c_int) -> c_int;
}

/// The shell of the user.
pub(crate) fn own_shell() -> PathBuf {
    let own = std::env::var_os("SHELL").map(PathBuf::from);
    own.unwrap_or_else(|| PathBuf::from(USUAL))
}

/// The shells of this computer: that of the user, and those that the system
/// lists for all.
pub(crate) fn shells() -> Vec<Shell> {
    let own = own_shell();
    let listed = std::fs::read_to_string("/etc/shells").unwrap_or_default();
    let listed = listed
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with('/'));
    let mut shells: Vec<Shell> = Vec::new();
    for program in std::iter::once(own).chain(listed.map(PathBuf::from)) {
        let is_known = shells.iter().any(|shell| shell.program == program);
        if is_known || !program.is_file() {
            continue;
        }
        let name = file_name(&program).to_string_lossy().into_owned();
        // A second one of the same name, such as that of Homebrew, has its
        // path as the name.
        let is_taken = shells.iter().any(|shell| shell.name == name);
        shells.push(Shell {
            name: if is_taken {
                program.to_string_lossy().into_owned()
            } else {
                name
            },
            program,
            arguments: Vec::new(),
        });
    }
    shells
}

fn file_name(program: &Path) -> &OsStr {
    program.file_name().unwrap_or_default()
}

/// A shell in a terminal.
struct Terminal {
    /// The end of the terminal that the editor has.
    own: OwnedFd,
    /// The number of the shell, which is also that of its group.
    shell: c_int,
    name: String,
    code: Code,
}

/// The name of the process with the number `process`: as the system has it, or
/// for a process of another user, such as one with `sudo`, that of its file.
fn name_of(process: c_int) -> Option<String> {
    let text = |call: unsafe extern "C" fn(c_int, *mut c_void, u32) -> c_int| {
        // As long as `PROC_PIDPATHINFO_MAXSIZE` of `libproc.h`.
        let mut bytes = [0_u8; 4096];
        // SAFETY: there is room for as many bytes as the call is told.
        let length = unsafe { call(process, bytes.as_mut_ptr().cast(), 4096) };
        let length = usize::try_from(length).ok().filter(|length| *length > 0)?;
        Some(String::from_utf8_lossy(bytes.get(..length)?).into_owned())
    };
    text(proc_name).or_else(|| {
        let path = text(proc_pidpath)?;
        Some(path.rsplit('/').next()?.to_owned())
    })
}

pub(crate) fn check(result: c_int) -> io::Result<()> {
    if result == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Both ends of a new terminal of `size`, if macOS gives one at once.
fn ends(size: Size) -> io::Result<(OwnedFd, OwnedFd)> {
    let (mut own, mut other) = (-1, -1);
    let mut size = window_size(size);
    // SAFETY: both numbers are written by the call, which needs neither a name
    // nor settings, and belong to nobody else afterwards.
    unsafe {
        check(openpty(
            &raw mut own,
            &raw mut other,
            ptr::null_mut(),
            ptr::null_mut(),
            &raw mut size,
        ))?;
        Ok((OwnedFd::from_raw_fd(own), OwnedFd::from_raw_fd(other)))
    }
}

/// Both ends of a new terminal of `size`: that of the editor and that of its
/// programs.
fn open(size: Size) -> io::Result<(OwnedFd, File)> {
    let mut opened = ends(size);
    for _ in 1..TRIES {
        match &opened {
            Err(error) if error.raw_os_error() == Some(CROWDED) => {}
            _ => break,
        }
        std::thread::sleep(MOMENT);
        opened = ends(size);
    }
    let (own, other) = opened?;
    // SAFETY: the file is open. The settings are plain numbers, for which zeros
    // are fine, and are written before they are read.
    unsafe {
        let mut settings: Settings = std::mem::zeroed();
        if tcgetattr(other.as_raw_fd(), &raw mut settings) == 0 {
            settings.input |= IS_UTF8;
            tcsetattr(other.as_raw_fd(), 0, &raw const settings);
        }
    }
    for file in [&own, &other] {
        // SAFETY: the file is open, and the command takes a number.
        check(unsafe { fcntl(file.as_raw_fd(), SET_FLAGS, FOR_ITSELF) })?;
    }
    Ok((own, File::from(other)))
}

const fn window_size(size: Size) -> WindowSize {
    WindowSize {
        rows: size.rows,
        columns: size.columns,
        width: 0,
        height: 0,
    }
}

/// What tells the programs that the terminal knows UTF-8, where nothing does:
/// the language and region of the user, if the system knows them together.
fn locale() -> Option<(&'static str, String)> {
    let is_set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    if ["LC_ALL", "LC_CTYPE", "LANG"].into_iter().any(is_set) {
        return None;
    }
    // A program can start from any thread.
    let own = autoreleasepool(|| NSLocale::currentLocale().localeIdentifier().to_string());
    let own = format!("{}.UTF-8", own.split('@').next().unwrap_or_default());
    Some(if Path::new("/usr/share/locale").join(&own).is_dir() {
        ("LANG", own)
    } else {
        ("LC_CTYPE", "UTF-8".to_owned())
    })
}

/// The command for what `launch` says, in its folder and with its variables.
pub(crate) fn command_for(launch: &Launch<'_>) -> Command {
    let mut command = Command::new(launch.program);
    command.args(launch.arguments);
    let folder = launch.folder.map(Path::to_path_buf);
    if let Some(folder) = folder.or_else(std::env::home_dir) {
        command.current_dir(folder);
    }
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with(OWN) {
            command.env_remove(name);
        }
    }
    command.envs(locale());
    for (name, value) in launch.variables {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    command
}

/// Has `code` get the number that `child` ends with, on a thread: somebody has
/// to ask for the end of a program, or the system keeps what is left of it.
///
/// # Errors
///
/// If there is no thread.
pub(crate) fn wait_for(mut child: Child, code: Code) -> io::Result<()> {
    let wait = std::thread::Builder::new().stack_size(SMALL_STACK);
    wait.spawn(move || {
        let status = child.wait().ok();
        // One that a signal ended has the number that shells give it.
        let by_signal = || Some(128 + status?.signal()?);
        let number = status.and_then(|status| status.code()).or_else(by_signal);
        let _ = code.set(number.unwrap_or(-1));
    })?;
    Ok(())
}

/// Starts what `launch` says in a terminal of `size`.
///
/// # Errors
///
/// If macOS gives no terminal or cannot start the program.
pub(crate) fn start(launch: &Launch<'_>, size: Size) -> io::Result<Running> {
    let (own, other) = open(size)?;
    let mut command = command_for(launch);
    if launch.is_shell {
        // A sign before its name has a shell be one that begins a session.
        let mut called = OsString::from("-");
        called.push(file_name(launch.program));
        command.arg0(called);
    }
    command.stdin(other.try_clone()?).stdout(other.try_clone()?);
    command.stderr(other);
    command.env("TERM", "xterm-256color");
    // SAFETY: what runs between the fork and the start of the program makes only
    // calls that are allowed there, and touches no memory.
    unsafe {
        command.pre_exec(|| {
            // What the editor ignores, its programs would ignore as well: that is
            // Control C when a script has started it in the background.
            for number in 1..SIGNALS {
                signal(number, BY_ITSELF);
            }
            // A session of its own, whose terminal is the one that it reads
            // from.
            check(setsid())?;
            check(ioctl(0, TAKE_TERMINAL, 0))
        });
    }
    let child = command.spawn()?;
    // The ends of the program go with this, so that the output of the terminal
    // ends with the last program that writes to it.
    drop(command);
    let code = Code::default();
    let program = Terminal {
        own: own.try_clone()?,
        shell: child.id().cast_signed(),
        name: file_name(launch.program).to_string_lossy().into_owned(),
        code: Arc::clone(&code),
    };
    let input = File::from(own.try_clone()?);
    if let Err(error) = wait_for(child, code) {
        program.end();
        return Err(error);
    }
    Ok(Running {
        input: Box::new(input),
        output: Box::new(File::from(own)),
        errors: None,
        program: Arc::new(program),
        between: Between::Nothing,
    })
}

impl Program for Terminal {
    fn resize(&self, size: Size) {
        let size = window_size(size);
        // SAFETY: the terminal is open, and the size lives for the call.
        unsafe {
            ioctl(self.own.as_raw_fd(), SET_SIZE, &raw const size);
        }
    }

    /// The program that has the terminal, when it is not the shell itself.
    fn runs(&self) -> Option<String> {
        // SAFETY: the terminal is open.
        let group = unsafe { tcgetpgrp(self.own.as_raw_fd()) };
        if group <= 0 || group == self.shell {
            return None;
        }
        // The first one of a pipe, by whose number the group goes, can have
        // ended before the others.
        let mut members = [0; 64];
        // SAFETY: the list has room for as many bytes as the call is told.
        unsafe {
            let size = c_int::try_from(size_of_val(&members)).unwrap_or(0);
            proc_listpgrppids(group, members.as_mut_ptr().cast(), size);
        }
        let members = members.into_iter().filter(|member| *member > 0);
        let name = std::iter::once(group).chain(members).find_map(name_of);
        // Something has the terminal, though the system may not name it.
        let name = name.unwrap_or_default();
        // A shell in the shell is no program of the user.
        (name != self.name).then_some(name)
    }

    fn code(&self) -> Option<i32> {
        self.code.get().copied()
    }

    /// Hangs up, as the Terminal of the system does when its window closes:
    /// the shell ends and has its programs end.
    fn end(&self) {
        if self.code().is_some() {
            return;
        }
        let shell = self.shell;
        // SAFETY: a signal to a process that has not been waited for, so that
        // its number is still its own.
        unsafe {
            kill(shell, HANG_UP);
        }
        let code = Arc::clone(&self.code);
        // One that does not listen has no choice a moment later. Without a
        // thread, or when the editor ends before, the end of the terminal
        // tells it once more.
        let wait = std::thread::Builder::new().stack_size(SMALL_STACK);
        let _ = wait.spawn(move || {
            std::thread::sleep(GRACE);
            if code.get().is_none() {
                // SAFETY: as above.
                unsafe {
                    kill(shell, KILL);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests;
