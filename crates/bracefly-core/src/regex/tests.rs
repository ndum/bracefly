//! Tests of the engine for regular expressions: cases worked out by hand after
//! the syntax and semantics of the regex crate, the limits, and patterns made
//! at random that the engine must match as the slow matchers of `reference` do.

use std::ops::Range;

use super::charset::CharSet;
use super::parse::Node;
use super::reference::{self, boundaries};
use super::{Error, ErrorKind, Haystack, Options, Regex, parse_with};
use crate::rope::Rope;
use crate::testing::Random;
use crate::ui::Language;

fn regex(pattern: &str) -> Regex {
    with(pattern, Options::default())
}

fn with(pattern: &str, options: Options) -> Regex {
    Regex::with_options(pattern, options).unwrap_or_else(|error| panic!("{pattern:?}: {error}"))
}

fn ignore_case() -> Options {
    Options {
        ignore_case: true,
        ..Options::default()
    }
}

fn literal() -> Options {
    Options {
        literal: true,
        ..Options::default()
    }
}

fn whole_words() -> Options {
    Options {
        whole_words: true,
        ..Options::default()
    }
}

/// The ranges of all matches of `regex` in `text`.
fn ranges(regex: &Regex, text: &str) -> Vec<Range<usize>> {
    let haystack = Haystack::new(text);
    let mut cache = regex.cache();
    regex.find_iter(&mut cache, &haystack).collect()
}

/// The texts of all matches of `pattern` in `text`.
fn found<'t>(pattern: &str, text: &'t str) -> Vec<&'t str> {
    found_with(&regex(pattern), text)
}

fn found_with<'t>(regex: &Regex, text: &'t str) -> Vec<&'t str> {
    ranges(regex, text)
        .into_iter()
        .map(|range| &text[range])
        .collect()
}

fn first(pattern: &str, text: &str) -> Option<Range<usize>> {
    let regex = regex(pattern);
    let haystack = Haystack::new(text);
    regex.find_at(&mut regex.cache(), &haystack, 0)
}

fn error(pattern: &str) -> (ErrorKind, usize) {
    match Regex::new(pattern) {
        Ok(_) => panic!("{pattern:?} compiled"),
        Err(Error { kind, at }) => (kind, at),
    }
}

/// A list of one range.
fn only(range: Range<usize>) -> Vec<Range<usize>> {
    vec![range]
}

/// The matches that `find` gives one after the other, with the rules of
/// [`Regex::find_iter`].
fn iterate(text: &str, mut find: impl FnMut(usize) -> Option<Range<usize>>) -> Vec<Range<usize>> {
    let mut matches = Vec::new();
    let mut position = 0;
    let mut last_end = None;
    while position <= text.len() {
        let Some(found) = find(position) else {
            break;
        };
        if found.is_empty() && Some(found.end) == last_end {
            match text[position..].chars().next() {
                Some('\r') if text[position..].starts_with("\r\n") => position += 2,
                Some(character) => position += character.len_utf8(),
                None => break,
            }
            continue;
        }
        position = found.end;
        last_end = Some(found.end);
        matches.push(found);
    }
    matches
}

#[test]
fn literals_classes_and_escapes() {
    assert_eq!(found("abc", "xxabcxxabc"), ["abc", "abc"]);
    assert_eq!(found("[a-c]+", "xxabcdxcb"), ["abc", "cb"]);
    assert_eq!(found("[^a-c\\n]+", "abxyz\nqcr"), ["xyz", "q", "r"]);
    assert_eq!(found("a.c", "abc a\nc a\rc"), ["abc"]);
    assert_eq!(found("(?s)a.c", "a\nc"), ["a\nc"]);
    assert_eq!(found("\\.\\*\\x41\\u{e9}\\t\\/", ".*Aé\t/"), [".*Aé\t/"]);
    assert_eq!(found("[\\]\\[-]+", "a[]-b"), ["[]-"]);
    assert_eq!(found("[]a]+", "x]a]y"), ["]a]"]);
    assert_eq!(found("[^]a]+", "]xa]"), ["x"]);
    assert_eq!(found("[a-y&&xyz]+", "axyzb"), ["xy"]);
    assert_eq!(found("[0-9--4]+", "12345"), ["123", "5"]);
    assert_eq!(found("[a-g~~b-h]+", "abcgh"), ["a", "h"]);
    assert_eq!(found("[[:upper:][:digit:]]+", "abC1d"), ["C1"]);
    assert_eq!(found("[[:^alpha:]]+", "ab12cd"), ["12"]);
    assert_eq!(found("[a[^b]]+", "ab"), ["a"]);
    assert_eq!(found("x{2,3}", "xxxxxxx"), ["xxx", "xxx"]);
    assert_eq!(found("x{2}", "xxxxx"), ["xx", "xx"]);
    assert_eq!(found("x{2,}?", "xxxxx"), ["xx", "xx"]);
    assert_eq!(found("a]b}", "a]b}"), ["a]b}"]);
    assert_eq!(found("(?x) a b # a comment\n c", "abc"), ["abc"]);
    assert_eq!(found("(?x)[a b]+", "a b"), ["a", "b"]);
}

