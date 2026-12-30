//! Registering Bracefly for the user, before there is an installer. The
//! palette's Register adds the editor to Open with for the file types of
//! [`lang::extensions`] and its folder to the user's Path; Unregister removes
//! exactly that. Everything lies under `HKEY_CURRENT_USER`, so no administrator
//! rights are needed:
//!
//! - `Software\Classes\Applications\bracefly.exe` with `FriendlyAppName`,
//!   `SupportedTypes` and the verb `shell\open\command`, which lists the
//!   editor in Open with;
//! - the ProgID `Software\Classes\Bracefly.text` with the same verb, named
//!   under `<.ext>\OpenWithProgids` of each type;
//! - the program's folder at the end of `Environment\Path`.
//!
//! Afterwards Explorer learns of the change through `SHChangeNotify` with
//! `SHCNE_ASSOCCHANGED`, and running programs through `WM_SETTINGCHANGE`
//! with "Environment"; terminals that are open keep their Path.

use std::io;
use std::path::{Path, PathBuf};

use bracefly_core::lang;
use bracefly_core::system_error::SystemError;
use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, LPARAM, WIN32_ERROR, WPARAM,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE,
    REG_SAM_FLAGS, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW,
    RegDeleteKeyW, RegDeleteTreeW, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW, RegQueryInfoKeyW,
    RegQueryValueExW, RegSetValueExW,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Downloads, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify,
};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
};
use windows::core::{PCWSTR, PWSTR};

use crate::wide;

/// The key of the program among the user's applications.
pub(crate) const APPLICATION: &str = r"Applications\bracefly.exe";
/// The ProgID that Open with names for each file type.
const PROG_ID: &str = "Bracefly.text";

/// An open registry key, closed when dropped.
pub(crate) struct Key(pub(crate) HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: a key this module opened and nothing else holds.
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

/// Whether `error` is none.
fn check(error: WIN32_ERROR) -> Result<(), SystemError> {
    if error == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(error.0.cast_signed()).into())
    }
}

/// Opens the key `path` under `root`, making it and its parents if need be.
fn create(root: HKEY, path: &str) -> Result<Key, SystemError> {
    let path = wide(path);
    let mut key = HKEY::default();
    // SAFETY: the path ends in a zero; the key is closed by `Key`.
    check(unsafe {
        RegCreateKeyExW(
            root,
            PCWSTR(path.as_ptr()),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_READ | KEY_WRITE,
            None,
            &raw mut key,
            None,
        )
    })?;
    Ok(Key(key))
}

/// Opens the key `path` under `root` if it exists.
pub(crate) fn open(root: HKEY, path: &str, access: REG_SAM_FLAGS) -> Option<Key> {
    let path = wide(path);
    let mut key = HKEY::default();
    // SAFETY: the path ends in a zero; the key is closed by `Key`.
    let error = unsafe { RegOpenKeyExW(root, PCWSTR(path.as_ptr()), None, access, &raw mut key) };
    (error == ERROR_SUCCESS).then_some(Key(key))
}

/// Sets the value `name` of `key` (its default value for "") to the string
/// `value` of the type `kind`.
fn set(key: HKEY, name: &str, kind: REG_VALUE_TYPE, value: &str) -> Result<(), SystemError> {
    let name = wide(name);
    let data: Vec<u8> = wide(value).into_iter().flat_map(u16::to_le_bytes).collect();
    // SAFETY: the name ends in a zero; the data is a string with its zero.
    check(unsafe { RegSetValueExW(key, PCWSTR(name.as_ptr()), None, kind, Some(&data)) })
}

/// The names of the keys right below the key `path` of `root`; none without it.
pub(crate) fn keys_below(root: HKEY, path: &str) -> Vec<String> {
    let Some(key) = open(root, path, KEY_READ) else {
        return Vec::new();
    };
    // No name of a key is longer.
    let mut name = [0; 256];
    let mut names = Vec::new();
    for index in 0.. {
        let mut length = u32::try_from(name.len()).unwrap_or(0);
        let place = PWSTR(name.as_mut_ptr());
        // SAFETY: the key is open, and the name has room for `length` units.
        let error = unsafe {
            RegEnumKeyExW(
                key.0,
                index,
                Some(place),
                &raw mut length,
                None,
                None,
                None,
                None,
            )
        };
        if error != ERROR_SUCCESS {
            break;
        }
        names.push(String::from_utf16_lossy(&name[..length as usize]));
    }
    names
}

