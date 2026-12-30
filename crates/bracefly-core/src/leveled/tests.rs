//! Tests of two texts with their lines level: the rows, the places, what a place
//! that is taken back leaves, and the words that differ within a line.

use super::{Columns, Leveled, Row, differing, lines_of};
use crate::file::LineEnding;
use crate::rope::Rope;
use crate::testing::Random;

fn leveled(old: &str, new: &str) -> Leveled {
    Leveled::of(&Rope::from(old), &Rope::from(new))
}

/// The rows as a reader sees them: a line of both texts, one that went with a
/// minus, one that came with a plus.
fn shown(old: &str, new: &str, columns: Columns) -> Vec<String> {
    let both = leveled(old, new);
    let (old, new) = (lines_of(old), lines_of(new));
    let rows = (0..both.rows(columns)).map(|row| both.row(row, columns));
    rows.map(|row| match row {
        Row {
            old: Some(one),
            new: Some(_),
            place: None,
        } => old[one].to_owned(),
        Row {
            old: one,
            new: other,
            ..
        } => {
            let one = one.map(|line| format!("-{}", old[line]));
            let other = other.map(|line| format!("+{}", new[line]));
            [one, other]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ")
        }
    })
    .collect()
}

#[test]
fn lines_of_both_texts_stand_level() {
    let old = "a\nb\nc\nd\n";
    let new = "a\nB\nB2\nc\nd\n";
    let two = ["a", "-b +B", "+B2", "c", "d", ""];
    assert_eq!(shown(old, new, Columns::Two), two);
    let one = ["a", "-b", "+B", "+B2", "c", "d", ""];
    assert_eq!(shown(old, new, Columns::One), one);
    let both = leveled(old, new);
    assert_eq!((both.count(), both.sizes()), (1, (2, 1)));
    assert_eq!(both.rows_of(0, Columns::Two), 1..3);
    assert_eq!(both.rows_of(0, Columns::One), 1..4);
    assert_eq!(
        [both.beside(0, 1, false), both.beside(0, 2, true)],
        [Some(1), None]
    );
    // Texts that are the same, also but for their line endings, have no places.
    for (old, new) in [("", ""), ("a\nb", "a\nb"), ("a\r\nb\r\n", "a\nb\n")] {
        let both = leveled(old, new);
        assert_eq!(
            (both.count(), both.rows(Columns::Two)),
            (0, lines_of(old).len())
        );
    }
    // A last line without an ending is not the same as one with it.
    assert_eq!(shown("a\n", "a", Columns::Two), ["a", "-"]);
    assert_eq!(shown("", "a\n", Columns::Two), ["+a", ""]);
}

/// A carriage return at the very end is no line ending, and stays.
#[test]
fn a_carriage_return_at_the_end_is_a_sign_like_others() {
    let (old, new) = ("a\nb\nc\r", "X\nb\nc\r");
    let both = leveled(old, new);
    assert_eq!(both.count(), 1);
    let (old, new) = (Rope::from(old), Rope::from(new));
    let back = both.taken_back(Some(0), &old, &new, LineEnding::Lf);
    assert_eq!(back, "a\nb\nc\r");
    // Lines that come behind it do not run into it.
    let (old, new) = (Rope::from("a\r\nb"), Rope::from("a\r"));
    let both = Leveled::of(&old, &new);
    assert_eq!(both.taken_back(None, &old, &new, LineEnding::Lf), "a\nb");
}

#[test]
fn a_block_that_came_begins_where_one_would_say_so() {
    // The function came with the empty line behind it, not with the one before.
    let old = "fn a() {\n}\n\nfn c() {\n}\n";
    let new = "fn a() {\n}\n\nfn b() {\n}\n\nfn c() {\n}\n";
    let expected = [
        "fn a() {",
        "}",
        "",
        "+fn b() {",
        "+}",
        "+",
        "fn c() {",
        "}",
        "",
    ];
    assert_eq!(shown(old, new, Columns::Two), expected);
    // The other way round it went.
    let expected = expected.map(|line| line.replace('+', "-"));
    assert_eq!(shown(new, old, Columns::Two), expected);
    // A block within others begins with the line that stands farthest out.
    let old = "x\n  if a {\n    b\n  }\n  if a {\n    c\n  }\ny\n";
    let new = "x\n  if a {\n    b\n  }\n  if a {\n    d\n  }\n  if a {\n    c\n  }\ny\n";
    let rows = shown(old, new, Columns::Two);
    assert_eq!(rows[4..7], ["+  if a {", "+    d", "+  }"]);
    // Of lines that stand as far out, the one behind an empty line is the first.
    let old = "use a;\n\n#[test]\nfn c() {\n}\n";
    let new = "use a;\n\n#[test]\nfn b() {\n}\n\n#[test]\nfn c() {\n}\n";
    let rows = shown(old, new, Columns::Two);
    assert_eq!(
        rows[1..7],
        ["", "+#[test]", "+fn b() {", "+}", "+", "#[test]"]
    );
    // It never moves over the place before it, although its lines are the same.
    let rows = shown("\nb\nb", "}\n\n\n  a\n}\n\nb\n}", Columns::Two);
    assert_eq!(rows, ["+}", "", "+", "+  a", "+}", "+", "b", "-b +}"]);
    // One at the start and one at the end stay there.
    assert_eq!(shown("b\n", "a\nb\n", Columns::Two), ["+a", "b", ""]);
    assert_eq!(shown("a", "a\na", Columns::Two), ["a", "+a"]);
}

