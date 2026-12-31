//! Paths and links that somebody else wrote. A folder can come from anybody, and so can
//! the paths in its files and the links that lie in it.
//!
//! Windows signs in by itself at every computer that it is asked for a file, and that
//! computer can try passwords against what it gets. So nothing is asked for on another one
//! only because a file or a link of a folder names it. The folder itself can lie on
//! another one, because the user opened it there, and what it names on the same one is
//! asked for as well.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashSet;
use std::fs::{self, DirEntry, Metadata};
use std::io::{ErrorKind, Read as _};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard};
use std::time::{Duration, Instant};

/// The largest file that is read for what it says of a project, in bytes.
const MOST: u64 = 16 << 20;
/// The most links that are followed for one path.
const LINKS: usize = 40;
/// The most characters of a path. Windows has none that is longer.
const LONGEST: usize = 32_767;
/// How long a thread takes for granted that an entry is no link. One can come at any time, but
/// so it can between a question and what is done after it.
const MOMENT: Duration = Duration::from_millis(20);

const fn is_slash(sign: char) -> bool {
    matches!(sign, '/' | '\\')
}

/// The names in `path` between its slashes.
fn names(path: &str) -> impl Iterator<Item = &str> {
    path.split(is_slash).filter(|name| !name.is_empty())
}

/// Whether the kernel has devices behind `name`, which stands behind the first slash of a
/// path. A link can be stored with such a path, and one that begins at the root of a drive
/// looks the same, so nobody follows a link to a folder there that has one of these names.
fn is_of_devices(name: &str) -> bool {
    let known = [
        "Device",
        "DosDevices",
        "GLOBAL??",
        "Sessions",
        "ArcName",
        "Dfs",
    ];
    known.iter().any(|known| name.eq_ignore_ascii_case(known))
}

