//! The shells that a terminal can have on Windows: the newer PowerShell and the
//! one of Windows, the command prompt, the bash of Git, and the Linux systems
//! of WSL. Each has the same name in every language, because the settings file
//! keeps it.

use std::ffi::OsString;
use std::path::PathBuf;

use bracefly_core::terminal::Shell;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};

use crate::register;

/// Where the newer PowerShell can be, each below the folder that a variable
/// names: from its installer, from the Store, from .NET and from Scoop.
const POWER_SHELL: [(&str, &str); 4] = [
    ("ProgramFiles", r"PowerShell\7\pwsh.exe"),
    ("LOCALAPPDATA", r"Microsoft\WindowsApps\pwsh.exe"),
    ("USERPROFILE", r".dotnet\tools\pwsh.exe"),
    ("USERPROFILE", r"scoop\shims\pwsh.exe"),
];

/// Where the shells of Windows are, below its folder.
const WINDOWS_POWER_SHELL: &str = r"System32\WindowsPowerShell\v1.0\powershell.exe";
const COMMAND_PROMPT: &str = r"System32\cmd.exe";
const LINUX: &str = r"System32\wsl.exe";

/// The keys in which Git and WSL note what is installed.
const GIT: &str = r"SOFTWARE\GitForWindows";
const DISTRIBUTIONS: &str = r"Software\Microsoft\Windows\CurrentVersion\Lxss";

/// How the systems of WSL begin that other programs keep for themselves.
const OF_PROGRAMS: [&str; 2] = ["docker-desktop", "rancher-desktop"];

/// The shells of this computer, the one that most people want first.
pub(crate) fn all() -> Vec<Shell> {
    let below = |(variable, path): (&str, &str)| {
        let folder = PathBuf::from(std::env::var_os(variable)?);
        let program = folder.join(path);
        // What the Store installs cannot be opened as a file, but it is there.
        program.symlink_metadata().is_ok().then_some(program)
    };
    let of_windows = |path: &'static str| below(("SystemRoot", path));
    let git = || {
        let bash = PathBuf::from(folder_of_git()?).join(r"bin\bash.exe");
        bash.is_file().then_some(bash)
    };
    let shell = |name: &str, program: Option<PathBuf>, arguments: &[&str]| {
        Some(Shell {
            name: name.to_owned(),
            program: program?,
            arguments: arguments.iter().map(OsString::from).collect(),
        })
    };
    let newer = POWER_SHELL.into_iter().find_map(below);
    let known = [
        shell("PowerShell", newer, &["-NoLogo"]),
        shell(
            "Windows PowerShell",
            of_windows(WINDOWS_POWER_SHELL),
            &["-NoLogo"],
        ),
        shell("cmd", of_windows(COMMAND_PROMPT), &[]),
        shell("Git Bash", git(), &["--login", "-i"]),
    ];
    let linux = distributions().into_iter().filter_map(|name| {
        let program = of_windows(LINUX);
        shell(&name, program, &["--distribution", &name])
    });
    known.into_iter().flatten().chain(linux).collect()
}

/// The folder of Git for Windows, for all users or for this one.
fn folder_of_git() -> Option<String> {
    let folder = |root| {
        let key = register::open(root, GIT, KEY_READ)?;
        Some(register::read(key.0, "InstallPath")?.0)
    };
    folder(HKEY_LOCAL_MACHINE).or_else(|| folder(HKEY_CURRENT_USER))
}

/// The names of the Linux systems of this user.
fn distributions() -> Vec<String> {
    let names = register::keys_below(HKEY_CURRENT_USER, DISTRIBUTIONS).into_iter();
    let name = |key: String| {
        let path = format!(r"{DISTRIBUTIONS}\{key}");
        let key = register::open(HKEY_CURRENT_USER, &path, KEY_READ)?;
        Some(register::read(key.0, "DistributionName")?.0)
    };
    let is_of_user = |name: &String| !OF_PROGRAMS.iter().any(|own| name.starts_with(own));
    names.filter_map(name).filter(is_of_user).collect()
}

#[cfg(test)]
mod tests {
    use super::all;

    #[test]
    fn the_shells_are_there_each_with_its_own_name() {
        let shells = all();
        let names: Vec<&str> = shells.iter().map(|shell| &*shell.name).collect();
        // These two come with Windows.
        assert!(names.contains(&"Windows PowerShell") && names.contains(&"cmd"));
        for (index, shell) in shells.iter().enumerate() {
            assert!(!names[..index].contains(&&*shell.name), "{shell:?}");
            assert!(shell.program.is_absolute(), "{shell:?}");
            assert!(shell.program.symlink_metadata().is_ok(), "{shell:?}");
        }
    }
}