#[test]
fn perl_classes_follow_the_properties_of_rust() {
    assert_eq!(found("\\d+", "a١٢٣b½c9"), ["١٢٣", "½", "9"]);
    assert_eq!(
        found("\\w+", "größe_1 日本 x-y"),
        ["größe_1", "日本", "x", "y"]
    );
    assert_eq!(found("\\s+", "a\u{3000}b\t\nc"), ["\u{3000}", "\t\n"]);
    assert_eq!(found("\\W+", "ab, cd"), [", "]);
    assert_eq!(found("[\\d\\s]+", "a1 2b"), ["1 2"]);
}

#[test]
fn case_follows_the_case_mappings_of_rust() {
    assert_eq!(
        found_with(&with("k", ignore_case()), "kK\u{212A}"),
        ["k", "K", "\u{212A}"]
    );
    assert_eq!(found("(?i)ß", "ßẞss"), ["ß", "ẞ"]);
    assert_eq!(found("(?i)σ", "σΣς"), ["σ", "Σ", "ς"]);
    assert_eq!(found("(?i)straße", "STRAẞE Strasse"), ["STRAẞE"]);
    assert_eq!(found("(?i)[a-c]+", "xABcd"), ["ABc"]);
    assert_eq!(found("(?i)[^k]+", "abKk\u{212A}cd"), ["ab", "cd"]);
    assert_eq!(found("(?i)a(?-i)b", "AB Ab ab aB"), ["Ab", "ab"]);
    assert_eq!(found("(?i:a)b", "AB Ab"), ["Ab"]);
    assert_eq!(found_with(&with("(?-i)a", ignore_case()), "aA"), ["a"]);
    // Rust maps the dotless ı to I, so it joins i and I; İ maps to two
    // characters and stays alone.
    assert_eq!(found("(?i)i", "iIıİ"), ["i", "I", "ı"]);
    assert_eq!(
        found("(?i)kx", "\u{212A}x Kx kx"),
        ["\u{212A}x", "Kx", "kx"]
    );
}

#[test]
fn anchors_match_at_every_line_and_know_crlf() {
    assert_eq!(first("^b$", "a\r\nb\r\nc"), Some(3..4));
    assert_eq!(
        found("^\\w+$", "one\ntwo\r\nthree"),
        ["one", "two", "three"]
    );
    assert_eq!(found("(?-m)^\\w+", "one\ntwo"), ["one"]);
    assert_eq!(found("\\w+$", "one\ntwo"), ["one", "two"]);
    assert_eq!(found("(?-m)\\w+$", "one\ntwo"), ["two"]);
    assert_eq!(
        ranges(&regex("\\Aone|two\\z"), "one two\none two"),
        [0..3, 12..15]
    );
    assert_eq!(ranges(&regex("^"), "a\nb"), [0..0, 2..2]);
    assert_eq!(ranges(&regex("$"), "a\r\nb"), [1..1, 4..4]);
    assert_eq!(ranges(&regex("^"), "a\rb"), [0..0, 2..2]);
}

#[test]
fn a_line_feed_in_a_pattern_matches_a_crlf_too() {
    assert_eq!(found("a\\nb", "a\r\nb a\nb"), ["a\r\nb", "a\nb"]);
    assert_eq!(found("a\nb", "a\r\nb"), ["a\r\nb"]);
    assert_eq!(found_with(&with("x\ny", literal()), "x\r\ny"), ["x\r\ny"]);
    assert_eq!(found("[\\n]", "a\r\n"), ["\r\n"]);
    assert_eq!(found(".+", "ab\r\ncd"), ["ab", "cd"]);
    assert_eq!(found("\\r\\n", "a\r\nb"), ["\r\n"]);
}

/// The matches of `pattern` in `text`, without the empty ones inside a
/// CRLF, which the search leaves out.
fn matches_around_crlf(regex: &Regex, text: &str) -> Vec<Range<usize>> {
    regex
        .find_iter(&mut regex.cache(), &Haystack::new(text))
        .filter(|found| {
            !(found.is_empty()
                && text[..found.start].ends_with('\r')
                && text[found.start..].starts_with('\n'))
        })
        .collect()
}

#[test]
fn a_crlf_counts_as_one_character() {
    let find =
        |pattern: &str, text: &str| matches_around_crlf(&Regex::new(pattern).expect("valid"), text);
    // A class without the line feed leaves the whole line ending alone.
    assert_eq!(find(";[^;\\n]*", "a;b\r\nc;d\r\n"), [1..3, 6..8]);
    assert_eq!(find("[^\\S\\n]+", "a \r\n b"), [1..2, 4..5]);
    // One with it takes both bytes, or neither where one is asked for more.
    assert_eq!(find("a\\sb", "a\r\nb"), only(0..4));
    assert_eq!(find("\\s{2}", "\r\n"), []);
    assert_eq!(find("\\s{2}", "\r\n\r\n"), only(0..4));
    assert_eq!(find("(?s)a.", "a\r\n"), only(0..3));
    assert_eq!(find("[^x]", "\r\nx"), only(0..2));
    assert_eq!(find("[,\\n]", "a,\r\nb"), [1..2, 2..4]);
    // A lone carriage return is a character of its own.
    assert_eq!(find("\\s", "\r \n"), [0..1, 1..2, 2..3]);
    // A pattern that names the carriage return is taken at its word.
    assert_eq!(find("\\r", "a\r\n"), only(1..2));
    assert_eq!(find("[\\r]", "a\r\n"), only(1..2));
    assert_eq!(find("[^\\r\\n]+", "ab\r\nc"), [0..2, 4..5]);
}