/// The values of the key `path` of `root` that are texts, each with its name and
/// its type; none without the key.
pub(crate) fn values_of(root: HKEY, path: &str) -> Vec<(String, String, REG_VALUE_TYPE)> {
    let Some(key) = open(root, path, KEY_READ) else {
        return Vec::new();
    };
    // No name of a value is longer.
    let mut name = vec![0; 16384];
    let mut values = Vec::new();
    for index in 0.. {
        let mut length = u32::try_from(name.len()).unwrap_or(0);
        let place = PWSTR(name.as_mut_ptr());
        // SAFETY: the key is open, and the name has room for `length` units.
        let error = unsafe {
            RegEnumValueW(
                key.0,
                index,
                Some(place),
                &raw mut length,
                None,
                None,
                None,
                None,
            )
        };
        if error != ERROR_SUCCESS {
            break;
        }
        let name = String::from_utf16_lossy(&name[..length as usize]);
        if let Some((value, kind)) = read(key.0, &name)
            && matches!(kind, REG_SZ | REG_EXPAND_SZ)
        {
            values.push((name, value, kind));
        }
    }
    values
}

/// The string value `name` of `key` with its type, if it exists.
pub(crate) fn read(key: HKEY, name: &str) -> Option<(String, REG_VALUE_TYPE)> {
    asked(key, name).ok().flatten()
}

/// The same; `None` only when there is no such value.
///
/// # Errors
///
/// If Windows does not tell it, so that nobody takes a value for an empty one and
/// writes over it.
fn asked(key: HKEY, name: &str) -> Result<Option<(String, REG_VALUE_TYPE)>, SystemError> {
    let name = wide(name);
    let mut kind = REG_VALUE_TYPE::default();
    let mut size = 0_u32;
    // SAFETY: the first call only asks for the size.
    let error = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(name.as_ptr()),
            None,
            Some(&raw mut kind),
            None,
            Some(&raw mut size),
        )
    };
    if error == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    check(error)?;
    let mut buffer = vec![0_u16; (size as usize).div_ceil(2)];
    // SAFETY: a buffer of at least `size` bytes.
    let error = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(name.as_ptr()),
            None,
            Some(&raw mut kind),
            Some(buffer.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    check(error)?;
    buffer.truncate(size as usize / 2);
    while buffer.last() == Some(&0) {
        buffer.pop();
    }
    Ok(Some((String::from_utf16_lossy(&buffer), kind)))
}

/// Removes the key `path` under `root` with everything in it; a key that
/// does not exist is fine.
fn remove_tree(root: HKEY, path: &str) -> Result<(), SystemError> {
    let path = wide(path);
    // SAFETY: the path ends in a zero.
    let error = unsafe { RegDeleteTreeW(root, PCWSTR(path.as_ptr())) };
    if error == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    check(error)?;
    // SAFETY: as above; the tree removed what was inside the key.
    let error = unsafe { RegDeleteKeyW(root, PCWSTR(path.as_ptr())) };
    if error == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        check(error)
    }
}

/// Removes the value `name` of the key `path` under `root`; a value that
/// does not exist is fine.
fn remove_value(root: HKEY, path: &str, name: &str) -> Result<(), SystemError> {
    let (path, name) = (wide(path), wide(name));
    // SAFETY: both strings end in zeros.
    let error = unsafe { RegDeleteKeyValueW(root, PCWSTR(path.as_ptr()), PCWSTR(name.as_ptr())) };
    if error == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        check(error)
    }
}

