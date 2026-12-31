//! The parser of the patterns: a part of the syntax of the regex crate and RE2.
//!
//! It knows classes with ranges, negation, nesting and the set operations
//! `&&`, `--` and `~~`, the ASCII classes `[[:alpha:]]`, `\d \w \s` and
//! their negations, groups with and without numbers and names, alternation,
//! greedy and lazy repetitions, the anchors `^ $ \A \z`, the word boundaries
//! `\b \B \< \> \b{start} \b{end} \b{start-half} \b{end-half}`, the flags
//! `i m s x`, and the escapes of the regex crate. Look-around,
//! backreferences and `\p{...}` classes give an error that says so.
//!
//! The editor's own choices: `^` and `$` match at every line, and a line ends
//! at a line feed, a CRLF or a lone carriage return, as in the CRLF mode of the
//! regex crate; `.` matches neither `\r` nor `\n`; and a line feed in a
//! pattern, written `\n` or typed, matches a CRLF as well, so that a search
//! over lines works in files with either line ending, which the text keeps as
//! they are.
//!
//! For the same reason a CRLF counts as one character for everything that
//! matches one: `\s`, `[^x]` and `(?s).` match it whole or not at all, and a
//! class without the line feed, such as `[^\n]`, does not match its carriage
//! return either. A pattern finds in a text with CRLF what it finds in the
//! same text with line feeds, and a replacement never leaves half a line
//! ending behind. Only a class that names the carriage return
//! itself, such as `[\r]` or `[^\r\n]`, is taken character by character.

use super::charset::{self, CharSet};
use super::{Error, ErrorKind};

/// How deep groups and classes may nest.
const MAX_DEPTH: u32 = 250;

/// How high the tree of a pattern may grow, counting groups, repetitions,
/// alternations and sequences, so that compiling and dropping it, which
/// recurse, stay within any thread's stack.
const MAX_HEIGHT: u32 = 1000;

/// A parsed pattern.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Node {
    /// Matches the empty text.
    Empty,
    /// One character.
    Char(char),
    /// One character of a set.
    Set(CharSet),
    /// Any character, `.` with the flag `s`.
    Any,
    /// Any character but `\r` and `\n`, `.` without the flag `s`.
    AnyNotLine,
    /// A line feed, alone or after a carriage return.
    LineBreak,
    /// A place between two characters.
    Look(Look),
    /// A repetition.
    Repeat {
        node: Box<Self>,
        min: u32,
        max: Option<u32>,
        greedy: bool,
    },
    /// A group, with its number when it captures.
    Group { node: Box<Self>, index: Option<u32> },
    /// One after the other.
    Concat(Vec<Self>),
    /// The first that matches, in this order.
    Alternate(Vec<Self>),
}

impl Node {
    /// Whether no match can hold a line feed, so that every match lies in one
    /// line of the text.
    pub(super) fn stays_in_line(&self) -> bool {
        match self {
            Self::Empty | Self::Look(_) | Self::AnyNotLine => true,
            Self::Char(character) => *character != '\n',
            Self::Set(set) => !set.contains('\n'),
            Self::Any | Self::LineBreak => false,
            Self::Repeat { node, .. } | Self::Group { node, .. } => node.stays_in_line(),
            Self::Concat(nodes) | Self::Alternate(nodes) => nodes.iter().all(Self::stays_in_line),
        }
    }
}

/// An assertion about the place between two characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Look {
    /// `\A`, and `^` without the flag `m`.
    TextStart,
    /// `\z`, and `$` without the flag `m`.
    TextEnd,
    /// `^`: the start of the text or of a line.
    LineStart,
    /// `$`: the end of the text or of a line.
    LineEnd,
    /// `\b`.
    WordBoundary,
    /// `\B`.
    NotWordBoundary,
    /// `\<` and `\b{start}`.
    WordStart,
    /// `\>` and `\b{end}`.
    WordEnd,
    /// `\b{start-half}`: no word character before.
    WordStartHalf,
    /// `\b{end-half}`: no word character after.
    WordEndHalf,
    /// Not between two word characters: the condition of the option Whole Words
    /// at both ends of a match, as IntelliJ checks it.
    NotInWord,
    /// Not between the carriage return and the line feed of a CRLF.
    NotInCrlf,
}

