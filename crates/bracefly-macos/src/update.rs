//! Newer versions of the editor on macOS: whether the project signed one, whether the app
//! lies where a newer one can take its place, and the start of the script that puts it
//! there.

use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::{Command, Stdio};

use bracefly_core::updates::{Pair, Update};
use objc2::rc::autoreleasepool;
use objc2_core_foundation::{CFData, CFDictionary, CFString};
use objc2_foundation::{NSFileManager, NSString};
use objc2_security::{
    SecKey, kSecAttrKeyClass, kSecAttrKeyClassPublic, kSecAttrKeyType,
    kSecAttrKeyTypeECSECPrimeRandom, kSecKeyAlgorithmECDSASignatureMessageRFC4754SHA256,
};

/// Puts the app of a disk image in the place of this one, for the shell of the system.
const SCRIPT: &str = include_str!("update.sh");
/// Where the programs of the system lie that it calls.
const PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

/// Whether `signature` over `data` was made with the secret half of `key`: ECDSA with the
/// curve P-256 and SHA-256.
pub(crate) fn verify(key: &Pair, data: &[u8], signature: &Pair) -> bool {
    // A point that is written out in full begins with this number.
    let mut point = vec![4];
    point.extend_from_slice(key);
    // SAFETY: constants of the framework, which is linked.
    let (names, values) = unsafe {
        let names: [&CFString; 2] = [kSecAttrKeyType, kSecAttrKeyClass];
        let values: [&CFString; 2] = [kSecAttrKeyTypeECSECPrimeRandom, kSecAttrKeyClassPublic];
        (names, values)
    };
    let kind = CFDictionary::from_slices(&names, &values);
    let (data, signature) = (CFData::from_bytes(data), CFData::from_bytes(signature));
    // SAFETY: the dictionary has the names and the values that a key takes, and nobody
    // asks for the reason why something fails.
    unsafe {
        let own = SecKey::with_data(
            &CFData::from_bytes(&point),
            kind.as_ref(),
            std::ptr::null_mut(),
        );
        own.is_some_and(|own| {
            own.verify_signature(
                kSecKeyAlgorithmECDSASignatureMessageRFC4754SHA256,
                &data,
                &signature,
                std::ptr::null_mut(),
            )
        })
    }
}

/// Whether a newer app can take the place of this one: both it and its folder can be
/// changed. An app that runs from its disk image, or from the place where macOS keeps one
/// that was downloaded and never moved, cannot.
pub(crate) fn can_be_updated() -> bool {
    let app = crate::ipc::own_bundle();
    autoreleasepool(|_| {
        app.is_some_and(|app| {
            let files = NSFileManager::defaultManager();
            let is_open = |path: &Path| {
                let path = NSString::from_str(&path.display().to_string());
                files.isWritableFileAtPath(&path)
            };
            app.parent().is_some_and(is_open) && is_open(&app)
        })
    })
}

/// Has the app of `update` take the place of this one once this process has ended. It is
/// the last thing that the program does.
pub fn install(update: &Update) {
    let Some(app) = crate::ipc::own_bundle() else {
        return;
    };
    let own = std::process::id();
    let mut command = put_in_place(&update.file, &app, own, update.starts_again);
    if let Err(error) = command.env("PATH", PATH).spawn() {
        bracefly_core::report!("bracefly: the update could not be started: {error}");
    }
}