#[test]
fn a_place_can_be_taken_back_alone() {
    let (old, new) = ("a\nb\nc\nd\ne\n", "a\nX\nc\nd\nY\nZ\ne\n");
    let both = leveled(old, new);
    assert_eq!(both.count(), 2);
    let back = |place, new: &str, ending| {
        both.taken_back(place, &Rope::from(old), &Rope::from(new), ending)
    };
    assert_eq!(back(Some(0), new, LineEnding::Lf), "a\nb\nc\nd\nY\nZ\ne\n");
    assert_eq!(back(Some(1), new, LineEnding::Lf), "a\nX\nc\nd\ne\n");
    assert_eq!(back(None, new, LineEnding::Lf), old);
    // What comes back gets the endings of the file, and the others keep theirs.
    let new = new.replace('\n', "\r\n").replace("d\r\n", "d\n");
    assert_eq!(
        back(Some(0), &new, LineEnding::CrLf),
        "a\r\nb\r\nc\r\nd\nY\r\nZ\r\ne\r\n"
    );
    // At the end of a text without an ending there.
    let (old, new) = ("a\nb\nc", "a");
    let both = leveled(old, new);
    let back = both.taken_back(
        Some(0),
        &Rope::from(old),
        &Rope::from(new),
        LineEnding::CrLf,
    );
    assert_eq!(back, "a\r\nb\r\nc");
    let both = leveled(new, old);
    let back = both.taken_back(
        Some(0),
        &Rope::from(new),
        &Rope::from(old),
        LineEnding::CrLf,
    );
    assert_eq!(back, "a");
}

#[test]
fn the_words_that_differ_are_marked() {
    let marked = |old: &str, new: &str| {
        let marks = differing(old, new);
        let words = |line: &str, marks: &[std::ops::Range<usize>]| -> Vec<String> {
            marks
                .iter()
                .map(|mark| line[mark.clone()].to_owned())
                .collect()
        };
        (words(old, &marks[0]), words(new, &marks[1]))
    };
    let of = |old: &[&str], new: &[&str]| {
        let own = |words: &[&str]| {
            words
                .iter()
                .map(|word| (*word).to_owned())
                .collect::<Vec<_>>()
        };
        (own(old), own(new))
    };
    assert_eq!(
        marked(
            "const STATIONS = ['hamburg', 'cuxhaven'];",
            "const STATIONS = ['hamburg', 'cuxhaven', 'husum'];"
        ),
        of(&[], &[", 'husum'"])
    );
    assert_eq!(
        marked("let a = 1;", "let über = 2;"),
        of(&["a", "1"], &["über", "2"])
    );
    // Words beside each other are one mark, with the blank between them.
    assert_eq!(
        marked("fn read(one two: u8) {", "fn read(three four: u8) {"),
        of(&["one two"], &["three four"])
    );
    // Lines with little in common are others as a whole, and so are very long
    // ones.
    for (old, new) in [
        ("let a = 1;", "return texts.flatMap(parse);"),
        // Blanks are nothing in common.
        ("a b c d e f", "u v w x y z"),
        ("", "a"),
        ("same", "same"),
        (&*"ab ".repeat(900), &*"ab ".repeat(901)),
    ] {
        assert_eq!(marked(old, new), of(&[], &[]));
    }
}

/// Whatever the texts are, every line of both stands in one row in its order, and
/// what is taken back place by place, from the last one on, is the old text.
#[test]
fn every_line_of_both_texts_has_its_row() {
    let mut random = Random(0x0DD5_1DE5_2026);
    let lines = ["", "}", "  a", "  b", "c {", "d"];
    for _ in 0..500 {
        let mut text = || {
            let count = random.below(14);
            let lines = (0..count).map(|_| lines[random.below(lines.len())]);
            lines.collect::<Vec<_>>().join("\n")
        };
        let (old, new) = (text(), text());
        let both = leveled(&old, &new);
        let own = [lines_of(&old), lines_of(&new)];
        for columns in [Columns::Two, Columns::One] {
            let rows: Vec<Row> = (0..both.rows(columns))
                .map(|row| both.row(row, columns))
                .collect();
            for (side, lines) in own.iter().enumerate() {
                let in_rows = rows.iter().filter_map(|row| [row.old, row.new][side]);
                assert!(in_rows.eq(0..lines.len()), "{old:?} {new:?} {rows:?}");
            }
            for (index, row) in rows.iter().enumerate() {
                match (row.place, row.old, row.new) {
                    (None, Some(one), Some(other)) => assert_eq!(own[0][one], own[1][other]),
                    (None, ..) => panic!("half a row: {row:?}"),
                    (Some(place), one, other) => {
                        assert!(one.is_some() || other.is_some());
                        assert!(both.rows_of(place, columns).contains(&index));
                    }
                }
            }
        }
        let (one, other) = (Rope::from(&*old), Rope::from(&*new));
        for place in 0..both.count() {
            // Alone it changes nothing but its lines.
            let whole = both.taken_back(Some(place), &one, &other, LineEnding::Lf);
            assert_eq!(leveled(&new, &whole).count(), 1, "{old:?} {new:?} {place}");
        }
        // One after the other they lead to the old text.
        let mut now = new.clone();
        for _ in 0..30 {
            let both = leveled(&old, &now);
            let Some(last) = both.count().checked_sub(1) else {
                break;
            };
            now = both.taken_back(Some(last), &one, &Rope::from(&*now), LineEnding::Lf);
        }
        assert_eq!(now, old);
        assert_eq!(both.taken_back(None, &one, &other, LineEnding::Lf), old);
    }
}
