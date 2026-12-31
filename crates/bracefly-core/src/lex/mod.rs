//! The in-house lexers: one per language family, run line by line with a state
//! saved at the start of each line. Most languages share the one of [`code`],
//! which a table tells what they look like. The definition of a language says
//! which one it has ([`crate::lang`]). The state is a few numbers: a lexer that
//! hands a part of the line to another one (HTML to CSS and JavaScript,
//! Markdown to the language of a code block) keeps its own state in the first
//! slot and passes the slots after it to the inner lexer.
//!
//! [`Highlight`] keeps the state at the start of every line of a text. After an
//! edit the states before the edited line stay; lexing goes on, when a frame
//! needs it, from the first unknown line to the last visible one, and stops
//! early once a line's new end state equals the state stored before the edit. A
//! line of 20,000 characters or more is not read and passes the state it
//! received on; a text of more than 20 MB is not lexed at all.

pub(crate) mod batch;
pub(crate) mod code;
pub(crate) mod css;
pub(crate) mod diff;
pub(crate) mod docker;
pub(crate) mod html;
pub(crate) mod ini;
pub(crate) mod js;
pub(crate) mod json;
pub(crate) mod latex;
pub(crate) mod make;
pub(crate) mod markdown;
pub(crate) mod php;
pub(crate) mod rust;
mod scan;
pub(crate) mod shell;
mod states;
pub(crate) mod toml;
pub(crate) mod words;
pub(crate) mod yaml;

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{BuildHasher as _, RandomState};

use crate::lang::{Language, Lexer};
use crate::rope::Rope;
use crate::theme::TokenKind;
pub(crate) use scan::is_constant;
use states::LineStates;

/// Up to where a text is lexed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The largest text, in bytes.
    pub text: usize,
    /// The longest line, in characters.
    pub line: usize,
}

impl Default for Limits {
    /// Those of the settings where the user has set none.
    fn default() -> Self {
        Self {
            text: 20 * 1024 * 1024,
            line: 20_000,
        }
    }
}

impl Limits {
    /// Whether the line `content` is short enough to be lexed. A look at its bytes comes
    /// first: it has at least as many of them as characters.
    pub(crate) fn have_room_for(&self, content: &str) -> bool {
        content.len() <= self.line || content.chars().count() <= self.line
    }
}

/// The state of the lexers at the start of a line: a slot per nesting level.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct State(pub(crate) [u32; 4]);

/// A run of one kind of token, from `start`, a byte of the line, to the start
/// of the next token or the end of the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    /// The first byte, counted from the start of the line.
    pub start: usize,
    /// The kind.
    pub kind: TokenKind,
}

/// The kind of what stands at byte `offset` of a line with `tokens`.
pub(crate) fn kind_at(tokens: &[Token], offset: usize) -> TokenKind {
    tokens
        .iter()
        .take_while(|token| token.start <= offset)
        .last()
        .map_or(TokenKind::Text, |token| token.kind)
}

/// A region of a line: from `start` on, the text belongs to `language`, a part
/// that HTML or Markdown handed over or the text's own; and in JavaScript with
/// JSX, to the text between tags when `jsx_text` is set, where comments are
/// `{/* */}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    /// The first byte, counted from the start of the line.
    pub start: usize,
    /// The language.
    pub language: Language,
    /// Whether the text lies between JSX tags.
    pub jsx_text: bool,
}

/// What a character typed at a place of a text would be, for what helps while
/// typing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Context {
    /// Its kind.
    pub kind: TokenKind,
    /// The region it falls in.
    pub region: Region,
}

impl Context {
    /// Whether the place lies inside a string or a comment.
    #[must_use]
    pub const fn in_string_or_comment(&self) -> bool {
        matches!(self.kind, TokenKind::String | TokenKind::Comment)
    }
}

/// What [`Highlight::context`] puts at the place it asks about: a blank,
/// which joins the string or comment it falls in and starts nothing of its
/// own, where a letter would make an attribute value of `href=` in HTML.
const PROBE: char = ' ';

/// Makes strings of the quoted keys among the tokens of `line`. They show as
/// properties, and for the helpers what stands in quotes is in a string.
fn keys_as_strings(line: &str, tokens: &mut [Token]) {
    let mut is_quoted = false;
    for token in tokens {
        let text = &line[token.start..];
        // After an escape the key goes on.
        is_quoted = match token.kind {
            TokenKind::Property => is_quoted || text.starts_with(['"', '\'']),
            TokenKind::Keyword => is_quoted && text.starts_with('\\'),
            _ => false,
        };
        if is_quoted && token.kind == TokenKind::Property {
            token.kind = TokenKind::String;
        }
    }
}

/// Collects the tokens of a line, joining neighbours of the same kind, and
/// its regions when they are asked for.
#[derive(Debug, Default)]
pub(crate) struct Tokens {
    tokens: Vec<Token>,
    regions: Option<Vec<Region>>,
}

