//! Tests of the rope. They compare it with a plain `String` over many random
//! edits; the small node sizes under test (see `node.rs`) build deep trees, so
//! that every path that splits and merges nodes runs.

use std::fmt::Write as _;
use std::sync::Arc;

use super::node::{self, MAX_LEAF, Node};
use super::{Builder, Evenness, Rope, TextSummary};
use crate::unicode::is_simple;

/// A xorshift64* generator, so that every run makes the same edits without an
/// outside crate.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        crate::testing::mixed(self.0.wrapping_mul(0x2545_F491_4F6C_DD1D))
    }

    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % n as u64).unwrap_or(0)
    }
}

/// Pieces of text with every kind of character the rope must count right:
/// ASCII, two-, three- and four-byte UTF-8, line feeds, CRLF, a lone carriage
/// return and tabs.
const PIECES: &[&str] = &[
    "a", "bc", "def ", "\n", "\r\n", "\r", "\t", "ä", "Grösse", "€", "«»", "日本", "😀", "🙂x",
    "line\n", "crlf\r\n",
];

fn random_text(rng: &mut Rng, pieces: usize) -> String {
    (0..pieces)
        .map(|_| PIECES[rng.below(PIECES.len())])
        .collect()
}

/// A random character boundary of `text`.
fn random_boundary(rng: &mut Rng, text: &str) -> usize {
    let count = text.chars().count();
    let target = rng.below(count + 1);
    text.char_indices()
        .nth(target)
        .map_or(text.len(), |(index, _)| index)
}

fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(text.match_indices('\n').map(|(index, _)| index + 1))
        .collect()
}

/// How evenly the characters of `text` lie, looked at one by one.
fn evenness(text: &str) -> Evenness {
    let of = |character| match character {
        '\t' | '\n' => Evenness::Uneven,
        _ if is_simple(character) => Evenness::InCells,
        _ => Evenness::InColumns,
    };
    text.chars().map(of).min().unwrap_or_default()
}

/// Checks `counts` against what plain searches find in `text`.
fn assert_counts(counts: TextSummary, text: &str) {
    assert_eq!(counts.bytes, text.len());
    assert_eq!(counts.chars, text.chars().count());
    assert_eq!(counts.utf16, text.encode_utf16().count());
    assert_eq!(counts.line_feeds, text.matches('\n').count());
    assert_eq!(counts.crlfs, text.matches("\r\n").count());
    assert_eq!(counts.evenness, evenness(text));
}

/// Checks the rope against the text it should hold: the content, the counts,
/// every line start and the shape of the tree.
fn assert_holds(rope: &Rope, text: &str) {
    node::check(&rope.root, true);
    assert_counts(rope.summary(), text);
    assert_eq!(rope.summary(), TextSummary::of(text));
    assert_eq!(rope.to_string(), text);
    let bytes: Vec<u8> = (0..=text.len()).map_while(|at| rope.byte(at)).collect();
    assert_eq!(bytes, text.as_bytes());
    let starts = line_starts(text);
    assert_eq!(rope.len_lines(), starts.len());
    for (line, &start) in starts.iter().enumerate() {
        assert_eq!(rope.line_to_byte(line), start, "start of line {line}");
    }
    assert_eq!(rope.line_to_byte(starts.len()), text.len());
}

#[test]
fn an_empty_rope_has_one_empty_line() {
    let rope = Rope::new();
    assert!(rope.is_empty());
    assert_eq!(rope.len_lines(), 1);
    assert_eq!(rope.line_to_byte(0), 0);
    assert_eq!(rope.line_to_byte(1), 0);
    assert_eq!(rope.line_range(0), 0..0);
    assert_eq!(rope.to_string(), "");
    assert_holds(&rope, "");
}

#[test]
fn counts_bytes_characters_utf16_units_and_line_breaks() {
    let text = "a€😀\r\nb\rc\n";
    let rope = Rope::from(text);
    assert_eq!(rope.len_bytes(), 14);
    assert_eq!(rope.len_chars(), 9);
    assert_eq!(rope.len_utf16(), 10);
    // Only line feeds end lines: the lone carriage return does not.
    assert_eq!(rope.len_lines(), 3);
    assert_eq!(rope.summary().crlfs, 1);
    assert_eq!(rope.line_range(0), 0..9);
    assert_eq!(rope.line_range(1), 10..13);
    assert_eq!(rope.line_range(2), 14..14);
    assert_holds(&rope, text);
}

