//! The program Bracefly and its command line tool.
//!
//! It joins the core with the layer of its system: bracefly-windows on Windows
//! and bracefly-macos on macOS. A start first hands its folders and files to
//! the editor that runs, if one does, and ends; with `--wait` it ends only when
//! the tabs of its files close. Started from a terminal, or told to wait, it
//! starts the editor apart from the terminal and hands its paths to it, so that
//! the terminal waits only when it is told to. Otherwise, as when the system's
//! Open with starts it, it becomes the editor: it reopens the windows of the
//! session and opens the folders and files named on the command line.

// Messages go through `bracefly_core::report!`, which never ends the editor.
#![warn(clippy::print_stderr)]

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use bracefly_core::facts::Build;
use bracefly_core::panics;
use bracefly_core::system_error::SystemError;
use bracefly_core::ui::{App, HandOver, Language, Placement};
use bracefly_core::workspace::editor;

use system::Channel;

/// How this program was built, as its build script found out. A build for a release is
/// told in its environment where newer ones will be and the key that they are signed
/// with.
const BUILD: Build = Build {
    commit: env!("BRACEFLY_COMMIT"),
    day: env!("BRACEFLY_DAY"),
    compiler: env!("BRACEFLY_COMPILER"),
    updates: match option_env!("BRACEFLY_UPDATES") {
        Some(address) => address,
        None => "",
    },
    key: match option_env!("BRACEFLY_UPDATE_KEY") {
        Some(key) => key,
        None => "",
    },
};

/// How long a start waits for the editor it started, or for one that
/// starts at the same moment.
const START_TIME: Duration = Duration::from_secs(10);
/// How long a start pauses between two tries to reach the editor.
const PAUSE: Duration = Duration::from_millis(50);

/// What the command line asks for.
#[derive(Debug, PartialEq, Eq)]
enum Request {
    /// Print the version.
    Version,
    /// Print the help.
    Help,
    /// Register the editor with the system, or take that back.
    Register(bool),
    /// Open folders and files, with `--wait` until their tabs close.
    Open { paths: Vec<PathBuf>, wait: bool },
    /// An option the program does not know.
    Unknown(String),
}

/// The request of the command line `arguments`, without the program's
/// name. Paths become absolute, since the editor that takes them may run in
/// another folder.
fn parse(arguments: impl IntoIterator<Item = OsString>) -> Request {
    let mut paths = Vec::new();
    let mut wait = false;
    let mut options = true;
    for argument in arguments {
        if options && let Some(text) = argument.to_str() {
            match text {
                "--version" | "-V" => return Request::Version,
                "--help" | "-h" => return Request::Help,
                "--register" => return Request::Register(true),
                "--unregister" => return Request::Register(false),
                "--wait" | "-w" => {
                    wait = true;
                    continue;
                }
                "--" => {
                    options = false;
                    continue;
                }
                // An older macOS passes the process serial number to a
                // program that Finder starts.
                _ if text.starts_with("-psn_") => continue,
                #[cfg(target_os = "windows")]
                system::APART => continue,
                _ if text.starts_with('-') && text.len() > 1 => {
                    return Request::Unknown(text.to_owned());
                }
                _ => {}
            }
        }
        if let Ok(path) = std::path::absolute(Path::new(&argument)) {
            paths.push(path);
        }
    }
    Request::Open { paths, wait }
}

fn main() -> ExitCode {
    // SAFETY: this is the first thing that the program does, on its only thread.
    #[cfg(target_os = "windows")]
    unsafe {
        system::stand_apart();
    }
    // First of all, since messages go there.
    let has_terminal = system::started_from_terminal();
    match parse(std::env::args_os().skip(1)) {
        Request::Version => {
            println!("bracefly {}", bracefly_core::VERSION);
            ExitCode::SUCCESS
        }
        Request::Help => {
            print!("{}", help(language()));
            ExitCode::SUCCESS
        }
        Request::Unknown(option) => {
            let language = language();
            let message = match language {
                Language::English => format!("bracefly: unknown option {option}\n\n"),
                Language::German | Language::SwissGerman => {
                    format!("bracefly: unbekannte Option {option}\n\n")
                }
            };
            bracefly_core::report!("{message}{}", help(language).trim_end());
            ExitCode::from(2)
        }
        Request::Register(on) => register(on),
        Request::Open { paths, wait } => open(&paths, wait, has_terminal),
    }
}

