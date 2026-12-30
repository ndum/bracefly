//! What a language of the shared lexer looks like: its [`Grammar`], with the
//! kinds of its strings and what else it has.

use crate::lex::words::Words;
use crate::theme::TokenKind;

/// How a string holds what would end it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Escape {
    /// Not at all.
    None,
    /// A backslash gives the character after it a meaning.
    Backslash,
    /// A backslash only before the quote and before another backslash.
    BeforeQuote,
    /// A backslash keeps the quote behind it in the string, and both stand
    /// for themselves.
    Kept,
    /// The quote stands twice.
    Doubled,
    /// A backquote gives the character after it a meaning, and the quote can
    /// stand twice.
    Backquote,
}

/// What in a string is code or a variable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Inside {
    /// Nothing.
    Text,
    /// `$name` and `${…}`.
    Dollar,
    /// `$name`, `${…}` and `{$…}`.
    Php,
    /// `$name`, `${name}` and `$(…)`.
    PowerShell,
    /// `${…}` and `%{…}`.
    Hcl,
    /// `{…}`, in so many braces; twice as many stand for themselves.
    Braces(usize),
    /// `\(…)`.
    Swift,
    /// `#{…}`.
    Ruby,
}

/// A kind of string.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Quotes {
    /// What can stand right before the quote, without regard to case; the
    /// empty text for nothing.
    pub(super) prefixes: &'static [&'static str],
    /// The quote that opens it.
    pub(super) open: &'static str,
    /// What closes it.
    pub(super) close: &'static str,
    /// What it shows as: a string, or text for a name in quotes.
    pub(super) kind: TokenKind,
    pub(super) escape: Escape,
    pub(super) inside: Inside,
    /// Whether it goes on in the next line.
    pub(super) over_lines: bool,
    /// Whether it opens only at the end of a line and closes only at the
    /// start of one.
    pub(super) at_ends: bool,
    /// Whether it holds one character, so that a quote with more behind it is
    /// something else, such as the end of a name.
    pub(super) is_short: bool,
}

impl Quotes {
    /// A string in double quotes.
    pub(crate) const DOUBLE: Self = Self::new("\"", "\"");
    /// A character or a string in single quotes.
    pub(crate) const SINGLE: Self = Self::new("'", "'");
    /// One character in single quotes, where such a quote can also belong to a name.
    pub(crate) const CHARACTER: Self = Self {
        is_short: true,
        ..Self::SINGLE
    };
    /// The same in three quotes, over several lines.
    pub(crate) const THREE_DOUBLE: Self = Self::new("\"\"\"", "\"\"\"").over_lines();
    pub(crate) const THREE_SINGLE: Self = Self::new("'''", "'''").over_lines();
    /// A name in backquotes.
    pub(crate) const NAME: Self = Self::new("`", "`").escaped(Escape::None).name();

    /// A string in one line, with backslashes.
    pub(crate) const fn new(open: &'static str, close: &'static str) -> Self {
        Self {
            prefixes: &[""],
            open,
            close,
            kind: TokenKind::String,
            escape: Escape::Backslash,
            inside: Inside::Text,
            over_lines: false,
            at_ends: false,
            is_short: false,
        }
    }

    /// The same behind one of `prefixes`.
    pub(crate) const fn after(self, prefixes: &'static [&'static str]) -> Self {
        Self { prefixes, ..self }
    }

    /// The same with `escape`.
    pub(crate) const fn escaped(self, escape: Escape) -> Self {
        Self { escape, ..self }
    }

    /// The same with code or variables in it.
    pub(crate) const fn holding(self, inside: Inside) -> Self {
        Self { inside, ..self }
    }

    /// The same over several lines.
    pub(crate) const fn over_lines(self) -> Self {
        Self {
            over_lines: true,
            ..self
        }
    }

    /// The same between the end of one line and the start of another.
    pub(crate) const fn at_ends(self) -> Self {
        Self {
            over_lines: true,
            at_ends: true,
            ..self
        }
    }

    /// A name in quotes instead of a string.
    pub(crate) const fn name(self) -> Self {
        Self {
            kind: TokenKind::Text,
            ..self
        }
    }
}

/// Where a name with a sign behind it is a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Keys {
    Nowhere,
    /// Everywhere, with this sign.
    With(u8),
    /// Everywhere in braces, with this sign.
    InBraces(u8),
    /// In braces behind `{`, `,` or `;`, with this sign.
    First(u8),
}

/// What a capital at the beginning of a name says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Capitals {
    /// Nothing.
    Nothing,
    /// The name is that of a type, also where it is called and makes a value.
    Types,
    /// The same, unless it is a lone letter or has a `_` in it: `X_train` is a value.
    Words,
    /// The name is that of a type unless it is called. As in C, a type can begin with
    /// a small letter too, and its place shows it.
    LikeC,
    /// What a type holds has a capital as well, so that only the place shows a type.
    LikeCSharp,
    /// The same, where a type stands behind the name of what is of it.
    LikeGo,
}

