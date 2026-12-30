//! Paths and links that somebody else wrote. A folder can come from anybody, and so can
//! the paths in its files and the links that lie in it.
//!
//! Windows signs in by itself at every computer that it is asked for a file, and that
//! computer can try passwords against what it gets. So nothing is asked for on another one
//! only because a file or a link of a folder names it. The folder itself can lie on
//! another one, because the user opened it there, and what it names on the same one is
//! asked for as well.

use std::fs::{self, DirEntry, Metadata};
use std::io::{ErrorKind, Read as _};
use std::path::{Component, Path, PathBuf, Prefix};

/// The largest file that is read for what it says of a project, in bytes.
const MOST: u64 = 16 << 20;
/// The most links that are followed for one path.
const LINKS: usize = 40;

const fn is_slash(sign: char) -> bool {
    matches!(sign, '/' | '\\')
}

/// The names in `path` between its slashes.
fn names(path: &str) -> impl Iterator<Item = &str> {
    path.split(is_slash).filter(|name| !name.is_empty())
}

/// Whether `path`, as somebody wrote it, leads to another computer or to a device:
/// `\\server\share` with either kind of slash, also behind `\\?\` or `\??\`, by which the
/// names of the kernel begin. A drive of this computer can stand behind those as well, and
/// Windows itself writes links in that way.
pub(crate) fn is_far(path: &str) -> bool {
    let mut signs = path.chars();
    let is_name = signs.next().is_some_and(is_slash)
        && signs
            .next()
            .is_some_and(|sign| is_slash(sign) || sign == '?');
    if !cfg!(windows) || !is_name {
        return false;
    }
    let mut names = names(path);
    let is_of_kernel = matches!(names.next(), Some("?" | "??"));
    let is_drive = names.next().is_some_and(|name| {
        let is_letter = |sign: char| sign.is_ascii_alphabetic();
        let volume = name.get(..7);
        name.strip_suffix(':')
            .is_some_and(|own| own.len() == 1 && own.starts_with(is_letter))
            || volume.is_some_and(|start| start.eq_ignore_ascii_case("volume{"))
    });
    !(is_of_kernel && is_drive)
}

/// The computer that `path` names, if it leads to another one.
fn server_of(path: &str) -> Option<String> {
    let mut names = names(path);
    let first = names.next().filter(|_| is_far(path))?;
    let server = match first {
        "?" | "??" | "." => {
            let is_server = names.next()?.eq_ignore_ascii_case("UNC");
            names.next().filter(|_| is_server)?
        }
        server => server,
    };
    Some(server.to_lowercase())
}

/// The computer on which `folder` lies, if that is another one.
fn server_around(folder: &Path) -> Option<String> {
    let Some(Component::Prefix(prefix)) = folder.components().next() else {
        return None;
    };
    match prefix.kind() {
        Prefix::UNC(server, _) | Prefix::VerbatimUNC(server, _) => {
            Some(server.to_string_lossy().to_lowercase())
        }
        _ => None,
    }
}

/// Where `named`, a path in a file of `folder` or the target of a link in it, leads;
/// `None` when that is another computer than the one on which the folder lies.
pub(crate) fn led_to(folder: &Path, named: &str) -> Option<PathBuf> {
    if is_far(named) {
        let server = server_of(named)?;
        server_around(folder).filter(|around| *around == server)?;
    }
    Some(folder.join(named))
}

