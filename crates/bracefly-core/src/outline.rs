//! The outline of a text: its functions and types, its headings, tables or
//! keys, each with its place and how deep it lies.
//!
//! The lexers know where a function is defined, because its name has a colour
//! there. What else counts is found line by line, by the words that a type
//! follows or by how a language of data parts itself; which way a language has
//! stands in its definition ([`Style`]). How deep something lies is seen by its
//! indentation, as somebody who reads the text does it.

use std::ops::Range;

use crate::lang::Language;
use crate::lex::words::{Words, words};
use crate::lex::{Limits, State, Token, kind_at, lex_line};
use crate::markdown::{self, Kind};
use crate::rope::Rope;
use crate::theme::TokenKind;

/// The most places that an outline has.
const MOST: usize = 20_000;
/// The longest name, in characters.
const LONGEST: usize = 120;
/// How many levels of keys count in a language of data.
const LEVELS: usize = 3;
/// The cells of a tab, which is one step of indentation whatever its width.
const TAB: usize = 4;

/// What an outline of a language has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    /// Nothing.
    None,
    /// Functions, and the types behind the words for them.
    Code,
    /// The same in SQL, where `create` makes everything.
    Creations,
    /// Headings of Markdown.
    Headings,
    /// What stands before a brace: rules and blocks.
    Blocks,
    /// The names in square brackets.
    Tables,
    /// The keys that hold something, and those of the first level.
    Keys,
    /// The headings of HTML and what has a name of its own.
    Tags,
    /// The stages of a Dockerfile.
    Stages,
    /// The chapters and sections of LaTeX.
    Sections,
    /// The files that a patch changes.
    Files,
}

/// A place in an outline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) name: String,
    /// The word that says what it is, such as `class`; empty for functions and
    /// headings.
    pub(crate) kind: String,
    /// Where its name begins, in bytes from the start of the text.
    pub(crate) at: usize,
    /// How deep it lies, from zero.
    pub(crate) depth: usize,
}

/// The words before the name of a type or of what holds others, in most languages; what
/// only some have stands in their definitions.
static TYPES: Words = words!(
    "actor class concept enum extension impl interface mixin mod module namespace protocol record \
     struct trait type typealias typedef union"
);
/// The words at the start of a line that only names something defined
/// elsewhere.
static ELSEWHERE: Words = words!("extern friend import");
/// The commands of LaTeX that begin a part of a text, those that hold others first.
const SECTIONS: [&str; 7] = [
    "part",
    "chapter",
    "section",
    "subsection",
    "subsubsection",
    "paragraph",
    "subparagraph",
];
/// What `create` makes in SQL.
static MADE: Words =
    words!("database domain function index procedure role schema sequence table trigger type view");

/// A line as it is looked at.
struct Line<'a> {
    text: &'a str,
    tokens: &'a [Token],
}

/// What a line has: where its name lies in it, the word before it, and the name
/// where that is another one.
type Found = (Range<usize>, String, Option<String>);

fn is_name(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '_' | '$')
}

/// The name at the start of `text`, with the names before it that a dot or two
/// colons join to it.
fn name_at(text: &str) -> &str {
    let mut end = 0;
    loop {
        let rest = &text[end..];
        let name = rest.find(|own| !is_name(own)).unwrap_or(rest.len());
        end += name;
        let after = &text[end..];
        let joint = ["::", "."].iter().find(|joint| after.starts_with(**joint));
        let goes_on = |joint: &&&str| after[joint.len()..].starts_with(is_name);
        match joint.filter(goes_on) {
            Some(joint) if name > 0 => end += joint.len(),
            _ => return &text[..end],
        }
    }
}

impl<'a> Line<'a> {
    fn kind_at(&self, index: usize) -> TokenKind {
        kind_at(self.tokens, index)
    }

