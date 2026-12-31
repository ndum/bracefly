//! Reading and writing text files.
//!
//! A file is read into a [`Rope`] in one of the encodings of
//! [`crate::encoding`], with its line endings unchanged, so that writing it
//! back gives the same bytes. A file whose bytes would not come back opens
//! read-only, and so does one that the system does not let the editor write;
//! [`Lock`] says which.
//!
//! Saving goes through [`ReplaceFile`]: the new content is written to a
//! temporary file, which then replaces the file in one step, so that a crash
//! cannot leave a half-written file. The platform crates implement it with
//! `ReplaceFileW` on Windows and `replaceItemAt` on macOS, which keep the
//! file's metadata; [`RenameReplace`] is the portable fallback that the tests
//! use. Such a replace needs no right to write the file itself, so whether the
//! system allows that is asked before. What is written writes itself out
//! ([`WriteOut`]), a text block by block, so that a large one never stands in
//! memory twice.

mod lock;
mod replace;

use std::fmt;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::comparing::{BLOCK, Content};
use crate::encoding::{Decoder, Encoding, Fallback, Lacking, NotText};
use crate::rope::{Rope, TextSummary};
use crate::save::FileStamp;
use crate::spelling::composed;
use crate::system_error::SystemError;
pub use lock::Lock;
pub(crate) use lock::{is_online_only, is_protected};
pub(crate) use replace::{Guarded, Torn};
pub use replace::{
    RenameReplace, ReplaceFile, Way, WriteOut, alone, make_temporary, replace_through_temporary,
    write_in_place,
};

/// The first bytes of a file, which are looked at before the rest is read:
/// most files that are not text show it there, and most of the others end
/// before.
pub(crate) const START: usize = 64 << 10;

#[cfg(test)]
thread_local! {
    /// How often the test asked for a final path.
    pub(crate) static ASKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `path` in one spelling for all that name the same file. Windows compares names sign by
/// sign in large letters, but not those of which the large one belongs to another small
/// one, such as the sign for Kelvin beside the K; macOS takes these for the same.
fn folded(path: &str) -> String {
    if !cfg!(windows) || path.is_ascii() {
        return path.to_lowercase();
    }
    let one = |sign: char| {
        let (mut large, mut small) = (sign.to_uppercase(), sign.to_lowercase());
        match (large.next(), large.next(), small.next(), small.next()) {
            (Some(large), None, Some(small), None) => {
                // From either side the way leads back.
                let has_way = |from: char, to: char| from.to_uppercase().eq([to]);
                let has_way_back = |from: char, to: char| from.to_lowercase().eq([to]);
                let is_small = has_way_back(large, sign);
                let is_large = has_way(small, sign);
                if is_small || is_large { small } else { sign }
            }
            _ => sign,
        }
    };
    path.chars().map(one).collect()
}

/// `path` as the editor compares files: its final path, without regard to case,
/// as both systems compare names, and to how accents are spelled.
pub(crate) fn file_key(path: &Path) -> Option<String> {
    #[cfg(test)]
    ASKED.set(ASKED.get() + 1);
    let path = fs::canonicalize(path).ok().or_else(|| {
        // A file that does not exist yet: its folder and its name.
        let folder = fs::canonicalize(path.parent()?).ok()?;
        Some(folder.join(path.file_name()?))
    })?;
    Some(name_key(&path.to_string_lossy()))
}

/// The path `name`, or a part of one, in the spelling of [`file_key`]. What is compared with
/// such a key has to be in it, too: small letters alone are another spelling.
pub(crate) fn name_key(name: &str) -> String {
    folded(&composed(name))
}

/// The line ending that new lines of a file get.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineEnding {
    /// A line feed, `\n`, on both systems that of new files.
    #[default]
    Lf,
    /// A carriage return and a line feed, `\r\n`.
    CrLf,
}

impl LineEnding {
    /// Both, in the order of the list to choose from.
    pub const ALL: [Self; 2] = [Self::Lf, Self::CrLf];

    /// The bytes of the line ending.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::CrLf => "\r\n",
        }
    }

    /// The name for the interface.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::CrLf => "CRLF",
        }
    }

    /// The one that the programs of this system write.
    pub(crate) const fn of_the_system() -> Self {
        if cfg!(windows) { Self::CrLf } else { Self::Lf }
    }
}

