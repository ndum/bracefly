//! The encodings of text files: UTF-8 with and without a byte order mark,
//! UTF-16 with one, Windows-1252 and ISO-8859-1, converted by the editor's own
//! code. The editor itself holds every text in UTF-8.
//!
//! A byte order mark decides first, then whether the bytes are valid UTF-8. Of
//! the others, those with a zero among them are not text, and the rest is
//! Windows-1252, or ISO-8859-1 where `.editorconfig` says `latin1`.
//! Windows-1252 gives five bytes no character: 81, 8D, 8F, 90 and 9D. They
//! become the control characters of the same number, as in the Encoding
//! Standard of the web, so that every byte comes back unchanged. Only bytes
//! after a byte order mark can fail to be text in their encoding, such as half
//! a surrogate pair in UTF-16; writing them back would change them.

mod decoder;

use std::borrow::Cow;
use std::io::{self, ErrorKind};

pub(crate) use decoder::{Decoder, NotText};

use crate::comparing::BLOCK;
use crate::ui::Language;
use crate::unicode::{GraphemeBreak, grapheme_break};

/// How the bytes of a file encode its text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Encoding {
    /// UTF-8 without a byte order mark, the encoding of new files.
    #[default]
    Utf8,
    /// UTF-8 that starts with a byte order mark.
    Utf8WithBom,
    /// UTF-16 with the lower byte of a unit first, after a byte order mark.
    Utf16Le,
    /// UTF-16 with the higher byte of a unit first, after a byte order mark.
    Utf16Be,
    /// Windows-1252, a byte for each character.
    Windows1252,
    /// ISO-8859-1, a byte for each of the first 256 characters of Unicode.
    Iso8859_1,
}

/// The characters of the bytes 80 to 9F in Windows-1252, after the index of
/// the Encoding Standard; those of the bytes from A0 on have their number.
const WINDOWS_1252: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž', '\u{8F}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}', 'ž', 'Ÿ',
];

/// What the bytes of a file hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Decoded<'a> {
    /// The text without the byte order mark; a copy only where the bytes are
    /// not UTF-8.
    pub(crate) text: Cow<'a, str>,
    /// How the bytes encode it.
    pub(crate) encoding: Encoding,
    /// Whether some bytes are no text in the encoding: the text has U+FFFD
    /// in their place, and writing it would change them.
    pub(crate) lossy: bool,
}

/// The first character of a text that an encoding cannot hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lacking {
    /// The encoding.
    pub encoding: Encoding,
    /// The character.
    pub character: char,
    /// Its line, counted from one.
    pub line: usize,
}

impl Lacking {
    /// What is missing, without a full stop, for the interface in
    /// `language`; a character that would not show is named by its number.
    pub(crate) fn message(&self, language: Language) -> String {
        let encoding = self.encoding.name(language);
        let shows = !self.character.is_whitespace()
            && !matches!(
                grapheme_break(self.character),
                GraphemeBreak::Cr
                    | GraphemeBreak::Lf
                    | GraphemeBreak::Control
                    | GraphemeBreak::Extend
                    | GraphemeBreak::Zwj
            );
        let character = if shows {
            language.quoted(self.character.encode_utf8(&mut [0; 4]))
        } else {
            format!("U+{:04X}", u32::from(self.character))
        };
        let line = self.line;
        match language {
            Language::English => {
                format!("{encoding} cannot represent the character {character} (line {line})")
            }
            Language::German | Language::SwissGerman => {
                format!("{encoding} kann das Zeichen {character} nicht darstellen (Zeile {line})")
            }
        }
    }
}

/// What a text that its encoding does not hold does to its file: whoever
/// writes one asks [`Encoding::holds`] first, so none gets that far.
impl From<Lacking> for io::Error {
    fn from(_: Lacking) -> Self {
        ErrorKind::InvalidData.into()
    }
}