/// Random patterns that do not name the carriage return find in a text with
/// CRLF what they find in the same text with line feeds.
#[test]
fn a_text_with_crlf_has_the_matches_of_the_text_with_line_feeds() {
    let mut random = Random(0x0D0A_0D0A_1234_5678);
    let (mut compared, mut found) = (0, 0);
    while compared < 4_000 {
        let pattern = random_pattern(&mut random, 0);
        if pattern.contains("\\r") {
            continue;
        }
        let options = Options {
            literal: false,
            ignore_case: random.below(4) == 0,
            whole_words: random.below(6) == 0,
        };
        let regex = with(&pattern, options);
        for _ in 0..4 {
            let length = random.below(9);
            let text: String = (0..length)
                .map(|_| random.pick(TEXT))
                .map(|character| if character == '\r' { '\n' } else { character })
                .collect();
            let crlf = text.replace('\n', "\r\n");
            let place = |at: usize| at + text[..at].matches('\n').count();
            let expected: Vec<_> = matches_around_crlf(&regex, &text)
                .into_iter()
                .map(|range| place(range.start)..place(range.end))
                .collect();
            assert_eq!(
                matches_around_crlf(&regex, &crlf),
                expected,
                "{pattern:?} {options:?} on {crlf:?}"
            );
            found += expected.len();
            compared += 1;
        }
    }
    assert!(found > 2_000, "only {found} matches");
}

#[test]
fn word_boundaries() {
    assert_eq!(
        ranges(&regex("\\bfoo\\b"), "foo foobar barfoo foo"),
        [0..3, 18..21]
    );
    assert_eq!(
        ranges(&regex("\\bwörter\\b"), "wörter wörterbuch"),
        only(0..7)
    );
    assert_eq!(ranges(&regex("\\Bo\\B"), "foo"), only(1..2));
    assert_eq!(found("\\<\\w", "ab cd"), ["a", "c"]);
    assert_eq!(found("\\w\\>", "ab cd"), ["b", "d"]);
    assert_eq!(found("\\b{start}\\w", "ab cd"), ["a", "c"]);
    assert_eq!(found("\\w\\b{end}", "ab cd"), ["b", "d"]);
    assert_eq!(ranges(&regex("\\b{start-half}x"), "x ax _x"), only(0..1));
    assert_eq!(ranges(&regex("x\\b{end-half}"), "x xa x_"), only(0..1));
}

#[test]
fn matches_follow_the_priorities_of_the_pattern() {
    assert_eq!(found("a|ab", "ab"), ["a"]);
    assert_eq!(found("ab|a", "ab"), ["ab"]);
    assert_eq!(ranges(&regex("a*?"), "aa"), [0..0, 1..1, 2..2]);
    assert_eq!(found("a+?", "aaa"), ["a", "a", "a"]);
    assert_eq!(found("<.+>", "<a><b>"), ["<a><b>"]);
    assert_eq!(found("<.+?>", "<a><b>"), ["<a>", "<b>"]);
    let regex = regex("(a|ab)(c|bcd)(d*)");
    let haystack = Haystack::new("abcd");
    let captures = regex
        .captures_at(&mut regex.cache(), &haystack, 0)
        .expect("a match");
    assert_eq!(
        (0..4).map(|group| captures.get(group)).collect::<Vec<_>>(),
        [Some(0..4), Some(0..1), Some(1..4), Some(4..4)]
    );
}

#[test]
fn groups_have_numbers_and_names() {
    let regex = regex("(?P<year>\\d{4})-(?<month>\\d{2})(x)?(?:y)?");
    assert_eq!(regex.group_count(), 4);
    assert_eq!(regex.group_index("month"), Some(2));
    assert_eq!(regex.group_index("day"), None);
    let haystack = Haystack::new("on 2026-12!");
    let captures = regex
        .captures_at(&mut regex.cache(), &haystack, 0)
        .expect("a match");
    assert_eq!(captures.count(), 4);
    assert_eq!(
        (0..4).map(|group| captures.get(group)).collect::<Vec<_>>(),
        [Some(3..10), Some(3..7), Some(8..10), None]
    );
}

#[test]
fn iteration_skips_an_empty_match_where_the_last_one_ended() {
    assert_eq!(ranges(&regex("a*"), "baaab"), [0..0, 1..4, 5..5]);
    assert_eq!(ranges(&regex(""), "ab"), [0..0, 1..1, 2..2]);
    assert_eq!(ranges(&regex("\\b"), "ab cd"), [0..0, 2..2, 3..3, 5..5]);
    assert_eq!(ranges(&regex(""), "é"), [0..0, 2..2]);
}

