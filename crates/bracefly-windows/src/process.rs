//! The programs that the editor starts: their command lines, what they find in
//! their environment, and those that it talks to over pipes, which have no
//! window and end with the editor.

use std::ffi::{OsStr, OsString, c_void};
use std::fs::File;
use std::io::Result;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bracefly_core::programs::Environment;
use bracefly_core::terminal::{Between, Launch, Program, Running, Size};

use crate::size;
use crate::win32::{
    CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateJobObjectW, CreatePipe, CreateProcessW,
    DeleteProcThreadAttributeList, E_INVALIDARG, EXTENDED_STARTUPINFO_PRESENT,
    ExpandEnvironmentStringsW, FILETIME, GetExitCodeProcess, GetProcessTimes, HANDLE,
    HANDLE_FLAG_INHERIT, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    InitializeProcThreadAttributeList, JOB_OBJECT_LIMIT, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    LPPROC_THREAD_ATTRIBUTE_LIST, PCWSTR, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROC_THREAD_ATTRIBUTE_JOB_LIST, PROCESS_INFORMATION, PWSTR, REG_EXPAND_SZ, REG_SZ,
    REG_VALUE_TYPE, STARTF_USESTDHANDLES, STARTUPINFOEXW, SetHandleInformation,
    SetInformationJobObject, TerminateJobObject, UpdateProcThreadAttribute, WAIT_OBJECT_0,
    WaitForSingleObject,
};
use crate::{console, handle_of, register, wide};

/// Variables of the editor that are for its checks and for no program in it.
const OWN: &str = "BRACEFLY_";

/// The endings of the files that Windows starts as programs, in the order in
/// which it looks for them.
const ENDINGS: [&str; 4] = [".com", ".exe", ".bat", ".cmd"];

/// Where Windows keeps the variables of all users and those of this one.
const VARIABLES: [(HKEY, &str); 2] = [
    (
        HKEY_LOCAL_MACHINE,
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
    ),
    (HKEY_CURRENT_USER, "Environment"),
];

/// Starts what `launch` says.
///
/// # Errors
///
/// If Windows cannot start the program.
pub(crate) fn start(launch: &Launch<'_>) -> Result<Running> {
    match launch.size {
        Some(size) => console::start(launch, size),
        None => with_pipes(launch),
    }
}

/// A program that the editor talks to, with everything that it starts itself.
struct Piped {
    process: OwnedHandle,
    /// What holds them together: they end when this closes, also when the
    /// editor ends without a goodbye.
    job: OwnedHandle,
}

impl Program for Piped {
    fn resize(&self, _size: Size) {}

    fn runs(&self) -> Option<String> {
        None
    }

    fn code(&self) -> Option<i32> {
        code_of(&self.process)
    }

    fn end(&self) {
        // SAFETY: the job is open as long as this lives.
        unsafe {
            let _ = TerminateJobObject(handle_of(&self.job), 1);
        }
    }
}

/// The number that `process` ended with; `None` as long as it runs.
pub(crate) fn code_of(process: &OwnedHandle) -> Option<i32> {
    let mut code = 0;
    // SAFETY: the handle is open, and nobody waits.
    unsafe {
        let has_ended = WaitForSingleObject(handle_of(process), 0) == WAIT_OBJECT_0;
        GetExitCodeProcess(handle_of(process), &raw mut code).ok()?;
        has_ended.then_some(code.cast_signed())
    }
}

/// A time of the system as the number of steps of 100 nanoseconds.
pub(crate) fn steps(time: FILETIME) -> u64 {
    u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
}

/// When `process` began, in [`steps`]; `None` for a handle that may not ask.
pub(crate) fn began(process: HANDLE) -> Option<u64> {
    let [mut began, mut ended, mut system, mut own] = [FILETIME::default(); 4];
    // SAFETY: the results outlive the call, which refuses what names no process.
    let told = unsafe {
        let (began, ended) = (&raw mut began, &raw mut ended);
        GetProcessTimes(process, began, ended, &raw mut system, &raw mut own)
    };
    told.ok().map(|()| steps(began))
}

/// A job for a program and all that it starts, with these `limits`.
///
/// # Errors
///
/// If Windows gives none.
pub(crate) fn new_job(limits: JOB_OBJECT_LIMIT) -> Result<OwnedHandle> {
    let mut all = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    all.BasicLimitInformation.LimitFlags = limits;
    // SAFETY: the job belongs to nobody else, and the limits have the size that goes with
    // them.
    unsafe {
        let job = OwnedHandle::from_raw_handle(CreateJobObjectW(None, PCWSTR::null())?.0);
        SetInformationJobObject(
            handle_of(&job),
            JobObjectExtendedLimitInformation,
            (&raw const all).cast(),
            size::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>(),
        )?;
        Ok(job)
    }
}