impl Tokens {
    /// Notes that the text from `start` on belongs to `language`, and to the
    /// text between JSX tags when `jsx_text` is set, if regions are
    /// collected.
    pub(crate) fn region(&mut self, start: usize, language: Language, jsx_text: bool) {
        if let Some(regions) = &mut self.regions {
            regions.push(Region {
                start,
                language,
                jsx_text,
            });
        }
    }

    /// Marks the text from `start` on as `kind`, until the next mark.
    pub(crate) fn mark(&mut self, start: usize, kind: TokenKind) {
        match self.tokens.last_mut() {
            Some(last) if last.start == start => last.kind = kind,
            Some(last) if last.kind == kind => {}
            _ => self.tokens.push(Token { start, kind }),
        }
    }

    /// Marks `range` as `kind` and what follows as plain text.
    pub(crate) fn span(&mut self, range: std::ops::Range<usize>, kind: TokenKind) {
        if range.is_empty() {
            return;
        }
        self.mark(range.start, kind);
        self.mark(range.end, TokenKind::Text);
    }
}

/// Lexes `line`, without its line ending, from `state`, which becomes the
/// state at the start of the next line, and adds its tokens to `out`.
pub fn lex_line(language: Language, line: &str, state: &mut State, out: &mut Vec<Token>) {
    let before = out.len();
    let mut tokens = Tokens {
        // An empty list serves the lexer itself, so that a line of a long text
        // needs none of its own.
        tokens: if before == 0 {
            std::mem::take(out)
        } else {
            Vec::new()
        },
        regions: None,
    };
    lex_part(language, line, 0, &mut state.0, &mut tokens);
    // The last mark may lie at the end of the line, where nothing follows.
    tokens.tokens.pop_if(|token| token.start >= line.len());
    if before == 0 {
        *out = tokens.tokens;
    } else {
        out.extend(tokens.tokens);
    }
}

/// As [`lex_line`], and returns which language each part of `line` is in.
pub(crate) fn lex_parts(
    language: Language,
    line: &str,
    state: &mut State,
    out: &mut Vec<Token>,
) -> Vec<Region> {
    let mut tokens = Tokens {
        tokens: std::mem::take(out),
        regions: Some(Vec::new()),
    };
    lex_part(language, line, 0, &mut state.0, &mut tokens);
    tokens.tokens.pop_if(|token| token.start >= line.len());
    *out = tokens.tokens;
    tokens.regions.unwrap_or_default()
}

/// Lexes `text`, a part of a line that starts at byte `base` of it, with
/// the slots `state` of this nesting level and the levels inside it.
pub(crate) fn lex_part(
    language: Language,
    text: &str,
    base: usize,
    state: &mut [u32],
    tokens: &mut Tokens,
) {
    match language.definition().lexer {
        Lexer::None => {}
        Lexer::Shared(grammar) => {
            code::lex(text, base, state, tokens, grammar);
        }
        Lexer::Own(lex) => lex(text, base, state, tokens),
    }
}

/// From how many bytes on the tokens of a line are kept from one frame to the next, and of how
/// many tokens. The window asks for the lines in sight each time, and a line of usual code
/// takes a few microseconds.
const LONG: usize = 1_000;
const KEPT: usize = 4_000_000;

/// The tokens of long lines, each as long as its text and the state at its start are the same.
#[derive(Clone, Debug, Default)]
struct KeptLines {
    lines: HashMap<usize, (u64, State, Box<[Token]>)>,
    /// How many tokens they have together.
    count: usize,
    /// How the text of a line becomes a number.
    hasher: RandomState,
    /// How many were lexed.
    #[cfg(test)]
    lexed: usize,
}

/// The states of the lines of a text and its language.
#[derive(Clone, Debug, Default)]
pub struct Highlight {
    /// The language of the text.
    language: Language,
    /// The state at the start of each line, as its number in `table`: four
    /// bytes a line where a state takes sixteen. Empty for a text without
    /// tokens.
    states: LineStates,
    /// The states that occur, each once, after the initial state, which is
    /// number 0 and not in the table.
    table: Vec<State>,
    /// The number of each state of `table`.
    numbers: HashMap<State, u32>,
    limits: Limits,
    /// Whether the text is too large to be lexed.
    too_large: bool,
    kept: RefCell<KeptLines>,
    /// How many lines `prepare` lexed, for the tests.
    #[cfg(test)]
    lexed: usize,
}

impl Highlight {
    /// The states of a text in `language`, all still unknown.
    #[must_use]
    pub fn new(language: Language) -> Self {
        Self {
            language,
            ..Self::default()
        }
    }

    /// The language.
    #[must_use]
    pub const fn language(&self) -> Language {
        self.language
    }