/// Registers the editor for Open with and the command line, or takes that
/// back, as the commands of the palette do: for the scripts that install it.
fn register(on: bool) -> ExitCode {
    let language = language();
    match system::register(on) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            let failed = if on {
                language.pick("could not be registered", "konnte nicht registriert werden")
            } else {
                language.pick(
                    "could not be unregistered",
                    "Registrierung konnte nicht aufgehoben werden",
                )
            };
            bracefly_core::report!("bracefly: {}", error.after(&format!("{failed}:"), language));
            ExitCode::FAILURE
        }
    }
}

/// The help of the command line in `language`.
const fn help(language: Language) -> &'static str {
    match language {
        Language::English => {
            "Usage: bracefly [--wait] [folder or file]...\n\
             \n\
             Opens folders and files in Bracefly. If the editor is already running,\n\
             they are opened there and the command returns immediately.\n\
             \n\
             \x20 -w, --wait        wait until the tabs of the files are closed\n\
             \x20     --register    register Bracefly for Open With and PATH\n\
             \x20     --unregister  remove the registration\n\
             \x20 -V, --version     print the version\n\
             \x20 -h, --help        print this help\n"
        }
        Language::German | Language::SwissGerman => {
            "Aufruf: bracefly [--wait] [Ordner oder Datei]...\n\
             \n\
             Öffnet Ordner und Dateien in Bracefly. Läuft der Editor bereits, werden sie\n\
             dort geöffnet, und der Befehl endet sofort.\n\
             \n\
             \x20 -w, --wait        warten, bis die Tabs der Dateien geschlossen sind\n\
             \x20     --register    Bracefly für Öffnen mit und PATH registrieren\n\
             \x20     --unregister  Registrierung aufheben\n\
             \x20 -V, --version     Version ausgeben\n\
             \x20 -h, --help        diese Hilfe ausgeben\n"
        }
    }
}

/// Opens `paths`: in the editor that runs, in an editor started apart from
/// the terminal, if this program was started in one, or in this process as the
/// editor.
fn open(paths: &[PathBuf], wait: bool, has_terminal: bool) -> ExitCode {
    let instance = instance(std::env::var_os("BRACEFLY_SESSION").as_deref());
    let answer = system::hand_over(&instance, paths, wait);
    if answer == HandOver::Done {
        return ExitCode::SUCCESS;
    }
    let is_refused = matches!(answer, HandOver::Refused | HandOver::Foreign);
    if wait || has_terminal {
        if is_refused {
            return tell_of_refusal(answer);
        }
        return start_apart(&instance, paths, wait);
    }
    // Of two starts at the same moment, the one that makes the channel
    // becomes the editor, and the other hands its paths over to it.
    let deadline = Instant::now() + START_TIME;
    let channel = loop {
        // Nothing gets through to an editor that runs as administrator, and
        // nothing is said to somebody else: this one shows the files in
        // windows of its own.
        if is_refused {
            break None;
        }
        if let Some(channel) = system::claim(&instance) {
            break Some(channel);
        }
        if system::hand_over(&instance, paths, false) == HandOver::Done {
            return ExitCode::SUCCESS;
        }
        if Instant::now() > deadline {
            break None;
        }
        std::thread::sleep(PAUSE);
    };
    leave_folder();
    run(paths, channel)
}