    /// The stretches of the line in one colour, each with where it begins.
    fn stretches(&self) -> impl Iterator<Item = (usize, &'a str, TokenKind)> {
        let ends = self.tokens.iter().skip(1).map(|token| token.start);
        let ends = ends.chain([self.text.len()]);
        let tokens = self.tokens.iter().zip(ends);
        tokens.map(|(token, end)| (token.start, &self.text[token.start..end], token.kind))
    }

    /// Whether `word` defines a type with `rest` behind its name: not where it
    /// only is the type of something.
    fn defines(&self, word: &str, rest: usize, language: Language) -> bool {
        let behind = self.text[rest..].trim_start();
        let at = self.text.len() - behind.len();
        let is_c = matches!(language, Language::C | Language::Cpp | Language::ObjectiveC);
        match behind.chars().next() {
            None => true,
            // Only named there, for something that follows.
            Some(';') => !is_c,
            // A parameter with what it is when nobody says it.
            Some('=') => !is_c || word == "concept",
            // `defimpl Named, for: Harbor do`
            Some(',') => language == Language::Elixir,
            Some('*' | '&' | ')' | '>' | '.') => false,
            // The types that a type of Haskell takes stand behind its name, and in Go
            // the one that it is made of.
            Some(next) if is_name(next) => {
                self.kind_at(at) == TokenKind::Keyword
                    || matches!(language, Language::Go | Language::Haskell)
            }
            Some(_) => true,
        }
    }

    /// The functions and types of the line.
    fn definitions(&self, language: Language) -> Vec<Found> {
        let definition = language.definition();
        let any_case = definition.any_case();
        let is_holder = |word: &str| {
            let is_own = |own: &&str| *own == word || (any_case && own.eq_ignore_ascii_case(word));
            TYPES.has(word, any_case) || definition.type_words.iter().any(is_own)
        };
        let mut found: Vec<Found> = Vec::new();
        let first = self.text.split_whitespace().next().unwrap_or_default();
        let is_elsewhere = ELSEWHERE.has(first, false);
        // The word that a type follows.
        let mut before: Option<&str> = None;
        for (start, stretch, kind) in self.stretches() {
            if kind == TokenKind::Function {
                // The macros of Rust have the same colour.
                if language != Language::Rust || !stretch.ends_with('!') {
                    found.push((start..start + stretch.len(), String::new(), None));
                }
                before = None;
                continue;
            }
            if kind == TokenKind::Keyword {
                let words = stretch.split_whitespace();
                let last = words.last().unwrap_or_default();
                if language == Language::Zig {
                    let range = self.given_to(last, start);
                    found.extend(range.map(|range| (range, last.to_owned(), None)));
                    continue;
                }
                let is_type = is_holder(last);
                // What a function takes or returns can be one as well.
                let earlier = self.text[..start].trim();
                let is_block = last != "impl" || matches!(earlier, "" | "unsafe" | "default");
                let is_one = is_type && is_block && !is_elsewhere;
                before = is_one.then_some(last);
                continue;
            }
            let Some(word) = before else {
                continue;
            };
            let blanks = stretch.len() - stretch.trim_start().len();
            if blanks == stretch.len() {
                continue;
            }
            before = None;
            // What a type holds stands behind its name.
            let mut begin = start + blanks;
            if language == Language::Haskell
                && let Some(end) = self.text[begin..].find("=> ")
            {
                // What has to be so for its types stands before it.
                begin += end + "=> ".len();
            }
            if word == "impl" || word == "instance" {
                if let Some(range) = self.implementation(begin) {
                    found.push((range, word.to_owned(), None));
                }
                continue;
            }
            let name = name_at(&self.text[begin..]);
            let end = begin + name.len();
            if !name.is_empty() && self.defines(word, end, language) {
                found.push((begin..end, word.to_owned(), None));
            }
        }
        found
    }

