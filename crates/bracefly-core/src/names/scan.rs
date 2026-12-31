//! What one text defines.

mod functions;
mod line;
mod objc;
mod types;

use std::borrow::Cow;
use std::ops::Range;
use std::time::{Duration, Instant};

use line::{Place, declared, held, own_field};

use super::expression::without_texts;
use super::pieces::{Piece, Sort, pieces};
use super::{Defined, Kind, Shape};
use crate::lang::Language;
use crate::lex::words::{Words, words};
use crate::lex::{Limits, Region, State, Token, kind_at, lex_line, lex_parts};
use crate::outline;
use crate::rope::Rope;
use crate::theme::TokenKind;

/// The most names of one text.
const MOST: usize = 20_000;
/// How many names back a field is looked for that a function gives to its object again.
const BACK: usize = 1_000;
/// How much of what a function takes is kept, in bytes, and of any other text; and over how
/// many lines a function is followed.
const LONGEST: usize = 400;
const LINES: usize = 60;
/// The most pieces of a line that is looked at, and how long a text is read: one can be made
/// so that every line takes its time. A long text in quotation marks is a single piece.
const PIECES: usize = 1_000;
const PATIENCE: Duration = Duration::from_secs(if cfg!(debug_assertions) { 20 } else { 1 });
/// The words that begin more of a head.
static GOES_ON: Words = words!("extends implements permits throws where with");
/// Those before the fields that a constructor makes of what it takes.
static MAKES_FIELDS: Words = words!("private protected public readonly val var");
/// What parts a class of C++.
static LABELS: Words = words!("default private protected public signals slots");
/// The words for what holds others and is no type.
static SPACES: Words = words!("mod module namespace package");
/// Those for a type that is another one.
static OTHERS: Words = words!("type typealias typedef using");

/// A name that counts from its line on, in a function or everywhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Local {
    pub(super) name: String,
    /// As in [`Defined`].
    pub(super) gives: String,
    pub(super) line: usize,
}

/// What a text defines.
#[derive(Debug, Default)]
pub(super) struct Scan {
    pub(super) names: Vec<Defined>,
    /// The variables and parameters up to the line of the cursor, without those of the
    /// functions that end before it.
    pub(super) locals: Vec<Local>,
    /// The type around the cursor.
    pub(super) around: Option<String>,
    /// The names that the text gives to modules, each with that of the module.
    pub(super) modules: Vec<(String, String)>,
    /// The function whose head was read last up to the line of the cursor: that line
    /// and its name.
    pub(super) head: Option<(usize, String)>,
}

/// What a line lies in.
#[derive(Clone, Debug, PartialEq, Eq)]
enum What {
    Type(String),
    /// A type that is made of its values.
    Enum(String),
    /// An object with a name that is written out, as in `const tide = {`.
    Object(String),
    Function,
    /// A module or a namespace.
    Space,
}

#[derive(Clone, Debug)]
struct Holder {
    /// The line that it begins with.
    line: usize,
    /// How far it is indented.
    level: usize,
    what: What,
    /// How far what lies directly in it is.
    body: Option<usize>,
    /// Whether what it holds belongs to the type itself.
    is_static: bool,
    /// Whether others can use what it holds and says nothing of that.
    is_open: bool,
    /// Whether the values of an `enum` stand without its name, as in C.
    is_bare: bool,
}

impl Holder {
    const fn new(line: usize, level: usize, what: What) -> Self {
        Self {
            line,
            level,
            what,
            body: None,
            is_static: false,
            is_open: true,
            is_bare: false,
        }
    }
}

/// A function whose brackets go on in the next line.
struct Open {
    /// Its place among the names; none for one in a function.
    index: Option<usize>,
    /// Whether it is used like a field.
    is_field: bool,
    takes: String,
    depth: usize,
    lines: usize,
}

