//! The names that one line defines, each with its type or its value, by the way in which
//! a language writes them.

use super::cut;
use crate::lang::Language;
use crate::lex::words::{Words, words};
use crate::lex::{State, is_constant, lex_line};
use crate::names::pieces::{Piece, Sort, behind_bracket, pieces};
use crate::names::typed::split;
use crate::names::{Shape, Types};

/// The words before a name that is defined there.
static DECLARING: Words = words!("auto const final global lazy let local my our static val var");
/// Those that stand where a type could, which the value tells then.
pub(super) static INFERRED: Words = words!("auto const dynamic final let val var");
/// The words of the languages that are types themselves.
static BASIC: Words = words!(
    "array auto bool boolean byte char char16_t char32_t char8_t decimal double dynamic float int \
     long nint nuint object sbyte short signed size_t string uint ulong unsigned ushort var void \
     wchar_t"
);
/// The words that a type can have before its name.
static OF_TYPES: Words = words!("class const enum signed struct typename union unsigned");
/// The words behind which nothing is defined.
static NO_TYPE: Words = words!(
    "as await case catch default delete do elif else except extends finally for from goto if import \
     in instanceof is lambda match namespace new package return sizeof switch throw try typeof \
     until using when while with yield"
);

/// A name with its type or its value.
pub(super) struct Found<'a> {
    pub(super) name: &'a str,
    pub(super) gives: String,
    pub(super) is_constant: bool,
}

/// Where names are looked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// Directly in a type.
    Body,
    /// Among the lines of a function or outside of all.
    Lines,
    /// In what a function takes.
    Taken,
}

/// `text` with one blank for each stretch of them.
pub(super) fn in_one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The names that `text`, a part of a line in `language`, defines by itself, such
/// as what a function takes, each with its type.
pub(super) fn taken(text: &str, language: Language, place: Place) -> Vec<(String, String)> {
    let (mut state, mut tokens) = (State::default(), Vec::new());
    if language == Language::Php {
        // Its code stands between tags.
        lex_line(language, "<?php ", &mut state, &mut tokens);
        tokens.clear();
    }
    lex_line(language, text, &mut state, &mut tokens);
    let pieces = pieces(text, &tokens, language);
    let shape = language.definition().shape;
    let found = declared(text, &pieces, shape, place);
    { found.into_iter() }
        .map(|found| (found.name.to_owned(), found.gives))
        .collect()
}