/// How many lines of a text end in each way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Endings {
    /// With a line feed alone.
    lf: usize,
    /// With a carriage return and a line feed.
    crlf: usize,
}

impl Endings {
    /// The line ending of most lines; a line feed when there are as many of
    /// each, or no line break at all.
    pub(crate) const fn most(self) -> LineEnding {
        if self.crlf > self.lf {
            LineEnding::CrLf
        } else {
            LineEnding::Lf
        }
    }

    /// Whether both kinds occur.
    pub(crate) const fn mixed(self) -> bool {
        self.lf > 0 && self.crlf > 0
    }
}

impl From<TextSummary> for Endings {
    fn from(text: TextSummary) -> Self {
        Self {
            lf: text.line_feeds - text.crlfs,
            crlf: text.crlfs,
        }
    }
}

/// A text file as the editor holds it; by default an empty one.
#[derive(Clone, Debug, Default)]
pub struct TextFile {
    /// The text, with every line ending as the file has it.
    pub text: Rope,
    /// The encoding to write the text back in.
    pub encoding: Encoding,
    /// The line ending for new lines: the one most lines of the file end with,
    /// and a line feed for a file without line breaks.
    pub line_ending: LineEnding,
    /// Whether bytes of the file that was read are no text in its encoding, so
    /// that writing the text would change them, or the whole file is none and
    /// only shows as one.
    pub lossy: bool,
}

impl TextFile {
    /// Turns the bytes of a file into a text file.
    ///
    /// # Errors
    ///
    /// [`ReadError::NotText`] for bytes that are not text.
    pub fn decode(bytes: &[u8]) -> Result<Self, ReadError> {
        Self::decode_as(bytes, Encoding::Windows1252)
    }

    /// The same, in `single_byte` when the bytes are neither marked nor UTF-8.
    ///
    /// # Errors
    ///
    /// As [`Self::decode`].
    pub(crate) fn decode_as(bytes: &[u8], single_byte: Encoding) -> Result<Self, ReadError> {
        let mut decoder = Decoder::new(single_byte);
        let taken = decoder.take(bytes)?;
        Self::decoded(decoder, &bytes[taken..])
    }

    /// The text file of which `decoder` had all bytes but the last ones,
    /// `rest`.
    fn decoded(decoder: Decoder, rest: &[u8]) -> Result<Self, ReadError> {
        let (text, encoding, lossy) = decoder.finish(rest)?;
        let line_ending = Endings::from(text.summary()).most();
        Ok(Self {
            text,
            encoding,
            line_ending,
            lossy,
        })
    }

    /// The bytes to write: the text in its encoding, after a byte order mark
    /// if that has one.
    ///
    /// # Errors
    ///
    /// The first character that the encoding cannot hold.
    pub fn encode(&self) -> Result<Vec<u8>, Lacking> {
        self.encoding.encode(self.pieces(), self.text.len_bytes())
    }

    /// The text, piece by piece.
    fn pieces(&self) -> impl Iterator<Item = &str> {
        self.text.chunks(0..self.text.len_bytes())
    }

    /// Whether the encoding has every character of the text.
    ///
    /// # Errors
    ///
    /// The first character that it cannot hold.
    pub(crate) fn holds(&self) -> Result<(), Lacking> {
        self.encoding.holds(self.pieces())
    }

    /// Reads the file at `path`; of one that its first bytes show not to be
    /// text, only those.
    ///
    /// # Errors
    ///
    /// As [`TextFile::decode`], and [`ReadError::Io`] if the file cannot be
    /// read.
    pub fn read(path: &Path) -> Result<Self, ReadError> {
        Self::read_as(path, Encoding::Windows1252)
    }

    /// Reads the file at `path` as [`Self::read`] does, in `single_byte` when
    /// its bytes are neither marked nor UTF-8.
    ///
    /// # Errors
    ///
    /// As [`Self::read`].
    pub(crate) fn read_as(path: &Path, single_byte: Encoding) -> Result<Self, ReadError> {
        Opened::of(path)?.read(single_byte, |_, _| Ok(()))
    }