/// The script that puts the app in `image` in the place of `app` when the process
/// `process` has ended. It has a group of its own, so that it does not end with this one.
fn put_in_place(image: &Path, app: &Path, process: u32, starts_again: bool) -> Command {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", SCRIPT, "bracefly-update"]);
    command.arg(image).arg(app);
    command.arg(process.to_string());
    command.arg(if starts_again { "1" } else { "0" });
    command.current_dir("/").process_group(0);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

#[cfg(test)]
mod tests {
    use super::{PATH, put_in_place, verify};
    use bracefly_core::updates::Pair;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    /// A key that OpenSSL made for this test, whose other half is gone, and its signature
    /// of [`DATA`].
    const KEY: &str = "3f6ff5e306a6dda2ca5cf4c85086fbd04d3e700ab81daca17abf5dd1d807421d\
                       19c0aa257c46b211872510990236e79601fc6aba9d1bdc3210e34ee2883a76cb";
    const SIGNATURE: &str = "1d9ef76ff336f68a97e88e68d1f641644c886134da110b5a3704849e0c492bf2\
                             f5d2de418792d4fca8775d19be9896f8d16fe20618b83a9c8394805cd5652bcb";
    const DATA: &[u8] = b"the new version";

    fn pair(text: &str) -> Pair {
        let byte = |two: &[u8]| {
            let two = str::from_utf8(two).expect("two digits");
            u8::from_str_radix(two, 16).expect("two digits")
        };
        let bytes: Vec<u8> = text.as_bytes().chunks(2).map(byte).collect();
        bytes.try_into().expect("64 bytes")
    }

    #[test]
    fn only_what_the_key_signed_is_taken() {
        let (key, signature) = (pair(KEY), pair(SIGNATURE));
        assert!(verify(&key, DATA, &signature));
        assert!(!verify(&key, b"the new versiom", &signature));
        assert!(!verify(&key, b"", &signature));
        // Any bit of the signature or of the key that is another one.
        for at in [0, 31, 32, 63] {
            let (mut other, mut foreign) = (signature, key);
            other[at] ^= 1;
            foreign[at] ^= 1;
            assert!(!verify(&key, DATA, &other), "{at}");
            assert!(!verify(&foreign, DATA, &signature), "{at}");
        }
        // Numbers that no signature has, by which careless programs were fooled.
        assert!(!verify(&key, DATA, &[0; 64]));
        assert!(!verify(&[0; 64], DATA, &[0; 64]));
        assert!(!verify(&[0xFF; 64], DATA, &signature));
    }

    /// Runs a program of the system.
    fn run(program: &str, arguments: &[&Path]) {
        let done = Command::new(program).args(arguments).output();
        let done = done.expect("a program");
        let told = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "{program}: {told}");
    }

    /// An app that says `text` in one of its files, signed as a build of one's own is.
    fn app(place: &Path, text: &str) -> PathBuf {
        let app = place.join("Bracefly.app");
        let contents = app.join("Contents");
        for folder in ["MacOS", "Resources"] {
            fs::create_dir_all(contents.join(folder)).expect("a folder");
        }
        let entries = [
            ("CFBundleExecutable", "bracefly"),
            ("CFBundleIdentifier", "local.bracefly.test"),
            ("CFBundlePackageType", "APPL"),
        ];
        let entry = |(key, value)| format!("<key>{key}</key><string>{value}</string>");
        let entries = entries.map(entry).concat();
        let plist = format!("<plist version=\"1.0\"><dict>{entries}</dict></plist>");
        fs::write(contents.join("Info.plist"), plist).expect("a file");
        fs::write(contents.join("Resources/text"), text).expect("a file");
        fs::copy("/usr/bin/true", contents.join("MacOS/bracefly")).expect("a program");
        let options = ["--force", "--sign", "-"].map(Path::new);
        run("/usr/bin/codesign", &[&options[..], &[&app]].concat());
        app
    }

    /// The programs of the system do it all; only the question whether an editor runs has
    /// another answer than on a computer where one does.
    #[test]
    #[ignore = "makes a disk image and mounts it"]
    fn an_app_takes_the_place_of_another_one() {
        let place = std::env::temp_dir().join(format!("bracefly update '{}'", std::process::id()));
        let _ = fs::remove_dir_all(&place);
        let (images, programs) = (place.join("image"), place.join("programs"));
        for folder in [&images, &programs, &place.join("own")] {
            fs::create_dir_all(folder).expect("a folder");
        }
        fs::write(programs.join("pgrep"), "#!/bin/sh\nexit 1\n").expect("a file");
        run("/bin/chmod", &[Path::new("755"), &programs.join("pgrep")]);
        app(&images, "new");
        let own = app(&place.join("own"), "old");
        let image = place.join("Bracefly.dmg");
        let source = [Path::new("create"), Path::new("-srcfolder"), &images];
        let kind = ["-quiet", "-fs", "APFS", "-format", "ULMO"].map(Path::new);
        run(
            "/usr/bin/hdiutil",
            &[&source[..], &kind, &[&image]].concat(),
        );
        let mut ended = Command::new("/usr/bin/true").spawn().expect("a process");
        let process = ended.id();
        ended.wait().expect("its end");
        let path = format!("{}:{PATH}", programs.display());
        let says = || fs::read_to_string(own.join("Contents/Resources/text")).expect("a file");
        let put = |image: &Path| {
            let mut command = put_in_place(image, &own, process, false);
            let done = command.env("PATH", &path).status().expect("the shell");
            assert!(done.success());
            let left = fs::read_dir(place.join("own")).expect("a folder").count();
            assert_eq!(left, 1, "nothing but the app stays");
            says()
        };
        // Where the image is no image the old one stays.
        assert_eq!(put(&programs.join("pgrep")), "old");
        assert_eq!(put(&image), "new");
        fs::remove_dir_all(&place).expect("gone");
    }
}
