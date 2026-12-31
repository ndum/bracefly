//! A program in a terminal: it runs in a pseudo console of Windows, which hands
//! on what it shows as text with control sequences and takes the keys in the
//! same way.
//!
//! The console stays when its program has ended, so a thread waits for that end
//! and closes it then. Before Windows 11 24H2 the closing waits until somebody
//! has read what is left, which the reader of the output does meanwhile.

use std::ffi::{OsStr, OsString, c_void};
use std::fs::File;
use std::io::Result;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use bracefly_core::terminal::{Between, Launch, Program, Running, Size};

use crate::process::{self, Attributes};
use crate::size;
use crate::win32::{
    COORD, ClosePseudoConsole, CreatePseudoConsole, CreateToolhelp32Snapshot, HANDLE, HPCON,
    INFINITE, JOB_OBJECT_LIMIT_BREAKAWAY_OK, OpenProcess, PROC_THREAD_ATTRIBUTE_JOB_LIST,
    PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESSENTRY32W,
    Process32FirstW, Process32NextW, ResizePseudoConsole, SetConsoleCtrlHandler,
    TH32CS_SNAPPROCESS, TerminateJobObject, TerminateProcess, WaitForSingleObject,
};
use crate::{build_number, handle_of};

/// The first build of Windows whose console hands on what it does not know: that of
/// Windows Server 2022. All versions of Windows 10 up to 22H2 have the one of 2019.
const NEWER_CONSOLE: u32 = 20_348;

/// How much memory the thread that waits for the end of a program has.
const SMALL_STACK: usize = 64 * 1024;

/// A console with the program that was started in it.
struct Console {
    /// The console; `None` once it is closed.
    console: Mutex<Option<HPCON>>,
    process: OwnedHandle,
    /// The number of the process, and its name without the ending.
    id: u32,
    name: String,
    /// What holds the program together with all that it starts, also what has no console
    /// or a window. A shell has none: what somebody starts there may outlive it.
    job: Option<OwnedHandle>,
}

/// A process: its number, that of the one that started it, and its name
/// without the ending.
type Process = (u32, u32, String);

/// What stands between a shell and the programs of the user, or serves them,
/// and is none itself.
const SERVANTS: [&str; 4] = ["conhost", "OpenConsole", "wslhost", "wslrelay"];

fn coordinates(size: Size) -> COORD {
    let limited = |count: u16| i16::try_from(count.max(1)).unwrap_or(i16::MAX);
    COORD {
        X: limited(size.columns),
        Y: limited(size.rows),
    }
}

/// Starts what `launch` says in `console` and, with one, in `job`.
fn start_in(
    console: HPCON,
    job: Option<&OwnedHandle>,
    launch: &Launch<'_>,
) -> Result<(OwnedHandle, u32)> {
    let jobs = job.map(handle_of);
    let mut attributes = Attributes::new(1 + u32::from(jobs.is_some()))?;
    // SAFETY: the value of the first attribute is the console itself, and that of the
    // other one lives until the program has started.
    unsafe {
        let console = console.0 as *const c_void;
        let kind = PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE;
        attributes.set(kind, console, size_of::<HPCON>())?;
        if let Some(job) = &jobs {
            let (first, size) = ((&raw const *job).cast(), size_of::<HANDLE>());
            attributes.set(PROC_THREAD_ATTRIBUTE_JOB_LIST, first, size)?;
        }
    }
    // Whoever started the editor can have it ignore Control+C, as some shells
    // do with what runs in the background, and every program that it starts
    // would ignore it as well.
    // SAFETY: it changes how this process and its children take the key.
    unsafe {
        let _ = SetConsoleCtrlHandler(None, false);
    }
    // With no handles at all the program takes those of its console, and not
    // the ones that the editor may have been started with.
    process::create(launch, &mut attributes, [None; 3])
}

/// Starts what `launch` says in a console of `size`.
///
/// # Errors
///
/// If Windows gives no console or cannot start the program.
pub(crate) fn start(launch: &Launch<'_>, size: Size) -> Result<Running> {
    let (input, to_program) = process::pipe()?;
    let (from_program, output) = process::pipe()?;
    // SAFETY: the handles are ends of pipes; the console makes its own copies
    // of them, so that those of the editor go at the end of this function and
    // the output ends with the console.
    let console = unsafe {
        let size = coordinates(size);
        CreatePseudoConsole(size, handle_of(&input), handle_of(&output), 0)?
    };
    // Whoever starts something that is to outlive all others can take it out of the job, as
    // where there is none. Without a job a program still runs.
    let job = (!launch.is_shell).then(|| process::new_job(JOB_OBJECT_LIMIT_BREAKAWAY_OK));
    let job = job.and_then(Result::ok);
    let (process, id) = start_in(console, job.as_ref(), launch).inspect_err(|_| {
        // SAFETY: nobody else has the console.
        unsafe { ClosePseudoConsole(console) };
    })?;
    let ended = process.try_clone();
    let program = Arc::new(Console {
        console: Mutex::new(Some(console)),
        process,
        id,
        name: name_of(launch.program.as_os_str()),
        job,
    });
    let waiting = Arc::clone(&program);
    let wait = move || {
        if let Ok(process) = ended {
            // SAFETY: the handle is a copy that this thread owns.
            unsafe {
                WaitForSingleObject(handle_of(&process), INFINITE);
            }
        }
        waiting.close();
    };
    let thread = std::thread::Builder::new().stack_size(SMALL_STACK);
    if let Err(error) = thread.spawn(wait) {
        program.end();
        return Err(error);
    }
    Ok(Running {
        input: Box::new(File::from(to_program)),
        output: Box::new(File::from(from_program)),
        errors: None,
        program,
        between: if build_number() < NEWER_CONSOLE {
            Between::OldConsole
        } else {
            Between::Console
        },
    })
}

