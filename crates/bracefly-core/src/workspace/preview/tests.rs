//! The preview of Markdown: its layout, and what the window does with it.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::layout::{Fonts, Laid, Line, Shape, Sizes, Tone};
use super::shelf::Shelf;
use super::{LINE, Mode, SHORT};
use crate::access::{Node, Part, Role};
use crate::frame::{Frame, Rect, Viewport};
use crate::icons::Icon;
use crate::markdown::read;
use crate::pictures::Format;
use crate::scroll::Offset;
use crate::testing::{Place, turn};
use crate::theme::TokenKind;
use crate::ui::{
    App, Command, Event, Key, Language, Modifiers, MouseAction, PointerShape, Wheel, WheelUnit,
};
use crate::workspace::describing_tests::described;
use crate::workspace::driven::{self, Driven, folder, started, whole_window, window};
use crate::workspace::{Keys, Workspace};

/// How long it takes to lay large texts out. Run it with `--ignored` in a release
/// build.
#[test]
#[ignore = "it measures"]
fn how_long_the_layout_takes() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../");
    let mut texts: Vec<(&str, String)> = Vec::new();
    for file in [
        "README.md",
        "CHANGELOG.md",
        "SECURITY.md",
        "THIRD-PARTY-NOTICES.md",
    ] {
        if let Ok(text) = std::fs::read_to_string(format!("{root}{file}")) {
            texts.push((file, text));
        }
    }
    // Texts that are made to take long.
    let long = "abcdefghij".repeat(100_000);
    texts.push(("a word", long.clone()));
    texts.push(("a word in code", format!("```\n{long}\n```\n")));
    texts.push(("a word in a table", format!("| a |\n|---|\n| {long} |\n")));
    texts.push(("a word of wide letters", "\u{6f22}".repeat(300_000)));
    let pictures = (0..100_000).map(|number| format!("![]({number})"));
    texts.push(("pictures", pictures.collect()));
    texts.push(("links", "[a](b) ".repeat(140_000)));
    texts.push((
        "tables in each other",
        "<table><tr><td>a\n\n".repeat(50_000),
    ));
    let row = format!("|{}\n", "a|".repeat(100));
    let dashes = format!("|{}\n", "---|".repeat(100));
    texts.push((
        "a large table",
        format!("{row}{dashes}{}", row.repeat(5000)),
    ));
    for (file, text) in texts {
        let blocks = read(&text);
        let fonts = Fonts::of(&window());
        let begun = std::time::Instant::now();
        let laid = Laid::of(
            &blocks,
            fonts,
            900.0,
            &Sizes::new(),
            (Language::English, false),
        );
        let time = begun.elapsed();
        println!(
            "{file:>45} {:>8} bytes {:>6} rows {:>7} runs {time:?}",
            text.len(),
            laid.lines.len(),
            laid.runs.len()
        );
    }
}

/// The text of a page `width` pixels wide, laid out in the fonts of the tests, whose
/// letters take the same width each.
fn laid(text: &str, width: f32) -> Laid {
    sized(text, width, &Sizes::new())
}

fn sized(text: &str, width: f32, sizes: &Sizes) -> Laid {
    let fonts = Fonts::of(&window());
    Laid::of(&read(text), fonts, width, sizes, (Language::English, false))
}

/// Quotes of Markdown and of HTML lie in each other, and each of them takes stack.
#[test]
fn quotes_lie_in_each_other_only_so_deep() {
    let quotes = |deep: usize| {
        let mut text = String::new();
        for level in 1..=deep {
            let marks = "> ".repeat(level);
            let _ = write!(text, "{marks}{}\n{marks}\n", "<blockquote>".repeat(47));
        }
        text + &"> ".repeat(deep) + "end\n"
    };
    let bars = |text: &str| {
        let shapes = laid(text, 700.0).shapes;
        shapes
            .iter()
            .filter(|(_, shape)| matches!(shape, Shape::Bar(_)))
            .count()
    };
    assert_eq!(bars("> > a\n"), 2);
    // On a stack as small as that of a thread.
    let text = quotes(21);
    let own = std::thread::Builder::new().stack_size(1 << 20);
    let count = own.spawn(move || bars(&text)).expect("a thread").join();
    assert!(count.expect("no overflow") >= super::layout::DEEPEST - 1);
}

/// The rows of `laid`, each with the place where it begins, how high it is and what
/// stands in it; a gap stands between two pieces that do not touch.
fn rows(laid: &Laid) -> Vec<String> {
    let row = |line: &Line| {
        let first = line.pieces.first().map_or(0.0, |piece| piece.x);
        let mut text = String::new();
        let mut end = first;
        for piece in &line.pieces {
            if piece.x > end + 1.0 {
                text.push(' ');
            }
            text.push_str(&laid.text[piece.text.clone()]);
            end = piece.x + piece.width;
        }
        format!("{first:.0} {:.0}+{:.0} {text}", line.top, line.height)
    };
    laid.lines.iter().map(row).collect()
}

fn shapes(laid: &Laid) -> Vec<String> {
    let shape = |(area, shape): &(Rect, Shape)| {
        let Rect {
            x,
            y,
            width,
            height,
        } = area;
        format!("{shape:?} {x:.0} {y:.0} {width:.0}x{height:.0}")
    };
    laid.shapes.iter().map(shape).collect()
}

#[test]
fn a_page_has_the_measures_of_the_draft() {
    // The text of the tests has 13 pixels and not 14, and so everything is as much
    // smaller; a letter of the interface is 8 wide at 13.
    let own = laid(
        "# One\n\nTwo *three*\nfour\n\n## Five\n### Six\nseven\n\n---\n\neight\n",
        800.0,
    );
    assert_eq!(
        rows(&own),
        [
            "66 17+32 One",
            "66 58+22 Two three four",
            "66 102+26 Five",
            "66 145+22 Six",
            "66 173+22 seven",
            "66 230+22 eight",
        ]
    );
    assert_eq!(shapes(&own), ["Rule 66 212 669x1"]);
    assert_eq!(own.height.round(), 289.0);
    // The page is no wider than that, stands in the middle, and has less room beside it
    // where there is little.
    let edge = |width: f32| laid("a", width).lines[0].pieces[0].x;
    assert_eq!((edge(700.0), edge(300.0)), (28.0, 15.0));
}

#[test]
fn rows_end_behind_words() {
    // A row of 270 pixels has room for 32 letters of 8.3.
    let texts = |text: &str| {
        let own = laid(text, 300.0);
        let text = |row: String| row.splitn(3, ' ').nth(2).unwrap_or_default().to_owned();
        rows(&own).into_iter().map(text).collect::<Vec<_>>()
    };
    assert_eq!(
        texts("one two three four five six seven eight"),
        ["one two three four five six", "seven eight"]
    );
    // Words of several looks stay together, and a hyphen or a slash parts them.
    assert_eq!(
        texts("aaaaaaaaaaaaaaaaaaaaaaaaaaaa **bbb**ccc"),
        ["aaaaaaaaaaaaaaaaaaaaaaaaaaaa", "bbbccc"]
    );
    assert_eq!(
        texts("aaaaaaaaaaaaaaaaaaaaaaaa well-known a/b 2026-12-28"),
        ["aaaaaaaaaaaaaaaaaaaaaaaa well-", "known a/b 2026-12-28"]
    );
    // One without room in a row takes several, also where it stands behind another.
    assert_eq!(
        texts(&format!("a {}", "b".repeat(70))),
        ["a", &"b".repeat(32), &"b".repeat(32), &"b".repeat(6)]
    );
    // Signs of two cells can stand at the end of any row.
    assert_eq!(
        texts(&"\u{6F22}".repeat(20)),
        ["\u{6F22}".repeat(16), "\u{6F22}".repeat(4)]
    );
    assert_eq!(texts("a\\\nb  \nc"), ["a", "b", "c"]);
}

/// Slanted letters lean over what stands right behind them, and so that has more room.
#[test]
fn slanted_letters_touch_nothing_behind_them() {
    let gap = |text: &str| {
        let own = laid(text, 700.0);
        let pieces = &own.lines[0].pieces;
        assert_eq!(pieces.len(), 2, "{text}");
        pieces[1].x - pieces[0].x - pieces[0].width
    };
    // A blank between them is room enough, and so is the lean itself between two of one
    // look.
    let blank = gap("*a* b");
    assert!((gap("a *b*") - blank).abs() < 0.1);
    assert_eq!((gap("a*b*").round(), gap("*a~~b~~*").round()), (0.0, 0.0));
    let (comma, colon, tall) = (gap("*a*, b"), gap("*a*: b"), gap("*ab*: b"));
    assert!(comma > 0.0 && colon > comma && tall > colon && tall < blank + 1.0);
    // A cell is as much wider, so that nothing in it wraps.
    let own = laid("| *abc*: d |\n|---|\n| *abd*) |\n", 700.0);
    assert_eq!(own.lines.len(), 2, "{:?}", rows(&own));
}

#[test]
fn lists_quotes_and_tasks_have_their_marks() {
    let own = laid(
        "- a\n  - b\n- [x] c\n- [ ] d\n\n9. e\n10. f\n\n> g\n>\n> > [!TIP]\n> > h\n",
        700.0,
    );
    assert_eq!(
        rows(&own),
        [
            "50 17+22 a",
            "72 41+22 b",
            "50 65+22 c",
            "50 89+22 d",
            "38 122+22 9.",
            "62 122+22 e",
            "30 146+22 10.",
            "62 146+22 f",
            "44 179+22 g",
            "60 212+22 Tip",
            "60 236+22 h",
        ]
    );
    assert_eq!(
        shapes(&own),
        [
            "Bullet(0) 38 25 5x5",
            "Bullet(1) 60 49 5x5",
            "Task(true) 29 69 14x14",
            "Task(false) 29 93 14x14",
            "Bar(None) 28 179 3x79",
            "Bar(Some(Tip)) 44 212 3x46",
        ]
    );
    // A blank line between two entries gives all of them room.
    let own = laid("- a\n\n- b\n", 700.0);
    assert_eq!(rows(&own), ["50 17+22 a", "50 50+22 b"]);
}

