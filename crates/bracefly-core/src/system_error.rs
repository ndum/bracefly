//! Why the system did not do something, in the words of the interface. Windows
//! has its messages in its own language and Rust those of macOS in English,
//! whatever language the interface has. So the usual reasons have words here,
//! and only a rare one keeps those of the system, with its number to look it
//! up.

use std::borrow::Cow;
use std::io::{self, ErrorKind};
use std::path::PathBuf;

use crate::ui::Language;

/// Why the system did not do something. It is told in the language that the
/// interface has at that moment, which can have changed since it happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SystemError {
    /// Nothing lies there.
    Missing,
    /// The system does not let the user do it.
    Denied,
    /// Something lies there already.
    Exists,
    /// Another program has the file open and lets nobody else change it.
    InUse,
    /// Neither the disk nor what the user may fill of it has room left.
    Full,
    /// Nothing can be written on the disk.
    WriteProtected,
    /// The system has no such names.
    InvalidName,
    /// A folder lies there, or something else that is no file.
    NoFile,
    /// The computer with the file, or the server, does not answer.
    Unreachable,
    /// The server does not prove that it is the one that was meant.
    Untrusted,
    /// It needs more memory than there is.
    Memory,
    /// The system or the user gave it up before its end.
    Cancelled,
    /// A file of somebody else has this place.
    Taken(PathBuf),
    /// The program lies among the downloads, where any other file can come beside it.
    InDownloads,
    /// Another reason in the words of the system, without a full stop, and
    /// its number if it has one.
    Other(String, Option<i32>),
}

/// Whether `code` is one of Windows for a file that another program has open:
/// a sharing violation, a lock on a part of it, a file that cannot be taken
/// away for its replacement, and one that is mapped into memory. Rust has no
/// kind for them.
const fn is_in_use(code: i32) -> bool {
    cfg!(windows) && matches!(code, 32 | 33 | 1175 | 1224)
}

/// Whether `code` is the one of Windows for what the user cancelled.
const fn is_cancelled(code: i32) -> bool {
    cfg!(windows) && code == 1223
}

impl SystemError {
    /// The reason that `words` give, which some service of the system wrote.
    #[must_use]
    pub fn told(words: &str) -> Self {
        Self::Other(words.trim().trim_end_matches('.').to_owned(), None)
    }

    /// The reason in `language`, for the end of a sentence after a colon and
    /// without the full stop.
    #[must_use]
    pub fn message(&self, language: Language) -> Cow<'_, str> {
        let (english, german) = match self {
            Self::Missing => ("not found", "nicht gefunden"),
            Self::Denied => ("access denied", "Zugriff verweigert"),
            Self::Exists => ("already exists", "ist bereits vorhanden"),
            Self::InUse => (
                "in use by another program",
                "wird von einem anderen Programm verwendet",
            ),
            Self::Full => (
                "no space left on the disk",
                "kein Speicherplatz auf dem Datenträger",
            ),
            Self::WriteProtected => (
                "the disk is write-protected",
                "Der Datenträger ist schreibgeschützt",
            ),
            Self::InvalidName => (
                "the name is invalid or too long",
                "Der Name ist ungültig oder zu lang",
            ),
            Self::NoFile => ("not a file", "keine Datei"),
            Self::Unreachable => (
                "the network or the server is not reachable",
                "Das Netzwerk oder der Server ist nicht erreichbar",
            ),
            Self::Untrusted => (
                "the certificate of the server is not trusted",
                "Das Zertifikat des Servers ist nicht vertrauenswürdig",
            ),
            Self::Memory => ("not enough memory", "nicht genügend Arbeitsspeicher"),
            Self::Cancelled => (
                "the operation was cancelled",
                "Der Vorgang wurde abgebrochen",
            ),
            Self::Taken(path) => {
                let path = path.display();
                return Cow::Owned(match language {
                    Language::English => {
                        format!("{path} already exists and was not created by Bracefly")
                    }
                    Language::German | Language::SwissGerman => {
                        format!(
                            "{path} ist bereits vorhanden und wurde nicht von Bracefly erstellt"
                        )
                    }
                });
            }
            Self::InDownloads => (
                "the program is in the Downloads folder and must first be moved to a folder of \
                 its own",
                "Das Programm liegt im Ordner für Downloads und muss zuerst in einen eigenen \
                 Ordner verschoben werden",
            ),
            Self::Other(words, None) => return Cow::Borrowed(words),
            Self::Other(words, Some(code)) => {
                let error = language.pick("error", "Fehler");
                return Cow::Owned(format!("{words} ({error} {code})"));
            }
        };
        language.pick(english, german)
    }

    /// `start`, which ends with a colon, and then the reason in `language`.
    #[must_use]
    pub fn after(&self, start: &str, language: Language) -> String {
        format!("{start} {}.", self.message(language))
    }
}

