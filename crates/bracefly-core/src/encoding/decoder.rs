//! Decoding a file that is read piece by piece, by the rule of
//! [`super::decode`], which has the whole file at once. The text goes right
//! into the leaves of its rope, so that neither the bytes of the file nor
//! another copy of its text are held.
//!
//! Whether a file is UTF-8 shows only at its end. Without a mark it counts as
//! UTF-8 until a byte does not fit; what came before then has a byte for each
//! character, too, and is changed to that where it is more than ASCII.

use super::{Encoding, Fallback, from_single_bytes, from_utf16, marked};
use crate::rope::{Builder, Rope};

/// The most bytes that a byte order mark has.
const LONGEST_MARK: usize = 3;

/// The bytes of a file are not text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NotText;

/// Turns the bytes of a file into its text as they come.
#[derive(Debug)]
pub(crate) struct Decoder {
    /// The encoding that the bytes so far are in, once enough of them came to
    /// tell whether they start with a mark.
    encoding: Option<Encoding>,
    /// How a file is taken that is neither marked nor UTF-8. With the encoding UTF-8 there
    /// is no other way, and what does not fit is lost.
    fallback: Fallback,
    /// The text so far.
    text: Builder,
    /// Whether some bytes were no text in the encoding.
    lossy: bool,
}

impl Decoder {
    /// A decoder of a file that is taken as `fallback` says when it is neither
    /// marked nor UTF-8.
    pub(crate) fn new(fallback: impl Into<Fallback>) -> Self {
        Self {
            encoding: None,
            fallback: fallback.into(),
            text: Builder::default(),
            lossy: false,
        }
    }

    /// Takes `bytes`, the next ones of the file, and returns how many of them
    /// it took. The others, three at the most, are the start of a character or
    /// of a mark: they come again before the bytes after them.
    ///
    /// # Errors
    ///
    /// [`NotText`] once the bytes show it.
    pub(crate) fn take(&mut self, bytes: &[u8]) -> Result<usize, NotText> {
        if self.encoding.is_none() && bytes.len() < LONGEST_MARK {
            return Ok(0);
        }
        let (encoding, rest) = self.after_mark(bytes);
        let whole = whole_characters(encoding, rest);
        self.add(encoding, &rest[..whole])?;
        Ok(bytes.len() - rest.len() + whole)
    }

    /// How many bytes of UTF-8 the text so far has.
    pub(crate) const fn text_length(&self) -> usize {
        self.text.length()
    }

    /// The text of the file, its encoding, and whether some of its bytes are
    /// no text in it; `rest` are the bytes that were not taken.
    ///
    /// # Errors
    ///
    /// [`NotText`] when the file is not text.
    pub(crate) fn finish(mut self, rest: &[u8]) -> Result<(Rope, Encoding, bool), NotText> {
        let (encoding, rest) = self.after_mark(rest);
        self.add(encoding, rest)?;
        let encoding = self.encoding.unwrap_or(encoding);
        Ok((self.text.finish(), encoding, self.lossy))
    }