/// Whether `path`, as somebody wrote it, leads to another computer or to a device:
/// `\\server\share` with either kind of slash, also behind `\\?\` or `\??\`, by which the
/// names of the kernel begin, and `\Device\Mup\server`. A drive of this computer can stand
/// behind those as well, and Windows itself writes links in that way.
pub(crate) fn is_far(path: &str) -> bool {
    let mut signs = path.chars();
    if !cfg!(windows) || !signs.next().is_some_and(is_slash) {
        return false;
    }
    let is_name = { signs.next() }.is_some_and(|sign| is_slash(sign) || sign == '?');
    if !is_name {
        return names(path).next().is_some_and(is_of_devices);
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

/// Whether `text`, a file with the settings of a program, can name a path on another
/// computer, which the program would go to: `//server/share` with either kind of slash, the
/// address of such a file, or a slash as the number of its letter, by which some formats let
/// one hide.
pub(crate) fn names_another(text: &str) -> bool {
    const NUMBERS: [&str; 6] = [
        "\\u002f",
        "\\u005c",
        "\\x2f",
        "\\x5c",
        "\\u0000002f",
        "\\u0000005c",
    ];
    if !cfg!(windows) {
        return false;
    }
    let small = text.to_ascii_lowercase();
    if NUMBERS.iter().any(|number| small.contains(number)) {
        return true;
    }
    // Two slashes behind these signs are part of an address or of a longer path.
    let goes_on = |before: char| before.is_alphanumeric() || ":/\\._".contains(before);
    let mut before = None;
    let mut is_path = |(at, sign): (usize, char)| {
        let begins = !before.replace(sign).is_some_and(goes_on);
        // Behind two slashes can stand a remark. A path has a name, and more behind it.
        let is_whole = || {
            let rest = small[at..].trim_start_matches(is_slash);
            // The name of a computer can have a port, as `name@80`.
            let is_sign = |sign: char| sign.is_alphanumeric() || "-._$%?@".contains(sign);
            let behind = rest.trim_start_matches(is_sign);
            let name = &rest[..rest.len() - behind.len()];
            // No computer is called so, and `\\.git/` stands in many a pattern.
            let is_name = !name.is_empty() && (name == "." || !name.starts_with('.'));
            is_name && behind.starts_with(is_slash)
        };
        begins && is_slash(sign) && is_far(&small[at..]) && is_whole()
    };
    if small.char_indices().any(&mut is_path) {
        return true;
    }
    // An address of a file has a host between the second and the third slash, or all of the
    // path behind that.
    let mut files = small
        .match_indices("file:")
        .map(|(at, own)| &small[at + own.len()..]);
    files.any(|rest| {
        let slashes = rest.chars().take_while(|sign| is_slash(*sign)).count();
        let host = rest[slashes..]
            .chars()
            .next()
            .is_some_and(char::is_alphanumeric);
        host && (slashes == 2 && !rest.starts_with("//localhost/") || slashes > 3)
    })
}

/// The computer that `path` names, if it leads to another one.
fn server_of(path: &str) -> Option<String> {
    let mut names = names(path);
    let first = { names.next() }.filter(|first| is_far(path) && !is_of_devices(first))?;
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

/// Whether `named` means something beside a file, as Windows has it behind a colon. What it
/// belongs to can be a link, and the look at the whole name does not see that.
fn has_stream(named: &Path) -> bool {
    let mut parts = named.components().peekable();
    if matches!(parts.peek(), Some(Component::Prefix(_))) {
        parts.next();
        // `C:a` is one of a file `C` in a link, and another place in the path of a program.
        if !matches!(parts.peek(), Some(Component::RootDir)) {
            return true;
        }
    }
    parts.any(|part| match part {
        Component::Normal(name) => name.as_encoded_bytes().contains(&b':'),
        _ => false,
    })
}

/// Where `named`, a path in a file of `folder` or the target of a link in it, leads;
/// `None` when that is another computer than the one on which the folder lies, or nobody can
/// say it.
pub(crate) fn led_to(folder: &Path, named: impl AsRef<Path>) -> Option<PathBuf> {
    let named = named.as_ref();
    let text = named.to_string_lossy();
    if cfg!(windows) && text.len() > LONGEST {
        return None;
    }
    if is_far(&text) {
        let server = server_of(&text)?;
        server_around(folder).filter(|around| *around == server)?;
    } else if cfg!(windows) && has_stream(named) {
        return None;
    }
    Some(folder.join(named))
}

/// What the entry at a path says of itself as a link.
enum Target {
    /// There is no entry, and so none behind it either.
    Gone,
    /// It is none.
    Nothing,
    Path(PathBuf),
    /// It is one, or can be one, that nobody here reads.
    Unread,
}

impl Target {
    fn of(path: &Path) -> Self {
        /// `ERROR_NOT_A_REPARSE_POINT`, what Windows answers for nearly everything.
        const NO_LINK: i32 = 4390;
        /// `ERROR_INVALID_FUNCTION`, `ERROR_NOT_SUPPORTED` and `ERROR_INVALID_PARAMETER`, the
        /// answers of drives that have no links, such as those of most cards and sticks.
        const NO_LINKS: [i32; 3] = [1, 50, 87];
        const MISSING: [ErrorKind; 3] = [
            ErrorKind::NotFound,
            ErrorKind::NotADirectory,
            ErrorKind::InvalidFilename,
        ];
        let error = match fs::read_link(path) {
            Ok(target) => return Self::Path(target),
            Err(error) => error,
        };
        let is_marked = || path.symlink_metadata().is_ok_and(|own| own.is_symlink());
        let is_link = match error.raw_os_error() {
            Some(NO_LINK) => false,
            _ if MISSING.contains(&error.kind()) => return Self::Gone,
            // It has no number where it is a link of a kind that nobody here knows, and
            // where it is a mark of another kind, such as that of a file in a cloud.
            None => is_marked(),
            Some(number) if NO_LINKS.contains(&number) => is_marked(),
            // A link whose rights forbid to look at it leads on all the same.
            Some(_) => can_be_link(path),
        };
        if is_link { Self::Unread } else { Self::Nothing }
    }
}

/// Whether the entry at `path`, which nobody may look at itself, is a link by what its folder
/// says of it, or can be one because that says nothing.
fn can_be_link(path: &Path) -> bool {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return false;
    };
    let Ok(entries) = fs::read_dir(folder) else {
        return true;
    };
    let is_own = |entry: &DirEntry| entry.file_name().eq_ignore_ascii_case(name);
    let own = entries.flatten().find(is_own);
    let kind = own.and_then(|own| own.file_type().ok());
    kind.is_none_or(|kind| kind.is_symlink())
}

/// `folder` without the links on the way there, none of which leads to another computer.
/// Windows takes what a link in it says from there. `None` when nobody can say it.
fn real(folder: &Path) -> Option<PathBuf> {
    if let Ok(real) = fs::canonicalize(folder) {
        return Some(real);
    }
    // Some drives do not say what a path stands for.
    let folder = std::path::absolute(folder).ok()?;
    let mut parts = folder.ancestors();
    let is_plain = parts.all(|part| matches!(Target::of(part), Target::Gone | Target::Nothing));
    is_plain.then_some(folder)
}

/// `path` as most programs write it, `C:\a`, where Windows gives it in its exact form,
/// `\\?\C:\a`.
fn usual(path: &Path) -> Cow<'_, Path> {
    let mut parts = path.components();
    match parts.next() {
        Some(Component::Prefix(first)) if let Prefix::VerbatimDisk(letter) = first.kind() => {
            let drive = format!("{}:\\", char::from(letter));
            let rest = parts.filter(|part| !matches!(part, Component::RootDir));
            Cow::Owned(Path::new(&drive).components().chain(rest).collect())
        }
        _ => Cow::Borrowed(path),
    }
}

/// `path` without the points in it that lead up. Windows takes them out, whatever lies there,
/// before it asks for anything. So a folder on such a way need not be there, and thousands of
/// them can be a short way.
fn without_points(path: &Path) -> Cow<'_, Path> {
    if path.components().any(|part| part == Component::ParentDir)
        && let Ok(whole) = std::path::absolute(path)
    {
        return Cow::Owned(whole);
    }
    Cow::Borrowed(path)
}

