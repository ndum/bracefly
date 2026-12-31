//! Newer versions of the editor on Windows: whether the project signed one, whether an
//! installer put this program where it is, and the start of the installer that puts a
//! newer one there.

use std::path::{Path, PathBuf};

use bracefly_core::updates::{Pair, Update};

use crate::win32::{
    BCRYPT_ECCKEY_BLOB, BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_P256_ALG_HANDLE,
    BCRYPT_ECDSA_PUBLIC_P256_MAGIC, BCRYPT_FLAGS, BCRYPT_KEY_HANDLE, BCRYPT_SHA256_ALG_HANDLE,
    BCryptDestroyKey, BCryptHash, BCryptImportKeyPair, BCryptVerifySignature, ERROR_SUCCESS,
    GetCurrentProcess, HKEY_CURRENT_USER, PCWSTR, RRF_RT_REG_SZ, RegGetValueW, w,
};
use crate::{start_alone, wide};

/// Where Windows keeps what the installer of the editor did. The number is that of
/// `scripts/windows-installer.iss`, which never changes.
const INSTALLED: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{7A7C4B81-A320-4D3E-8760-FCADD1AD8FAB}_is1";

/// What an installer of the editor is told when nobody is to be asked anything.
const QUIETLY: [&str; 3] = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"];
/// The same, and what has it start the new version at its end, a word of the script of the
/// installer.
const AND_AGAIN: [&str; 4] = [QUIETLY[0], QUIETLY[1], QUIETLY[2], "/STARTAGAIN=1"];

/// A key of Windows, which goes with this.
struct Key(BCRYPT_KEY_HANDLE);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the key was made here, and nobody else has it.
        let _ = unsafe { BCryptDestroyKey(self.0) };
    }
}

/// Whether `signature` over `data` was made with the secret half of `key`: ECDSA with the
/// curve P-256 and SHA-256.
pub(crate) fn verify(key: &Pair, data: &[u8], signature: &Pair) -> bool {
    let mut blob = Vec::with_capacity(size_of::<BCRYPT_ECCKEY_BLOB>() + key.len());
    // The kind of the key and how many bytes each of its numbers has.
    for number in [BCRYPT_ECDSA_PUBLIC_P256_MAGIC, 32] {
        blob.extend_from_slice(&number.to_ne_bytes());
    }
    blob.extend_from_slice(key);
    let (mut own, mut hash) = (BCRYPT_KEY_HANDLE::default(), [0; 32]);
    // SAFETY: the calls follow the contract of the functions for keys: the blob has the
    // numbers that its head says, the hash has the room that SHA-256 takes, and a key that
    // was made is given back.
    unsafe {
        let made = BCryptImportKeyPair(
            BCRYPT_ECDSA_P256_ALG_HANDLE,
            None,
            BCRYPT_ECCPUBLIC_BLOB,
            &raw mut own,
            &blob,
            0,
        );
        if !made.is_ok() {
            return false;
        }
        let own = Key(own);
        BCryptHash(BCRYPT_SHA256_ALG_HANDLE, data, &mut hash).is_ok()
            && BCryptVerifySignature(own.0, None, &hash, signature, BCRYPT_FLAGS(0)).is_ok()
    }
}

/// Whether the installer put this program where it is, so that a newer one can take its
/// place there. An editor with the rights of an administrator leaves that to the next one
/// without them: what it fetches lies where every program of the user can put something
/// else, and the installer would run with its rights.
pub(crate) fn can_be_updated() -> bool {
    // SAFETY: the pseudo handle of this process, which needs no closing.
    if crate::guard::is_elevated(unsafe { GetCurrentProcess() }) {
        return false;
    }
    let program = std::env::current_exe().ok();
    let folder = program.as_deref().and_then(Path::parent);
    folder.is_some_and(|folder| installed().is_some_and(|place| is_same(folder, &place)))
}

/// Whether two folders are one, whatever their names look like.
fn is_same(one: &Path, other: &Path) -> bool {
    let real = |path: &Path| std::fs::canonicalize(path).ok();
    real(one).is_some_and(|one| real(other) == Some(one))
}

/// The folder into which the installer put the editor.
fn installed() -> Option<PathBuf> {
    let place = wide(INSTALLED);
    let mut text = [0_u16; 1024];
    let mut size = u32::try_from(size_of_val(&text)).ok()?;
    // SAFETY: a read of a text into a buffer of the size that is told.
    let error = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(place.as_ptr()),
            w!("InstallLocation"),
            RRF_RT_REG_SZ,
            None,
            Some(text.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    let end = text.iter().position(|unit| *unit == 0)?;
    let text = String::from_utf16(&text[..end]).ok()?;
    (error == ERROR_SUCCESS && !text.is_empty()).then(|| PathBuf::from(text))
}

/// Starts the installer of `update`, which takes the place of this program once that has
/// ended. It is the last thing that the program does.
pub fn install(update: &Update) {
    let told: &[&str] = if update.starts_again {
        &AND_AGAIN
    } else {
        &QUIETLY
    };
    if let Err(error) = start_alone(&update.file, told) {
        bracefly_core::report!("bracefly: the update could not be started: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::{AND_AGAIN, INSTALLED, is_same, verify};
    use crate::register::APPLICATION;
    use crate::window::CLASS_NAME;
    use bracefly_core::updates::Pair;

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

    /// The script of the installer has the same number and knows the same names.
    #[test]
    fn the_installer_is_the_one_that_is_looked_for() {
        let script = include_str!("../../../scripts/windows-installer.iss");
        let number = script.lines().find_map(|line| line.strip_prefix("AppId={"));
        let number = number.expect("the number of the installer");
        assert!(INSTALLED.ends_with(&format!(r"\{number}_is1")), "{number}");
        let word = AND_AGAIN[3].trim_start_matches('/').trim_end_matches("=1");
        // SAFETY: a name of the program itself, which ends in a zero.
        let class = unsafe { CLASS_NAME.to_string() }.expect("a name");
        for used in [
            format!("{{param:{word}|0}}"),
            format!("FindWindowByClassName('{class}')"),
            format!(r"'Software\Classes\{APPLICATION}'"),
        ] {
            assert!(script.contains(&used), "{used}");
        }
    }

    #[test]
    fn a_folder_is_the_same_whatever_its_name_looks_like() {
        let folder = std::env::temp_dir();
        let spelled = folder.to_string_lossy().to_uppercase() + r"\.\";
        assert!(is_same(&folder, spelled.as_ref()));
        assert!(!is_same(&folder, folder.parent().expect("a folder above")));
        assert!(!is_same(&folder, &folder.join("gone")));
        assert!(!is_same(&folder.join("gone"), &folder.join("gone")));
    }
}