#[test]
fn code_stands_in_a_card_in_its_colours() {
    let own = laid(
        "```rust\nfn a() {}\n\n\tlong_name_of_a_function_that_goes_on(1);\n```\n",
        300.0,
    );
    let kinds: Vec<Tone> = own.runs.iter().map(|run| run.tone).collect();
    assert!(
        kinds.contains(&Tone::Token(TokenKind::Keyword)),
        "{kinds:?}"
    );
    assert!(kinds.contains(&Tone::Token(TokenKind::Number)), "{kinds:?}");
    let texts: Vec<String> = { own.lines.iter() }
        .map(|line| {
            line.pieces
                .iter()
                .map(|piece| &own.text[piece.text.clone()])
                .collect()
        })
        .collect();
    // An empty line takes its row, a tab is four blanks wide, and a line without room
    // goes on in the next row.
    assert_eq!(
        texts.concat(),
        "fn a() {}    long_name_of_a_function_that_goes_on(1);"
    );
    assert!(texts.len() > 2);
    let tops: Vec<f32> = own.lines.iter().map(|line| line.top).collect();
    assert!(tops[1] - tops[0] > 1.5 * (tops[2] - tops[1]), "{tops:?}");
    let (card, Shape::Card) = own.shapes[0] else {
        panic!("{:?}", own.shapes);
    };
    for line in &own.lines {
        assert!(line.top >= card.y && line.top + line.height <= card.y + card.height);
        let last = line.pieces.last().expect("letters");
        assert!(last.x + last.width <= card.x + card.width);
    }
}

/// Such a line has no colours in the text either.
#[test]
fn a_very_long_line_of_code_has_no_colours() {
    let tones = |letters: usize| {
        let code = "pub(".repeat(letters / 4);
        let own = laid(&format!("```rust\n{code}\n```\n"), 2_000.0);
        own.runs.iter().map(|run| run.tone).collect::<Vec<_>>()
    };
    assert!(tones(400).contains(&Tone::Token(TokenKind::Keyword)));
    assert_eq!(tones(20_004), [Tone::Token(TokenKind::Text)]);
}

#[test]
fn a_table_gives_each_column_the_width_of_its_text() {
    let own = laid("| a | bb | c |\n|---|:-:|--:|\n| 1 | 2 | three |\n", 800.0);
    let edges: Vec<f32> = own
        .shapes
        .iter()
        .filter(|(area, _)| area.width < 2.0)
        .map(|(area, _)| area.x)
        .collect();
    assert_eq!(edges.len(), 4);
    let widths: Vec<f32> = edges.windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert!(widths[2] > widths[1] && widths[1] > widths[0], "{widths:?}");
    // The sides of the columns.
    let x_of = |text: &str| {
        let mut pieces = own.lines.iter().flat_map(|line| &line.pieces);
        let piece = pieces.find(|piece| &own.text[piece.text.clone()] == text);
        piece
            .map(|piece| (piece.x, piece.x + piece.width))
            .expect("the text")
    };
    let (_, right) = x_of("c");
    assert!((right - x_of("three").1).abs() < 1.5);
    let (two, bb) = (x_of("2"), x_of("bb"));
    assert!((two.0 + two.1 - bb.0 - bb.1).abs() < 2.5);
    // Where there is little room the texts wrap, and nothing passes the page.
    let long = "word ".repeat(40);
    let own = laid(
        &format!("| a | b |\n|---|---|\n| {long} | {long} |\n"),
        500.0,
    );
    assert!(own.lines.len() > 10);
    let end = own
        .lines
        .iter()
        .flat_map(|line| &line.pieces)
        .map(|piece| piece.x + piece.width);
    assert!(end.fold(0.0, f32::max) <= 500.0);
    // Nor where even the longest words have no room beside each other.
    let row = format!("|{}\n", " abcdefghijklmnop |".repeat(6));
    let own = laid(&format!("{row}|{}\n{row}", "---|".repeat(6)), 400.0);
    let end = own
        .lines
        .iter()
        .flat_map(|line| &line.pieces)
        .map(|piece| piece.x + piece.width);
    assert!(end.fold(0.0, f32::max) <= 400.0);
    // The letters of the head are bold.
    let is_bold = |line: &Line| own.runs[line.pieces[0].run].style.font.is_bold;
    let (first, last) = (own.lines.first(), own.lines.last());
    assert_eq!(
        (first.map(is_bold), last.map(is_bold)),
        (Some(true), Some(false))
    );
}

/// Two examples of code beside each other are what tables of HTML are used for.
#[test]
fn a_cell_holds_whatever_stands_in_it() {
    let text = "<table>\n<tr><th>Before</th><th>After</th></tr>\n<tr><td>\n\n```rust\nfn a() {}\n```\n\n\
                </td><td>\n\n1. one\n2. two\n\n> three\n\n</td></tr>\n</table>\n";
    let own = laid(text, 800.0);
    let edges: Vec<f32> = { own.shapes.iter() }
        .filter(|(area, shape)| *shape == Shape::Border && area.width < 2.0)
        .map(|(area, _)| area.x)
        .collect();
    assert_eq!(edges.len(), 3);
    let of = |kind: fn(&Shape) -> bool| {
        let found = own.shapes.iter().find(|(_, shape)| kind(shape));
        found.map(|(area, _)| *area).expect("the shape")
    };
    let card = of(|shape| *shape == Shape::Card);
    let bar = of(|shape| matches!(shape, Shape::Bar(_)));
    assert!(
        card.x > edges[0] && card.x + card.width < edges[1],
        "{card:?}"
    );
    assert!(bar.x > edges[1] && bar.x < edges[2], "{bar:?}");
    // The code has room without wrapping, and what stands beside it begins as high.
    let all = rows(&own);
    let code = all.iter().position(|row| row.ends_with("fn a() {}"));
    let one = all.iter().find(|row| row.ends_with("1. one")).or_else(|| {
        // The number and the text are rows of their own.
        all.iter().find(|row| row.ends_with(" one"))
    });
    assert!(code.is_some() && one.is_some(), "{all:?}");
    let first = own.lines.iter().find(|line| line.top > card.y);
    assert!((first.expect("a row").top - card.y - 10.0).abs() < 2.0);
    // An empty last cell takes nothing from what follows, and a heading in one has no
    // room above it.
    let own = laid(
        "<table><tr><td>\n\n# one\n\n</td><td></td></tr></table>\n\ntwo\n",
        800.0,
    );
    let (first, last) = (&own.lines[0], &own.lines[1]);
    assert!(first.top - own.shapes[0].0.y < 8.0, "{first:?}");
    let end = own.shapes.iter().map(|(area, _)| area.y + area.height);
    assert!(last.top - end.fold(0.0, f32::max) > 10.0, "{last:?}");
    // Without a lack of room nothing in a cell wraps.
    let rows_of = |inner: &str| {
        let text = format!("<table><tr><td>\n\n{inner}\n\n</td><td>b</td></tr></table>\n");
        laid(&text, 800.0).lines.len()
    };
    let words = "one two three four five six";
    assert_eq!(rows_of(words), 2);
    assert_eq!(rows_of(&format!("- {words}")), 2);
    assert_eq!(rows_of(&format!("> {words}")), 2);
    assert_eq!(rows_of(&format!("# {words}")), 2);
    assert_eq!(rows_of(&format!("| {words} | {words} |\n|---|---|")), 3);
    // Code gives way before a word beside it is cut.
    let long = "a = b; ".repeat(20);
    let text = format!(
        "<table><tr><td>\n\n```\n{long}\n```\n\n</td><td>Hochwasserstand</td></tr></table>\n"
    );
    let own = laid(&text, 420.0);
    let whole = |line: &Line| own.text[line.pieces[0].text.clone()] == *"Hochwasserstand";
    assert!(own.lines.iter().any(whole), "{:?}", rows(&own));
    // Nothing passes the lines around it, also where there is little room.
    let own = laid(&text.replace("fn a() {}", &"long ".repeat(40)), 420.0);
    let ends = { own.lines.iter().flat_map(|line| &line.pieces) }.map(|own| own.x + own.width);
    let last = own.shapes.iter().map(|(area, _)| area.x + area.width);
    assert!(ends.fold(0.0, f32::max) <= last.fold(0.0, f32::max));
}

/// A word can be as long as the text, and a row looks only at what has room in it.
#[test]
fn a_word_without_an_end_takes_as_many_rows_as_it_needs() {
    let word = "abcdefghij".repeat(3000);
    let own = laid(&format!("{word}\n\n```\n{word}\n```\n"), 700.0);
    let texts = own.lines.iter().flat_map(|line| &line.pieces);
    let texts: String = texts.map(|piece| &own.text[piece.text.clone()]).collect();
    assert!(texts == word.repeat(2));
    let longest = { own.lines.iter() }.map(|line| line.pieces[0].text.len());
    let longest: Vec<usize> = longest.collect();
    // All rows are full but the last one of each.
    let short = longest.iter().filter(|own| **own < 60).count();
    assert!(
        short <= 2 && longest.len() > 700,
        "{short} of {}",
        longest.len()
    );
}

/// The place of a line and the line at a place belong together, whatever stands there.
#[test]
fn a_line_has_its_place_on_the_page_and_a_place_its_line() {
    let text = "# a\n\nb\nc\nd\n\n```\ne\nf\n```\n\n- g\n- h\n\n| i |\n|---|\n| j |\n\nk\n";
    let own = laid(text, 700.0);
    let mut last = -1.0;
    for step in 0..190 {
        let line = f64::from(step) / 10.0;
        let y = own.height_of(line);
        assert!(y >= last, "{line}: {y} after {last}");
        last = y;
        let back = own.height_of(own.line_at(y));
        assert!((back - y).abs() < 0.6, "{line}: {y} and {back}");
    }
    // The lines of a paragraph share its height.
    let (from, to) = (own.height_of(2.0), own.height_of(5.0));
    assert!((own.height_of(3.5) - from.midpoint(to)).abs() < 0.5);
    // The top of a block is that of its first line, but for the first one, above which
    // the page has room.
    let top = |number: usize| own.lines[number].top;
    assert_eq!((own.height_of(0.0), own.line_at(0.0)), (0.0, 0.0));
    assert_eq!(laid("\n\na", 700.0).height_of(0.0), 0.0);
    assert_eq!(own.height_of(2.0), top(1));
    assert!((own.height_of(18.0) - own.lines.last().expect("k").top).abs() < 0.5);
    assert_eq!(laid("", 700.0).height_of(4.0), 0.0);
}

