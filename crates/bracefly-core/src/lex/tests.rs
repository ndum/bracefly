//! Tests of the lexers and of the line states.

use super::{Highlight, Limits, State, Token, lex_line};
use crate::lang::Language;
use crate::rope::Rope;
use crate::testing::Random;
use crate::theme::TokenKind;

/// The kinds of `line`'s bytes as letters: t text, c comment, k keyword,
/// s string, n number, p property, f function, m metadata, y type, l call.
pub(super) fn kinds(tokens: &[Token], line: &str) -> String {
    let mut out = String::new();
    let mut kind = TokenKind::Text;
    let mut next = 0;
    for (at, _) in line.char_indices() {
        while next < tokens.len() && tokens[next].start <= at {
            kind = tokens[next].kind;
            next += 1;
        }
        out.push(match kind {
            TokenKind::Text => 't',
            TokenKind::Comment => 'c',
            TokenKind::Keyword => 'k',
            TokenKind::String => 's',
            TokenKind::Number => 'n',
            TokenKind::Property => 'p',
            TokenKind::Function => 'f',
            TokenKind::Metadata => 'm',
            TokenKind::Type => 'y',
            TokenKind::Call => 'l',
        });
    }
    out
}

/// The kinds of each line of `text` in `language`, lexed one after another.
fn lex_all(language: Language, text: &str) -> Vec<String> {
    let mut state = State::default();
    text.lines()
        .map(|line| {
            let mut tokens = Vec::new();
            lex_line(language, line, &mut state, &mut tokens);
            kinds(&tokens, line)
        })
        .collect()
}

#[test]
fn json_tells_keys_strings_escapes_numbers_keywords_and_comments_apart() {
    let lines = lex_all(
        Language::Json,
        "{\"key\": \"va\\\"l\", \"n\": -1.5e3, \"b\": true, // note\n  /* a\n  b */ null\n}",
    );
    assert_eq!(
        lines[0],
        "tppppptt\
         ssskkss\
         ttpppttnnnnnn\
         ttpppttkkkk\
         ttccccccc"
    );
    assert_eq!(lines[1], "ttcccc");
    assert_eq!(lines[2], "cccccctkkkk");
    assert_eq!(lines[3], "t");
}

#[test]
fn a_key_in_quotes_is_a_string_for_the_helpers() {
    for (language, line, expected) in [
        (Language::Json, "{\"a\\tb\": 1}", "tsskksst tn t"),
        (Language::Yaml, "\"a\\tb\": 'c'", "sskksstt sss"),
        (Language::Yaml, "key: 'c'", "ppptt sss"),
        (Language::Toml, "\"a b\" = 1", "sssss ttt n"),
        (Language::Toml, "key = 1", "ppp ttt n"),
    ] {
        let (rope, highlight) = prepared(language, line);
        let tokens = highlight.lex_from(&rope, 0, &mut State::default());
        assert_eq!(kinds(&tokens, line), expected.replace(' ', ""), "{line}");
    }
}

#[test]
fn plain_text_has_no_tokens() {
    assert_eq!(lex_all(Language::PlainText, "a \"b\" 1"), ["ttttttt"]);
}

/// The text of `rope` and its highlight, prepared to the end.
fn prepared(language: Language, text: &str) -> (Rope, Highlight) {
    let rope = Rope::from(text);
    let mut highlight = Highlight::new(language);
    highlight.prepare(&rope, rope.len_lines());
    (rope, highlight)
}

fn line_kinds(highlight: &Highlight, rope: &Rope, line: usize) -> String {
    let mut tokens = Vec::new();
    highlight.tokens(rope, line, &mut tokens);
    let text: String = rope.chunks(rope.line_range(line)).collect();
    kinds(&tokens, text.trim_end_matches('\n'))
}

