//! Formatting JSON, with comments or without, which the editor does by itself:
//! only the blanks between the tokens change, and a comma goes before a comment
//! that stood between it and its entry. The text is taken apart into its
//! tokens, whose order is checked, and written again.
//!
//! A list or an object that its writer put on one line stays there as long as
//! that does not get too long; everything else has a line for each entry. A
//! text that is a single line altogether, as programs send it, is opened up but
//! for its short lists of plain values. One empty line between two entries
//! stays, and so do comments behind an entry or above it.

use crate::ui::Language;

/// The longest line of a list or an object that stays on one line, in
/// characters.
const WIDEST: usize = 100;

/// How many times as long as before a text can get: one with thousands of
/// brackets in each other would take all the memory with its indentation.
const GROWTH: usize = 20;

/// What is wrong with a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fault {
    /// Here a value has to stand, or a name, a colon, a comma.
    Value,
    Name,
    Colon,
    Comma,
    /// A bracket closes what is not open.
    Bracket,
    /// One is never closed, or a text, or a comment.
    Open,
    Text,
    Comment,
    /// Something stands behind the end.
    Second,
    /// Too many brackets stand in each other.
    Deep,
}

impl Fault {
    /// What it is, as a sentence without its end.
    pub(crate) fn text(self, language: Language) -> String {
        let (english, german) = match self {
            Self::Value => ("value expected", "Wert erwartet"),
            Self::Name => ("name expected", "Name erwartet"),
            Self::Colon => ("colon expected", "Doppelpunkt erwartet"),
            Self::Comma => ("comma expected", "Komma erwartet"),
            Self::Bracket => (
                "unexpected closing bracket",
                "unerwartete schließende Klammer",
            ),
            Self::Open => ("closing bracket missing", "schließende Klammer fehlt"),
            Self::Text => ("unterminated string", "Zeichenkette nicht abgeschlossen"),
            Self::Comment => ("unterminated comment", "Kommentar nicht abgeschlossen"),
            Self::Second => (
                "unexpected content after the end",
                "unerwarteter Inhalt nach dem Ende",
            ),
            Self::Deep => ("nesting too deep", "zu tief verschachtelt"),
        };
        language.pick(english, german).into_owned()
    }
}

/// A fault with the byte where it is.
pub(crate) type Found = (Fault, usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// `{` or `[`.
    Open,
    /// `}` or `]`.
    Close,
    Comma,
    Colon,
    /// A text, a number or a word.
    Plain,
    /// A comment to the end of its line, and one between two marks.
    LineComment,
    BlockComment,
}

impl Kind {
    const fn is_comment(self) -> bool {
        matches!(self, Self::LineComment | Self::BlockComment)
    }
}

/// A part of the text. A large text has millions of them, so their places are
/// kept short.
#[derive(Clone, Copy, Debug)]
struct Token {
    kind: Kind,
    /// How many lines end between the token before and this one, two at the
    /// most.
    breaks: u8,
    /// Whether it opens what may stay on one line.
    is_short: bool,
    start: u32,
    end: u32,
    /// Of what opens, the number of the token that closes it.
    partner: u32,
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "no longer text is formatted"
)]
const fn short(place: usize) -> u32 {
    place as u32
}

/// Takes `text` apart.
///
/// # Errors
///
/// The first text or comment without an end.
fn tokens(text: &str) -> Result<Vec<Token>, Found> {
    let mut tokens: Vec<Token> = Vec::new();
    let (mut at, mut breaks) = (0, 0_u8);
    while let Some(first) = text[at..].chars().next() {
        let rest = &text[at..];
        if first == '\n' {
            breaks = (breaks + 1).min(2);
        }
        if first.is_whitespace() || first == '\u{FEFF}' {
            at += first.len_utf8();
            continue;
        }
        let (kind, length) = match first {
            '{' | '[' => (Kind::Open, 1),
            '}' | ']' => (Kind::Close, 1),
            ',' => (Kind::Comma, 1),
            ':' => (Kind::Colon, 1),
            '"' | '\'' => (Kind::Plain, quoted(rest).ok_or((Fault::Text, at))?),
            _ if rest.starts_with("//") => {
                let line = rest.split('\n').next().unwrap_or(rest);
                (Kind::LineComment, line.trim_end().len())
            }
            _ if rest.starts_with("/*") => {
                let length = rest[2..].find("*/").ok_or((Fault::Comment, at))?;
                (Kind::BlockComment, length + 4)
            }
            _ => (Kind::Plain, word(rest)),
        };
        let token = Token {
            kind,
            breaks,
            is_short: false,
            start: short(at),
            end: short(at + length),
            partner: 0,
        };
        // A comma belongs to its entry and not behind the comment there. Where another
        // one stands before the comments, this one is wrong and stays where it is.
        let comments = tokens
            .iter()
            .rev()
            .take_while(|token| kind == Kind::Comma && token.kind.is_comment());
        let before = tokens.len() - comments.count();
        let is_second = before > 0 && tokens[before - 1].kind == Kind::Comma;
        let place = if is_second { tokens.len() } else { before };
        tokens.insert(place, token);
        at += length;
        breaks = 0;
    }
    Ok(tokens)
}