/// What `text` in `language` defines, which is lexed within `limits`.
pub(super) fn scan(text: &Rope, language: Language, limits: Limits) -> Vec<Defined> {
    scan_in(text, (language, language), limits, None).names
}

/// What is defined in `language` in a `text` in the language `outer`, which can be
/// the same or hold the other, as a page holds scripts; with the line of a `cursor`
/// also what counts there.
pub(super) fn scan_in(
    text: &Rope,
    (outer, language): (Language, Language),
    limits: Limits,
    cursor: Option<usize>,
) -> Scan {
    let mut reader = Reader {
        language,
        shape: language.definition().shape,
        cursor,
        holders: Vec::new(),
        open: None,
        nameless: None,
        takes: String::new(),
        of: String::new(),
        current: None,
        mark: String::new(),
        block: None,
        renamed: None,
        is_between: false,
        number: 0,
        found: Scan::default(),
    };
    if text.len_bytes() > limits.text {
        return reader.found;
    }
    let mut state = State::default();
    let (mut tokens, mut content) = (Vec::new(), String::new());
    let begun = Instant::now();
    for number in 0..text.len_lines() {
        content.clear();
        for chunk in text.chunks(text.line_range(number)) {
            content.push_str(chunk);
        }
        let line = content.trim_end_matches(['\n', '\r']);
        if line.len() > limits.line {
            continue;
        }
        tokens.clear();
        if outer == language {
            lex_line(language, line, &mut state, &mut tokens);
            reader.line(number, line, &tokens);
        } else {
            let regions = lex_parts(outer, line, &mut state, &mut tokens);
            if let Some(part) = part_in(language, line, &regions) {
                tokens = tokens_in(&tokens, &part);
                reader.line(number, &line[part], &tokens);
            }
        }
        if reader.found.names.len() >= MOST || begun.elapsed() > PATIENCE {
            break;
        }
    }
    reader.found
}

/// The first part of `line` that is in `language`, by its `regions`.
fn part_in(language: Language, line: &str, regions: &[Region]) -> Option<Range<usize>> {
    let at = regions
        .iter()
        .position(|region| region.language == language)?;
    let mut behind = regions[at..].iter();
    let end = behind.find(|region| region.language != language);
    let end = end.map_or(line.len(), |region| region.start);
    Some(regions[at].start..end.max(regions[at].start))
}

/// The `tokens` of a line as they are in a `part` of it.
fn tokens_in(tokens: &[Token], part: &Range<usize>) -> Vec<Token> {
    let first = Token {
        start: 0,
        kind: kind_at(tokens, part.start),
    };
    let others = tokens
        .iter()
        .filter(|token| part.start < token.start && token.start < part.end);
    let others = others.map(|token| Token {
        start: token.start - part.start,
        ..*token
    });
    std::iter::once(first).chain(others).collect()
}

/// As much of `text` as is kept: a line can hold a thousand names that share one long type.
fn cut(text: &str) -> &str {
    &text[..text.floor_char_boundary(LONGEST)]
}

/// What is kept of `gives`, the type or the value of a name. The texts in a long value say
/// nothing that counts. Of one that is long without them nothing is kept, because its
/// beginning alone can have another type.
fn kept(gives: &str) -> Cow<'_, str> {
    if gives.len() <= LONGEST || !gives.starts_with(['=', '*']) {
        return cut(gives).into();
    }
    let short = without_texts(gives);
    if short.len() <= LONGEST {
        short.into()
    } else {
        "".into()
    }
}