#[test]
fn a_heading_is_found_by_the_name_that_links_have_for_it() {
    let own = laid(
        "# What it does!\n\n## A `b` & c\n\n# What it does\n\n# \u{c4}rger\n",
        700.0,
    );
    let heights =
        ["what-it-does", "a-b--c", "what-it-does-1", "\u{e4}rger"].map(|name| own.heading(name));
    let tops: Vec<Option<f32>> = own.lines.iter().map(|line| Some(line.top)).collect();
    assert_eq!(heights.to_vec(), tops);
    assert_eq!(own.heading("nothing"), None);
}

#[test]
fn a_link_is_one_whatever_stands_in_it() {
    let own = laid("[a *b* `c`](d) [e](d) https://f.ch\n", 700.0);
    let links: Vec<&str> = own.links.iter().map(|link| &**link).collect();
    assert_eq!(links, ["d", "d", "https://f.ch"]);
    let areas: Vec<Rect> = own.areas_of(0).collect();
    assert_eq!(areas.len(), 1);
    // Its letters lead there, and the blank behind it does not.
    let area = areas[0];
    let at = |x: f32| own.link_at((x, area.y + 5.0));
    assert_eq!(
        (at(area.x + 1.0), at(area.x + area.width - 1.0)),
        (Some(0), Some(0))
    );
    assert_eq!(
        (at(area.x - 2.0), at(area.x + area.width + 6.5)),
        (None, None)
    );
    // One that goes on in the next row has a part in both.
    let own = laid(
        &format!("{} [{}](d)\n", "a ".repeat(12), "b ".repeat(20)),
        300.0,
    );
    assert_eq!(own.areas_of(0).count(), 2);
}

#[test]
fn a_picture_has_the_size_that_the_text_gives_it_or_its_own() {
    let mut sizes = Sizes::new();
    sizes.insert("a.png".into(), Some((200, 100)));
    sizes.insert("wide.png".into(), Some((2000, 100)));
    sizes.insert("high.png".into(), Some((1000, 100_000)));
    sizes.insert("none.png".into(), None);
    let own = |text: &str| {
        let own = sized(text, 700.0, &sizes);
        let area = own.pictures[0].area;
        (area.width, area.height)
    };
    // A pixel of the page has 13/14 of one here.
    assert_eq!(own("![](a.png)"), (186.0, 93.0));
    assert_eq!(own("<img src=a.png width=100>"), (93.0, 46.0));
    assert_eq!(own("<img src=a.png height=100>"), (186.0, 93.0));
    assert_eq!(own("<img src=a.png width=50 height=50>"), (46.0, 46.0));
    assert_eq!(own("<img src=a.png width=50%>"), (322.0, 161.0));
    // None is wider than the page, and one with very many pixels is smaller.
    assert_eq!(own("![](wide.png)"), (644.0, 32.0));
    let (width, height) = own("![](high.png)");
    assert!(width * height < 33_000_000.0 && height / width > 90.0);
    // Whatever a text asks for, it has pixels, and no more than have room.
    for asked in ["0", "1", "4294967295"] {
        let text = format!("<img src=a.png width={asked} height=4294967295>");
        let (width, height) = own(&text);
        assert!(width >= 1.0 && height >= 1.0, "{asked}: {width}x{height}");
        assert!(
            width <= 4000.0 && height <= 65_000.0,
            "{asked}: {width}x{height}"
        );
        assert!(width * height < 33_000_000.0, "{asked}: {width}x{height}");
    }
    // On a very large screen it is no wider than the atlas of a window.
    let mut fonts = Fonts::of(&window());
    fonts.unit = 8.0;
    let look = (Language::English, false);
    let own = Laid::of(&read("![](wide.png)"), fonts, 7000.0, &sizes, look);
    let area = own.pictures[0].area;
    assert_eq!((area.width, area.height), (4000.0, 200.0));
    // In the dark the other one of two shows.
    let text = "<picture><source media=\"(prefers-color-scheme: dark)\" srcset=\"wide.png\">\
                <img src=\"a.png\"></picture>";
    let source = |is_dark| {
        let look = (Language::English, is_dark);
        let own = Laid::of(&read(text), Fonts::of(&window()), 700.0, &sizes, look);
        own.pictures[0].source.to_string()
    };
    assert_eq!(
        (source(false), source(true)),
        ("a.png".to_owned(), "wide.png".to_owned())
    );
    // For one that does not show its name stands in its room, and one that nobody
    // knows yet has the same.
    let page = sized("![the name](none.png) b", 700.0, &sizes);
    assert_eq!(page.shapes.len(), 1);
    assert_eq!(page.shapes[0].1, Shape::Gap);
    assert_eq!(rows(&page).len(), 1);
    assert!(rows(&page)[0].contains("the name"), "{:?}", rows(&page));
}

/// A text with a heading, paragraphs and links.
const TEXT: &str = "# Tides\n\nWhen the *next* high water comes. See [the docs](docs/more.md#second), \
                    [the coast](<https://a.ch/b c?d>) or [below](#below).\n\n## Below\n\nThe end.\n";

/// A window with the folder `app` of a test in which `a.md` with `text` is open.
fn opened(test: &str, text: &str) -> (Place, Driven) {
    let place = folder(
        &format!("preview-{test}"),
        &[("app/a.md", text), ("app/b.rs", "fn b() {}\n")],
    );
    let session = Some(place.join("state/session.toml"));
    let paths = [place.join("app")];
    let mut windows = started(&place, session, &paths, Language::English);
    let mut driven = windows.pop().expect("a window");
    driven.open(&place, "app/a.md");
    driven.send(&Event::Tick);
    (place, driven)
}

impl Driven {
    fn mode(&self) -> Mode {
        self.workspace.mode_on(self.workspace.tabs.side())
    }

    /// The window without its status bar.
    fn above_status(&self) -> Viewport {
        self.workspace
            .islands(&self.window.unwrap_or_else(whole_window))
    }

    /// Where the text and the preview of the active tab lie.
    fn both(&self) -> (Rect, Option<Rect>) {
        let island = self.workspace.active_island(&self.above_status());
        let parts = self.workspace.parts_of(&island);
        (parts.text.0, parts.preview.map(|(area, _)| area))
    }

    fn picture(&mut self) -> Frame {
        let window = self.window.unwrap_or_else(whole_window);
        self.workspace.frame(&window)
    }

    /// What the preview of the active tab says, row by row.
    fn said(&mut self) -> Vec<String> {
        let area = self.both().1.expect("a preview");
        driven::read(&self.picture(), area)
    }

    fn scrolled(&self) -> f32 {
        self.workspace.tabs.active().expect("a tab").preview.scroll
    }

    /// The first line that shows of the text, and the part of it that is cut off.
    fn first_of_text(&self) -> (usize, f32) {
        let view = self.workspace.active_view().expect("a text");
        let (down, _) = view.scrolled().places();
        let Offset { whole, part } = Offset::to(down, usize::MAX);
        (whole, part)
    }

    /// The middle of the button for `mode`.
    fn mode_button(&self, mode: Mode) -> Option<(f32, f32)> {
        let island = self.workspace.active_island(&self.above_status());
        let buttons = self.workspace.preview_buttons(&island)?;
        let (_, area) = buttons.into_iter().find(|(own, _)| *own == mode)?;
        Some((
            island.left + area.x + area.width / 2.0,
            area.y + area.height / 2.0,
        ))
    }

    /// Where the link `number` of the active preview stands in the window.
    fn link(&self, number: usize) -> (f32, f32) {
        let area = self.both().1.expect("a preview");
        let preview = &self.workspace.tabs.active().expect("a tab").preview;
        let (_, laid) = preview.laid.as_ref().expect("a page");
        let own = laid.areas_of(number).next().expect("the link");
        (
            area.x + own.x + 3.0,
            area.y + own.y - preview.scroll + own.height / 2.0,
        )
    }

    /// Presses the main button at `(x, y)`; returns whether the window changed.
    fn presses(&mut self, (x, y): (f32, f32)) -> bool {
        let mouse = |action| Event::Mouse {
            action,
            x,
            y,
            modifiers: Modifiers::default(),
        };
        let changed = self.send(&mouse(driven::PRESS));
        self.send(&mouse(MouseAction::Release));
        changed
    }

    fn press_link(&mut self, number: usize) {
        let (x, y) = self.link(number);
        self.click(x, y);
    }
}

#[test]
fn three_buttons_show_the_text_its_preview_or_both() {
    let (place, mut driven) = opened("buttons", TEXT);
    assert_eq!(driven.mode(), Mode::Text);
    assert_eq!(driven.both().1, None);
    let whole = driven.both().0;
    for (mode, has_text) in [
        (Mode::Both, true),
        (Mode::Preview, false),
        (Mode::Text, true),
    ] {
        let (x, y) = driven.mode_button(mode).expect("a button");
        assert!(driven.presses((x, y)));
        assert_eq!(driven.mode(), mode);
        // The marked one is that of what shows.
        let palette = whole_window().palette();
        let frame = driven.picture();
        let icon = frame
            .icons
            .iter()
            .find(|own| own.color == palette.rail_mark);
        let icon = icon.expect("a marked button");
        assert!((icon.x + icon.size / 2.0 - x).abs() < 1.0);
        let rows = driven.rows_shown().join("\n");
        assert_eq!(rows.contains("*next*"), has_text, "{rows}");
        assert!(!driven.presses((x, y)));
    }
    // Side by side they share the room, with a line between them.
    driven.workspace.show_mode(Mode::Both, &window());
    let (text, preview) = driven.both();
    let preview = preview.expect("a preview");
    assert!((text.width - preview.width).abs() <= 2.0);
    assert!((preview.x - text.x - text.width - 1.0).abs() < 0.1);
    assert!((preview.x + preview.width - whole.x - whole.width).abs() < 0.1);
    // A file in another language has none of them, and a narrow window has the preview
    // below the text.
    driven.window = Some(Viewport {
        width: 700,
        ..whole_window()
    });
    let (text, preview) = driven.both();
    let preview = preview.expect("a preview");
    assert!(preview.y > text.y + text.height && (preview.x - text.x).abs() < 0.1);
    driven.open(&place, "app/b.rs");
    assert_eq!(
        (driven.mode_button(Mode::Both), driven.both().1),
        (None, None)
    );
    driven.run(Command::SwitchPreview);
    assert_eq!(driven.mode(), Mode::Text);
}

