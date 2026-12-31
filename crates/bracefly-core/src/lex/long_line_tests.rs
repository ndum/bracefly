//! Tests of the lexers with long lines of anything, as nobody writes them, but as a file from
//! somewhere can have them: the window lexes what it shows again for every frame, so a line
//! takes its time by its length and not by the square of it.

use std::time::{Duration, Instant};

use super::tests::PIECES;
use super::{State, lex_line};
use crate::lang::{BUILT_IN, Language};
use crate::testing::Random;

/// What the other tests have no piece for: characters of every length, names of types, and
/// more of what begins something.
const MORE: [&str; 73] = [
    "\u{A0} ",
    "\u{3000}\t",
    "\u{2003}",
    "::\u{E4}",
    "a::",
    "\\ref[",
    "\\ref{",
    "a",
    "\u{E4}",
    "\u{65E5}",
    "\u{1F600}",
    ".",
    "\u{E4}.",
    ".\u{65E5}",
    " ",
    "\t",
    "\r",
    "e\u{301}",
    "\u{0}",
    "Xy",
    ".Xy",
    " Xy",
    "Xy(",
    "Xy<",
    "*",
    "[]",
    "- ",
    "pub(",
    "-(",
    "- (",
    "a(",
    "a<",
    "a::<",
    "a ",
    "a:",
    "a: ",
    "a=",
    "a = ",
    "a.",
    "(a) ",
    "'a",
    "'a'",
    "\"a\"",
    "/a/",
    "=\"",
    "='",
    "<a ",
    "<a b=",
    "<a>",
    "@a",
    "@@",
    "$",
    "$a",
    "#a",
    "&a",
    "~a",
    "~(",
    "|a|",
    "%a%",
    "!a!",
    "\\begin{",
    "\\begin",
    "\\usepackage[",
    "\\a",
    "if ",
    "else ",
    "operator",
    "template<",
    "struct ",
    "type ",
    "where ",
    "{",
    "}",
];

/// The pieces of lines, one after another.
pub(crate) fn piece(number: usize) -> &'static str {
    PIECES
        .get(number)
        .copied()
        .unwrap_or_else(|| MORE[number - PIECES.len()])
}

pub(crate) const ALL: usize = PIECES.len() + MORE.len();

/// `piece` again and again, for about `length` bytes.
pub(crate) fn long(piece: &str, length: usize) -> String {
    piece.repeat(length / piece.len() + 1)
}

/// Lexes `line` in `language` behind a line that left `state`, and returns how long that took.
fn lexed(language: Language, line: &str, mut state: State) -> Duration {
    let mut tokens = Vec::new();
    let begun = Instant::now();
    lex_line(language, line, &mut state, &mut tokens);
    let taken = begun.elapsed();
    for token in &tokens {
        assert!(line.is_char_boundary(token.start), "{language:?} {line:?}");
    }
    taken
}

/// The lexers look some way ahead and back, and where that way ends can be anywhere in a
/// character.
#[test]
fn no_lexer_panics_on_a_long_run_of_anything() {
    let runs = ["\u{E4}", "\u{65E5}", "\u{1F600}"].map(|wide| long(wide, 300));
    for language in BUILT_IN {
        for number in 0..ALL {
            for run in &runs {
                let line = format!("{run}{}{run}", piece(number));
                lexed(language, &line, State::default());
            }
        }
    }
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    for language in BUILT_IN {
        for _ in 0..100 {
            let run = |random: &mut Random| {
                let length = [1, 10, 130, 300][random.below(4)];
                long(piece(random.below(ALL)), length)
            };
            let line: String = (0..=random.below(3)).map(|_| run(&mut random)).collect();
            lexed(language, &line, State::default());
        }
    }
}

