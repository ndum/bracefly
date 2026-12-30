//! Finding what differs between a text and another one that is read piece by
//! piece, such as a file that another program changed. They are held against
//! each other from the front up to the first difference and from the back down
//! to the last one, so that of the other text only the lines between them have
//! to come into memory.

use std::convert::Infallible;
use std::ops::Range;

use crate::rope::Rope;

/// How many bytes are read and compared at once.
pub(crate) const BLOCK: usize = 256 << 10;

/// A text that is read at any place.
pub(crate) trait Content {
    /// Why it cannot be read.
    type Error;

    /// How many bytes it has.
    fn length(&self) -> usize;

    /// Reads the bytes from `at` on, as many as `into` has room for.
    ///
    /// # Errors
    ///
    /// If they cannot be read.
    fn read_at(&mut self, at: usize, into: &mut [u8]) -> Result<(), Self::Error>;
}

impl Content for &Rope {
    type Error = Infallible;

    fn length(&self) -> usize {
        self.len_bytes()
    }

    fn read_at(&mut self, at: usize, mut into: &mut [u8]) -> Result<(), Infallible> {
        for piece in self.bytes(at..at + into.len()) {
            let (start, rest) = into.split_at_mut(piece.len());
            start.copy_from_slice(piece);
            into = rest;
        }
        Ok(())
    }
}

/// The lines of a text from the first to the last one that another text has
/// otherwise, and at times the one after that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Difference {
    /// Where they are in the text.
    pub(crate) gone: Range<usize>,
    /// Where the other text has the lines that took their place.
    pub(crate) came: Range<usize>,
}

/// What differs between `text` and `other`; `None` when they are the same.
/// Before each block `go_on` is told how many bytes were compared.
///
/// # Errors
///
/// If `other` cannot be read, and what `go_on` ends it with.
pub(crate) fn difference<C: Content, E: From<C::Error>>(
    text: &Rope,
    other: &mut C,
    go_on: impl FnMut(usize) -> Result<(), E>,
) -> Result<Option<Difference>, E> {
    difference_in(text, other, BLOCK, go_on)
}

/// The same in blocks of `size` bytes.
fn difference_in<C: Content, E: From<C::Error>>(
    text: &Rope,
    other: &mut C,
    size: usize,
    mut go_on: impl FnMut(usize) -> Result<(), E>,
) -> Result<Option<Difference>, E> {
    let (length, others) = (text.len_bytes(), other.length());
    let shorter = length.min(others);
    let mut buffer = vec![0; size.min(shorter)];
    let mut same = 0;
    while same < shorter {
        go_on(same)?;
        let block = &mut buffer[..size.min(shorter - same)];
        other.read_at(same, block)?;
        let alike = alike_from_start(text.bytes(same..same + block.len()), block);
        same += alike;
        if alike < block.len() {
            break;
        }
    }
    if same == length && same == others {
        return Ok(None);
    }
    // What is the same at the end reaches down to there at the most.
    let mut rest = 0;
    while rest < shorter - same {
        go_on(same + rest)?;
        let block = &mut buffer[..size.min(shorter - same - rest)];
        let (end, others) = (length - rest, others - rest);
        other.read_at(others - block.len(), block)?;
        let alike = alike_to_end(text.bytes(end - block.len()..end), block);
        rest += alike;
        if alike < block.len() {
            break;
        }
    }
    // Whole lines: from the start of the one with the first difference to the
    // end of the one that the common end begins in.
    let line_at = |at: usize| text.byte_to_line(text.floor_char_boundary(at));
    let start = text.line_to_byte(line_at(same));
    let end = text.line_to_byte(line_at(length - rest) + 1);
    Ok(Some(Difference {
        gone: start..end,
        came: start..others - (length - end),
    }))
}

/// How many bytes `pieces`, a text as long as `block`, has in common with it
/// from its start on.
fn alike_from_start<'a>(pieces: impl Iterator<Item = &'a [u8]>, block: &[u8]) -> usize {
    let mut alike = 0;
    for piece in pieces {
        let other = &block[alike..alike + piece.len()];
        if piece != other {
            let both = piece.iter().zip(other);
            return alike + both.take_while(|(left, right)| left == right).count();
        }
        alike += piece.len();
    }
    alike
}

