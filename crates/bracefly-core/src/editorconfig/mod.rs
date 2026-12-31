//! EditorConfig, read by the editor itself after specification 0.17.2: what the
//! `.editorconfig` files from the folder of a file up to the first one that
//! says `root = true` ask for.
//!
//! Of two values the nearer file wins, and in a file the lower one. A key
//! that the editor does not know and a value that it does not support count
//! for nothing, as if the line were not there; `unset` takes a value back. A
//! line that starts with a bracket and is no name of a section starts one
//! that no file belongs to, so that what follows does not end up in the
//! section before it.
//!
//! The specification does not say whether case counts in a path. It does
//! here, as in the implementations of the project.

mod pattern;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::encoding::Encoding;
use crate::file::LineEnding;
use crate::indentation::WIDEST;
use crate::near::Content;
use crate::settings::ForFiles;
use crate::spelling::composed;
use pattern::Pattern;

/// The name of the files.
const NAME: &str = ".editorconfig";

/// The largest file that is read, in bytes. Real ones have a few hundred.
const LARGEST: u64 = 256 << 10;

/// How many steps the sections of all files may take for one path. A hundred that somebody
/// wrote take some ten thousand. What is left then says nothing.
const STEPS: u64 = 5_000_000;

/// How wide a level is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Size {
    /// This many cells.
    Cells(usize),
    /// As wide as a tab.
    Tab,
}

/// What the `.editorconfig` files say of a file, `None` where they say
/// nothing, and what the settings say of every file. By default the files say
/// nothing at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Properties {
    /// What the settings say, for what is still open after the files and the
    /// text itself.
    pub(crate) settings: ForFiles,
    /// `indent_style`: whether a level is a tab instead of spaces.
    pub(crate) tabs: Option<bool>,
    /// `indent_size`.
    size: Option<Size>,
    /// `tab_width` alone, in cells.
    tab_width: Option<usize>,
    /// `end_of_line`.
    line_ending: Option<LineEnding>,
    /// `charset`.
    pub(crate) encoding: Option<Encoding>,
    /// `trim_trailing_whitespace`.
    trims: Option<bool>,
    /// `insert_final_newline`.
    ends: Option<bool>,
}

impl Properties {
    /// Those of a text of which no file says anything, with `settings`.
    pub(crate) fn with(settings: ForFiles) -> Self {
        Self {
            settings,
            ..Self::default()
        }
    }

    /// How many spaces a level has, when the files give a number for it. With
    /// tabs the size of a level says how wide those show.
    pub(crate) fn spaces(&self) -> Option<usize> {
        if self.tabs == Some(true) {
            return None;
        }
        match self.size? {
            Size::Cells(cells) => Some(cells),
            Size::Tab => self.tab_width,
        }
    }

    /// The cells from one tab stop to the next; the size of a level stands
    /// in for it.
    pub(crate) fn tab_width(&self) -> Option<usize> {
        self.tab_width.or(match self.size {
            Some(Size::Cells(cells)) => Some(cells),
            Some(Size::Tab) | None => None,
        })
    }

    /// Whether a save takes the blanks at the end of changed lines away.
    pub(crate) fn trims(&self) -> bool {
        self.trims.unwrap_or(self.settings.trims)
    }

    /// Whether a save lets the text end with a line break.
    pub(crate) fn ends_with_break(&self) -> bool {
        self.ends.unwrap_or(self.settings.ends_with_break)
    }

    /// The line ending of a new file.
    pub(crate) fn line_ending(&self) -> LineEnding {
        self.line_ending.unwrap_or(self.settings.line_ending)
    }

    /// The encoding of a file whose bytes are neither UTF-8 nor marked: the one
    /// place where an existing file listens to `charset`.
    pub(crate) fn single_byte(&self) -> Encoding {
        self.encoding
            .filter(|encoding| encoding.is_single_byte())
            .unwrap_or(Encoding::Windows1252)
    }
}

#[cfg(test)]
impl Properties {
    /// What the files say of every file with the lines `pairs`.
    pub(crate) fn of_pairs(pairs: &str) -> Self {
        let mut properties = Self::default();
        let config = Config::parse(format!("[*]\n{pairs}").as_bytes());
        config.apply("/a", &mut properties, &mut { STEPS });
        properties
    }
}

/// A line of a section that the editor knows; `None` for a value that
/// `unset` takes back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pair {
    Tabs(Option<bool>),
    Size(Option<Size>),
    TabWidth(Option<usize>),
    LineEnding(Option<LineEnding>),
    Encoding(Option<Encoding>),
    Trims(Option<bool>),
    Ends(Option<bool>),
}

impl Pair {
    /// The pair of `key` and `value`, both in small letters; `None` when the
    /// editor does not know the key or does not support the value.
    fn parse(key: &str, value: &str) -> Option<Self> {
        Some(match key {
            "indent_style" => Self::Tabs(read(value, |value| match value {
                "tab" => Some(true),
                "space" => Some(false),
                _ => None,
            })?),
            "indent_size" => Self::Size(read(value, |value| match value {
                "tab" => Some(Size::Tab),
                _ => cells(value).map(Size::Cells),
            })?),
            "tab_width" => Self::TabWidth(read(value, cells)?),
            "end_of_line" => Self::LineEnding(read(value, |value| match value {
                "lf" => Some(LineEnding::Lf),
                "crlf" => Some(LineEnding::CrLf),
                _ => None,
            })?),
            "charset" => Self::Encoding(read(value, |value| match value {
                "utf-8" => Some(Encoding::Utf8),
                "utf-8-bom" => Some(Encoding::Utf8WithBom),
                "utf-16le" => Some(Encoding::Utf16Le),
                "utf-16be" => Some(Encoding::Utf16Be),
                "latin1" => Some(Encoding::Iso8859_1),
                _ => None,
            })?),
            "trim_trailing_whitespace" => Self::Trims(read(value, truth)?),
            "insert_final_newline" => Self::Ends(read(value, truth)?),
            _ => return None,
        })
    }