/// Where the entry at a path leads.
enum Way {
    /// Nothing lies there, or it is a link to nothing.
    Gone,
    /// To none of another computer.
    Near,
    /// There, or nobody can say it.
    Far(String),
}

/// Where the entry at `path` leads, when it is a link, itself or by a link on the way to its
/// target. The way to `path` itself leads to no other computer. Only Windows signs in there by
/// itself.
fn way_of(path: &Path) -> Way {
    /// The same with so many links `left` to follow.
    fn end_of(path: &Path, left: &mut usize) -> Way {
        let shown = |path: &Path| path.to_string_lossy().into_owned();
        let target = match Target::of(path) {
            Target::Gone => return Way::Gone,
            Target::Nothing => return Way::Near,
            Target::Unread => return Way::Far(shown(path)),
            Target::Path(target) => target,
        };
        // One that leads in a circle has no end.
        let rest = left.checked_sub(1);
        let folder = rest.and_then(|_| real(path.parent().unwrap_or(Path::new("."))));
        // A name need not be text, and the way goes on by the name as it is.
        let next = folder.and_then(|folder| Some((led_to(&folder, &target)?, folder)));
        // Windows takes the name in a link as it is, and in the path of a program without
        // the points and blanks at its end.
        let next = next.filter(|(next, _)| !means_another(next));
        let (Some(rest), Some((next, folder))) = (rest, next) else {
            return Way::Far(shown(&target));
        };
        *left = rest;
        // What the real folder lies in has no links.
        let known = usual(&folder);
        let next = without_points(&next);
        let is_new = |part: &&Path| !known.starts_with(usual(part));
        let parts: Vec<&Path> = next.ancestors().take_while(is_new).collect();
        // From the outside in, so that none is asked for behind one that leads away.
        for part in parts.iter().rev() {
            match end_of(part, left) {
                Way::Near => {}
                way => return way,
            }
        }
        Way::Near
    }
    if cfg!(windows) {
        end_of(path, &mut { LINKS })
    } else {
        Way::Near
    }
}

