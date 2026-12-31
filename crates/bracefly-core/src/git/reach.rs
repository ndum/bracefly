//! Where the files of a repository lead `git` as soon as it is called, before anybody can
//! judge its settings: to other files with settings, to the folder that further working
//! trees share, to that of the files, and to objects that lie elsewhere. What can be a link
//! in the folders themselves is for [`super::inside`]. Windows signs in at every computer
//! that it is asked for a file, so none of these is followed to another one before the user
//! agrees.
//!
//! `git` itself reads the settings here, out of a single file and outside of any
//! repository, so that both mean the same.

use std::fs::{self, File};
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};

use super::{Failure, Git, Repository};
use crate::near::{self, Content};

/// The largest file with settings, in bytes, the most that one leads to, and the most lines
/// that the user is told of.
const LARGEST: u64 = 16 << 20;
const MOST: usize = 100;
const TOLD: usize = 200;
/// How often one file leads to the next, as `git` has it for settings and for objects.
const DEEPEST: usize = 10;
const OBJECTS: usize = 5;
/// The most entries that are looked at in the folder of a repository, and the most links to
/// other folders that are followed there.
const ENTRIES: usize = if cfg!(test) { 5_000 } else { 200_000 };
const LINKS: usize = 40;

/// Where the links in the folders of a repository lead that belong to `git`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Links {
    folders: Vec<PathBuf>,
    /// What leads to another computer, as the user is shown it.
    far: Vec<String>,
}

impl Links {
    /// Those in `folders` as of now.
    pub(super) fn of(repository: &Repository, folders: Vec<PathBuf>) -> Self {
        let mut reach = Reach::default();
        if cfg!(windows) {
            for folder in &folders {
                reach.follow_links(repository, folder, true);
            }
        }
        let far = reach.far;
        Self { folders, far }
    }

    pub(super) fn far(&self) -> &[String] {
        &self.far
    }

    /// Whether they lead where they did.
    pub(super) fn are_current(&self, repository: &Repository) -> bool {
        *self == Self::of(repository, self.folders.clone())
    }

    /// Whether each list of all packs in these folders names nothing but files beside it, as
    /// far as there is one. `git` goes to them as they stand there.
    pub(super) fn have_plain_packs(&self) -> bool {
        // Of a repository, and of a folder with nothing but objects.
        let folders = self.folders.iter();
        let folders = folders.flat_map(|own| [own.join("objects/pack"), own.join("pack")]);
        let mut lists = folders.flat_map(|folder| {
            let parts = folder.join("multi-pack-index.d");
            let is_list = |path: &PathBuf| path.extension().is_some_and(|own| own == "midx");
            let mut lists: Vec<PathBuf> = near::entries(&parts).filter(is_list).collect();
            lists.push(folder.join("multi-pack-index"));
            lists
        });
        let is_plain = |path: PathBuf| !near::exists(&path) || names_of_packs(&path).is_some();
        !cfg!(windows) || lists.all(is_plain)
    }
}

/// The names in the list of packs at `path`; `None` when it has another form than the one in
/// which `git` writes it, or when one of them is no name of a file beside it.
fn names_of_packs(path: &Path) -> Option<Vec<String>> {
    /// The length of the head, and of a row of the table with the parts.
    const ROW: usize = 12;
    let mut file = near::is_file(path).then(|| File::open(path).ok())??;
    let mut head = [0; ROW];
    file.read_exact(&mut head).ok()?;
    let [b'M', b'I', b'D', b'X', _, _, parts, _, count @ ..] = head else {
        return None;
    };
    let mut table = vec![0; (usize::from(parts) + 1) * ROW];
    file.read_exact(&mut table).ok()?;
    // Each row has the name of a part and where it begins, which is where the last one ends.
    let rows = table.as_chunks::<ROW>().0;
    let mut named = rows.windows(2).filter(|rows| rows[0].starts_with(b"PNAM"));
    // Of two somebody else could read the other one.
    let (Some([own, next]), None) = (named.next(), named.next()) else {
        return None;
    };
    let place = |row: &[u8; ROW]| Some(u64::from_be_bytes(row[4..].try_into().ok()?));
    let (begin, end) = (place(own)?, place(next)?);
    let length = end.checked_sub(begin).filter(|length| *length <= LARGEST)?;
    file.seek(SeekFrom::Start(begin)).ok()?;
    let mut names = vec![0; usize::try_from(length).ok()?];
    file.read_exact(&mut names).ok()?;
    let mut names = names.split(|byte| *byte == 0);
    let is_sign = |sign: &u8| sign.is_ascii_alphanumeric() || b"-_.".contains(sign);
    let name = |name: &[u8]| {
        let is_plain = !name.is_empty() && name.iter().all(is_sign);
        is_plain.then(|| String::from_utf8_lossy(name).into_owned())
    };
    let count = usize::try_from(u32::from_be_bytes(count)).ok()?;
    (0..count).map(|_| names.next().and_then(name)).collect()
}