    /// What `impl` is for, behind its parameters.
    fn implementation(&self, begin: usize) -> Option<Range<usize>> {
        let mut begin = begin;
        if self.text[begin..].starts_with('<') {
            let mut depth = 0_usize;
            let end = self.text[begin..].find(|own| {
                match own {
                    '<' => depth += 1,
                    '>' => depth = depth.saturating_sub(1),
                    _ => {}
                }
                depth == 0
            })?;
            begin += end + 1;
        }
        let rest = &self.text[begin..];
        begin += rest.len() - rest.trim_start().len();
        let rest = &self.text[begin..];
        let ends = [rest.find('{'), rest.find(" where")].into_iter().flatten();
        let end = ends.min().unwrap_or(rest.len());
        let name = rest[..end].trim_end();
        (!name.is_empty()).then(|| begin..begin + name.len())
    }

    /// The name of the constant that a type of Zig is given to, as in
    /// `const Tide = struct {`, by the `word` for the type at `start`.
    fn given_to(&self, word: &str, start: usize) -> Option<Range<usize>> {
        if !matches!(word, "enum" | "error" | "opaque" | "struct" | "union") {
            return None;
        }
        let before = self.text[..start].trim_end();
        let layout = ["extern", "packed"].iter();
        let before = { layout.copied() }.fold(before, |before, word| {
            before.strip_suffix(word).unwrap_or(before).trim_end()
        });
        let before = before.strip_suffix('=')?.trim_end();
        let begin = before.trim_end_matches(is_name).len();
        (begin < before.len()).then_some(begin..before.len())
    }

    /// The part of a text in LaTeX that the line begins, with how deep it lies.
    fn section(&self) -> Option<(Range<usize>, usize)> {
        let own = |(at, _): &(usize, &str)| self.kind_at(*at) != TokenKind::Comment;
        for (at, _) in self.text.match_indices('\\').filter(own) {
            let rest = &self.text[at + 1..];
            let word = &rest[..rest
                .find(|own: char| !own.is_alphabetic())
                .unwrap_or(rest.len())];
            let Some(level) = SECTIONS.iter().position(|own| *own == word) else {
                continue;
            };
            let behind = rest[word.len()..].trim_start_matches('*');
            // A shorter title for the table of contents can stand before it.
            let behind = match behind.strip_prefix('[') {
                Some(short) => short.split_once(']')?.1,
                None => behind,
            };
            let title = behind.trim_start().strip_prefix('{')?;
            let mut depth = 1_usize;
            let end = title.find(|own| {
                match own {
                    '{' => depth += 1,
                    '}' => depth -= 1,
                    _ => {}
                }
                depth == 0
            });
            let title = title[..end.unwrap_or(title.len())].trim();
            // The title is a part of the line.
            let begin = title.as_ptr() as usize - self.text.as_ptr() as usize;
            return (!title.is_empty()).then(|| (begin..begin + title.len(), level));
        }
        None
    }

    /// The file whose changes the line of a patch begins: by the line of Git, or by the
    /// name that the file has afterwards.
    fn file(&self) -> Option<Range<usize>> {
        if self.kind_at(0) != TokenKind::Metadata {
            return None;
        }
        let name = if let Some(both) = self.text.strip_prefix("diff --git ") {
            both.rsplit_once(" b/")?.1
        } else {
            let name = self.text.strip_prefix("+++ ")?.split('\t').next()?;
            name.strip_prefix("b/").unwrap_or(name)
        };
        let name = name.trim();
        let begin = name.as_ptr() as usize - self.text.as_ptr() as usize;
        (!name.is_empty() && name != "/dev/null").then(|| begin..begin + name.len())
    }