impl Encoding {
    /// Every encoding, in the order of the list to choose from.
    pub const ALL: [Self; 6] = [
        Self::Utf8,
        Self::Utf8WithBom,
        Self::Utf16Le,
        Self::Utf16Be,
        Self::Windows1252,
        Self::Iso8859_1,
    ];

    /// The name for the interface in `language`.
    #[must_use]
    pub fn name(self, language: Language) -> Cow<'static, str> {
        Cow::Borrowed(match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8WithBom => return language.pick("UTF-8 with BOM", "UTF-8 mit BOM"),
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Windows1252 => "Windows-1252",
            Self::Iso8859_1 => "ISO-8859-1",
        })
    }

    /// The byte order mark that a file has before its text.
    const fn mark(self) -> &'static [u8] {
        match self {
            Self::Utf8 | Self::Windows1252 | Self::Iso8859_1 => b"",
            Self::Utf8WithBom => b"\xEF\xBB\xBF",
            Self::Utf16Le => b"\xFF\xFE",
            Self::Utf16Be => b"\xFE\xFF",
        }
    }

    /// How many bytes the mark has that a file starting with `start` has
    /// before its text, when this is UTF-8 and the file has the mark of it or
    /// none; `None` otherwise.
    pub(crate) fn utf8_mark_of(self, start: &[u8]) -> Option<usize> {
        let (encoding, text) = marked(start).unwrap_or((Self::Utf8, start));
        let is_utf8 = matches!(self, Self::Utf8 | Self::Utf8WithBom);
        (is_utf8 && encoding == self).then(|| start.len() - text.len())
    }

    /// Whether each character takes one byte, so that the encoding lacks all
    /// but 256 of them.
    pub(crate) const fn is_single_byte(self) -> bool {
        matches!(self, Self::Windows1252 | Self::Iso8859_1)
    }

    /// The encoding of a file whose text `pieces` was read in this one, when
    /// the file was known to be in `known` before. ASCII characters are the
    /// same bytes in UTF-8 and with one byte for each character, so a file
    /// that lost its last other character is still in the encoding that it
    /// had, and so is one without any bytes.
    pub(crate) fn unless_still(
        self,
        known: Self,
        mut pieces: impl Iterator<Item = impl AsRef<str>>,
    ) -> Self {
        let is_single_byte = known.is_single_byte();
        let is_still = self == Self::Utf8
            && pieces.all(|piece| {
                let piece = piece.as_ref();
                piece.is_empty() || is_single_byte && piece.is_ascii()
            });
        if is_still { known } else { self }
    }

    /// The character of `byte` in an encoding with one byte for each.
    fn character(self, byte: u8) -> char {
        match byte {
            0x80..=0x9F if self == Self::Windows1252 => WINDOWS_1252[usize::from(byte - 0x80)],
            _ => char::from(byte),
        }
    }

    /// The byte of `character` in an encoding with one byte for each, if it
    /// has one.
    fn byte(self, character: char) -> Option<u8> {
        let byte = u8::try_from(character)
            .ok()
            .filter(|&byte| self.character(byte) == character);
        byte.or_else(|| {
            (0x80..=0x9F).find(|&byte| self.is_single_byte() && self.character(byte) == character)
        })
    }

    /// Adds the bytes of `piece` to `bytes`, up to the first character that
    /// the encoding cannot hold, which is the error.
    fn add(self, piece: &str, bytes: &mut Vec<u8>) -> Result<(), char> {
        match self {
            Self::Utf8 | Self::Utf8WithBom => bytes.extend_from_slice(piece.as_bytes()),
            Self::Utf16Le => bytes.extend(piece.encode_utf16().flat_map(u16::to_le_bytes)),
            Self::Utf16Be => bytes.extend(piece.encode_utf16().flat_map(u16::to_be_bytes)),
            Self::Windows1252 | Self::Iso8859_1 if piece.is_ascii() => {
                bytes.extend_from_slice(piece.as_bytes());
            }
            Self::Windows1252 | Self::Iso8859_1 => {
                for character in piece.chars() {
                    bytes.push(self.byte(character).ok_or(character)?);
                }
            }
        }
        Ok(())
    }

    /// Hands the bytes of a file whose text `pieces` make up to `to`, the byte
    /// order mark first: in blocks of at least `size` bytes and at most a
    /// piece more, and what is left at the end.
    ///
    /// # Errors
    ///
    /// The first character that the encoding cannot hold, after the blocks
    /// before it, and what `to` says.
    pub(crate) fn in_blocks<'a, E: From<Lacking>>(
        self,
        pieces: impl IntoIterator<Item = &'a str>,
        size: usize,
        mut to: impl FnMut(&[u8]) -> Result<(), E>,
    ) -> Result<(), E> {
        // The encodings that lack characters have one byte for a line feed.
        let lines = |bytes: &[u8]| bytes.iter().filter(|&&byte| byte == b'\n').count();
        let mut above = 0;
        let mut block = self.mark().to_vec();
        for piece in pieces {
            if let Err(character) = self.add(piece, &mut block) {
                let line = above + lines(&block) + 1;
                return Err(E::from(Lacking {
                    encoding: self,
                    character,
                    line,
                }));
            }
            if block.len() >= size {
                to(&block)?;
                if self.is_single_byte() {
                    above += lines(&block);
                }
                block.clear();
            }
        }
        to(&block)
    }

    /// Whether the encoding has every character of the text that `pieces`
    /// make up.
    ///
    /// # Errors
    ///
    /// The first character that it cannot hold.
    pub(crate) fn holds<'a>(
        self,
        pieces: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), Lacking> {
        if !self.is_single_byte() {
            return Ok(());
        }
        self.in_blocks(pieces, BLOCK, |_| Ok(()))
    }

    /// The bytes of a file whose text `pieces` make up, `length` bytes of
    /// UTF-8 together, with the byte order mark.
    ///
    /// # Errors
    ///
    /// The first character that the encoding cannot hold.
    pub(crate) fn encode<'a>(
        self,
        pieces: impl IntoIterator<Item = &'a str>,
        length: usize,
    ) -> Result<Vec<u8>, Lacking> {
        let units = if matches!(self, Self::Utf16Le | Self::Utf16Be) {
            2
        } else {
            1
        };
        let mut bytes = Vec::with_capacity(self.mark().len() + units * length);
        self.in_blocks(pieces, BLOCK, |block| {
            bytes.extend_from_slice(block);
            Ok::<_, Lacking>(())
        })?;
        Ok(bytes)
    }
}