#[test]
fn the_options_literal_and_whole_words() {
    assert_eq!(ranges(&with(".*(", literal()), "a.*(b"), only(1..4));
    let literal_without_case = Options {
        literal: true,
        ignore_case: true,
        ..Options::default()
    };
    assert_eq!(
        found_with(&with("ÄB", literal_without_case), "äb ÄB"),
        ["äb", "ÄB"]
    );
    assert_eq!(
        ranges(&with("foo", whole_words()), "foo food afoo foo_ foo."),
        [0..3, 19..22]
    );
    let literal_words = Options {
        literal: true,
        whole_words: true,
        ..Options::default()
    };
    assert_eq!(
        ranges(&with("foo(", literal_words), "xfoo( foo("),
        only(6..10)
    );
    assert_eq!(
        ranges(&with("\\w+o", whole_words()), "foo boo"),
        [0..3, 4..7]
    );
    assert_eq!(
        ranges(&with(".foo", whole_words()), "x.foo a.foo"),
        [1..5, 7..11]
    );
}

#[test]
fn errors_say_what_is_wrong_and_where() {
    let cases = [
        ("(ab", ErrorKind::UnclosedGroup, 0),
        ("ab)", ErrorKind::UnopenedGroup, 2),
        ("[ab", ErrorKind::UnclosedClass, 0),
        ("[b-a]", ErrorKind::InvalidRange, 1),
        ("[\\d-z]", ErrorKind::InvalidRange, 1),
        ("[a-\\d]", ErrorKind::InvalidRange, 1),
        ("*a", ErrorKind::NothingToRepeat, 0),
        ("a|*", ErrorKind::NothingToRepeat, 2),
        ("(?i)*", ErrorKind::NothingToRepeat, 4),
        ("a{3,2}", ErrorKind::InvalidRepetition, 1),
        ("a{x}", ErrorKind::InvalidRepetition, 1),
        ("a{,2}", ErrorKind::InvalidRepetition, 1),
        ("a{2", ErrorKind::UnclosedRepetition, 1),
        ("ab\\", ErrorKind::EscapeAtEnd, 2),
        ("\\q", ErrorKind::UnknownEscape, 0),
        ("\\b{middle}", ErrorKind::UnknownEscape, 0),
        ("[\\b]", ErrorKind::UnknownEscape, 1),
        ("\\x{110000}", ErrorKind::InvalidCodePoint, 0),
        ("\\xZZ", ErrorKind::InvalidCodePoint, 0),
        ("\\u{D800}", ErrorKind::InvalidCodePoint, 0),
        ("(a)\\1", ErrorKind::Backreference, 3),
        ("\\p{L}", ErrorKind::UnicodeClass, 0),
        ("[\\pL]", ErrorKind::UnicodeClass, 1),
        ("a(?=b)", ErrorKind::LookAround, 1),
        ("(?<!a)b", ErrorKind::LookAround, 0),
        ("(?z)", ErrorKind::UnknownFlag, 2),
        ("(?U)a", ErrorKind::UnknownFlag, 2),
        ("(?ii)", ErrorKind::DuplicateFlag, 3),
        ("(?)", ErrorKind::InvalidFlags, 2),
        ("(?i-)", ErrorKind::InvalidFlags, 4),
        ("(?-:a)", ErrorKind::InvalidFlags, 3),
        ("(?P<1a>x)", ErrorKind::InvalidGroupName, 4),
        ("(?<a>x)(?<a>y)", ErrorKind::DuplicateGroupName, 10),
        ("(?<a", ErrorKind::InvalidGroupName, 0),
    ];
    for (pattern, kind, at) in cases {
        assert_eq!(error(pattern), (kind, at), "{pattern:?}");
    }
}

#[test]
fn nesting_and_size_have_limits() {
    let deep = format!("{}a{}", "(".repeat(300), ")".repeat(300));
    assert_eq!(error(&deep).0, ErrorKind::TooDeep);
    assert_eq!(
        error(&format!("a{}", "*".repeat(2000))).0,
        ErrorKind::TooDeep
    );
    assert_eq!(error(&"[".repeat(300)).0, ErrorKind::TooDeep);
    assert_eq!(error("a{100000}").0, ErrorKind::TooBig);
    assert_eq!(error("(?:a{1000}){1000}").0, ErrorKind::TooBig);
    assert_eq!(error("(?:\\b){1000000}").0, ErrorKind::TooBig);
    assert_eq!(error("(){1000000}").0, ErrorKind::TooBig);
    let nested = format!("{}a{}", "(".repeat(200), ")".repeat(200));
    assert_eq!(found(&nested, "xa"), ["a"]);
    assert_eq!(ranges(&regex("(?:){4000000000}"), "ab"), [0..0, 1..1, 2..2]);
}

#[test]
fn hard_patterns_take_linear_time() {
    let text = "a".repeat(50_000);
    for pattern in [
        "(a*)*b",
        "(a|a)*b",
        "(a+)+b",
        "(?:a|aa)*c",
        ".*.*.*z",
        "(x+x+)+y",
        "(a|b|ab)*c",
        "(?:a?){30}a{30}b",
    ] {
        assert_eq!(first(pattern, &text), None, "{pattern:?}");
    }
    assert_eq!(first("(a*)*$", &text), Some(0..50_000));
    let short = "a".repeat(5_000);
    let regex = regex("(a|a)*b");
    let haystack = Haystack::new(&short);
    assert_eq!(regex.find_slow(&mut regex.cache(), &haystack, 0), None);
}