/// Says why no editor takes what a terminal asks for, by the `answer` that came.
fn tell_of_refusal(answer: HandOver) -> ExitCode {
    let reason = if answer == HandOver::Foreign {
        language().pick(
            "a program of another user blocks the connection to the editor",
            "Ein Programm eines anderen Benutzers blockiert die Verbindung zum Editor.",
        )
    } else {
        language().pick(
            "the editor is running as administrator and only accepts files from an elevated \
             terminal",
            "Der Editor läuft mit Administratorrechten und nimmt nur Dateien aus einem Terminal \
             mit Administratorrechten an.",
        )
    };
    bracefly_core::report!("bracefly: {reason}");
    ExitCode::FAILURE
}

/// Goes from the folder in which the editor was started to its own, for as
/// long as it runs: Windows lets nobody rename or delete the current folder
/// of a program, and Open with starts the editor in that of the file.
fn leave_folder() {
    let program = std::env::current_exe().ok();
    if let Some(folder) = program.as_deref().and_then(Path::parent) {
        let _ = std::env::set_current_dir(folder);
    }
}

/// Starts the editor as a process of its own, apart from the terminal, and
/// hands it `paths`; with `wait`, returns when their tabs close.
fn start_apart(instance: &str, paths: &[PathBuf], wait: bool) -> ExitCode {
    let language = language();
    if let Err(error) = system::start_editor() {
        let reason = SystemError::from(error);
        let reason = reason.message(language);
        match language {
            Language::English => {
                bracefly_core::report!("bracefly: the editor could not be started: {reason}");
            }
            Language::German | Language::SwissGerman => {
                bracefly_core::report!(
                    "bracefly: Der Editor konnte nicht gestartet werden: {reason}."
                );
            }
        }
        return ExitCode::FAILURE;
    }
    let deadline = Instant::now() + START_TIME;
    while Instant::now() < deadline {
        if system::hand_over(instance, paths, wait) == HandOver::Done {
            return ExitCode::SUCCESS;
        }
        std::thread::sleep(PAUSE);
    }
    match language {
        Language::English => bracefly_core::report!("bracefly: the editor did not answer"),
        Language::German | Language::SwissGerman => {
            bracefly_core::report!("bracefly: Der Editor hat nicht geantwortet.");
        }
    }
    ExitCode::FAILURE
}

/// The name of an editor for the channel of later starts: empty for the
/// user's editor; for a check with a session file of its own (`session`, from
/// `BRACEFLY_SESSION`), a number made from that file's path, so that a check
/// never reaches the user's editor.
fn instance(session: Option<&std::ffi::OsStr>) -> String {
    session.map_or_else(String::new, |path| {
        // FNV-1a over the path's bytes.
        let hash = path
            .as_encoded_bytes()
            .iter()
            .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
                (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
            });
        format!("-{hash:016x}")
    })
}

/// The session file: the path in `BRACEFLY_SESSION`, for checks, or else
/// `session.toml` in a folder Bracefly of the system's folder for local
/// application data.
fn session_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("BRACEFLY_SESSION") {
        return std::path::absolute(PathBuf::from(path)).ok();
    }
    system::local_data_folder().map(|folder| folder.join("Bracefly").join("session.toml"))
}

/// The file that notes the errors of the editor itself, beside the session
/// file.
fn errors_path() -> Option<PathBuf> {
    session_path().map(|session| session.with_file_name("errors.txt"))
}

/// The settings file: the path in `BRACEFLY_SETTINGS`, for checks, or else
/// `settings.toml` in a folder Bracefly of the system's folder for settings. A
/// check that has only a session of its own has no settings, so that it never
/// reads or writes the user's.
fn settings_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("BRACEFLY_SETTINGS") {
        return std::path::absolute(PathBuf::from(path)).ok();
    }
    if std::env::var_os("BRACEFLY_SESSION").is_some() {
        return None;
    }
    system::settings_folder().map(|folder| folder.join("Bracefly").join("settings.toml"))
}

/// The language of what the command line says: that of the settings, or the one
/// that the user prefers in the system.
fn language() -> Language {
    let chosen = settings_path().and_then(|path| editor::chosen_language(&path));
    system::system_language(chosen)
}