/// Where on another computer the entry at `path` leads, when it is a link that does so or one
/// of which nobody can say it. The way to `path` itself leads to none.
pub(crate) fn far_end(path: &Path) -> Option<String> {
    match way_of(path) {
        Way::Far(end) => Some(end),
        Way::Gone | Way::Near => None,
    }
}

/// Whether the entry at `path` is a link that leads to another computer.
pub(crate) fn leads_far(path: &Path) -> bool {
    far_end(path).is_some()
}

/// The same as [`led_to`], and `None` as well when a link on the way below `folder` leads
/// to another computer.
pub(crate) fn reached(folder: &Path, named: &str) -> Option<PathBuf> {
    let path = led_to(folder, named)?;
    is_near(folder, &path).then_some(path)
}

/// Whether no link on the way from `folder` to `path` leads to another computer.
pub(crate) fn is_near(folder: &Path, path: &Path) -> bool {
    if !cfg!(windows) {
        return true;
    }
    let (folder, path) = (without_points(folder), without_points(path));
    let is_beside = |part: &&Path| !folder.starts_with(part);
    let parts: Vec<&Path> = path.ancestors().take_while(is_beside).collect();
    // From the outside in, so that nobody asks for a part behind such a link, or for one in a
    // folder that is not there.
    for part in parts.iter().rev() {
        match way_of(part) {
            Way::Near => {}
            Way::Gone => return true,
            Way::Far(_) => return false,
        }
    }
    true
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

/// How a word of the user about a link begins, among the others that the session keeps.
const OF_LINK: &str = "link\n";

/// The word of the user for `link`, which leads to `end`.
pub(crate) fn word_for(link: &Path, end: &str) -> String {
    // Its parts one by one, whichever slashes stand between them.
    let link: PathBuf = link.components().collect();
    format!("{OF_LINK}{}\n{end}", link.display())
}

/// The links to other computers that the user has agreed to. No other one is followed: a
/// link can come with a folder, and also later into the place of a folder or a file, by a
/// pull or by somebody who may write there.
///
/// An editor has one, and whoever has a copy of it knows of each link as soon as the user
/// agrees to it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Followed(Arc<RwLock<Vec<String>>>);

impl PartialEq for Followed {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || *self.words() == *other.words()
    }
}

impl Eq for Followed {}

/// The entries that a thread found to be no such links within the last [`MOMENT`]. Opening a
/// file asks for the way to it a dozen times, and Windows takes 35 µs for each entry.
#[derive(Default)]
struct Lately {
    /// Since when, and by which list.
    since: Option<(Instant, usize)>,
    plain: HashSet<PathBuf>,
}

impl Lately {
    /// Those that hold at `now` for the list with this address.
    fn at(&mut self, list: usize, now: Instant) -> &mut HashSet<PathBuf> {
        let is_known = |(since, own): (Instant, usize)| own == list && now < since + MOMENT;
        if !self.since.is_some_and(is_known) {
            self.plain.clear();
            self.since = Some((now, list));
        }
        &mut self.plain
    }
}

impl Followed {
    fn words(&self) -> RwLockReadGuard<'_, Vec<String>> {
        self.0.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// From now on it has those among the words of the user `agreed`.
    pub(crate) fn learn(&self, agreed: &[String]) {
        let links = agreed.iter().filter(|word| word.starts_with(OF_LINK));
        let links = links.cloned().collect();
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = links;
    }

    fn has(&self, link: &Path, end: &str) -> bool {
        self.words().contains(&word_for(link, end))
    }

    /// The first link on the way to `path`, from its drive on, that leads to another computer
    /// and that the user has not agreed to, with where it leads. What leads nowhere joins
    /// `seen` and is not looked at again.
    pub(crate) fn far_link(
        &self,
        path: &Path,
        seen: &mut HashSet<PathBuf>,
    ) -> Option<(PathBuf, String)> {
        if !cfg!(windows) {
            return None;
        }
        let path = without_points(path);
        // From the outside in, so that nobody asks for a part behind such a link.
        let is_entry = |part: &&Path| part.file_name().is_some();
        let parts: Vec<&Path> = path.ancestors().filter(is_entry).collect();
        for part in parts.into_iter().rev() {
            if seen.contains(part) {
                continue;
            }
            match way_of(part) {
                Way::Gone => return None,
                Way::Far(end) if !self.has(part, &end) => return Some((part.to_path_buf(), end)),
                Way::Near | Way::Far(_) => {
                    seen.insert(part.to_path_buf());
                }
            }
        }
        None
    }