#[test]
fn the_key_goes_on_to_the_next_of_the_three() {
    let (_place, mut driven) = opened("key", TEXT);
    let can = |driven: &Driven| {
        let entries = driven.workspace.entries(&[Command::SwitchPreview]);
        format!("{entries:?}")
    };
    assert!(
        can(&driven).contains("is_on: false, can_run: true"),
        "{}",
        can(&driven)
    );
    for mode in [Mode::Both, Mode::Preview, Mode::Text, Mode::Both] {
        assert!(driven.run(Command::SwitchPreview));
        assert_eq!(driven.mode(), mode);
    }
    assert!(can(&driven).contains("is_on: true"), "{}", can(&driven));
    // A text that is no Markdown any more shows as such, and Markdown again as before.
    let view = |driven: &mut Driven, language| {
        let tab = driven.workspace.tabs.active().expect("a tab");
        tab.doc_mut().view.choose_language(language);
        driven.send(&Event::Tick);
    };
    view(&mut driven, crate::lang::Language::PlainText);
    assert_eq!((driven.mode(), driven.both().1), (Mode::Text, None));
    assert!(can(&driven).contains("can_run: false"), "{}", can(&driven));
    view(&mut driven, crate::lang::Language::Markdown);
    assert_eq!(driven.mode(), Mode::Both);
}

#[test]
fn the_preview_follows_every_key() {
    let (_place, mut driven) = opened("follows", "one\n");
    driven.run(Command::SwitchPreview);
    assert_eq!(driven.said(), ["one"]);
    driven.key(Key::End);
    for (typed, said) in [(" *t", "one *t"), ("wo", "one *two"), ("*", "one two")] {
        driven.typed(typed);
        assert_eq!(driven.said(), [said]);
    }
    driven.run(Command::Undo);
    assert_ne!(driven.said(), ["one two"]);
    // Every other look of the window counts as well.
    let before = driven.picture();
    driven.workspace.show_mode(Mode::Preview, &window());
    driven.window = Some(Viewport {
        width: 820,
        appearance: crate::theme::Appearance::Light,
        ..whole_window()
    });
    assert!(driven.send(&Event::Tick));
    assert_ne!(driven.picture(), before);
}

/// A text of `count` paragraphs, each with its number.
fn numbered(count: usize) -> String {
    let paragraph = |number| format!("Paragraph {number}.\n\n");
    (0..count).map(paragraph).collect()
}

#[test]
fn both_scroll_together() {
    let (_place, mut driven) = opened("scroll", &numbered(30));
    driven.run(Command::SwitchPreview);
    let (text, preview) = driven.both();
    let (over_text, over_page) = (
        (text.x + 50.0, 300.0),
        (preview.expect("a preview").x + 50.0, 300.0),
    );
    // Of the text and of the page the same line is at the top.
    let same = |driven: &mut Driven| {
        let (line, part) = driven.first_of_text();
        let preview = &driven.workspace.tabs.active().expect("a tab").preview;
        let (_, laid) = preview.laid.as_ref().expect("a page");
        let line = laid.line_at(preview.scroll)
            - f64::from(part)
            - f64::from(u16::try_from(line).expect("a line"));
        assert!(line.abs() < 0.1, "{line}");
    };
    // The cursor at the start would have the page stay with it.
    driven.click(text.x + 60.0, 500.0);
    driven.send(&turn(3.0, over_text.0, over_text.1));
    assert_eq!(driven.first_of_text().0, 3);
    same(&mut driven);
    assert!(driven.scrolled() > 40.0);
    driven.send(&turn(2.0, over_page.0, over_page.1));
    same(&mut driven);
    assert!(driven.first_of_text().0 > 5);
    // The page ends with its text, and back at the start both are.
    for _ in 0..30 {
        driven.send(&turn(9.0, over_page.0, over_page.1));
    }
    assert!(
        driven
            .said()
            .last()
            .expect("a row")
            .contains("Paragraph 29.")
    );
    assert!(!driven.send(&turn(9.0, over_page.0, over_page.1)));
    for _ in 0..30 {
        driven.send(&turn(-9.0, over_page.0, over_page.1));
    }
    assert_eq!((driven.first_of_text(), driven.scrolled()), ((0, 0.0), 0.0));
}

/// A paragraph on one line, which the text wraps, scrolls row by row on both sides.
#[test]
fn a_long_line_scrolls_along_as_well() {
    let text = format!("{}\n\nend\n", "word ".repeat(1500));
    let (_place, mut driven) = opened("long-line", &text);
    driven.run(Command::SwitchPreview);
    let (own, preview) = driven.both();
    let (over_text, over_page) = (own.x + 50.0, preview.expect("a preview").x + 50.0);
    let row = |driven: &Driven| {
        let view = driven.workspace.active_view().expect("a text");
        (view.scrolled().first_line(), view.scrolled().first_row())
    };
    // The cursor goes to where nobody looks.
    driven.key(Key::End);
    driven.run(Command::ScrollToEnd);
    driven.run(Command::ScrollToStart);
    assert_eq!((row(&driven), driven.scrolled()), ((0, 0), 0.0));
    driven.send(&turn(40.0, over_text, 300.0));
    let (line, byte) = row(&driven);
    assert!(line == 0 && byte > 1000, "{byte}");
    let laid = |driven: &Driven, line: f64| {
        let preview = &driven.workspace.tabs.active().expect("a tab").preview;
        preview.laid.as_ref().expect("a page").1.height_of(line)
    };
    let part = f64::from(u32::try_from(byte).expect("a byte")) / 7500.0;
    assert!((driven.scrolled() - laid(&driven, part)).abs() < 1.0);
    let before = driven.scrolled();
    driven.send(&turn(10.0, over_page, 300.0));
    assert!(driven.scrolled() > before + 100.0);
    let (line, further) = row(&driven);
    assert!(line == 0 && further > byte + 300, "{byte} and {further}");
}

#[test]
fn what_is_written_stays_in_sight() {
    // The page is much higher than the text, because of the headings.
    let text = "# A large heading\n".repeat(60);
    let (_place, mut driven) = opened("sight", &text);
    driven.run(Command::SwitchPreview);
    driven.click(driven.both().0.x + 60.0, 640.0);
    assert_eq!(driven.first_of_text().0, 0);
    driven.key(Key::End);
    driven.typed(" here");
    let said = driven.said();
    assert!(said.iter().any(|row| row.ends_with("here")), "{said:?}");
    assert_eq!(driven.first_of_text().0, 0);
}

#[test]
fn the_buttons_and_the_bars_are_those_of_what_shows() {
    let (place, mut driven) = opened("bars", &numbered(60));
    for number in 0..12 {
        let name = format!("app/a file with a long name {number}.md");
        place.write(&name, numbered(60));
        driven.open(&place, &name);
    }
    driven.workspace.show_mode(Mode::Both, &window());
    // The tabs end before the buttons, however many there are.
    let frame = driven.picture();
    let bar = Workspace::bar_height(&driven.above_status());
    let clips = frame.layers.iter().filter_map(|layer| layer.clip);
    let tabs = { clips }.find(|clip| (clip.height - bar).abs() < 0.1 && clip.width > 100.0);
    let tabs = tabs.expect("the tabs");
    let (first, _) = driven.mode_button(Mode::Text).expect("a button");
    assert!(tabs.x + tabs.width < first - 10.0, "{tabs:?} {first}");
    // Both parts have a bar when they are scrolled, and the page alone has one.
    let thumbs = |driven: &mut Driven| {
        let palette = whole_window().palette();
        let quads = driven.picture().overlay.quads.into_iter();
        quads.filter(|quad| quad.color == palette.thumb).count()
    };
    assert_eq!(thumbs(&mut driven), 0);
    let (text, preview) = driven.both();
    driven.send(&turn(9.0, text.x + 50.0, 300.0));
    assert_eq!(thumbs(&mut driven), 2);
    driven.workspace.show_mode(Mode::Preview, &window());
    assert_eq!(thumbs(&mut driven), 1);
    // Its thumb takes the page along.
    driven.workspace.show_mode(Mode::Both, &window());
    driven.send(&Event::Tick);
    let area = preview.expect("a preview");
    let (x, y) = (area.x + area.width - 5.0, area.y + area.height - 10.0);
    assert!(driven.presses((x, y)));
    assert!(driven.scrolled() > 800.0 && driven.first_of_text().0 > 60);
}