/// Removes the key `path` under `root` if it holds neither keys nor values,
/// which it can do without.
fn remove_if_empty(root: HKEY, path: &str) {
    let Some(key) = open(root, path, KEY_READ) else {
        return;
    };
    let (mut keys, mut values) = (0_u32, 0_u32);
    // SAFETY: a query of an open key.
    let error = unsafe {
        RegQueryInfoKeyW(
            key.0,
            None,
            None,
            None,
            Some(&raw mut keys),
            None,
            None,
            Some(&raw mut values),
            None,
            None,
            None,
            None,
        )
    };
    drop(key);
    if error == ERROR_SUCCESS && keys == 0 && values == 0 {
        let path = wide(path);
        // SAFETY: the path ends in a zero.
        unsafe {
            let _ = RegDeleteKeyW(root, PCWSTR(path.as_ptr()));
        }
    }
}

/// Whether the entry `entry` of a Path names `folder`, without regard to
/// case and a closing backslash.
fn same_folder(entry: &str, folder: &str) -> bool {
    let clean = |text: &str| text.trim().trim_end_matches(['\\', '/']).to_lowercase();
    !entry.trim().is_empty() && clean(entry) == clean(folder)
}

/// The Path `path` with `folder` at its end, or `None` when it has it.
fn with_folder(path: &str, folder: &str) -> Option<String> {
    if path.split(';').any(|entry| same_folder(entry, folder)) {
        return None;
    }
    Some(if path.is_empty() {
        folder.to_owned()
    } else if path.ends_with(';') {
        format!("{path}{folder}")
    } else {
        format!("{path};{folder}")
    })
}

/// The Path `path` without `folder`, or `None` when it does not have it.
fn without_folder(path: &str, folder: &str) -> Option<String> {
    if !path.split(';').any(|entry| same_folder(entry, folder)) {
        return None;
    }
    Some(
        path.split(';')
            .filter(|entry| !same_folder(entry, folder))
            .collect::<Vec<_>>()
            .join(";"),
    )
}

/// The command that opens a file with `program`.
fn open_command(program: &Path) -> String {
    format!("\"{}\" \"%1\"", program.display())
}

/// The program that a registration under `classes` names, if there is one.
fn registered_program(classes: HKEY) -> Option<PathBuf> {
    let command = open(
        classes,
        &format!(r"{APPLICATION}\shell\open\command"),
        KEY_READ,
    )?;
    let (text, _) = read(command.0, "")?;
    let program = text.strip_prefix('"')?.split('"').next()?;
    Some(PathBuf::from(program))
}

/// Registers `program` under the keys `classes` and `environment`, the
/// user's `Software\Classes` and `Environment`.
fn register_in(classes: HKEY, environment: HKEY, program: &Path) -> Result<(), SystemError> {
    let command = open_command(program);
    set(
        create(classes, APPLICATION)?.0,
        "FriendlyAppName",
        REG_SZ,
        "Bracefly",
    )?;
    set(
        create(classes, &format!(r"{APPLICATION}\shell\open\command"))?.0,
        "",
        REG_SZ,
        &command,
    )?;
    let types = create(classes, &format!(r"{APPLICATION}\SupportedTypes"))?;
    set(create(classes, PROG_ID)?.0, "", REG_SZ, "Bracefly")?;
    set(
        create(classes, &format!(r"{PROG_ID}\shell\open\command"))?.0,
        "",
        REG_SZ,
        &command,
    )?;
    for extension in lang::extensions() {
        set(types.0, &format!(".{extension}"), REG_SZ, "")?;
        let with = create(classes, &format!(r".{extension}\OpenWithProgids"))?;
        set(with.0, PROG_ID, REG_SZ, "")?;
    }
    if let Some(folder) = program.parent() {
        let path = asked(environment, "Path")?;
        let (path, kind) = path.unwrap_or((String::new(), REG_EXPAND_SZ));
        if let Some(path) = with_folder(&path, &folder.display().to_string()) {
            set(environment, "Path", kind, &path)?;
        }
    }
    Ok(())
}