/// Starts what `launch` says with pipes, in a job of its own.
fn with_pipes(launch: &Launch<'_>) -> Result<Running> {
    let (input, to_program) = pipe()?;
    let (from_program, output) = pipe()?;
    let (from_errors, errors) = pipe()?;
    let handles = [&input, &output, &errors].map(handle_of);
    let job = new_job(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE)?;
    // SAFETY: the handles are open.
    unsafe {
        for handle in handles {
            SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT)?;
        }
    }
    let jobs = [handle_of(&job)];
    let mut attributes = Attributes::new(2)?;
    // SAFETY: both lists live until the program has started, and it gets no
    // other handles than these.
    unsafe {
        let (first, size) = (handles.as_ptr().cast(), size_of_val(&handles));
        attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, first, size)?;
        let (first, size) = (jobs.as_ptr().cast(), size_of_val(&jobs));
        attributes.set(PROC_THREAD_ATTRIBUTE_JOB_LIST, first, size)?;
    }
    let (process, _) = create(launch, &mut attributes, handles.map(Some))?;
    Ok(Running {
        input: Box::new(File::from(to_program)),
        output: Box::new(File::from(from_program)),
        errors: Some(Box::new(File::from(from_errors))),
        program: Arc::new(Piped { process, job }),
        between: Between::Nothing,
    })
}

/// Both ends of a pipe: the one to read from and the one to write to.
pub(crate) fn pipe() -> Result<(OwnedHandle, OwnedHandle)> {
    let (mut read, mut write) = (HANDLE::default(), HANDLE::default());
    // SAFETY: both handles are written by the call and belong to nobody else.
    unsafe {
        CreatePipe(&raw mut read, &raw mut write, None, 0)?;
        Ok((
            OwnedHandle::from_raw_handle(read.0),
            OwnedHandle::from_raw_handle(write.0),
        ))
    }
}

/// Creates the process that `launch` names, with `attributes` and, for its
/// input, its output and its errors, these handles. Returns it with its number.
///
/// # Errors
///
/// If Windows cannot start the program.
pub(crate) fn create(
    launch: &Launch<'_>,
    attributes: &mut Attributes,
    handles: [Option<HANDLE>; 3],
) -> Result<(OwnedHandle, u32)> {
    let mut line = command_line(launch)?;
    let folder = launch.folder.map(Path::to_path_buf);
    let folder = folder.or_else(std::env::home_dir);
    let folder = folder.map(|folder| wide(folder.as_os_str()));
    let environment = environment(launch.variables);
    let mut startup = STARTUPINFOEXW {
        lpAttributeList: attributes.list(),
        ..STARTUPINFOEXW::default()
    };
    startup.StartupInfo.cb = size::<STARTUPINFOEXW>();
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    let is_piped = handles.iter().any(Option::is_some);
    let [input, output, errors] = handles.map(Option::unwrap_or_default);
    startup.StartupInfo.hStdInput = input;
    startup.StartupInfo.hStdOutput = output;
    startup.StartupInfo.hStdError = errors;
    let mut flags = EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT;
    if is_piped {
        flags |= CREATE_NO_WINDOW;
    }
    let mut information = PROCESS_INFORMATION::default();
    // SAFETY: the texts end in zeros, and they and the list outlive the call;
    // only the handles of the list are inherited, and those of the new process
    // are owned below.
    unsafe {
        CreateProcessW(
            PCWSTR::null(),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            is_piped,
            flags,
            Some(environment.as_ptr().cast::<c_void>()),
            folder
                .as_ref()
                .map_or(PCWSTR::null(), |folder| PCWSTR(folder.as_ptr())),
            &raw const startup.StartupInfo,
            &raw mut information,
        )?;
        let process = OwnedHandle::from_raw_handle(information.hProcess.0);
        drop(OwnedHandle::from_raw_handle(information.hThread.0));
        Ok((process, information.dwProcessId))
    }
}

/// The list of the attributes that a program starts with.
pub(crate) struct Attributes(Vec<usize>);

impl Attributes {
    /// A list with room for `count` of them.
    ///
    /// # Errors
    ///
    /// If Windows makes none.
    pub(crate) fn new(count: u32) -> Result<Self> {
        let mut size = 0;
        // SAFETY: the first call only tells how much room the list needs, the
        // second one gets that much, aligned as a pointer.
        unsafe {
            let _ = InitializeProcThreadAttributeList(None, count, None, &raw mut size);
            // A list of whole pointers stands where one can.
            let mut list = vec![0_usize; size.div_ceil(size_of::<usize>())];
            let place = LPPROC_THREAD_ATTRIBUTE_LIST(list.as_mut_ptr().cast());
            InitializeProcThreadAttributeList(Some(place), count, None, &raw mut size)?;
            Ok(Self(list))
        }
    }