    /// What a line of SQL makes.
    fn creation(&self) -> Option<Found> {
        let mut words = self.text.split_whitespace();
        if !words.next()?.eq_ignore_ascii_case("create") {
            return None;
        }
        let made = words.find(|word| MADE.has(word, true))?;
        let optional = ["if", "not", "exists", "concurrently"];
        let is_optional =
            |word: &&str| { optional.iter() }.any(|known| word.eq_ignore_ascii_case(known));
        let name = words.find(|word| !is_optional(word))?;
        let name = name.split('(').next().unwrap_or(name);
        let name = name.trim_end_matches(';');
        // The words are parts of the line.
        let at = name.as_ptr() as usize - self.text.as_ptr() as usize;
        let range = at..at + name.len();
        (!name.is_empty()).then(|| (range, made.to_lowercase(), None))
    }

    /// What stands before the brace that opens a block.
    fn block(&self) -> Option<Found> {
        let brace = { self.text.match_indices('{') }.find(|(at, _)| {
            let is_open = !matches!(self.kind_at(*at), TokenKind::Comment | TokenKind::String);
            // `#{…}`, `${…}` and `%{…}` are parts of a name or of a text.
            is_open && !self.text[..*at].ends_with(['#', '$', '@', '%'])
        });
        let before = &self.text[..brace?.0];
        let start = before.len() - before.trim_start().len();
        // What a block is given to stands before a sign.
        let name = before.trim().trim_end_matches([' ', '=', ':']);
        let is_named = name.contains(|own: char| own.is_alphanumeric() || own == '&' || own == '*');
        (is_named && !name.starts_with('}'))
            .then(|| (start..start + name.len(), String::new(), None))
    }

    /// The table that the line begins.
    fn table(&self) -> Option<Range<usize>> {
        let text = self.text.trim_start();
        let start = self.text.len() - text.len();
        if !text.starts_with('[') || self.kind_at(start) != TokenKind::Keyword {
            return None;
        }
        let end = text.rfind(']')?;
        let name = text[..end].trim_matches(['[', ']', ' ']);
        let at = start + text.find(name)?;
        (!name.is_empty()).then(|| at..at + name.len())
    }

    /// Whether the value on the line is in the next ones: nothing is there of it, or
    /// only what opens one.
    fn goes_on(&self) -> bool {
        // A comment says nothing of it, and neither does its anchor or its type.
        let is_of_value = |(_, stretch, kind): &(usize, &str, TokenKind)| match kind {
            TokenKind::Comment => false,
            TokenKind::Metadata => stretch.starts_with('*'),
            _ => !stretch.trim().is_empty(),
        };
        let last = self.stretches().filter(is_of_value).last();
        last.is_some_and(|(_, stretch, _)| {
            let value = stretch.trim_end();
            // A text in lines of its own.
            let header = value.trim_end_matches(|own| matches!(own, '+' | '-' | '1'..='9'));
            let before = header.strip_suffix(['|', '>']);
            value.ends_with([':', '{', '[']) || before.is_some_and(|before| before.ends_with(' '))
        })
    }

    /// The key at the start of the line, and whether it holds others.
    fn key(&self) -> Option<(Found, bool)> {
        let text = self.text.trim_start();
        // An entry of a list can begin with a key.
        let text = text.strip_prefix("- ").map_or(text, str::trim_start);
        let start = self.text.len() - text.len();
        if self.kind_at(start) != TokenKind::Property {
            return None;
        }
        let quote = text.chars().next().filter(|own| matches!(own, '"' | '\''));
        let (name, at) = match quote {
            Some(quote) => (text[1..].split(quote).next()?, start + 1),
            None => (text.split(':').next()?.trim_end(), start),
        };
        let found = (at..at + name.len(), String::new(), None);
        (!name.is_empty()).then(|| (found, self.goes_on()))
    }