/// How long the text in quotation marks is that `rest` begins with; `None` when
/// its line ends before it does.
fn quoted(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    let mut at = 1;
    loop {
        match *bytes.get(at)? {
            b'\n' => return None,
            b'\\' => at += 2,
            byte if byte == bytes[0] => return Some(at + 1),
            _ => at += 1,
        }
    }
}

/// How long the number or the word is that `rest` begins with.
fn word(rest: &str) -> usize {
    let is_end = |(at, sign): &(usize, char)| {
        let is_comment = || rest[*at..].starts_with("//") || rest[*at..].starts_with("/*");
        sign.is_whitespace() || ",:{}[]\"'".contains(*sign) || *sign == '/' && is_comment()
    };
    let end = rest.char_indices().find(is_end);
    end.map_or(rest.len(), |(end, _)| end)
}

/// What has to come next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    Value,
    /// A value of a list, or its end.
    Entry,
    /// A name in an object, or its end.
    Name,
    Colon,
    /// A comma, or the end of what is open.
    Comma,
}

/// Checks the order of `tokens`, which are those of `text`, gives what opens
/// its partner, and finds out what may stay on one line.
///
/// # Errors
///
/// The first token that has no place there.
fn check(text: &str, tokens: &mut [Token]) -> Result<(), Found> {
    let sign = |token: &Token| text.as_bytes()[token.start as usize];
    let mut open: Vec<usize> = Vec::new();
    let mut next = Next::Value;
    let has_one_line = tokens.iter().skip(1).all(|token| token.breaks == 0);
    for index in 0..tokens.len() {
        let token = tokens[index];
        let is_list = open.last().map(|&last| sign(&tokens[last]) == b'[');
        // What has a line of its own keeps everything around it open, and so
        // does what holds more than plain values in a text of one line.
        let is_container = has_one_line && token.kind == Kind::Open;
        if token.breaks > 0 || token.kind == Kind::LineComment || is_container {
            let around = open.iter().rev();
            let short = around.take_while(|&&around| tokens[around].is_short);
            for around in short.copied().collect::<Vec<_>>() {
                tokens[around].is_short = false;
            }
        }
        next = match (token.kind, next) {
            (Kind::LineComment | Kind::BlockComment, _) => next,
            (Kind::Open, Next::Value | Next::Entry) => {
                let is_list = sign(&token) == b'[';
                tokens[index].is_short = is_list || !has_one_line;
                open.push(index);
                if is_list { Next::Entry } else { Next::Name }
            }
            (Kind::Plain, Next::Value | Next::Entry) => Next::Comma,
            (Kind::Plain, Next::Name) => Next::Colon,
            (Kind::Colon, Next::Colon) => Next::Value,
            (Kind::Comma, Next::Comma) if is_list.is_some() => {
                if is_list == Some(true) {
                    Next::Entry
                } else {
                    Next::Name
                }
            }
            (Kind::Close, _) if is_list != Some(sign(&token) == b']') => {
                return Err((Fault::Bracket, token.start as usize));
            }
            (Kind::Close, Next::Entry | Next::Name | Next::Comma) => {
                if let Some(last) = open.pop() {
                    tokens[last].partner = short(index);
                }
                Next::Comma
            }
            _ => {
                let fault = match next {
                    Next::Value | Next::Entry => Fault::Value,
                    Next::Name => Fault::Name,
                    Next::Colon => Fault::Colon,
                    Next::Comma if open.is_empty() => Fault::Second,
                    Next::Comma => Fault::Comma,
                };
                return Err((fault, token.start as usize));
            }
        };
    }
    open.last().map_or(Ok(()), |&last| {
        Err((Fault::Open, tokens[last].start as usize))
    })
}

