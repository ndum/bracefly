//! The programs that the editor talks to over pipes, and what all programs find
//! around them.
//!
//! A program that Finder starts knows only the folders of the system in its
//! search path. What the user added stands in the files of their shell, so that
//! is asked, as it would begin in a terminal.

use std::ffi::c_int;
use std::io::{self, Read};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use bracefly_core::programs::Environment;
use bracefly_core::terminal::{Between, Launch, Program, Running, Size};

use crate::pty::{self, Code, GRACE, KILL, SMALL_STACK};

/// `SIGTERM` of `sys/signal.h`.
const TERMINATE: c_int = 15;

/// How long the shell of the user has to say what it sets, and how long that
/// counts: one starts several programs in a row.
const PATIENCE: Duration = Duration::from_secs(10);
const FRESH: Duration = Duration::from_secs(60);

/// What stands before and behind the variables that the shell names, which can
/// say other things as well when it begins.
const SIGN: &str = "<<<bracefly>>>";

/// Where programs usually lie that no shell names.
const USUAL: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];

/// Variables that are only about the shell itself.
const OF_THE_SHELL: [&str; 9] = [
    "_", "SHLVL", "PWD", "OLDPWD", "TERM", "COLUMNS", "LINES", "TTY", "PS1",
];

/// Starts what `launch` says.
///
/// # Errors
///
/// If macOS cannot start the program.
pub(crate) fn start(launch: &Launch<'_>) -> io::Result<Running> {
    match launch.size {
        Some(size) => pty::start(launch, size),
        None => with_pipes(launch),
    }
}

/// A program that the editor talks to, with everything that it starts itself.
struct Piped {
    /// The number of its group.
    group: c_int,
    code: Code,
}

fn with_pipes(launch: &Launch<'_>) -> io::Result<Running> {
    let mut command = pty::command_for(launch);
    command.stdin(Stdio::piped()).stdout(Stdio::piped());
    command.stderr(Stdio::piped()).process_group(0);
    let mut child = command.spawn()?;
    let pipes = child.stdin.take().zip(child.stdout.take());
    let (Some((input, output)), Some(errors)) = (pipes, child.stderr.take()) else {
        return Err(io::ErrorKind::BrokenPipe.into());
    };
    let code = Code::default();
    let program = Piped {
        group: child.id().cast_signed(),
        code: Arc::clone(&code),
    };
    if let Err(error) = pty::wait_for(child, code) {
        program.end();
        return Err(error);
    }
    Ok(Running {
        input: Box::new(input),
        output: Box::new(output),
        errors: Some(Box::new(errors)),
        program: Arc::new(program),
        between: Between::Nothing,
    })
}

impl Program for Piped {
    fn resize(&self, _size: Size) {}

    fn runs(&self) -> Option<String> {
        None
    }

    fn code(&self) -> Option<i32> {
        self.code.get().copied()
    }

    /// Asks the program and all that it started to end, and ends those a moment
    /// later that did not.
    fn end(&self) {
        let group = self.group;
        // SAFETY: a signal to the group that the program made. As long as one
        // of its members lives, its number belongs to nobody else.
        let is_there = unsafe { pty::kill(-group, TERMINATE) } == 0;
        if !is_there {
            return;
        }
        let wait = std::thread::Builder::new().stack_size(SMALL_STACK);
        let _ = wait.spawn(move || {
            std::thread::sleep(GRACE);
            // SAFETY: as above.
            unsafe {
                pty::kill(-group, KILL);
            }
        });
    }
}

/// What the programs find around them now.
pub(crate) fn surroundings() -> Environment {
    static KNOWN: Mutex<Option<(Instant, Environment)>> = Mutex::new(None);
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((asked, environment)) = &*known
        && asked.elapsed() < FRESH
    {
        return environment.clone();
    }
    let answer = ask(&pty::own_shell());
    let environment = environment_of(answer.as_deref().unwrap_or_default());
    // Without an answer in time the next start asks again.
    if answer.is_some() {
        *known = Some((Instant::now(), environment.clone()));
    }
    environment
}