impl From<&io::Error> for SystemError {
    fn from(error: &io::Error) -> Self {
        let code = error.raw_os_error();
        match error.kind() {
            _ if code.is_some_and(is_in_use) => Self::InUse,
            _ if code.is_some_and(is_cancelled) => Self::Cancelled,
            ErrorKind::NotFound => Self::Missing,
            ErrorKind::PermissionDenied => Self::Denied,
            ErrorKind::AlreadyExists => Self::Exists,
            ErrorKind::ResourceBusy | ErrorKind::ExecutableFileBusy => Self::InUse,
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Self::Full,
            ErrorKind::ReadOnlyFilesystem => Self::WriteProtected,
            ErrorKind::InvalidFilename => Self::InvalidName,
            ErrorKind::IsADirectory => Self::NoFile,
            ErrorKind::HostUnreachable
            | ErrorKind::NetworkUnreachable
            | ErrorKind::NetworkDown
            | ErrorKind::TimedOut => Self::Unreachable,
            ErrorKind::OutOfMemory => Self::Memory,
            _ => {
                let words = error.to_string();
                // Rust puts the number behind the words of the system.
                let number = code.map(|code| format!(" (os error {code})"));
                let own = number.and_then(|number| words.strip_suffix(&number).map(str::to_owned));
                match Self::told(own.as_deref().unwrap_or(&words)) {
                    Self::Other(words, _) if own.is_some() => Self::Other(words, code),
                    other => other,
                }
            }
        }
    }
}

impl From<io::Error> for SystemError {
    fn from(error: io::Error) -> Self {
        Self::from(&error)
    }
}

#[cfg(test)]
mod tests {
    use super::SystemError;
    use crate::ui::Language;
    use std::io::{Error, ErrorKind};

    /// What the interface says of `error` in English and in both spellings of
    /// German.
    fn said(error: &Error) -> [String; 3] {
        let error = SystemError::from(error);
        [Language::English, Language::German, Language::SwissGerman]
            .map(|language| error.message(language).into_owned())
    }