/// What stands between two tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gap {
    None,
    Space,
    Line,
    /// A new line after an empty one.
    EmptyLine,
}

/// What stands before `token`, which follows `before`; with `is_on_line` in
/// something that has one line. `sign` gives the first byte of a token.
fn gap(before: &Token, token: &Token, is_on_line: bool, sign: impl Fn(&Token) -> u8) -> Gap {
    let line = if token.breaks > 1 {
        Gap::EmptyLine
    } else {
        Gap::Line
    };
    match (before.kind, token.kind) {
        (Kind::LineComment, Kind::Close) => Gap::Line,
        (Kind::LineComment, _) => line,
        (_, Kind::Comma | Kind::Colon) | (Kind::Open, Kind::Close) => Gap::None,
        (Kind::Open, _) if is_on_line && sign(before) == b'[' => Gap::None,
        (_, Kind::Close) if is_on_line && sign(token) == b']' => Gap::None,
        (Kind::Colon, _) => Gap::Space,
        _ if is_on_line => Gap::Space,
        // A comment stays behind its entry, and so does what follows one there.
        (_, Kind::LineComment | Kind::BlockComment) if token.breaks == 0 => Gap::Space,
        (Kind::BlockComment, Kind::Plain | Kind::Open) if token.breaks == 0 => Gap::Space,
        (Kind::Open, _) | (_, Kind::Close) => Gap::Line,
        _ => line,
    }
}

