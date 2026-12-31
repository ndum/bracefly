use super::{Apart, Finder, as_even, between, common, longest_in_order};
use crate::history::Piece;
use crate::testing::Random;

/// The items that `old` and `new` have in common, checked against both: in
/// order, alike, and none of the pieces touching the next one.
fn checked(old: &[u8], new: &[u8]) -> Vec<Piece> {
    let pieces = common(old, new);
    let mut at = (0, 0);
    for (index, piece) in pieces.iter().enumerate() {
        let Piece {
            old: one,
            new: other,
            length,
        } = *piece;
        assert!(length > 0 && one >= at.0 && other >= at.1, "{pieces:?}");
        assert!(index == 0 || (one, other) != at, "{pieces:?}");
        assert_eq!(old[one..one + length], new[other..other + length]);
        at = (one + length, other + length);
    }
    // The parts between them and the pieces are both lists again.
    let parts = between(&pieces, old.len(), new.len());
    let gone: usize = parts.iter().map(|part| part.old.len()).sum();
    let came: usize = parts.iter().map(|part| part.new.len()).sum();
    let kept: usize = pieces.iter().map(|piece| piece.length).sum();
    assert_eq!((gone + kept, came + kept), (old.len(), new.len()));
    for part in &parts {
        assert!(!part.old.is_empty() || !part.new.is_empty(), "{parts:?}");
    }
    pieces
}

/// How many items the longest row has that stands in both.
fn longest(old: &[usize], new: &[usize]) -> usize {
    let mut row = vec![0; new.len() + 1];
    for one in old {
        let mut corner = 0;
        for (at, other) in new.iter().enumerate() {
            let above = row[at + 1];
            row[at + 1] = if one == other {
                corner + 1
            } else {
                above.max(row[at])
            };
            corner = above;
        }
    }
    row[new.len()]
}

fn kept(old: &[u8], new: &[u8]) -> usize {
    checked(old, new).iter().map(|piece| piece.length).sum()
}

#[test]
fn what_two_lists_have_in_common_is_found() {
    let piece = |old, new, length| Piece { old, new, length };
    assert_eq!(checked(b"", b""), []);
    assert_eq!(checked(b"abc", b""), []);
    assert_eq!(checked(b"abc", b"abc"), [piece(0, 0, 3)]);
    assert_eq!(checked(b"abc", b"xyz"), []);
    // At the start, at the end, and between.
    assert_eq!(checked(b"abcd", b"abxd"), [piece(0, 0, 2), piece(3, 3, 1)]);
    assert_eq!(checked(b"abc", b"xabcy"), [piece(0, 1, 3)]);
    // What stands there once goes with itself, although the fewest changes
    // would keep the two others.
    assert_eq!(checked(b"xpp", b"ppx"), [piece(0, 2, 1)]);
    // Where nothing does, the fewest changes count.
    assert_eq!(kept(b"abab", b"baba"), 3);
    assert_eq!(kept(b"aabb", b"bbaa"), 2);
}

#[test]
fn the_parts_between_what_is_common_are_told() {
    let parts = |old: &[u8], new: &[u8]| between(&common(old, new), old.len(), new.len());
    assert_eq!(parts(b"abc", b"abc"), []);
    let apart = |old, new| Apart { old, new };
    assert_eq!(
        parts(b"abcd", b"xbcdy"),
        [apart(0..1, 0..1), apart(4..4, 4..5)]
    );
    assert_eq!(parts(b"abcd", b"ad"), [apart(1..3, 1..1)]);
    assert_eq!(parts(b"", b"ab"), [apart(0..0, 0..2)]);
}

#[test]
fn the_fewest_changes_keep_as_much_as_can_stay() {
    let mut random = Random(0x1D1F_1234_5678_9ABC);
    let mut have_changes = 0;
    for _ in 0..3000 {
        let few = 1 + random.below(4);
        let mut some = |most: usize| -> Vec<usize> {
            let count = 1 + random.below(most);
            (0..count).map(|_| random.below(few)).collect()
        };
        let (old, new) = (some(30), some(30));
        let mut finder = Finder {
            old: &old,
            new: &new,
            seen: Vec::new(),
            looks: 0,
            found: Vec::new(),
        };
        finder.fewest_changes(&(0..old.len()), &(0..new.len()));
        let mut found = finder.found;
        found.sort_unstable_by_key(|piece| piece.old);
        let mut at = (0, 0);
        for piece in &found {
            assert!(piece.old >= at.0 && piece.new >= at.1, "{found:?}");
            at = (piece.old + piece.length, piece.new + piece.length);
            assert_eq!(old[piece.old..at.0], new[piece.new..at.1]);
        }
        let kept: usize = found.iter().map(|piece| piece.length).sum();
        assert_eq!(kept, longest(&old, &new), "{old:?} {new:?}");
        have_changes += usize::from(old != new);
    }
    assert!(have_changes > 2000, "{have_changes}");
}

#[test]
fn random_lists_are_taken_apart_and_together() {
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    for _ in 0..3000 {
        let kinds = 1 + random.below(60);
        let mut list: Vec<u8> = (0..random.below(80))
            .map(|_| random.below(kinds) as u8)
            .collect();
        let old = list.clone();
        for _ in 0..random.below(8) {
            let at = random.below(list.len() + 1);
            if random.below(2) == 0 {
                list.insert(at, random.below(kinds) as u8);
            } else if at < list.len() {
                list.remove(at);
            }
        }
        checked(&old, &list);
        checked(&list, &old);
    }
}

#[test]
fn large_parts_with_nothing_to_say_to_each_other_take_no_time() {
    // Two kinds of items alone, in another order, and far more changes than are
    // looked for.
    let mut random = Random(0x55AA_1234_5678_9ABC);
    let mut some = || -> Vec<u8> { (0..200_000).map(|_| random.below(2) as u8).collect() };
    let (old, new) = (some(), some());
    let begun = std::time::Instant::now();
    checked(&old, &new);
    assert!(begun.elapsed() < std::time::Duration::from_secs(10));
}

#[test]
fn a_row_in_order_is_as_long_as_it_can_be() {
    let order = |seconds: &[usize]| -> Vec<usize> {
        let pairs: Vec<_> = seconds.iter().copied().enumerate().collect();
        longest_in_order(&pairs)
            .into_iter()
            .map(|(_, second)| second)
            .collect()
    };
    assert_eq!(order(&[]), []);
    assert_eq!(order(&[3, 1, 2]), [1, 2]);
    assert_eq!(order(&[0, 4, 1, 5, 2, 6, 3]), [0, 1, 2, 3]);
    assert_eq!(order(&[3, 2, 1]).len(), 1);
}

#[test]
fn a_number_is_bounded_without_a_change_of_its_kind() {
    let all = [(3, 5), (5, 5), (6, 5), (7, 5), (1, 1), (2, 1)];
    assert_eq!(
        all.map(|(number, limit)| as_even(number, limit)),
        [3, 5, 4, 5, 1, 0]
    );
}