/// The type that the name of a function at piece `at` belongs to by what stands
/// before it, as in `Tide::height`, with the piece at which that begins.
pub(super) fn named_before(pieces: &[Piece<'_>], at: usize) -> Option<(usize, String)> {
    let mut before = at.checked_sub(2)?;
    if !pieces[at - 1].is_of(&["::", ".", "?.", ":"]) {
        return None;
    }
    if pieces[before].is("?") {
        before = before.checked_sub(1)?;
    }
    if pieces[before].is(">") {
        before = before_brackets(pieces, before)?;
    }
    if pieces[before].text == "prototype" {
        before = before.checked_sub(2)?;
    }
    let own = &pieces[before];
    own.is_name().then(|| (before, own.text.to_owned()))
}

/// The piece before the `<` whose `>` is piece `close`.
pub(super) fn before_brackets(pieces: &[Piece<'_>], close: usize) -> Option<usize> {
    let mut depth = 0_usize;
    for (at, piece) in pieces[..=close].iter().enumerate().rev() {
        if piece.is(">") {
            depth += 1;
        } else if piece.is("<") {
            depth -= 1;
        }
        if depth == 0 {
            return at.checked_sub(1);
        }
    }
    None
}

/// The type that stands before the name at piece `at`, as in `List<Tide> tides`;
/// `None` when none does.
pub(super) fn type_before(line: &str, pieces: &[Piece<'_>], at: usize) -> Option<String> {
    let mut from = at;
    // Pointers, lists and what can be missing.
    while let Some(before) = from.checked_sub(1).map(|before| pieces[before]) {
        if before.is_of(&["*", "&", "?", "&&", "^"]) {
            from -= 1;
        } else if before.is("]") {
            let open = pieces[..from].iter().rposition(|piece| piece.is("["))?;
            from = open;
        } else {
            break;
        }
    }
    let mut own = from.checked_sub(1)?;
    if pieces[own].is(">") {
        own = before_brackets(pieces, own)?;
    }
    let is_type = |piece: &Piece<'_>| match piece.sort {
        Sort::Name => true,
        Sort::Keyword => BASIC.has(piece.text, false),
        _ => false,
    };
    if !is_type(&pieces[own]) {
        return None;
    }
    // What the name of the type stands in, and more words of it.
    while let Some(before) = own.checked_sub(1) {
        let is_path =
            pieces[before].is_of(&["::", "."]) && before > 0 && pieces[before - 1].is_name();
        let is_more = pieces[before].sort == Sort::Keyword
            && (OF_TYPES.has(pieces[before].text, false) || BASIC.has(pieces[before].text, false));
        if is_path {
            own = before - 1;
        } else if is_more {
            own = before;
        } else {
            break;
        }
    }
    if let Some(before) = own.checked_sub(1).map(|before| pieces[before]) {
        let is_other = before.sort == Sort::Keyword && NO_TYPE.has(before.text, false);
        let is_value = before.sort == Sort::Sign
            && !before.is_of(&["(", ",", ";", "{", "}", "[", "]", ">", ":", "<", "|", "?"]);
        if is_other || is_value || before.is_name() {
            return None;
        }
    }
    let from = own
        .checked_sub(1)
        .filter(|before| pieces[*before].is("?"))
        .unwrap_or(own);
    Some(in_one_line(&line[pieces[from].at..pieces[at].at]))
}

/// What a function gives by the `rest` of the line behind its brackets.
pub(super) fn given(rest: &str, types: Types) -> String {
    let rest = rest.trim();
    let head = rest.split('{').next().unwrap_or(rest);
    let is_arrow = head.contains("->") && !(types == Types::BehindColon && rest.starts_with(':'));
    let behind = match types {
        // Words such as `async` can stand before the arrow.
        _ if is_arrow => rest.split_once("->").map(|(_, behind)| behind),
        Types::BehindColon => rest.strip_prefix(':'),
        Types::Behind => Some(rest),
        Types::Nowhere | Types::Before => None,
    };
    let Some(behind) = behind else {
        return String::new();
    };
    let mut depth = 0_usize;
    let mut end = behind.len();
    let mut before = ' ';
    for (at, own) in behind.char_indices() {
        match own {
            '(' | '[' | '<' => depth += 1,
            '>' if matches!(before, '-' | '=') => {}
            ')' | ']' | '>' => depth = depth.saturating_sub(1),
            '{' | ';' | '=' if depth == 0 => end = at,
            // The head of a function of Python ends so.
            ':' if depth == 0 && is_arrow && !behind[at..].starts_with("::") && before != ':' => {
                end = at;
            }
            _ => {}
        }
        if end < behind.len() {
            break;
        }
        before = own;
    }
    let given = &behind[..end];
    let given = given.split(" where ").next().unwrap_or(given);
    in_one_line(given)
}

/// What a type is that another one stands for, by the `head` behind its name.
pub(super) fn another(line: &str, head: &[Piece<'_>]) -> String {
    let head = match head.first() {
        Some(first) if first.is("=") => &head[1..],
        _ => head,
    };
    let is_new = |piece: &Piece<'_>| piece.is_of(&["struct", "interface", "func", "enum"]);
    match (head.first(), head.last()) {
        (Some(first), Some(last)) if !is_new(first) => in_one_line(&line[first.at..last.end()]),
        _ => String::new(),
    }
}

/// The types that a type is built on, by the `head` behind its name.
pub(super) fn bases(line: &str, head: &[Piece<'_>]) -> String {
    let mut found: Vec<&str> = Vec::new();
    let mut at = 0;
    while let Some(piece) = head.get(at) {
        if piece.is("where") {
            break;
        }
        // `metaclass=Meta`, and who does the work of an interface in Kotlin.
        if head.get(at + 1).is_some_and(|next| next.is("=")) {
            at += 3;
            continue;
        }
        if piece.is("by") {
            at += 2;
            continue;
        }
        if !piece.is_name() {
            at += 1;
            continue;
        }
        let mut end = at + 1;
        while head.get(end).is_some_and(|next| next.is_of(&[".", "::"])) {
            end += 2;
        }
        if head.get(end).is_some_and(|next| next.is_of(&["<", "["])) {
            end = behind_bracket(head, end);
        }
        let end = end.min(head.len());
        found.push(&line[piece.at..head[end - 1].end()]);
        at = end;
        // What the constructor of the type is given.
        if head.get(at).is_some_and(|next| next.is("(")) {
            at = behind_bracket(head, at);
        }
    }
    found.join(", ")
}

/// The field that a line in a function gives to its object, as in
/// `self.height = 3`, with its type or its value.
pub(super) fn own_field<'a>(
    line: &str,
    pieces: &[Piece<'a>],
    shape: Shape,
) -> Option<(&'a str, String)> {
    let first = pieces.first()?;
    // `@height = 3` of Ruby
    let at = if first.is("@") {
        1
    } else if shape.own.contains(&first.text) && pieces.get(1)?.is_of(&[".", "->"]) {
        2
    } else {
        return None;
    };
    let name = pieces.get(at).filter(|piece| piece.is_name())?;
    let next = pieces.get(at + 1)?;
    if next.is(":") {
        let end = pieces[at + 2..].iter().position(|piece| piece.is("="));
        let end = end.map_or(line.len(), |end| pieces[at + 2 + end].at);
        return Some((name.text, in_one_line(&line[next.end()..end])));
    }
    next.is("=")
        .then(|| (name.text, value(&line[next.end()..])))
}

/// `text` as the value of a name.
pub(super) fn value(text: &str) -> String {
    // Another name can follow behind a comma.
    let text = split(text, ',')[0];
    let text = text.trim().trim_end_matches(';').trim_end();
    if text.is_empty() {
        String::new()
    } else {
        format!("={text}")
    }
}

/// The names in `line` that stand for what something holds or that a value is
/// taken out into: `for tide in tides`, `if let Some(tide) = found`, and
/// `with open(path) as file`.
pub(super) fn held<'a>(
    line: &str,
    pieces: &[Piece<'a>],
    language: Language,
) -> Vec<(&'a str, String)> {
    if language == Language::Zig {
        return captured(line, pieces);
    }
    let mut found = Vec::new();
    let is_loop = pieces.iter().any(|piece| piece.is_of(&["for", "foreach"]));
    for (at, piece) in pieces.iter().enumerate() {
        let before = at.checked_sub(1).map(|before| pieces[before]);
        let Some(before) = before else {
            continue;
        };
        // `tide <- harbor.tides(3)` of Scala, whose `for` can be in a line above.
        if language == Language::Scala && piece.is("<-") && before.is_name() {
            let of = up_to_block(&line[piece.end()..]);
            let of = [" do", " if ", " yield"]
                .iter()
                .fold(of, |of, word| of.split(word).next().unwrap_or(of));
            found.push((before.text, format!("*{}", of.trim())));
            break;
        }
        if is_loop && piece.is_of(&["in", "of", ":", ":="]) && before.is_name() {
            // `range` of Go says that it is one.
            let next = pieces.get(at + 1);
            let is_range = next.is_some_and(|next| next.is("range"));
            if piece.is(":=") && !is_range {
                continue;
            }
            let from = if is_range {
                next.map_or(piece.end(), Piece::end)
            } else {
                piece.end()
            };
            found.push((before.text, format!("*{}", up_to_block(&line[from..]))));
            break;
        }
        let is_taken_out = piece.is("=") && before.is(")") && at >= 4 && pieces[at - 3].is("(");
        if is_taken_out && pieces[at - 2].is_name() {
            found.push((
                pieces[at - 2].text,
                format!("*{}", up_to_block(&line[piece.end()..])),
            ));
        }
        if piece.is_name() && before.is("as") {
            let first = pieces[0];
            if first.is("with") {
                let of = up_to_block(&line[first.end()..before.at]);
                found.push((piece.text, format!("={of}")));
            } else if first.is_of(&["except", "catch"]) {
                found.push((piece.text, in_one_line(&line[first.end()..before.at])));
            }
        }
    }
    found
}

/// The names between the strokes of Zig: `for (tides) |tide|`, and
/// `if (harbor.first()) |tide|`.
fn captured<'a>(line: &str, pieces: &[Piece<'a>]) -> Vec<(&'a str, String)> {
    let Some(stroke) = { pieces.windows(2) }
        .position(|two| two[0].is_of(&[")", "=>", "catch", "else"]) && two[1].is("|"))
    else {
        return Vec::new();
    };
    let names = pieces[stroke + 2..]
        .iter()
        .take_while(|piece| !piece.is("|"));
    let names = names.filter(|piece| piece.is_name());
    let word = pieces
        .iter()
        .position(|piece| piece.is_of(&["for", "if", "while"]));
    let open = word.filter(|word| pieces.get(word + 1).is_some_and(|next| next.is("(")));
    let of = open.filter(|open| behind_bracket(pieces, open + 1) == stroke + 1);
    let values = of.map_or_else(Vec::new, |open| {
        split(&line[pieces[open + 1].end()..pieces[stroke].at], ',')
    });
    let sign = if of.is_some_and(|word| pieces[word].is("for")) {
        '*'
    } else {
        '='
    };
    { names.enumerate() }
        .map(|(at, name)| {
            let value = values
                .get(at)
                .map(|value| format!("{sign}{}", value.trim()));
            (name.text, value.unwrap_or_default())
        })
        .collect()
}

/// `text` up to where the block behind it begins, or the bracket around it ends.
pub(super) fn up_to_block(text: &str) -> &str {
    let mut depth = 0_usize;
    for (at, own) in text.char_indices() {
        match own {
            '(' | '[' => depth += 1,
            ')' | ']' if depth == 0 => return text[..at].trim(),
            ')' | ']' => depth -= 1,
            '{' | ':' | ';'
                if depth == 0 && !text[at..].starts_with("::") && !text[..at].ends_with(':') =>
            {
                return text[..at].trim();
            }
            _ => {}
        }
    }
    text.trim()
}

/// The names that `pieces` of `line` define with a type or a value.
pub(super) fn declared<'a>(
    line: &str,
    pieces: &[Piece<'a>],
    shape: Shape,
    place: Place,
) -> Vec<Found<'a>> {
    let mut found: Vec<Found<'a>> = match shape.types {
        Types::BehindColon => behind_colon(line, pieces, place),
        Types::Before => before_names(line, pieces, place),
        Types::Behind => behind_names(line, pieces, place),
        Types::Nowhere => Vec::new(),
    };
    if place == Place::Taken {
        let is_nowhere = shape.types == Types::Nowhere;
        let mut others = Vec::new();
        // PHP says a type only where it wants to.
        let has_signs = pieces.iter().any(|piece| piece.text.starts_with('$'));
        if is_nowhere || shape.types == Types::BehindColon || has_signs {
            others = without_type(line, pieces, shape);
        }
        // Behind words of its own a language can have more of them.
        let names = pieces.iter().filter(|piece| is_nowhere && piece.is_name());
        others.extend(names.map(|piece| Found {
            name: piece.text,
            gives: String::new(),
            is_constant: false,
        }));
        for own in others {
            if !found.iter().any(|known| known.name == own.name) {
                found.push(own);
            }
        }
        return found;
    }
    if found.is_empty() {
        found.extend(assigned(line, pieces, shape, place));
    }
    found
}

