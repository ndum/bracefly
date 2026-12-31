//! The pictures that a text shows: which file one means, how large it is and which
//! way up, and its pixels at the size at which it shows.
//!
//! Only files in the folder of the window count, or for a file outside of it those in
//! its own. An address in the network is none, and neither is a way that could lead
//! there: a link, a drive, a share, or a file that lies online only. So nobody learns
//! that a text is being read. The system decodes the pictures, but only the kinds that
//! [`Format`] knows, by which their size is found here, and of a drawing it gets
//! nothing that leads out of it ([`svg`]).

mod size;
mod svg;

use std::fmt::Write as _;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

pub(crate) use size::measured;
pub(crate) use svg::from_base64;

/// The largest file that is read, and the most pixels that a picture has.
const LARGEST_FILE: u64 = 64 * 1024 * 1024;
const MOST_PIXELS: u64 = 120_000_000;

/// The kinds of pictures that show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// Portable Network Graphics.
    Png,
    /// JPEG.
    Jpeg,
    /// GIF, of which the first picture shows.
    Gif,
    /// Bitmaps of Windows.
    Bmp,
    /// WebP.
    WebP,
    /// Scalable Vector Graphics.
    Svg,
}

/// What decodes a picture: from the bytes of its file, whose kind and size in pixels
/// are known, to one of another size, as it lies in the file. The pixels are red,
/// green, blue and straight alpha, a byte each, in rows from the top. `None` for one
/// that the system cannot read.
pub type Decoder = fn(&[u8], Format, (u32, u32), (u32, u32)) -> Option<Vec<u8>>;

/// The pixels of a picture at the size at which it shows.
#[derive(Debug)]
pub struct Bitmap {
    /// Its number among all of them, by which a renderer knows it.
    pub(crate) number: u64,
    /// The width in pixels.
    pub width: u32,
    /// The height in pixels.
    pub height: u32,
    /// Red, green, blue and straight alpha, a byte each, in rows from the top.
    pub data: Vec<u8>,
}

impl PartialEq for Bitmap {
    fn eq(&self, other: &Self) -> bool {
        self.number == other.number
    }
}

impl Bitmap {
    /// The picture of `width` by `height` pixels in `data`; `None` when these are not
    /// as many.
    #[must_use]
    pub fn new(width: u32, height: u32, data: Vec<u8>) -> Option<Self> {
        static NUMBER: AtomicU64 = AtomicU64::new(1);
        let count = 4 * u64::from(width) * u64::from(height);
        let is_whole = count > 0 && u64::try_from(data.len()) == Ok(count);
        is_whole.then(|| Self {
            number: NUMBER.fetch_add(1, Ordering::Relaxed),
            width,
            height,
            data,
        })
    }
}

/// How a picture lies in its file: how it is to be turned, by the numbers of Exif.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Turn(u8);

impl Turn {
    pub(crate) const fn of(number: u8) -> Self {
        Self(if matches!(number, 2..=8) { number } else { 1 })
    }

    /// Whether it lies on its side.
    pub(crate) const fn is_on_side(self) -> bool {
        self.0 >= 5
    }

    /// `pixels`, a picture of `width` by `height` that was turned, the right way up.
    fn done(self, pixels: Vec<u8>, (width, height): (u32, u32)) -> Vec<u8> {
        if self.0 <= 1 {
            return pixels;
        }
        let (columns, rows) = (width as usize, height as usize);
        let (wide, high) = if self.is_on_side() {
            (rows, columns)
        } else {
            (columns, rows)
        };
        let source = pixels.as_chunks::<4>().0;
        let mut turned = Vec::with_capacity(pixels.len());
        for y in 0..high {
            for x in 0..wide {
                let (column, row) = match self.0 {
                    2 => (columns - 1 - x, y),
                    3 => (columns - 1 - x, rows - 1 - y),
                    4 => (x, rows - 1 - y),
                    5 => (y, x),
                    6 => (y, rows - 1 - x),
                    7 => (columns - 1 - y, rows - 1 - x),
                    _ => (columns - 1 - y, x),
                };
                let pixel = source.get(row * columns + column);
                turned.extend_from_slice(pixel.unwrap_or(&[0; 4]));
            }
        }
        turned
    }
}

/// What is known of a picture without its pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Measured {
    pub(crate) format: Format,
    /// Its size in the file.
    raw: (u32, u32),
    turn: Turn,
}

impl Measured {
    /// Its size the right way up.
    pub(crate) const fn size(&self) -> (u32, u32) {
        let (width, height) = self.raw;
        if self.turn.is_on_side() {
            (height, width)
        } else {
            (width, height)
        }
    }

    /// The picture in `bytes` at `size`, the right way up.
    pub(crate) fn at(&self, bytes: &[u8], size: (u32, u32), decode: Decoder) -> Option<Bitmap> {
        let (width, height) = size;
        let as_it_lies = if self.turn.is_on_side() {
            (height, width)
        } else {
            size
        };
        let pixels = decode(bytes, self.format, self.raw, as_it_lies)?;
        // Turning goes by the number of the pixels.
        let count = 4 * width as usize * height as usize;
        if pixels.len() != count {
            return None;
        }
        Bitmap::new(width, height, self.turn.done(pixels, as_it_lies))
    }
}