    /// Puts the attribute `kind` into the list.
    ///
    /// # Errors
    ///
    /// If Windows does not take it.
    ///
    /// # Safety
    ///
    /// `value` has `size` bytes of what the attribute wants and stays where it
    /// is as long as this list.
    pub(crate) unsafe fn set(
        &mut self,
        kind: u32,
        value: *const c_void,
        size: usize,
    ) -> Result<()> {
        // SAFETY: the list was made by `new`, and whoever calls answers for the
        // value.
        unsafe {
            UpdateProcThreadAttribute(self.list(), 0, kind as usize, Some(value), size, None, None)
        }
    }

    const fn list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.0.as_mut_ptr().cast())
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: the list was made by `new`.
        unsafe {
            DeleteProcThreadAttributeList(self.list());
        }
    }
}

/// The command line of what `launch` starts, with a zero at its end. A batch
/// file is no program but a text for the command prompt, which takes a line
/// apart by rules of its own.
///
/// # Errors
///
/// For a batch file with an argument that no line can hold.
fn command_line(launch: &Launch<'_>) -> Result<Vec<u16>> {
    let ending = launch.program.extension().unwrap_or_default();
    let is_batch = ["bat", "cmd"]
        .iter()
        .any(|own| ending.eq_ignore_ascii_case(own));
    let mut line = Vec::new();
    if is_batch {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        line.extend(quoted(
            Path::new(&root).join(r"System32\cmd.exe").as_os_str(),
        ));
        // Its own settings do not count, an exclamation mark is itself, and
        // the quotation mark goes around all that follows.
        line.extend(OsStr::new(" /d /e:on /v:off /c \"\"").encode_wide());
        line.extend(launch.program.as_os_str().encode_wide());
        line.push(u16::from(b'"'));
    } else {
        line.extend(quoted(launch.program.as_os_str()));
    }
    for argument in launch.arguments {
        line.push(u16::from(b' '));
        line.extend(if is_batch {
            quoted_for_batch(argument).ok_or(E_INVALIDARG)?
        } else {
            quoted(argument)
        });
    }
    if is_batch {
        line.push(u16::from(b'"'));
    }
    line.push(0);
    Ok(line)
}

/// `argument` for a batch file: in quotation marks where the command prompt
/// would see a sign of its own in it, with doubled quotation marks inside, and
/// with nothing where it would put in a variable. `None` with the end of a line
/// in it, at which the prompt stops.
fn quoted_for_batch(argument: &OsStr) -> Option<Vec<u16>> {
    let text = argument.to_str()?;
    let is_plain = |sign: char| {
        sign.is_ascii_alphanumeric() || r"#$*+-./:?@\_".contains(sign) || sign > '\u{9F}'
    };
    if text.contains(['\r', '\n', '\0']) {
        return None;
    }
    if !text.is_empty() && !text.ends_with('\\') && text.chars().all(is_plain) {
        return Some(text.encode_utf16().collect());
    }
    let mut line = "\"".to_owned();
    let mut backslashes = 0;
    for sign in text.chars() {
        match sign {
            '"' => {
                line.push_str(&"\\".repeat(backslashes));
                line.push('"');
            }
            // A part of a variable that is always there and has no length keeps
            // the prompt from looking for the end of another one.
            '%' => line.push_str("%%cd:~,"),
            _ => {}
        }
        backslashes = if sign == '\\' { backslashes + 1 } else { 0 };
        line.push(sign);
    }
    line.push_str(&"\\".repeat(backslashes));
    line.push('"');
    Some(line.encode_utf16().collect())
}

/// `argument` as a program takes it apart again after the rules of Microsoft's
/// C library: in quotation marks when it holds a space, with a backslash
/// before each quotation mark and before the backslashes that stand in front
/// of one.
fn quoted(argument: &OsStr) -> Vec<u16> {
    let (quote, backslash) = (u16::from(b'"'), u16::from(b'\\'));
    let text: Vec<u16> = argument.encode_wide().collect();
    let has_space = |unit: &u16| (*b" \t\"").map(u16::from).contains(unit);
    if !text.is_empty() && !text.iter().any(has_space) {
        return text;
    }
    let mut line = vec![quote];
    let mut backslashes = 0;
    for unit in text {
        if unit == quote {
            line.resize(line.len() + backslashes + 1, backslash);
        }
        backslashes = if unit == backslash {
            backslashes + 1
        } else {
            0
        };
        line.push(unit);
    }
    line.resize(line.len() + backslashes, backslash);
    line.push(quote);
    line
}