/// Removes what [`register_in`] added for `program`, and for the program
/// that the registration names when it was moved since.
fn unregister_in(classes: HKEY, environment: HKEY, program: &Path) -> Result<(), SystemError> {
    let mut folders: Vec<PathBuf> = program
        .parent()
        .map(Path::to_path_buf)
        .into_iter()
        .collect();
    if let Some(folder) =
        registered_program(classes).and_then(|old| old.parent().map(Path::to_path_buf))
    {
        folders.push(folder);
    }
    remove_tree(classes, APPLICATION)?;
    remove_tree(classes, PROG_ID)?;
    for extension in lang::extensions() {
        let with = format!(r".{extension}\OpenWithProgids");
        remove_value(classes, &with, PROG_ID)?;
        remove_if_empty(classes, &with);
        remove_if_empty(classes, &format!(".{extension}"));
    }
    if let Some((mut path, kind)) = read(environment, "Path") {
        let mut changed = false;
        for folder in &folders {
            if let Some(shorter) = without_folder(&path, &folder.display().to_string()) {
                path = shorter;
                changed = true;
            }
        }
        if changed {
            set(environment, "Path", kind, &path)?;
        }
    }
    Ok(())
}

/// Tells Explorer that file associations changed and running programs that
/// the environment changed.
fn announce() {
    let environment = wide("Environment");
    // SAFETY: plain notifications; the string lives for the call, and a
    // window that hangs is skipped after five seconds.
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(environment.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            5000,
            None,
        );
    }
}

/// Whether `program` lies in `folder` itself. The folder of a program that registers
/// becomes one in which every other program looks for programs and libraries.
fn lies_in(program: &Path, folder: &Path) -> bool {
    let whole = |path: &Path| std::fs::canonicalize(path).ok();
    let own = program.parent().and_then(whole);
    own.is_some() && own == whole(folder)
}

/// Registers this program for the user, or with `on` false removes the
/// registration.
pub(crate) fn set_registered(on: bool) -> Result<(), SystemError> {
    let program = std::env::current_exe()?;
    let downloads = crate::known_folder(&FOLDERID_Downloads);
    if on && downloads.is_some_and(|folder| lies_in(&program, &folder)) {
        return Err(SystemError::InDownloads);
    }
    let classes = create(HKEY_CURRENT_USER, r"Software\Classes")?;
    let environment = create(HKEY_CURRENT_USER, "Environment")?;
    let result = if on {
        register_in(classes.0, environment.0, &program)
    } else {
        unregister_in(classes.0, environment.0, &program)
    };
    announce();
    result
}

#[cfg(test)]
mod tests {
    use super::{
        Key, PROG_ID, check, create, lies_in, open, read, register_in, set, unregister_in, wide,
        with_folder, without_folder,
    };
    use bracefly_core::system_error::SystemError;
    use std::path::Path;
    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{
        HKEY, KEY_ALL_ACCESS, KEY_READ, REG_EXPAND_SZ, REG_SZ, RegLoadAppKeyW,
    };
    use windows::core::PCWSTR;

    #[test]
    fn the_registry_says_why_it_refuses() {
        assert_eq!(check(ERROR_SUCCESS), Ok(()));
        assert_eq!(check(ERROR_ACCESS_DENIED), Err(SystemError::Denied));
    }