#[test]
fn converts_between_bytes_characters_utf16_units_and_lines() {
    let text = "x😀y\nzé\n";
    let rope = Rope::from(text);
    for (char_index, (byte, character)) in text.char_indices().enumerate() {
        assert_eq!(rope.byte_to_char(byte), char_index);
        assert_eq!(rope.char_to_byte(char_index), byte);
        let units = text[..byte].encode_utf16().count();
        assert_eq!(rope.byte_to_utf16(byte), units);
        assert_eq!(rope.utf16_to_byte(units), byte);
        if character.len_utf16() == 2 {
            // The second unit of a surrogate pair gives the start of its character.
            assert_eq!(rope.utf16_to_byte(units + 1), byte);
        }
        assert_eq!(rope.byte_to_line(byte), text[..byte].matches('\n').count());
    }
    assert_eq!(rope.char_to_byte(rope.len_chars()), text.len());
    assert_eq!(rope.utf16_to_byte(rope.len_utf16()), text.len());
    assert_eq!(rope.byte_to_line(text.len()), 2);
}

#[test]
fn two_pieces_count_as_the_text_that_they_make_up() {
    let mut rng = Rng(0x0D0A);
    for _ in 0..300 {
        let count = rng.below(12);
        let text = random_text(&mut rng, count);
        let whole = TextSummary::of(&text);
        assert_counts(whole, &text);
        let ends: Vec<usize> = (0..=text.len())
            .filter(|end| text.is_char_boundary(*end))
            .collect();
        for &first in &ends {
            let (start, rest) = text.split_at(first);
            assert_eq!(TextSummary::of(start) + TextSummary::of(rest), whole);
            // Three pieces, some of them empty, from either side.
            for &second in ends.iter().filter(|second| **second >= first) {
                let (middle, end) = rest.split_at(second - first);
                let [start, middle, end] = [start, middle, end].map(TextSummary::of);
                assert_eq!((start + middle) + end, whole, "{text:?}");
                assert_eq!(start + (middle + end), whole, "{text:?}");
            }
        }
    }
}

#[test]
fn the_counts_before_a_place_are_those_of_the_text_there() {
    let mut rng = Rng(0x0A0D);
    for pieces in [0, 1, 5, 60, 600] {
        let text = random_text(&mut rng, pieces);
        let rope = Rope::from(text.as_str());
        for (at, _) in text.char_indices() {
            assert_eq!(rope.summary_before(at), TextSummary::of(&text[..at]));
        }
        assert_eq!(rope.summary_before(text.len()), rope.summary());
    }
}

#[test]
fn a_byte_inside_a_character_is_moved_to_its_start() {
    let text = "a€😀é";
    let rope = Rope::from(text);
    let floors: Vec<usize> = (0..=11)
        .map(|index| rope.floor_char_boundary(index))
        .collect();
    assert_eq!(floors, [0, 1, 1, 1, 4, 4, 4, 4, 8, 8, 10, 10]);
    assert_eq!(rope.floor_char_boundary(usize::MAX), text.len());
}

#[test]
fn long_texts_of_wide_characters_build_in_one_pass() {
    // Characters of every length, alone and mixed: the even split moves its
    // cuts back to character boundaries by up to three bytes. The split once
    // tried again with one chunk more whenever a chunk came out too large,
    // over the whole text each time, which made 4 MB of such text take
    // seconds; now every chunk fits at the first pass.
    for piece in ["ä", "€", "😀", "aä€😀"] {
        for count in [10, 1_000, 50_000] {
            let text = piece.repeat(count);
            let rope = Rope::from(text.as_str());
            assert_holds(&rope, &text);
        }
    }
}

#[test]
fn a_text_that_comes_in_pieces_makes_the_same_rope() {
    let mut rng = Rng(0x9B01_1234_5678_9ABC);
    for round in 0..400 {
        // Pieces shorter and longer than a leaf, and some without a text.
        let longest = [1, 10, 40, 400][round % 4];
        let pieces: Vec<String> = (0..rng.below(40))
            .map(|_| {
                let length = rng.below(longest);
                random_text(&mut rng, length)
            })
            .collect();
        let mut builder = Builder::default();
        let mut text = String::new();
        for piece in &pieces {
            builder.push(piece);
            text.push_str(piece);
            assert_eq!(builder.pieces().collect::<String>(), text);
        }
        assert_holds(&builder.finish(), &text);
    }
}