    /// Whether the way to `path` leads by no such link.
    pub(crate) fn reaches(&self, path: &Path) -> bool {
        thread_local! {
            static LATELY: RefCell<Lately> = RefCell::new(Lately::default());
        }
        // Tests make links right after a question.
        if cfg!(test) {
            return self.far_link(path, &mut HashSet::new()).is_none();
        }
        LATELY.with_borrow_mut(|lately| {
            let list = Arc::as_ptr(&self.0).addr();
            let seen = lately.at(list, Instant::now());
            self.far_link(path, seen).is_none()
        })
    }

    /// The same for the entry at `path` alone.
    pub(crate) fn is_free(&self, path: &Path) -> bool {
        far_end(path).is_none_or(|end| self.has(path, &end))
    }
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
    use super::{Content, entries, exists, is_far, is_file, leads_far, led_to, names_another};
    use super::{Lately, MOMENT, reached, read, read_text};
    use crate::testing::Place;
    use std::path::Path;
    use std::time::Instant;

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
            "\\\\?\\Volume{12}\\a",
            "\\Devices\\a",
            "Device\\a",
        ] {
            assert!(!is_far(named), "{named}");
            assert_eq!(led_to(folder, named), Some(folder.join(named)), "{named}");
        }
        // The name of a drive for the kernel, which no program has in a path.
        assert!(!is_far("\\??\\d:\\a"));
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
            "\\Device\\Mup\\server\\share",
            "/device/LanmanRedirector/server/share",
            "\\DosDevices\\UNC\\server\\share",
            "\\GLOBAL??\\UNC\\server\\share",
            "\\Sessions\\1\\DosDevices\\a",
        ] {
            assert_eq!(is_far(named), cfg!(windows), "{named}");
            assert_eq!(led_to(folder, named).is_none(), cfg!(windows), "{named}");
        }
        // What stands beside a file belongs to one that can be a link.
        for named in [
            "a:b",
            "a.txt:b",
            "sub/a:b",
            "C:\\a:b",
            "C:a",
            "\\\\?\\C:\\a:b",
        ] {
            assert_eq!(led_to(folder, named).is_none(), cfg!(windows), "{named}");
        }
    }

    #[test]
    fn a_text_can_name_a_path_on_another_computer() {
        for text in [
            "extend = \"//evil/share/ruff.toml\"",
            "extend = '\\\\evil\\share\\ruff.toml'",
            "{\"extends\": [\"\\\\\\\\evil\\\\share\\\\biome.json\"]}",
            "{\"extends\": [\"\\/\\/evil\\/share\\/biome.json\"]}",
            "include: //evil.example/a.yaml",
            "extend = \"${NONE:-//evil/share}/a.toml\"",
            "BasedOnStyle: InheritParentConfig=//evil/share",
            "a = '\\\\?\\UNC\\evil\\share'",
            "a = '\\??\\UNC\\evil\\share'",
            "a = '\\Device\\Mup\\evil\\share'",
            "a = \"\\u002F/evil/share\"",
            "a = \"\\x5C\\x5cevil\"",
            "extend = '//evil@80/share/a.toml'",
            "include: file://evil/share/a.yaml",
            "include: FILE:////evil/share/a.yaml",
        ] {
            assert_eq!(names_another(text), cfg!(windows), "{text}");
        }
        for text in [
            "",
            "extend = \"../ruff.toml\"",
            "{\"$schema\": \"https://biomejs.dev/schemas/2.0.0/schema.json\"}",
            "// A remark, and docs/more of it\n//one\n/// three",
            "a = 1 // it's a/b",
            "a//b",
            "./a//b/c",
            "extend = 'C:\\work\\ruff.toml'",
            "include: file:///C:/work/a.yaml",
            "include: file://localhost/C:/a.yaml",
            "include: package:flutter_lints/flutter.yaml",
            "profile: file: a",
            "exclude = \"\\\\.git/|\\\\.venv/\"",
        ] {
            assert!(!names_another(text), "{text}");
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
                "\\Device\\Mup\\server\\share",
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

    /// Links say where they lead in the usual form, and Windows says in the exact one what a
    /// path stands for. Whoever holds both together asks for no part of a path again.
    #[test]
    #[cfg(windows)]
    fn an_exact_path_is_known_in_its_usual_form() {
        for (exact, expected) in [
            ("\\\\?\\C:\\a\\b", "C:\\a\\b"),
            ("\\\\?\\C:\\", "C:\\"),
            ("C:\\a\\b", "C:\\a\\b"),
            ("a\\b", "a\\b"),
            ("\\\\server\\share\\a", "\\\\server\\share\\a"),
            (
                "\\\\?\\UNC\\server\\share\\a",
                "\\\\?\\UNC\\server\\share\\a",
            ),
        ] {
            assert_eq!(
                &*super::usual(Path::new(exact)),
                Path::new(expected),
                "{exact}"
            );
        }
    }

    /// Windows goes on from the real folder of a link, takes the name in it as it is, and
    /// finds what stands beside a file as well. The links here lead back to the test.
    #[test]
    #[cfg(windows)]
    fn a_link_is_followed_as_windows_does_it() {
        use std::os::windows::fs::{symlink_dir, symlink_file};
        let place = Place::new("near-as-windows");
        place.write("home/x/a.txt", "far");
        place.write("home/a.txt", "far");
        place.write("work/deep/real/b.txt", "b");
        let work = place.join("work");
        if !place.link_away("work/deep/far", "home/x") || !place.link_away("work/one", "home/a.txt")
        {
            return;
        }
        // Another folder of this name lies beside the link as it is written.
        place.write("work/far/a.txt", "near");
        symlink_dir("deep\\real", work.join("folder")).expect("a link");
        symlink_file("..\\far\\a.txt", work.join("deep/real/two")).expect("a link");
        symlink_file("b.txt", work.join("deep/real/three")).expect("a link");
        let text = |name: &str| std::fs::read_to_string(work.join(name)).expect("a text");
        assert_eq!([text("folder/two"), text("folder/three")], ["far", "b"]);
        assert!(leads_far(&work.join("folder/two")));
        assert!(!leads_far(&work.join("folder/three")) && !leads_far(&work.join("folder")));
        assert_eq!(read_text(&work.join("folder/two")), None);
        assert_eq!(read_text(&work.join("folder/three")).as_deref(), Some("b"));
        assert_eq!(reached(&work, "folder/two"), None);
        // What stands beside `one` would be looked for there, too.
        symlink_file("one:beside", work.join("four")).expect("a link");
        assert!(leads_far(&work.join("four")));
        // A name with a point at its end is another one than without it.
        let exact = place.exact("work\\pointed.");
        symlink_file(place.away("home/a.txt"), &exact).expect("a link");
        symlink_file("pointed.", work.join("five")).expect("a link");
        place.write("work/pointed", "near");
        assert_eq!(text("five"), "far");
        assert!(leads_far(&work.join("five")));
        // Links that lead in a circle end nowhere.
        symlink_file("seven", work.join("six")).expect("a link");
        symlink_file("six", work.join("seven")).expect("a link");
        assert!(leads_far(&work.join("six")));
    }

    /// Whoever makes a link can forbid others to look at it, and Windows follows it for them
    /// all the same.
    #[test]
    #[cfg(windows)]
    fn a_link_that_nobody_may_look_at_counts_as_one_that_leads_away() {
        let place = Place::new("near-forbidden");
        place.write("home/a.txt", "far");
        place.write("work/b.txt", "b");
        let work = place.join("work");
        if !place.link_away("work/one", "home/a.txt") {
            return;
        }
        let [one, other] = ["one", "b.txt"].map(|name| work.join(name));
        let deny = |path: &Path, denies: bool| {
            let own = if denies { "/deny" } else { "/remove:d" };
            let who = if denies {
                "*S-1-1-0:(S,RA,REA,RD)"
            } else {
                "*S-1-1-0"
            };
            let mut done = std::process::Command::new("icacls");
            done.arg(path).arg("/L").args([own, who]);
            let done = done.output().expect("a part of Windows");
            assert!(
                done.status.success(),
                "{}",
                String::from_utf8_lossy(&done.stdout)
            );
        };
        for path in [&one, &other] {
            deny(path, true);
        }
        let is_hidden = |path: &Path| {
            let refused = std::fs::read_link(path).expect_err("nobody may look at it");
            refused.kind() == std::io::ErrorKind::PermissionDenied
        };
        let hidden = (is_hidden(&one), is_hidden(&other));
        let told = (leads_far(&one), leads_far(&other));
        for path in [&one, &other] {
            deny(path, false);
        }
        assert_eq!((hidden, told), ((true, true), (true, false)));
    }

    /// Windows takes the points that lead up out of a path before it asks for anything, so a
    /// folder on the way need not be there.
    #[test]
    #[cfg(windows)]
    fn a_way_over_a_folder_that_is_not_there_leads_on() {
        let place = Place::new("near-points");
        place.write("home/a.txt", "far");
        place.write("work/b.txt", "b");
        let work = place.join("work");
        if !place.link_away("work/away", "home") {
            return;
        }
        let gone = work.join("none").join("..").join("away");
        assert_eq!(std::fs::read(gone.join("a.txt")).expect("a file"), b"far");
        std::os::windows::fs::symlink_dir(&gone, work.join("link")).expect("a link");
        // One that is kept as it is written here.
        let link = work.join("short");
        std::os::windows::fs::symlink_dir("none\\..\\away", &link).expect("a link");
        assert_eq!(std::fs::read(link.join("a.txt")).expect("a file"), b"far");
        let followed = super::Followed::default();
        for named in [
            "away/a.txt",
            "none/../away/a.txt",
            "none/deep/../../away",
            "link/a.txt",
            "short/a.txt",
        ] {
            assert_eq!(reached(&work, named), None, "{named}");
            assert!(!followed.reaches(&work.join(named)), "{named}");
        }
        assert!(leads_far(&work.join("link")));
        for named in [
            "none/../b.txt",
            "none/a/b",
            "../work/b.txt",
            "away/../b.txt",
        ] {
            assert!(reached(&work, named).is_some(), "{named}");
            assert!(followed.reaches(&work.join(named)), "{named}");
        }
    }

    /// Each thread remembers only for a moment, and by its list, what is no such link.
    #[test]
    fn what_was_asked_lately_is_soon_forgotten() {
        let mut lately = Lately::default();
        let begun = Instant::now();
        let entry = Path::new("a");
        assert!(lately.at(1, begun).insert(entry.into()));
        assert!(lately.at(1, begun + MOMENT / 2).contains(entry));
        // The moment is that of the first question, and not of the last one.
        assert!(!lately.at(1, begun + MOMENT).contains(entry));
        assert!(lately.at(1, begun + MOMENT).insert(entry.into()));
        assert!(!lately.at(2, begun + MOMENT).contains(entry));
    }

    /// Windows takes names of files that are no text, and a link can have one as its target.
    #[test]
    #[cfg(windows)]
    fn a_link_goes_on_by_a_name_that_is_no_text() {
        use std::os::windows::ffi::OsStringExt as _;
        let place = Place::new("near-no-text");
        place.write("home/a.txt", "a");
        place.write("work/b.txt", "b");
        let work = place.join("work");
        let name = std::ffi::OsString::from_wide(&[0x61, 0xd800]);
        let link = |target: &Path, at: &Path| std::os::windows::fs::symlink_file(target, at);
        let made = link(Path::new(&place.away("home/a.txt")), &work.join(&name));
        if made.is_err() {
            return;
        }
        link(Path::new(&name), &work.join("one")).expect("a link");
        assert_eq!(std::fs::read_to_string(work.join("one")).expect("a"), "a");
        assert!(leads_far(&work.join(&name)) && leads_far(&work.join("one")));
        assert_eq!(read(&work.join("one")), None);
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