/// What the files of a repository name that `git` follows at once.
#[derive(Debug, Default)]
pub(super) struct Reach {
    /// What leads to another computer, as the user is shown it.
    pub(super) far: Vec<String>,
    /// The files that say so and those with settings, as they were followed, whether they
    /// are there or not.
    pub(super) files: Vec<(PathBuf, Content)>,
    /// The links in the folders of `git`, and the further folders with objects that the
    /// files name.
    pub(super) links: Links,
    objects: Vec<PathBuf>,
    /// The folders in which links were looked for, how many entries and links to other
    /// folders were seen there, and whether that was too much.
    followed: Vec<PathBuf>,
    entries: usize,
    passed: usize,
    is_over: bool,
}

impl Reach {
    /// Where the files of `repository` lead.
    ///
    /// # Errors
    ///
    /// If `git` cannot read a file with settings.
    pub(super) fn of(git: &Git, repository: &Repository) -> Result<Self, Failure> {
        let mut reach = Self::default();
        if cfg!(windows) {
            reach.follow_common(repository, &repository.folder);
            reach.follow_objects(repository, &repository.common.join("objects"), 0);
            reach.follow_tables(repository, &repository.folder);
            reach.follow_tables(repository, &repository.common);
        }
        let mut folders = vec![repository.folder.clone(), repository.common.clone()];
        folders.append(&mut reach.objects);
        reach.links = Links::of(repository, folders);
        // `git` reads the settings of a working tree beside those of all.
        for file in [
            repository.common.join("config"),
            repository.folder.join("config.worktree"),
        ] {
            reach.follow_settings(git, repository, &file, 0)?;
        }
        Ok(reach)
    }

    /// What is in the file at `path`, which is noted.
    fn read(&mut self, path: &Path) -> Content {
        let content = Content::up_to(path, LARGEST);
        self.files.push((path.to_path_buf(), content.clone()));
        content
    }

    /// Notes that `file` names `told` on another computer.
    pub(super) fn add(&mut self, repository: &Repository, file: &Path, told: &str) {
        // Nobody reads more of them.
        if self.far.len() < TOLD {
            // As people write it, without the points that lead up.
            let file = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
            let name = repository.inside(&file);
            let name = name.unwrap_or_else(|| file.display().to_string());
            self.note(format!("{name}: {told}"));
        }
    }

    /// Notes `line`, one that the user is shown. Several ways can lead to the same.
    fn note(&mut self, line: String) {
        if self.far.len() < TOLD && !self.far.contains(&line) {
            self.far.push(line);
        }
    }

    /// Takes over what `other` found on another computer.
    pub(super) fn take(&mut self, other: Self) {
        for line in other.far {
            self.note(line);
        }
    }

    /// Looks for links to another computer in `folder`, however deep: that of a repository
    /// where it `is_of_git`, and otherwise one with files, in which further repositories can
    /// lie. Nobody makes such links by a clone, but an archive can bring them. Each folder is
    /// looked into once, whoever leads there, and all of them together have a limit.
    pub(super) fn follow_links(&mut self, repository: &Repository, folder: &Path, is_of_git: bool) {
        // Without the points that lead up, so that it is known when it comes again.
        let folder = &std::path::absolute(folder).unwrap_or_else(|_| folder.to_path_buf());
        let mut folders = vec![folder.clone()];
        while let Some(own) = folders.pop() {
            let is_known = self.followed.iter().any(|known| own.starts_with(known));
            if is_known || self.is_over {
                continue;
            }
            for entry in fs::read_dir(&own).into_iter().flatten().flatten() {
                self.entries += 1;
                if self.entries > ENTRIES || self.passed > LINKS {
                    // What else there is nobody has seen.
                    self.is_over = true;
                    return self.add(repository, folder, "?");
                }
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                let path = entry.path();
                if !is_of_git && entry.file_name().eq_ignore_ascii_case(".git") {
                    self.follow_inner(repository, &own);
                } else if kind.is_dir() {
                    // `git` itself never looks into this one, which can have very many.
                    let is_of_others = entry.file_name().eq_ignore_ascii_case("lfs");
                    if !is_of_git || own != *folder || !is_of_others {
                        folders.push(path);
                    }
                } else if kind.is_symlink() {
                    if let Some(end) = near::far_end(&path) {
                        self.add(repository, &path, &end);
                    } else if path.is_dir() {
                        self.passed += 1;
                        folders.push(path);
                    }
                }
            }
        }
        self.followed.push(folder.clone());
    }