/// Whether the words before piece `at` say that what it names never changes.
pub(super) fn is_fixed(pieces: &[Piece<'_>], at: usize) -> bool {
    pieces[..at]
        .iter()
        .any(|piece| piece.is_of(&["const", "define"]))
        || is_constant(pieces[at].text)
}

/// What a function takes of which nobody says the type, such as `rows` and `color` in
/// `(rows, { color = "navy" })`.
pub(super) fn without_type<'a>(line: &str, pieces: &[Piece<'a>], shape: Shape) -> Vec<Found<'a>> {
    let mut found = Vec::new();
    // In brackets of another kind only those of braces and square ones hold names.
    let mut open: Vec<&str> = Vec::new();
    let mut at = 0;
    while let Some(piece) = pieces.get(at) {
        let own = at;
        at += 1;
        if piece.is_of(&["(", "[", "{", "<"]) {
            open.push(piece.text);
            continue;
        }
        if piece.is_of(&[")", "]", "}", ">"]) {
            open.pop();
            continue;
        }
        // Behind a colon such signs belong to a type, as in `boat: &mut Boat`.
        let is_sign = |piece: &&Piece<'_>| piece.is_of(&["...", "*", "**", "&", "mut"]);
        let before = pieces[..own].iter().rev().find(|piece| !is_sign(piece));
        let is_begun = before.is_none_or(|before| before.is_of(&["(", ",", "{", "["]));
        let is_over = pieces
            .get(own + 1)
            .is_none_or(|next| next.is_of(&[")", ",", "}", "]", "="]));
        let is_there = open.len() < 2 || !open[1..].iter().any(|own| matches!(*own, "(" | "<"));
        if !piece.is_name() || !is_begun || !is_over || !is_there || shape.own.contains(&piece.text)
        {
            continue;
        }
        let given = pieces.get(own + 1).filter(|next| next.is("="));
        let gives = given.map_or_else(String::new, |next| value(&line[next.end()..]));
        found.push(Found {
            name: piece.text,
            gives,
            is_constant: false,
        });
        // The value goes up to the next comma.
        if given.is_some() {
            let mut depth = 0_usize;
            while let Some(piece) = pieces.get(at) {
                if depth == 0 && piece.is_of(&[",", ")", "]", "}"]) {
                    break;
                }
                if piece.is_of(&["(", "[", "{"]) {
                    depth += 1;
                } else if piece.is_of(&[")", "]", "}"]) {
                    depth -= 1;
                }
                at += 1;
            }
        }
    }
    found
}

