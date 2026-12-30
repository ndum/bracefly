//! A program in a terminal: it runs in a pseudo console of Windows, which hands
//! on what it shows as text with control sequences and takes the keys in the
//! same way.
//!
//! The console stays when its program has ended, so a thread waits for that end
//! and closes it then. Before Windows 11 24H2 the closing waits until somebody
//! has read what is left, which the reader of the output does meanwhile.

use crate::size;
use std::ffi::{OsStr, OsString, c_void};
use std::fs::File;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use bracefly_core::terminal::{Launch, Program, Running, Size};
use windows::Win32::System::Console::{
    COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole,
    SetConsoleCtrlHandler,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    INFINITE, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, TerminateProcess, WaitForSingleObject,
};
use windows::core::{Owned, Result};

use crate::handle_of;
use crate::process::{self, Attributes};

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
        Owned::new(CreatePseudoConsole(
            size,
            handle_of(&input),
            handle_of(&output),
            0,
        )?)
    };
    let mut attributes = Attributes::new(1)?;
    // SAFETY: the value of this attribute is the console itself.
    unsafe {
        let console = console.0 as *const c_void;
        let kind = PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE;
        attributes.set(kind, console, size_of::<HPCON>())?;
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
    let (process, id) = process::create(launch, &mut attributes, [None; 3])?;
    let ended = process.try_clone();
    let program = Arc::new(Console {
        console: Mutex::new(Some(Owned::into_raw(console))),
        process,
        id,
        name: name_of(launch.program.as_os_str()),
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
        return Err(error.into());
    }
    Ok(Running {
        input: Box::new(File::from(to_program)),
        output: Box::new(File::from(from_program)),
        errors: None,
        program,
        has_console: true,
    })
}

impl Console {
    /// Closes the console, which ends what still runs in it. It can take as
    /// long as its output takes to be read.
    fn close(&self) {
        let mut console = self.console.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(console) = console.take() else {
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
        running_in(&processes(), self.id, &self.name)
    }

    fn code(&self) -> Option<i32> {
        process::code_of(&self.process)
    }

    fn end(&self) {
        // The thread that waits for this closes the console, which ends the
        // others in it.
        // SAFETY: the handle of the process is open as long as this lives.
        unsafe {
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

/// The program among `processes` that the shell `id` named `shell` started and
/// that still runs; the one started last among several. The bash of Git starts
/// itself once more, so a shell in the shell is looked into.
fn running_in(processes: &[Process], id: u32, shell: &str) -> Option<String> {
    let mut seen = vec![id];
    let mut found = None;
    let mut next = 0;
    while let Some(parent) = seen.get(next).copied() {
        next += 1;
        for (own, by, name) in processes {
            let is_servant = SERVANTS
                .iter()
                .any(|known| name.eq_ignore_ascii_case(known));
            // The numbers of ended processes come again, so that one can seem
            // to have started another that is older.
            if *by != parent || is_servant || seen.contains(own) {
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