    /// Follows the file in the folder `folder` of a repository that names the one which its
    /// working trees share.
    fn follow_common(&mut self, repository: &Repository, folder: &Path) {
        let named = folder.join("commondir");
        let common = self.read(&named).text().unwrap_or_default();
        if near::reached(folder, common.trim()).is_none() {
            self.add(repository, &named, common.trim());
        }
    }

    /// Looks at the list of files with references that newer versions of `git` have in the
    /// folder `folder` of a repository. They lie beside it.
    fn follow_tables(&mut self, repository: &Repository, folder: &Path) {
        let Some(list) = near::reached(folder, "reftable/tables.list") else {
            // The link itself is told of already.
            return;
        };
        let text = match Content::up_to(&list, LARGEST) {
            Content::Nothing => return,
            Content::Unread => return self.add(repository, &list, "?"),
            content @ Content::Bytes(_) => content.text().unwrap_or_default(),
        };
        let is_other = |line: &&str| line.contains(['/', '\\', ':']);
        for line in text.lines().filter(is_other) {
            self.add(repository, &list, line);
        }
    }

    /// Follows what is called `.git` in `place`, a folder below that of the files, as far as
    /// `git` does it to learn whether another repository lies there and what is checked out
    /// in it. Nobody goes through a link to another computer for that.
    pub(super) fn follow_inner(&mut self, repository: &Repository, place: &Path) {
        if !near::is_near(&repository.root, place) {
            return;
        }
        let dot = place.join(".git");
        if let Some(end) = near::far_end(&dot) {
            return self.add(repository, &dot, &end);
        }
        let Some(found) = near::found(&dot) else {
            return;
        };
        let folder = if found.is_dir() {
            dot
        } else {
            let text = match Content::up_to(&dot, LARGEST) {
                Content::Bytes(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                Content::Nothing => return,
                Content::Unread => return self.add(repository, &dot, "?"),
            };
            let Some(named) = text.strip_prefix("gitdir:").map(str::trim) else {
                return;
            };
            match near::reached(place, named) {
                Some(folder) => folder,
                None => return self.add(repository, &dot, named),
            }
        };
        // It can name any folder of the disk, and one without these is none of `git`.
        let has = |folder: &Path, name: &str| {
            let path = folder.join(name);
            near::exists(&path) || near::leads_far(&path)
        };
        if has(&folder, "HEAD") {
            self.follow_links(repository, &folder, true);
        }
        self.follow_tables(repository, &folder);
        let named = folder.join("commondir");
        let shared = near::read_text(&named).unwrap_or_default();
        let shared = shared.trim();
        match near::reached(&folder, shared) {
            None => self.add(repository, &named, shared),
            Some(common) if has(&common, "objects") => {
                self.follow_links(repository, &common, true);
                self.follow_tables(repository, &common);
            }
            Some(_) => {}
        }
    }

    /// Follows the list of further folders with objects in `folder`, each of them once.
    fn follow_objects(&mut self, repository: &Repository, folder: &Path, deep: usize) {
        let Some(list) = near::reached(folder, "info/alternates") else {
            // The link itself is told of already.
            return;
        };
        let list: PathBuf = list.components().collect();
        if self.files.iter().any(|(own, _)| *own == list) {
            return;
        }
        if self.files.len() >= MOST {
            return self.add(repository, &list, "?");
        }
        let text = match self.read(&list) {
            Content::Nothing => return,
            Content::Unread => return self.add(repository, &list, "?"),
            content @ Content::Bytes(_) => content.text().unwrap_or_default(),
        };
        let lines = text.lines().map(str::trim);
        let lines = lines.filter(|line| !line.is_empty() && !line.starts_with('#'));
        for (index, line) in lines.enumerate() {
            if index == MOST {
                return self.add(repository, &list, "?");
            }
            // One in quotation marks can write its signs in another way.
            let is_plain = !line.starts_with('"');
            match near::reached(folder, line).filter(|_| is_plain && deep < OBJECTS) {
                Some(next) => {
                    self.objects.push(next.clone());
                    self.follow_objects(repository, &next, deep + 1);
                }
                None => self.add(repository, &list, line),
            }
        }
    }

    /// Follows the settings in `file` that name others or the folder of the files.
    fn follow_settings(
        &mut self,
        git: &Git,
        repository: &Repository,
        file: &Path,
        deep: usize,
    ) -> Result<(), Failure> {
        let content = self.read(file);
        // Beyond this `git` gives up.
        if deep > DEEPEST {
            return Ok(());
        }
        let text = match content {
            Content::Nothing => return Ok(()),
            Content::Unread => {
                self.add(repository, file, "?");
                return Ok(());
            }
            content @ Content::Bytes(_) => content.text().unwrap_or_default().to_ascii_lowercase(),
        };
        // Most have neither, and `git` need not be asked.
        if !text.contains("include") && !text.contains("worktree") {
            return Ok(());
        }
        let name = file.to_string_lossy();
        let list = ["config", "--no-includes", "--list", "-z", "--file", &*name];
        let list = git.apart(&[]).read(&repository.root, &list)?;
        let list = String::from_utf8_lossy(&list).into_owned();
        for setting in list.split('\0') {
            if self.far.len() == TOLD {
                break;
            }
            let (name, value) = setting.split_once('\n').unwrap_or((setting, ""));
            let is_file = name.starts_with("include") && name.ends_with(".path");
            let folder = if is_file {
                file.parent().unwrap_or(Path::new(""))
            } else if name == "core.worktree" {
                &repository.folder
            } else {
                continue;
            };
            // One that need not be there.
            let path = value.strip_prefix(":(optional)").unwrap_or(value);
            // The user's own folder and that of `git` are no matter of the repository.
            let is_of_user = path.starts_with('~');
            let of_git = path.strip_prefix("%(prefix)/");
            if is_of_user || of_git.is_some_and(|path| !near::is_far(path)) {
                continue;
            }
            let next = near::reached(folder, of_git.unwrap_or(path));
            match next.filter(|_| self.files.len() < MOST) {
                None => self.add(repository, file, &format!("{name} = {value}")),
                Some(next) if is_file && !self.files.iter().any(|(own, _)| *own == next) => {
                    self.follow_settings(git, repository, &next, deep + 1)?;
                }
                Some(_) => {}
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Links, names_of_packs};
    use crate::testing::Place;

    /// A list of all packs with these `parts`, each with its name and what is in it, that says
    /// how many packs it has.
    fn list(count: u32, parts: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
        let number = u8::try_from(parts.len()).expect("a few");
        let mut table = [&b"MIDX\x01\x01"[..], &[number, 0], &count.to_be_bytes()].concat();
        let mut at = (parts.len() as u64 + 2) * 12;
        let mut rest = Vec::new();
        for (name, part) in parts.iter().chain(&[(b"\0\0\0\0", &b""[..])]) {
            table.extend(name.iter().chain(&at.to_be_bytes()));
            at += part.len() as u64;
            rest.extend(*part);
        }
        [table, rest, vec![7; 20]].concat()
    }

    /// `git` goes to each pack by its name as it stands in the list.
    #[test]
    fn a_list_of_packs_names_only_what_lies_beside_it() {
        let place = Place::new("reach-packs");
        let own = "store/pack/multi-pack-index";
        let read = |bytes: &[u8]| {
            place.write(own, bytes);
            names_of_packs(&place.join(own))
        };
        let names = &b"pack-1a.idx\0pack-2b.idx\0\0\0"[..];
        let (two, other) = ((b"PNAM", names), (b"OIDF", &[1; 8][..]));
        let expected = ["pack-1a.idx".to_owned(), "pack-2b.idx".to_owned()];
        assert_eq!(
            read(&list(2, &[two, other])).as_deref(),
            Some(&expected[..])
        );
        assert_eq!(
            read(&list(2, &[other, two])).as_deref(),
            Some(&expected[..])
        );
        for odd in [
            // More names than there are, two lists of names, none, and an end before the start.
            list(3, &[two, other]),
            list(2, &[two, other, two]),
            list(2, &[other]),
            list(2, &[(b"PNAM", &b"pack-1a.idx"[..])]),
            // Another form, and names that lead elsewhere.
            [&b"XIDX"[..], &list(2, &[two])[4..]].concat(),
            b"MIDX\x01\x01\xFF\0".to_vec(),
            list(1, &[(b"PNAM", b"../../a.idx\0")]),
            list(1, &[(b"PNAM", b"..\\a.idx\0")]),
            list(1, &[(b"PNAM", b"C:a.idx\0")]),
            list(1, &[(b"PNAM", b"\0a.idx\0")]),
        ] {
            assert_eq!(read(&odd), None, "{odd:?}");
        }
        let links = Links {
            folders: vec![place.join("store")],
            far: Vec::new(),
        };
        // Newer versions of `git` have more than one, in a folder beside it.
        assert!(!links.have_plain_packs() || !cfg!(windows));
        place.write(own, list(2, &[two]));
        assert!(links.have_plain_packs());
        let more = "store/pack/multi-pack-index.d/multi-pack-index-1.midx";
        place.write(more, list(2, &[two]));
        assert!(links.have_plain_packs());
        place.write(more, list(3, &[two]));
        assert!(!links.have_plain_packs() || !cfg!(windows));
    }
}