#[test]
fn chunks_and_ropes_give_the_same_matches() {
    let mut random = Random(0x5EED_1234_ABCD_0001);
    let pieces = [
        "foo", " ", "é", "\n", "\r\n", "Straße", "a", "ab", "日本", "_", "1",
    ];
    let text: String = (0..2_000).map(|_| random.pick(&pieces)).collect();
    let rope = Rope::from(text.as_str());
    for pattern in [
        "\\w+",
        "\\bfoo\\b",
        "é+",
        "a\\nb",
        "$",
        "(?i)straße",
        "^\\S",
        "o\\s+\\w",
    ] {
        let regex = regex(pattern);
        let whole = ranges(&regex, &text);
        let mut cuts = boundaries(&text, 0);
        cuts.retain(|_| random.below(4) == 0);
        let mut chunks = Vec::new();
        let mut last = 0;
        for cut in cuts {
            chunks.push(&text[last..cut]);
            last = cut;
        }
        chunks.push(&text[last..]);
        let haystack = Haystack::from_chunks(chunks);
        let mut cache = regex.cache();
        let pieced: Vec<_> = regex.find_iter(&mut cache, &haystack).collect();
        assert_eq!(pieced, whole, "{pattern:?} on chunks");
        let haystack = Haystack::from_rope(&rope);
        let roped: Vec<_> = regex.find_iter(&mut cache, &haystack).collect();
        assert_eq!(roped, whole, "{pattern:?} on a rope");
    }
}

#[test]
fn a_pattern_knows_whether_its_matches_stay_in_their_lines() {
    let stay = [
        "",
        "abc",
        ".+",
        "^a$",
        "\\w+|\\d{3}",
        "(a|(b))*?",
        "[^\\n]",
        "[^\\S\\n]+",
        "\\r",
    ];
    let reach_over = [
        "a\\nb",
        "a\nb",
        "\\s",
        "\\W",
        "[^a]",
        "(?s)a.",
        "x(?:a|(b\\s*))",
    ];
    for pattern in stay {
        assert!(regex(pattern).stays_in_line(), "{pattern:?}");
    }
    for pattern in reach_over {
        assert!(!regex(pattern).stays_in_line(), "{pattern:?}");
    }
    assert!(with("\\s", literal()).stays_in_line());
    assert!(!with("a\n", literal()).stays_in_line());
    assert!(with("a", whole_words()).stays_in_line());
    // The parser gives a line feed a node of its own, which takes a CRLF
    // too. One in another node would reach over the line all the same.
    assert!(Node::Char('\r').stays_in_line());
    assert!(!Node::Char('\n').stays_in_line());
    assert!(Node::Set(CharSet::from_ranges([('a', 'z')])).stays_in_line());
    assert!(!Node::Set(CharSet::from_ranges([('\t', '\r')])).stays_in_line());
}

#[test]
fn a_part_of_a_rope_is_searched_with_what_stands_around_it() {
    let text = "日ab\r\nab é\nab日 ab\n".repeat(3);
    let rope = Rope::from(text.as_str());
    let whole = Haystack::from_rope(&rope);
    assert_eq!(whole.len(), text.len());
    for pattern in ["\\bab\\b", "^ab", "ab$", "\\w*", "\\s+", "\\A.", ".*\\z"] {
        let regex = regex(pattern);
        let mut cache = regex.cache();
        let cuts = boundaries(&text, 0);
        for (index, &start) in cuts.iter().enumerate() {
            for &end in &cuts[index..] {
                let part = Haystack::around(&rope, start..end, &[]);
                assert_eq!(part.len(), text.len());
                let of_part: Vec<_> = regex.find_iter_in(&mut cache, &part, start..end).collect();
                let of_whole: Vec<_> = regex.find_iter_in(&mut cache, &whole, start..end).collect();
                assert_eq!(of_part, of_whole, "{pattern:?} in {start}..{end}");
                assert_eq!(
                    regex.match_at(&mut cache, &part, start..end),
                    regex.match_at(&mut cache, &whole, start..end),
                    "{pattern:?} at {start} up to {end}"
                );
            }
        }
    }
    // No more of it is listed than the part and a character on each side.
    let long = Rope::from("0123456789".repeat(1_000).as_str());
    let part = Haystack::around(&long, 5_000..5_100, &[]);
    assert_eq!(part.pieces(4_999..5_101).map(str::len).sum::<usize>(), 102);
    assert!(part.chunk_count() < 12, "{} chunks", part.chunk_count());
}

#[test]
fn a_stopped_search_ends_without_a_match() {
    use std::sync::atomic::{AtomicBool, Ordering};
    // Pieces of one, two and three bytes, so that the cuts of the text fall
    // on other places than its characters.
    let text = "aé日 foo ".repeat(40_000);
    let (one, other) = (AtomicBool::new(false), AtomicBool::new(false));
    let stops = [&one, &other];
    let haystack = Haystack::stoppable(&text, &stops);
    assert!(haystack.chunk_count() > 5);
    for pattern in ["foo", "\\w+", "日 (?:fo|x)o", "\\bzz"] {
        let regex = regex(pattern);
        let mut cache = regex.cache();
        let going: Vec<_> = regex.find_iter(&mut cache, &haystack).collect();
        assert_eq!(going, ranges(&regex, &text), "{pattern:?}");
        // The fast machine, the slow one and the scan for the first
        // characters look at both flags.
        for stop in stops {
            stop.store(true, Ordering::Relaxed);
            assert_eq!(regex.find_at(&mut cache, &haystack, 0), None);
            assert_eq!(regex.find_slow(&mut cache, &haystack, 0), None);
            stop.store(false, Ordering::Relaxed);
        }
    }
}