/// `name: Type`
pub(super) fn behind_colon<'a>(line: &str, pieces: &[Piece<'a>], place: Place) -> Vec<Found<'a>> {
    let mut found = Vec::new();
    let mut depth = 0_usize;
    let mut at = 0;
    while let Some(piece) = pieces.get(at) {
        let own = at;
        at += 1;
        if piece.is_of(&["(", "[", "{"]) {
            depth += 1;
            continue;
        }
        if piece.is_of(&[")", "]", "}"]) {
            depth = depth.saturating_sub(1);
            continue;
        }
        let mut colon = own + 1;
        while pieces
            .get(colon)
            .is_some_and(|next| next.is_of(&["?", "!"]))
        {
            colon += 1;
        }
        if !piece.is_name() || !pieces.get(colon).is_some_and(|next| next.is(":")) {
            continue;
        }
        let is_first = own.checked_sub(1).is_none_or(|before| {
            let before = pieces[before];
            let is_sign = before.is_of(&["(", ",", "|", "&", "*", "#", "$", ";", ".."]);
            (before.sort == Sort::Keyword && !NO_TYPE.has(before.text, false))
                || is_sign
                || before.is_of(&[")", "]"])
                || before.is("{")
        });
        let is_here = place != Place::Body || depth == 0;
        if !is_first || !is_here {
            continue;
        }
        let from = pieces[colon].end();
        let (end, stop) = end_of_type(pieces, colon + 1);
        let gives = in_one_line(line[from..end].trim_end_matches(','));
        let is_given = stop.is_some_and(|stop| pieces[stop].is("="));
        let gives = match stop {
            Some(stop) if gives.is_empty() && is_given => value(&line[pieces[stop].end()..]),
            _ => gives,
        };
        found.push(Found {
            name: piece.text,
            gives,
            is_constant: is_fixed(pieces, own),
        });
        // A value has names of its own.
        if is_given && place != Place::Taken {
            break;
        }
        at = stop.unwrap_or(pieces.len());
    }
    found
}