/// Each of these lines once took a time that grew with the square of its length: something in
/// it was looked for up to the end of the line, again and again.
#[test]
fn a_line_takes_its_time_by_its_length() {
    let of_string = [
        Language::C,
        Language::Cpp,
        Language::CSharp,
        Language::Dart,
        Language::Go,
        Language::Haskell,
        Language::Hcl,
        Language::Java,
        Language::Kotlin,
        Language::Lua,
        Language::Python,
        Language::Swift,
        Language::Zig,
    ];
    let strings = of_string.map(|language| (language, "", "\"", "\\"));
    let others = [
        (Language::Batch, "", ")", "a"),
        (Language::JavaScript, "\"", "\\u{", "a"),
        (Language::Latex, "", "\\begin{", "a"),
        (Language::Latex, "", "\\usepackage[", "a"),
        (Language::Less, "", "@", "-"),
        (Language::ObjectiveC, "-", " ", "a "),
        (Language::PowerShell, "", "@\"", " "),
        (Language::Python, "\"", "\\N{", "a"),
        (Language::Go, "", "\u{A0} ", "\u{A0} "),
        (Language::PowerShell, "", "\u{3000}\t", "\u{A0} "),
        (Language::Ruby, "", "\u{A0} ", "\u{A0} "),
        (Language::Rust, "", "pub(", "\u{1F600}"),
        (Language::Rust, "\"", "\\u{", "a"),
    ];
    for (language, begin, first, second) in strings.into_iter().chain(others) {
        let time = |length: usize| {
            let line = begin.to_owned() + &long(first, length / 2) + &long(second, length / 2);
            let taken = (0..3).map(|_| lexed(language, &line, State::default()));
            taken.min().unwrap_or_default()
        };
        // Four times as long takes four times the time, and not sixteen times. Other work of
        // the computer comes in between, but not every time.
        let is_right = (0..20).any(|_| time(24_000) < time(6_000) * 8);
        assert!(is_right, "{language:?} {begin:?} {first:?} {second:?}");
    }
}

/// What a line can begin with.
const BEGINNINGS: [&str; 24] = [
    "", "-", "- (", "+ ", "@", "@a ", "#", "#define ", "<", "<a ", "</", "\"", "'", "`", "/*",
    "//", "(", "[", "{", "a ", "a: ", "a(", "\t", "::",
];

/// Measures lines of one thing again and again, and of two of them behind some beginning, and
/// tells the worst of each language. It runs with `--ignored --nocapture` and its name, best
/// in a fast build; `BRACEFLY_LANGUAGE` can name one language.
#[test]
#[ignore = "it measures"]
fn how_long_a_long_line_takes() {
    let only = std::env::var("BRACEFLY_LANGUAGE").unwrap_or_default();
    let languages = BUILT_IN.into_iter();
    let languages = languages.filter(|language| only.is_empty() || format!("{language:?}") == only);
    std::thread::scope(|scope| {
        for language in languages {
            scope.spawn(move || {
                for (taken, less, [begin, first, second]) in worst(language) {
                    let grows = taken / less;
                    println!(
                        "{taken:7.2} ms x{grows:4.1} {language:?} {begin:?} {first:?} {second:?}"
                    );
                }
            });
        }
    });
}

/// The same for the lines in the variable `BRACEFLY_LINES`, each with its language, its
/// beginning and its two pieces, all with a bar between them.
#[test]
#[ignore = "it measures"]
fn how_long_this_long_line_takes() {
    let lines = std::env::var("BRACEFLY_LINES").expect("lines");
    for line in lines.lines() {
        let [name, begin, first, second] = line.split('|').collect::<Vec<_>>()[..] else {
            panic!("{line:?}");
        };
        let language = BUILT_IN.into_iter().find(|own| format!("{own:?}") == name);
        let language = language.expect("a language");
        let times = [5_000, 10_000, 20_000, 40_000].map(|length| {
            let line = begin.to_owned() + &long(first, length / 2) + &long(second, length / 2);
            let taken = (0..9).map(|_| lexed(language, &line, State::default()));
            taken.min().unwrap_or_default().as_secs_f64() * 1000.0
        });
        println!("{times:6.2?} {line}");
    }
}

/// The slowest lines of 20,000 bytes, each with the time of a fourth of it, which is a fourth
/// where the time grows with the length alone.
fn worst(language: Language) -> Vec<(f64, f64, [&'static str; 3])> {
    const SHORT: usize = 1_500;
    let line = |begin: &str, first: usize, second: usize, length: usize| {
        begin.to_owned() + &long(piece(first), length / 2) + &long(piece(second), length / 2)
    };
    let time = |line: &str| {
        let taken = (0..3).map(|_| lexed(language, line, State::default()));
        taken.min().unwrap_or_default().as_secs_f64() * 1000.0
    };
    let mut found = Vec::new();
    for begin in BEGINNINGS {
        for first in 0..ALL {
            for second in 0..ALL {
                // One that takes its time by its length takes far less.
                let is_fast = |line: &str| lexed(language, line, State::default()).as_micros() < 60;
                if is_fast(&line(begin, first, second, SHORT)) {
                    continue;
                }
                let taken = time(&line(begin, first, second, 20_000));
                let less = time(&line(begin, first, second, 5_000));
                if taken > 2.0 {
                    found.push((taken, less, [begin, piece(first), piece(second)]));
                }
            }
        }
    }
    found.sort_by(|(one, ..), (other, ..)| other.total_cmp(one));
    found.truncate(60);
    found
}