/// What `shell` says of its variables when it begins as in a new terminal;
/// `None` when it does not say it in time.
fn ask(shell: &Path) -> Option<String> {
    let mut command = Command::new(shell);
    // Each with a null behind it, because a value can have line feeds, and what stands
    // behind one of them would pass for a variable of its own.
    let list = "/usr/bin/env -0 2>/dev/null || /usr/bin/env";
    let line = format!("printf '%s' '{SIGN}'; {list}; printf '%s' '{SIGN}'");
    command.args(["-l", "-i", "-c", &line]);
    command.stdin(Stdio::null()).stderr(Stdio::null());
    command.stdout(Stdio::piped());
    if let Some(home) = std::env::home_dir() {
        command.current_dir(home);
    }
    // SAFETY: what runs between the fork and the start of the program makes one
    // call that is allowed there, and touches no memory.
    unsafe {
        // Without a terminal, for which it would wait in the background.
        command.pre_exec(|| pty::check(pty::setsid()));
    }
    let mut child = command.spawn().ok()?;
    let mut output = child.stdout.take()?;
    let (tell, told) = mpsc::channel();
    let read = move || {
        let mut answer = Vec::new();
        let mut part = [0; 4096];
        // Something that the shell leaves running can keep the pipe open, so
        // the second sign is the end.
        while !is_whole(&answer) {
            match output.read(&mut part) {
                Ok(count) if count > 0 => answer.extend_from_slice(&part[..count]),
                _ => break,
            }
        }
        let _ = tell.send(String::from_utf8_lossy(&answer).into_owned());
    };
    let thread = std::thread::Builder::new().stack_size(SMALL_STACK);
    let answer = thread
        .spawn(read)
        .ok()
        .and_then(|_| told.recv_timeout(PATIENCE).ok());
    // Usually it has ended by itself.
    let _ = child.kill();
    let _ = child.wait();
    answer
}

/// Whether both signs have come.
fn is_whole(answer: &[u8]) -> bool {
    let signs = answer.windows(SIGN.len());
    signs.filter(|part| *part == SIGN.as_bytes()).count() > 1
}

/// The variables in the `answer` of a shell that differ from those of the
/// editor, and the search path.
fn environment_of(answer: &str) -> Environment {
    let named = answer.split(SIGN).nth(1).unwrap_or_default();
    let is_name = |name: &str| {
        let is_part = |sign: char| sign.is_ascii_alphanumeric() || sign == '_';
        !name.is_empty() && name.chars().all(is_part)
    };
    // Without nulls a value over several lines keeps its first one, which is
    // seldom what counts for a program that is started.
    let end = if named.contains('\0') { '\0' } else { '\n' };
    let pairs = named.split(end).filter_map(|line| line.split_once('='));
    let pairs = pairs.filter(|(name, _)| is_name(name) && !OF_THE_SHELL.contains(name));
    let is_news = |(name, value): &(&str, &str)| {
        std::env::var_os(name).is_none_or(|own| own.to_str() != Some(value))
    };
    let mut variables: Vec<(String, String)> = { pairs.clone() }
        .filter(is_news)
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
    let path = { pairs }.find(|(name, _)| *name == "PATH");
    let path = path.map(|(_, path)| path.to_owned());
    let path = path.unwrap_or_else(|| {
        // The shell says nothing, so the usual places have to do.
        let own = std::env::var("PATH").unwrap_or_default();
        let more = USUAL.iter().filter(|place| Path::new(place).is_dir());
        let all = std::iter::once(own.as_str()).chain(more.copied());
        let all = all
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(":");
        variables.push(("PATH".to_owned(), all.clone()));
        all
    });
    Environment {
        path: std::env::split_paths(&path).collect::<Vec<PathBuf>>(),
        endings: Vec::new(),
        variables,
        ..Environment::default()
    }
}

#[cfg(test)]
mod tests;