    /// The heading of HTML on the line, or the name that a tag has.
    fn tag(&self) -> Option<Found> {
        let lower = self.text.to_ascii_lowercase();
        for level in 1..=6 {
            let Some(open) = lower.find(&format!("<h{level}")) else {
                continue;
            };
            let begin = open + 3 + self.text.get(open + 3..)?.find('>')? + 1;
            let rest = &self.text[begin..];
            let end = lower[begin..].find("</").unwrap_or(rest.len());
            let name = rest[..end].trim();
            if self.kind_at(open) != TokenKind::Comment && !name.is_empty() {
                let at = begin + (rest.len() - rest.trim_start().len());
                return Some((at..at + name.len(), format!("h{level}"), None));
            }
        }
        let at = lower.find(" id=\"")? + 5;
        let name = self.text[at..].split('"').next()?;
        let open = self.text[..at].rfind('<')?;
        let tag = name_at(&self.text[open + 1..]);
        let is_there = !name.is_empty() && !tag.is_empty();
        let is_there = is_there && self.kind_at(open) != TokenKind::Comment;
        is_there.then(|| {
            (
                at..at + name.len(),
                tag.to_owned(),
                Some(format!("#{name}")),
            )
        })
    }

    /// The stage of a Dockerfile that the line begins.
    fn stage(&self) -> Option<Found> {
        let words: Vec<&str> = self.text.split_whitespace().collect();
        if !words.first()?.eq_ignore_ascii_case("from") {
            return None;
        }
        let named = words
            .iter()
            .position(|word| word.eq_ignore_ascii_case("as"));
        let name = named.and_then(|at| words.get(at + 1));
        let name = name.or_else(|| words[1..].iter().find(|word| !word.starts_with("--")))?;
        let at = name.as_ptr() as usize - self.text.as_ptr() as usize;
        Some((at..at + name.len(), String::new(), None))
    }

    /// The cells of blanks before the line.
    fn indentation(&self) -> usize {
        let blanks = self
            .text
            .chars()
            .take_while(|own| matches!(own, ' ' | '\t'));
        blanks.fold(0, |cells, blank| match blank {
            '\t' => cells + TAB - cells % TAB,
            _ => cells + 1,
        })
    }
}

/// The functions and types that a line of code with these `tokens` defines, each
/// with where its name lies and the word before it, which functions have none of.
pub(crate) fn definitions(
    text: &str,
    tokens: &[Token],
    language: Language,
) -> Vec<(Range<usize>, String)> {
    let found = Line { text, tokens }.definitions(language);
    { found.into_iter() }
        .map(|(range, word, _)| (range, word))
        .collect()
}

/// What is found of an outline so far.
#[derive(Default)]
struct Outline {
    places: Vec<Place>,
    /// What the next place can lie in: how far each one is indented, its level or,
    /// for tables, its number.
    around: Vec<usize>,
}

impl Outline {
    fn add(&mut self, name: &str, kind: String, at: usize, depth: usize) {
        let name = match name.char_indices().nth(LONGEST) {
            Some((end, _)) => format!("{}\u{2026}", name[..end].trim_end()),
            None => name.to_owned(),
        };
        self.places.push(Place {
            name,
            kind,
            at,
            depth,
        });
    }

    /// How deep something lies that is at `level`.
    fn depth_of(&mut self, level: usize) -> usize {
        self.around.retain(|own| *own < level);
        self.around.len()
    }

    /// Adds the headings of `text` in Markdown, as its preview has them.
    fn add_headings(&mut self, text: &Rope) {
        let whole = text.slice_to_string(0..text.len_bytes());
        for block in markdown::read(&whole) {
            let Kind::Heading(level, _, parts) = block.kind else {
                continue;
            };
            let name = markdown::plain(&parts);
            if name.is_empty() {
                continue;
            }
            // The cursor goes to its first letter.
            let start = text.line_to_byte(block.lines.start);
            let line = whole[start..].lines().next().unwrap_or_default();
            let letters = line.trim_start_matches([' ', '\t', '#']);
            let depth = self.depth_of(level.into());
            self.around.push(level.into());
            let at = start + line.len() - letters.len();
            self.add(&name, String::new(), at, depth);
            if self.places.len() >= MOST {
                return;
            }
        }
    }