#[test]
fn an_edit_relexes_from_its_line_and_stops_where_the_states_meet_again() {
    let text: String = (0..100).map(|n| format!("{{\"k{n}\": {n}}}\n")).collect();
    let (mut rope, mut highlight) = prepared(Language::Json, &text);
    assert_eq!(highlight.lexed, 100);
    // An edit inside line 10 changes no state: lexing stops after it.
    let at = rope.line_to_byte(10) + 1;
    let old_lines = rope.len_lines();
    rope.insert(at, "\"x\": 1, ");
    highlight.edited(&rope, at, 8, old_lines);
    highlight.lexed = 0;
    highlight.prepare(&rope, 100);
    assert_eq!(highlight.lexed, 1);
    assert_eq!(line_kinds(&highlight, &rope, 10), "tpppttnttpppppttnnt");
    // A block comment opened at line 20 colours the lines after it, up to
    // the line that closes it, and lexing stops after that one.
    let at = rope.line_to_byte(20);
    let old_lines = rope.len_lines();
    rope.insert(at, "/*\n");
    highlight.edited(&rope, at, 3, old_lines);
    let at = rope.line_to_byte(26);
    let old_lines = rope.len_lines();
    rope.insert(at, "*/\n");
    highlight.edited(&rope, at, 3, old_lines);
    highlight.lexed = 0;
    highlight.prepare(&rope, rope.len_lines());
    assert!(highlight.lexed < 10, "lexed {} lines", highlight.lexed);
    assert_eq!(line_kinds(&highlight, &rope, 23), "ccccccccccc");
    assert_eq!(line_kinds(&highlight, &rope, 27), "tpppppttnnt");
    assert_eq!(line_kinds(&highlight, &rope, 90), "tpppppttnnt");
}

#[test]
fn a_line_above_the_limit_is_not_read_and_passes_its_state_on() {
    let limit = Limits::default().line;
    let long = format!("/*{}", "a".repeat(limit - 1));
    let (rope, highlight) = prepared(Language::Json, &format!("{long}\n1\n"));
    assert_eq!(
        line_kinds(&highlight, &rope, 0)
            .chars()
            .filter(|kind| *kind != 't')
            .count(),
        0
    );
    // The comment opened in the long line does not reach the next one.
    assert_eq!(line_kinds(&highlight, &rope, 1), "n");
    // One character less, and the line is read, also when it has more bytes.
    let short = &long[..limit];
    for line in [short.to_owned(), short.replace('a', "ä")] {
        let (rope, highlight) = prepared(Language::Json, &format!("{line}\n1\n"));
        assert!(line_kinds(&highlight, &rope, 0).starts_with("ccc"));
        assert_eq!(line_kinds(&highlight, &rope, 1), "c");
    }
}

#[test]
fn other_limits_count_at_once() {
    let (rope, mut highlight) = prepared(Language::Json, "/* aaaaa\n1 2\n");
    let usual = Limits::default();
    let cases = [
        (usual, "cccccccc", "ccc", true),
        (Limits { line: 5, ..usual }, "tttttttt", "ntn", true),
        (Limits { text: 13, ..usual }, "cccccccc", "ccc", true),
        (Limits { text: 12, ..usual }, "tttttttt", "ttt", false),
        (usual, "cccccccc", "ccc", true),
    ];
    for (limits, first, second, has_tokens) in cases {
        highlight.set_limits(limits);
        highlight.prepare(&rope, 2);
        assert_eq!(line_kinds(&highlight, &rope, 0), first, "{limits:?}");
        assert_eq!(line_kinds(&highlight, &rope, 1), second, "{limits:?}");
        assert_eq!(highlight.has_tokens(&rope), has_tokens, "{limits:?}");
    }
    // The same ones leave the states as they are.
    highlight.lexed = 0;
    highlight.set_limits(usual);
    highlight.prepare(&rope, 2);
    assert_eq!(highlight.lexed, 0);
}