#[test]
fn a_range_limits_the_matches_but_not_the_assertions() {
    let regex = regex("\\bab\\b");
    let haystack = Haystack::new("xab ab");
    let mut cache = regex.cache();
    assert_eq!(regex.find_in(&mut cache, &haystack, 1..3), None);
    assert_eq!(regex.find_in(&mut cache, &haystack, 1..6), Some(4..6));
    assert_eq!(regex.find_in(&mut cache, &haystack, 4..5), None);
    let regex = super::Regex::new("^b").expect("valid");
    assert_eq!(
        regex.find_in(&mut regex.cache(), &Haystack::new("ab"), 1..2),
        None
    );
    // Iterating in a range finds what lies in it, empty matches at its end
    // included, and the assertions still see the text around it.
    let in_range = |pattern: &str, text: &str, range: Range<usize>| {
        let regex = super::Regex::new(pattern).expect("valid");
        let haystack = Haystack::new(text);
        let mut cache = regex.cache();
        regex
            .find_iter_in(&mut cache, &haystack, range)
            .collect::<Vec<_>>()
    };
    assert_eq!(in_range("a", "aaaa", 1..3), [1..2, 2..3]);
    assert_eq!(in_range("x*", "abc", 1..3), [1..1, 2..2, 3..3]);
    assert_eq!(in_range("x*", "abc", 1..1), only(1..1));
    assert_eq!(in_range("\\bab\\b", "xab ab ab", 1..9), [4..6, 7..9]);
    assert_eq!(in_range("b+", "abbbc", 0..3), only(1..3));
    assert_eq!(in_range("^.", "ab\ncd", 1..5), only(3..4));
    // A match right at a place, and only there.
    let at = |pattern: &str, text: &str, range: Range<usize>| {
        let regex = super::Regex::new(pattern).expect("valid");
        regex.match_at(&mut regex.cache(), &Haystack::new(text), range)
    };
    assert_eq!(at("aa", "aaaa", 1..4), Some(1..3));
    assert_eq!(at("aa", "aaaa", 3..4), None);
    assert_eq!(at("b", "aab", 0..3), None);
    assert_eq!(at("\\bb", "ab b", 1..4), None);
    assert_eq!(at("x*", "ab", 1..2), Some(1..1));
    // The whole text gives what find_iter gives.
    let regex = super::Regex::new("\\w*").expect("valid");
    let haystack = Haystack::new("ab, cd");
    let all: Vec<_> = regex.find_iter(&mut regex.cache(), &haystack).collect();
    let ranged: Vec<_> = regex
        .find_iter_in(&mut regex.cache(), &haystack, 0..haystack.len())
        .collect();
    assert_eq!(all, ranged);
}

#[test]
fn the_dfa_gives_up_and_the_pike_vm_finishes() {
    let mut random = Random(0x0BAD_CAFE_0000_0007);
    let text: String = (0..120_000)
        .map(|_| if random.below(2) == 0 { 'a' } else { 'b' })
        .collect();
    let regex = regex("(?:a|b)*a(?:a|b){16}c|(?:a|b){5}z");
    let haystack = Haystack::new(&text);
    let mut cache = regex.cache();
    assert_eq!(regex.find_at(&mut cache, &haystack, 0), None);
    assert!(cache.gave_up, "the DFA kept its states");
    let regex = super::Regex::new("(?:a|b)*a(?:a|b){16}").expect("valid");
    let mut cache = regex.cache();
    let fast = regex.find_at(&mut cache, &haystack, 0);
    let slow = regex.find_slow(&mut regex.cache(), &haystack, 0);
    assert_eq!(fast, slow);
}

#[test]
fn a_small_cache_is_cleared_and_the_dfa_goes_on() {
    let mut random = Random(0x0DDB_A110_0000_0042);
    let text: String = (0..30_000)
        .map(|_| random.pick(&['a', 'b', 'c', ' ', '\n']))
        .collect();
    for pattern in [
        "(?:a|b)*a(?:a|b){6}",
        "\\b\\w+c\\b",
        "(a|b|c)+\\s(c)",
        "^\\S*$",
    ] {
        let regex = regex(pattern);
        let haystack = Haystack::new(&text);
        let mut cache = regex.cache();
        cache.forward.limit(4_000);
        cache.reverse.limit(4_000);
        let fast: Vec<_> = regex.find_iter(&mut cache, &haystack).collect();
        if pattern.starts_with("(?:a|b)*") {
            // 128 states of some hundred bytes each cannot stay.
            assert!(!cache.gave_up, "{pattern:?} gave up");
            assert!(cache.forward.clears() > 0, "{pattern:?} kept its states");
        }
        let mut slow_cache = regex.cache();
        let slow = iterate(&text, |position| {
            regex.find_slow(&mut slow_cache, &haystack, position)
        });
        assert_eq!(fast, slow, "{pattern:?}");
    }
}