    /// Puts the value into `properties`.
    const fn set(self, properties: &mut Properties) {
        match self {
            Self::Tabs(tabs) => properties.tabs = tabs,
            Self::Size(size) => properties.size = size,
            Self::TabWidth(width) => properties.tab_width = width,
            Self::LineEnding(ending) => properties.line_ending = ending,
            Self::Encoding(encoding) => properties.encoding = encoding,
            Self::Trims(trims) => properties.trims = trims,
            Self::Ends(ends) => properties.ends = ends,
        }
    }
}

/// The value that `read` finds in `value`, or `None` in it for `unset`.
fn read<T>(value: &str, read: impl FnOnce(&str) -> Option<T>) -> Option<Option<T>> {
    if value == "unset" {
        Some(None)
    } else {
        read(value).map(Some)
    }
}

/// The number of cells that `value` names, if the editor supports it.
fn cells(value: &str) -> Option<usize> {
    let cells = value.parse().ok()?;
    (1..=WIDEST).contains(&cells).then_some(cells)
}

/// The value of a switch.
fn truth(value: &str) -> Option<bool> {
    value.parse().ok()
}

/// A section: what it says of which files.
#[derive(Debug)]
struct Section {
    /// `None` for a section that no file belongs to.
    pattern: Option<Pattern>,
    pairs: Vec<Pair>,
}

/// The content of an `.editorconfig` file.
#[derive(Debug, Default)]
struct Config {
    /// Whether the files of the folders above count for nothing.
    root: bool,
    sections: Vec<Section>,
}

impl Config {
    /// The content of a file with `bytes`. A comment needs no rule: with its
    /// `#` or `;` at the start it is no name of a section and has no key that
    /// the editor knows.
    fn parse(bytes: &[u8]) -> Self {
        let text = String::from_utf8_lossy(bytes);
        let text = text.strip_prefix('\u{FEFF}').unwrap_or(&text);
        let mut config = Self::default();
        for line in text.split('\n').map(str::trim) {
            if let Some(name) = line.strip_prefix('[') {
                config.sections.push(Section {
                    pattern: name.strip_suffix(']').and_then(Pattern::new),
                    pairs: Vec::new(),
                });
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let (key, value) = (key.trim().to_lowercase(), value.trim().to_lowercase());
            match config.sections.last_mut() {
                Some(section) => section.pairs.extend(Pair::parse(&key, &value)),
                None if key == "root" => config.root = truth(&value).unwrap_or(config.root),
                None => {}
            }
        }
        config
    }

    /// The content of the file in `folder`, if there is one that can be
    /// read.
    fn read(folder: &Path) -> Option<Self> {
        let content = Content::up_to(&folder.join(NAME), LARGEST);
        content.bytes().map(|bytes| Self::parse(&bytes))
    }

    /// Puts what the file says of the file at `path` into `properties`; the
    /// path starts in the folder of the file, with a slash before every name.
    /// Its patterns take what they do off `steps`.
    fn apply(&self, path: &str, properties: &mut Properties, steps: &mut u64) {
        let path: Vec<char> = path.chars().collect();
        for section in &self.sections {
            let mut pattern = section.pattern.iter().filter(|_| !section.pairs.is_empty());
            if pattern.any(|pattern| pattern.matches(&path, steps)) {
                for pair in &section.pairs {
                    pair.set(properties);
                }
            }
        }
    }
}

/// The settings, and the `.editorconfig` files of the folders that were looked
/// into, so that many files next to each other cost one look. It is made for
/// the work in hand and dropped after it, because the files can change.
#[derive(Debug, Default)]
pub(crate) struct Conventions {
    settings: ForFiles,
    configs: HashMap<PathBuf, Option<Rc<Config>>>,
}

impl Conventions {
    /// The conventions with `settings`; no folder was looked into yet.
    pub(crate) fn new(settings: ForFiles) -> Self {
        Self {
            settings,
            ..Self::default()
        }
    }

    /// What is said of a text without a file.
    pub(crate) fn without_file(&self) -> Properties {
        Properties {
            settings: self.settings,
            ..Properties::default()
        }
    }

    /// What is said of the file at `path`, which need not exist; an absolute
    /// path, because the folders above it count.
    pub(crate) fn of(&mut self, path: &Path) -> Properties {
        let mut found = Vec::new();
        let mut place = String::new();
        for entry in path.ancestors() {
            let (Some(name), Some(folder)) = (entry.file_name(), entry.parent()) else {
                break;
            };
            place = format!("/{}{place}", composed(&name.to_string_lossy()));
            let config = self
                .configs
                .entry(folder.to_path_buf())
                .or_insert_with(|| Config::read(folder).map(Rc::new));
            if let Some(config) = config {
                found.push((Rc::clone(config), place.clone()));
                if config.root {
                    break;
                }
            }
        }
        let mut properties = self.without_file();
        let mut steps = STEPS;
        for (config, place) in found.iter().rev() {
            config.apply(place, &mut properties, &mut steps);
        }
        properties
    }
}

#[cfg(test)]
mod tests;