#[test]
fn a_change_of_language_forgets_the_states() {
    let (rope, mut highlight) = prepared(Language::Json, "1\n");
    assert_eq!(line_kinds(&highlight, &rope, 0), "n");
    highlight.set_language(Language::PlainText);
    highlight.prepare(&rope, 1);
    assert_eq!(line_kinds(&highlight, &rope, 0), "t");
}

#[test]
fn a_text_without_tokens_keeps_nothing_for_its_lines() {
    let (mut rope, mut highlight) = prepared(Language::Json, &"1\n".repeat(50));
    assert_eq!(highlight.states.bytes(), 51 * 4);
    // Too large, or without a lexer: nothing stays, and no edit adds any.
    let small = Limits {
        text: 10,
        ..Limits::default()
    };
    for language in [Language::Json, Language::PlainText] {
        highlight.set_limits(small);
        highlight.set_language(language);
        highlight.prepare(&rope, 2);
        let old_lines = rope.len_lines();
        rope.insert(0, "/*\n");
        highlight.edited(&rope, 0, 3, old_lines);
        assert_eq!(highlight.states.bytes(), 0, "{language:?}");
        assert_eq!(highlight.state_at(0), None);
        // As soon as it has tokens again, its lines are lexed from the first.
        highlight.set_limits(Limits::default());
        highlight.set_language(Language::Json);
        highlight.prepare(&rope, rope.len_lines());
        assert_eq!(line_kinds(&highlight, &rope, 20), "c");
        rope.remove(0..3);
        highlight.edited(&rope, 0, 0, old_lines + 1);
        highlight.prepare(&rope, rope.len_lines());
        assert_eq!(line_kinds(&highlight, &rope, 20), "n");
    }
}

/// Pieces of text that start, end or nest what the lexers keep track of.
pub(super) const PIECES: &[&str] = &[
    "pub",
    "pub(crate) ",
    "\"",
    "'",
    "`",
    "\\",
    "/",
    "*",
    "<",
    ">",
    "{",
    "}",
    "(",
    ")",
    "[",
    "]",
    "$",
    "#",
    "@",
    "&",
    ";",
    ":",
    "=",
    "-",
    "!",
    "|",
    "~",
    "_",
    ".",
    ",",
    "%",
    "+",
    "?",
    " ",
    "\t",
    "a",
    "Z",
    "0",
    "9",
    "é",
    "漢",
    "😀",
    "<!--",
    "-->",
    "/*",
    "*/",
    "${",
    "$(",
    "$((",
    "))",
    "</script>",
    "<script>",
    "<style>",
    "</style>",
    "---",
    "+++",
    "```",
    "````",
    "~~~",
    "<<EOF",
    "<<-'E'",
    "EOF",
    "r#\"",
    "\"#",
    "fn ",
    "return ",
    "#[",
    "#![",
    " on",
    "style=\"",
    "onclick='",
    "<div",
    "</div>",
    "/>",
    "<>",
    "</>",
    "'''",
    "\"\"\"",
    "| ",
    "> ",
    "- ",
    "1. ",
    "[x](",
    "![",
    "\\u{",
    "\\x4",
    "0x1F",
    "1e-",
    "&amp;",
    "&#",
    "--x:",
    "@media",
    "!important",
    "case ",
    "esac",
    "<?php ",
    "<?=",
    "?>",
    "<<<EOT",
    "<<<'EOT'",
    "EOT",
    "<<~EOF",
    "=begin",
    "=end",
    "__END__",
    "%w[",
    "%(",
    "R\"x(",
    ")x\"",
    "u8'",
    "rb'",
    "f\"",
    "$\"",
    "$@\"",
    "$$\"\"\"",
    "@\"",
    "\"@",
    "@'",
    "'@",
    "#\"",
    "\"#",
    "\\(",
    "\\\"",
    "\\7",
    "\\N{",
    "`n",
    "{{",
    "}}",
    "#{",
    "@{",
    "%{",
    "$$",
    "--",
    "--[[",
    "[=[",
    "]=]",
    "]]",
    "[[",
    "<#",
    "#>",
    "<![CDATA[",
    "]]>",
    "::",
    "->",
    "?.",
    "def ",
    "func ",
    "function ",
    "fun ",
    "class ",
    "import ",
    "x = function(",
    "a <- ",
    "int f(",
    "RUN ",
    "ENV a=",
    "\ta: $(b)",
    "$@",
    "define ",
    "@mixin ",
    "@a:",
    "$a:",
    ".a(",
    " when ",
    "key = ",
    "\\",
];