/// The neighbour of a place is a word character.
pub(super) const CONTEXT_WORD: u8 = 1;
/// The neighbour of a place is a line feed.
pub(super) const CONTEXT_LINE_FEED: u8 = 2;
/// The neighbour of a place is a carriage return.
pub(super) const CONTEXT_CARRIAGE_RETURN: u8 = 4;
/// The place is the start or the end of the text.
pub(super) const CONTEXT_EDGE: u8 = 8;

/// What an assertion needs to know about a neighbour, given `character`,
/// or `None` at an edge of the text.
pub(super) fn context(character: Option<char>) -> u8 {
    match character {
        None => CONTEXT_EDGE,
        Some('\n') => CONTEXT_LINE_FEED,
        Some('\r') => CONTEXT_CARRIAGE_RETURN,
        Some(character) if charset::is_word(character) => CONTEXT_WORD,
        Some(_) => 0,
    }
}

impl Look {
    /// Whether the assertion holds between neighbours described by `before`
    /// and `after`, as [`context`] gives them.
    pub(super) const fn holds(self, before: u8, after: u8) -> bool {
        let word_before = before & CONTEXT_WORD != 0;
        let word_after = after & CONTEXT_WORD != 0;
        match self {
            Self::TextStart => before & CONTEXT_EDGE != 0,
            Self::TextEnd => after & CONTEXT_EDGE != 0,
            Self::LineStart => {
                before & (CONTEXT_EDGE | CONTEXT_LINE_FEED) != 0
                    || (before & CONTEXT_CARRIAGE_RETURN != 0 && after & CONTEXT_LINE_FEED == 0)
            }
            Self::LineEnd => {
                after & (CONTEXT_EDGE | CONTEXT_CARRIAGE_RETURN) != 0
                    || (after & CONTEXT_LINE_FEED != 0 && before & CONTEXT_CARRIAGE_RETURN == 0)
            }
            Self::WordBoundary => word_before != word_after,
            Self::NotWordBoundary => word_before == word_after,
            Self::WordStart => !word_before && word_after,
            Self::WordEnd => word_before && !word_after,
            Self::WordStartHalf => !word_before,
            Self::WordEndHalf => !word_after,
            Self::NotInWord => !(word_before && word_after),
            Self::NotInCrlf => {
                before & CONTEXT_CARRIAGE_RETURN == 0 || after & CONTEXT_LINE_FEED == 0
            }
        }
    }

    /// The parts of the context this assertion reads.
    pub(super) const fn needs(self) -> u8 {
        match self {
            Self::TextStart | Self::TextEnd => CONTEXT_EDGE,
            Self::LineStart | Self::LineEnd => {
                CONTEXT_EDGE | CONTEXT_LINE_FEED | CONTEXT_CARRIAGE_RETURN
            }
            Self::NotInCrlf => CONTEXT_LINE_FEED | CONTEXT_CARRIAGE_RETURN,
            _ => CONTEXT_WORD,
        }
    }
}

/// A parsed pattern with the names of its groups.
#[derive(Debug)]
pub(super) struct Parsed {
    /// The pattern.
    pub(super) node: Node,
    /// The names of the groups by number; group 0 is the whole match.
    pub(super) names: Vec<Option<String>>,
}

/// Parses `pattern` as a regular expression; `ignore_case` sets the flag
/// `i` for the whole pattern.
pub(super) fn parse(pattern: &str, ignore_case: bool) -> Result<Parsed, Error> {
    let mut parser = Parser {
        pattern,
        position: 0,
        flags: Flags {
            ignore_case,
            multi_line: true,
            dot_all: false,
            verbose: false,
        },
        names: vec![None],
        depth: 0,
        names_return: false,
    };
    let (node, _) = parser.parse_alternation()?;
    if parser.position < pattern.len() {
        return Err(error(ErrorKind::UnopenedGroup, parser.position));
    }
    Ok(Parsed {
        node,
        names: parser.names,
    })
}

/// The pattern for searching `text` as written, with `ignore_case` as the
/// flag `i`.
pub(super) fn literal(text: &str, ignore_case: bool) -> Parsed {
    let nodes = text
        .chars()
        .map(|character| match character {
            '\n' => Node::LineBreak,
            _ => literal_node(character, ignore_case),
        })
        .collect();
    Parsed {
        node: concat(nodes),
        names: vec![None],
    }
}