/// Where on another computer the entry at `path` leads, when it is a link that does so,
/// itself or by a link on the way to its target. Only Windows signs in there by itself.
pub(crate) fn far_end(path: &Path) -> Option<String> {
    /// The same with so many links `left` to follow.
    fn end_of(path: &Path, left: &mut usize) -> Option<String> {
        let target = fs::read_link(path).ok()?;
        let folder = path.parent().unwrap_or(Path::new(""));
        let target = target.to_string_lossy().into_owned();
        // One that leads in a circle has no end.
        let rest = left.checked_sub(1);
        let next = rest.and_then(|_| led_to(folder, &target));
        let (Some(rest), Some(next)) = (rest, next) else {
            return Some(target);
        };
        *left = rest;
        // Windows takes `..` out before it looks at any part of a path.
        let next = std::path::absolute(&next).unwrap_or(next);
        let is_new = |part: &&Path| !folder.starts_with(part);
        let parts: Vec<&Path> = next.ancestors().take_while(is_new).collect();
        // From the outside in, so that none is asked for behind one that leads away.
        parts.iter().rev().find_map(|part| end_of(part, left))
    }
    let mut left = LINKS;
    cfg!(windows).then(|| end_of(path, &mut left)).flatten()
}

/// Whether the entry at `path` is a link that leads to another computer.
pub(crate) fn leads_far(path: &Path) -> bool {
    far_end(path).is_some()
}

/// The same as [`led_to`], and `None` as well when a link on the way below `folder` leads
/// to another computer.
pub(crate) fn reached(folder: &Path, named: &str) -> Option<PathBuf> {
    let path = led_to(folder, named)?;
    let is_below = |part: &&Path| *part != folder;
    let below: Vec<&Path> = path.ancestors().take_while(is_below).collect();
    let is_near = below.iter().rev().all(|part| !leads_far(part));
    is_near.then_some(path)
}

/// What lies at `path`, behind a link as well unless that leads to another computer.
pub(crate) fn found(path: &Path) -> Option<Metadata> {
    let own = path.symlink_metadata().ok()?;
    if !own.is_symlink() {
        return Some(own);
    }
    if leads_far(path) {
        return None;
    }
    path.metadata().ok()
}

/// Whether a file lies at `path`, as [`found`] sees it.
pub(crate) fn is_file(path: &Path) -> bool {
    found(path).is_some_and(|found| found.is_file())
}

/// Whether anything lies at `path`, as [`found`] sees it.
pub(crate) fn exists(path: &Path) -> bool {
    found(path).is_some()
}

/// Whether the link `entry` in a folder leads to another folder. One that leads to another
/// computer says so itself.
pub(crate) fn links_to_folder(entry: &DirEntry) -> bool {
    let path = entry.path();
    #[cfg(windows)]
    if leads_far(&path) {
        use std::os::windows::fs::FileTypeExt as _;
        return entry.file_type().is_ok_and(|kind| kind.is_symlink_dir());
    }
    path.is_dir()
}

/// Whether Windows takes a name in `path` for another one: it leaves out the points and
/// blanks at its end, but not where the path says that it is meant exactly. Such names come
/// from other systems, and whoever opens or deletes one of them would get the entry beside
/// it.
pub(crate) fn means_another(path: &Path) -> bool {
    let is_cut = |part: Component| match part {
        Component::Normal(name) => {
            let name = name.as_encoded_bytes();
            name.ends_with(b".") || name.ends_with(b" ")
        }
        _ => false,
    };
    let is_exact = |part: Component| match part {
        Component::Prefix(prefix) => prefix.kind().is_verbatim(),
        _ => false,
    };
    cfg!(windows)
        && path.components().any(is_cut)
        && !path.components().next().is_some_and(is_exact)
}

/// `path`, a final one, as people write it: without the signs by which Windows marks those
/// on a drive or a server.
pub(crate) fn readable(path: &Path) -> String {
    let text = path.to_string_lossy().into_owned();
    let Some(rest) = text.strip_prefix("\\\\?\\") else {
        return text;
    };
    match rest.strip_prefix("UNC\\") {
        Some(share) => format!("\\\\{share}"),
        None if rest.get(1..3) == Some(":\\") => rest.to_owned(),
        None => text,
    }
}