/// The window asks for the lines in sight with each frame. The tokens of a long one are kept,
/// and they are those of its text as it is.
#[test]
fn the_tokens_of_a_long_line_are_found_once() {
    let long = "let a = \"b\"; ".repeat(100);
    let text = |first: &str| format!("{first}\n{long}\n{long}\nlet a;\n");
    let mut rope = Rope::from(text("let b;").as_str());
    let mut highlight = Highlight::new(Language::Rust);
    let looked = |highlight: &mut Highlight, rope: &Rope| {
        highlight.prepare(rope, 9);
        let mut fresh = Highlight::new(Language::Rust);
        fresh.prepare(rope, 9);
        for line in 0..rope.len_lines() {
            let tokens = |own: &Highlight| {
                let mut tokens = vec![Token {
                    start: 0,
                    kind: TokenKind::Text,
                }];
                own.tokens(rope, line, &mut tokens);
                tokens
            };
            assert_eq!(tokens(highlight), tokens(&fresh), "line {line}");
        }
        highlight.kept.borrow().lexed
    };
    assert_eq!(looked(&mut highlight, &rope), 2);
    assert_eq!(looked(&mut highlight, &rope), 2);
    // One that changes, and all of them where a comment begins above.
    let at = rope.line_to_byte(2) + 4;
    rope.replace(at..at + 1, "c");
    highlight.edited(&rope, at, 1, 5);
    assert_eq!(looked(&mut highlight, &rope), 3);
    rope.replace(0..6, "/* b;");
    highlight.edited(&rope, 0, 5, 5);
    assert_eq!(looked(&mut highlight, &rope), 5);
    highlight.set_language(Language::C);
    highlight.set_language(Language::Rust);
    assert_eq!(looked(&mut highlight, &rope), 2);
}

#[test]
fn no_lexer_panics_on_odd_text_or_states() {
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    for language in crate::lang::BUILT_IN {
        let mut state = State::default();
        for line_number in 0..3_000 {
            let pieces = random.below(30);
            let line: String = (0..pieces)
                .map(|_| PIECES[random.below(PIECES.len())])
                .collect();
            if line_number % 7 == 0 {
                // Any state, not only one a lexer would leave.
                let mut bits = || u32::try_from(random.below(1 << 32)).unwrap_or(0);
                state = State([bits(), bits(), bits(), bits()]);
            }
            let mut tokens = Vec::new();
            lex_line(language, &line, &mut state, &mut tokens);
            for pair in tokens.windows(2) {
                assert!(
                    pair[0].start < pair[1].start,
                    "{language:?} {line:?} {tokens:?}"
                );
            }
            for token in &tokens {
                assert!(token.start < line.len(), "{language:?} {line:?} {tokens:?}");
                assert!(
                    line.is_char_boundary(token.start),
                    "{language:?} {line:?} {tokens:?}"
                );
            }
        }
    }
}

#[test]
fn code_nested_deeper_than_the_slots_turns_into_plain_code() {
    // Markdown in Markdown in Markdown, then HTML: the script inside has no
    // slot left and is coloured as code.
    let text = "`````md\n````md\n```html\n<script>let x = 1;</script>\n```\n````\n`````\n";
    let lines = lex_all(Language::Markdown, text);
    assert_eq!(lines[3], "kkkkkkkksssssssssskkkkkkkkk");
    assert_eq!(lines[6], "kkkkk");
}