    /// The encoding of the next `bytes`, and what of them follows the mark
    /// that starts the file.
    fn after_mark<'a>(&mut self, bytes: &'a [u8]) -> (Encoding, &'a [u8]) {
        if let Some(encoding) = self.encoding {
            return (encoding, bytes);
        }
        let (encoding, rest) = marked(bytes).unwrap_or((Encoding::Utf8, bytes));
        self.encoding = Some(encoding);
        (encoding, rest)
    }

    /// Adds the text of `bytes` in `encoding`; none of the bytes after them
    /// belongs to their last character.
    fn add(&mut self, encoding: Encoding, bytes: &[u8]) -> Result<(), NotText> {
        let (text, lossy) = match encoding {
            Encoding::Utf16Le => from_utf16(bytes, u16::from_le_bytes),
            Encoding::Utf16Be => from_utf16(bytes, u16::from_be_bytes),
            Encoding::Windows1252 | Encoding::Iso8859_1 => {
                let is_none = bytes.contains(&0);
                if is_none && !self.fallback.takes_all {
                    return Err(NotText);
                }
                (from_single_bytes(bytes, encoding), is_none)
            }
            Encoding::Utf8 | Encoding::Utf8WithBom => match std::str::from_utf8(bytes) {
                Ok(text) => {
                    self.text.push(text);
                    return Ok(());
                }
                // Nor is there another encoding for a file that only the editor writes.
                Err(_) if encoding == Encoding::Utf8WithBom || !self.has_single_bytes() => {
                    (String::from_utf8_lossy(bytes), true)
                }
                Err(_) => {
                    let encoding = self.leave_utf8()?;
                    return self.add(encoding, bytes);
                }
            },
        };
        self.lossy |= lossy;
        self.text.push(&text);
        Ok(())
    }

    /// Whether a file that is no UTF-8 is read as one with a byte for each character.
    const fn has_single_bytes(&self) -> bool {
        self.fallback.encoding.is_single_byte()
    }

    /// Goes on with a byte for each character, after one that is no UTF-8, and
    /// returns that encoding. A zero byte, which UTF-8 may have, now says that
    /// the file is not text.
    fn leave_utf8(&mut self) -> Result<Encoding, NotText> {
        let Fallback {
            encoding,
            takes_all,
        } = self.fallback;
        self.encoding = Some(encoding);
        if self.text.pieces().any(|piece| piece.contains('\0')) {
            if !takes_all {
                return Err(NotText);
            }
            self.lossy = true;
        }
        if !self.text.pieces().all(str::is_ascii) {
            let taken = std::mem::take(&mut self.text);
            taken.pass_on(|piece| {
                let text = from_single_bytes(piece.as_bytes(), encoding);
                self.text.push(&text);
            });
        }
        Ok(encoding)
    }
}

/// How many of `bytes` are whole characters in `encoding`, when more bytes
/// follow. The others are fewer than four, and the start of a character as far
/// as the bytes that are there tell.
fn whole_characters(encoding: Encoding, bytes: &[u8]) -> usize {
    let length = bytes.len();
    match encoding {
        Encoding::Utf8 | Encoding::Utf8WithBom => {
            let last = bytes.iter().rev().take(3);
            // The last byte that starts a character, and how many bytes that
            // one has.
            let start = last.zip(1..).find_map(|(byte, from_end)| {
                let needs = match byte {
                    0x80..=0xBF => return None,
                    0xC0..=0xDF => 2,
                    0xE0..=0xEF => 3,
                    0xF0..=0xF7 => 4,
                    _ => 1,
                };
                Some((from_end, needs))
            });
            match start {
                Some((from_end, needs)) if needs > from_end => length - from_end,
                _ => length,
            }
        }
        Encoding::Utf16Le | Encoding::Utf16Be => {
            let units = length - length % 2;
            let last = bytes[..units].last_chunk::<2>().map(|&unit| {
                if encoding == Encoding::Utf16Le {
                    u16::from_le_bytes(unit)
                } else {
                    u16::from_be_bytes(unit)
                }
            });
            // The first half of a pair waits for the second one.
            if last.is_some_and(|unit| (0xD800..0xDC00).contains(&unit)) {
                units - 2
            } else {
                units
            }
        }
        Encoding::Windows1252 | Encoding::Iso8859_1 => length,
    }
}

#[cfg(test)]
mod tests {
    use super::{Decoder, Fallback, NotText, whole_characters};
    use crate::encoding::{Encoding, decode};
    use crate::rope::Rope;
    use crate::testing::Random;

    /// What `bytes` hold when they come in pieces of the lengths `lengths`.
    fn in_pieces(
        bytes: &[u8],
        fallback: impl Into<Fallback>,
        mut length: impl FnMut() -> usize,
    ) -> Result<(Rope, Encoding, bool), NotText> {
        let mut decoder = Decoder::new(fallback);
        let mut waiting = Vec::new();
        let mut rest = bytes;
        while !rest.is_empty() {
            let (piece, behind) = rest.split_at(length().min(rest.len()));
            rest = behind;
            waiting.extend_from_slice(piece);
            let taken = decoder.take(&waiting)?;
            waiting.drain(..taken);
            assert!(waiting.len() <= 3, "{waiting:X?} wait");
        }
        decoder.finish(&waiting)
    }