struct Reader {
    language: Language,
    shape: Shape,
    /// The line of the cursor, for which the names in functions count.
    cursor: Option<usize>,
    holders: Vec<Holder>,
    open: Option<Open>,
    /// A `struct` of C whose name stands behind it: how far it is indented, and
    /// where its fields begin among the names.
    nameless: Option<(usize, usize)>,
    /// What the function read last takes, and to what it belongs by its name.
    takes: String,
    of: String,
    /// Its place among the names, unless it says itself what it gives.
    current: Option<usize>,
    /// The word of Python behind an `@` in the line before.
    mark: String,
    /// Whether the lines lie in the brackets of a `const (` or `var (` of Go, and
    /// whether that is the first.
    block: Option<bool>,
    /// A type of C whose other name stands behind it: how far it is indented, and its
    /// name.
    renamed: Option<(usize, String)>,
    /// Whether the lines lie between an `@interface` and its `@end`, which nobody
    /// indents.
    is_between: bool,
    number: usize,
    found: Scan,
}

impl Reader {
    fn line(&mut self, number: usize, line: &str, tokens: &[Token]) {
        self.number = number;
        if self.cursor == Some(number) {
            self.note_cursor(line);
        }
        if let Some(open) = self.open.take() {
            let pieces = pieces(line, tokens, self.language);
            if pieces.len() <= PIECES {
                self.follow(open, number, line, &pieces);
            }
            return;
        }
        let Some(first) = line.trim_start().chars().next() else {
            return;
        };
        if first == '@' && line.trim_start().starts_with("@end") {
            self.is_between = false;
            self.holders.clear();
            return;
        }
        let level = self.level(line);
        // Most lines lie in functions and define nothing that counts elsewhere.
        let has = |kind: TokenKind| tokens.iter().any(|token| token.kind == kind);
        let is_inside = matches!(self.holders.last(), Some(holder)
            if holder.what == What::Function && holder.level < level);
        let is_wanted = self.cursor.is_some_and(|cursor| number <= cursor);
        let says_own = || {
            let own = self.shape.own.iter().copied();
            { own.chain(["@", "class", "struct"]) }.any(|own| line.contains(own))
                || line.trim_start().starts_with("return ")
        };
        if is_inside && !is_wanted && !has(TokenKind::Function) && !says_own() {
            return;
        }
        if first == '@' && self.language == Language::Python {
            line.trim_start()[1..].trim_end().clone_into(&mut self.mark);
            return;
        }
        if first == '#' && line.trim_start().starts_with("#define") {
            self.define_macro(line);
            return;
        }
        // What the preprocessor reads stands at the edge, also in a function.
        let has_preprocessor = matches!(
            self.language,
            Language::C | Language::Cpp | Language::CSharp | Language::ObjectiveC
        );
        if first == '#' && has_preprocessor {
            return;
        }
        let pieces = pieces(line, tokens, self.language);
        let Some(first) = pieces.first().filter(|_| pieces.len() <= PIECES) else {
            return;
        };
        if pieces.iter().all(|piece| piece.sort == Sort::Text) {
            return;
        }

        if first.is(")") {
            self.block = None;
        }
        // The word stands alone in Ruby.
        let is_label = pieces.len() < 4
            && (pieces.last().is_some_and(|last| last.is(":"))
                || self.language == Language::Ruby && pieces.len() == 1)
            && LABELS.has(first.text, false);
        if is_label {
            let mut around = self.holders.iter_mut().rev();
            if let Some(holder) = around.find(|holder| holder.what != What::Function) {
                holder.is_open = first.is("public");
            }
            return;
        }
        if is_wanted {
            self.imports(line, &pieces);
        }
        // The end of something, more of its head, the end of a long string, or a place
        // that a jump leads to.
        let is_head = GOES_ON.has(first.text, false)
            || first.sort == Sort::Text
            || (first.sort == Sort::Sign && "})]{:,;|=<?".contains(first.text))
            || matches!(&*pieces, [name, colon] if name.is_name() && colon.is(":"));
        if !is_head {
            self.end_down_to(level, is_wanted);
        }
        if self.is_companion(&pieces, level) || pieces.iter().all(|own| own.sort == Sort::Sign) {
            return;
        }
        let has_objc = matches!(self.language, Language::ObjectiveC | Language::Cpp);
        if has_objc && self.line_of_objc(line, &pieces, level) {
            return;
        }
        let begun = self.found.names.len();
        let has_sign = pieces.iter().find(|piece| piece.sort != Sort::Keyword);
        let has_sign = has_sign.is_some_and(|piece| piece.is("#"));
        let (is_static, is_shut) = self.marks(&pieces);
        let definitions = outline::definitions(line, tokens, self.language);
        if definitions.is_empty() {
            self.values(number, line, &pieces, level);
        } else {
            self.define(number, line, &pieces, level, definitions);
        }
        for own in &mut self.found.names[begun..] {
            let is_part = !own.owner.is_empty() && own.kind != Kind::Type;
            own.is_static |= is_part && is_static;
            // Python, Dart and JavaScript say it with the name.
            own.is_shut |=
                is_part && (is_shut || own.name.starts_with('_') && !own.name.starts_with("__"));
            // The sign belongs to the name in JavaScript.
            if is_part && has_sign {
                own.name = format!("#{}", own.name).into();
            }
        }
    }