/// Asserts the kinds of each line, which stand below it as in [`kinds`].
fn assert_kinds(language: Language, lines: &[(&str, &str)]) {
    let text: Vec<&str> = lines.iter().map(|(line, _)| *line).collect();
    let found = lex_all(language, &text.join("\n"));
    assert_eq!(found.len(), lines.len());
    for ((line, expected), found) in lines.iter().zip(&found) {
        assert_eq!(found, expected, "{line:?} in {text:#?}");
    }
}

#[test]
fn a_code_block_that_begins_behind_a_marker_has_its_language_and_its_end() {
    let list = [
        ("- ```js", "ktkkkkk"),
        ("  let a = 1;", "ttkkktttttnt"),
        ("", ""),
        ("\tlet a;", "tkkkttt"),
        ("  ```", "ttkkk"),
        ("a `b`", "ttsss"),
        ("10. - ~~~~ yaml", "kkktktkkkkkkkkk"),
        ("      a: 1", "ttttttpttn"),
        ("      ~~~", "ttttttttt"),
        ("      ~~~~", "ttttttkkkk"),
        ("a 1", "ttt"),
    ];
    assert_kinds(Language::Markdown, &list);
    let quote = [
        ("> ```json", "ktkkkkkkk"),
        ("> {\"a\": 1}", "kttpppttnt"),
        (">", "k"),
        ("  >[1", "ttktn"),
        ("> ```", "ktkkk"),
        ("> `b`", "ktsss"),
        (">> 1. ```js", "kktkktkkkkk"),
        ("> >    let a;", "ktkttttkkkttt"),
        (">>    ```", "kkttttkkk"),
        ("- > ~~~js", "ktktkkkkk"),
        ("  > var", "ttktkkk"),
    ];
    assert_kinds(Language::Markdown, &quote);
}

/// `&;` is none, and neither is one without its end.
#[test]
fn entities_have_a_name_and_an_end() {
    let text = "a &amp; &; &x &#x41;";
    let kinds = "ttkkkkktttttttkkkkkk";
    for language in [Language::Html, Language::Markdown] {
        assert_eq!(lex_all(language, text), [kinds], "{language:?}");
    }
    let in_jsx = format!("<p>{text}</p>");
    let found = lex_all(Language::JavaScript, &in_jsx);
    assert_eq!(found[0][3..3 + text.len()], *kinds);
}

/// What stands in the brackets behind `pub` belongs to it, and to no other keyword.
#[test]
fn the_brackets_behind_a_visibility_have_its_colour() {
    let lines = [
        ("struct A {", "kkkkkktytt"),
        ("pub(crate) a: u8,", "kkkkkkkkkktpttyyt"),
        ("}", "t"),
        ("pub (a)", "kkktttt"),
        ("pub(crate", "kkktkkkkk"),
        ("if(a) {}", "kktttttt"),
        ("let f: fn(u8);", "kkkttttkktyytt"),
    ];
    assert_kinds(Language::Rust, &lines);
}

/// Nobody knows what stands in it.
#[test]
fn a_code_block_without_a_known_language_has_no_colours() {
    let lines = [
        ("```", "kkk"),
        ("let a = \"1\"; // `b`", "ttttttttttttttttttt"),
        ("# a", "ttt"),
        ("```", "kkk"),
        ("> ~~~ cobol", "ktkkkkkkkkk"),
        ("> MOVE 1 TO A", "ktttttttttttt"),
        ("> ~~~", "ktkkk"),
        ("`let a = 1`", "sssssssssss"),
    ];
    assert_kinds(Language::Markdown, &lines);
}