/// `text` with every level indented by one more `level`, of `cells` cells.
///
/// # Errors
///
/// What is wrong in it, and where.
pub(crate) fn formatted(text: &str, level: &str, cells: usize) -> Result<String, Found> {
    let mut tokens = tokens(text)?;
    check(text, &mut tokens)?;
    let of = |token: &Token| &text[token.start as usize..token.end as usize];
    let sign = |token: &Token| text.as_bytes()[token.start as usize];
    // How wide all tokens up to each one are on one line, with the spaces
    // between them.
    let mut whole = 0;
    let widths = tokens.iter().map(|token| {
        whole += match token.kind {
            Kind::Comma | Kind::Colon => 2,
            Kind::Open | Kind::Close if matches!(sign(token), b'{' | b'}') => 2,
            Kind::Open | Kind::Close => 1,
            Kind::Plain => of(token).chars().count(),
            Kind::LineComment | Kind::BlockComment => of(token).chars().count() + 1,
        };
        whole
    });
    let widths: Vec<usize> = widths.collect();
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    let most = GROWTH * (text.len() + (1 << 16));
    let (mut depth, mut column) = (0, 0);
    // The end of what has one line.
    let mut line_end = None;
    for (index, token) in tokens.iter().enumerate() {
        if token.kind == Kind::Close && line_end.is_none() {
            depth -= 1;
        }
        if out.len() + depth * level.len() > most {
            return Err((Fault::Deep, token.start as usize));
        }
        let before = index.checked_sub(1).map(|before| &tokens[before]);
        let gap = before.map_or(Gap::None, |before| {
            gap(before, token, line_end.is_some(), sign)
        });
        match gap {
            Gap::None => {}
            Gap::Space => {
                out.push(' ');
                column += 1;
            }
            Gap::Line | Gap::EmptyLine => {
                out.push_str(if gap == Gap::Line { "\n" } else { "\n\n" });
                out.extend(std::iter::repeat_n(level, depth));
                column = depth * cells;
            }
        }
        let shown = of(token);
        if token.kind == Kind::Open && line_end.is_none() {
            let end = token.partner as usize;
            let width = widths[end] - index.checked_sub(1).map_or(0, |before| widths[before]);
            let comma = tokens.get(end + 1).filter(|next| next.kind == Kind::Comma);
            let last = column + width + usize::from(comma.is_some());
            if end == index + 1 || token.is_short && last <= WIDEST {
                line_end = Some(end);
            } else {
                depth += 1;
            }
        }
        out.push_str(shown);
        // A comment can have several lines.
        let last = shown.rsplit('\n').next().unwrap_or(shown);
        let is_all = last.len() == shown.len();
        column = last.chars().count() + if is_all { column } else { 0 };
        if line_end == Some(index) {
            line_end = None;
        }
    }
    if !out.is_empty() {
        out.push('\n');
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::{Fault, formatted};
    use crate::json::Json;
    use crate::testing::Random;
    use crate::ui::Language;

    /// `text` with two spaces for a level; the result formatted again stays as
    /// it is.
    fn pretty(text: &str) -> String {
        let once = formatted(text, "  ", 2).expect("JSON");
        assert_eq!(formatted(&once, "  ", 2).as_ref(), Ok(&once), "{text}");
        once
    }

    #[test]
    fn a_text_of_one_line_is_opened_up_but_for_short_lists() {
        assert_eq!(
            pretty(r#"{"a":1,"b":{"c":[1,2,3],"d":[{"x":null}],"e":{},"f":[]}}"#),
            "{\n  \"a\": 1,\n  \"b\": {\n    \"c\": [1, 2, 3],\n    \"d\": [\n      {\n        \
             \"x\": null\n      }\n    ],\n    \"e\": {},\n    \"f\": []\n  }\n}\n"
        );
        assert_eq!(pretty("[1,2]"), "[1, 2]\n");
        assert_eq!(pretty(" true "), "true\n");
        assert_eq!(pretty("  \n"), "");
        // A list that gets too long has a line for each value.
        let long = |last: &str| format!("[{},{last}]", ["12345678"; 9].join(","));
        assert_eq!(pretty(&long("12345678")).len(), 101);
        assert_eq!(pretty(&long("123456789")).lines().count(), 12);
    }

    #[test]
    fn what_stands_on_one_line_stays_there_as_long_as_it_fits() {
        let text = "{\n    \"files\":[ \"dist\" ],\n  \"x\": {\"a\":1,\"b\":[ ]},\n\n\n\"y\":[\n1,2],\"z\":3}";
        let expected = "{\n  \"files\": [\"dist\"],\n  \"x\": { \"a\": 1, \"b\": [] },\n\n  \"y\": [\n    1,\n    2\n  ],\n  \"z\": 3\n}\n";
        assert_eq!(pretty(text), expected);
        let long = format!("[\n{{\"a\": \"{}\"}}\n]", "x".repeat(100));
        assert_eq!(pretty(&long).lines().count(), 5);
        // The comma behind it has room as well.
        for (length, lines) in [(86, 3), (87, 5)] {
            let text = format!("[\n{{\"a\": \"{}\"}},\n1]", "x".repeat(length));
            assert_eq!(pretty(&text).lines().count(), lines + 1, "{length}");
        }
    }

    #[test]
    fn comments_stay_where_they_are() {
        let text = "// first\n{ // of it\n\"a\":1 // one\n,\n\n// above\n\"b\" : /* in */ 2, /* behind */\n\"c\":[1,/* two */2],\n/* last\n   line */\n}\n// end";
        let expected = "// first\n{ // of it\n  \"a\": 1, // one\n\n  // above\n  \"b\": /* in */ 2, /* behind */\n  \"c\": [1, /* two */ 2],\n  /* last\n   line */\n}\n// end\n";
        assert_eq!(pretty(text), expected);
        // Nothing may follow one on its line.
        assert_eq!(pretty("[1, // x\n2]"), "[\n  1, // x\n  2\n]\n");
        assert_eq!(pretty("[ // x\n]"), "[ // x\n]\n");
        assert_eq!(pretty("[/* x */]"), "[/* x */]\n");
        assert_eq!(pretty("// a\n\n\n// b"), "// a\n\n// b\n");
    }

    #[test]
    fn what_is_more_than_json_is_kept() {
        // A last comma, other quotation marks, names without any.
        assert_eq!(pretty("[\n1,\n]"), "[\n  1,\n]\n");
        assert_eq!(pretty("[1,]"), "[1,]\n");
        assert_eq!(
            pretty("{\na:'x\\'y',b:-.5e3/**/}"),
            "{\n  a: 'x\\'y',\n  b: -.5e3 /**/\n}\n"
        );
        assert_eq!(
            formatted("{\"a\":1}", "\t", 4).as_deref(),
            Ok("{\n\t\"a\": 1\n}\n")
        );
        assert_eq!(pretty("{\r\n\"a\":1\r\n}\r\n"), "{\n  \"a\": 1\n}\n");
    }

    #[test]
    fn the_place_of_a_fault_is_told() {
        for (text, fault, at) in [
            ("{\"a\" 1}", Fault::Colon, 5),
            ("{\"a\": 1 \"b\": 2}", Fault::Comma, 8),
            ("{\"a\":}", Fault::Value, 5),
            ("{\"a\"}", Fault::Colon, 4),
            ("{,}", Fault::Name, 1),
            ("{[1]: 2}", Fault::Name, 1),
            ("[1,,2]", Fault::Value, 3),
            ("[1}", Fault::Bracket, 2),
            ("]", Fault::Bracket, 0),
            ("{\"a\": [1, 2", Fault::Open, 6),
            ("[\"a\n\"]", Fault::Text, 1),
            ("[\"a", Fault::Text, 1),
            ("[\"a\\", Fault::Text, 1),
            ("/* x", Fault::Comment, 0),
            ("{}\n{}", Fault::Second, 3),
            ("1, 2", Fault::Second, 1),
            (":", Fault::Value, 0),
        ] {
            assert_eq!(formatted(text, "  ", 2), Err((fault, at)), "{text}");
            assert!(!fault.text(Language::SwissGerman).contains('\u{DF}'));
        }
    }

    /// Each comma would go before all the comments that stand before it.
    #[test]
    fn commas_and_comments_in_a_row_take_no_time() {
        let text = format!("[1{}]", "/**/,".repeat(200_000));
        assert_eq!(formatted(&text, "  ", 2), Err((Fault::Value, 11)));
        // One comma goes to its entry, over any number of comments.
        let text = format!("[1{}, 2]", "/**/".repeat(3));
        assert_eq!(pretty(&text), "[1, /**/ /**/ /**/ 2]\n");
    }

    #[test]
    fn brackets_in_each_other_end_before_the_memory_does() {
        let nested = |deep: usize| format!("{}\n1{}", "[".repeat(deep), "]".repeat(deep));
        assert_eq!(pretty(&nested(500)).lines().count(), 1001);
        let (fault, at) = formatted(&nested(2_000_000), "  ", 2).expect_err("too deep");
        assert_eq!(fault, Fault::Deep);
        assert!(at > 1000);
    }

    /// A random value, written with random blanks.
    fn value(random: &mut Random, depth: usize, out: &mut String) {
        let blank = |random: &mut Random, out: &mut String| {
            out.push_str(random.pick(&["", "", " ", "\n", "\n\n\n", "\t"]));
        };
        blank(random, out);
        match random.below(if depth == 0 { 5 } else { 7 }) {
            0 => out.push_str("null"),
            1 => out.push_str("true"),
            2 => out.push_str("-12.5"),
            3 => out.push('7'),
            4 => out.push_str(r#""a \"b\" [,]: {ö} // no""#),
            kind => {
                let is_list = kind == 5;
                out.push(if is_list { '[' } else { '{' });
                for index in 0..random.below(5) {
                    if index > 0 {
                        out.push(',');
                    }
                    blank(random, out);
                    if !is_list {
                        let _ = write!(out, "\"n{index}\"");
                        blank(random, out);
                        out.push(':');
                    }
                    value(random, depth - 1, out);
                }
                blank(random, out);
                out.push(if is_list { ']' } else { '}' });
            }
        }
        blank(random, out);
    }

    #[test]
    fn random_texts_mean_the_same_afterwards() {
        let mut random = Random(0x1501_1234_5678_9ABC);
        for _ in 0..2000 {
            let mut text = String::new();
            value(&mut random, 4, &mut text);
            let new = pretty(&text);
            assert_eq!(Json::read(&new), Json::read(&text), "{text}");
            assert!(Json::read(&text).is_some());
        }
    }
}