/// Where the type that begins at piece `from` ends in the line, and the piece that
/// ends it.
pub(super) fn end_of_type(pieces: &[Piece<'_>], from: usize) -> (usize, Option<usize>) {
    let mut depth = 0_usize;
    for (at, piece) in pieces.iter().enumerate().skip(from) {
        let is_end = piece.is_of(&[",", ";", "=", "{", "=>"]) || piece.is("|") && at == from + 1;
        // A function in TypeScript has its arrow behind brackets.
        let is_arrow = piece.is("=>") && at > from && pieces[at - 1].is(")");
        if depth == 0 && is_end && !is_arrow {
            return (piece.at, Some(at));
        }
        if piece.is_of(&["(", "[", "{", "<"]) {
            depth += 1;
        } else if piece.is_of(&[")", "]", "}", ">"]) {
            if depth == 0 {
                return (piece.at, Some(at));
            }
            depth -= 1;
        }
    }
    (pieces.last().map_or(0, Piece::end), None)
}

/// `Type name`
pub(super) fn before_names<'a>(line: &str, pieces: &[Piece<'a>], place: Place) -> Vec<Found<'a>> {
    let mut found: Vec<Found<'a>> = Vec::new();
    let mut depth = 0_usize;
    for (at, piece) in pieces.iter().enumerate() {
        if piece.is_of(&["(", "{"]) {
            depth += 1;
        } else if piece.is_of(&[")", "}"]) {
            depth = depth.saturating_sub(1);
        }
        if place == Place::Body && depth > 0 {
            continue;
        }
        let next = pieces.get(at + 1);
        let ends = |next: &Piece<'_>| {
            next.is_of(&[";", "=", ",", ")", "{", "=>", "[", ":"])
                || (next.is("(") && place == Place::Lines)
                || next.is("in")
        };
        if piece.sort != Sort::Name || !next.is_none_or(ends) {
            continue;
        }
        // More names of the same type: `int low, high;`
        let is_more =
            place != Place::Taken && at > 0 && pieces[at - 1].is(",") && found.last().is_some();
        let of = if is_more {
            found.last().map(|last| last.gives.clone())
        } else {
            type_before(line, pieces, at).map(|of| cut(&of).to_owned())
        };
        let Some(of) = of else {
            continue;
        };
        let is_inferred = of.split_whitespace().all(|word| INFERRED.has(word, false));
        let gives = match next {
            Some(next) if is_inferred && next.is("=") => value(&line[next.end()..]),
            _ if is_inferred => continue,
            _ => of,
        };
        found.push(Found {
            name: piece.text,
            gives,
            is_constant: is_fixed(pieces, at),
        });
        // A value has names of its own.
        if place != Place::Taken && next.is_some_and(|next| next.is_of(&["=", "=>", "(", "{"])) {
            break;
        }
    }
    found
}