    #[test]
    fn the_usual_reasons_have_words_in_each_language() {
        let told = |kind: ErrorKind| {
            let [english, german, swiss] = said(&Error::from(kind));
            assert_eq!(german.replace('ß', "ss"), swiss);
            assert_ne!(english, german);
            (english, german)
        };
        let both = |english: &str, german: &str| (english.to_owned(), german.to_owned());
        let missing = both("not found", "nicht gefunden");
        assert_eq!(told(ErrorKind::NotFound), missing);
        let denied = both("access denied", "Zugriff verweigert");
        assert_eq!(told(ErrorKind::PermissionDenied), denied);
        let exists = both("already exists", "ist bereits vorhanden");
        assert_eq!(told(ErrorKind::AlreadyExists), exists);
        let in_use = both(
            "in use by another program",
            "wird von einem anderen Programm verwendet",
        );
        assert_eq!(told(ErrorKind::ResourceBusy), in_use);
        assert_eq!(told(ErrorKind::ExecutableFileBusy), in_use);
        let full = both(
            "no space left on the disk",
            "kein Speicherplatz auf dem Datenträger",
        );
        assert_eq!(told(ErrorKind::StorageFull), full);
        assert_eq!(told(ErrorKind::QuotaExceeded), full);
        let protected = both(
            "the disk is write-protected",
            "Der Datenträger ist schreibgeschützt",
        );
        assert_eq!(told(ErrorKind::ReadOnlyFilesystem), protected);
        let name = both(
            "the name is invalid or too long",
            "Der Name ist ungültig oder zu lang",
        );
        assert_eq!(told(ErrorKind::InvalidFilename), name);
        let network = both(
            "the network or the server is not reachable",
            "Das Netzwerk oder der Server ist nicht erreichbar",
        );
        for kind in [
            ErrorKind::HostUnreachable,
            ErrorKind::NetworkUnreachable,
            ErrorKind::NetworkDown,
            ErrorKind::TimedOut,
        ] {
            assert_eq!(told(kind), network);
        }
        let memory = both("not enough memory", "nicht genügend Arbeitsspeicher");
        assert_eq!(told(ErrorKind::OutOfMemory), memory);
        let cancelled = SystemError::Cancelled;
        assert_eq!(
            cancelled.message(Language::English),
            "the operation was cancelled"
        );
        assert_eq!(
            cancelled.message(Language::German),
            "Der Vorgang wurde abgebrochen"
        );
        // The place of a file is told with its path.
        let taken = SystemError::Taken("bin/bracefly".into());
        assert_eq!(
            taken.message(Language::English),
            "bin/bracefly already exists and was not created by Bracefly"
        );
        assert_eq!(
            taken.message(Language::German),
            "bin/bracefly ist bereits vorhanden und wurde nicht von Bracefly erstellt"
        );
    }

    #[test]
    fn a_rare_reason_keeps_the_words_of_the_system_and_its_number() {
        // Neither system has words of ours for "too many open files".
        let code = if cfg!(windows) { 4 } else { 24 };
        let error = Error::from_raw_os_error(code);
        let full = error.to_string();
        let words = full
            .strip_suffix(&format!(" (os error {code})"))
            .expect("Rust writes the number at the end")
            .trim_end_matches('.');
        assert!(!words.is_empty());
        let german = format!("{words} (Fehler {code})");
        assert_eq!(
            said(&error),
            [format!("{words} (error {code})"), german.clone(), german]
        );
        // One without a number has its words alone, in every language.
        let own = Error::other("Something else.\r\n");
        assert_eq!(said(&own), ["Something else"; 3]);
        // A number that is not that of the system stays a part of them.
        let odd = Error::other("Odd (os error 7)");
        assert_eq!(said(&odd), ["Odd (os error 7)"; 3]);
    }

    /// The numbers of Windows that Rust has no kind for.
    #[cfg(windows)]
    #[test]
    fn windows_tells_of_a_file_in_use_by_number() {
        let of = |code: i32| SystemError::from(Error::from_raw_os_error(code));
        for code in [32, 33, 170, 1175, 1224] {
            assert_eq!(of(code), SystemError::InUse, "{code}");
        }
        assert_eq!(of(1223), SystemError::Cancelled);
        assert_eq!(of(2), SystemError::Missing);
        assert_eq!(of(3), SystemError::Missing);
        assert_eq!(of(5), SystemError::Denied);
        assert_eq!(of(8), SystemError::Memory);
        assert_eq!(of(19), SystemError::WriteProtected);
        assert_eq!(of(80), SystemError::Exists);
        assert_eq!(of(112), SystemError::Full);
        assert_eq!(of(123), SystemError::InvalidName);
        assert_eq!(of(183), SystemError::Exists);
        assert_eq!(of(206), SystemError::InvalidName);
        assert_eq!(of(1231), SystemError::Unreachable);
    }
}