#[test]
fn the_pieces_of_a_range_join_to_its_text() {
    let mut rng = Rng(0x8A);
    for pieces in [0, 1, 3, 40, 400, 4000] {
        let text = random_text(&mut rng, pieces);
        let rope = Rope::from(text.as_str());
        for _ in 0..200 {
            let (a, b) = (
                random_boundary(&mut rng, &text),
                random_boundary(&mut rng, &text),
            );
            let (start, end) = (a.min(b), a.max(b));
            let parts: Vec<&str> = rope.chunks(start..end).collect();
            assert!(parts.iter().all(|part| !part.is_empty()));
            assert_eq!(parts.concat(), text[start..end], "{start}..{end}");
            // Its first pieces come without the others.
            let first = rope.chunks(start..text.len()).next().unwrap_or("");
            assert!(text[start..].starts_with(first));
            assert_eq!(first.is_empty(), start == text.len());
        }
    }
}

#[test]
fn whole_nodes_are_passed_over_where_the_text_lies_evenly_enough() {
    let mut rng = Rng(0x9C);
    let even = "Grösse «über» alles – plain text, too; ".repeat(12);
    let pieces = [&*even, &even[..90], "😀", "a\u{301}b", "\t", "x", "日本"];
    let (mut in_cells, mut in_columns) = (0, 0);
    for _ in 0..300 {
        let text: String = (0..rng.below(16))
            .map(|_| pieces[rng.below(pieces.len())])
            .collect();
        let rope = Rope::from(text.as_str());
        let ends = [0; 2].map(|_| random_boundary(&mut rng, &text));
        let (start, end) = (ends[0].min(ends[1]), ends[0].max(ends[1]));
        let is_strict = rng.below(2) == 0;
        let least = if is_strict {
            Evenness::InCells
        } else {
            Evenness::InColumns
        };
        let mut chunks = rope.chunks_to_pass(start..end);
        let mut at = start;
        loop {
            let most = [0, 1, 40, 300, usize::MAX][rng.below(5)];
            let (bytes, count) = chunks.pass(least, most);
            let passed = &text[at..at + bytes];
            assert!(evenness(passed) >= least, "{passed:?}");
            assert_eq!(count, passed.chars().count());
            assert!(count == 0 || count < most, "{count} of {most}");
            *if is_strict {
                &mut in_cells
            } else {
                &mut in_columns
            } += count;
            at += bytes;
            let Some(chunk) = chunks.next() else { break };
            assert!(text[at..].starts_with(chunk));
            at += chunk.len();
        }
        assert_eq!(at, end);
    }
    assert!(
        in_cells > 5_000 && in_columns > 5_000,
        "{in_cells}, {in_columns}"
    );
    // After the first chunk an even text takes one step, however long it is.
    let rope = Rope::from(even.repeat(50));
    let mut chunks = rope.chunks_to_pass(0..rope.len_bytes());
    let first = chunks.next().expect("a first chunk").chars().count();
    let (_, count) = chunks.pass(Evenness::InCells, usize::MAX);
    assert_eq!(first + count, rope.len_chars());
    assert_eq!(chunks.next(), None);
    // What lies `most` characters ahead stays ahead, also where nodes end
    // right there.
    let mut chunks = rope.chunks_to_pass(0..rope.len_bytes());
    chunks.next();
    let (_, passed) = chunks.pass(Evenness::InCells, count);
    let last = chunks.next().expect("a last chunk").chars().count();
    assert_eq!(passed + last, count);
}

#[test]
fn the_bytes_of_a_range_can_begin_and_end_inside_a_character() {
    let mut rng = Rng(0x9B);
    for pieces in [0, 1, 3, 40, 400] {
        let text = random_text(&mut rng, pieces);
        let rope = Rope::from(text.as_str());
        for _ in 0..400 {
            let (a, b) = (rng.below(text.len() + 1), rng.below(text.len() + 1));
            let (start, end) = (a.min(b), a.max(b));
            let parts: Vec<&[u8]> = rope.bytes(start..end).collect();
            assert_eq!(
                parts.concat(),
                text.as_bytes()[start..end],
                "{start}..{end}"
            );
        }
    }
}