    /// What the editor wrote itself is UTF-8 and nothing else. Where somebody damaged it,
    /// what can be read of it comes back.
    #[test]
    fn a_damaged_text_that_can_be_utf8_alone_comes_back_with_signs_for_what_is_lost() {
        for (bytes, text) in [
            (&b"one \xC3"[..], "one \u{FFFD}"),
            (b"one \xFF two", "one \u{FFFD} two"),
            (b"\0one \xC3\xA4 \xE4 two", "\0one \u{E4} \u{FFFD} two"),
        ] {
            for length in 1..=bytes.len() {
                let read = in_pieces(bytes, Encoding::Utf8, || length);
                let (own, encoding, lossy) = read.expect("a text");
                assert_eq!(own.to_string(), text, "{length}");
                assert_eq!((encoding, lossy), (Encoding::Utf8, true));
            }
        }
    }

    /// Random bytes: text of several kinds, bytes that are none, and marks.
    fn random_bytes(random: &mut Random) -> Vec<u8> {
        let marks: [&[u8]; 5] = [b"", b"", b"\xEF\xBB\xBF", b"\xFF\xFE", b"\xFE\xFF"];
        let mut bytes = random.pick(&marks).to_vec();
        // Most of the time without what would spoil the text.
        let kinds = 7 + random.below(4) * random.below(2) * random.below(2);
        for _ in 0..random.below(60) {
            let piece: &[u8] = match random.below(kinds) {
                0..=2 => b"text ",
                3 => "\u{E4}\u{F6}".as_bytes(),
                4 => "\u{20AC}".as_bytes(),
                5 => "\u{1F600}".as_bytes(),
                6 => b"\r\n",
                7 => random.pick(&[&b"\xF6"[..], b"\xE2\x82", b"\xF0\x9F\x98", b"\xED\xA0\x80"]),
                8 => random.pick(&[&b"\x3D\xD8"[..], b"\xD8\x3D", b"\x00\xDE", b"\xC0", b"\xFF"]),
                _ => b"\0",
            };
            bytes.extend_from_slice(piece);
        }
        bytes
    }

    #[test]
    fn a_file_in_pieces_is_read_as_the_whole_one() {
        let mut random = Random(0x9B9B_1234_5678_9ABC);
        let mut seen = std::collections::HashMap::new();
        for round in 0..20_000 {
            let bytes = random_bytes(&mut random);
            let single_byte = random.pick(&[Encoding::Windows1252, Encoding::Iso8859_1]);
            let whole = decode(&bytes, || single_byte)
                .map(|whole| (Rope::from(&*whole.text), whole.encoding, whole.lossy));
            let longest = random.pick(&[1, 3, 8, 200]);
            let found = in_pieces(&bytes, single_byte, || random.below(longest + 1));
            let kind = whole
                .as_ref()
                .map(|(_, encoding, lossy)| (*encoding, *lossy));
            *seen.entry(format!("{kind:?}")).or_insert(0) += 1;
            match (found, whole) {
                (Ok((text, encoding, lossy)), Some(whole)) => {
                    assert_eq!(text.to_string(), whole.0.to_string(), "round {round}");
                    assert_eq!((encoding, lossy), (whole.1, whole.2), "round {round}");
                }
                (Err(NotText), None) => {}
                (found, whole) => panic!("round {round}: {found:?} for {whole:?}"),
            }
        }
        // Every kind of file came up often enough: no text, UTF-8, the two
        // encodings with a byte for each character, and the three marked ones
        // with and without a loss.
        assert_eq!(seen.len(), 10, "{seen:?}");
        assert!(seen.values().all(|&times| times > 50), "{seen:?}");
    }