/// The entries of `folder` without the links that lead to another computer; none where the
/// folder is such a link itself.
pub(crate) fn entries(folder: &Path) -> impl Iterator<Item = PathBuf> {
    let read = if leads_far(folder) {
        None
    } else {
        fs::read_dir(folder).ok()
    };
    let is_near = |entry: &DirEntry| {
        let is_link = entry.file_type().is_ok_and(|kind| kind.is_symlink());
        !(is_link && leads_far(&entry.path()))
    };
    let entries = read.into_iter().flatten().flatten().filter(is_near);
    entries.map(|entry| entry.path())
}

/// What is in a file of somebody else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Content {
    /// These bytes.
    Bytes(Vec<u8>),
    /// There is no such file.
    Nothing,
    /// It is there and was not read: it is larger than any of its kind, the system does not
    /// give it, a link leads to another computer, or it is no file, such as a pipe, whose
    /// reading might never end.
    Unread,
}

impl Content {
    /// What is in the file at `path`, unless that has more than `most` bytes.
    pub(crate) fn up_to(path: &Path, most: u64) -> Self {
        let missing = [
            ErrorKind::NotFound,
            ErrorKind::NotADirectory,
            ErrorKind::InvalidFilename,
        ];
        let is_far = match path.symlink_metadata() {
            Ok(own) => own.is_symlink() && leads_far(path),
            Err(error) if missing.contains(&error.kind()) => return Self::Nothing,
            Err(_) => true,
        };
        if is_far {
            return Self::Unread;
        }
        let file = match path.metadata() {
            Ok(file) if file.is_dir() => return Self::Nothing,
            Ok(file) => file,
            Err(error) if missing.contains(&error.kind()) => return Self::Nothing,
            Err(_) => return Self::Unread,
        };
        if !file.is_file() || file.len() > most {
            return Self::Unread;
        }
        let mut bytes = Vec::new();
        // It can grow while it is read.
        let most = most.saturating_add(1);
        let read = fs::File::open(path).and_then(|file| file.take(most).read_to_end(&mut bytes));
        if read.is_ok() && (bytes.len() as u64) < most {
            Self::Bytes(bytes)
        } else {
            Self::Unread
        }
    }

    /// Whether something that is no folder lies at `path`, also what nobody reads.
    pub(crate) fn is_at(path: &Path) -> bool {
        Self::up_to(path, 0) != Self::Nothing
    }

    /// The bytes, where they were read.
    pub(crate) fn bytes(self) -> Option<Vec<u8>> {
        match self {
            Self::Bytes(bytes) => Some(bytes),
            Self::Nothing | Self::Unread => None,
        }
    }

    /// The same as text, in which what is no UTF-8 is replaced.
    pub(crate) fn text(self) -> Option<String> {
        Some(String::from_utf8_lossy(&self.bytes()?).into_owned())
    }
}

/// The bytes of the file at `path`, which somebody else can have written; `None` where
/// there is none that is read.
pub(crate) fn read(path: &Path) -> Option<Vec<u8>> {
    Content::up_to(path, MOST).bytes()
}

/// The same as text.
pub(crate) fn read_text(path: &Path) -> Option<String> {
    Content::up_to(path, MOST).text()
}

#[cfg(test)]
mod tests {
    use super::{Content, entries, exists, is_far, is_file, leads_far, led_to};
    use super::{reached, read, read_text};
    use crate::testing::Place;
    use std::path::Path;

    #[test]
    fn what_a_file_names_leads_to_this_computer() {
        let folder = Path::new("C:\\work");
        for named in [
            "a",
            "a/b",
            "../a",
            "C:/other",
            "/a",
            "\\a",
            "a//b",
            " //a/b",
            "",
            "?a",
            "\\\\?\\C:\\a",
            "\\??\\d:\\a",
            "\\\\?\\Volume{12}\\a",
        ] {
            assert!(!is_far(named), "{named}");
            assert_eq!(led_to(folder, named), Some(folder.join(named)), "{named}");
        }
        for named in [
            "//server/share/a",
            "\\\\server\\share",
            "/\\server/share",
            "\\\\?\\UNC\\server\\share",
            "//?/unc/server/share",
            "\\??\\UNC\\server\\share",
            "\\\\?\\GLOBALROOT\\Device\\Mup\\server\\share",
            "\\\\.\\PhysicalDrive0",
            "\\\\.\\C:\\a",
            "\\\\c:\\share",
            "\\\\?\\server:\\a",
            "//",
        ] {
            assert_eq!(is_far(named), cfg!(windows), "{named}");
            assert_eq!(led_to(folder, named).is_none(), cfg!(windows), "{named}");
        }
    }

