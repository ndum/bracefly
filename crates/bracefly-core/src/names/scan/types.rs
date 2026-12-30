//! The types that a text defines, and what stands in them: fields, the values of an
//! `enum`, and functions without a body.

use super::line::{Found, Place, another, bases, declared, given, type_before, value};
use super::{Holder, OTHERS, Reader, SPACES, What};
use crate::lang::Language;
use crate::lex::is_constant;
use crate::names::pieces::{Piece, Sort, behind_bracket, is_in_name};
use crate::names::typed::Type;
use crate::names::{Kind, Types};

impl Reader {
    /// The type that `word` defines with its name at piece `at`, up to byte `end`
    /// of the line; returns what holds the next lines.
    pub(super) fn define_type(
        &mut self,
        line: &str,
        pieces: &[Piece<'_>],
        at: usize,
        (name, word): (&str, &str),
        end: usize,
    ) -> What {
        let is_module = SPACES.has(word, false) && self.language != Language::Ruby;
        if is_module {
            return What::Space;
        }
        let behind = pieces.iter().position(|piece| piece.at >= end);
        let behind = &pieces[behind.unwrap_or(pieces.len())..];
        if word == "impl" {
            let (base, own) = match name.rsplit_once(" for ") {
                Some((base, own)) => (base.trim(), own),
                None => ("", name),
            };
            let own = Type::read(own).map_or_else(|| own.to_owned(), |own| own.name);
            if !base.is_empty() {
                self.add((&own, Kind::More), "", "", base);
            }
            return What::Type(own);
        }
        let name = name.rsplit(['.', ':']).next().unwrap_or(name);
        // `extension Shout on String` of Dart
        if behind.first().is_some_and(|piece| piece.text == "on") {
            let own = behind.get(1).map_or(name, |piece| piece.text);
            return What::Type(own.to_owned());
        }
        // Zig says behind the name what it is.
        let is_enum = pieces[..at].iter().any(|piece| piece.is("enum"))
            || (self.language == Language::Zig && matches!(word, "enum" | "error"));
        let is_bare = self.has_bare_values(&pieces[..at]);
        let (mut rest, mut generics) = (0, "");
        let is_ruby = self.language == Language::Ruby;
        if !is_ruby && behind.first().is_some_and(|piece| piece.is_of(&["<", "["])) {
            rest = behind_bracket(behind, 0);
            generics = &line[behind[0].at..behind[rest - 1].end()];
        }
        let is_python = self.language == Language::Python;
        if !is_python && behind.get(rest).is_some_and(|piece| piece.is("(")) {
            let from = rest;
            rest = behind_bracket(behind, rest);
            let takes = &line[behind[from].at..behind[rest - 1].end()];
            // `case class Tide(height: Double)` of Scala
            let is_case = pieces[..at].iter().any(|piece| piece.is("case"));
            let all =
                is_case || self.shape.types == Types::Before && self.language != Language::Php;
            self.fields_of(takes, name, all);
        }
        let rest = &behind[rest..];
        let body = rest.iter().position(|piece| piece.is_of(&["{", ";"]));
        let head = &rest[..body.unwrap_or(rest.len())];
        let gives = if OTHERS.has(word, false) {
            another(line, head)
        } else {
            bases(line, head)
        };
        let kind = if word == "extension" {
            Kind::More
        } else {
            Kind::Type
        };
        self.add((name, kind), "", generics, &gives);
        let what = if is_enum {
            What::Enum(name.to_owned())
        } else {
            What::Type(name.to_owned())
        };
        // What stands in the same line.
        if let Some(open) = body.filter(|open| rest[*open].is("{")) {
            let end = behind_bracket(rest, open);
            let is_closed = rest.get(end - 1).is_some_and(|piece| piece.is("}"));
            let inner = &rest[open + 1..end - usize::from(is_closed)];
            let end = inner.last().map_or(0, Piece::end);
            if is_enum {
                self.cases(inner, name, is_bare);
            } else {
                self.fields(&line[..end], inner, name);
            }
        }
        what
    }

    /// Whether the line begins the part of a type of Kotlin that belongs to the type
    /// itself. What it holds counts as that of the type.
    pub(super) fn is_companion(&mut self, pieces: &[Piece<'_>], level: usize) -> bool {
        let is_one = pieces.iter().any(|piece| piece.is("companion"));
        if let Some(owner) = self.owner(false).filter(|_| is_one).map(str::to_owned) {
            let mut holder = Holder::new(self.number, level, What::Type(owner));
            holder.is_static = true;
            self.holders.push(holder);
        }
        is_one
    }

    /// Whether the values of an `enum` stand without its name, by the words before that:
    /// in C always, in C++ unless a `class` stands there.
    pub(super) fn has_bare_values(&self, before: &[Piece<'_>]) -> bool {
        let is_enum = before.iter().any(|piece| piece.is("enum"));
        let is_class = before.iter().any(|piece| piece.is_of(&["class", "struct"]));
        match self.language {
            Language::C | Language::ObjectiveC => is_enum,
            Language::Cpp => is_enum && !is_class,
            _ => false,
        }
    }

    /// What the values of an `enum` belong to that stand without its name: the type
    /// around it, or nothing.
    fn around_enum(&self) -> String {
        let mut around = self.holders.iter().rev().map(|holder| &holder.what);
        match around.find(|what| !matches!(what, What::Enum(_))) {
            Some(What::Type(name)) => name.clone(),
            _ => String::new(),
        }
    }

    /// The values of an `enum` with this name among `pieces`: names between
    /// commas, with what belongs to each behind it, and with `is_bare` those that stand
    /// without its name. Returns whether there are any.
    pub(super) fn cases(&mut self, pieces: &[Piece<'_>], owner: &str, is_bare: bool) -> bool {
        let of = if is_bare {
            self.around_enum()
        } else {
            owner.to_owned()
        };
        let mut at = usize::from(pieces.first().is_some_and(|piece| piece.is("case")));
        let mut has_any = false;
        while let Some(piece) = pieces.get(at) {
            let mut next = at + 1;
            let follows = pieces.get(next);
            let is_case = follows.is_none_or(|next| next.is_of(&[",", "(", "{", "=", ";", ":"]));
            let is_name = piece.is_name() && piece.sort != Sort::Function;
            if !is_name || !is_case {
                return has_any;
            }
            self.add((piece.text, Kind::Constant), &of, "", owner);
            if let Some(own) = self.found.names.last_mut() {
                own.is_static = !of.is_empty();
            }
            has_any = true;
            while let Some(piece) = pieces.get(next) {
                if piece.is_of(&["(", "{", "["]) {
                    next = behind_bracket(pieces, next);
                } else if piece.is(",") {
                    break;
                } else {
                    next += 1;
                }
            }
            at = next + 1;
        }
        has_any
    }

    /// The fields among `pieces` of `line`, which lie directly in the type `owner`.
    pub(super) fn fields(&mut self, line: &str, pieces: &[Piece<'_>], owner: &str) {
        // `attr_reader :height, :hour` of Ruby
        if pieces
            .first()
            .is_some_and(|first| first.text.starts_with("attr_"))
        {
            for piece in &pieces[1..] {
                let name = piece.text.trim_start_matches(':');
                if name.starts_with(is_in_name) {
                    self.add((name, Kind::Field), owner, "", "");
                }
            }
            return;
        }
        if self.shape.types == Types::Behind && self.member_of_go(line, pieces, owner)
            || self.asked_for(line, pieces, owner)
        {
            return;
        }
        for found in declared(line, pieces, self.shape, Place::Body) {
            let is_constant = self.is_constant(&found);
            let kind = if is_constant {
                Kind::Constant
            } else {
                Kind::Field
            };
            let gives = self.without_const(&found.gives);
            // Kotlin says behind it who gives it.
            let gives = [" get(", " by "].iter().fold(gives, |gives, word| {
                gives.split(word).next().unwrap_or(gives)
            });
            // PHP has a sign before its variables, but not behind an arrow.
            let name = found.name.trim_start_matches('$');
            self.add((name, kind), owner, "", gives);
        }
    }

    /// A function in the type `owner` that has no word before it or no body: one that
    /// an interface of TypeScript asks for, what makes an object in Swift and Dart, and
    /// a field of Dart that is calculated. Returns whether `line` has one.
    pub(super) fn asked_for(&mut self, line: &str, pieces: &[Piece<'_>], owner: &str) -> bool {
        let begun = self.found.names.len();
        let words = pieces.iter().take_while(|piece| !piece.is_name()).count();
        let is_open = |at: usize| pieces.get(at).is_some_and(|piece| piece.is_of(&["(", "<"]));
        match self.language {
            Language::TypeScript | Language::Tsx => {
                let Some(name) = pieces.get(words) else {
                    return false;
                };
                let is_missing = pieces.get(words + 1).is_some_and(|piece| piece.is("?"));
                if !is_open(words + 1 + usize::from(is_missing)) {
                    return false;
                }
                let bare: Vec<Piece<'_>> = { pieces.iter().enumerate() }
                    .filter(|(at, _)| !is_missing || *at != words + 1)
                    .map(|(_, piece)| *piece)
                    .collect();
                self.function(self.number, line, &bare, (words, name.text));
            }
            Language::Swift => {
                let Some(at) = pieces.iter().position(|piece| piece.text == "init") else {
                    return false;
                };
                let is_missing = pieces
                    .get(at + 1)
                    .is_some_and(|piece| piece.is_of(&["?", "!"]));
                if !is_open(at + 1 + usize::from(is_missing)) {
                    return false;
                }
                self.function(self.number, line, pieces, (at, "init"));
            }
            Language::Dart => {
                if let Some(at) = pieces.iter().position(|piece| piece.text == "get")
                    && let Some(name) = pieces.get(at + 1).filter(|name| name.is_name())
                {
                    let gives = type_before(line, pieces, at).unwrap_or_default();
                    self.add((name.text, Kind::Field), owner, "", &gives);
                    return true;
                }
                let Some(name) = pieces.get(words).filter(|name| name.text == owner) else {
                    return false;
                };
                let of_name = pieces.get(words + 1).is_some_and(|piece| piece.is("."));
                let at = if of_name { words + 2 } else { words };
                let name = if of_name { pieces.get(at) } else { Some(name) };
                let Some(name) = name.filter(|_| is_open(at + 1)) else {
                    return false;
                };
                self.function(self.number, line, pieces, (at, name.text));
            }
            _ => return false,
        }
        // One that makes an object belongs to the type.
        let is_dart = self.language == Language::Dart;
        if let Some(own) = self.found.names.get_mut(begun) {
            own.owner = owner.into();
            if is_dart {
                own.gives = owner.into();
                own.is_static = &*own.name != owner;
            }
        }
        true
    }

    /// The names of an object that is written out: `name: value`, and `name` alone.
    pub(super) fn values_of(&mut self, line: &str, pieces: &[Piece<'_>], owner: &str) {
        let Some(name) = pieces.first().filter(|name| name.is_name()) else {
            return;
        };
        let gives = match pieces.get(1) {
            Some(next) if next.is_of(&[":", "="]) => value(&line[next.end()..]),
            Some(next) if next.is(",") => format!("={}", name.text),
            None => format!("={}", name.text),
            Some(_) => return,
        };
        self.add((name.text, Kind::Field), owner, "", &gives);
    }

    /// Another name of a type in C, which `line` gives it; returns whether it has one.
    pub(super) fn renames(&mut self, line: &str, pieces: &[Piece<'_>]) -> bool {
        if !matches!(self.language, Language::C | Language::Cpp) {
            return false;
        }
        match pieces {
            [using, name, sign, ..] if using.is("using") && sign.is("=") && name.is_name() => {
                let of = line[sign.end()..].trim().trim_end_matches(';').trim_end();
                self.add((name.text, Kind::Type), "", "", of);
                true
            }
            [typedef, .., name, _] if typedef.is("typedef") && name.is_name() => {
                let of = line[typedef.end()..name.at].trim();
                if of.contains(['(', '{']) {
                    return false;
                }
                self.add((name.text, Kind::Type), "", "", of);
                true
            }
            _ => false,
        }
    }

    /// The names between the brackets of `const (` and `var (` of Go; returns whether
    /// `line` belongs to one.
    pub(super) fn in_block(&mut self, line: &str, pieces: &[Piece<'_>]) -> bool {
        if self.language != Language::Go {
            return false;
        }
        if let [word, open] = pieces
            && word.is_of(&["const", "var"])
            && open.is("(")
        {
            self.block = Some(word.is("const"));
            return true;
        }
        let Some(is_constant) = self.block else {
            return false;
        };
        let kind = if is_constant {
            Kind::Constant
        } else {
            Kind::Variable
        };
        let mut at = 0;
        while let Some(name) = pieces.get(at).filter(|name| name.is_name()) {
            let next = pieces.get(at + 1);
            let sign = pieces.iter().find(|piece| piece.is("="));
            let gives = match (next, sign) {
                (Some(next), sign) if next.is_name() => line
                    [next.at..sign.map_or(line.len(), |sign| sign.at)]
                    .trim()
                    .to_owned(),
                (Some(next), Some(sign)) if next.is("=") => value(&line[sign.end()..]),
                _ => String::new(),
            };
            self.add((name.text, kind), "", "", &gives);
            if !next.is_some_and(|next| next.is(",")) {
                break;
            }
            at += 2;
        }
        true
    }

    /// A type without the word that says that its value never changes. In C it says
    /// something of the type.
    pub(super) fn without_const<'a>(&self, gives: &'a str) -> &'a str {
        let is_c = matches!(self.language, Language::C | Language::Cpp);
        let bare = gives.strip_prefix("const ").filter(|_| !is_c);
        bare.unwrap_or(gives)
    }

    /// Whether what was found never changes: by its name in capitals, or by the word
    /// before it where that says so of the value and not only of the name.
    pub(super) fn is_constant(&self, found: &Found<'_>) -> bool {
        use Language::{C, Cpp, JavaScript, Tsx, TypeScript};
        let is_of_name = matches!(self.language, C | Cpp | JavaScript | Tsx | TypeScript);
        is_constant(found.name) || (found.is_constant && !is_of_name)
    }

    /// A function that an interface of Go asks for, or a type that another one
    /// holds without a name; returns whether `line` has one.
    pub(super) fn member_of_go(&mut self, line: &str, pieces: &[Piece<'_>], owner: &str) -> bool {
        let names: Vec<_> = pieces.iter().filter(|piece| piece.is_name()).collect();
        let Some(first) = pieces.first() else {
            return false;
        };
        if first.is_name() && pieces.get(1).is_some_and(|piece| piece.is("(")) {
            let end = behind_bracket(pieces, 1);
            let takes = &line[pieces[1].at..pieces[end - 1].end()];
            let gives = given(&line[pieces[end - 1].end()..], Types::Behind);
            self.add((first.text, Kind::Function), owner, takes, &gives);
            return true;
        }
        let is_alone = pieces
            .iter()
            .all(|piece| piece.is_name() || piece.is_of(&["*", "."]) || piece.sort == Sort::Text);
        let signs = pieces.iter().filter(|piece| piece.is(".")).count();
        if is_alone && names.len() == 1 + signs {
            let name = names[names.len() - 1].text;
            self.add((owner, Kind::More), "", "", name);
            return true;
        }
        false
    }

    /// The beginning of a `struct` or an `enum` of C that has its name behind it, and
    /// the whole of one in a single line; returns whether `line` has one.
    pub(super) fn begins_nameless(
        &mut self,
        line: &str,
        pieces: &[Piece<'_>],
        level: usize,
    ) -> bool {
        if self.shape.types != Types::Before {
            return false;
        }
        let begins =
            |two: &[Piece<'_>]| two[0].is_of(&["enum", "struct", "union"]) && two[1].is("{");
        let Some(word) = pieces.windows(2).position(begins) else {
            return false;
        };
        let is_enum = pieces[word].is("enum");
        let first = self.found.names.len();
        let what = if is_enum {
            What::Enum(String::new())
        } else {
            What::Type(String::new())
        };
        let mut holder = Holder::new(self.number, level, what);
        holder.is_bare = is_enum;
        self.nameless = Some((level, first));
        self.holders.push(holder);
        let end = behind_bracket(pieces, word + 1);
        let inner = &pieces[word + 2..end.max(word + 2)];
        let is_closed = inner.last().is_some_and(|last| last.is("}"));
        let inner = &inner[..inner.len() - usize::from(is_closed)];
        let to = inner.last().map_or(0, Piece::end);
        if is_enum {
            self.cases(inner, "", true);
        } else {
            self.fields(&line[..to], inner, "");
        }
        if is_closed {
            self.end_of_nameless(&pieces[end - 1..], level);
            self.holders.pop();
        }
        true
    }

    /// The end of a `struct` of C that has its name there, or another one; returns
    /// whether it is one.
    pub(super) fn end_of_nameless(&mut self, pieces: &[Piece<'_>], level: usize) -> bool {
        if let Some((_, own)) = self
            .renamed
            .take_if(|(at, _)| *at == level && pieces[0].is("}"))
        {
            if let Some(name) = pieces[1..].iter().find(|piece| piece.is_name())
                && name.text != own
            {
                self.add((name.text, Kind::Type), "", "", &own);
            }
            return true;
        }
        let Some((_, first)) = self.nameless.filter(|(own, _)| *own == level) else {
            return false;
        };
        if !pieces[0].is("}") {
            return false;
        }
        self.nameless = None;
        let Some(name) = pieces[1..].iter().find(|piece| piece.is_name()) else {
            return true;
        };
        for own in &mut self.found.names[first..] {
            // The values of an `enum` belong to nothing.
            if own.kind == Kind::Constant && own.gives.is_empty() {
                own.gives = name.text.into();
            } else if own.owner.is_empty() {
                own.owner = name.text.into();
            }
        }
        self.add((name.text, Kind::Type), "", "", "");
        true
    }
}