/// A file as it was when it was read, by which a change shows.
pub(crate) type Stamp = Option<(SystemTime, u64)>;

/// The stamp of the file at `path` in the folder `root`; `None` for one that is not to
/// be read.
pub(crate) fn stamp_of(path: &Path, root: &Path) -> Stamp {
    if has_link(path, root) {
        return None;
    }
    let metadata = path.symlink_metadata().ok()?;
    let is_one = metadata.is_file()
        && metadata.len() <= LARGEST_FILE
        && !crate::file::is_online_only(&metadata);
    is_one.then_some((metadata.modified().ok()?, metadata.len()))
}

/// The bytes of the picture at `path` in the folder `root` and what is known of it;
/// `None` for one that does not show.
pub(crate) fn read(path: &Path, root: &Path) -> Option<(Vec<u8>, Measured)> {
    stamp_of(path, root)?;
    let bytes = std::fs::read(path).ok()?;
    let measured = measured(&bytes)?;
    let (width, height) = measured.raw;
    let count = u64::from(width) * u64::from(height);
    if count == 0 || count > MOST_PIXELS {
        return None;
    }
    let bytes = if measured.format == Format::Svg {
        svg::alone(bytes)?
    } else {
        bytes
    };
    Some((bytes, measured))
}

/// Whether a link lies on the way from the folder `root` to `path`.
fn has_link(path: &Path, root: &Path) -> bool {
    let is_link = |own: &Path| {
        let metadata = own.symlink_metadata();
        metadata.is_ok_and(|metadata| metadata.is_symlink())
    };
    way_to(path, root).into_iter().any(is_link)
}

/// The folders on the way from `root` to `path`, and that itself. They have to be asked
/// from the outside in, because what lies behind a link can be on a server.
fn way_to<'p>(path: &'p Path, root: &Path) -> Vec<&'p Path> {
    let mut way: Vec<&Path> = path.ancestors().take_while(|own| *own != root).collect();
    way.reverse();
    way
}

/// The path in `text` without what can stand behind it, and with the signs that it
/// counts (`%20`).
pub(crate) fn path_in(text: &str) -> String {
    let path = text.split(['?', '#']).next().unwrap_or_default();
    if !path.contains('%') {
        return path.to_owned();
    }
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let Some((first, behind)) = rest.split_first() {
        let digits = behind.get(..2).filter(|_| *first == b'%');
        let digits = digits.and_then(|own| std::str::from_utf8(own).ok());
        let is_hexadecimal = |own: &&str| own.bytes().all(|digit| digit.is_ascii_hexdigit());
        let digits = digits.filter(is_hexadecimal);
        let byte = digits.and_then(|own| u8::from_str_radix(own, 16).ok());
        bytes.push(byte.unwrap_or(*first));
        rest = &behind[if byte.is_some() { 2 } else { 0 }..];
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// `address` with every sign in the place of its number that an address cannot have,
/// so that it stays one word wherever it is handed to a program.
pub(crate) fn escaped(address: &str) -> String {
    let mut told = String::with_capacity(address.len());
    for byte in address.trim().bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~:/?#[]@!$&'()*+,;=%".contains(&byte) {
            told.push(char::from(byte));
        } else {
            let _ = write!(told, "%{byte:02X}");
        }
    }
    told
}

/// Whether `text` begins with the name of a protocol, such as `https:`, or with a
/// server.
pub(crate) fn is_address(text: &str) -> bool {
    let name = text.split([':', '/', '?', '#']).next().unwrap_or_default();
    let is_name = name.starts_with(|own: char| own.is_ascii_alphabetic()) && { name.bytes() }
        .all(|own| own.is_ascii_alphanumeric() || b"+.-".contains(&own));
    text.starts_with("//") || (is_name && text[name.len()..].starts_with(':'))
}

/// The picture in the folder `root` that `text` names in a file of `folder`; `None` for
/// an address and for what lies outside.
pub(crate) fn file_in(text: &str, folder: &Path, root: &Path) -> Option<PathBuf> {
    let path = path_of(text, folder, root)?;
    (path.starts_with(root) && path != root).then_some(path)
}

/// The path that `text` names in a file of `folder`, on the same drive; from `root` on
/// where it begins with a slash. `None` for an address, and for a text without a file,
/// whose folder is empty.
pub(crate) fn path_of(text: &str, folder: &Path, root: &Path) -> Option<PathBuf> {
    let text = text.trim();
    if text.is_empty() || !root.has_root() {
        return None;
    }
    let named = path_in(text);
    // Neither an address nor a drive or a share, on whichever system.
    if named.contains(['\\', ':', '\0']) || named.starts_with("//") {
        return None;
    }
    // From the root of the project on, as GitHub has it.
    let (mut path, named) = match named.strip_prefix('/') {
        Some(named) => (root.to_path_buf(), named),
        None => (folder.to_path_buf(), named.as_str()),
    };
    for part in Path::new(named).components() {
        match part {
            Component::Normal(name) => path.push(name),
            Component::CurDir => {}
            Component::ParentDir => {
                if !path.pop() {
                    return None;
                }
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(path)
}

#[cfg(test)]
mod tests;
