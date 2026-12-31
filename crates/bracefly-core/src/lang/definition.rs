//! What there is to say of a language: its [`Definition`].

use std::path::Path;

use super::blocks::Blocks;
use crate::icons::{Drawing, TEXT};
use crate::lex::Tokens;
use crate::lex::code::{ANY_CASE, Grammar};
use crate::lex::words::Words;
use crate::names::Shape;
use crate::outline::Style;

/// The marks of comments in a language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommentMarks {
    /// The mark that starts a line comment.
    pub line: Option<&'static str>,
    /// The marks that open and close a block comment.
    pub block: Option<(&'static str, &'static str)>,
}

impl CommentMarks {
    const NONE: Self = Self {
        line: None,
        block: None,
    };
    /// Those of C and of the many languages that took them over.
    pub(super) const SLASHES: Self = Self {
        line: Some("//"),
        block: Some(("/*", "*/")),
    };
    /// That of the shells.
    pub(super) const HASH: Self = Self {
        line: Some("#"),
        block: None,
    };
    /// Those of HTML and what looks like it.
    pub(super) const TAGS: Self = Self {
        line: None,
        block: Some(("<!--", "-->")),
    };
}

/// How the text of a language is coloured.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Lexer {
    /// Not at all.
    None,
    /// By the lexer that most languages share, which the table tells what
    /// this one looks like.
    Shared(&'static Grammar),
    /// By one of its own: it gets a part of a line, the byte of the line at
    /// which that starts and the slots of the state, and marks its tokens.
    Own(fn(&str, usize, &mut [u32], &mut Tokens)),
}

/// How a text is indented when nothing else is known of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Usual {
    /// As the settings have it.
    Settings,
    /// With so many spaces for a level.
    Spaces(usize),
    /// With a tab.
    Tab,
    /// With so many spaces, and never with a tab.
    OnlySpaces(usize),
    /// With a tab, and never with spaces.
    OnlyTab,
}

/// How a file in a language runs.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Run {
    /// The extensions of the files that run, where others of the language do
    /// not, such as headers; none for all.
    pub(crate) only: &'static [&'static str],
    /// The commands, one after the other: what builds the program, and at the
    /// end what runs it. In them `{file}` is the file and `{built}` the program
    /// that a compiler makes; the other names in braces stand for the programs
    /// of [`crate::programs`].
    pub(crate) steps: &'static [&'static str],
}

impl Run {
    /// It does not.
    pub(super) const NOT: Self = Self::by(&[]);

    pub(super) const fn by(steps: &'static [&'static str]) -> Self {
        Self { only: &[], steps }
    }

    pub(super) const fn only(self, only: &'static [&'static str]) -> Self {
        Self { only, ..self }
    }
}

/// All that the editor knows of a language.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Definition {
    /// The word that names it in the session file.
    pub(crate) id: &'static str,
    pub(crate) name: &'static str,
    /// Its name in German, where that is another one.
    pub(crate) german: &'static str,
    /// The names of files that are in it whatever their extension, in small
    /// letters.
    pub(crate) files: &'static [&'static str],
    /// Whether another file is in it whatever its extension, by its path and
    /// by its name in small letters.
    pub(crate) also: Option<fn(&Path, &str) -> bool>,
    /// The extensions of its files, in small letters.
    pub(crate) extensions: &'static [&'static str],
    /// How the names of its files begin whose extension says nothing, such as
    /// `Dockerfile.dev`, in small letters.
    pub(crate) stems: &'static [&'static str],
    /// The programs that run its scripts, without their version and in small
    /// letters.
    pub(crate) programs: &'static [&'static str],
    /// How the first line of its files begins where that tells the language.
    pub(crate) first_lines: &'static [&'static str],
    /// What names it behind the fence of a code block in Markdown besides its
    /// id and its extensions.
    pub(crate) fences: &'static [&'static str],
    pub(crate) comments: CommentMarks,
    /// The quotes that close as the user types.
    pub(crate) quotes: &'static [char],
    /// Whether three quotes open a string that goes over lines.
    pub(crate) long_strings: bool,
    /// Whether quotes hold no more than one character, so that a second one
    /// typed there makes them something else than a string.
    pub(crate) short_characters: bool,
    /// Whether it is prose and no code.
    pub(crate) is_prose: bool,
    pub(crate) level: Usual,
    pub(crate) blocks: Blocks,
    pub(crate) lexer: Lexer,
    /// The words of a language with a lexer of its own that complete what
    /// somebody types, and what stands in its names besides letters, digits and
    /// `_`. The shared lexer has both in its table.
    pub(crate) words: &'static [&'static Words],
    pub(crate) in_names: &'static [u8],
    /// What an outline of a text in it has.
    pub(crate) outline: Style,
    /// The words before the name of a type, or of what holds others, that few other
    /// languages have.
    pub(crate) type_words: &'static [&'static str],
    /// How it says what a name stands for.
    pub(crate) shape: Shape,
    pub(crate) run: Run,
    /// The icon of its files in the tree.
    pub(crate) icon: Drawing,
}

impl Definition {
    /// One that says nothing, for `..Definition::NEW`.
    pub(super) const NEW: Self = Self {
        id: "",
        name: "",
        german: "",
        files: &[],
        also: None,
        extensions: &[],
        stems: &[],
        programs: &[],
        first_lines: &[],
        fences: &[],
        comments: CommentMarks::NONE,
        quotes: &[],
        long_strings: false,
        short_characters: false,
        is_prose: false,
        level: Usual::Settings,
        blocks: Blocks::NONE,
        lexer: Lexer::None,
        words: &[],
        in_names: &[],
        outline: Style::Code,
        type_words: &[],
        shape: Shape::NONE,
        run: Run::NOT,
        icon: Drawing::Parts(TEXT),
    };

    /// The words of the language that complete what somebody types, and whether
    /// they count in any case.
    pub(crate) fn keywords(&self) -> (impl Iterator<Item = &'static str> + use<>, bool) {
        let shared = match self.lexer {
            Lexer::Shared(grammar) => Some(grammar),
            Lexer::None | Lexer::Own(_) => None,
        };
        let shared = shared.into_iter();
        let shared = shared.flat_map(|grammar| [&grammar.keywords, &grammar.contextual]);
        let own = self.words.iter().copied();
        (own.chain(shared).flat_map(Words::iter), self.any_case())
    }

    /// Whether `word` is one of the language's own, and no name.
    pub(crate) fn reserves(&self, word: &str) -> bool {
        let any_case = self.any_case();
        let is_shared = match self.lexer {
            Lexer::Shared(grammar) => grammar.keywords.has(word, any_case),
            Lexer::None | Lexer::Own(_) => false,
        };
        is_shared || self.words.iter().any(|own| own.has(word, any_case))
    }

    /// Whether its keywords count in any case.
    pub(crate) const fn any_case(&self) -> bool {
        matches!(self.lexer, Lexer::Shared(grammar) if grammar.has & ANY_CASE != 0)
    }

    /// What stands in its names besides letters, digits and `_`.
    pub(crate) const fn name_signs(&self) -> &'static [u8] {
        match self.lexer {
            Lexer::Shared(grammar) => grammar.in_names,
            Lexer::None | Lexer::Own(_) => self.in_names,
        }
    }
}