#[test]
fn random_edits_match_a_string() {
    for seed in 1..=4_u64 {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ seed);
        let mut text = random_text(&mut rng, 40);
        let mut rope = Rope::from(text.as_str());
        assert_holds(&rope, &text);
        for step in 0..1_500 {
            match rng.below(10) {
                // Inserts, sometimes larger than a leaf.
                0..=4 => {
                    let at = random_boundary(&mut rng, &text);
                    let count = if rng.below(10) == 0 { 60 } else { rng.below(8) };
                    let piece = random_text(&mut rng, count);
                    text.insert_str(at, &piece);
                    rope.insert(at, &piece);
                }
                // Removes, sometimes of a large part.
                5..=8 => {
                    let a = random_boundary(&mut rng, &text);
                    let b = random_boundary(&mut rng, &text);
                    let (start, mut end) = (a.min(b), a.max(b));
                    if rng.below(4) != 0 {
                        // Mostly short removes, so that the text keeps growing.
                        end = text[start..]
                            .char_indices()
                            .nth(rng.below(6))
                            .map_or(text.len(), |(offset, _)| start + offset)
                            .min(end);
                    }
                    text.replace_range(start..end, "");
                    rope.remove(start..end);
                }
                // Replaces.
                _ => {
                    let start = random_boundary(&mut rng, &text);
                    let end = text[start..]
                        .char_indices()
                        .nth(rng.below(4))
                        .map_or(text.len(), |(offset, _)| start + offset);
                    let count = rng.below(5);
                    let piece = random_text(&mut rng, count);
                    text.replace_range(start..end, &piece);
                    rope.replace(start..end, &piece);
                }
            }
            if step % 10 == 0 {
                assert_holds(&rope, &text);
            } else {
                node::check(&rope.root, true);
            }
        }
        assert_holds(&rope, &text);
    }
}

#[test]
fn removing_everything_leaves_an_empty_rope() {
    let mut rng = Rng(42);
    let text = random_text(&mut rng, 2_000);
    let mut rope = Rope::from(text.as_str());
    assert!(rope.len_bytes() > 20 * MAX_LEAF);
    rope.remove(0..rope.len_bytes());
    assert_holds(&rope, "");
}

#[test]
fn a_snapshot_keeps_its_text_while_the_rope_changes() {
    let mut rng = Rng(7);
    let text = random_text(&mut rng, 500);
    let mut rope = Rope::from(text.as_str());
    let snapshot = rope.clone();
    rope.insert(0, "new first line\n");
    let middle = random_boundary(&mut rng, &rope.to_string());
    rope.remove(middle..rope.len_bytes());
    assert_holds(&snapshot, &text);
    assert_ne!(rope, snapshot);
}

/// Asserts that `new` is `old` with the stretches between the two replaced,
/// and returns how many bytes of both the stretches hold.
fn assert_stretches(old: &Rope, new: &Rope) -> usize {
    let stretches = new.stretches_since(old);
    let mut text = String::new();
    let (mut old_end, mut new_end) = (0, 0);
    let mut bytes = 0;
    for stretch in &stretches {
        let same = stretch.old.start - old_end;
        // Something that both have lies between two stretches.
        assert!(old_end == 0 || same > 0, "{stretches:?}");
        assert_eq!(same, stretch.new.start - new_end, "{stretches:?}");
        text.push_str(&old.slice_to_string(old_end..stretch.old.start));
        text.push_str(&new.slice_to_string(stretch.new.clone()));
        (old_end, new_end) = (stretch.old.end, stretch.new.end);
        assert!(!stretch.old.is_empty() || !stretch.new.is_empty());
        bytes += stretch.old.len() + stretch.new.len();
    }
    text.push_str(&old.slice_to_string(old_end..old.len_bytes()));
    assert_eq!(text, new.to_string(), "{stretches:?}");
    bytes
}

#[test]
fn a_rope_knows_where_it_differs_from_a_snapshot() {
    for seed in 1..=6_u64 {
        let mut rng = Rng(0x00D1_FF00 ^ seed);
        let count = [0, 3, 40, 1_500][rng.below(4)];
        let mut rope = Rope::from(random_text(&mut rng, count).as_str());
        let mut snapshot = rope.clone();
        assert_eq!(rope.stretches_since(&snapshot), []);
        for step in 0..600 {
            let text = rope.to_string();
            let start = random_boundary(&mut rng, &text);
            let mut largest = 8 * MAX_LEAF;
            if rng.below(2) == 0 {
                let count = [1, 5, 60][rng.below(3)];
                let piece = random_text(&mut rng, count);
                largest += 2 * piece.len();
                rope.insert(start, &piece);
            } else {
                let end = if rng.below(20) == 0 {
                    random_boundary(&mut rng, &text).max(start)
                } else {
                    rope.floor_char_boundary(start + rng.below(9)).max(start)
                };
                largest += end - start;
                rope.remove(start..end);
            }
            let bytes = assert_stretches(&snapshot, &rope);
            // Both ways, as the snapshot can be the newer one.
            assert_eq!(assert_stretches(&rope, &snapshot), bytes);
            if step % 10 == 0 {
                // After one edit only what is around it.
                let before = Rope::clone(&rope);
                let at = random_boundary(&mut rng, &rope.to_string());
                rope.insert(at, "x");
                assert!(assert_stretches(&before, &rope) <= 8 * MAX_LEAF);
                snapshot = rope.clone();
            } else if step % 10 == 1 {
                assert!(bytes <= largest, "{bytes} bytes for one edit");
            }
        }
    }
    // Ropes that were built apart have nothing in common.
    let (one, other) = (Rope::from("the same"), Rope::from("the same"));
    assert_eq!(assert_stretches(&one, &other), 16);
    let long = Rope::from("line\n".repeat(1_000).as_str());
    assert_eq!(assert_stretches(&Rope::new(), &long), 5_000);
    assert_eq!(assert_stretches(&long, &Rope::new()), 5_000);
}

