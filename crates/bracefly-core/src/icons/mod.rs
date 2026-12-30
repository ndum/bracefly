//! The icons of the interface: those of the strip and of the buttons, and one
//! for each kind of file.
//!
//! All of them are drawings of this editor. None is the logo of a language or
//! of a program: a language shows as a badge with its letters, and a format as
//! a picture of what it is for. What each one looks like stands in
//! [`drawings`], and [`paths`] turns that into pixels, once for every size. The
//! icon of the editor itself is in [`logo`].

mod cells;
mod drawings;
mod logo;
mod paths;

use std::path::Path;

use crate::frame::Color;
use crate::lang::Language;
use crate::theme::Appearance;

pub use self::cells::CellSign;
pub(crate) use self::drawings::{
    BLUE, Drawing, GOLD, GREEN, GREY, HASH, KNOBS, ORANGE, PICTURE, PINK, PROMPT, RED, TEAL, TEXT,
    VIOLET,
};
pub(crate) use self::logo::parts as logo;
pub(crate) use self::paths::{Paint, Shape, rasterize};

/// What an icon stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    // The program and its areas.
    /// The icon of the editor.
    Logo,
    /// The files of the window's folder.
    Files,
    /// The search.
    Find,
    /// The settings.
    Settings,
    /// The terminal.
    Terminal,
    /// What a file had before.
    History,
    /// The repository and its branches.
    Branch,
    // The sections of the settings.
    /// How the windows look.
    Look,
    /// How the text looks.
    Letter,
    /// The typing.
    Keyboard,
    /// The saving.
    Save,
    /// The languages.
    Languages,
    /// The keys of the commands.
    Shortcut,
    /// The program itself.
    About,
    /// That something is safe.
    Shield,
    // What shows of a text in Markdown.
    /// The text.
    Lines,
    /// The text and its preview.
    Halves,
    /// The preview.
    Preview,
    /// That a task is done.
    Done,
    // What the checks of a request say.
    /// They passed.
    Passed,
    /// One failed.
    Failed,
    /// They still run.
    Pending,
    // What the work with a server shows.
    /// That something can go wrong.
    Warning,
    /// What everybody can see.
    Globe,
    /// What only some can see.
    Private,
    /// A server.
    Server,
    /// Those who own something together.
    People,
    /// A request to take over a branch.
    Request,
    /// Fetches the commits of a server.
    Fetch,
    /// Takes the commits of a server over.
    Pull,
    /// Hands one's own commits to a server.
    Push,
    // What runs and debugs a program.
    /// Starts it.
    Run,
    /// Starts it with a debugger, and shows what that tells.
    Bug,
    /// Has it go on to the next breakpoint.
    Resume,
    /// Has it go on by a line.
    StepOver,
    /// Has it go into what the line calls.
    StepInto,
    /// Has it go on to the end of what it is in.
    StepOut,
    /// Ends it.
    Stop,
    /// The line at which it stands.
    Here,
    // The buttons.
    /// Closes something.
    Close,
    /// Something that has not been saved.
    Unsaved,
    /// Adds one more.
    Add,
    /// Offers others.
    More,
    /// Hides a part of the window.
    Hide,
    /// An open folder or section.
    Opened,
    /// A closed one.
    Closed,
    // The buttons of a window.
    /// Hides the window.
    Minimize,
    /// Fills the screen with the window.
    Maximize,
    /// Gives the window its size back.
    Restore,
    /// Closes the window.
    CloseWindow,
    // The kinds of files.
    /// A folder.
    Folder,
    /// A file of which nothing is known.
    File,
    /// Text without a format.
    Text,
    /// A program text in a language.
    Code(Language),
    /// A file that a program locked its choices in, such as `Cargo.lock`.
    Lock,
    /// What Git reads.
    Git,
    /// A picture.
    Picture,
    /// Several files in one.
    Archive,
    /// A document with a layout, such as a PDF.
    Document,
    /// A font.
    Font,
    /// Sound or film.
    Media,
    /// A key or a certificate.
    Key,
    /// A table.
    Table,
    /// A program or a library.
    Program,
    // What a name stands for.
    /// A function.
    Function,
    /// A type.
    Type,
    /// What belongs to an object.
    Field,
    /// What never changes.
    Constant,
    /// A variable.
    Variable,
    /// What holds names, such as a package.
    Module,
    // The terminal.
    /// A sign that fills its cell of a terminal, whose size it has.
    Cell(CellSign),
}