    /// Changes the language; every state becomes unknown.
    pub fn set_language(&mut self, language: Language) {
        if language != self.language {
            self.language = language;
            self.forget();
        }
    }

    /// Changes up to where the text is lexed; every state becomes unknown,
    /// because one behind a line that is too long now or no longer can be
    /// another.
    pub fn set_limits(&mut self, limits: Limits) {
        if limits != self.limits {
            self.limits = limits;
            self.forget();
        }
    }

    /// Forgets the state of every line, such as when code in the text can be in a
    /// language that changed.
    pub(crate) fn forget(&mut self) {
        self.states.forget_from(0);
        self.table.clear();
        self.numbers.clear();
        self.kept.take();
    }

    /// The number of `state`, which joins the table if it is new.
    fn number(&mut self, state: State) -> u32 {
        if state == State::default() {
            return 0;
        }
        if let Some(&number) = self.numbers.get(&state) {
            return number;
        }
        self.table.push(state);
        let number = u32::try_from(self.table.len()).map_or(states::MOST, |n| n.min(states::MOST));
        self.numbers.insert(state, number);
        number
    }

    /// The state of `number`.
    fn state(&self, number: u32) -> State {
        match number {
            0 => State::default(),
            _ => self.table[number as usize - 1],
        }
    }

    /// Takes note of a change of `text`, which now holds `inserted` bytes at
    /// `at` where it held other bytes before, and had `old_lines` lines.
    ///
    /// The state of the line of `at` stays; the states of the changed lines
    /// become unknown. Those behind them hold again once lexing meets one of
    /// them with the same state.
    pub fn edited(&mut self, text: &Rope, at: usize, inserted: usize, old_lines: usize) {
        if self.states.valid() == 0 {
            // Never prepared, or a text without tokens.
            return;
        }
        let first = text.byte_to_line(at);
        let last = text.byte_to_line(at + inserted);
        self.states.edited(first, last, old_lines, text.len_lines());
    }

    /// Forgets the states from line `line` on, after changes whose places
    /// are not known one by one, such as an undo.
    pub fn forget_from(&mut self, line: usize) {
        self.states.forget_from(line + 1);
    }

    /// Makes the states known for the lines up to and including `last`.
    pub fn prepare(&mut self, text: &Rope, last: usize) {
        let lines = text.len_lines();
        self.too_large = text.len_bytes() > self.limits.text;
        if self.too_large || !self.language.has_lexer() {
            // The lines of a large text would take more than a hundred
            // megabytes, and each new one would move them.
            self.states = LineStates::default();
            self.forget();
            return;
        }
        self.states.begin(lines);
        let last = last.min(lines.saturating_sub(1));
        let mut scratch = Vec::new();
        let mut line_text = String::new();
        // The lines are read one after another, from where lexing starts or
        // goes on after lines whose states hold, up to the last line to lex.
        let mut reader = None;
        // The state at the start of a line is the end state of the line
        // before it, so lexing the line before the first unknown state makes
        // that state known.
        while let Some(line) = self
            .states
            .valid()
            .checked_sub(1)
            .filter(|line| *line < last)
            && let Some(state) = self.states.get(line)
        {
            if !matches!(&reader, Some(LineReader { line: at, .. }) if *at == line) {
                reader = Some(LineReader {
                    chunks: text.chunks(text.line_to_byte(line)..text.line_to_byte(last)),
                    rest: "",
                    line,
                });
            }
            let Some(lines_reader) = reader.as_mut() else {
                break;
            };
            lines_reader.read(&mut line_text);
            let mut state = self.state(state);
            scratch.clear();
            self.lex_whole_line(&line_text, &mut state, &mut scratch);
            let state = self.number(state);
            #[cfg(test)]
            {
                self.lexed += 1;
            }
            self.states.push(state);
        }
    }

    /// Whether the text has tokens: its language has a lexer, and it is not
    /// above the size limit.
    #[must_use]
    pub fn has_tokens(&self, text: &Rope) -> bool {
        self.language.has_lexer() && text.len_bytes() <= self.limits.text
    }

    /// The bytes the line states take, and how many states the table holds, for
    /// a measurement.
    #[cfg(test)]
    pub(crate) fn memory(&self) -> (usize, usize) {
        let entry = size_of::<State>() + size_of::<u32>() + size_of::<u64>();
        let bytes = self.states.bytes()
            + self.table.capacity() * size_of::<State>()
            + self.numbers.capacity() * entry;
        (bytes, self.table.len())
    }

    /// The state at the start of `line`, if it is known.
    #[must_use]
    pub fn state_at(&self, line: usize) -> Option<State> {
        self.states.get(line).map(|number| self.state(number))
    }