#[test]
fn nodes_in_another_order_are_no_common_ones() {
    // No edit does this; what is said of the two texts is true all the same.
    let [a, b, c] = ["one\n", "two\n", "six\n"].map(|text| Arc::new(Node::leaf(text.to_owned())));
    let rope = |nodes: &[&Arc<Node>]| Rope {
        root: Arc::new(Node::internal(nodes.iter().copied().cloned().collect())),
    };
    let texts = [
        rope(&[&a, &b, &c]),
        rope(&[&c, &a, &b]),
        rope(&[&b, &b, &a]),
        rope(&[&a, &c]),
    ];
    for old in &texts {
        for new in &texts {
            assert_stretches(old, new);
        }
    }
}

#[test]
fn a_large_insert_is_split_into_leaves() {
    let mut rng = Rng(11);
    let large = random_text(&mut rng, 3_000);
    let mut rope = Rope::from("start\nend\n");
    rope.insert(6, &large);
    let mut text = String::from("start\nend\n");
    text.insert_str(6, &large);
    assert_holds(&rope, &text);
}

#[test]
fn a_file_of_100_000_lines() {
    let mut rng = Rng(3);
    let mut text = String::new();
    for line in 0..100_000 {
        let _ = write!(text, "{line:6} ");
        text.push_str(&random_text(&mut rng, 3).replace(['\n', '\r'], " "));
        text.push('\n');
    }
    let mut rope = Rope::from(text.as_str());
    assert_eq!(rope.len_lines(), 100_001);
    assert_eq!(rope.line_range(54_321).start, line_starts(&text)[54_321]);
    let at = rope.line_to_byte(50_000);
    rope.insert(at, "inserted\n");
    text.insert_str(at, "inserted\n");
    let start = rope.line_to_byte(70_000);
    let end = rope.line_to_byte(80_000);
    rope.remove(start..end);
    text.replace_range(start..end, "");
    assert_holds(&rope, &text);
}

#[test]
fn ropes_with_the_same_text_are_equal() {
    let mut built = Rope::from("abc\ndef");
    let mut edited = Rope::new();
    edited.insert(0, "def");
    edited.insert(0, "abc\n");
    assert_eq!(built, edited);
    built.insert(3, "x");
    assert_ne!(built, edited);
}

#[test]
#[should_panic(expected = "inside a character")]
fn an_insert_inside_a_character_panics() {
    let mut rope = Rope::from("ä");
    rope.insert(1, "x");
}

#[test]
#[should_panic(expected = "beyond the text")]
fn a_remove_beyond_the_end_panics() {
    let mut rope = Rope::from("abc");
    rope.remove(1..4);
}

#[test]
fn the_digest_of_a_text_does_not_depend_on_its_chunks() {
    let mut random = Rng(0x5EED_0F0A_4D5E_9001);
    let mut rope = Rope::new();
    for _ in 0..400 {
        let at = rope.floor_char_boundary(random.below(rope.len_bytes() + 1));
        rope.insert(at, &"ä€x\n".repeat(random.below(60)));
    }
    let text = rope.to_string();
    let whole = Rope::from(text.as_str());
    let sizes =
        |rope: &Rope| -> Vec<usize> { rope.chunks(0..rope.len_bytes()).map(str::len).collect() };
    assert_ne!(sizes(&rope), sizes(&whole), "cut in other places");
    assert_eq!(rope.digest(), whole.digest());
    let at = text.find('x').expect("one of the letters");
    rope.remove(at..at + 1);
    assert_ne!(rope.digest(), whole.digest());
}