/// How the bytes of a file are taken that is neither marked nor in UTF-8.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Fallback {
    /// The encoding that it is in then, which has a byte for each character.
    pub(crate) encoding: Encoding,
    /// Whether it shows even with a zero byte, which no text has, because the user wants
    /// to see it so. It has a character for each byte then.
    pub(crate) takes_all: bool,
}

impl From<Encoding> for Fallback {
    fn from(encoding: Encoding) -> Self {
        Self {
            encoding,
            takes_all: false,
        }
    }
}

/// The text that `bytes`, the whole content of a file, hold; `None` when they
/// are not text. Only for bytes that are neither marked nor UTF-8 is
/// `single_byte` asked, which of the encodings with a byte for each character
/// the file is in.
pub(crate) fn decode(bytes: &[u8], single_byte: impl FnOnce() -> Encoding) -> Option<Decoded<'_>> {
    if let Some((encoding, rest)) = marked(bytes) {
        let (text, lossy) = match encoding {
            Encoding::Utf16Le => from_utf16(rest, u16::from_le_bytes),
            Encoding::Utf16Be => from_utf16(rest, u16::from_be_bytes),
            _ => match std::str::from_utf8(rest) {
                Ok(text) => (Cow::Borrowed(text), false),
                Err(_) => (String::from_utf8_lossy(rest), true),
            },
        };
        return Some(Decoded {
            text,
            encoding,
            lossy,
        });
    }
    let (text, encoding) = match std::str::from_utf8(bytes) {
        Ok(text) => (Cow::Borrowed(text), Encoding::Utf8),
        Err(_) if bytes.contains(&0) => return None,
        Err(_) => {
            let encoding = single_byte();
            (from_single_bytes(bytes, encoding), encoding)
        }
    };
    Some(Decoded {
        text,
        encoding,
        lossy: false,
    })
}