    /// Writes the file to `path` through `replace`, unless the system does not
    /// let the editor write it.
    ///
    /// # Errors
    ///
    /// Why it is not written; the file at `path` then keeps its content.
    pub fn write(
        &self,
        path: &Path,
        replace: &(impl ReplaceFile + ?Sized),
    ) -> Result<(), WriteError> {
        self.holds().map_err(WriteError::Lacking)?;
        write_out(path, self, replace)
    }
}

/// The bytes of the text in its encoding, which holds it
/// ([`TextFile::holds`]).
impl WriteOut for TextFile {
    fn write_out(&self, to: &mut dyn Write) -> io::Result<()> {
        self.encoding
            .in_blocks(self.pieces(), BLOCK, |block| to.write_all(block))
    }
}

/// A file that is open to be read, with its first bytes.
#[derive(Debug)]
pub(crate) struct Opened {
    file: File,
    /// How the file was before any of its bytes were read, so that a change
    /// meanwhile shows as one.
    pub(crate) stamp: Option<FileStamp>,
    /// How many bytes it had then.
    pub(crate) length: u64,
    /// The first bytes, at most [`START`].
    start: Vec<u8>,
}

impl Opened {
    /// Opens the file at `path` and reads its first bytes.
    ///
    /// # Errors
    ///
    /// If the system does not let it be read.
    pub(crate) fn of(path: &Path) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let metadata = file.metadata()?;
        let length = metadata.len();
        let first = usize::try_from(length).unwrap_or(usize::MAX).min(START);
        // With one byte more, the end of the file shows without more memory.
        let mut start = Vec::with_capacity(first + 1);
        Read::by_ref(&mut file)
            .take(START as u64)
            .read_to_end(&mut start)?;
        Ok(Self {
            file,
            stamp: FileStamp::from_metadata(&metadata).ok(),
            length,
            start,
        })
    }

    /// Whether the first bytes are all that the file has.
    pub(crate) const fn is_whole(&self) -> bool {
        self.start.len() < START
    }

    /// The bytes of the text, which can be held against a text of the editor
    /// as they are when the file is in UTF-8: `None` when it does not start
    /// as one in `encoding` does, when that is no UTF-8, and for a file that
    /// does not say how long it is. Whether all of it is UTF-8 is not known.
    pub(crate) fn in_utf8(&mut self, encoding: Encoding) -> Option<InFile<'_>> {
        let mark = encoding.utf8_mark_of(&self.start)?;
        let length = usize::try_from(self.length).ok()?;
        (length >= self.start.len()).then_some(InFile {
            file: &mut self.file,
            mark,
            length: length - mark,
        })
    }

    /// Has the file read from its start on, after [`Self::in_utf8`] was read
    /// at other places.
    ///
    /// # Errors
    ///
    /// If the system does not let it.
    pub(crate) fn back_to_start(&mut self) -> io::Result<()> {
        let behind = SeekFrom::Start(self.start.len() as u64);
        self.file.seek(behind).map(|_| ())
    }

    /// Reads the text of the file, block by block, as `fallback` says when its
    /// bytes are neither marked nor UTF-8. Before each block after the first
    /// bytes, `go_on` is told how many bytes are read and how much text they
    /// gave.
    ///
    /// # Errors
    ///
    /// As [`TextFile::read`], and what `go_on` ends it with.
    pub(crate) fn read<E: From<ReadError>>(
        self,
        fallback: impl Into<Fallback>,
        mut go_on: impl FnMut(u64, usize) -> Result<(), E>,
    ) -> Result<TextFile, E> {
        let is_whole = self.is_whole();
        let Self {
            mut file, start, ..
        } = self;
        let mut decoder = Decoder::new(fallback);
        let taken = decoder.take(&start).map_err(ReadError::from)?;
        if is_whole {
            return Ok(TextFile::decoded(decoder, &start[taken..])?);
        }
        // What the decoder leaves comes again before the next block.
        let mut left = start.len() - taken;
        let mut buffer = vec![0; BLOCK];
        buffer[..left].copy_from_slice(&start[taken..]);
        let mut read = start.len() as u64;
        drop(start);
        loop {
            go_on(read, decoder.text_length())?;
            let end = match file.read(&mut buffer[left..]) {
                Ok(0) => break,
                Ok(more) => {
                    read += more as u64;
                    left + more
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => return Err(ReadError::Io(error).into()),
            };
            let taken = decoder.take(&buffer[..end]).map_err(ReadError::from)?;
            buffer.copy_within(taken..end, 0);
            left = end - taken;
        }
        Ok(TextFile::decoded(decoder, &buffer[..left])?)
    }
}