/// The colour of a part of an icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tint {
    /// That of the text beside the icon.
    Given,
    /// One of its own for light windows and one for dark ones.
    Own(Color, Color),
}

impl Tint {
    /// The colour in windows of `appearance` for an icon that is asked for in
    /// `color`, whose opacity counts for every part.
    pub(crate) fn color(self, appearance: Appearance, color: Color) -> Color {
        let own = match (self, appearance) {
            (Self::Given, _) => return color,
            (Self::Own(light, _), Appearance::Light) => light,
            (Self::Own(_, dark), Appearance::Dark) => dark,
        };
        let opacity = u16::from(own.a) * u16::from(color.a) / 255;
        own.with_alpha(u8::try_from(opacity).unwrap_or(u8::MAX))
    }
}

/// What an icon shows in one colour.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Part {
    pub(crate) tint: Tint,
    pub(crate) shapes: Vec<Shape>,
}

/// The extensions of the files that are no text or have a meaning beyond their
/// language, in small letters.
const EXTENSIONS: &[(Icon, &[&str])] = &[
    (Icon::Lock, &["lock"]),
    (
        Icon::Picture,
        &[
            "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "icns", "svg", "tif", "tiff",
            "avif", "heic", "psd",
        ],
    ),
    (
        Icon::Archive,
        &[
            "zip", "gz", "tgz", "xz", "bz2", "7z", "tar", "rar", "zst", "jar", "war", "whl",
            "crate", "dmg", "iso", "cab", "msi", "deb", "rpm", "apk",
        ],
    ),
    (
        Icon::Document,
        &[
            "pdf", "doc", "docx", "odt", "rtf", "ppt", "pptx", "odp", "epub",
        ],
    ),
    (Icon::Font, &["ttf", "otf", "woff", "woff2", "ttc", "eot"]),
    (
        Icon::Media,
        &[
            "mp3", "wav", "ogg", "flac", "m4a", "mp4", "mov", "webm", "avi", "mkv",
        ],
    ),
    (
        Icon::Key,
        &[
            "pem", "crt", "cer", "key", "pub", "p12", "pfx", "asc", "gpg",
        ],
    ),
    (Icon::Table, &["csv", "tsv", "xls", "xlsx", "ods"]),
    (
        Icon::Program,
        &[
            "exe", "dll", "so", "dylib", "lib", "a", "o", "obj", "pdb", "rlib", "rmeta", "class",
            "pyc", "wasm", "bin", "sys",
        ],
    ),
];

/// The names, in small letters, of files with an icon of their own.
const NAMES: &[(Icon, &[&str])] = &[
    (
        Icon::Git,
        &[
            ".gitattributes",
            ".gitconfig",
            ".gitignore",
            ".gitkeep",
            ".gitmodules",
            ".mailmap",
        ],
    ),
    (
        Icon::Lock,
        &[
            "package-lock.json",
            "npm-shrinkwrap.json",
            "pnpm-lock.yaml",
            "go.sum",
        ],
    ),
    (
        Icon::Text,
        &[
            "authors",
            "changelog",
            "copying",
            "license",
            "licence",
            "notice",
            "readme",
        ],
    ),
];

impl Icon {
    /// What it shows, from the lowest part to the one that covers the others.
    pub(crate) fn parts(self) -> Vec<Part> {
        drawings::parts(self)
    }

    /// The icon of a file by its `name`.
    pub(crate) fn of_file(name: &str) -> Self {
        let small = name.to_lowercase();
        let named = |list: &[(Self, &[&str])], word: &str| {
            let row = list.iter().find(|(_, words)| words.contains(&word));
            row.map(|(icon, _)| *icon)
        };
        let extension = small
            .rsplit_once('.')
            .map_or("", |(_, extension)| extension);
        let own = named(NAMES, &small).or_else(|| named(EXTENSIONS, extension));
        own.unwrap_or_else(|| match Language::detect(Path::new(&small), "") {
            Language::PlainText if ["txt", "text", "log"].contains(&extension) => Self::Text,
            Language::PlainText => Self::File,
            language => Self::Code(language),
        })
    }
}

#[cfg(test)]
mod tests;