/// The same from its end back.
fn alike_to_end<'a>(pieces: impl Iterator<Item = &'a [u8]>, block: &[u8]) -> usize {
    let (mut at, mut alike) = (0, 0);
    for piece in pieces {
        let other = &block[at..at + piece.len()];
        at += piece.len();
        if piece == other {
            alike += piece.len();
        } else {
            let both = piece.iter().rev().zip(other.iter().rev());
            alike = both.take_while(|(left, right)| left == right).count();
        }
    }
    alike
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use super::{Difference, difference, difference_in};
    use crate::rope::Rope;
    use crate::testing::Random;

    /// The same by looking at both texts as a whole: the lines from the one
    /// with the first difference to the one in which the common end begins.
    fn expected(text: &str, other: &str) -> Option<Difference> {
        if text == other {
            return None;
        }
        let shorter = text.len().min(other.len());
        let both = text.bytes().zip(other.bytes());
        let same = both.take_while(|(left, right)| left == right).count();
        let both = text.bytes().rev().zip(other.bytes().rev());
        let both = both.take(shorter - same);
        let rest = both.take_while(|(left, right)| left == right).count();
        let before = &text.as_bytes()[..same];
        let feed = before.iter().rposition(|&byte| byte == b'\n');
        let start = feed.map_or(0, |at| at + 1);
        let behind = &text.as_bytes()[text.len() - rest..];
        let feed = behind.iter().position(|&byte| byte == b'\n');
        let end = feed.map_or(text.len(), |at| text.len() - rest + at + 1);
        Some(Difference {
            gone: start..end,
            came: start..other.len() - (text.len() - end),
        })
    }

    fn found(text: &str, other: &str, size: usize) -> Option<Difference> {
        let (text, other) = (Rope::from(text), Rope::from(other));
        let Ok(found) = difference_in(&text, &mut &other, size, |_| Ok::<_, Infallible>(()));
        found
    }

    #[test]
    fn whole_lines_from_the_first_to_the_last_difference_are_found() {
        fn differs<'a>(text: &'a str, other: &'a str) -> (&'a str, &'a str) {
            let found = found(text, other, 4).expect("a difference");
            (&text[found.gone], &other[found.came])
        }
        assert_eq!(found("", "", 4), None);
        assert_eq!(found("one\ntwo\n", "one\ntwo\n", 4), None);
        assert_eq!(
            differs("one\ntwo\nthree\n", "one\nTWO\nthree\n"),
            ("two\n", "TWO\n")
        );
        // What comes in or goes between lines, with the line after it, whose
        // start may have changed; at the end there is none.
        assert_eq!(differs("a\nb\n", "a\nx\nb\n"), ("b\n", "x\nb\n"));
        assert_eq!(differs("a\nb\n", "b\n"), ("a\nb\n", "b\n"));
        assert_eq!(differs("a\nb\n", "a\nxb\n"), ("b\n", "xb\n"));
        assert_eq!(differs("a\n", "a\nb\nc"), ("", "b\nc"));
        assert_eq!(differs("a\nb", "a\n"), ("b", ""));
        assert_eq!(differs("", "a"), ("", "a"));
        assert_eq!(differs("a", ""), ("a", ""));
        // A line that is there twice counts at the start or at the end.
        assert_eq!(differs("a\na\n", "a\n"), ("a\n", ""));
        assert_eq!(differs("a\n", "a\na\n"), ("", "a\n"));
        // Characters that share their first or their last bytes.
        assert_eq!(
            differs("\u{E4}\n\u{E4}\n", "\u{E4}\n\u{F6}\n"),
            ("\u{E4}\n", "\u{F6}\n")
        );
        assert_eq!(differs("\u{E4}", "\u{124}"), ("\u{E4}", "\u{124}"));
        // The ending of a line belongs to it.
        assert_eq!(differs("a\r\nb\r\n", "a\nb\r\n"), ("a\r\n", "a\n"));
    }

    #[test]
    fn blocks_of_every_size_find_the_same() {
        const PIECES: &[&str] = &[
            "a",
            "b",
            "ab",
            "\n",
            "\n",
            "\r\n",
            "\u{E4}",
            "\u{F6}",
            "\u{124}",
            "\u{20AC}",
            "\u{1F600}",
            "\u{1F601}",
        ];
        let mut random = Random(0x9e37_79b9_7f4a_7c15);
        let mut differ = 0;
        for _ in 0..20_000 {
            let mut some = |most: usize| -> String {
                (0..random.below(most))
                    .map(|_| random.pick(PIECES))
                    .collect()
            };
            // Texts that share their start, their end, both or neither.
            let (start, end) = (some(12), some(12));
            let text = format!("{start}{}{end}", some(5));
            let other = match random.below(8) {
                0 => some_of(&mut random, PIECES, 20),
                1 => format!("{start}{}", some_of(&mut random, PIECES, 5)),
                2 => format!("{}{end}", some_of(&mut random, PIECES, 5)),
                _ => format!("{start}{}{end}", some_of(&mut random, PIECES, 5)),
            };
            let size = 1 + random.below(24);
            let found = found(&text, &other, size);
            assert_eq!(found, expected(&text, &other), "{text:?} {other:?} {size}");
            if let Some(Difference { gone, came }) = found {
                differ += 1;
                // The one with the lines of the other one in it is that one.
                let mut text = Rope::from(&*text);
                text.replace(gone, &other[came]);
                assert_eq!(text.to_string(), other);
            }
        }
        assert!(differ > 15_000, "{differ}");
    }

    /// Up to `most` of `pieces`.
    fn some_of(random: &mut Random, pieces: &[&str], most: usize) -> String {
        (0..random.below(most))
            .map(|_| random.pick(pieces))
            .collect()
    }

    #[test]
    fn who_asks_is_told_before_every_block_and_can_end_it() {
        let whole = "0123456789\n".repeat(10);
        let text = Rope::from(&*whole);
        let told_with = |mut other: &Rope| {
            let mut told = Vec::new();
            let ended = difference_in(&text, &mut other, 40, |done| {
                told.push(done);
                if told.len() == 3 { Err(Ended) } else { Ok(()) }
            });
            assert_eq!(ended, Err(Ended));
            told
        };
        assert_eq!(told_with(&text), [0, 40, 80]);
        // On the way back from the end, too.
        let first = format!("x{}", &whole[1..]);
        assert_eq!(told_with(&Rope::from(&*first)), [0, 0, 40]);
        assert_eq!(
            difference(&text, &mut &text, |_| Ok::<_, Ended>(())),
            Ok(None)
        );
    }

    /// Somebody ends it.
    #[derive(Debug, PartialEq, Eq)]
    struct Ended;

    impl From<Infallible> for Ended {
        fn from(never: Infallible) -> Self {
            match never {}
        }
    }
}