#[test]
fn a_preview_alone_has_the_keys_and_its_text_is_safe() {
    let (_place, mut driven) = opened("alone", &numbered(60));
    let before = driven.whole_text();
    driven.workspace.show_mode(Mode::Preview, &window());
    driven.send(&Event::Tick);
    let line = Fonts::of(&window()).px(LINE);
    let place = |driven: &Driven| (driven.scrolled() / line).round();
    assert!(driven.key(Key::Down));
    assert_eq!(place(&driven), 2.0, "{}", driven.scrolled());
    driven.key(Key::Up);
    assert!(!driven.key(Key::Up));
    driven.key(Key::PageDown);
    let page = place(&driven);
    assert!(page > 20.0);
    driven.typed(" ");
    assert!(place(&driven) > 1.5 * page);
    driven.key(Key::End);
    assert!(
        driven
            .said()
            .last()
            .expect("a row")
            .contains("Paragraph 59.")
    );
    driven.key(Key::Home);
    assert_eq!(place(&driven), 0.0);
    // Nothing that is for a text reaches it.
    driven.typed("abc");
    for command in [
        Command::Paste,
        Command::Cut,
        Command::DeleteLine,
        Command::Undo,
        Command::SelectAll,
    ] {
        driven.run(command);
    }
    for key in [Key::Enter, Key::Backspace, Key::Delete, Key::Left] {
        driven.key(key);
    }
    assert_eq!(driven.whole_text(), before);
    assert_eq!(driven.mode(), Mode::Preview);
    assert_eq!(driven.picture().active_caret(), None);
    // Back at the text the line at the top of the page is at its top.
    driven.key(Key::PageDown);
    let said = driven.said();
    driven.run(Command::SwitchPreview);
    let number = said
        .iter()
        .find_map(|row| row.strip_prefix("Paragraph ")?.strip_suffix('.'));
    let number: usize = number.expect("a number").parse().expect("a number");
    assert!(
        driven.first_of_text().0.abs_diff(2 * number) <= 2,
        "{} {number}",
        driven.first_of_text().0
    );
}

#[test]
fn who_goes_to_a_place_in_the_text_sees_it() {
    let (place, mut driven) = opened("goes", &numbered(60));
    let alone = |driven: &mut Driven| {
        driven.workspace.show_mode(Mode::Preview, &window());
        driven.send(&Event::Tick);
        assert_eq!(driven.mode(), Mode::Preview);
    };
    alone(&mut driven);
    driven.run(Command::GoToLine);
    assert_eq!(driven.mode(), Mode::Preview);
    driven.typed("41");
    driven.key(Key::Enter);
    assert_eq!(driven.mode(), Mode::Both);
    let said = driven.said();
    assert!(said.iter().any(|row| row == "Paragraph 20."), "{said:?}");
    // The search is one of the text as well.
    alone(&mut driven);
    driven.run(Command::Find);
    assert_eq!(driven.mode(), Mode::Both);
    driven.typed("graph 50");
    assert_eq!(driven.selected().1, "graph 50");
    // The preview alone has no search.
    alone(&mut driven);
    assert!(driven.workspace.tabs.active().expect("a tab").bar.is_none());
    // What another program writes moves no cursor.
    place.write("app/a.md", "new\n\nParagraph 50.\n");
    driven.send(&Event::FilesChanged);
    let is_held = |driven: &Driven| driven.workspace.tabs[0].doc().renewal.is_some();
    if is_held(&driven) {
        driven.is_renewed();
    }
    assert_eq!(
        (driven.mode(), driven.said()),
        (
            Mode::Preview,
            vec!["new".to_owned(), "Paragraph 50.".to_owned()]
        )
    );
}

/// The text gets a part of the island when somebody goes to a place in it, and the
/// place shows in that part.
#[test]
fn a_place_shows_where_the_text_is_lower_than_the_page() {
    let (_place, mut driven) = opened("lower", &numbered(200));
    driven.window = Some(Viewport {
        width: 700,
        ..whole_window()
    });
    driven
        .workspace
        .show_mode(Mode::Preview, &driven.above_status());
    driven.send(&Event::Tick);
    let rows = driven.both().0.height / whole_window().text.line_height;
    // A line that had room in the whole island, and has none in half of it.
    let line = (rows * 0.8) as usize;
    driven.run(Command::GoToLine);
    driven.typed(&line.to_string());
    driven.key(Key::Enter);
    assert_eq!(driven.mode(), Mode::Both);
    let island = driven.workspace.active_island(&driven.above_status());
    let (_, own) = driven.workspace.parts_of(&island).text;
    let view = driven.workspace.active_view().expect("a text");
    assert!(view.shows_cursor(&own), "{line} of {rows}");
    drop(view);
    // For a search the text goes to where the page stands.
    driven
        .workspace
        .show_mode(Mode::Preview, &driven.above_status());
    driven.key(Key::Home);
    driven.send(&Event::Tick);
    driven.key(Key::PageDown);
    driven.key(Key::PageDown);
    let said = driven.said()[1].clone();
    driven.run(Command::Find);
    assert_eq!(driven.mode(), Mode::Both);
    assert!(
        driven.said()[..4].contains(&said),
        "{said}: {:?}",
        driven.said()
    );
}

#[test]
fn a_double_click_follows_one_link() {
    let (_place, mut driven) = opened("double", TEXT);
    driven.workspace.show_mode(Mode::Preview, &window());
    driven.send(&Event::Tick);
    let (x, y) = driven.link(1);
    for clicks in 1..=3 {
        for action in [MouseAction::Press { clicks }, MouseAction::Release] {
            driven.send(&Event::Mouse {
                action,
                x,
                y,
                modifiers: Modifiers::default(),
            });
        }
    }
    assert_eq!(driven.platform.addresses.len(), 1);
}

/// What a link names in another file is at the top of its page and of its text, and it
/// stays there.
#[test]
fn a_link_into_a_file_takes_its_text_along() {
    let (place, mut driven) = opened("into", "[a](b.md#second) [c](b.md#start) [d](b.md#top)\n");
    let text = format!(
        "# First\n\n{}## Second\n\n{}<a id=\"start\"></a>\n\n{}",
        numbered(40),
        numbered(40),
        numbered(40)
    );
    place.write("app/b.md", &text);
    driven.run(Command::SwitchPreview);
    let line_of = |own: &str| text.lines().position(|line| line == own).expect("a line");
    for (link, line) in [
        (0, line_of("## Second")),
        (1, line_of("<a id=\"start\"></a>")),
        (2, 0),
    ] {
        driven.press_link(link);
        if driven.is_reading() {
            driven.arrives();
        }
        assert_eq!(driven.mode(), Mode::Both);
        // Neither a key without an effect nor the pointer moves it away.
        for event in [Event::Tick, Event::Pointer(Some((900.0, 300.0)))] {
            driven.send(&event);
            assert!(driven.first_of_text().0.abs_diff(line) <= 1, "{link}");
        }
        let view = driven.workspace.active_view().expect("a text");
        assert_eq!(view.cursor, 0);
        drop(view);
        driven.run(Command::Back);
        assert_eq!(driven.row()[0], "[a.md]");
    }
}

#[test]
fn links_lead_to_the_top_and_to_tags() {
    let text = format!(
        "[a](#Start) [b](#) [c](#top) [d](#none)\n\n{}<a name=\"Start\"></a>\n\n{}",
        numbered(40),
        numbered(40)
    );
    let (_place, mut driven) = opened("names", &text);
    driven.workspace.show_mode(Mode::Preview, &window());
    driven.send(&Event::Tick);
    for link in 1..=2 {
        driven.press_link(0);
        assert_eq!(driven.said()[0], "Paragraph 0.");
        let down = driven.scrolled();
        assert!(down > 1000.0);
        driven
            .workspace
            .tabs
            .active_mut()
            .expect("a tab")
            .preview
            .chosen = Some(link);
        assert!(driven.key(Key::Enter));
        assert!(driven.scrolled() < 1.0);
    }
    driven.press_link(3);
    assert!(driven.scrolled() < 1.0);
}

/// Fingers on a touchpad turn by parts of a pixel.
#[test]
fn parts_of_a_pixel_add_up() {
    let (_place, mut driven) = opened("fingers", &numbered(60));
    driven.workspace.show_mode(Mode::Preview, &window());
    driven.send(&Event::Tick);
    let page = driven.both().1.expect("a preview");
    let turned = |by: f32| Event::Scroll {
        wheel: Wheel {
            down: by,
            right: 0.0,
            unit: WheelUnit::Pixels,
        },
        x: page.x + 50.0,
        y: 300.0,
    };
    for _ in 0..40 {
        driven.send(&turned(0.25));
    }
    assert!(
        (driven.scrolled() - 10.0).abs() < 1.1,
        "{}",
        driven.scrolled()
    );
    for _ in 0..80 {
        driven.send(&turned(-0.25));
    }
    assert!(driven.scrolled() < 0.1);
    // What goes beyond an end is not counted.
    for _ in 0..5 {
        driven.send(&turned(-0.6));
    }
    driven.send(&turned(1.0));
    assert!(
        (driven.scrolled() - 1.0).abs() < 0.1,
        "{}",
        driven.scrolled()
    );
    driven.key(Key::End);
    let last = driven.scrolled();
    driven.send(&turned(5000.0));
    driven.send(&turned(-1.0));
    assert!((last - driven.scrolled() - 1.0).abs() < 0.1);
}

/// A text that is none in Markdown any more holds no page, and the session keeps where
/// the text stands.
#[test]
fn another_language_lets_the_page_go() {
    let (_place, mut driven) = opened("language", &numbered(60));
    driven.workspace.show_mode(Mode::Preview, &window());
    driven.send(&Event::Tick);
    driven.key(Key::PageDown);
    driven.key(Key::PageDown);
    let plain = crate::lang::Language::PlainText;
    driven.workspace.set_language(plain, &window());
    driven.send(&Event::Tick);
    assert_eq!(driven.mode(), Mode::Text);
    let tab = driven.workspace.tabs.active().expect("a tab");
    assert!(!tab.preview.holds());
    let view = driven.workspace.active_view().expect("a text");
    assert_eq!(tab.place().first_line, view.first_line());
}

/// A text without a file is in no folder, whatever folder the program was started in.
#[test]
fn a_text_without_a_file_has_no_pictures_and_no_files() {
    let mut driven = Driven::default();
    driven.run(Command::NewFile);
    driven.typed("[a](Cargo.toml) ![b](Cargo.toml)");
    let markdown = crate::lang::Language::Markdown;
    driven.workspace.set_language(markdown, &window());
    driven.platform.decoder = Some(decode);
    driven.workspace.show_mode(Mode::Preview, &window());
    driven.send(&Event::Tick);
    assert_eq!(driven.said(), ["a b"]);
    driven.press_link(0);
    let errors = driven.errors();
    assert!(
        errors.len() == 1 && errors[0].ends_with("Cargo.toml"),
        "{errors:?}"
    );
}