#[test]
fn many_small_texts_are_no_reason_for_the_dfa_to_give_up() {
    // Texts of 150 characters with a digit now and then. The states say how
    // long ago the last digits came, and a cache that holds few of them is
    // emptied every few texts.
    let regex = regex(r"\d.{0,9};");
    let mut cache = regex.cache();
    cache.forward.limit(7_000);
    let mut slow_cache = regex.cache();
    let mut state = 1_u64;
    for _ in 0..300 {
        let text: String = (0..150)
            .map(|_| {
                state = state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1);
                match state >> 58 {
                    0 => '7',
                    1..4 => ';',
                    _ => 'x',
                }
            })
            .collect();
        let haystack = Haystack::new(&text);
        let fast: Vec<_> = regex.find_iter(&mut cache, &haystack).collect();
        assert!(!cache.gave_up);
        let slow = iterate(&text, |position| {
            regex.find_slow(&mut slow_cache, &haystack, position)
        });
        assert_eq!(fast, slow, "{text:?}");
    }
    assert!(cache.forward.clears() > 6, "{}", cache.forward.clears());
    // Where it gave up on a text, it searches the next one again.
    cache.gave_up = true;
    assert_eq!(regex.find_iter(&mut cache, &Haystack::new("7;")).count(), 1);
    assert!(!cache.gave_up);
}

#[test]
fn a_cache_of_another_expression_is_reset() {
    let first = regex("a+");
    let second = regex("b+");
    let haystack = Haystack::new("aabb");
    let mut cache = first.cache();
    assert_eq!(first.find_at(&mut cache, &haystack, 0), Some(0..2));
    assert_eq!(second.find_at(&mut cache, &haystack, 0), Some(2..4));
    assert_eq!(first.find_at(&mut cache, &haystack, 0), Some(0..2));
}

#[test]
fn case_pairs_stop_at_the_last_cased_character() {
    let above = (u32::from(super::charset::LAST_CASED) + 1)..=u32::from(char::MAX);
    for character in above.filter_map(char::from_u32) {
        assert!(
            character.to_lowercase().eq([character]) && character.to_uppercase().eq([character]),
            "{character:?} has another case"
        );
    }
}

#[test]
fn no_character_above_the_last_one_asked_has_a_property() {
    let above = (u32::from(super::charset::LAST_WITH_PROPERTY) + 1)..=u32::from(char::MAX);
    for character in above.filter_map(char::from_u32) {
        assert!(
            !character.is_numeric() && !character.is_whitespace() && !character.is_alphanumeric(),
            "{character:?} has a property"
        );
    }
}

#[test]
fn error_messages_come_in_both_languages() {
    let error = Error {
        kind: ErrorKind::TooBig,
        at: 0,
    };
    assert_eq!(error.message(Language::English), "The pattern is too large");
    assert_eq!(error.message(Language::German), "Das Muster ist zu groß");
    assert_eq!(
        error.message(Language::SwissGerman),
        "Das Muster ist zu gross"
    );
    assert_eq!(error.to_string(), "The pattern is too large (at byte 0)");
}

const ATOMS: &[&str] = &[
    "a",
    "b",
    "c",
    "A",
    "é",
    "_",
    " ",
    "1",
    "\\n",
    "\\r",
    "k",
    "\\x{212A}",
    "Σ",
];
const CLASSES: &[&str] = &[
    "[ab]",
    "[^a]",
    "[a-c]",
    "[[:upper:]]",
    "\\w",
    "\\W",
    "\\d",
    "\\s",
    "\\S",
    ".",
    "[a-c&&[^b]]",
    "[é\\n]",
    "(?s:.)",
    "[^\\n]",
    "[^a\\n]",
    "[^\\S\\n]",
];
const LOOKS: &[&str] = &[
    "^",
    "$",
    "\\b",
    "\\B",
    "\\A",
    "\\z",
    "\\<",
    "\\>",
    "\\b{start-half}",
    "\\b{end-half}",
];
const REPEATS: &[&str] = &[
    "*", "+", "?", "*?", "+?", "??", "{2}", "{1,3}", "{0,2}?", "{2,}",
];
const TEXT: &[char] = &[
    'a', 'b', 'c', 'A', 'é', '_', ' ', '1', '\n', '\r', 'k', 'K', '\u{212A}', 'Σ', 'σ',
];

fn random_pattern(random: &mut Random, depth: usize) -> String {
    let choices = if depth >= 3 { 4 } else { 11 };
    match random.below(choices) {
        0 | 1 => (random.pick(ATOMS)).to_owned(),
        2 => (random.pick(CLASSES)).to_owned(),
        3 => (random.pick(LOOKS)).to_owned(),
        4 | 5 => (0..2 + random.below(2))
            .map(|_| random_pattern(random, depth + 1))
            .collect(),
        6 => format!(
            "(?:{}|{})",
            random_pattern(random, depth + 1),
            random_pattern(random, depth + 1)
        ),
        7 => format!(
            "({}|{}|{})",
            random_pattern(random, depth + 1),
            random_pattern(random, depth + 1),
            random_pattern(random, depth + 1)
        ),
        8 => format!("({})", random_pattern(random, depth + 1)),
        9 => {
            let inner = random_pattern(random, depth + 1);
            format!("(?:{inner}){}", random.pick(REPEATS))
        }
        _ => format!(
            "(?{}:{})",
            random.pick(&["i", "s", "-m", "i-s"]),
            random_pattern(random, depth + 1)
        ),
    }
}