/// One character, or the set of its cases when case is ignored.
fn literal_node(character: char, ignore_case: bool) -> Node {
    if ignore_case {
        let mut set = CharSet::from_char(character);
        set.case_fold();
        if set.single().is_none() {
            return Node::Set(set);
        }
    }
    Node::Char(character)
}

/// The nodes one after the other.
fn concat(mut nodes: Vec<Node>) -> Node {
    match nodes.len() {
        0 => Node::Empty,
        1 => nodes.pop().unwrap_or(Node::Empty),
        _ => Node::Concat(nodes),
    }
}

/// The flags in force at a place of the pattern.
#[derive(Clone, Copy)]
struct Flags {
    ignore_case: bool,
    multi_line: bool,
    dot_all: bool,
    verbose: bool,
}

/// What an escape stands for.
enum Escape {
    Char(char),
    Set(CharSet),
    Look(Look),
    LineBreak,
}

/// An operation between the parts of a class.
enum SetOperation {
    Intersection,
    Difference,
    SymmetricDifference,
}

struct Parser<'a> {
    pattern: &'a str,
    /// The byte offset of the next character.
    position: usize,
    flags: Flags,
    names: Vec<Option<String>>,
    depth: u32,
    /// Whether the class read last names the carriage return itself.
    names_return: bool,
}

/// One character of `set`, where a CRLF counts as one: a set with the line
/// feed matches it whole, and one without leaves its carriage return out.
fn one_character(mut set: CharSet) -> Node {
    if set.contains('\n') {
        crlf_or(Node::Set(set))
    } else {
        set.difference(&CharSet::from_char('\r'));
        Node::Set(set)
    }
}

/// A CRLF, or `node`, one character that is not a half of one.
fn crlf_or(node: Node) -> Node {
    Node::Alternate(vec![
        Node::Concat(vec![Node::Char('\r'), Node::Char('\n')]),
        Node::Concat(vec![node, Node::Look(Look::NotInCrlf)]),
    ])
}

/// What is wrong with a pattern, and where.
const fn error(kind: ErrorKind, at: usize) -> Error {
    Error { kind, at }
}