/// Opens the windows of the session and of the command line and returns
/// when the editor ends; `channel` takes the paths of later starts.
fn run(paths: &[PathBuf], channel: Option<Channel>) -> ExitCode {
    if let Some(file) = errors_path() {
        panics::watch(
            file,
            language,
            system::show_last_message,
            system::end_at_once,
        );
    }
    #[cfg(target_os = "macos")]
    bracefly_core::spelling::compose_with(bracefly_macos::composed);
    let started = editor::start(session_path(), settings_path(), paths, system::free_memory);
    started.built(BUILD);
    let update = started.update();
    // The last thing that the editor does, once all windows are gone.
    let at_end = Box::new(move || {
        if let Some(update) = update() {
            system::install(&update);
        }
    });
    let windows: Vec<(Box<dyn App>, Option<Placement>)> = started
        .windows
        .into_iter()
        .map(|(workspace, placement)| (Box::new(workspace) as Box<dyn App>, placement))
        .collect();
    system::open_windows(windows, started.new_window, channel, at_end)
}

#[cfg(target_os = "windows")]
mod system {
    use std::process::ExitCode;

    use bracefly_core::ui::{App, Placement};

    pub(crate) use bracefly_windows::{
        APART, Channel, claim, end_at_once, free_memory, hand_over, install, local_data_folder,
        register, settings_folder, show_last_message, stand_apart, start_editor,
        started_from_terminal, system_language,
    };