#[test]
fn links_lead_to_headings_files_and_the_browser() {
    let (place, mut driven) = opened("links", &format!("{TEXT}\n{}", numbered(60)));
    place.write(
        "app/docs/more.md",
        format!("# First\n\n{}## Second\n\n{}", numbered(40), numbered(40)),
    );
    driven.workspace.show_mode(Mode::Preview, &window());
    driven.send(&Event::Tick);
    // The pointer over one is a hand, and the link is underlined.
    let (x, y) = driven.link(2);
    let quads = |driven: &mut Driven| {
        let frame = driven.picture();
        frame
            .layers
            .iter()
            .map(|layer| layer.quads.len())
            .sum::<usize>()
    };
    let before = quads(&mut driven);
    assert!(driven.send(&Event::Pointer(Some((x, y)))));
    assert_eq!(
        driven.workspace.pointer_shape(x, y, &whole_window()),
        PointerShape::Link
    );
    assert_eq!(
        driven.workspace.pointer_shape(x, y + 60.0, &whole_window()),
        PointerShape::Arrow
    );
    assert_eq!(quads(&mut driven), before + 1);
    // To a heading of the page.
    driven.press_link(2);
    assert!(driven.scrolled() > 50.0);
    assert_eq!(driven.said()[0], "Below");
    driven.key(Key::Home);
    // To the web, with the signs that no address has as numbers.
    driven.press_link(1);
    assert_eq!(driven.platform.addresses, ["https://a.ch/b%20c?d"]);
    // To a file, which shows as this one does, at the heading.
    driven.press_link(0);
    if driven.is_reading() {
        driven.arrives();
    }
    assert_eq!(
        (driven.row(), driven.mode()),
        (
            vec!["a.md".to_owned(), "[more.md]".to_owned()],
            Mode::Preview
        )
    );
    assert_eq!(driven.said()[0], "Second");
    // The way back is that of every jump.
    driven.run(Command::Back);
    assert_eq!(
        (driven.row()[0].as_str(), driven.mode()),
        ("[a.md]", Mode::Preview)
    );
}

#[test]
fn a_link_starts_nothing_but_what_it_may() {
    let text = "[a](javascript:alert) [b](file:///c) [c](none.md) [d](../..) [e](mailto:a@example.org) \
                [f](\\\\\\\\server\\\\share) [g](//a.ch) [h](.) [i](#nothing)\n";
    let (place, mut driven) = opened("refused", text);
    driven.workspace.show_mode(Mode::Preview, &window());
    driven.send(&Event::Tick);
    for number in 0..9 {
        driven.press_link(number);
    }
    assert_eq!(
        driven.platform.addresses,
        ["mailto:a@example.org", "https://a.ch"]
    );
    let errors = driven.errors();
    assert_eq!(errors.len(), 4, "{errors:?}");
    assert!(errors[0].ends_with("javascript:alert") && errors[1].ends_with("file:///c"));
    assert!(errors[2].ends_with("none.md"));
    let above = place.0.parent().expect("a folder").to_path_buf();
    assert_eq!(driven.platform.folders, [above, place.join("app")]);
    assert_eq!(driven.row(), ["[a.md]"]);
}

/// A link of the disk can stand on the way to what a link of the text names.
#[test]
#[cfg(windows)]
fn a_link_leads_to_no_other_computer_without_a_question() {
    let text = "[a](far.md) [b](folder/x.md) [c](none.md)\n";
    let (place, mut driven) = opened("away", text);
    place.write("home/x.md", "# Far\n");
    if !(place.link_away("app/far.md", "home/x.md") && place.link_away("app/folder", "home")) {
        return;
    }
    // Whoever looked first whether it is there would have asked the other computer.
    place.link_file(
        "app/none.md",
        std::path::Path::new("\\\\localhost\\bracefly-none\\x.md"),
    );
    driven.workspace.show_mode(Mode::Preview, &window());
    driven.send(&Event::Tick);
    driven.platform.cancels = true;
    for number in 0..3 {
        driven.press_link(number);
        let (question, _) = driven.platform.questions.pop().expect("a question");
        assert!(question.starts_with("Follow the link "), "{question}");
        assert_eq!(driven.row(), ["[a.md]"]);
    }
    assert_eq!(driven.errors(), [""; 0]);
    driven.platform.cancels = false;
    driven.press_link(1);
    assert_eq!(driven.row(), ["a.md", "[x.md]"]);
}

#[test]
fn the_keys_go_from_link_to_link() {
    let (_place, mut driven) = opened("tab", &format!("{TEXT}\n{}[last](#tides)\n", numbered(60)));
    driven.workspace.show_mode(Mode::Preview, &window());
    driven.send(&Event::Tick);
    let chosen = |driven: &Driven| {
        driven
            .workspace
            .tabs
            .active()
            .expect("a tab")
            .preview
            .chosen
    };
    assert!(!driven.key(Key::Enter));
    for expected in [0, 1, 2] {
        assert!(driven.key(Key::Tab));
        assert_eq!(chosen(&driven), Some(expected));
    }
    let shift = |driven: &mut Driven| driven.run(Command::UnindentLines);
    shift(&mut driven);
    driven.key(Key::Enter);
    assert_eq!(driven.platform.addresses.len(), 1);
    // The last one comes into sight, and leads back to the start.
    driven.key(Key::Tab);
    driven.key(Key::Tab);
    assert_eq!(chosen(&driven), Some(3));
    assert!(driven.scrolled() > 1000.0);
    driven.key(Key::Enter);
    assert!(driven.scrolled() < 40.0);
    driven.key(Key::Tab);
    assert_eq!(chosen(&driven), Some(0));
    shift(&mut driven);
    assert_eq!(chosen(&driven), Some(3));
    assert!(driven.key(Key::Escape));
    assert_eq!(chosen(&driven), None);
    // Backwards it begins with the last one in sight.
    driven.key(Key::Home);
    shift(&mut driven);
    assert_eq!(chosen(&driven), Some(2));
    driven.key(Key::Escape);
    // A picture can be a link as well.
    let sizes = Sizes::from([("b".into(), Some((40, 40)))]);
    let own = sized("[![a](b)](c)\n\n[d](e)\n", 700.0, &sizes);
    assert_eq!(own.link_beside(0.0, true), Some(0));
    assert_eq!(own.link_beside(own.height, false), Some(1));
    assert_eq!(own.link_beside(own.lines[0].top - 1.0, false), Some(0));
    assert_eq!(own.link_beside(own.height, true), None);
    // From the middle of the page the next one is the one below.
    driven.key(Key::Home);
    driven.key(Key::PageDown);
    driven.key(Key::Tab);
    assert_eq!(chosen(&driven), Some(3));
}

/// Pixels of one colour for a picture of any kind.
#[expect(clippy::unnecessary_wraps, reason = "as the one of a system answers")]
fn decode(_: &[u8], _: Format, _: (u32, u32), (width, height): (u32, u32)) -> Option<Vec<u8>> {
    Some(vec![7; 4 * width as usize * height as usize])
}

#[test]
fn pictures_of_the_folder_show_and_no_others() {
    let text = "![one](p/a.gif)\n\n![web](https://a.ch/b.gif) ![out](../c.gif)\n";
    let (place, mut driven) = opened("pictures", text);
    std::fs::create_dir_all(place.join("app/p")).expect("a folder");
    let gif = |width: u8, height: u8| [&b"GIF89a"[..], &[width, 0, height, 0]].concat();
    std::fs::write(place.join("app/p/a.gif"), gif(140, 70)).expect("a picture");
    std::fs::write(place.join("c.gif"), gif(140, 70)).expect("a picture");
    driven.platform.decoder = Some(decode);
    driven.workspace.show_mode(Mode::Preview, &window());
    driven.send(&Event::Tick);
    let prints = |driven: &mut Driven| {
        let frame = driven.picture();
        let prints = frame.layers.into_iter().flat_map(|layer| layer.prints);
        prints
            .map(|print| (print.bitmap.width, print.bitmap.height))
            .collect::<Vec<_>>()
    };
    assert_eq!(prints(&mut driven), [(130, 65)]);
    // The others have their names in their places.
    let said = driven.said();
    assert_eq!(said, ["web out"]);
    // The light changes nothing for a picture that has no other one.
    driven.window = Some(Viewport {
        appearance: crate::theme::Appearance::Light,
        ..whole_window()
    });
    let revision = |driven: &Driven| {
        let preview = &driven.workspace.tabs.active().expect("a tab").preview;
        preview.laid.as_ref().expect("a page").0.is_dark
    };
    let was_dark = revision(&driven);
    driven.send(&Event::Tick);
    assert_ne!(revision(&driven), was_dark);
    assert_eq!(prints(&mut driven), [(130, 65)]);
    // Another picture in the file shows as soon as the folder tells of a change, also
    // when it is as large.
    let number = |driven: &mut Driven| {
        let frame = driven.picture();
        let mut prints = frame.layers.into_iter().flat_map(|layer| layer.prints);
        prints.next().expect("a picture").bitmap.number
    };
    let before = number(&mut driven);
    driven.send(&Event::FilesChanged);
    assert_eq!(number(&mut driven), before);
    std::fs::write(place.join("app/p/a.gif"), [gif(140, 70), vec![0]].concat()).expect("a picture");
    driven.send(&Event::FilesChanged);
    assert_ne!(number(&mut driven), before);
    std::fs::write(place.join("app/p/a.gif"), gif(28, 14)).expect("a picture");
    driven.send(&Event::FilesChanged);
    assert_eq!(prints(&mut driven), [(26, 13)]);
    std::fs::remove_file(place.join("app/p/a.gif")).expect("removed");
    driven.send(&Event::FilesChanged);
    assert_eq!(prints(&mut driven), []);
    assert_eq!(driven.said(), ["one", "web out"]);
}

