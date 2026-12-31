//! The functions that a text defines: what each one takes, also over several lines, and
//! what it gives, as far as the text says it or shows it.

use super::line::{INFERRED, Place, given, in_one_line, named_before, taken, type_before, value};
use super::{Holder, LINES, LONGEST, MAKES_FIELDS, Open, Reader, What, cut, kept};
use crate::lang::Language;
use crate::names::pieces::{Piece, behind_bracket, is_in_name};
use crate::names::typed::{Type, split};
use crate::names::{Kind, Types};

impl Reader {
    /// The function with the name `name`, which begins at piece `at`.
    pub(super) fn function(
        &mut self,
        number: usize,
        line: &str,
        pieces: &[Piece<'_>],
        (at, name): (usize, &str),
    ) {
        if self.cursor.is_some_and(|cursor| number <= cursor) {
            self.found.head = Some((number, name.to_owned()));
        }
        // The end of an object in C++, and a name that nobody can type as one.
        let is_end = at > 0 && pieces[at - 1].is("~");
        let length = name.len();
        let is_macro = at > 1 && pieces[at - 2].text == "macro_rules";
        let name = if is_macro {
            format!("{name}!")
        } else {
            name.to_owned()
        };
        let name = name.as_str();
        // `get first()` is used like a field, and `set first(…)` only gives it something.
        let word = at.checked_sub(1).map_or("", |before| pieces[before].text);
        let has_getters = matches!(
            self.language,
            Language::JavaScript | Language::TypeScript | Language::Tsx
        );
        let is_field = has_getters && word == "get" || self.mark.ends_with("property");
        let is_setter = has_getters && word == "set" || self.mark.ends_with(".setter");
        let is_none = is_end || is_setter || name.contains(['`', ' ']) || name.ends_with('=');
        let is_inner = matches!(self.holders.last(), Some(holder) if holder.what == What::Function);
        // What stands before the name can say to what it belongs.
        let qualified = named_before(pieces, at);
        let begin = qualified.as_ref().map_or(at, |(begin, _)| *begin);
        let mut owner = qualified.map(|(_, owner)| owner);
        // `def self.of(name)` of Ruby
        let is_of_type = self.language == Language::Ruby && at > 1 && pieces[at - 2].text == "self";
        self.of = owner.clone().unwrap_or_default();
        if self.shape.types == Types::Behind
            && let Some(open) = pieces[..at].iter().position(|piece| piece.is("("))
        {
            let mut names = pieces[open + 1..at].iter().filter(|piece| piece.is_name());
            let own = names.next();
            owner = names.next().or(own).map(|name| name.text.to_owned());
            if let (Some(own), Some(owner)) = (own, &owner) {
                self.add_local(number, own.text, &owner.clone());
            }
        }
        let around = self.owner(false).map(str::to_owned);
        // `factory Harbor.none()` of Dart makes an object of its type.
        let is_made = self.language == Language::Dart && owner.is_some() && owner == around;
        let owner = owner.or(around);
        let before = match self.shape.types {
            Types::Before => type_before(line, pieces, begin),
            _ => None,
        };
        // `auto`, whose type stands behind what the function takes.
        let before = before.filter(|before| !INFERRED.has(before, false));
        let index = (!is_none && (!is_inner || owner.is_some())).then(|| {
            let owner = owner.unwrap_or_default();
            // A constructor has no type before it.
            let gives = match before {
                None if name == owner || is_made => owner.clone(),
                before => before.unwrap_or_default(),
            };
            self.add((name, Kind::Function), &owner, "", &gives);
            if let Some(own) = self.found.names.last_mut() {
                own.is_static = is_of_type || is_made;
            }
            self.found.names.len() - 1
        });
        self.mark.clear();
        // The name can have a sign of its own at its end, as `sort!` of Ruby has.
        let end = pieces[at].at + length;
        let mut open = { pieces.iter() }
            .position(|piece| piece.at >= end)
            .unwrap_or(pieces.len());
        if pieces
            .get(open)
            .is_some_and(|piece| piece.is_of(&["<", "["]))
        {
            open = behind_bracket(pieces, open);
        }
        // `name = (…) =>`, `name: function (…)`; in Scala it is what the function gives.
        if self.language != Language::Scala
            && pieces
                .get(open)
                .is_some_and(|piece| piece.is_of(&["=", ":", "<-"]))
        {
            // `name = own => …`
            if let Some([_, own, arrow]) = pieces.get(open..open + 3)
                && own.is_name()
                && arrow.is("=>")
                && let Some(index) = index
            {
                self.found.names[index].takes = format!("({})", own.text).into();
                self.add_local(number, own.text, "");
            }
            let found = pieces[open..].iter().position(|piece| piece.is("("));
            open = found.map_or(pieces.len(), |found| open + found);
        }
        let new = Open {
            is_field,
            index,
            takes: String::new(),
            depth: 0,
            lines: 0,
        };
        if pieces.get(open).is_some_and(|piece| piece.is("(")) {
            self.follow(new, number, line, &pieces[open..]);
        } else {
            let rest = pieces.get(open).map_or("", |piece| &line[piece.at..]);
            self.finish(&new, number, rest);
        }
    }

    /// Follows what a function takes along `pieces`, up to where its brackets
    /// close, which can be in a later line.
    pub(super) fn follow(
        &mut self,
        mut open: Open,
        number: usize,
        line: &str,
        pieces: &[Piece<'_>],
    ) {
        for (index, piece) in pieces.iter().enumerate() {
            if piece.is_of(&["(", "[", "{"]) {
                open.depth += 1;
            } else if piece.is_of(&[")", "]", "}"]) {
                open.depth = open.depth.saturating_sub(1);
            }
            if open.depth == 0 {
                open.takes
                    .push_str(&line[pieces[0].at..pieces[index].end()]);
                // Scala can have more brackets behind the first ones.
                let mut end = index + 1;
                while self.language == Language::Scala
                    && pieces.get(end).is_some_and(|next| next.is("("))
                {
                    end = behind_bracket(pieces, end);
                }
                self.finish(&open, number, &line[pieces[end - 1].end()..]);
                return;
            }
        }
        if let (Some(first), Some(last)) = (pieces.first(), pieces.last())
            && open.takes.len() < LONGEST
        {
            open.takes.push_str(&line[first.at..last.end()]);
            open.takes.push(' ');
        }
        open.lines += 1;
        if open.lines < LINES {
            self.open = Some(open);
        }
    }

    /// Notes what the function `open` takes, and what it gives as far as `rest`
    /// says it, which stands behind its brackets.
    pub(super) fn finish(&mut self, open: &Open, number: usize, rest: &str) {
        let mut takes = in_one_line(&open.takes);
        for (loose, tight) in [("( ", "("), (", )", ")"), (" )", ")")] {
            takes = takes.replace(loose, tight);
        }
        if takes.len() > LONGEST {
            let end = takes.floor_char_boundary(LONGEST);
            takes.truncate(end);
            takes.push_str("\u{2026})");
        }
        // PHP has the type of a value before its name and that of a function behind it.
        let types = match self.language {
            Language::Php => Types::BehindColon,
            // Zig has a colon only for what a function takes.
            Language::Zig => Types::Behind,
            // The colon ends the head.
            Language::Python => Types::Nowhere,
            _ => self.shape.types,
        };
        let gives = given(rest, types);
        // One behind the cursor's line counts nowhere before it.
        if self.cursor.is_some_and(|cursor| number <= cursor) {
            for (name, gives) in taken(&takes, self.language, Place::Taken) {
                self.add_local(number, &name, &gives);
            }
        }
        self.takes.clone_from(&takes);
        self.current = open
            .index
            .filter(|index| gives.is_empty() && self.found.names[*index].gives.is_empty());
        let Some(own) = open.index.map(|index| &mut self.found.names[index]) else {
            return;
        };
        if own.gives.is_empty() {
            own.gives = cut(&gives).into();
        }
        // `fun of(name: String) = Harbor(name)`
        let behind = rest.trim_start();
        let given = behind
            .strip_prefix("=>")
            .or_else(|| behind.strip_prefix('='));
        let given = given
            .map(str::trim_start)
            .filter(|given| !given.starts_with('{'));
        if let Some(given) = given.filter(|_| own.gives.is_empty()) {
            own.gives = kept(&value(given)).into();
        }
        // A function of C# that belongs to the type of what it takes first.
        if let Some(first) = takes.strip_prefix("(this ") {
            let parts = split(first.trim_end_matches(')'), ',');
            let of = parts[0].trim().rsplit_once(' ').map(|(of, _)| of);
            if let Some(of) = of.and_then(Type::read) {
                own.owner = of.name.into();
                takes = format!("({})", parts[1..].join(",").trim());
            }
        }
        if !takes.is_empty() {
            own.takes = takes.as_str().into();
        }
        // Nothing is no type.
        if matches!(&*own.gives, "void" | "Void" | "Unit" | "()") {
            own.gives = "".into();
        }
        if open.is_field {
            (own.kind, own.takes) = (Kind::Field, "".into());
        }
        if matches!(&*own.name, "constructor" | "__construct") {
            let owner = own.owner.clone();
            self.fields_of(&takes, &owner, false);
        }
    }

    /// The fields that a type gets by what its constructor `takes`: those with a word
    /// that says so, or in the head of a type of C# and Java `all` of them.
    pub(super) fn fields_of(&mut self, takes: &str, owner: &str, all: bool) {
        let inner = takes.trim_start_matches('(').trim_end_matches(')');
        for part in split(inner, ',') {
            let first = part.split_whitespace().next().unwrap_or_default();
            let is_field = all || MAKES_FIELDS.has(first, false);
            if !is_field {
                continue;
            }
            for (name, gives) in taken(part.trim(), self.language, Place::Taken) {
                let name = name.trim_start_matches('$');
                self.add((name, Kind::Field), owner, "", &gives);
                let is_shut = matches!(first, "private" | "protected");
                if let Some(own) = self.found.names.last_mut() {
                    own.is_shut = is_shut;
                }
            }
        }
    }

    /// A function that is given to a name behind a dot, as in
    /// `exports.draw = function (rows) {`; returns whether `line` has one.
    pub(super) fn assigned_function(
        &mut self,
        number: usize,
        line: &str,
        pieces: &[Piece<'_>],
        level: usize,
    ) -> bool {
        let has_them = matches!(
            self.language,
            Language::JavaScript | Language::TypeScript | Language::Tsx
        );
        let Some(sign) = pieces
            .iter()
            .position(|piece| piece.is("="))
            .filter(|_| has_them)
        else {
            return false;
        };
        let is_named = sign > 2 && pieces[sign - 1].is_name() && pieces[sign - 2].is(".");
        let behind = pieces[sign + 1..]
            .iter()
            .find(|piece| piece.text != "async");
        let is_arrow = pieces.iter().any(|piece| piece.is("=>"));
        let is_function =
            behind.is_some_and(|next| next.is("function") || next.is("(") && is_arrow);
        if !is_named || !is_function || self.shape.own.contains(&pieces[0].text) {
            return false;
        }
        let begun = self.found.names.len();
        self.function(number, line, pieces, (sign - 1, pieces[sign - 1].text));
        // What a module gives to others stands alone.
        if let Some(own) = self.found.names.get_mut(begun)
            && matches!(&*own.owner, "exports" | "module")
        {
            own.owner = "".into();
        }
        let holder = Holder::new(number, level, What::Function);
        self.holders.push(holder);
        true
    }

    /// Notes what the function around gives, where a language does not say it: a new
    /// object, or itself.
    pub(super) fn returned(&mut self, line: &str, pieces: &[Piece<'_>]) {
        let Some(first) = pieces.first().filter(|first| first.is("return")) else {
            return;
        };
        let Some(index) = self.current else {
            return;
        };
        let makes = pieces.get(1).is_some_and(|next| {
            let is_type = next.is_name() && next.text.starts_with(char::is_uppercase);
            let is_called = pieces.get(2).is_some_and(|sign| sign.is("("));
            next.is("new") || (is_type && is_called)
        });
        let is_own = pieces
            .get(1)
            .is_some_and(|next| self.shape.own.contains(&next.text))
            && pieces.get(2).is_none_or(|sign| sign.is_of(&["(", ";"]));
        let own = &mut self.found.names[index];
        if makes {
            own.gives = kept(&value(&line[first.end()..])).into();
        } else if is_own {
            own.gives = own.owner.clone();
        } else {
            return;
        }
        self.current = None;
    }

    /// The type of the value that a field gets, where that is something that the
    /// function takes, as in `self.name = name`.
    pub(super) fn type_of(&self, gives: &str) -> Option<String> {
        let name = gives.strip_prefix('=')?;
        if !name.chars().all(is_in_name) {
            return None;
        }
        let taken = taken(&self.takes, self.language, Place::Taken);
        let found = taken.into_iter().find(|(own, _)| own == name);
        found
            .map(|(_, gives)| gives)
            .filter(|gives| !gives.is_empty())
    }

    /// The macro of C on `line`.
    pub(super) fn define_macro(&mut self, line: &str) {
        let rest = line.trim_start().trim_start_matches("#define").trim_start();
        let name = rest
            .split(|own| !is_in_name(own))
            .next()
            .unwrap_or_default();
        if name.is_empty() {
            return;
        }
        let behind = &rest[name.len()..];
        let takes = behind
            .starts_with('(')
            .then(|| behind.split_inclusive(')').next());
        let takes = takes.flatten().unwrap_or_default();
        let is_function = !takes.is_empty();
        let kind = if is_function {
            Kind::Function
        } else {
            Kind::Constant
        };
        self.add((name, kind), "", takes, "");
    }
}
