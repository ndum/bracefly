//! Registering Bracefly for the user on macOS. Register puts the command line
//! tool, a script that runs the program in the bundle, into `/usr/local/bin`,
//! where VS Code and Zed put their commands too; when the user may not write
//! there, macOS asks for an administrator's password through `osascript`, as
//! both do. Unregister removes the script when it is Bracefly's. Open with
//! comes from the bundle's document types and needs no step.

use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use bracefly_core::system_error::SystemError;

/// The folder of the command, in every terminal's Path.
const FOLDER: &str = "/usr/local/bin";
/// What marks the script as Bracefly's. Scripts of earlier builds have the numbers
/// behind it.
const MARK: &str = "# Bracefly's command line tool";

/// What registering did.
pub(crate) enum Outcome {
    /// The change is made.
    Done,
    /// The user cancelled the system's question for a password.
    Cancelled,
}

/// `text` in single quotes for the shell.
fn shell_quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// The script that runs `program` with the arguments it gets.
fn script(program: &Path) -> String {
    format!(
        "#!/bin/sh\n{MARK}: runs the program in the bundle.\nexec {} \"$@\"\n",
        shell_quoted(&program.display().to_string())
    )
}

/// The shell command that makes `text` the program at `target`. The text stands in the
/// command itself: other programs of the user could change a file while they are asked for
/// the password. What lies at the target goes first, because it can be a link to another
/// file.
fn placing(text: &str, target: &Path) -> String {
    let quoted = |path: &Path| shell_quoted(&path.display().to_string());
    let folder = target.parent().map(quoted).unwrap_or_default();
    let (text, target) = (shell_quoted(text), quoted(target));
    format!(
        "/bin/mkdir -p {folder} && /bin/rm -f {target} && /usr/bin/printf %s {text} > {target} && \
         /bin/chmod 755 {target}"
    )
}

/// What AppleScript runs for the shell command `command`.
fn apple_script(command: &str) -> String {
    let escaped = command.replace('\\', r"\\").replace('"', "\\\"");
    format!("do shell script \"{escaped}\"")
}

/// Runs the shell command `command` with an administrator's rights, which
/// macOS asks the user for.
fn as_administrator(command: &str) -> Result<Outcome, SystemError> {
    let output = Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(apple_script(command) + " with administrator privileges")
        .output()?;
    if output.status.success() {
        return Ok(Outcome::Done);
    }
    let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    // osascript reports a cancelled password dialog as error -128.
    if message.contains("-128") {
        Ok(Outcome::Cancelled)
    } else {
        Err(SystemError::told(&message))
    }
}

/// Whether a file with these `bytes` is the script of the editor. A program of somebody
/// else need not be a text.
fn is_own(bytes: &[u8]) -> bool {
    bytes.starts_with(b"#!")
        && bytes
            .windows(MARK.len())
            .any(|part| part == MARK.as_bytes())
}

/// Puts the command line tool for this program into [`FOLDER`], or with `on`
/// false removes it.
pub(crate) fn set_registered(on: bool) -> Result<Outcome, SystemError> {
    let target = Path::new(FOLDER).join("bracefly");
    match std::fs::read(&target) {
        Ok(bytes) if is_own(&bytes) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {
            if !on {
                return Ok(Outcome::Done);
            }
        }
        // What cannot be read is not the editor's either.
        _ => return Err(SystemError::Taken(target)),
    }
    if !on {
        return match std::fs::remove_file(&target) {
            Ok(()) => Ok(Outcome::Done),
            Err(error) if error.kind() == ErrorKind::PermissionDenied => {
                let target = shell_quoted(&target.display().to_string());
                as_administrator(&format!("/bin/rm -f {target}"))
            }
            Err(error) => Err(error.into()),
        };
    }
    let program = std::env::current_exe()?;
    let text = script(&program);
    let written = std::fs::write(&target, &text)
        .and_then(|()| std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755)));
    match written {
        Ok(()) => Ok(Outcome::Done),
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::PermissionDenied | ErrorKind::NotFound
            ) =>
        {
            as_administrator(&placing(&text, &target))
        }
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::{MARK, apple_script, is_own, placing, script, shell_quoted};
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::Path;
    use std::process::Command;

    #[test]
    fn the_script_runs_the_program_in_the_bundle_with_its_arguments() {
        assert_eq!(shell_quoted("it's"), r"'it'\''s'");
        let text = script(Path::new(
            "/Applications/Bracefly.app/Contents/MacOS/bracefly",
        ));
        assert!(text.starts_with("#!/bin/sh\n"));
        assert!(text.contains(MARK) && is_own(text.as_bytes()));
        for other in [
            &b"\xCF\xFA\xED\xFE\0"[..],
            b"#!/bin/sh\n",
            b"",
            MARK.as_bytes(),
        ] {
            assert!(!is_own(other));
        }
        assert!(
            text.ends_with("exec '/Applications/Bracefly.app/Contents/MacOS/bracefly' \"$@\"\n")
        );
    }

    /// As an administrator would do it, without being one.
    #[test]
    fn the_script_comes_whole_through_apple_script_and_the_shell() {
        let folder = std::env::temp_dir().join(format!("bracefly-it's-{}", std::process::id()));
        fs::create_dir_all(folder.join("bin")).expect("a folder");
        let (target, other) = (folder.join("bin/bracefly"), folder.join("mine"));
        fs::write(&other, "mine").expect("a file");
        std::os::unix::fs::symlink(&other, &target).expect("a link");
        let text = script(Path::new(r#"/Applications/A "b" \n $c `d` %s/it's"#));
        for target in [&target, &folder.join("new/bracefly")] {
            let command = apple_script(&placing(&text, target));
            let run = Command::new("/usr/bin/osascript")
                .args(["-e", &command])
                .output();
            let run = run.expect("a part of macOS");
            assert!(run.status.success(), "{run:?}");
            assert_eq!(fs::read_to_string(target).expect("the script"), text);
            let data = target.symlink_metadata().expect("the script");
            assert!(data.is_file());
            assert_eq!(data.permissions().mode() & 0o777, 0o755);
        }
        assert_eq!(fs::read_to_string(&other).expect("the file"), "mine");
        fs::remove_dir_all(&folder).expect("the folder goes");
    }
}