    /// Adds the table that `line` begins. It lies in one whose name begins its own.
    fn add_table(&mut self, line: &Line, start: usize) {
        let Some(range) = line.table() else {
            return;
        };
        let name = &line.text[range.clone()];
        let places = &self.places;
        self.around.retain(|other| {
            let rest = name.strip_prefix(&*places[*other].name);
            rest.is_some_and(|rest| rest.starts_with('.'))
        });
        let depth = self.around.len();
        self.around.push(places.len());
        self.add(name, String::new(), start + range.start, depth);
    }

    /// Adds what `line` has in a language with one of the other styles.
    fn add_line(&mut self, line: &Line, (style, language): (Style, Language), start: usize) {
        let single = |found: Option<Found>| -> Vec<Found> { found.into_iter().collect() };
        let mut is_leaf = false;
        let found = match style {
            Style::Code => line.definitions(language),
            Style::Creations => single(line.creation()),
            Style::Blocks => single(line.block()),
            // The scripts of a page have functions and classes.
            Style::Tags => match line.tag() {
                None => line.definitions(language),
                tag => single(tag),
            },
            Style::Stages => single(line.stage()),
            Style::Keys => single(line.key().map(|(found, holds)| {
                is_leaf = !holds;
                found
            })),
            Style::Sections => {
                if let Some((range, level)) = line.section() {
                    let depth = self.depth_of(level);
                    self.around.push(level);
                    self.add(
                        &line.text[range.clone()],
                        String::new(),
                        start + range.start,
                        depth,
                    );
                }
                return;
            }
            Style::Files => {
                // Git names a file in two lines.
                let known = self.places.last().map(|place| &*place.name);
                let range = line.file();
                let range = range.filter(|range| known != Some(&line.text[range.clone()]));
                single(range.map(|range| (range, String::new(), None)))
            }
            Style::None | Style::Headings | Style::Tables => return,
        };
        if found.is_empty() {
            return;
        }
        let level = line.indentation();
        let depth = self.depth_of(level);
        if style == Style::Keys && (depth >= LEVELS || (is_leaf && depth > 0)) {
            return;
        }
        self.around.push(level);
        for (range, kind, name) in found {
            let own = &line.text[range.clone()];
            self.add(
                name.as_deref().unwrap_or(own),
                kind,
                start + range.start,
                depth,
            );
        }
    }
}

/// The outline of `text` in `language`, which is lexed within `limits`.
pub(crate) fn of(text: &Rope, language: Language, limits: Limits) -> Vec<Place> {
    let style = language.definition().outline;
    if style == Style::None || text.len_bytes() > limits.text {
        return Vec::new();
    }
    let mut outline = Outline::default();
    if style == Style::Headings {
        outline.add_headings(text);
        return outline.places;
    }
    let mut state = State::default();
    let (mut tokens, mut line_text) = (Vec::new(), String::new());
    for line in 0..text.len_lines() {
        let range = text.line_range(line);
        line_text.clear();
        for chunk in text.chunks(range.clone()) {
            line_text.push_str(chunk);
        }
        let content = line_text.trim_end_matches(['\n', '\r']);
        if content.len() > limits.line && content.chars().count() > limits.line {
            continue;
        }
        tokens.clear();
        lex_line(language, content, &mut state, &mut tokens);
        let line = Line {
            text: content,
            tokens: &tokens,
        };
        if style == Style::Tables {
            outline.add_table(&line, range.start);
        } else {
            outline.add_line(&line, (style, language), range.start);
        }
        if outline.places.len() >= MOST {
            break;
        }
    }
    outline.places
}

/// The last of `places` that begins at `at` or before it: the one that the
/// cursor is in, as far as an outline tells.
pub(crate) fn around(places: &[Place], at: usize) -> Option<usize> {
    places
        .partition_point(|place| place.at <= at)
        .checked_sub(1)
}

#[cfg(test)]
mod tests;