#[test]
fn only_pictures_near_what_is_in_sight_are_decoded() {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let decode = |bytes: &[u8], format: Format, raw: (u32, u32), size: (u32, u32)| {
        COUNT.fetch_add(1, Ordering::Relaxed);
        decode(bytes, format, raw, size)
    };
    let text = format!("![](a.gif)\n\n{}![](b.gif)\n", numbered(100));
    let (place, mut driven) = opened("near", &text);
    for (name, width) in [("a", 20), ("b", 30)] {
        let bytes = [&b"GIF89a"[..], &[width, 0, 10, 0]].concat();
        std::fs::write(place.join(format!("app/{name}.gif")), bytes).expect("a picture");
    }
    driven.platform.decoder = Some(decode);
    driven.workspace.show_mode(Mode::Preview, &window());
    driven.send(&Event::Tick);
    assert_eq!(COUNT.load(Ordering::Relaxed), 1);
    driven.key(Key::End);
    assert_eq!(COUNT.load(Ordering::Relaxed), 2);
    // Back at the start the first one is there still.
    driven.key(Key::Home);
    assert_eq!(COUNT.load(Ordering::Relaxed), 2);
    // Of large ones only those near stay.
    let large = [&b"GIF89a"[..], &[200, 0, 100, 0]].concat();
    for name in ["a", "b"] {
        std::fs::write(place.join(format!("app/{name}.gif")), &large).expect("a picture");
    }
    driven.send(&Event::FilesChanged);
    let count = |driven: &Driven| {
        let shelf = &driven
            .workspace
            .tabs
            .active()
            .expect("a tab")
            .preview
            .pictures;
        shelf.count()
    };
    assert_eq!((COUNT.load(Ordering::Relaxed), count(&driven)), (3, 1));
    driven.key(Key::End);
    assert_eq!((COUNT.load(Ordering::Relaxed), count(&driven)), (4, 1));
    driven.key(Key::Home);
    assert_eq!((COUNT.load(Ordering::Relaxed), count(&driven)), (5, 1));
}

/// Pixels that are on their way when the file becomes another one are those of before.
#[test]
fn pixels_of_a_file_that_changed_meanwhile_do_not_show() {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    const GIF: [u8; 10] = *b"GIF89a\x64\0\x32\0";
    let (place, mut driven) = opened("meanwhile", "<img src=a.gif width=10%>\n");
    let file = FILE.get_or_init(|| place.join("app/a.gif"));
    std::fs::write(file, GIF).expect("a picture");
    // The pixels say how long the file was, and before they are there it is another one.
    driven.platform.decoder = Some(|bytes, _, _, (width, height)| {
        let file = FILE.get().expect("the file");
        std::fs::write(file, [&GIF[..], &[0; 5]].concat()).expect("a picture");
        let own = u8::try_from(bytes.len()).expect("a short file");
        Some(vec![own; 4 * width as usize * height as usize])
    });
    driven.platform.held = Some(Vec::new());
    driven.workspace.show_mode(Mode::Preview, &window());
    driven.send(&Event::Tick);
    let run = |driven: &mut Driven| {
        let tasks = driven.platform.held.replace(Vec::new()).expect("the tasks");
        let count = tasks.len();
        // All of them are done before the window hears of the first one.
        let events: Vec<Event> = tasks.into_iter().filter_map(|task| task()).collect();
        for event in events {
            driven.send(&event);
        }
        count
    };
    assert_eq!(run(&mut driven), 1);
    // Now the pixels are to be read, and before that the folder tells of a change.
    driven.send(&Event::FilesChanged);
    assert_eq!(run(&mut driven), 2);
    while run(&mut driven) > 0 {}
    let frame = driven.picture();
    let mut prints = frame.layers.iter().flat_map(|layer| &layer.prints);
    assert_eq!(prints.next().expect("a picture").bitmap.data[0], 15);
    // In a page of another width nothing of the one before stays.
    driven.window = Some(Viewport {
        width: 700,
        ..whole_window()
    });
    driven.send(&Event::Tick);
    while run(&mut driven) > 0 {}
    let shelf = &driven
        .workspace
        .tabs
        .active()
        .expect("a tab")
        .preview
        .pictures;
    assert_eq!(shelf.count(), 1);
}

/// The server behind a link would learn that somebody reads the text, so nothing is
/// asked behind one, not even when a file was last written.
#[test]
fn nothing_is_asked_behind_a_link() {
    let (place, mut driven) = opened("behind", "![a](there/a.gif)\n");
    let bytes = [&b"GIF89a"[..], &[20, 0, 10, 0]].concat();
    place.write("other/keep", "");
    std::fs::write(place.join("other/a.gif"), bytes).expect("a picture");
    place.link("app/there", &place.join("other"));
    driven.platform.decoder = Some(decode);
    driven.workspace.show_mode(Mode::Preview, &window());
    driven.send(&Event::Tick);
    assert_eq!(driven.said(), ["a"]);
    let shelf = &driven
        .workspace
        .tabs
        .active()
        .expect("a tab")
        .preview
        .pictures;
    assert_eq!(shelf.stamp("there/a.gif"), Some(None));
}

#[test]
fn the_same_name_is_another_picture_in_another_folder() {
    let base = |name: &str| (PathBuf::from(name), PathBuf::from(name));
    let mut shelf = Shelf::default();
    assert!(shelf.take(&base("one")));
    shelf.sizes.insert("a.png".into(), Some((1, 1)));
    let revision = shelf.revision;
    assert!(!shelf.take(&base("one")));
    assert_eq!((shelf.sizes.len(), shelf.revision), (1, revision));
    assert!(shelf.take(&base("two")));
    assert!(shelf.sizes.is_empty() && shelf.revision > revision);
}

#[test]
fn a_long_text_is_laid_out_on_a_thread() {
    let text = numbered(SHORT / 10);
    let (_place, mut driven) = opened("thread", &text);
    driven.platform.held = Some(Vec::new());
    driven.run(Command::SwitchPreview);
    assert_eq!(driven.said(), [""; 0]);
    // What is typed meanwhile comes with the next one, and one at a time is made.
    driven.typed("new ");
    assert_eq!(driven.platform.held.as_ref().map(Vec::len), Some(1));
    let run = |driven: &mut Driven| {
        let tasks = driven.platform.held.replace(Vec::new()).expect("the tasks");
        for task in tasks {
            let event = task().expect("an event");
            assert!(driven.send(&event));
        }
    };
    run(&mut driven);
    assert_eq!(driven.said()[0], "Paragraph 0.");
    run(&mut driven);
    assert_eq!(driven.said()[0], "new Paragraph 0.");
    assert_eq!(driven.platform.held.as_ref().map(Vec::len), Some(0));
}

#[test]
fn a_page_of_a_long_text_takes_another_width_without_waiting() {
    let more = "and some words that go on in the next row of a page with less room ";
    let text = numbered(SHORT / 40).replace(".\n", &format!(". {}\n", more.repeat(2)));
    assert!(text.len() > 2 * SHORT);
    let (_place, mut driven) = opened("resized", &text);
    driven.workspace.show_mode(Mode::Preview, &window());
    driven.send(&Event::Tick);
    assert!(driven.said()[0].starts_with("Paragraph 0."));
    // The system draws the window anew without a word, and at the latest the pointer
    // tells of it.
    let narrow = Viewport {
        width: 700,
        ..whole_window()
    };
    let width = |driven: &Driven| {
        let preview = &driven.workspace.tabs.active().expect("a tab").preview;
        preview.laid.as_ref().expect("a page").0.width
    };
    let before = width(&driven);
    driven.key(Key::PageDown);
    let number = |driven: &mut Driven| -> usize {
        let said = driven.said();
        let row = said.iter().find_map(|row| row.strip_prefix("Paragraph "));
        let row = row.and_then(|row| row.split('.').next()).expect("a number");
        row.parse().expect("a number")
    };
    let said = number(&mut driven);
    driven.window = Some(narrow);
    assert!(driven.workspace.has_stale_preview(&driven.above_status()));
    driven.picture();
    assert!(width(&driven) < before - 200.0);
    // The same line is at the top.
    assert!(
        said > 5 && number(&mut driven).abs_diff(said) <= 1,
        "{said}"
    );
    assert!(!driven.workspace.has_stale_preview(&driven.above_status()));
    driven.window = None;
    driven.send(&Event::Pointer(Some((10.0, 300.0))));
    assert!((width(&driven) - before).abs() < 0.1);
}

/// Where the text stands can be told and taken as exactly as a row can be cut, also in a
/// line of many rows.
#[test]
fn a_text_stands_where_it_was_put() {
    let text = format!("a\n\n{}\n\n{}", "word ".repeat(400), numbered(60));
    let (_place, driven) = opened("put", &text);
    let tab = driven.workspace.tabs.active().expect("a tab");
    let mut doc = tab.doc.borrow_mut();
    let view = doc.view_of(tab.id);
    let window = window();
    for place in [0.0, 0.5, 1.25, 2.0, 2.003, 2.31, 2.75, 3.5, 7.0, 12.75] {
        view.stand_at_place(place, &window);
        let own = view.place_at_top(&window);
        assert!((own - place).abs() < 0.02, "{place}: {own}");
    }
}

#[test]
fn the_session_keeps_what_shows_and_where() {
    let (place, mut driven) = opened("session", &numbered(60));
    driven.workspace.show_mode(Mode::Preview, &window());
    driven.send(&Event::Tick);
    for _ in 0..3 {
        driven.key(Key::PageDown);
    }
    let said = driven.said();
    driven.run(Command::Quit);
    let session = Some(place.join("state/session.toml"));
    let mut windows = started(&place, session, &[], Language::English);
    let mut again = windows.pop().expect("a window");
    if again.is_reading() {
        again.arrives();
    }
    again.send(&Event::Tick);
    assert_eq!(again.mode(), Mode::Preview);
    // The same paragraph is at the top, or the one before it.
    let number = |rows: &[String]| -> usize {
        let row = rows
            .iter()
            .find_map(|row| row.strip_prefix("Paragraph ")?.strip_suffix('.'));
        row.expect("a number").parse().expect("a number")
    };
    assert!(number(&said).abs_diff(number(&again.said())) <= 1);
}