/// Compares the engine on `pattern` and `text` with the Pike VM alone, the
/// backtracker, the set of ends and the order of priority. Returns whether a
/// match was found in a text of several lines that were searched apart, too.
fn compare(pattern: &str, options: Options, text: &str) -> bool {
    let regex = with(pattern, options);
    let (node, _) = parse_with(pattern, options).expect("parsed");
    let haystack = Haystack::new(text);
    let mut cache = regex.cache();
    let mut slow_cache = regex.cache();
    let mut vm_cache = regex.cache();
    vm_cache.gave_up = true;
    let label = format!("{pattern:?} {options:?} on {text:?}");

    let fast: Vec<_> = regex.find_iter(&mut cache, &haystack).collect();
    let slow = iterate(text, |position| {
        regex.find_slow(&mut slow_cache, &haystack, position)
    });
    assert_eq!(fast, slow, "DFA and Pike VM: {label}");

    let chunks: Vec<&str> = boundaries(text, 0)
        .windows(2)
        .map(|pair| &text[pair[0]..pair[1]])
        .collect();
    let pieces = Haystack::from_chunks(chunks);
    let pieced: Vec<_> = regex.find_iter(&mut cache, &pieces).collect();
    assert_eq!(pieced, fast, "one chunk per character: {label}");

    // Where no match reaches over a line feed, the lines apart from each other
    // have the matches of the whole.
    let rope = Rope::from(text);
    if regex.stays_in_line() {
        let last = rope.len_lines() - 1;
        let apart = (0..=last).flat_map(|line| {
            let range = rope.line_to_byte(line)..rope.line_to_byte(line + 1);
            let haystack = Haystack::around(&rope, range.clone(), &[]);
            let found: Vec<_> = regex
                .find_iter_in(&mut cache, &haystack, range.clone())
                .filter(|found| line == last || found.start < range.end)
                .collect();
            found
        });
        assert_eq!(apart.collect::<Vec<_>>(), fast, "line by line: {label}");
    }
    let is_apart = regex.stays_in_line() && rope.len_lines() > 1 && !fast.is_empty();

    for start in boundaries(text, 0) {
        let captures = regex.captures_at(&mut cache, &haystack, start);
        let expected = reference::backtrack(&regex.forward, text, start);
        assert_eq!(
            captures.as_ref().map(|captures| &captures.slots),
            expected.as_ref(),
            "groups from {start}: {label}"
        );
        let found = captures.and_then(|captures| captures.get(0));
        // The match right at the start is the leftmost one that starts
        // there, for the DFA as for the Pike VM.
        let here = found.clone().filter(|found| found.start == start);
        assert_eq!(
            regex.match_at(&mut cache, &haystack, start..text.len()),
            here,
            "a match at {start}: {label}"
        );
        assert_eq!(
            regex.match_at(&mut vm_cache, &haystack, start..text.len()),
            here,
            "a match at {start} by the Pike VM: {label}"
        );
        match reference::leftmost(&node, text, start) {
            None => assert_eq!(found, None, "no match from {start}: {label}"),
            Some((leftmost, ends)) => {
                let found = found.unwrap_or_else(|| panic!("a match from {start}: {label}"));
                assert_eq!(
                    found.start, leftmost,
                    "leftmost start from {start}: {label}"
                );
                assert!(
                    ends.contains(&found.end),
                    "a possible end from {start}: {label}"
                );
                if !reference::repeats_empty(&node) {
                    assert_eq!(
                        Some(found.end),
                        reference::first_end(&node, text, leftmost),
                        "the preferred end from {start}: {label}"
                    );
                }
            }
        }
    }
    is_apart
}

/// Compares 2,500 random patterns and texts, begun from `seed`. Four tests
/// share the 10,000 cases, so that they run at the same time.
fn random_cases(seed: u64) {
    let mut random = Random(seed);
    let (mut compared, mut apart) = (0, 0);
    for _ in 0..625 {
        let pattern = random_pattern(&mut random, 0);
        let options = Options {
            literal: false,
            ignore_case: random.below(4) == 0,
            whole_words: random.below(6) == 0,
        };
        for _ in 0..4 {
            let length = random.below(11);
            let text: String = (0..length).map(|_| random.pick(TEXT)).collect();
            apart += usize::from(compare(&pattern, options, &text));
            compared += 1;
        }
    }
    assert_eq!(compared, 2_500);
    assert!(apart > 200, "{apart} texts had their lines searched apart");
}

#[test]
fn random_patterns_match_as_the_slow_matchers_do() {
    random_cases(0x1234_5678_9ABC_DEF1);
}

#[test]
fn random_patterns_match_as_the_slow_matchers_do_second_part() {
    random_cases(0x0FED_CBA9_8765_4321);
}

#[test]
fn random_patterns_match_as_the_slow_matchers_do_third_part() {
    random_cases(0x5555_1234_AAAA_4321);
}

#[test]
fn random_patterns_match_as_the_slow_matchers_do_fourth_part() {
    random_cases(0x7E57_0004_7E57_0004);
}
