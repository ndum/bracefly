//! The files in which the user describes something of their own: a language, a
//! debugger or a tool that formats. Each kind has a folder beside the settings
//! file, with a TOML file for each. They are read at the start and whenever one
//! of them changes, by whichever program, and count at once in every window.
//! What is wrong in one is told by the bar, as for the settings file.

use std::fs;
use std::io::{self, ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::settings_file::Trouble;
use super::{Workspace, naming};
use crate::save::FileStamp;
use crate::toml::{self, Problem};
use crate::ui::Platform;
use crate::watch::{Scope, Watch};

/// The most files of a kind that are read, and the largest one, in bytes: what
/// is more is a folder that has another use.
pub(super) const MOST: usize = 200;
const LARGEST: u64 = 1 << 20;

/// Something that a file can describe.
pub(super) trait Described: Clone {
    /// The name of its folder.
    const FOLDER: &'static str;

    /// Reads what `text` says, that of the file with the name `id`, and the
    /// lines that do not count. There can be nothing in it that counts.
    ///
    /// # Errors
    ///
    /// When it is no TOML.
    fn read(id: &str, text: &str) -> Result<(Option<Self>, Vec<Problem>), toml::Error>;
}

/// The files of a kind, as the windows share them.
#[derive(Debug)]
pub(super) struct OwnFiles<T> {
    /// Where they lie or are to lie; without a settings file there are none.
    folder: Option<PathBuf>,
    /// The files as they were read last, in the order of their names.
    files: Vec<OwnFile<T>>,
}

impl<T> Default for OwnFiles<T> {
    fn default() -> Self {
        Self {
            folder: None,
            files: Vec::new(),
        }
    }
}

/// One of them.
#[derive(Debug)]
struct OwnFile<T> {
    path: PathBuf,
    /// The file as it was when it was read.
    stamp: FileStamp,
    /// What it describes, if it can be read.
    item: Option<T>,
    trouble: Option<Rc<Trouble>>,
}

impl<T: Described> OwnFile<T> {
    /// Reads the file at `path`, which has `stamp`.
    fn read(path: PathBuf, stamp: FileStamp) -> Self {
        let id = path.file_stem().unwrap_or_default().to_string_lossy();
        let bytes = fs::read(&path).map_err(|error| Trouble::Unread(error.into()));
        let read = bytes.and_then(|bytes| {
            let text = toml::text_of(&bytes).map_err(Trouble::Broken)?;
            T::read(&id, text).map_err(Trouble::Broken)
        });
        let (item, trouble) = match read {
            Ok((item, problems)) => {
                let trouble = (!problems.is_empty()).then_some(Trouble::Lines(problems));
                (item, trouble)
            }
            Err(trouble) => (None, Some(trouble)),
        };
        Self {
            path,
            stamp,
            item,
            trouble: trouble.map(Rc::new),
        }
    }
}

impl<T: Described> OwnFiles<T> {
    /// Those in the folder beside the settings file at `settings`.
    pub(super) fn beside(settings: Option<&Path>) -> Self {
        let folder = settings.and_then(Path::parent);
        let mut files = Self {
            folder: folder.map(|folder| folder.join(T::FOLDER)),
            files: Vec::new(),
        };
        files.follow();
        files
    }

    /// The files in the folder now, in the order of their names.
    fn found(&self) -> Vec<(PathBuf, FileStamp)> {
        let entries = self.folder.as_ref().map(fs::read_dir);
        let is_toml = |path: &PathBuf| {
            let extension = path.extension();
            extension.is_some_and(|extension| extension.eq_ignore_ascii_case("toml"))
        };
        let mut paths: Vec<PathBuf> = entries
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(is_toml)
            .collect();
        paths.sort_unstable();
        paths.truncate(MOST);
        let file = |path: PathBuf| {
            let stamp = FileStamp::of(&path).ok()?;
            (stamp.len <= LARGEST && path.is_file()).then_some((path, stamp))
        };
        paths.into_iter().filter_map(file).collect()
    }

    /// Reads the files that changed since the last time. Returns whether that
    /// changed what they describe, or what is wrong with them.
    pub(super) fn follow(&mut self) -> bool {
        let told = self.trouble();
        let mut before = std::mem::take(&mut self.files);
        let mut has_changed = false;
        for (path, stamp) in self.found() {
            let is_known = |file: &OwnFile<T>| {
                // One that could not be read is tried again.
                let is_unread = matches!(file.trouble.as_deref(), Some(Trouble::Unread(_)));
                file.path == path && file.stamp.same_content(stamp) && !is_unread
            };
            self.files.push(match before.iter().position(is_known) {
                Some(index) => before.swap_remove(index),
                None => {
                    let file = OwnFile::read(path, stamp);
                    has_changed |= file.item.is_some();
                    file
                }
            });
        }
        has_changed |= before.iter().any(|file| file.item.is_some());
        has_changed | (self.trouble() != told)
    }

    /// What they describe, in the order of their names.
    pub(super) fn items(&self) -> Vec<T> {
        let items = self.files.iter().filter_map(|file| file.item.clone());
        items.collect()
    }

    /// What is wrong with the first of them that has something wrong, and which
    /// one that is.
    pub(super) fn trouble(&self) -> Option<(Rc<Trouble>, PathBuf)> {
        let mut files = self.files.iter();
        files.find_map(|file| Some((file.trouble.clone()?, file.path.clone())))
    }

    /// Where the files lie or are to lie.
    pub(super) fn folder(&self) -> Option<PathBuf> {
        self.folder.clone()
    }

    /// What has to be watched to hear of a change, once the folder is there.
    pub(super) fn watch(&self) -> Option<Watch> {
        let folder = self.folder.clone().filter(|folder| folder.is_dir())?;
        Some(Watch::new(folder, Scope::Own).of_user())
    }
}

/// Makes the file at `path` with `text`, and its folder, unless there is one.
pub(super) fn make_first(path: &Path, text: &str) -> io::Result<()> {
    path.parent().map_or(Ok(()), fs::create_dir_all)?;
    match fs::File::create_new(path) {
        Ok(mut file) => file.write_all(text.as_bytes()),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

/// Makes a new file with `text` in `folder`, called `name` or, where such ones
/// are there, with a number behind it; `None` when there are too many.
fn new_file(folder: &Path, name: &str, text: &str) -> io::Result<Option<PathBuf>> {
    fs::create_dir_all(folder)?;
    let numbered = (2..=MOST).map(|number| format!("{name}-{number}"));
    for name in std::iter::once(name.to_owned()).chain(numbered) {
        let path = folder.join(name).with_extension("toml");
        match fs::File::create_new(&path) {
            Ok(mut file) => return file.write_all(text.as_bytes()).map(|()| Some(path)),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Ok(None)
}

impl Workspace {
    /// Opens a new file with `text` in `folder`, which describes something of
    /// the user's own, as a tab. Returns whether the window changed.
    pub(super) fn add_own_file(
        &mut self,
        folder: Option<PathBuf>,
        name: &str,
        text: &str,
        platform: &mut dyn Platform,
    ) -> bool {
        let made = folder.map(|folder| new_file(&folder, name, text));
        match made.transpose() {
            Ok(Some(Some(path))) => {
                self.editor.borrow_mut().settings.follow();
                self.open_path(&path, platform)
            }
            Ok(_) => false,
            Err(error) => {
                platform.show_error(&naming::not_created(error, self.language));
                false
            }
        }
    }
}