    /// The tokens of `line` of `text` for the helpers, lexed from `state`,
    /// which becomes the state at the start of the next line. A line above the
    /// length limit has none and passes its state on.
    pub fn lex_from(&self, text: &Rope, line: usize, state: &mut State) -> Vec<Token> {
        let line_text = text.slice_to_string(text.line_range(line));
        let mut tokens = Vec::new();
        self.lex_whole_line(&line_text, state, &mut tokens);
        keys_as_strings(&line_text, &mut tokens);
        tokens
    }

    /// What a character typed at byte `at` of `text` would be: the line of `at`
    /// is lexed with a blank put there. Makes the states known up to that line
    /// first. `None` where the text has no tokens, or the line is above the
    /// length limit.
    pub fn context(&mut self, text: &Rope, at: usize) -> Option<Context> {
        if !self.has_tokens(text) {
            return None;
        }
        let line = text.byte_to_line(at);
        self.prepare(text, line);
        let mut state = self.state_at(line)?;
        let line_text = text.slice_to_string(text.line_range(line));
        let content = line_text.trim_end_matches(['\n', '\r']);
        if !self.limits.have_room_for(content) {
            return None;
        }
        let offset = (at - text.line_to_byte(line)).min(content.len());
        let mut probed = String::with_capacity(content.len() + 1);
        probed.push_str(&content[..offset]);
        probed.push(PROBE);
        probed.push_str(&content[offset..]);
        let mut tokens = Tokens {
            tokens: Vec::new(),
            regions: Some(Vec::new()),
        };
        lex_part(self.language, &probed, 0, &mut state.0, &mut tokens);
        keys_as_strings(&probed, &mut tokens.tokens);
        let mut kind = kind_at(&tokens.tokens, offset);
        // The blank after a backslash makes an escape, which lies in a
        // string.
        if kind == TokenKind::Keyword && content[..offset].ends_with('\\') {
            kind = TokenKind::String;
        }
        let region = tokens
            .regions
            .unwrap_or_default()
            .into_iter()
            .take_while(|region| region.start <= offset)
            .last()
            .unwrap_or(Region {
                start: 0,
                language: self.language,
                jsx_text: false,
            });
        Some(Context { kind, region })
    }

    /// Adds the tokens of `line` of `text` to `out`; the state of the line
    /// must be known, as [`Self::prepare`] makes it.
    pub fn tokens(&self, text: &Rope, line: usize, out: &mut Vec<Token>) {
        let Some(state) = self.states.get(line) else {
            return;
        };
        let line_text = text.slice_to_string(text.line_range(line));
        let mut state = self.state(state);
        if line_text.len() < LONG {
            self.lex_whole_line(&line_text, &mut state, out);
            return;
        }
        let mut kept = self.kept.borrow_mut();
        let own = kept.hasher.hash_one(&line_text);
        if let Some((known, before, tokens)) = kept.lines.get(&line)
            && (*known, *before) == (own, state)
        {
            out.extend_from_slice(tokens);
            return;
        }
        let before = state;
        let mut tokens = Vec::new();
        self.lex_whole_line(&line_text, &mut state, &mut tokens);
        out.extend_from_slice(&tokens);
        #[cfg(test)]
        {
            kept.lexed += 1;
        }
        if kept.count + tokens.len() > KEPT {
            kept.lines.clear();
            kept.count = 0;
        }
        kept.count += tokens.len();
        let last = kept.lines.insert(line, (own, before, tokens.into()));
        kept.count -= last.map_or(0, |(_, _, tokens)| tokens.len());
    }

    /// Lexes a whole line with its ending, unless it is too long.
    fn lex_whole_line(&self, line: &str, state: &mut State, out: &mut Vec<Token>) {
        let content = line.trim_end_matches(['\n', '\r']);
        if self.limits.have_room_for(content) {
            lex_line(self.language, content, state, out);
        }
    }
}

/// Reads the lines of a text one after another from its pieces, without
/// looking each line up in the rope anew.
struct LineReader<'a, I: Iterator<Item = &'a str>> {
    chunks: I,
    /// What is left of the piece read last.
    rest: &'a str,
    /// The line that the next read gives.
    line: usize,
}

impl<'a, I: Iterator<Item = &'a str>> LineReader<'a, I> {
    /// Reads the next line, with its ending, into `out`.
    fn read(&mut self, out: &mut String) {
        out.clear();
        loop {
            if let Some(end) = self.rest.find('\n') {
                out.push_str(&self.rest[..=end]);
                self.rest = &self.rest[end + 1..];
                break;
            }
            out.push_str(self.rest);
            self.rest = "";
            match self.chunks.next() {
                Some(chunk) => self.rest = chunk,
                None => break,
            }
        }
        self.line += 1;
    }
}

#[cfg(test)]
mod language_tests;
#[cfg(test)]
pub(crate) mod long_line_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod type_tests;