/// The encoding whose byte order mark starts `bytes`, and what follows it.
fn marked(bytes: &[u8]) -> Option<(Encoding, &[u8])> {
    Encoding::ALL.into_iter().find_map(|encoding| {
        let mark = Some(encoding.mark()).filter(|mark| !mark.is_empty())?;
        Some((encoding, bytes.strip_prefix(mark)?))
    })
}

/// The text of `bytes` in UTF-16, whose units `unit` makes of two bytes, and
/// whether some of them are no text.
fn from_utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> (Cow<'static, str>, bool) {
    let (pairs, half) = bytes.as_chunks::<2>();
    let mut lossy = !half.is_empty();
    let mut text = String::with_capacity(pairs.len());
    for character in char::decode_utf16(pairs.iter().map(|&pair| unit(pair))) {
        text.push(character.unwrap_or_else(|_| {
            lossy = true;
            char::REPLACEMENT_CHARACTER
        }));
    }
    if !half.is_empty() {
        text.push(char::REPLACEMENT_CHARACTER);
    }
    (Cow::Owned(text), lossy)
}

/// The text of `bytes` in `encoding`, which has a byte for each character.
fn from_single_bytes(bytes: &[u8], encoding: Encoding) -> Cow<'static, str> {
    // At most three bytes of UTF-8 for a byte that is not ASCII.
    let others = bytes.iter().filter(|byte| !byte.is_ascii()).count();
    let mut text = String::with_capacity(bytes.len() + 2 * others);
    for chunk in bytes.chunks(64) {
        match std::str::from_utf8(chunk) {
            Ok(ascii) if ascii.is_ascii() => text.push_str(ascii),
            _ => text.extend(chunk.iter().map(|&byte| encoding.character(byte))),
        }
    }
    Cow::Owned(text)
}

/// Whether `start`, the first bytes of a file, show already that the file is
/// not text, so that the rest need not be read. A character that the end of
/// `start` cuts says nothing.
pub(crate) fn is_not_text(start: &[u8]) -> bool {
    start.contains(&0)
        && std::str::from_utf8(start).is_err_and(|error| error.error_len().is_some())
        && !Encoding::ALL
            .iter()
            .any(|encoding| !encoding.mark().is_empty() && start.starts_with(encoding.mark()))
}

#[cfg(test)]
mod tests {
    use super::{Decoded, Encoding, Lacking, decode, is_not_text};
    use crate::testing::Random;
    use crate::ui::Language;
    use std::borrow::Cow;