    /// What is indented as far as `level` or farther ends before a line that is no more.
    /// The variables of its functions count for no cursor behind it.
    fn end_down_to(&mut self, level: usize, is_wanted: bool) {
        let ends = |holder: &&Holder| holder.level >= level && holder.what == What::Function;
        if is_wanted && let Some(first) = self.holders.iter().find(ends) {
            let line = first.line;
            self.found.locals.retain(|local| local.line < line);
        }
        self.holders.retain(|holder| holder.level < level);
    }

    /// Whether what a line defines belongs to the type itself, and whether only the
    /// type uses it, by the words before the first name and by what the line lies in.
    fn marks(&self, pieces: &[Piece<'_>]) -> (bool, bool) {
        let is_word = |piece: &&Piece<'_>| !piece.is_name();
        let words: Vec<&str> = { pieces.iter().take_while(is_word) }
            .map(|piece| piece.text)
            .collect();
        let has = |all: &[&str]| words.iter().any(|word| all.contains(word));
        let holder = self.holders.last();
        let is_open =
            holder.is_none_or(|holder| holder.is_open) || has(&["pub", "public", "internal"]);
        let is_shut = has(&["private", "fileprivate", "protected", "#"]);
        // A value that never changes belongs to the type in some languages.
        let is_fixed = matches!(self.language, Language::CSharp | Language::Php) && has(&["const"]);
        let is_static = is_fixed
            || has(&["static"])
            || matches!(self.mark.as_str(), "staticmethod" | "classmethod")
            || holder.is_some_and(|holder| holder.is_static);
        (is_static, is_shut || !is_open)
    }

    /// The functions and types that a line defines, each with where its name lies and
    /// the word before it.
    fn define(
        &mut self,
        number: usize,
        line: &str,
        pieces: &[Piece<'_>],
        level: usize,
        definitions: Vec<(Range<usize>, String)>,
    ) {
        let mut is_first = true;
        for (range, word) in definitions {
            let Some(at) = pieces.iter().position(|piece| piece.at >= range.start) else {
                continue;
            };
            let what = if word.is_empty() {
                self.function(number, line, pieces, (at, &line[range.clone()]));
                What::Function
            } else {
                if pieces[0].is("typedef") {
                    self.renamed = Some((level, line[range.clone()].to_owned()));
                }
                self.define_type(line, pieces, at, (&line[range.clone()], &word), range.end)
            };
            // The others of the line lie in the first one, and so do the next lines.
            if std::mem::take(&mut is_first) {
                let mut holder = Holder::new(number, level, what);
                holder.is_bare = self.has_bare_values(&pieces[..at]);
                // What an object of Kotlin and Scala has belongs to its name.
                holder.is_static = word == "object";
                holder.is_open = match self.language {
                    Language::CSharp => word == "interface",
                    Language::Cpp => word != "class",
                    // What a trait asks for is as open as the trait.
                    Language::Rust => {
                        word == "trait" || word == "enum" || line[range].contains(" for ")
                    }
                    _ => true,
                };
                self.holders.push(holder);
            }
        }
    }

    /// How far `line` is indented. What nobody indents counts as if somebody did.
    fn level(&self, line: &str) -> usize {
        outline::indentation(line) + usize::from(self.is_between)
    }

    /// Notes in which type the cursor lies, whose line is `line`.
    fn note_cursor(&mut self, line: &str) {
        let level = self.level(line);
        let mut around = { self.holders.iter().rev() }.filter(|holder| holder.level < level);
        // A function outside of its type can say with its name to which it belongs.
        let innermost = around.clone().next();
        let is_in_function = innermost.is_some_and(|holder| holder.what == What::Function);
        let of = Some(&self.of)
            .filter(|of| is_in_function && !of.is_empty())
            .cloned();
        self.found.around =
            { around.by_ref().map(|holder| &holder.what) }.find_map(|what| match what {
                What::Type(name) | What::Enum(name) | What::Object(name) => Some(name.clone()),
                What::Function | What::Space => None,
            });
        if self.found.around.is_none() {
            self.found.around = of;
        }
    }

    fn add(&mut self, (name, kind): (&str, Kind), owner: &str, takes: &str, gives: &str) {
        self.found.names.push(Defined {
            name: cut(name).into(),
            kind,
            owner: cut(owner).into(),
            takes: cut(takes).into(),
            gives: kept(gives).into(),
            is_static: false,
            is_shut: false,
        });
    }

    fn add_local(&mut self, line: usize, name: &str, gives: &str) {
        if self.cursor.is_some_and(|cursor| line <= cursor) {
            self.found.locals.push(Local {
                name: cut(name).to_owned(),
                gives: kept(gives).into_owned(),
                line,
            });
        }
    }

    /// The type that a line lies in, directly or with `through` also in one of its
    /// functions.
    fn owner(&self, through: bool) -> Option<&str> {
        for holder in self.holders.iter().rev() {
            match &holder.what {
                What::Type(name) | What::Enum(name) | What::Object(name) => return Some(name),
                What::Function if through => {}
                What::Function | What::Space => return None,
            }
        }
        None
    }

    /// The names of a line that defines no function and no type.
    fn values(&mut self, number: usize, line: &str, pieces: &[Piece<'_>], level: usize) {
        // What the types stand for that a template has is told where it is used.
        if self.end_of_nameless(pieces, level)
            || pieces[0].is("template")
            || self.renames(line, pieces)
            || self.in_block(line, pieces)
            || self.assigned_function(number, line, pieces, level)
        {
            return;
        }
        // `test "a high tide" {` of Zig
        if self.language == Language::Zig && pieces[0].is("test") {
            let holder = Holder::new(number, level, What::Function);
            self.holders.push(holder);
            return;
        }
        if self.begins_nameless(line, pieces, level) {
            return;
        }
        let holder = self.holders.last_mut();
        let Some(holder) = holder.filter(|holder| holder.what != What::Space) else {
            let begun = self.found.names.len();
            self.outer(number, line, pieces);
            // What stands in the next lines belongs to an object.
            let has_objects = matches!(
                self.language,
                Language::JavaScript | Language::TypeScript | Language::Tsx | Language::Lua
            );
            if has_objects
                && self.found.names.len() == begun + 1
                && pieces.last().is_some_and(|last| last.is("{"))
                && pieces[pieces.len() - 2].is("=")
            {
                let name = self.found.names[begun].name.to_string();
                let holder = Holder::new(number, level, What::Object(name));
                self.holders.push(holder);
            }
            return;
        };
        let (what, is_bare) = (holder.what.clone(), holder.is_bare);
        if what == What::Function {
            self.in_function(number, line, pieces);
            return;
        }
        let is_direct = *holder.body.get_or_insert(level) == level;
        if !is_direct {
            return;
        }
        match what {
            What::Enum(owner) => {
                if !self.cases(pieces, &owner, is_bare) {
                    self.fields(line, pieces, &owner);
                }
            }
            What::Type(owner) => self.fields(line, pieces, &owner),
            What::Object(owner) => self.values_of(line, pieces, &owner),
            What::Function | What::Space => {}
        }
    }

    /// The names of a line that lies in nothing.
    fn outer(&mut self, number: usize, line: &str, pieces: &[Piece<'_>]) {
        for found in declared(line, pieces, self.shape, Place::Lines) {
            let is_constant = self.is_constant(&found);
            let kind = if is_constant {
                Kind::Constant
            } else {
                Kind::Variable
            };
            self.add(
                (found.name, kind),
                "",
                "",
                self.without_const(&found.gives).to_owned().as_str(),
            );
            self.add_local(number, found.name, &found.gives);
        }
        for (name, gives) in held(line, pieces, self.language) {
            self.add_local(number, name, &gives);
        }
    }

    /// The names of a line in a function: those of the object, and where the
    /// cursor is behind it those of the function.
    fn in_function(&mut self, number: usize, line: &str, pieces: &[Piece<'_>]) {
        self.returned(line, pieces);
        let of = || (!self.of.is_empty()).then(|| self.of.clone());
        if let Some((name, gives)) = own_field(line, pieces, self.shape)
            && let Some(owner) = self.owner(true).map(str::to_owned).or_else(of)
        {
            let is_known = |own: &Defined| *own.owner == *owner && *own.name == *name;
            if !self.found.names.iter().rev().take(BACK).any(is_known) {
                let gives = self.type_of(&gives).unwrap_or(gives);
                self.add((name, Kind::Field), &owner, "", &gives);
                // Nobody else sees those of Ruby.
                if let Some(own) = self.found.names.last_mut() {
                    own.is_shut = self.language == Language::Ruby;
                }
            }
        }
        if self.cursor.is_none_or(|cursor| number > cursor) {
            return;
        }
        for found in declared(line, pieces, self.shape, Place::Lines) {
            self.add_local(number, found.name, &found.gives);
        }
        for (name, gives) in held(line, pieces, self.language) {
            self.add_local(number, name, &gives);
        }
    }

    /// The names that a line gives to modules.
    fn imports(&mut self, line: &str, pieces: &[Piece<'_>]) {
        let Some(first) = pieces
            .first()
            .filter(|first| first.is_of(&["import", "from", "use"]))
        else {
            return;
        };
        if self.language == Language::Python && first.is("import") {
            // `import os.path, numpy as np`
            for part in line[first.end()..].split(',') {
                let mut words = part.split_whitespace();
                let Some(module) = words.next() else {
                    continue;
                };
                let name = match (words.next(), words.next()) {
                    (Some("as"), Some(name)) => name,
                    _ => module.split('.').next().unwrap_or(module),
                };
                let of = if name == module.split('.').next().unwrap_or(module) {
                    name
                } else {
                    module
                };
                self.found.modules.push((name.to_owned(), of.to_owned()));
            }
            return;
        }
        let Some(named) = pieces.iter().position(|piece| piece.is("as")) else {
            return;
        };
        let Some(name) = pieces.get(named + 1).filter(|piece| piece.is_name()) else {
            return;
        };
        // `import * as tide from "./tide"`, or what stands before the word.
        let text = pieces.iter().find(|piece| piece.sort == Sort::Text);
        let of = text.map_or(&line[first.end()..pieces[named].at], |text| text.text);
        let of = of.trim_matches(['"', '\'', '`', ' ', ';']);
        self.found
            .modules
            .push((name.text.to_owned(), of.to_owned()));
    }
}

#[cfg(test)]
mod tests;
