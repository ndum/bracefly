//! Newer versions of the editor: what the project says of its newest release, and how a
//! build knows that this and the file of the release come from the project.
//!
//! The description of a release is a small text beside its files:
//!
//! ```text
//! <the signature of all that follows>
//! version = "1.2.3"
//!
//! [windows-x64]
//! file = "Bracefly-1.2.3-x64-Setup.exe"
//! signature = "<the signature of that file>"
//! ```
//!
//! A signature is one of ECDSA with the curve P-256 and SHA-256, 64 bytes in Base64, made
//! with the secret half of the project's key. A build for a release has the other half, so
//! the server and the way to it need not be trusted: what somebody else put there fits no
//! signature, and an older release has a lower number. A build of one's own has neither the
//! address nor the key and never looks.

use std::fmt;
use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use crate::facts::Build;
use crate::pictures::from_base64;
use crate::system_error::SystemError;
use crate::toml::{self, Value};
use crate::ui::Language;
use crate::web::{Asker, Request, is_own};

/// The public half of a key or a signature: two numbers of 32 bytes, one after the other,
/// each with its highest byte first.
pub type Pair = [u8; 64];

/// Whether a signature over some data was made with the secret half of a key. The layer of
/// the system says so.
pub type Verifier = fn(key: &Pair, data: &[u8], signature: &Pair) -> bool;

/// What a release has for this system, as its description calls it.
const SYSTEM: &str = if cfg!(target_os = "macos") {
    "macos-arm64"
} else {
    "windows-x64"
};

/// The longest name of a file of a release.
const LONGEST_NAME: usize = 100;

/// What takes the place of the program once that has ended.
#[derive(Debug)]
pub struct Update {
    /// The installer or the disk image, which the project signed.
    pub file: PathBuf,
    /// Whether the new version starts then.
    pub starts_again: bool,
    /// The same file, open since it was looked at. On Windows nobody puts another one in its
    /// place meanwhile.
    _held: File,
}

impl Update {
    /// The one in `file`, whose content `is_whole` has to take for that of the release.
    pub(crate) fn of(
        file: &Path,
        starts_again: bool,
        is_whole: impl FnOnce(&[u8]) -> bool,
    ) -> Option<Self> {
        let mut options = File::options();
        options.read(true);
        #[cfg(windows)]
        {
            /// Others may read it, as Windows does to start it, and nothing else.
            const FILE_SHARE_READ: u32 = 1;
            std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, FILE_SHARE_READ);
        }
        let mut held = options.open(file).ok()?;
        let mut data = Vec::new();
        held.read_to_end(&mut data).ok()?;
        is_whole(&data).then(|| Self {
            file: file.to_path_buf(),
            starts_again,
            _held: held,
        })
    }
}

/// A version, such as 1.2.3.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Version([u32; 3]);

impl Version {
    /// The one that `text` names; `None` for anything but three numbers.
    pub(crate) fn of(text: &str) -> Option<Self> {
        let mut parts = text.split('.').map(|part| {
            let is_number = part.bytes().all(|own| own.is_ascii_digit());
            is_number.then(|| part.parse().ok())?
        });
        let own = [parts.next()??, parts.next()??, parts.next()??];
        parts.next().is_none().then_some(Self(own))
    }

    /// That of this program.
    pub(crate) fn own() -> Self {
        Self::of(crate::VERSION).unwrap_or_default()
    }
}

impl fmt::Display for Version {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [first, second, third] = self.0;
        write!(to, "{first}.{second}.{third}")
    }
}

/// Why nothing is known of a newer version, or why it is not there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Fault {
    /// The server did not answer.
    Unreached(SystemError),
    /// It answered with this number.
    Refused(u16),
    /// What came is not from the project, or is no release for this system.
    Foreign,
    /// The file could not be kept.
    NotKept(SystemError),
}

impl Fault {
    /// It in `language`, as a sentence without its end.
    pub(crate) fn message(&self, language: Language) -> String {
        match self {
            Self::Unreached(error) => {
                // It stands behind a colon elsewhere.
                let text = error.message(language);
                let mut letters = text.chars();
                let first = letters.next().into_iter().flat_map(char::to_uppercase);
                first.chain(letters).collect()
            }
            Self::Refused(status) => {
                let words = language.pick("The server responded with", "Der Server antwortete mit");
                format!("{words} {status}")
            }
            Self::Foreign => {
                let words = language.pick(
                    "The signature of the update is invalid",
                    "Die Signatur des Updates ist ungültig",
                );
                words.into_owned()
            }
            Self::NotKept(error) => {
                let words = language.pick(
                    "The update could not be saved",
                    "Das Update konnte nicht gespeichert werden",
                );
                error.after(&format!("{words}:"), language)
            }
        }
    }
}

/// Where a build for a release finds newer ones, and the key that they are signed with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Source {
    host: String,
    /// Whether the connection is not encrypted, as only one to this computer can be.
    is_plain: bool,
    /// The folder with the files of the newest release, and the name of its description.
    folder: String,
    name: String,
    key: Pair,
}