/// The variables of the editor's own environment for a program, with those that
/// the editor does not know yet and with `changes`.
fn environment(changes: &[(String, Option<String>)]) -> Vec<u16> {
    let fresh = fresh().into_iter().map(|(name, value)| (name, Some(value)));
    let changes = fresh.chain(changes.iter().cloned());
    block(std::env::vars_os().collect(), changes)
}

/// `all` variables but those for the checks of the editor, with `changes`: each
/// as `NAME=value` with a zero, in the order of their names, and another zero
/// at the end.
fn block(
    mut all: Vec<(OsString, OsString)>,
    changes: impl Iterator<Item = (String, Option<String>)>,
) -> Vec<u16> {
    all.retain(|(name, _)| !name.to_string_lossy().to_uppercase().starts_with(OWN));
    for (name, value) in changes {
        all.retain(|(known, _)| !known.eq_ignore_ascii_case(&name));
        all.extend(value.map(|value| (name.into(), value.into())));
    }
    all.sort_by_cached_key(|(name, _)| name.to_string_lossy().to_uppercase());
    let mut block = Vec::new();
    for (name, value) in all {
        block.extend(name.encode_wide());
        block.push(u16::from(b'='));
        block.extend(value.encode_wide());
        block.push(0);
    }
    block.push(0);
    block
}

/// `text` with the values of the variables that it names between percent signs.
fn expanded(text: &str) -> String {
    let text = wide(text);
    // SAFETY: the text ends in a zero; the first call only asks for the size,
    // and the second one gets that much room.
    let expanded = unsafe {
        let size = ExpandEnvironmentStringsW(PCWSTR(text.as_ptr()), &mut []);
        let mut expanded = vec![0; size as usize];
        ExpandEnvironmentStringsW(PCWSTR(text.as_ptr()), &mut expanded);
        expanded
    };
    let end = expanded.iter().position(|unit| *unit == 0);
    String::from_utf16_lossy(&expanded[..end.unwrap_or(expanded.len())])
}

/// `own`, a search path, with the folders of `other` behind it that it does not
/// have.
fn with_folders(own: &str, other: &str) -> String {
    let folders = |path: &str| -> Vec<String> {
        let folders = path.split(';').map(str::trim);
        folders
            .filter(|folder| !folder.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let is_same = |one: &str, other: &str| {
        let end = |folder: &str| folder.trim_end_matches(['\\', '/']).to_lowercase();
        end(one) == end(other)
    };
    let mut all = folders(own);
    for folder in folders(other) {
        if !all.iter().any(|known| is_same(known, &folder)) {
            all.push(folder);
        }
    }
    all.join(";")
}

/// The variables that the user or an installer set since the editor started,
/// and the search path with the folders that it gained.
fn fresh() -> Vec<(String, String)> {
    let kept = VARIABLES.map(|(root, key)| register::values_of(root, key));
    let own = |name: &str| Some(std::env::var_os(name)?.to_string_lossy().into_owned());
    gained(kept.into_iter().flatten(), own)
}

/// What an editor whose variables `own` tells gains by those that the registry
/// has `kept`, first those of all users and then those of this one, which count
/// before them. What it has already stays, because whoever started it can have
/// wanted it so.
fn gained(
    kept: impl Iterator<Item = (String, String, REG_VALUE_TYPE)>,
    own: impl Fn(&str) -> Option<String>,
) -> Vec<(String, String)> {
    let mut path = String::new();
    let mut gained: Vec<(String, String)> = Vec::new();
    for (name, value, kind) in kept {
        let value = match kind {
            REG_SZ => value,
            REG_EXPAND_SZ => expanded(&value),
            _ => continue,
        };
        if name.eq_ignore_ascii_case("PATH") {
            path = with_folders(&path, &value);
        } else if own(&name).is_none() {
            gained.retain(|(known, _)| !known.eq_ignore_ascii_case(&name));
            gained.push((name, value));
        }
    }
    let known = own("PATH").unwrap_or_default();
    let whole = with_folders(&known, &path);
    if whole != with_folders(&known, "") {
        gained.push(("Path".to_owned(), whole));
    }
    gained
}

/// What the programs find around them now.
pub(crate) fn surroundings() -> Environment {
    around(fresh(), std::env::var_os("PATH").unwrap_or_default())
}

/// The same for these `variables` that are new and the search path that the
/// editor has itself.
fn around(variables: Vec<(String, String)>, own: OsString) -> Environment {
    let path = variables.iter().find(|(name, _)| name == "Path");
    let path = path.map_or(own, |(_, path)| OsString::from(path));
    Environment {
        path: std::env::split_paths(&path).collect::<Vec<PathBuf>>(),
        endings: ENDINGS.map(str::to_owned).to_vec(),
        variables,
        ..Environment::default()
    }
}

#[cfg(test)]
mod tests;