impl Console {
    /// Closes the console, which ends what still runs in it. It can take as
    /// long as its output takes to be read.
    fn close(&self) {
        // Nobody waits for the lock while the console closes.
        let console = { self.console.lock() }
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let Some(console) = console else {
            return;
        };
        // SAFETY: the console is taken away above, so it is closed once.
        unsafe {
            ClosePseudoConsole(console);
        }
    }
}

impl Program for Console {
    fn resize(&self, size: Size) {
        let console = self.console.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(console) = *console {
            // SAFETY: the console is open as long as the lock holds it.
            unsafe {
                let _ = ResizePseudoConsole(console, coordinates(size));
            }
        }
    }

    fn runs(&self) -> Option<String> {
        running_in(&processes(), self.id, &self.name, began)
    }

    fn code(&self) -> Option<i32> {
        process::code_of(&self.process)
    }

    fn end(&self) {
        // The thread that waits for this closes the console, which ends the
        // others in it. What a program left behind that ended by itself stays.
        // SAFETY: the handles are open as long as this lives.
        unsafe {
            if let Some(job) = self.job.as_ref().filter(|_| self.code().is_none()) {
                let _ = TerminateJobObject(handle_of(job), 1);
            }
            let _ = TerminateProcess(handle_of(&self.process), 1);
        }
    }
}

/// The name of a program without its folder and its ending.
fn name_of(program: &OsStr) -> String {
    let name = Path::new(program).file_stem().map(OsStr::to_string_lossy);
    name.unwrap_or_default().into_owned()
}

/// The processes of this moment.
fn processes() -> Vec<Process> {
    let mut entry = PROCESSENTRY32W {
        dwSize: size::<PROCESSENTRY32W>(),
        ..PROCESSENTRY32W::default()
    };
    let mut all = Vec::new();
    // SAFETY: the snapshot is owned, and the entry says its size.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return all;
        };
        let snapshot = OwnedHandle::from_raw_handle(snapshot.0);
        let mut more = Process32FirstW(handle_of(&snapshot), &raw mut entry);
        while more.is_ok() {
            let name = entry.szExeFile.iter().take_while(|unit| **unit != 0);
            let name = OsString::from_wide(&name.copied().collect::<Vec<u16>>());
            all.push((
                entry.th32ProcessID,
                entry.th32ParentProcessID,
                name_of(&name),
            ));
            more = Process32NextW(handle_of(&snapshot), &raw mut entry);
        }
    }
    all
}

/// When the process with the number `id` began, as [`process::began`] has it.
fn began(id: u32) -> Option<u64> {
    // SAFETY: a handle for queries only, which belongs to the value.
    let process = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        OwnedHandle::from_raw_handle(process.0)
    };
    process::began(handle_of(&process))
}

/// The program among `processes` that the shell `id` named `shell` started and
/// that still runs; the one started last among several. The bash of Git starts
/// itself once more, so a shell in the shell is looked into. `began` says when one began.
fn running_in(
    processes: &[Process],
    id: u32,
    shell: &str,
    began: impl Fn(u32) -> Option<u64>,
) -> Option<String> {
    let mut seen = vec![id];
    let mut found = None;
    let mut next = 0;
    while let Some(parent) = seen.get(next).copied() {
        next += 1;
        for (own, by, name) in processes {
            let is_servant = SERVANTS
                .iter()
                .any(|known| name.eq_ignore_ascii_case(known));
            if *by != parent || is_servant || seen.contains(own) {
                continue;
            }
            // The numbers of ended processes come again, so that one can seem
            // to have started another that is older.
            let both = began(*own).zip(began(parent));
            if both.is_some_and(|(own, parent)| own < parent) {
                continue;
            }
            if name.eq_ignore_ascii_case(shell) {
                seen.push(*own);
            } else {
                found = Some(name.clone());
            }
        }
    }
    found
}

#[cfg(test)]
mod tests;