    #[test]
    fn the_path_gains_and_loses_the_folder_once() {
        let folder = r"C:\Programs\Bracefly";
        assert_eq!(with_folder("", folder).as_deref(), Some(folder));
        assert_eq!(
            with_folder(r"C:\a;C:\b", folder).as_deref(),
            Some(r"C:\a;C:\b;C:\Programs\Bracefly")
        );
        assert_eq!(
            with_folder(r"C:\a;", folder).as_deref(),
            Some(r"C:\a;C:\Programs\Bracefly")
        );
        assert_eq!(with_folder(r"C:\a;c:\programs\BRACEFLY\", folder), None);
        assert_eq!(
            without_folder(r"C:\a;c:\programs\Bracefly\;C:\b", folder).as_deref(),
            Some(r"C:\a;C:\b")
        );
        assert_eq!(without_folder(r"C:\a;C:\b", folder), None);
    }

    /// Register and Unregister run against a private hive in a file of the
    /// temporary folder (an application hive, which only this process
    /// sees), never against the user's registry.
    #[test]
    fn register_writes_its_keys_and_unregister_removes_exactly_them() {
        let file = std::env::temp_dir().join(format!(
            "bracefly-register-test-{}.hive",
            std::process::id()
        ));
        let name = wide(file.display().to_string());
        let mut root = HKEY::default();
        // SAFETY: the name ends in a zero; the key is closed by `Key`.
        let error = unsafe {
            RegLoadAppKeyW(
                PCWSTR(name.as_ptr()),
                &raw mut root,
                KEY_ALL_ACCESS.0,
                0,
                None,
            )
        };
        assert_eq!(error, ERROR_SUCCESS);
        let root = Key(root);
        {
            let classes = create(root.0, "Classes").expect("classes");
            let environment = create(root.0, "Environment").expect("environment");
            // What the user has already must stay.
            set(
                environment.0,
                "Path",
                REG_EXPAND_SZ,
                r"%USERPROFILE%\bin;C:\Tools",
            )
            .expect("path");
            set(
                create(classes.0, r".txt\OpenWithProgids").expect("txt").0,
                "Other.Editor",
                REG_SZ,
                "",
            )
            .expect("other editor");
            let program = Path::new(r"C:\Programs\Bracefly\bracefly.exe");
            for _ in 0..2 {
                register_in(classes.0, environment.0, program).expect("register");
            }
            let command = open(
                classes.0,
                r"Applications\bracefly.exe\shell\open\command",
                KEY_READ,
            )
            .expect("command");
            assert_eq!(
                read(command.0, "").map(|(text, _)| text).as_deref(),
                Some(r#""C:\Programs\Bracefly\bracefly.exe" "%1""#)
            );
            drop(command);
            let types = open(
                classes.0,
                r"Applications\bracefly.exe\SupportedTypes",
                KEY_READ,
            )
            .expect("types");
            assert!(read(types.0, ".rs").is_some());
            assert!(read(types.0, ".tsx").is_some());
            drop(types);
            let with = open(classes.0, r".rs\OpenWithProgids", KEY_READ).expect("rs");
            assert!(read(with.0, PROG_ID).is_some());
            drop(with);
            assert_eq!(
                read(environment.0, "Path"),
                Some((
                    r"%USERPROFILE%\bin;C:\Tools;C:\Programs\Bracefly".to_owned(),
                    REG_EXPAND_SZ
                ))
            );
            unregister_in(classes.0, environment.0, program).expect("unregister");
            assert!(open(classes.0, r"Applications\bracefly.exe", KEY_READ).is_none());
            assert!(open(classes.0, PROG_ID, KEY_READ).is_none());
            assert!(open(classes.0, ".rs", KEY_READ).is_none());
            let txt = open(classes.0, r".txt\OpenWithProgids", KEY_READ).expect("txt stays");
            assert!(read(txt.0, "Other.Editor").is_some());
            assert!(read(txt.0, PROG_ID).is_none());
            drop(txt);
            assert_eq!(
                read(environment.0, "Path"),
                Some((r"%USERPROFILE%\bin;C:\Tools".to_owned(), REG_EXPAND_SZ))
            );
        }
        drop(root);
        // The hive and its logs go.
        if let (Some(folder), Some(stem)) = (file.parent(), file.file_name()) {
            let stem = stem.to_string_lossy().into_owned();
            if let Ok(entries) = std::fs::read_dir(folder) {
                for entry in entries.flatten() {
                    if entry.file_name().to_string_lossy().starts_with(&stem) {
                        let _ = std::fs::remove_file(entry.path());
                    }
                }
            }
        }
    }

    /// Every page of the network can put a file among the downloads.
    #[test]
    fn a_program_among_the_downloads_is_known() {
        let place = std::env::temp_dir().join(format!("bracefly-downloads-{}", std::process::id()));
        let inner = place.join("Bracefly");
        std::fs::create_dir_all(&inner).expect("a folder");
        let name = "bracefly.exe";
        let large = std::path::PathBuf::from(place.to_string_lossy().to_uppercase());
        assert!(lies_in(&place.join(name), &large));
        assert!(!lies_in(&inner.join(name), &place));
        assert!(!lies_in(&place.join(name), &place.join("none")));
        std::fs::remove_dir_all(&place).expect("it goes");
    }
}
