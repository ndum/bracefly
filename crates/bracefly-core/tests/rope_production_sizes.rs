//! Checks the rope with the node sizes of the program.
//!
//! The unit tests in `src/rope/tests.rs` use small nodes to reach every path
//! that splits and merges them. An integration test links the library as the
//! program does, so this one runs the same kind of random edits with chunks of
//! about one kilobyte and up to sixteen children per node.

use bracefly_core::Rope;

/// A xorshift64* generator, so that every run makes the same edits.
struct Rng(u64);

impl Rng {
    const fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % n as u64).unwrap_or(0)
    }
}

const PIECES: &[&str] = &[
    "let ",
    "value",
    " = ",
    "\"text\"",
    ";\n",
    "\r\n",
    "ä",
    "€",
    "😀",
    "\t",
    "// Grösse\n",
];

fn random_text(rng: &mut Rng, pieces: usize) -> String {
    (0..pieces)
        .map(|_| PIECES[rng.below(PIECES.len())])
        .collect()
}

fn random_boundary(rng: &mut Rng, text: &str) -> usize {
    let mut index = rng.below(text.len() + 1);
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

#[test]
fn random_edits_with_the_sizes_of_the_program() {
    let mut rng = Rng(0x6E64_752D_7465_7374);
    let mut text = random_text(&mut rng, 40_000);
    let mut rope = Rope::from(text.as_str());
    for step in 0..3_000 {
        let start = random_boundary(&mut rng, &text);
        if rng.below(2) == 0 {
            let count = if rng.below(50) == 0 {
                2_000
            } else {
                rng.below(6)
            };
            let piece = random_text(&mut rng, count);
            text.insert_str(start, &piece);
            rope.insert(start, &piece);
        } else {
            let span = if rng.below(50) == 0 { 20_000 } else { 40 };
            let mut end = (start + rng.below(span)).min(text.len());
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            text.replace_range(start..end, "");
            rope.remove(start..end);
        }
        if step % 100 == 0 {
            assert_eq!(rope.to_string(), text, "after step {step}");
            for at in [random_boundary(&mut rng, &text), text.len()] {
                let (counts, before) = (rope.summary_before(at), &text[..at]);
                assert_eq!(counts.chars, before.chars().count());
                assert_eq!(counts.utf16, before.encode_utf16().count());
                assert_eq!(counts.line_feeds, before.matches('\n').count());
                assert_eq!(counts.crlfs, before.matches("\r\n").count());
            }
        }
        assert_eq!(rope.len_bytes(), text.len());
        assert_eq!(rope.len_lines(), text.matches('\n').count() + 1);
    }
    assert_eq!(rope.to_string(), text);
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(index, _)| index + 1))
        .collect();
    for (line, &start) in starts.iter().enumerate() {
        assert_eq!(rope.line_to_byte(line), start);
    }
    assert_eq!(rope.len_chars(), text.chars().count());
    assert_eq!(rope.len_utf16(), text.encode_utf16().count());
}