/// `name Type`, as Go has it.
pub(super) fn behind_names<'a>(line: &str, pieces: &[Piece<'a>], place: Place) -> Vec<Found<'a>> {
    let mut found: Vec<Found<'a>> = Vec::new();
    let from = match place {
        Place::Lines => match pieces.first() {
            Some(first) if first.is_of(&["var", "const"]) => 1,
            _ => return found,
        },
        Place::Taken => usize::from(pieces.first().is_some_and(|first| first.is("("))),
        Place::Body => 0,
    };
    let is_constant = pieces.first().is_some_and(|first| first.is("const"));
    // The names before the next type.
    let mut names: Vec<&'a str> = Vec::new();
    let mut at = from;
    while let Some(piece) = pieces.get(at).filter(|piece| piece.is_name()) {
        names.push(piece.text);
        at += 1;
        let Some(next) = pieces.get(at) else {
            break;
        };
        if next.is(",") {
            at += 1;
            continue;
        }
        if next.is_of(&["=", ")"]) || next.sort == Sort::Text {
            break;
        }
        let (end, stop) = end_of_type(pieces, at);
        let tag = pieces[at..].iter().find(|piece| piece.sort == Sort::Text);
        let end = tag.map_or(end, |tag| end.min(tag.at));
        let gives = in_one_line(cut(&line[next.at..end]));
        found.extend(names.drain(..).map(|name| Found {
            name,
            gives: gives.clone(),
            is_constant,
        }));
        match stop {
            Some(stop) if pieces[stop].is(",") && place == Place::Taken => at = stop + 1,
            _ => break,
        }
    }
    found
}

/// `name = value`
pub(super) fn assigned<'a>(
    line: &str,
    pieces: &[Piece<'a>],
    shape: Shape,
    place: Place,
) -> Vec<Found<'a>> {
    let is_word = |piece: &&Piece<'_>| piece.sort == Sort::Keyword;
    let words = pieces.iter().take_while(is_word).count();
    let declares = { pieces[..words].iter() }.any(|word| DECLARING.has(word.text, false));
    let mut at = words;
    // `let mut height`, and the sign before a field of its own in JavaScript.
    while pieces.get(at).is_some_and(|piece| piece.is_of(&["#", "&"])) {
        at += 1;
    }
    let mut names = Vec::new();
    while let Some(piece) = pieces.get(at).filter(|piece| piece.is_name()) {
        names.push(at);
        at += 1;
        if !pieces.get(at).is_some_and(|next| next.is(",")) || piece.text.is_empty() {
            break;
        }
        at += 1;
    }
    let Some(sign) = pieces
        .get(at)
        .filter(|sign| sign.is_of(&["=", ":=", "by", "<-"]))
    else {
        return Vec::new();
    };
    if !(declares || shape.assigns || place == Place::Body || sign.is(":=")) {
        return Vec::new();
    }
    // Kotlin says by whom something is given, and not what it is.
    let mut gives = (!sign.is("by")).then(|| value(&line[sign.end()..]));
    { names.into_iter() }
        .map(|at| Found {
            name: pieces[at].text,
            gives: gives.take().unwrap_or_default(),
            is_constant: is_fixed(pieces, at),
        })
        .collect()
}