#[test]
fn a_code_block_ends_with_the_quote_or_the_list_item_around_it() {
    for (opens, inside, after) in [
        ("- ```js", "  var", " var"),
        ("1. ```js", "   var", "  var"),
        ("-\t```js", "    var", "   var"),
        ("> ```js", ">var", "var"),
        ("> ```js", ">var", ""),
        (">> ```js", "> > var", "> var"),
        ("> - ```js", ">   var", ">  var"),
        ("> - ```js", ">   var", "  var"),
        // The blank behind a quote marker belongs to it.
        (">- ```js", ">   var", ">  var"),
    ] {
        let text = format!("{opens}\n{inside}\n{after}\n1\n```js\nvar");
        let lines = lex_all(Language::Markdown, &text);
        assert!(lines[1].ends_with("kkk"), "{text}");
        assert!(!lines[2].contains("kkk"), "{text}");
        assert_eq!(lines[3..], ["t", "kkkkk", "kkk"], "{text}");
    }
    // One on a line of its own goes on until its fence, as before: what is
    // around it is not known.
    let lines = lex_all(Language::Markdown, "- a\n  ```js\nvar\n```\nvar");
    assert_eq!(lines[2..], ["kkk", "kkk", "ttt"]);
}

#[test]
fn quotes_and_list_items_can_stand_one_in_the_other() {
    let lines = [
        ("- - a", "ktktt"),
        ("- > 1. a", "ktktkktt"),
        ("- # Title", "ktkkkkkkk"),
        ("> - * * *", "ktktkkkkk"),
        ("- - -", "kkkkk"),
        ("- ===", "ktttt"),
        ("===", "kkk"),
        ("- [x] ```", "ktkkktttt"),
        ("- [x]```js", "kttttttttt"),
        ("-a", "tt"),
        ("1234567890. a", "ttttttttttttt"),
    ];
    assert_kinds(Language::Markdown, &lines);
    // What looks like the box of a task can begin a link.
    let link = lex_all(Language::Markdown, "[x](a)");
    let item = lex_all(Language::Markdown, "- [x](a)");
    assert_eq!(item[0], format!("kt{}", link[0]));
    let nested = "- ".repeat(9_000) + "a";
    assert_eq!(lex_all(Language::Markdown, &nested)[0].len(), nested.len());
}

#[test]
fn an_attribute_has_its_language_without_quotes_and_on_the_next_line() {
    let lines = [
        (
            "<p style=color:red onclick=go(1) id=a/b>1",
            "kktppppptppppptttttppppppptlltnttpptssskt",
        ),
        ("<p style", "kktppppp"),
        ("  =", "ttt"),
        ("", ""),
        ("  \"margin:0\" onclick", "ttspppppptnstppppppp"),
        ("= 'var", "ttskkk"),
        (" a = 1' title=>1", "tttttnstppppptkt"),
        ("<input disabled", "kkkkkktpppppppp"),
        ("value = 1><b", "ppppptttskkk"),
        (" id=>1", "tpptkt"),
    ];
    assert_kinds(Language::Html, &lines);
    // Once a value is over, what it held makes no other state.
    let after = |line: &str| {
        let mut state = State::default();
        lex_line(Language::Html, line, &mut state, &mut Vec::new());
        state
    };
    assert_eq!(after("<p style=red"), after("<p id=red"));
    assert_ne!(after("<p style="), after("<p id="));
    // The type of a script, too: where it is none of JavaScript the inside
    // stays plain.
    for (attributes, is_javascript) in [
        ("type=module", true),
        ("type\n= module", true),
        ("type=\n'text/javascript\n'", true),
        ("type='\n'", true),
        ("type=text/plain", false),
        ("type\n=\n\"application/json\"", false),
        ("type='\ntext/plain\n'", false),
        ("type=module\ntitle=text/plain", true),
    ] {
        let text = format!("<script {attributes}>\nvar");
        let last = lex_all(Language::Html, &text).pop().expect("a line");
        assert_eq!(last == "kkk", is_javascript, "{text}");
    }
}