/// The text of an open file in UTF-8.
#[derive(Debug)]
pub(crate) struct InFile<'a> {
    file: &'a mut File,
    /// How many bytes come before it.
    mark: usize,
    /// How many it had when the file was opened.
    length: usize,
}

impl Content for InFile<'_> {
    type Error = io::Error;

    fn length(&self) -> usize {
        self.length
    }

    /// A file that got shorter meanwhile is still being written by another
    /// program.
    fn read_at(&mut self, at: usize, into: &mut [u8]) -> io::Result<()> {
        let start = SeekFrom::Start((self.mark + at) as u64);
        self.file.seek(start)?;
        let read = self.file.read_exact(into);
        read.map_err(|error| match error.kind() {
            ErrorKind::UnexpectedEof => ErrorKind::ResourceBusy.into(),
            _ => error,
        })
    }
}

/// Writes `contents` to the file at `path` as [`TextFile::write`] does.
///
/// # Errors
///
/// Why it is not written; the file at `path` then keeps its content.
pub(crate) fn write_out(
    path: &Path,
    contents: &dyn WriteOut,
    replace: &(impl ReplaceFile + ?Sized),
) -> Result<(), WriteError> {
    if let Some(lock) = Lock::of(path) {
        return Err(WriteError::Locked(lock));
    }
    replace.write_file(path, contents).map_err(|error| {
        let torn = Torn::of(&error).map(|torn| WriteError::Torn(torn.whole.clone()));
        torn.unwrap_or_else(|| WriteError::System(error.into()))
    })
}

/// Why a file could not be read as text.
#[derive(Debug)]
pub enum ReadError {
    /// The bytes are not text: they are not valid UTF-8 and hold a zero byte.
    NotText,
    /// The file could not be read.
    Io(io::Error),
}

impl fmt::Display for ReadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotText => formatter.write_str("the file is not text"),
            Self::Io(error) => write!(formatter, "the file cannot be read: {error}"),
        }
    }
}

impl std::error::Error for ReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::NotText => None,
        }
    }
}

impl From<io::Error> for ReadError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<NotText> for ReadError {
    fn from(_: NotText) -> Self {
        Self::NotText
    }
}

/// Why a text was not written to its file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteError {
    /// The encoding of the file cannot hold a character of the text.
    Lacking(Lacking),
    /// The file cannot be written.
    Locked(Lock),
    /// Another program wrote or removed it since the editor looked at it last.
    Overtaken,
    /// The system failed to write it.
    System(SystemError),
    /// The same, in the middle of the file, which holds neither the old text nor all of the
    /// new one now. The new one is whole in this other file.
    Torn(PathBuf),
}

