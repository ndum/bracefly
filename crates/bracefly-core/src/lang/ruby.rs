//! Ruby.

use super::blocks::{BEHIND_BRACKETS, Blocks, Line};
use super::definition::{CommentMarks, Definition, Lexer, Run, Usual};
use crate::icons::Drawing;
use crate::lex::code::{
    BARE_CALLS, Capitals, Escape, Grammar, Inside, Keys, PLAIN, Quotes, REGEX, RUBY,
};
use crate::lex::words::words;
use crate::names::Shape;

pub(super) const DEFINITION: Definition = Definition {
    id: "ruby",
    name: "Ruby",
    files: &[
        "brewfile",
        "capfile",
        "fastfile",
        "gemfile",
        "guardfile",
        "podfile",
        "rakefile",
        "vagrantfile",
    ],
    extensions: &["rb", "gemspec", "podspec", "rake", "ru"],
    programs: &["ruby"],
    comments: CommentMarks::HASH,
    quotes: &['"', '\'', '`'],
    level: Usual::Spaces(2),
    blocks: Blocks {
        opens: stays_open,
        ends: &["end", "else", "elsif", "ensure", "in", "rescue", "when"],
        behind: BEHIND_BRACKETS,
        in_brackets: true,
        goes_on: &["case", "when", "in"],
        ..Blocks::NONE
    },
    lexer: Lexer::Shared(&GRAMMAR),
    run: Run::by(&["ruby {file}"]).only(&["rb"]),
    icon: Drawing::Badge("RB", [0xB0_30_38, 0xF2_90_94]),
    shape: Shape {
        library: &[include_str!("../names/library/ruby.txt")],
        ..Shape::LOOSE
    },
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "BEGIN END __ENCODING__ __FILE__ __LINE__ alias and attr_accessor attr_reader \
         attr_writer begin break case class def defined do else elsif end ensure extend false \
         for if in include module module_function next nil not or prepend private protected \
         public raise redo require require_relative rescue retry return self super then true \
         undef unless until when while yield"
    ),
    capitals: Capitals::Types,
    comments: &["#"],
    block: None,
    strings: &[
        Quotes::DOUBLE.holding(Inside::Ruby).over_lines(),
        Quotes::SINGLE.escaped(Escape::BeforeQuote).over_lines(),
        Quotes::new("`", "`").holding(Inside::Ruby).over_lines(),
    ],
    signs: b"@$",
    definers: words!("def"),
    keys: Keys::With(b':'),
    has: REGEX | RUBY | BARE_CALLS,
    ..PLAIN
};

/// The words that begin a block or a part of one at the start of a statement.
/// After `case` comes `when`, which lies at its level.
const OPENERS: &[&str] = &[
    "begin", "class", "def", "else", "elsif", "ensure", "for", "if", "in", "module", "rescue",
    "unless", "until", "when", "while",
];

/// Whether a block of `line` stays open: one of `do`, one with parameters, or
/// a statement that begins with a word that needs an `end`.
fn stays_open(line: &Line) -> bool {
    let mut ends = line.code.match_indices("end");
    if ends.any(|(at, word)| line.has_keyword_at(at, word)) {
        return false;
    }
    if line.ends_with_word(&["begin", "do", "else", "then"]) {
        return true;
    }
    // `do |a, b|` and `{ |a, b|`.
    if let Some(parameters) = line.code.strip_suffix('|')
        && let Some(open) = parameters.rfind('|')
    {
        let before = parameters[..open].trim_end();
        return before.ends_with('{') || before.ends_with("do");
    }
    // The first word, also of the value of a variable.
    let mut start = line.code.rfind("= ").map_or(0, |at| at + 2);
    for modifier in ["private ", "protected ", "public ", "module_function "] {
        let at = line.first_after(0);
        if line.code[at..].starts_with(modifier) {
            start = at + modifier.len();
        }
    }
    let is_opener = |start: usize| {
        let at = line.first_after(start);
        OPENERS.iter().any(|word| line.has_keyword_at(at, word))
    };
    (is_opener(0) || is_opener(start)) && !is_endless_method(line.code)
}

/// Whether `code` defines a method by a value, without `end`:
/// `def name(a) = b`.
fn is_endless_method(code: &str) -> bool {
    let Some((_, method)) = code.split_once("def ") else {
        return false;
    };
    let name = method.trim_start_matches(|character: char| {
        character.is_alphanumeric() || matches!(character, '_' | '.' | '?' | '!')
    });
    let behind = match name.strip_prefix('(') {
        Some(parameters) => parameters.rsplit_once(')').map_or("", |(_, behind)| behind),
        None => name,
    };
    behind.trim_start().starts_with('=') && behind.starts_with(' ')
}