#[test]
fn each_side_has_its_own_and_a_text_alone_holds_none() {
    let (_place, mut driven) = opened("sides", TEXT);
    driven.run(Command::SwitchPreview);
    driven.run(Command::OpenBeside);
    assert_eq!(driven.mode(), Mode::Both);
    driven.workspace.show_mode(Mode::Preview, &window());
    driven.send(&Event::Tick);
    let modes: Vec<Mode> = driven
        .workspace
        .tabs
        .iter()
        .map(|tab| tab.preview.mode)
        .collect();
    assert_eq!(modes, [Mode::Both, Mode::Preview]);
    // A press on the page gives its side the keys.
    driven.run(Command::OtherSide);
    assert!(driven.workspace.keys == Keys::Text && driven.mode() == Mode::Both);
    driven.typed("Typed ");
    let row = driven.rows_shown().join("\n");
    assert!(
        row.contains("Typed Tides") || row.contains("Typed # Tides"),
        "{row}"
    );
    driven.workspace.show_mode(Mode::Text, &window());
    driven.send(&Event::Tick);
    let holds: Vec<bool> = driven
        .workspace
        .tabs
        .iter()
        .map(|tab| tab.preview.holds())
        .collect();
    assert_eq!(holds, [false, true]);
}

/// Two versions, the newer one with three subjects.
const NEW: &str = "# New\n\n## 2.0\n\nTwo.\n\n### Terminal\n\none\n\n### Git\n\none two three four \
                   five six seven eight nine ten eleven twelve\n\n### Editing\n\none\n\n## 1.0\n\n\
                   One.\n\n### Find and replace\n\n- one\n- two\n";

/// What is new, laid out in a page `width` pixels wide.
fn news(text: &str, width: f32) -> Laid {
    let (fonts, look) = (Fonts::of(&window()), (Language::English, false));
    Laid::of_news(&read(text), fonts, width, &Sizes::new(), look)
}

/// Where the cards of `laid` lie, each with its name.
fn cards(laid: &Laid) -> Vec<(&str, [f32; 4])> {
    let place = |area: Rect| [area.x, area.y, area.width, area.height].map(f32::round);
    let cards = laid.cards.iter();
    cards.map(|card| (&*card.name, place(card.area))).collect()
}

#[test]
fn each_subject_that_is_new_has_a_card() {
    let own = news(NEW, 700.0);
    let found = cards(&own);
    let names: Vec<_> = found.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ["Terminal", "Git", "Editing", "Find and replace"]);
    // Two of them stand beside each other and are equally high, and one that is left over
    // is as wide as both, as is that of another version.
    let [terminal, git, editing, find] = [0, 1, 2, 3].map(|index| found[index].1);
    assert_eq!(
        (terminal[1], terminal[2..].to_vec()),
        (git[1], git[2..].to_vec())
    );
    let between = git[0] - terminal[0] - terminal[2];
    assert!((13.0..=14.0).contains(&between), "{between}");
    assert_eq!(editing[0], terminal[0]);
    assert_eq!(editing[2], git[0] + git[2] - terminal[0]);
    assert_eq!(editing[1], terminal[1] + terminal[3] + 13.0);
    assert!(editing[3] < git[3], "{found:?}");
    assert_eq!((find[0], find[2]), (editing[0], editing[2]));
    // All that a card says stands in it, and nothing else does.
    for card in &own.cards {
        let Rect {
            x,
            y,
            width,
            height,
        } = card.area;
        for (index, line) in own.lines.iter().enumerate() {
            let is_within = line.top >= y && line.top + line.height <= y + height;
            let mut pieces = line.pieces.iter();
            let is_beside = pieces.all(|own| own.x >= x && own.x + own.width <= x + width);
            assert_eq!(
                card.lines.contains(&index),
                is_within && is_beside,
                "{index}"
            );
        }
    }
    // The version of today stands beside the icon, and an older one above its cards.
    let rows = rows(&own);
    let says = |text: &str| rows.iter().position(|row| row.ends_with(text));
    assert!(
        says(" New") == Some(0) && says(" Version 2.0") == Some(1),
        "{rows:?}"
    );
    assert!(says(" Version 1.0") > says(" Editing"), "{rows:?}");
    assert!(says(" Version 1.0") < says(" Find and replace"), "{rows:?}");
    let logo = own.shapes[0];
    assert_eq!(logo.1, Shape::Logo);
    assert!(own.lines[0].pieces[0].x > logo.0.x + logo.0.width);
    assert!(own.lines[1].top + own.lines[1].height <= logo.0.y + logo.0.height);
    // Its icon stands in each, on the ground of the card.
    let shapes: Vec<Shape> = own.shapes.iter().map(|(_, shape)| *shape).collect();
    for icon in [Icon::Terminal, Icon::Branch, Icon::Keyboard, Icon::Find] {
        let tile = shapes.iter().position(|own| *own == Shape::Tile(icon));
        let ground = shapes.iter().position(|own| *own == Shape::Card);
        assert!(tile.is_some() && ground < tile, "{icon:?}");
    }
}

#[test]
fn the_cards_stand_below_each_other_where_there_is_little_room() {
    let own = news(NEW, 420.0);
    let found = cards(&own);
    for pair in found.windows(2) {
        let [(_, above), (_, below)] = pair else {
            unreachable!("two of them");
        };
        assert_eq!((above[0], above[2]), (below[0], below[2]));
        assert!(below[1] > above[1] + above[3]);
    }
    // Nothing breaks where there is no room at all, or where a part is missing.
    for width in [0.0, 1.0, 60.0, 150.0] {
        assert_eq!(cards(&news(NEW, width)).len(), 4, "{width}");
    }
    let odd = [
        ("", 0),
        ("# New\n", 0),
        ("## 2.0\n", 0),
        ("text\n", 0),
        ("### Git\n", 1),
        ("# New\n\n### Git\n\none\n", 1),
        (
            "# New\n\n## 2.0\n\n### Nobody knows it\n\none\n\n### Git\n",
            2,
        ),
        ("# New\n\n## 2.0\n\n#### Git\n", 0),
    ];
    for (text, count) in odd {
        assert_eq!(cards(&news(text, 700.0)).len(), count, "{text}");
    }
}

#[test]
fn what_is_new_shows_laid_out() {
    let (_place, mut driven) = opened("news", TEXT);
    driven.run(Command::WhatIsNew);
    driven.send(&Event::Tick);
    assert_eq!(driven.mode(), Mode::Preview);
    let said = driven.said();
    assert_eq!(said[0], "What’s New");
    assert!(said[1].starts_with(&format!("Version {}", crate::VERSION)));
    // It shows in no other way.
    assert_eq!(driven.mode_button(Mode::Both), None);
    driven.run(Command::SwitchPreview);
    assert_eq!(driven.mode(), Mode::Preview);
    // The keys go through it.
    driven.key(Key::Down);
    let step = driven.scrolled();
    assert!(step > 0.0);
    driven.key(Key::PageDown);
    assert!(driven.scrolled() > step);
    driven.run(Command::ScrollToEnd);
    let end = driven.said().join("\n");
    assert!(end.contains("Installation and updates"), "{end}");
    driven.run(Command::ScrollToStart);
    assert_eq!(driven.scrolled(), 0.0);
    assert_eq!(driven.said(), said);
    // Another width leaves the line at the top where it is, wherever the page stands.
    let line = |driven: &Driven| {
        let preview = &driven.workspace.tabs.active().expect("a tab").preview;
        preview.line_at_top().expect("a page")
    };
    for _ in 0..3 {
        driven.key(Key::PageDown);
        let before = line(&driven);
        assert!(before > 1.0);
        driven.window = Some(Viewport {
            width: 600,
            ..whole_window()
        });
        driven.send(&Event::Tick);
        assert!((line(&driven) - before).abs() < 1.0, "{before}");
        driven.window = None;
        driven.send(&Event::Tick);
        assert!((line(&driven) - before).abs() < 1.0, "{before}");
    }
    driven.run(Command::ScrollToStart);
    // Another language has another text.
    driven.workspace.language = Language::German;
    driven.workspace.retell_own();
    driven.send(&Event::Tick);
    assert_eq!(driven.said()[0], "Neuerungen");
    driven.run(Command::Licenses);
    assert_eq!(
        (driven.mode(), driven.mode_button(Mode::Both)),
        (Mode::Text, None)
    );
}

/// Each card is read to its end before the one beside it.
#[test]
fn what_is_new_is_read_card_by_card() {
    let (_place, mut driven) = opened("news-read", TEXT);
    driven.run(Command::WhatIsNew);
    driven.send(&Event::Tick);
    driven.picture();
    let told = described(&mut driven.workspace, &whole_window());
    let nodes = told.nodes();
    let is_page = |node: &&Node| node.part.role == Role::Group && node.part.name == "What’s New";
    let page = nodes.iter().find(is_page).expect("the page");
    // The keys go through it, and so it is what the reader is at.
    assert!(page.part.state.has_keys && told.focus().id == page.id);
    let parts: Vec<_> = told.parts_of(page).collect();
    let titles: Vec<_> = parts.iter().map(|node| &*node.part.name).collect();
    assert_eq!(titles[0], "What’s New");
    let cards = parts.iter().filter(|node| node.part.role == Role::Group);
    let names: Vec<_> = cards.clone().map(|node| &*node.part.name).collect();
    // As the changelog has them, with the newest version first.
    let changelog = include_str!("../../../../../CHANGELOG.md").lines();
    let subjects = changelog.filter_map(|line| line.strip_prefix("### "));
    let subjects: Vec<_> = subjects.take(names.len()).collect();
    assert!(names.len() > 2);
    assert_eq!(names, subjects);
    // Of the last card in each of the two columns only the upper edge can show.
    let mut edges = 0;
    for card in cards {
        let own: Vec<_> = told.parts_of(card).map(|node| &node.part).collect();
        if own.is_empty() {
            edges += 1;
            continue;
        }
        // A long heading has two rows.
        let is_heading = |part: &&Part| part.role == Role::Heading;
        let rows = own.iter().filter(|part| is_heading(part)).count();
        let heading: Vec<_> = own[..rows].iter().map(|part| &*part.name).collect();
        assert_eq!(heading.join(" "), card.part.name);
        assert!(own[rows..].iter().all(|part| part.role == Role::Label));
    }
    assert!(edges <= 2 && names.len() > edges + 2);
}