impl Source {
    /// That of `build`; `None` for one that looks nowhere.
    pub(crate) fn of(build: &Build) -> Option<Self> {
        let (scheme, rest) = build.updates.split_once("://")?;
        let is_plain = match scheme {
            "https" => false,
            "http" => true,
            _ => return None,
        };
        let (host, path) = rest.split_at(rest.find('/')?);
        let (folder, name) = path.rsplit_once('/')?;
        // Without encryption only this computer is asked, which tries an update out.
        let request = Request::of(host, is_plain, path)?;
        if is_plain && !is_own(&request.host) {
            return None;
        }
        Some(Self {
            host: host.to_owned(),
            is_plain,
            folder: folder.to_owned(),
            name: name.to_owned(),
            key: pair(build.key)?,
        })
    }

    /// The file `name` of the newest release, for a thread.
    fn file(&self, name: &str, ask: &Asker) -> Result<Vec<u8>, Fault> {
        let path = format!("{}/{name}", self.folder);
        let request = Request::of(&self.host, self.is_plain, &path).ok_or(Fault::Foreign)?;
        // The files of a release lie on another server than its page. Nothing that is sent
        // is a secret, and what comes is checked.
        let request = request.with("User-Agent", "Bracefly").following();
        let answer = ask(&request).map_err(Fault::Unreached)?;
        if answer.status == 200 {
            Ok(answer.body)
        } else {
            Err(Fault::Refused(answer.status))
        }
    }

    /// The newest release for this system when it is newer than `own`, for a thread.
    pub(crate) fn newer(
        &self,
        own: Version,
        ask: &Asker,
        verify: Verifier,
    ) -> Result<Option<Release>, Fault> {
        let text = self.file(&self.name, ask)?;
        let release = self.read(&text, verify).ok_or(Fault::Foreign)?;
        Ok(Some(release).filter(|release| release.version > own))
    }

    /// The release that `text` describes, when the project signed it.
    fn read(&self, text: &[u8], verify: Verifier) -> Option<Release> {
        let end = text.iter().position(|own| *own == b'\n')?;
        let (first, rest) = (&text[..end], &text[end + 1..]);
        let signature = pair(std::str::from_utf8(first).ok()?)?;
        if !verify(&self.key, rest, &signature) {
            return None;
        }
        let table = toml::parse(std::str::from_utf8(rest).ok()?).ok()?;
        let of = |table: &toml::Table, wanted: &str| {
            let mut entries = table.iter();
            let found = entries.find(|(name, _)| name == wanted);
            found.map(|(_, value)| value.clone())
        };
        let Some(Value::String(version)) = of(&table, "version") else {
            return None;
        };
        let Some(Value::Table(own)) = of(&table, SYSTEM) else {
            return None;
        };
        let (Some(Value::String(file)), Some(Value::String(signature))) =
            (of(&own, "file"), of(&own, "signature"))
        else {
            return None;
        };
        let version = Version::of(&version)?;
        let signature = pair(&signature)?;
        is_plain_name(&file).then_some(Release {
            version,
            file,
            signature,
        })
    }

    /// The file of `release`, for a thread.
    pub(crate) fn fetched(
        &self,
        release: &Release,
        ask: &Asker,
        verify: Verifier,
    ) -> Result<Vec<u8>, Fault> {
        let data = self.file(&release.file, ask)?;
        if self.is_of(release, &data, verify) {
            Ok(data)
        } else {
            Err(Fault::Foreign)
        }
    }

    /// The address of the page of the newest release, for whoever puts it in place alone.
    /// Its files lie in a folder below it.
    pub(crate) fn page(&self) -> String {
        let scheme = if self.is_plain { "http" } else { "https" };
        let page = self.folder.strip_suffix("/download");
        format!("{scheme}://{}{}", self.host, page.unwrap_or(&self.folder))
    }

    /// Whether `data` is the file of `release`.
    pub(crate) fn is_of(&self, release: &Release, data: &[u8], verify: Verifier) -> bool {
        verify(&self.key, data, &release.signature)
    }
}

/// A release of the editor for this system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Release {
    pub(crate) version: Version,
    /// The name of its file.
    pub(crate) file: String,
    signature: Pair,
}

/// The key or the signature that `text` has in Base64.
fn pair(text: &str) -> Option<Pair> {
    from_base64(text.as_bytes())?.try_into().ok()
}

/// Whether `name` can only be the name of a file: it leads nowhere and shows as it is.
fn is_plain_name(name: &str) -> bool {
    let is_plain = |own: u8| own.is_ascii_alphanumeric() || b"-_.".contains(&own);
    let is_short = (1..=LONGEST_NAME).contains(&name.len());
    is_short && !name.starts_with('.') && !name.ends_with('.') && name.bytes().all(is_plain)
}

#[cfg(test)]
pub(crate) mod tests;