/// What a language of this lexer looks like.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Grammar {
    /// The words that are always keywords.
    pub(crate) keywords: Words,
    /// The words that are keywords only where a declaration goes on after
    /// them.
    pub(crate) contextual: Words,
    /// The words that name a type of the language itself, whether they are keywords
    /// or not.
    pub(crate) types: Words,
    /// The words that the name of a type follows, besides those that define one.
    pub(crate) before_types: Words,
    pub(crate) capitals: Capitals,
    /// What begins a comment up to the end of the line.
    pub(crate) comments: &'static [&'static str],
    /// What opens and closes a comment over several lines.
    pub(crate) block: Option<(&'static str, &'static str)>,
    /// The kinds of strings; of two that fit, the first one counts.
    pub(crate) strings: &'static [Quotes],
    /// What stands in a name besides letters, digits and `_`.
    pub(crate) in_names: &'static [u8],
    /// The signs before the name of a variable.
    pub(crate) signs: &'static [u8],
    /// The names of variables that are keywords.
    pub(crate) fixed: Words,
    /// The words that the name of a function follows.
    pub(crate) definers: Words,
    /// The words that a path of names follows, such as `import`.
    pub(crate) paths: Words,
    pub(crate) keys: Keys,
    /// What else the language has, the bits below.
    pub(crate) has: u64,
}

/// What most languages have in common, for `..PLAIN`.
pub(crate) const PLAIN: Grammar = Grammar {
    keywords: Words::new(&[]),
    contextual: Words::new(&[]),
    types: Words::new(&[]),
    before_types: Words::new(&[]),
    capitals: Capitals::Nothing,
    comments: &["//"],
    block: Some(("/*", "*/")),
    strings: &[],
    in_names: &[],
    signs: &[],
    fixed: Words::new(&[]),
    definers: Words::new(&[]),
    paths: Words::new(&[]),
    keys: Keys::Nowhere,
    has: 0,
};

/// Keywords count in any case.
pub(crate) const ANY_CASE: u64 = 1;
/// Comments over several lines nest.
pub(crate) const NESTED_COMMENTS: u64 = 1 << 1;
/// A function is defined as `Type name(…)`.
pub(crate) const TYPED: u64 = 1 << 2;
/// What stands behind a dot is a field unless it is called.
pub(crate) const FIELDS: u64 = 1 << 3;
/// `->` leads to a member as the dot does.
pub(crate) const ARROWS: u64 = 1 << 4;
/// `@Name` is an annotation.
pub(crate) const ANNOTATIONS: u64 = 1 << 5;
/// A line that begins with `#` is one of the preprocessor.
pub(crate) const DIRECTIVES: u64 = 1 << 6;
/// `#name` is a directive wherever it stands.
pub(crate) const HASH_NAMES: u64 = 1 << 7;
/// `[…]` at the start of a line is an attribute.
pub(crate) const ATTRIBUTES: u64 = 1 << 8;
/// `[Name(…)]` is an attribute, and `[Name]` a type.
pub(crate) const CALLED_ATTRIBUTES: u64 = 1 << 9;
/// `[[…]]` is an attribute.
pub(crate) const DOUBLE_SQUARES: u64 = 1 << 10;
/// `#[…]` is an attribute and no comment.
pub(crate) const HASH_SQUARES: u64 = 1 << 11;
/// A receiver or type parameters can stand between the word that defines a
/// function and its name.
pub(crate) const RECEIVERS: u64 = 1 << 12;
/// `name = function` and `name <- function` define one.
pub(crate) const ASSIGNED: u64 = 1 << 13;
/// A block behind a name is its argument.
pub(crate) const TRAILING_BLOCKS: u64 = 1 << 14;
/// A name before a string or a brace at the start of a line begins a block.
pub(crate) const BLOCKS: u64 = 1 << 15;
/// `/…/` is a regular expression where no value stands before it.
pub(crate) const REGEX: u64 = 1 << 16;
/// Digits can be grouped with `'`, and `R"x(…)x"` is a raw string.
pub(crate) const CPP: u64 = 1 << 17;
/// `[[…]]` and `[=[…]=]` are strings, and comments behind `--`.
pub(crate) const LONG_BRACKETS: u64 = 1 << 18;
/// `:name`, `%w[…]`, `<<~WORD`, `=begin` and `__END__`.
pub(crate) const RUBY: u64 = 1 << 19;
/// `<<<WORD`.
pub(crate) const PHP: u64 = 1 << 20;
/// `<<WORD` and `<<-WORD`.
pub(crate) const HERE_DOCUMENTS: u64 = 1 << 21;
/// `-eq` and its like are keywords, other names behind a dash options.
pub(crate) const DASH_WORDS: u64 = 1 << 22;
/// `$` and `@` lead to a member as the dot does.
pub(crate) const SIGNS_AS_DOTS: u64 = 1 << 23;
/// A name with a capital behind a dot is that of a type and of no field.
pub(crate) const CAPITAL_TYPES: u64 = 1 << 24;
/// A name in capitals is one like any other and no constant.
pub(crate) const NO_CONSTANTS: u64 = 1 << 25;
/// `:name` is a symbol, and the name of a function can end with `?` or `!`.
pub(crate) const SYMBOLS: u64 = 1 << 26;
/// `~r/…/` and `~w(…)` are strings.
pub(crate) const SIGILS: u64 = 1 << 27;
/// `qw(…)`, `s/…/…/`, `$#rows`, `=pod` and `__DATA__`.
pub(crate) const PERL: u64 = 1 << 28;
/// Behind `\\` the rest of a line is a string.
pub(crate) const TEXT_LINES: u64 = 1 << 29;
/// `name ::` at the start of a line says the type of a function.
pub(crate) const SIGNATURES: u64 = 1 << 30;
/// The name of a function stands in the brackets behind the word that defines it.
pub(crate) const NAMED_INSIDE: u64 = 1 << 31;
/// `- (Type)name` at the start of a line begins a method.
pub(crate) const METHODS: u64 = 1 << 32;
/// `name(…) = value` defines a function.
pub(crate) const EQUATIONS: u64 = 1 << 33;
/// A function can be called without brackets around what it is given.
pub(crate) const BARE_CALLS: u64 = 1 << 34;