impl Parser<'_> {
    /// Notes a group with its name, if it has one; returns its number.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "each takes a character of the pattern"
    )]
    fn number_of_group(&mut self, name: Option<String>) -> u32 {
        self.names.push(name);
        self.names.len() as u32 - 1
    }

    fn rest(&self) -> &str {
        &self.pattern[self.position..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    /// The character after the next one.
    fn peek_second(&self) -> Option<char> {
        self.rest().chars().nth(1)
    }

    fn bump(&mut self) -> Option<char> {
        let character = self.peek()?;
        self.position += character.len_utf8();
        Some(character)
    }

    fn eat(&mut self, expected: char) -> bool {
        if self.peek() == Some(expected) {
            self.position += expected.len_utf8();
            true
        } else {
            false
        }
    }

    /// Skips blanks and comments in verbose mode.
    fn skip_verbose(&mut self) {
        if !self.flags.verbose {
            return;
        }
        while let Some(character) = self.peek() {
            if character.is_whitespace() {
                self.bump();
            } else if character == '#' {
                while let Some(character) = self.bump() {
                    if character == '\n' {
                        break;
                    }
                }
            } else {
                break;
            }
        }
    }

    const fn enter(&mut self, at: usize) -> Result<(), Error> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(error(ErrorKind::TooDeep, at));
        }
        Ok(())
    }

    /// Alternatives up to a `)` or the end of the pattern, with the height
    /// of their tree.
    fn parse_alternation(&mut self) -> Result<(Node, u32), Error> {
        let mut alternatives = Vec::new();
        let mut nodes = Vec::new();
        let mut height = 0;
        loop {
            self.skip_verbose();
            let at = self.position;
            match self.peek() {
                None | Some(')') => break,
                Some('|') => {
                    self.bump();
                    alternatives.push(concat(std::mem::take(&mut nodes)));
                }
                Some(_) => match self.parse_atom()? {
                    Some((node, atom_height)) => {
                        let (node, atom_height) = self.parse_repetitions(node, atom_height, at)?;
                        height = height.max(atom_height);
                        nodes.push(node);
                    }
                    None => {
                        self.skip_verbose();
                        if matches!(self.peek(), Some('*' | '+' | '?' | '{')) {
                            return Err(error(ErrorKind::NothingToRepeat, self.position));
                        }
                    }
                },
            }
        }
        alternatives.push(concat(nodes));
        let node = if alternatives.len() == 1 {
            alternatives.pop().unwrap_or(Node::Empty)
        } else {
            Node::Alternate(alternatives)
        };
        Ok((node, height + 2))
    }

    /// One atom with the height of its tree, or `None` for a group that
    /// only sets flags.
    fn parse_atom(&mut self) -> Result<Option<(Node, u32)>, Error> {
        let at = self.position;
        let Some(character) = self.bump() else {
            return Ok(None);
        };
        let node = match character {
            '(' => return self.parse_group(at),
            '[' => {
                self.names_return = false;
                let set = self.parse_class(at)?;
                if self.names_return {
                    Node::Set(set)
                } else {
                    one_character(set)
                }
            }
            '.' if self.flags.dot_all => crlf_or(Node::Any),
            '.' => Node::AnyNotLine,
            '^' if self.flags.multi_line => Node::Look(Look::LineStart),
            '^' => Node::Look(Look::TextStart),
            '$' if self.flags.multi_line => Node::Look(Look::LineEnd),
            '$' => Node::Look(Look::TextEnd),
            '\\' => match self.parse_escape(at, false)? {
                Escape::Char(character) => literal_node(character, self.flags.ignore_case),
                Escape::Set(set) => one_character(self.fold(set)),
                // These hold inside a CRLF by their own terms, where no
                // match may begin or end.
                Escape::Look(
                    look @ (Look::NotWordBoundary | Look::WordStartHalf | Look::WordEndHalf),
                ) => Node::Concat(vec![Node::Look(Look::NotInCrlf), Node::Look(look)]),
                Escape::Look(look) => Node::Look(look),
                Escape::LineBreak => Node::LineBreak,
            },
            '*' | '+' | '?' | '{' => return Err(error(ErrorKind::NothingToRepeat, at)),
            '\n' => Node::LineBreak,
            character => literal_node(character, self.flags.ignore_case),
        };
        let height = match node {
            Node::Alternate(_) => 3,
            Node::Concat(_) => 2,
            _ => 1,
        };
        Ok(Some((node, height)))
    }

    /// The set with its other cases when case is ignored.
    fn fold(&self, mut set: CharSet) -> CharSet {
        if self.flags.ignore_case {
            set.case_fold();
        }
        set
    }

    /// The repetitions after an atom of height `height` that starts at
    /// `at`.
    fn parse_repetitions(
        &mut self,
        mut node: Node,
        mut height: u32,
        at: usize,
    ) -> Result<(Node, u32), Error> {
        loop {
            if height > MAX_HEIGHT {
                return Err(error(ErrorKind::TooDeep, at));
            }
            self.skip_verbose();
            let (min, max) = match self.peek() {
                Some('*') => {
                    self.bump();
                    (0, None)
                }
                Some('+') => {
                    self.bump();
                    (1, None)
                }
                Some('?') => {
                    self.bump();
                    (0, Some(1))
                }
                Some('{') => self.parse_counted()?,
                _ => return Ok((node, height)),
            };
            let greedy = !self.eat('?');
            node = Node::Repeat {
                node: Box::new(node),
                min,
                max,
                greedy,
            };
            height += 1;
        }
    }

    /// `{n}`, `{n,}` or `{n,m}`.
    fn parse_counted(&mut self) -> Result<(u32, Option<u32>), Error> {
        let at = self.position;
        self.bump();
        let min = self.parse_number().ok_or_else(|| self.counted_error(at))?;
        let max = if self.eat(',') {
            if self.peek() == Some('}') {
                None
            } else {
                Some(self.parse_number().ok_or_else(|| self.counted_error(at))?)
            }
        } else {
            Some(min)
        };
        if !self.eat('}') {
            return Err(self.counted_error(at));
        }
        if max.is_some_and(|max| max < min) {
            return Err(error(ErrorKind::InvalidRepetition, at));
        }
        Ok((min, max))
    }

    /// The error of a count that is not complete.
    const fn counted_error(&self, at: usize) -> Error {
        if self.position >= self.pattern.len() {
            error(ErrorKind::UnclosedRepetition, at)
        } else {
            error(ErrorKind::InvalidRepetition, at)
        }
    }

    /// A decimal number that fits into `u32`.
    fn parse_number(&mut self) -> Option<u32> {
        let digits = self.rest().bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        let number = self.rest()[..digits].parse().ok()?;
        self.position += digits;
        Some(number)
    }

    /// A group, after its `(`, with the height of its tree.
    fn parse_group(&mut self, at: usize) -> Result<Option<(Node, u32)>, Error> {
        self.enter(at)?;
        let saved = self.flags;
        let index = if self.eat('?') {
            let rest = self.rest();
            if rest.starts_with("P<") {
                self.position += 2;
                Some(self.parse_group_name(at)?)
            } else if rest.starts_with("<=")
                || rest.starts_with("<!")
                || rest.starts_with('=')
                || rest.starts_with('!')
            {
                return Err(error(ErrorKind::LookAround, at));
            } else if rest.starts_with('<') {
                self.position += 1;
                Some(self.parse_group_name(at)?)
            } else if self.parse_flags(at)? {
                self.depth -= 1;
                return Ok(None);
            } else {
                None
            }
        } else {
            Some(self.number_of_group(None))
        };
        let (node, height) = self.parse_alternation()?;
        if !self.eat(')') {
            return Err(error(ErrorKind::UnclosedGroup, at));
        }
        if height >= MAX_HEIGHT {
            return Err(error(ErrorKind::TooDeep, at));
        }
        self.flags = saved;
        self.depth -= 1;
        Ok(Some((
            Node::Group {
                node: Box::new(node),
                index,
            },
            height + 1,
        )))
    }

    /// The name of a group up to its `>`; gives the group's number.
    fn parse_group_name(&mut self, at: usize) -> Result<u32, Error> {
        let start = self.position;
        let Some(length) = self.rest().find('>') else {
            return Err(error(ErrorKind::InvalidGroupName, at));
        };
        let name = &self.pattern[start..start + length];
        let mut characters = name.chars();
        let valid = characters
            .next()
            .is_some_and(|first| first == '_' || first.is_alphabetic())
            && characters.all(|character| {
                character.is_alphanumeric() || matches!(character, '_' | '.' | '[' | ']')
            });
        if !valid {
            return Err(error(ErrorKind::InvalidGroupName, start));
        }
        if self
            .names
            .iter()
            .any(|known| known.as_deref() == Some(name))
        {
            return Err(error(ErrorKind::DuplicateGroupName, start));
        }
        self.position = start + length + 1;
        let name = Some(name.to_owned());
        Ok(self.number_of_group(name))
    }

    /// The flags of `(?flags)` or `(?flags:`; true when they end the group
    /// and so hold up to the end of the enclosing one.
    fn parse_flags(&mut self, at: usize) -> Result<bool, Error> {
        let mut seen = Vec::new();
        let mut negated = false;
        let mut after_dash = false;
        loop {
            let flag_at = self.position;
            let Some(character) = self.bump() else {
                return Err(error(ErrorKind::UnclosedGroup, at));
            };
            match character {
                ':' | ')' => {
                    if (negated && !after_dash) || (character == ')' && seen.is_empty()) {
                        return Err(error(ErrorKind::InvalidFlags, flag_at));
                    }
                    return Ok(character == ')');
                }
                '-' if !negated => negated = true,
                '-' => return Err(error(ErrorKind::InvalidFlags, flag_at)),
                'i' | 'm' | 's' | 'x' => {
                    if seen.contains(&character) {
                        return Err(error(ErrorKind::DuplicateFlag, flag_at));
                    }
                    seen.push(character);
                    after_dash |= negated;
                    let value = !negated;
                    match character {
                        'i' => self.flags.ignore_case = value,
                        'm' => self.flags.multi_line = value,
                        's' => self.flags.dot_all = value,
                        _ => self.flags.verbose = value,
                    }
                }
                _ => return Err(error(ErrorKind::UnknownFlag, flag_at)),
            }
        }
    }

    /// An escape, after its backslash at `at`.
    fn parse_escape(&mut self, at: usize, in_class: bool) -> Result<Escape, Error> {
        let Some(character) = self.bump() else {
            return Err(error(ErrorKind::EscapeAtEnd, at));
        };
        Ok(match character {
            'n' if in_class => Escape::Char('\n'),
            'n' => Escape::LineBreak,
            't' => Escape::Char('\t'),
            'r' => Escape::Char('\r'),
            'a' => Escape::Char('\x07'),
            'f' => Escape::Char('\x0C'),
            'v' => Escape::Char('\x0B'),
            'x' => Escape::Char(self.parse_hex(at, 2)?),
            'u' => Escape::Char(self.parse_hex(at, 4)?),
            'U' => Escape::Char(self.parse_hex(at, 8)?),
            'd' => Escape::Set(charset::digits().clone()),
            'D' => Escape::Set(charset::digits().negated()),
            's' => Escape::Set(charset::spaces().clone()),
            'S' => Escape::Set(charset::spaces().negated()),
            'w' => Escape::Set(charset::words().clone()),
            'W' => Escape::Set(charset::words().negated()),
            'p' | 'P' => return Err(error(ErrorKind::UnicodeClass, at)),
            '1'..='9' => return Err(error(ErrorKind::Backreference, at)),
            'A' if !in_class => Escape::Look(Look::TextStart),
            'z' if !in_class => Escape::Look(Look::TextEnd),
            'B' if !in_class => Escape::Look(Look::NotWordBoundary),
            '<' if !in_class => Escape::Look(Look::WordStart),
            '>' if !in_class => Escape::Look(Look::WordEnd),
            'b' if !in_class => Escape::Look(self.parse_word_boundary(at)?),
            character
                if character.is_ascii()
                    && !character.is_ascii_alphanumeric()
                    && !matches!(character, '<' | '>') =>
            {
                Escape::Char(character)
            }
            _ => return Err(error(ErrorKind::UnknownEscape, at)),
        })
    }

    /// `\b`, or `\b{start}`, `\b{end}`, `\b{start-half}` and `\b{end-half}`.
    fn parse_word_boundary(&mut self, at: usize) -> Result<Look, Error> {
        if !self.rest().starts_with('{') {
            return Ok(Look::WordBoundary);
        }
        let Some(length) = self.rest().find('}') else {
            return Err(error(ErrorKind::UnknownEscape, at));
        };
        let look = match &self.rest()[1..length] {
            "start" => Look::WordStart,
            "end" => Look::WordEnd,
            "start-half" => Look::WordStartHalf,
            "end-half" => Look::WordEndHalf,
            _ => return Err(error(ErrorKind::UnknownEscape, at)),
        };
        self.position += length + 1;
        Ok(look)
    }

    /// The character of `\x`, `\u` or `\U`: `digits` hexadecimal digits, or
    /// up to eight in braces.
    fn parse_hex(&mut self, at: usize, digits: usize) -> Result<char, Error> {
        let invalid = error(ErrorKind::InvalidCodePoint, at);
        let pattern = self.pattern;
        let (start, length, skip) = if self.eat('{') {
            let length = self.rest().find('}').ok_or(invalid)?;
            if length == 0 || length > 8 {
                return Err(invalid);
            }
            (self.position, length, length + 1)
        } else {
            if self.rest().get(..digits).is_none() {
                return Err(invalid);
            }
            (self.position, digits, digits)
        };
        let text = &pattern[start..start + length];
        if !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(invalid);
        }
        self.position += skip;
        u32::from_str_radix(text, 16)
            .ok()
            .and_then(char::from_u32)
            .ok_or(invalid)
    }

    /// A class, after its `[` at `at`.
    fn parse_class(&mut self, at: usize) -> Result<CharSet, Error> {
        self.enter(at)?;
        let negated = self.eat('^');
        let mut set = self.parse_class_operand(at, true)?;
        loop {
            self.skip_verbose();
            let operation = match self.rest().get(..2) {
                Some("&&") => SetOperation::Intersection,
                Some("--") => SetOperation::Difference,
                Some("~~") => SetOperation::SymmetricDifference,
                _ => break,
            };
            self.position += 2;
            let other = self.parse_class_operand(at, false)?;
            match operation {
                SetOperation::Intersection => set.intersect(&other),
                SetOperation::Difference => set.difference(&other),
                SetOperation::SymmetricDifference => set.symmetric_difference(&other),
            }
        }
        if !self.eat(']') {
            return Err(error(ErrorKind::UnclosedClass, at));
        }
        self.depth -= 1;
        Ok(if negated { set.negated() } else { set })
    }

    /// The items of a class up to its `]` or the next set operation; a `]`
    /// right after the opening `[` is a character.
    fn parse_class_operand(&mut self, at: usize, mut first: bool) -> Result<CharSet, Error> {
        let mut set = CharSet::new();
        loop {
            self.skip_verbose();
            let item_at = self.position;
            let Some(character) = self.peek() else {
                return Err(error(ErrorKind::UnclosedClass, at));
            };
            if !first
                && (character == ']' || matches!(self.rest().get(..2), Some("&&" | "--" | "~~")))
            {
                break;
            }
            first = false;
            let start = match character {
                '[' => {
                    if let Some(ascii) = self.parse_ascii_class() {
                        set.union(&ascii);
                    } else {
                        self.bump();
                        let nested = self.parse_class(item_at)?;
                        set.union(&nested);
                    }
                    continue;
                }
                '\\' => {
                    self.bump();
                    match self.parse_escape(item_at, true)? {
                        Escape::Char(character) => character,
                        Escape::Set(class) => {
                            set.union(&class);
                            if self.peek() == Some('-')
                                && !matches!(self.peek_second(), Some(']' | '-'))
                            {
                                return Err(error(ErrorKind::InvalidRange, item_at));
                            }
                            continue;
                        }
                        Escape::Look(_) | Escape::LineBreak => {
                            return Err(error(ErrorKind::UnknownEscape, item_at));
                        }
                    }
                }
                _ => {
                    self.bump();
                    character
                }
            };
            let end = if self.peek() == Some('-')
                && !matches!(self.peek_second(), None | Some(']' | '-'))
            {
                self.bump();
                let end_at = self.position;
                let end = match self.bump() {
                    Some('\\') => match self.parse_escape(end_at, true)? {
                        Escape::Char(character) => character,
                        _ => return Err(error(ErrorKind::InvalidRange, item_at)),
                    },
                    Some('[') => return Err(error(ErrorKind::InvalidRange, item_at)),
                    Some(character) => character,
                    None => return Err(error(ErrorKind::UnclosedClass, at)),
                };
                if end < start {
                    return Err(error(ErrorKind::InvalidRange, item_at));
                }
                end
            } else {
                start
            };
            self.names_return |= start == '\r' || end == '\r';
            set.push(start, end);
        }
        Ok(self.fold(set))
    }

    /// An ASCII class such as `[:alpha:]` or `[:^digit:]`; `None`, with
    /// nothing read, when the text is not one.
    fn parse_ascii_class(&mut self) -> Option<CharSet> {
        let rest = self.rest().strip_prefix("[:")?;
        let end = rest.find(":]")?;
        let name = &rest[..end];
        let (negated, name) = match name.strip_prefix('^') {
            Some(name) => (true, name),
            None => (false, name),
        };
        let ranges: &[(char, char)] = match name {
            "alnum" => &[('0', '9'), ('A', 'Z'), ('a', 'z')],
            "alpha" => &[('A', 'Z'), ('a', 'z')],
            "ascii" => &[('\0', '\x7F')],
            "blank" => &[('\t', '\t'), (' ', ' ')],
            "cntrl" => &[('\0', '\x1F'), ('\x7F', '\x7F')],
            "digit" => &[('0', '9')],
            "graph" => &[('!', '~')],
            "lower" => &[('a', 'z')],
            "print" => &[(' ', '~')],
            "punct" => &[('!', '/'), (':', '@'), ('[', '`'), ('{', '~')],
            "space" => &[('\t', '\r'), (' ', ' ')],
            "upper" => &[('A', 'Z')],
            "word" => &[('0', '9'), ('A', 'Z'), ('_', '_'), ('a', 'z')],
            "xdigit" => &[('0', '9'), ('A', 'F'), ('a', 'f')],
            _ => return None,
        };
        self.position += 2 + end + 2;
        let set = CharSet::from_ranges(ranges.iter().copied());
        Some(if negated { set.negated() } else { set })
    }
}