/// The file behind the link at `path`; `None` where no link lies or where it
/// leads nowhere.
pub(crate) fn behind_link(path: &Path) -> Option<PathBuf> {
    let is_link = fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_symlink());
    is_link.then(|| fs::canonicalize(path).ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::{Endings, LineEnding, ReadError, RenameReplace, ReplaceFile as _};
    use super::{START, TextFile, WriteError, WriteOut as _, behind_link, folded};
    use crate::comparing::BLOCK;
    use crate::encoding::{Encoding, Lacking};
    use crate::rope::{Rope, TextSummary};
    use crate::testing::Place;
    use std::fmt::Write as _;

    /// Two files would be taken for one, and a text shown for the other.
    #[test]
    fn names_are_the_same_only_where_the_system_takes_them_for_that() {
        for (one, other) in [
            ("a", "A"),
            ("k", "K"),
            ("\u{E4}", "\u{C4}"),
            ("\u{436}", "\u{416}"),
        ] {
            assert_eq!(folded(one), folded(other), "{one}");
        }
        for (one, other) in [
            ("K", "\u{212A}"),
            ("s", "\u{17F}"),
            ("\u{DF}", "ss"),
            ("i", "\u{131}"),
        ] {
            let is_same = folded(one) == folded(other);
            // Those of macOS that are more than one sign are not told here.
            let expected = !cfg!(windows) && other == "\u{212A}";
            assert_eq!(is_same, expected, "{one} {other}");
        }
    }

    #[test]
    fn a_file_comes_back_byte_for_byte() {
        for (bytes, encoding, line_ending) in [
            (
                "let a = 1;\r\nlet b = «zwei»;\n€ und 😀\r\n".as_bytes(),
                Encoding::Utf8,
                LineEnding::CrLf,
            ),
            (
                b"\xEF\xBB\xBFfirst\nsecond\n",
                Encoding::Utf8WithBom,
                LineEnding::Lf,
            ),
            (
                b"\xFF\xFEa\x00\r\x00\n\x00",
                Encoding::Utf16Le,
                LineEnding::CrLf,
            ),
            (
                b"\xFE\xFF\x00a\x00\n\xD8\x3D\xDE\x00",
                Encoding::Utf16Be,
                LineEnding::Lf,
            ),
            (
                b"Gr\xF6sse\r\n\x80 5\x81",
                Encoding::Windows1252,
                LineEnding::CrLf,
            ),
        ] {
            let file = TextFile::decode(bytes).expect("text");
            assert_eq!((file.encoding, file.line_ending), (encoding, line_ending));
            assert!(!file.lossy);
            assert_eq!(file.encode().as_deref(), Ok(bytes));
        }
        assert!(matches!(
            TextFile::decode(b"\x00\x01\xFF\xFE binary"),
            Err(ReadError::NotText)
        ));
        assert!(TextFile::decode(b"\xFF\xFEa").expect("text").lossy);
    }

    #[test]
    fn new_lines_follow_most_lines_and_default_to_a_line_feed() {
        // How many end each way.
        for (text, lf, crlf) in [
            ("a\r\nb\nc\r\n", 1, 2),
            ("a\r\nb\n", 1, 1),
            ("\r\n\r\r\n\n", 1, 2),
            ("no line break\r", 0, 0),
            ("", 0, 0),
        ] {
            let endings = Endings::from(TextSummary::of(text));
            assert_eq!(endings, Endings { lf, crlf }, "{text:?}");
            let most = if crlf > lf {
                LineEnding::CrLf
            } else {
                LineEnding::Lf
            };
            assert_eq!(endings.most(), most);
            assert_eq!(endings.mixed(), lf > 0 && crlf > 0);
        }
        assert_eq!(LineEnding::CrLf.as_str(), "\r\n");
        assert_eq!(LineEnding::default(), LineEnding::Lf);
    }

    #[test]
    fn a_large_file_is_written_and_read_back_unchanged() {
        let place = Place::new("large-file");
        let path = place.join("large-100000.txt");
        let mut text = String::new();
        for line in 0..100_000 {
            let _ = write!(text, "    const value{line} = \"Grösse {line}\";");
            text.push_str(if line % 7 == 0 { "\r\n" } else { "\n" });
        }
        std::fs::write(&path, &text).expect("the test file can be written");

        let mut file = TextFile::read(&path).expect("the file reads as UTF-8");
        assert_eq!(file.text.len_lines(), 100_001);
        assert_eq!(file.line_ending, LineEnding::Lf);
        file.write(&path, &RenameReplace)
            .expect("the file can be replaced");
        assert_eq!(std::fs::read(&path).expect("readable"), text.as_bytes());

        let at = file.text.line_to_byte(50_000);
        file.text.insert(at, "inserted line\n");
        file.write(&path, &RenameReplace)
            .expect("the file can be replaced");
        text.insert_str(at, "inserted line\n");
        assert_eq!(std::fs::read(&path).expect("readable"), text.as_bytes());

        let entries = std::fs::read_dir(&*place).expect("listable").count();
        assert_eq!(entries, 1, "no temporary file is left");
    }

    /// A file that notes how much it gets at once.
    #[derive(Default)]
    struct Noted {
        bytes: Vec<u8>,
        most: usize,
    }

    impl std::io::Write for Noted {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.most = self.most.max(bytes.len());
            self.bytes.write(bytes)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_large_text_is_written_block_by_block() {
        let line = "a line with Gr\u{F6}sse in it\r\n";
        let text = line.repeat(3 * BLOCK / line.len());
        for encoding in Encoding::ALL {
            let mut file = TextFile::decode(text.as_bytes()).expect("text");
            file.encoding = encoding;
            let mut noted = Noted::default();
            file.write_out(&mut noted).expect("it takes everything");
            assert!(noted.bytes == file.encode().expect("it holds the text"));
            assert!((BLOCK..BLOCK + 8192).contains(&noted.most), "{encoding:?}");
        }
    }

    #[test]
    fn the_first_part_of_a_file_decides_only_what_it_can() {
        let place = Place::new("first-part");
        let read = |bytes: &[u8]| {
            place.write("a", bytes);
            TextFile::read(&place.join("a"))
        };
        // A character on the edge of the first part, after a zero byte.
        let mut text = vec![b'a'; START - 1];
        text[7] = 0;
        text.extend_from_slice("ä and more".as_bytes());
        let file = read(&text).expect("valid UTF-8");
        assert_eq!(file.encoding, Encoding::Utf8);
        assert_eq!(file.text.len_bytes(), text.len());
        // What is no text shows in the first part, or only after it.
        let mut early = vec![b'a'; 2 * START];
        early[7] = 0;
        early[8] = 0xFF;
        assert!(matches!(read(&early), Err(ReadError::NotText)));
        let mut late = vec![b'a'; 2 * START];
        late[7] = 0;
        late[START + 7] = 0xFF;
        assert!(matches!(read(&late), Err(ReadError::NotText)));
        // Without the zero it is Windows-1252.
        late[7] = b'a';
        let old = read(&late).expect("text");
        assert_eq!(old.encoding, Encoding::Windows1252);
        assert_eq!(old.encode(), Ok(late));
        assert!(matches!(
            TextFile::read(&place.join("missing")),
            Err(ReadError::Io(_))
        ));
    }

    #[test]
    fn a_link_is_followed_to_the_file_behind_it() {
        let place = Place::new("link");
        let content = |name: &str| std::fs::read(place.join(name)).expect("readable");
        let write = |name: &str| RenameReplace.write_file(&place.join(name), b"new");
        place.write("other/a.txt", "old");
        std::fs::create_dir(place.join("links")).expect("a folder");
        place.link_file("links/one", &place.join("other/a.txt"));
        place.link_file("links/two", &place.join("links/one"));
        let behind = std::fs::canonicalize(place.join("other/a.txt")).ok();
        for name in ["links/one", "links/two"] {
            assert_eq!(behind_link(&place.join(name)), behind);
            place.write("other/a.txt", "old");
            write(name).expect("the file can be replaced");
            assert_eq!(content("other/a.txt"), b"new");
        }
        // Both are still links, and the temporary file lay beside the file.
        for (folder, count) in [("links", 2), ("other", 1)] {
            let entries = std::fs::read_dir(place.join(folder)).expect("listable");
            assert_eq!(entries.count(), count);
        }
        assert_eq!(behind_link(&place.join("links/one")), behind);
        // Neither a file nor what does not exist is a link.
        assert_eq!(behind_link(&place.join("other/a.txt")), None);
        assert_eq!(behind_link(&place.join("other/b.txt")), None);
        write("other/b.txt").expect("a new file");
        assert_eq!(content("other/b.txt"), b"new");
        // One that leads nowhere stays as it is.
        std::fs::remove_file(place.join("other/a.txt")).expect("removed");
        assert_eq!(behind_link(&place.join("links/two")), None);
        assert!(write("links/two").is_err());
        assert!(!place.join("other/a.txt").exists());
        assert!(std::fs::symlink_metadata(place.join("links/two")).is_ok());
    }

    #[test]
    fn a_text_that_its_encoding_lacks_is_not_written() {
        let place = Place::new("lacking");
        place.write("a.txt", b"\xE4");
        let path = place.join("a.txt");
        let mut file = TextFile::read(&path).expect("text");
        file.text = Rope::from("ä\n漢");
        let lacking = Lacking {
            encoding: Encoding::Windows1252,
            character: '漢',
            line: 2,
        };
        assert_eq!(
            file.write(&path, &RenameReplace),
            Err(WriteError::Lacking(lacking))
        );
        assert_eq!(std::fs::read(&path).expect("readable"), b"\xE4");
        file.encoding = Encoding::Utf8;
        assert_eq!(file.write(&path, &RenameReplace), Ok(()));
        assert_eq!(std::fs::read(&path).expect("readable"), "ä\n漢".as_bytes());
    }
}