    #[test]
    fn a_character_waits_for_its_last_byte() {
        for (bytes, whole) in [
            (&b"abc"[..], 3),
            (b"ab\xC3", 2),
            (b"ab\xC3\xA4", 4),
            (b"ab\xE2\x82", 2),
            (b"ab\xE2\x82\xAC", 5),
            (b"ab\xF0\x9F\x98", 2),
            (b"ab\xF0\x9F\x98\x80", 6),
            // No start of a character waits.
            (b"ab\xFF", 3),
            (b"ab\x80\x80\x80", 5),
            (b"\x80", 1),
            (b"", 0),
        ] {
            for encoding in [Encoding::Utf8, Encoding::Utf8WithBom] {
                assert_eq!(whole_characters(encoding, bytes), whole, "{bytes:X?}");
            }
            for encoding in [Encoding::Windows1252, Encoding::Iso8859_1] {
                assert_eq!(whole_characters(encoding, bytes), bytes.len());
            }
        }
        for (bytes, little, big) in [
            (&b"a\0b\0"[..], 4, 4),
            (b"a\0b", 2, 2),
            (b"a\0\x3D\xD8", 2, 4),
            (b"a\0\x3D\xD8\0", 2, 4),
            (b"\0a\xD8\x3D", 4, 2),
            (b"\0a\xD8\x3D\xDE", 4, 2),
            (b"a\0\x00\xDC", 4, 4),
            (b"a", 0, 0),
        ] {
            assert_eq!(whole_characters(Encoding::Utf16Le, bytes), little);
            assert_eq!(whole_characters(Encoding::Utf16Be, bytes), big);
        }
    }

    /// What the user wants to see as text shows whatever it has: in one with a zero byte
    /// that is no UTF-8 each byte is a character and comes back.
    #[test]
    fn a_file_that_is_no_text_can_show_a_character_for_each_byte() {
        let all: Vec<u8> = (0..=255).collect();
        let late = [&b"PK\x03\x04\0 ab\r\n"[..], "\u{E4}".as_bytes(), b"\xFF\0"].concat();
        for bytes in [&all[..], &late, b"\0\xFF", b"\xFF\0"] {
            for encoding in [Encoding::Windows1252, Encoding::Iso8859_1] {
                let fallback = Fallback {
                    encoding,
                    takes_all: true,
                };
                for size in [1, 2, 3, 7, 300] {
                    assert!(in_pieces(bytes, encoding, || size).is_err(), "{bytes:X?}");
                    let found = in_pieces(bytes, fallback, || size);
                    let (text, own, lossy) = found.expect("it shows");
                    assert_eq!((own, lossy), (encoding, true), "{bytes:X?}");
                    assert_eq!(text.len_chars(), bytes.len(), "{bytes:X?}");
                    let text = text.to_string();
                    let back = encoding.encode([&*text], text.len());
                    assert_eq!(back.expect("it has them all"), bytes);
                }
            }
        }
        // What is text stays as it is.
        for bytes in [
            &b"a\0b"[..],
            "\u{E4}\0".as_bytes(),
            b"a\xFFb",
            b"\xFF\xFEa\0",
        ] {
            let fallback = Fallback {
                takes_all: true,
                ..Encoding::Windows1252.into()
            };
            let texts = [
                in_pieces(bytes, Encoding::Windows1252, || 2),
                in_pieces(bytes, fallback, || 2),
            ];
            let [plain, all] = texts.map(|found| {
                let (text, encoding, lossy) = found.expect("text");
                (text.to_string(), encoding, lossy)
            });
            assert_eq!(plain, all);
            assert!(!all.2, "{bytes:X?}");
        }
    }

    #[test]
    fn a_file_that_turns_out_to_be_no_utf8_is_read_anew_from_its_start() {
        // Text that looks like UTF-8 for a while, longer than a few leaves.
        let start = "\u{E4}\u{20AC} and more\n".repeat(200).into_bytes();
        let mut bytes = start.clone();
        bytes.push(0xE4);
        bytes.extend_from_slice(b" end");
        for single_byte in [Encoding::Windows1252, Encoding::Iso8859_1] {
            let (text, encoding, lossy) = in_pieces(&bytes, single_byte, || 100).expect("text");
            assert_eq!((encoding, lossy), (single_byte, false));
            assert_eq!(text.len_chars(), bytes.len());
        }
        // A zero byte before it, or after it, says that it is no text.
        let mut early = b"a\0".to_vec();
        early.extend_from_slice(&bytes);
        bytes.push(0);
        for bytes in [early, bytes] {
            let found = in_pieces(&bytes, Encoding::Windows1252, || 100);
            assert_eq!(found.map(|(text, ..)| text.len_bytes()), Err(NotText));
        }
    }
}