    /// A folder that the user opened on a server can name what lies on the same one.
    #[test]
    #[cfg(windows)]
    fn a_folder_on_a_server_names_what_lies_there() {
        for folder in ["\\\\Server\\share\\work", "\\\\?\\UNC\\server\\share\\work"] {
            let folder = Path::new(folder);
            for named in ["//server/share/a", "\\\\?\\UNC\\SERVER\\other\\a", "a"] {
                assert_eq!(led_to(folder, named), Some(folder.join(named)), "{named}");
            }
            for named in [
                "//other/share/a",
                "\\\\?\\UNC\\other\\share",
                "\\\\.\\a",
                "//",
            ] {
                assert_eq!(led_to(folder, named), None, "{named}");
            }
        }
    }

    /// Links to another computer, which does not exist here and is asked for nothing. The
    /// test does its work where it may make links, which Windows allows only to some.
    #[test]
    fn a_link_to_another_computer_is_not_followed() {
        const FAR: &str = "\\\\localhost\\bracefly-none";
        let place = Place::new("near-links");
        place.write("work/a.txt", "a");
        place.write("work/sub/b.txt", "b");
        let work = place.join("work");
        let link = |target: &str, name: &str, is_folder: bool| {
            let at = work.join(name);
            #[cfg(windows)]
            let made = if is_folder {
                std::os::windows::fs::symlink_dir(target, at)
            } else {
                std::os::windows::fs::symlink_file(target, at)
            };
            #[cfg(unix)]
            let made = std::os::unix::fs::symlink(target, at);
            #[cfg(unix)]
            let _ = is_folder;
            made.is_ok()
        };
        let made = [
            link("a.txt", "near", false),
            link("sub", "folder", true),
            link(&format!("{FAR}\\a.txt"), "far", false),
            link("far", "over", false),
            link(FAR, "server", true),
            // The link in the middle leads away, and not its end.
            link("server\\a.txt", "inner", false),
            link("..\\work\\server\\a.txt", "outer", false),
            link("own", "own", false),
        ];
        if made.contains(&false) {
            return;
        }
        assert!(!leads_far(&work.join("near")) && !leads_far(&work.join("a.txt")));
        assert!(is_file(&work.join("near")) && exists(&work.join("folder")));
        assert_eq!(read_text(&work.join("near")).as_deref(), Some("a"));
        for name in ["far", "over", "server", "inner", "outer"] {
            let path = work.join(name);
            assert_eq!(leads_far(&path), cfg!(windows), "{name}");
            assert!(!is_file(&path) && !exists(&path), "{name}");
            assert_eq!(read(&path), None, "{name}");
            let below = format!("{name}/x");
            for named in [name, &below] {
                assert_eq!(reached(&work, named).is_none(), cfg!(windows), "{named}");
            }
        }
        #[cfg(windows)]
        assert!(Content::is_at(&work.join("far")));
        // One that leads to itself ends as well.
        assert_eq!(read(&work.join("own")), None);
        assert_eq!(
            reached(&work, "folder/b.txt"),
            Some(work.join("folder/b.txt"))
        );
        let mut names: Vec<_> = { entries(&work) }
            .map(|path| {
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort_unstable();
        #[cfg(windows)]
        assert_eq!(names, ["a.txt", "folder", "near", "sub"]);
        #[cfg(unix)]
        assert_eq!(names.len(), 10);
        assert_eq!(entries(&work.join("folder")).count(), 1);
        assert_eq!(entries(&work.join("server")).count(), 0);
    }

    /// A path of the kernel counts as one that leads away, whatever lies there. This one
    /// leads back to the folder, so whoever follows it finds something.
    #[test]
    #[cfg(windows)]
    fn nobody_looks_behind_a_link_that_leads_away() {
        use super::found;
        let place = Place::new("near-kernel");
        place.write("home/a.txt", "a");
        place.write("work/b.txt", "b");
        let work = place.join("work");
        if !place.link_away("work/file", "home/a.txt") || !place.link_away("work/folder", "home") {
            return;
        }
        let (file, folder) = (work.join("file"), work.join("folder"));
        let read_by_all = std::fs::read_to_string(&file).expect("the system follows it");
        assert_eq!(read_by_all, "a");
        assert_eq!(std::fs::read_dir(&folder).expect("a folder").count(), 1);
        assert!(leads_far(&file) && leads_far(&folder));
        assert!(found(&file).is_none() && found(&folder).is_none());
        assert!(!is_file(&file) && !exists(&folder));
        assert_eq!(Content::up_to(&file, 9), Content::Unread);
        assert_eq!(Content::up_to(&folder, 9), Content::Unread);
        assert_eq!((read(&file), read_text(&file)), (None, None));
        assert_eq!(reached(&work, "folder/a.txt"), None);
        assert_eq!(entries(&folder).count(), 0);
        assert_eq!(entries(&work).count(), 1);
    }

    #[test]
    fn a_name_that_windows_shortens_is_that_of_another_file() {
        for (name, means_other) in [
            ("a.txt", false),
            ("a. b", false),
            (".a", false),
            ("a.txt.", cfg!(windows)),
            ("a.txt ", cfg!(windows)),
            ("a.txt. .", cfg!(windows)),
            ("a./b.txt", cfg!(windows)),
            ("../b.txt", false),
            ("./b.txt", false),
        ] {
            let path = Path::new("work").join(name);
            assert_eq!(super::means_another(&path), means_other, "{name}");
        }
        // The names of a server are its own, and this kind of path means what it says.
        for path in ["\\\\a.ch.\\share\\b", "\\\\?\\C:\\a."] {
            assert!(!super::means_another(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn a_final_path_is_shown_as_people_write_it() {
        for (path, expected) in [
            ("\\\\?\\C:\\work\\a.txt", "C:\\work\\a.txt"),
            ("\\\\?\\UNC\\server\\share\\a", "\\\\server\\share\\a"),
            ("\\\\?\\Volume{12}\\a", "\\\\?\\Volume{12}\\a"),
            ("\\\\server\\share", "\\\\server\\share"),
            ("/work/a.txt", "/work/a.txt"),
        ] {
            assert_eq!(super::readable(Path::new(path)), expected);
        }
    }

    #[test]
    fn a_file_beyond_measure_is_not_read() {
        let place = Place::new("near-large");
        place.write("a.txt", "1234");
        let path = place.join("a.txt");
        assert_eq!(Content::up_to(&path, 4), Content::Bytes(b"1234".to_vec()));
        assert_eq!(Content::up_to(&path, 3), Content::Unread);
        assert_eq!(Content::up_to(&place.join("b.txt"), 3), Content::Nothing);
        assert_eq!(Content::up_to(&path.join("b.txt"), 3), Content::Nothing);
        assert_eq!(Content::up_to(&place, 3), Content::Nothing);
        assert!(Content::is_at(&path) && !Content::is_at(&place));
        assert!(!Content::is_at(&place.join("b.txt")));
        assert!(is_file(&path) && !is_file(&place) && !exists(&place.join("b.txt")));
    }

    /// Its reading would wait for somebody who writes.
    #[test]
    #[cfg(unix)]
    fn a_pipe_is_not_read() {
        let place = Place::new("near-pipe");
        let path = place.join("pipe");
        let made = std::process::Command::new("mkfifo").arg(&path).status();
        assert!(made.is_ok_and(|status| status.success()));
        assert_eq!(Content::up_to(&path, 9), Content::Unread);
    }
}