    pub(crate) fn open_windows(
        windows: Vec<(Box<dyn App>, Option<Placement>)>,
        _new_window: Box<dyn Fn() -> Box<dyn App>>,
        channel: Option<Channel>,
        at_end: impl Fn(),
    ) -> ExitCode {
        match bracefly_windows::run(windows, channel) {
            Ok(()) => {
                at_end();
                ExitCode::SUCCESS
            }
            Err(error) => {
                // Nobody sees what goes to the terminal of a program without
                // one.
                bracefly_core::report!("bracefly: {error}");
                show_last_message(&format!("Bracefly: {error}"));
                ExitCode::FAILURE
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::process::ExitCode;

    use bracefly_core::ui::{App, Placement};

    pub(crate) use bracefly_macos::{
        Channel, claim, end_at_once, free_memory, hand_over, install, local_data_folder, register,
        settings_folder, show_last_message, start_editor, started_from_terminal, system_language,
    };

    pub(crate) fn open_windows(
        windows: Vec<(Box<dyn App>, Option<Placement>)>,
        new_window: Box<dyn Fn() -> Box<dyn App>>,
        channel: Option<Channel>,
        at_end: Box<dyn Fn()>,
    ) -> ExitCode {
        bracefly_macos::run(windows, new_window, channel, at_end);
        ExitCode::SUCCESS
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
compile_error!("Bracefly has a window on Windows and on macOS only.");

#[cfg(test)]
mod tests {
    use super::{Request, instance, parse};
    use std::ffi::OsString;

    fn arguments(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_command_line_is_read_as_the_tool_of_q94_wants() {
        assert_eq!(parse(arguments(&["-V"])), Request::Version);
        assert_eq!(parse(arguments(&["a.txt", "--help"])), Request::Help);
        assert_eq!(parse(arguments(&["--register"])), Request::Register(true));
        assert_eq!(
            parse(arguments(&["--unregister"])),
            Request::Register(false)
        );
        assert_eq!(
            parse(arguments(&["--frobnicate"])),
            Request::Unknown("--frobnicate".to_owned())
        );
        let Request::Open { paths, wait } = parse(arguments(&["-w", "notes.txt", "--", "-x"]))
        else {
            panic!("an open request");
        };
        assert!(wait);
        assert_eq!(paths.len(), 2);
        assert!(paths.iter().all(|path| path.is_absolute()));
        assert!(paths[0].ends_with("notes.txt"));
        assert!(paths[1].ends_with("-x"));
        let Request::Open { paths, wait } = parse(arguments(&["-psn_0_123", "."])) else {
            panic!("an open request");
        };
        assert!(!wait);
        assert_eq!(paths.len(), 1);
        // What a start in a terminal says to the editor that it starts names nothing to open.
        #[cfg(target_os = "windows")]
        assert_eq!(
            parse(arguments(&[super::system::APART])),
            Request::Open {
                paths: Vec::new(),
                wait: false
            }
        );
    }

    #[test]
    fn the_bundle_declares_the_file_types_that_registering_offers() {
        let plist = include_str!("../macos/Info.plist");
        let mut declared: Vec<&str> = plist
            .split("<key>public.filename-extension</key>")
            .skip(1)
            .filter_map(|part| part.split("</array>").next())
            .flat_map(|list| list.split("<string>").skip(1))
            .filter_map(|item| item.split("</string>").next())
            .collect();
        let mut offered: Vec<&str> = bracefly_core::lang::extensions().collect();
        declared.sort_unstable();
        offered.sort_unstable();
        assert_eq!(declared, offered);
        // The last two are what macOS takes `.ts` and `.mts` for.
        let video = "public.mpeg-2-transport-stream";
        let camera = "public.avchd-mpeg-2-transport-stream";
        for kind in ["public.text", "public.folder", video, camera] {
            assert!(plist.contains(&format!("<string>{kind}</string>")));
        }
        // Without these two the panels of the system would be in English.
        for key in ["CFBundleAllowMixedLocalizations", "CFBundleLocalizations"] {
            assert!(plist.contains(&format!("<key>{key}</key>")));
        }
    }

    #[test]
    fn the_types_of_the_bundle_have_german_names() {
        let plist = include_str!("../macos/Info.plist");
        let german = include_str!("../macos/de.lproj/InfoPlist.strings");
        let texts = |text: &'static str, tag: &str| -> Vec<&str> {
            let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
            let parts = text.split(open.as_str()).skip(1);
            parts
                .filter_map(|part| part.split(close.as_str()).next())
                .collect()
        };
        let keys = ["CFBundleTypeName", "UTTypeDescription"];
        let declared = keys.iter().flat_map(|key| {
            let key = format!("<key>{key}</key>");
            let values: Vec<&str> = plist.split(key.as_str()).skip(1).collect();
            values
        });
        let english: Vec<&str> = declared.map(|value| texts(value, "string")[0]).collect();
        // The names of languages are the same in German, and so is Text.
        let same = |name: &&str| !name.contains(' ') && *name != "Folder";
        let (same, other): (Vec<&str>, Vec<&str>) = english.into_iter().partition(same);
        assert!(same.contains(&"Text") && same.contains(&"Markdown"));
        let keys = texts(german, "key").into_iter();
        let (reasons, names): (Vec<&str>, Vec<&str>) =
            keys.partition(|key| key.ends_with("UsageDescription"));
        assert_eq!(names, other);
        // So do the texts with which macOS asks for a program in the editor.
        let asked = texts(plist, "key").into_iter();
        let asked: Vec<&str> = asked
            .filter(|key| key.ends_with("UsageDescription"))
            .collect();
        assert_eq!((asked.len(), &asked), (5, &reasons));
        assert_eq!(texts(german, "string").len(), other.len() + reasons.len());
        for name in ["Ordner", "Shell-Skript"] {
            assert!(german.contains(&format!("<string>{name}</string>")));
        }
    }

    #[test]
    fn a_check_with_a_session_of_its_own_has_a_channel_of_its_own() {
        assert_eq!(instance(None), "");
        let one = instance(Some("C:/a/session.toml".as_ref()));
        let two = instance(Some("C:/b/session.toml".as_ref()));
        assert_eq!(one.len(), 17);
        assert_ne!(one, two);
        assert_eq!(one, instance(Some("C:/a/session.toml".as_ref())));
    }
}