    /// What `bytes` hold, which are text.
    fn text(bytes: &[u8]) -> Decoded<'_> {
        decode(bytes, || Encoding::Windows1252).expect("text")
    }

    #[test]
    fn a_byte_order_mark_decides_first() {
        let expected = |text: &'static str, encoding| Decoded {
            text: Cow::Borrowed(text),
            encoding,
            lossy: false,
        };
        assert_eq!(text(b""), expected("", Encoding::Utf8));
        assert_eq!(text("ä€😀".as_bytes()), expected("ä€😀", Encoding::Utf8));
        assert_eq!(
            text(b"\xEF\xBB\xBFa\n"),
            expected("a\n", Encoding::Utf8WithBom)
        );
        // Zero bytes are nothing special after a mark.
        assert_eq!(
            text(b"\xFF\xFEa\x00\xAC\x20\x3D\xD8\x00\xDE"),
            expected("a€😀", Encoding::Utf16Le)
        );
        assert_eq!(
            text(b"\xFE\xFF\x00a\x20\xAC\xD8\x3D\xDE\x00"),
            expected("a€😀", Encoding::Utf16Be)
        );
        assert_eq!(text(b"\xFF\xFE"), expected("", Encoding::Utf16Le));
        // Only the first mark is one; another belongs to the text.
        assert_eq!(
            text(b"\xEF\xBB\xBF\xEF\xBB\xBFa").text,
            "\u{FEFF}a",
            "a second mark"
        );
        // Half a mark is none: two bytes of Windows-1252.
        assert_eq!(text(b"\xEF\xBB"), expected("ï»", Encoding::Windows1252));
    }

    #[test]
    fn valid_utf8_comes_before_the_zero_bytes_and_those_before_windows_1252() {
        // Valid UTF-8 counts as text even with a zero byte.
        assert_eq!(text(b"a\x00b").encoding, Encoding::Utf8);
        let not_asked = || unreachable!("no byte for each character");
        assert_eq!(decode(b"\x00\x01\xFF\xFE binary", not_asked), None);
        assert_eq!(decode(b"Gr\xF6sse\x00", not_asked), None);
        assert!(decode("Grösse".as_bytes(), not_asked).is_some());
        assert!(decode(b"\xEF\xBB\xBFGr\xF6sse", not_asked).is_some());
        let old = text(b"Gr\xF6sse \x80 5");
        assert_eq!(
            (&*old.text, old.encoding, old.lossy),
            ("Grösse € 5", Encoding::Windows1252, false)
        );
        // The caller can know better.
        let old = decode(b"Gr\xF6sse \x80 5", || Encoding::Iso8859_1).expect("text");
        assert_eq!(
            (&*old.text, old.encoding, old.lossy),
            ("Grösse \u{80} 5", Encoding::Iso8859_1, false)
        );
    }

    #[test]
    fn windows_1252_follows_the_encoding_standard() {
        // The first 32 entries of index-windows-1252.txt of the Encoding
        // Standard, as of 2024-09-18, for the bytes 80 to 9F.
        let standard = "20AC 0081 201A 0192 201E 2026 2020 2021 02C6 2030 0160 2039 0152 008D \
             017D 008F 0090 2018 2019 201C 201D 2022 2013 2014 02DC 2122 0161 203A 0153 009D \
             017E 0178";
        let codes = standard
            .split_whitespace()
            .map(|code| u32::from_str_radix(code, 16).expect("a number"));
        let expected: Vec<u32> = (0..0x80).chain(codes).chain(0xA0..=0xFF).collect();
        assert_eq!(expected.len(), 256);
        for (byte, code) in (0..=u8::MAX).zip(expected) {
            let character = char::from_u32(code).expect("a character");
            assert_eq!(Encoding::Windows1252.character(byte), character, "{byte:X}");
            assert_eq!(Encoding::Windows1252.byte(character), Some(byte));
            assert_eq!(Encoding::Iso8859_1.character(byte), char::from(byte));
            assert_eq!(Encoding::Iso8859_1.byte(char::from(byte)), Some(byte));
        }
        // A control character that Windows-1252 has another one for, and
        // characters that only one of the two has.
        assert_eq!(Encoding::Windows1252.byte('\u{80}'), None);
        assert_eq!(Encoding::Iso8859_1.byte('€'), None);
        assert_eq!(Encoding::Windows1252.byte('Ā'), None);
    }

    #[test]
    fn every_byte_but_zero_comes_back_from_an_encoding_with_a_byte_for_each() {
        // Long enough for blocks of ASCII only and for mixed ones.
        let bytes: Vec<u8> = (0..4).flat_map(|_| 1..=u8::MAX).collect();
        for encoding in [Encoding::Windows1252, Encoding::Iso8859_1] {
            let decoded = decode(&bytes, || encoding).expect("text");
            assert_eq!(decoded.encoding, encoding);
            assert_eq!(decoded.text.chars().count(), bytes.len());
            assert_eq!(
                encoding.encode([&*decoded.text], decoded.text.len()),
                Ok(bytes.clone())
            );
        }
        // A long stretch can look like UTF-8 in a file that is not.
        let mut bytes = "ä".repeat(100).into_bytes();
        bytes.push(0xE4);
        assert_eq!(text(&bytes).text, "Ã¤".repeat(100) + "ä");
    }

    #[test]
    fn bytes_that_are_no_text_after_a_mark_are_told() {
        for (bytes, shown) in [
            // The first half of a pair before a character, at the end, and
            // the second half alone.
            (&b"\xFF\xFE\x3D\xD8a\x00"[..], "\u{FFFD}a"),
            (b"\xFF\xFEa\x00\x3D\xD8", "a\u{FFFD}"),
            (b"\xFE\xFF\xDE\x00\x00a", "\u{FFFD}a"),
            // A byte too many.
            (b"\xFF\xFEa\x00b", "a\u{FFFD}"),
            (b"\xEF\xBB\xBFGr\xF6sse", "Gr\u{FFFD}sse"),
        ] {
            let decoded = text(bytes);
            assert_eq!((&*decoded.text, decoded.lossy), (shown, true), "{bytes:X?}");
        }
        // The character itself is no loss.
        assert!(!text(b"\xFF\xFE\xFD\xFF").lossy);
        assert!(!text("\u{FEFF}\u{FFFD}".as_bytes()).lossy);
    }

    #[test]
    fn every_text_comes_back_from_the_encodings_of_unicode() {
        let mut random = Random(0x8D8D_1234_5678_9ABC);
        let characters = [
            'a',
            '\n',
            '\r',
            '\0',
            'ä',
            '€',
            '漢',
            '😀',
            '\u{FEFF}',
            '\u{FFFD}',
            '\u{D7FF}',
            '\u{E000}',
            '\u{10FFFF}',
        ];
        for round in 0..200 {
            let length = random.below(30);
            let line: String = (0..length).map(|_| random.pick(&characters)).collect();
            let cut = (0..=line.len())
                .rev()
                .find(|&at| at <= line.len() / 2 && line.is_char_boundary(at))
                .unwrap_or(0);
            for encoding in Encoding::ALL.into_iter().filter(|encoding| {
                // Without a mark, the bytes of a text can start with one.
                !encoding.is_single_byte() && *encoding != Encoding::Utf8
            }) {
                let bytes = encoding
                    .encode([&line[..cut], &line[cut..]], line.len())
                    .expect("Unicode holds it");
                let expected = Decoded {
                    text: Cow::Borrowed(&line),
                    encoding,
                    lossy: false,
                };
                assert_eq!(text(&bytes), expected, "round {round}");
            }
            assert_eq!(
                Encoding::Utf8.encode([&*line], line.len()),
                Ok(line.clone().into_bytes())
            );
        }
    }

    #[test]
    fn a_text_goes_out_in_blocks_of_the_wanted_size() {
        const PIECES: &[&str] = &["a\n", "\r\n", "Gr\u{F6}sse ", "\n", "x", "\u{20AC}"];
        let mut random = Random(0x3C6E_F372_FE94_F82B);
        for round in 0..400 {
            let count = random.below(40);
            let pieces: Vec<&str> = (0..count).map(|_| random.pick(PIECES)).collect();
            let size = 1 + random.below(24);
            for encoding in Encoding::ALL {
                let mut blocks: Vec<Vec<u8>> = Vec::new();
                let whole = encoding.encode(pieces.iter().copied(), 0);
                let gone = encoding.in_blocks(pieces.iter().copied(), size, |block| {
                    blocks.push(block.to_vec());
                    Ok::<_, Lacking>(())
                });
                assert_eq!(encoding.holds(pieces.iter().copied()), gone);
                // The line of a character that is missing counts the blocks
                // before it, too.
                assert_eq!(whole.as_ref().err(), gone.as_ref().err(), "{round}");
                if let Ok(whole) = whole {
                    let last = blocks.pop().expect("the end");
                    let longest = "Gr\u{F6}sse ".len() * 2;
                    assert!(last.len() < size + 3);
                    for block in &blocks {
                        assert!((size..size + longest).contains(&block.len()));
                    }
                    blocks.push(last);
                    assert_eq!(blocks.concat(), whole, "{round} {encoding:?}");
                }
            }
        }
        // It ends with what the one that takes the blocks says.
        let mut taken = 0;
        let ended = Encoding::Utf8.in_blocks(["ab", "cd", "ef"], 2, |_| {
            taken += 1;
            if taken == 2 {
                return Err(std::io::ErrorKind::StorageFull.into());
            }
            Ok::<_, std::io::Error>(())
        });
        let kind = ended.expect_err("the second one").kind();
        assert_eq!((kind, taken), (std::io::ErrorKind::StorageFull, 2));
    }

    #[test]
    fn the_first_character_that_is_missing_is_named_with_its_line() {
        let lacking = Encoding::Windows1252
            .encode(["Grösse 5 €\n", "\r\nda: ", "x😀\n漢"], 0)
            .expect_err("no emoji");
        assert_eq!(
            lacking,
            Lacking {
                encoding: Encoding::Windows1252,
                character: '😀',
                line: 3
            }
        );
        assert_eq!(
            lacking.message(Language::English),
            "Windows-1252 cannot represent the character \u{201C}😀\u{201D} (line 3)"
        );
        assert_eq!(
            lacking.message(Language::SwissGerman),
            "Windows-1252 kann das Zeichen «😀» nicht darstellen (Zeile 3)"
        );
        let euro = Encoding::Iso8859_1.encode(["ä€"], 0).expect_err("no euro");
        assert_eq!((euro.character, euro.line), ('€', 1));
        // What would not show between quotation marks is named by number.
        for (character, name) in [
            ('\u{200B}', "U+200B"),
            ('\u{301}', "U+0301"),
            ('\u{2003}', "U+2003"),
            ('\u{E0100}', "U+E0100"),
        ] {
            let lacking = Lacking {
                character,
                ..lacking
            };
            let message = lacking.message(Language::English);
            assert_eq!(
                message,
                format!("Windows-1252 cannot represent the character {name} (line 3)")
            );
        }
    }

    #[test]
    fn the_start_of_a_file_can_show_that_it_is_not_text() {
        // An invalid byte and a zero.
        assert!(is_not_text(b"MZ\x90\x00\x03"));
        assert!(!is_not_text(b"MZ\x90\x03"));
        assert!(!is_not_text(b"text\x00text"));
        // The start of an ä that goes on after the bytes read.
        assert!(!is_not_text(b"a\x00\xC3"));
        assert!(is_not_text(b"a\x00\xC3a"));
        // A byte order mark decides first.
        assert!(!is_not_text(b"\xFF\xFEa\x00\x00\xD8"));
        assert!(!is_not_text(b"\xEF\xBB\xBF\x00\xFF"));
        for bytes in [&b"MZ\x90\x00\x03"[..], b"a\x00\xC3a"] {
            assert_eq!(decode(bytes, || Encoding::Windows1252), None);
        }
    }

    #[test]
    fn the_names_are_those_of_the_status_bar() {
        let names = Encoding::ALL.map(|encoding| encoding.name(Language::German));
        assert_eq!(
            names,
            [
                "UTF-8",
                "UTF-8 mit BOM",
                "UTF-16 LE",
                "UTF-16 BE",
                "Windows-1252",
                "ISO-8859-1"
            ]
        );
        assert_eq!(
            Encoding::Utf8WithBom.name(Language::English),
            "UTF-8 with BOM"
        );
    }
}
