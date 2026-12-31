//! What stands before a dot, taken apart: a name or a value, and the steps that
//! lead from it to the next one, as in `harbor.tides(3)[0].height`.

use super::pieces::is_in_name;
use super::typed::inside;

/// A step of an expression.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step<'a> {
    /// A name at the start or behind a dot, with what stands in the `<…>` behind
    /// it.
    Name(&'a str, &'a str),
    /// What the name before gives, or an object of the type before.
    Call,
    /// One of what the value before holds.
    Item,
    /// What the value before has if it is there, as `?` of Rust gives it.
    Taken,
    /// A string, a number, a list with what stands in it, and a table.
    Text,
    Number(&'a str),
    List(&'a str),
    Table,
    /// A list or a table that says itself what it holds, as `<String>[]` of Dart does.
    Holds(&'a str, char),
    /// An expression in brackets.
    Inner(&'a str),
    /// The value is taken as one of this type.
    As(&'a str),
    /// What a promise holds.
    Awaited,
}

/// The words before a value that say what is done with it.
const BEFORE: [&str; 9] = [
    "new", "try", "await", "yield", "return", "mut", "const", "ref", "not",
];

/// The end of the string that begins `text` with its quote.
fn end_of_text(text: &str) -> usize {
    let Some(quote) = text.chars().next() else {
        return 0;
    };
    let long: String = [quote; 3].iter().collect();
    let (from, close) = if text.starts_with(&long) {
        (long.len(), long)
    } else {
        (quote.len_utf8(), quote.to_string())
    };
    let mut at = from;
    while let Some(own) = text[at..].chars().next() {
        if own == '\\' {
            at += 1 + text[at + 1..].chars().next().map_or(0, char::len_utf8);
        } else if text[at..].starts_with(&close) {
            return at + close.len();
        } else {
            at += own.len_utf8();
        }
    }
    text.len()
}

/// `text` with nothing between its quotation marks.
pub(super) fn without_texts(text: &str) -> String {
    let (mut found, mut at) = (String::new(), 0);
    while let Some(next) = text[at..].chars().next() {
        found.push(next);
        if matches!(next, '"' | '\'' | '`') {
            found.push(next);
            at += end_of_text(&text[at..]);
        } else {
            at += next.len_utf8();
        }
    }
    found
}

/// What stands in the brackets that begin `text`, and what follows them.
fn bracket(text: &str) -> (&str, &str) {
    let close = match text.as_bytes().first() {
        Some(b'(') => ')',
        Some(b'[') => ']',
        Some(b'{') => '}',
        _ => '>',
    };
    inside(&text[1..], close)
}

/// The steps of the value that `text` begins with; an empty list when it is none
/// that has members.
pub(super) fn steps(text: &str) -> Vec<Step<'_>> {
    let mut found = Vec::new();
    let mut is_awaited = false;
    let mut rest = text.trim_start();
    loop {
        let bare = rest.trim_start_matches(['&', '*', '-']).trim_start();
        let word = bare
            .split(|own| !is_in_name(own))
            .next()
            .unwrap_or_default();
        let behind = &bare[word.len()..];
        let is_word = BEFORE.contains(&word) && behind.starts_with([' ', '\t', '!', '?']);
        if !is_word && bare.len() == rest.len() {
            break;
        }
        is_awaited |= is_word && word == "await";
        rest = if is_word {
            behind.trim_start_matches(['!', '?']).trim_start()
        } else {
            bare
        };
    }
    let Some(first) = rest.chars().next() else {
        return found;
    };
    match first {
        '"' | '\'' | '`' => {
            found.push(Step::Text);
            rest = &rest[end_of_text(rest)..];
        }
        '[' => {
            let (inner, behind) = bracket(rest);
            found.push(Step::List(inner));
            rest = behind;
        }
        '<' => {
            let (inner, behind) = bracket(rest);
            let Some(open) = behind.chars().next().filter(|own| matches!(own, '[' | '{')) else {
                return found;
            };
            found.push(Step::Holds(inner, open));
            rest = bracket(behind).1;
        }
        '{' => {
            found.push(Step::Table);
            rest = bracket(rest).1;
        }
        '(' => {
            let (inner, behind) = bracket(rest);
            found.push(Step::Inner(inner));
            rest = behind;
        }
        own if own.is_ascii_digit() => {
            let behind = rest.trim_start_matches(|own: char| is_in_name(own) || own == '.');
            found.push(Step::Number(&rest[..rest.len() - behind.len()]));
            rest = behind;
        }
        own if is_in_name(own) || own == '@' => {}
        _ => return found,
    }
    let mut is_first = found.is_empty();
    loop {
        if is_first || starts_member(rest).is_some() {
            let from = if is_first {
                0
            } else {
                starts_member(rest).unwrap_or(0)
            };
            is_first = false;
            // Rust takes the value out with it, and others go on where there is one.
            if rest.trim_start().starts_with("?.") {
                found.push(Step::Taken);
            }
            let name = rest[from..].trim_start();
            let sign = usize::from(name.starts_with('@'));
            let length = name[sign..].find(|own| !is_in_name(own));
            let length = sign + length.unwrap_or(name.len() - sign);
            let (word, behind) = name.split_at(length);
            // The letters before a string, as in `f"{height}"`.
            if found.is_empty() && word.len() < 3 && behind.starts_with(['"', '\'']) {
                found.push(Step::Text);
                rest = &behind[end_of_text(behind)..];
                continue;
            }
            if word.is_empty() {
                return Vec::new();
            }
            // The macros of Rust are called with a sign.
            let is_macro = behind.starts_with("!(") || behind.starts_with("![");
            let (word, behind) = if is_macro {
                name.split_at(length + 1)
            } else {
                (word, behind)
            };
            let (types, behind) = types_behind(behind);
            // `.await` of Rust
            if word == "await" && !found.is_empty() {
                found.push(Step::Awaited);
            } else {
                found.push(Step::Name(word, types));
            }
            rest = behind;
            if is_macro {
                found.push(Step::Call);
                rest = bracket(rest).1;
            }
            continue;
        }
        match rest.chars().next() {
            Some('(') => {
                found.push(Step::Call);
                rest = bracket(rest).1;
            }
            Some('[') => {
                found.push(Step::Item);
                rest = bracket(rest).1;
            }
            Some('?') if !rest.starts_with("??") && !rest.starts_with("?:") => {
                found.push(Step::Taken);
                rest = &rest[1..];
            }
            Some('!') if !rest.starts_with("!=") => rest = rest.trim_start_matches('!'),
            _ => break,
        }
    }
    let behind = rest.trim_start();
    // `Tide { height: 3 }` and `Tide{Height: 3}`
    let is_type = matches!(found.last(), Some(Step::Name(name, _))
        if name.starts_with(char::is_uppercase));
    if is_type && behind.starts_with('{') {
        found.push(Step::Call);
        rest = bracket(behind).1;
    } else if let Some(of) = behind.strip_prefix("as ") {
        found.push(Step::As(of.trim_start_matches(['?', '!']).trim()));
        rest = "";
    }
    if is_awaited {
        found.push(Step::Awaited);
    }
    // What is compared is no more what it was.
    let behind = rest.trim_start();
    let is_compared = ["==", "!=", "<", ">", "&&"];
    if is_compared.iter().any(|sign| behind.starts_with(sign)) {
        found.clear();
    }
    found
}

/// Where a member begins behind the dot or its like that begins `text`.
fn starts_member(text: &str) -> Option<usize> {
    let bare = text.trim_start();
    let blanks = text.len() - bare.len();
    let signs = ["?.", "!.", "!!.", "::", "->", "?->", "."];
    let sign = signs.iter().find(|sign| bare.starts_with(**sign))?;
    // A range is none.
    let is_range = *sign == "." && bare.starts_with("..");
    (!is_range).then_some(blanks + sign.len())
}

/// The types in the `<…>` that begin `text`, where they are followed as those
/// behind a name are, and what stands behind them.
fn types_behind(text: &str) -> (&str, &str) {
    let open = text.strip_prefix("::").unwrap_or(text);
    if !open.starts_with('<') {
        return ("", text);
    }
    let (inner, behind) = bracket(open);
    let is_one = behind.starts_with(['(', ':', '{', '.', ' ']) || behind.is_empty();
    if is_one && !inner.contains("&&") {
        (inner, behind)
    } else {
        ("", text)
    }
}

/// The expression at the end of `text`, which stands before a dot.
pub(super) fn before_dot(text: &str) -> &str {
    let whole = text.trim_end().len();
    let mut at = whole;
    loop {
        let begun = at;
        let last = text[..at].chars().next_back();
        match last {
            Some(own @ (')' | ']')) => match opening(text, at, own) {
                Some(open) => at = open,
                None => return &text[at..whole],
            },
            Some('>') => {
                let is_arrow = text[..at].ends_with("->");
                // The types that stand before what a constructor takes.
                let is_of_name = text[at..].starts_with(['(', ':', '.']);
                match opening(text, at, '>').filter(|_| is_of_name && !is_arrow) {
                    Some(open) => at = open,
                    None if is_arrow => at -= 2,
                    None => return text[at..whole].trim_start(),
                }
            }
            Some(own) if is_in_name(own) => {
                at = text[..at].trim_end_matches(is_in_name).len();
                if text[..at].ends_with(['@', '#']) {
                    at -= 1;
                }
                // A name ends the way, unless a dot leads on.
                let before = text[..at].trim_end();
                let leads = before.ends_with(['.', '>', ':']);
                if !leads || before.ends_with("..") || before.ends_with("=>") {
                    return &text[at..whole];
                }
                if before.ends_with(':') && !before.ends_with("::") {
                    return &text[at..whole];
                }
                if before.ends_with('>') && !before.ends_with("->") {
                    return &text[at..whole];
                }
                at = before.len();
            }
            Some('.') => {
                at -= 1;
                if text[..at].ends_with(['?', '!']) {
                    at -= 1;
                }
                at = text[..at].trim_end().len();
            }
            Some(':') if text[..at].ends_with("::") => at -= 2,
            Some('?' | '!') => at -= 1,
            Some(quote @ ('"' | '\'' | '`')) => {
                let open = text[..at - 1].rfind(quote).unwrap_or(at - 1);
                // Letters before it belong to it.
                let letters = text[..open].trim_end_matches(|own: char| own.is_ascii_alphabetic());
                let from = if open - letters.len() < 3 {
                    letters.len()
                } else {
                    open
                };
                return &text[from..whole];
            }
            _ => return text[at..whole].trim_start(),
        }
        if at == begun || at == 0 {
            return &text[at..whole];
        }
    }
}

/// Where the bracket opens that `close` closes, which ends `text` at `end`.
fn opening(text: &str, end: usize, close: char) -> Option<usize> {
    let open = match close {
        ')' => '(',
        ']' => '[',
        _ => '<',
    };
    let mut depth = 0_usize;
    let mut quote = None;
    for (at, own) in text[..end].char_indices().rev() {
        match own {
            _ if quote.is_some() => {
                if quote == Some(own) && !text[..at].ends_with('\\') {
                    quote = None;
                }
            }
            '"' | '`' => quote = Some(own),
            '\'' if text[..at].ends_with([' ', '(', ',', '[']) || !text[..at].contains('\'') => {}
            _ if own == close => depth += 1,
            _ if own == open => {
                depth -= 1;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => {}
        }
    }
    None
}

/// `text` without the types in brackets at its end, as in `Map<string, Tide>`.
pub(super) fn without_types(text: &str) -> &str {
    let whole = text.trim_end();
    let is_type = whole.ends_with('>') && !whole.ends_with("->") && !whole.ends_with("=>");
    let open = is_type.then(|| opening(whole, whole.len(), '>')).flatten();
    open.map_or(whole, |open| whole[..open].trim_end_matches("::"))
}

/// What is called behind `text`, with the types that stand behind its name.
pub(super) fn called(text: &str) -> &str {
    let whole = text.trim_end();
    let bare = without_types(whole);
    let found = before_dot(bare);
    if found.is_empty() {
        return found;
    }
    &whole[bare.trim_end().len() - found.len()..]
}

/// Where the brackets lie in `text` that are open at its end behind a name, how many
/// things stand before the one that is typed there, and where that begins.
pub(super) fn open_call(text: &str) -> Option<(usize, usize, usize)> {
    let mut depth = 0_usize;
    let (mut before, mut begun) = (0, None);
    let mut quote = None;
    for (at, own) in text.char_indices().rev() {
        match own {
            _ if quote.is_some() => {
                if quote == Some(own) && !text[..at].ends_with('\\') {
                    quote = None;
                }
            }
            '"' | '`' => quote = Some(own),
            ')' | ']' | '}' => depth += 1,
            '(' if depth == 0 => {
                let is_call = !called(&text[..at]).is_empty();
                return is_call.then_some((at, before, begun.unwrap_or(at + 1)));
            }
            // A list or an object is one of the things, whatever stands in it; what
            // stands in the lines of a function is none.
            '[' | '{' if depth == 0 => {
                let behind = text[..at].trim_end();
                let is_value = behind.ends_with(['(', ',', '[', ':', '&'])
                    || (behind.ends_with('=') && own == '{');
                if own == '{' && !is_value {
                    return None;
                }
                (before, begun) = (0, None);
            }
            '(' | '[' | '{' => depth -= 1,
            ',' if depth == 0 => {
                before += 1;
                begun.get_or_insert(at + 1);
            }
            ';' if depth == 0 => return None,
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{Step, before_dot, open_call, steps};

    /// The steps in a short form.
    fn read(text: &str) -> String {
        let step = |step: &Step<'_>| match step {
            Step::Name(name, "") => (*name).to_owned(),
            Step::Name(name, types) => format!("{name}<{types}>"),
            Step::Call => "()".to_owned(),
            Step::Item => "[]".to_owned(),
            Step::Taken => "?".to_owned(),
            Step::Text => "text".to_owned(),
            Step::Number(number) => format!("number {number}"),
            Step::List(inner) => format!("list {inner}"),
            Step::Table => "table".to_owned(),
            Step::Holds(inner, open) => format!("{open} {inner}"),
            Step::Inner(inner) => format!("({inner})"),
            Step::As(of) => format!("as {of}"),
            Step::Awaited => "await".to_owned(),
        };
        steps(text).iter().map(step).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn an_expression_is_taken_apart() {
        for (text, expected) in [
            ("harbor", "harbor"),
            ("harbor.tides(3)[0].height", "harbor tides () [] height"),
            ("Harbor::new(\"a.b)\")", "Harbor new ()"),
            ("new Map<string, Tide>()", "Map<string, Tide> ()"),
            ("this->harbor->name", "this harbor name"),
            ("&mut self.tides", "self tides"),
            ("load()?.rows", "load () ? rows"),
            ("harbor?.name", "harbor ? name"),
            (
                "tides.iter().collect::<Vec<Tide>>()",
                "tides iter () collect<Vec<Tide>> ()",
            ),
            ("vec![1, 2]", "vec! ()"),
            ("\"a b\".trim()", "text trim ()"),
            ("f\"{height}\"", "text"),
            ("'''a'b'''.x", "text x"),
            ("[1, 2]", "list 1, 2"),
            ("{'a': 1}", "table"),
            ("<String>[]", "[ String"),
            ("<String, int>{'a': 1}.keys", "{ String, int keys"),
            ("3.5", "number 3.5"),
            ("(a + b).c", "(a + b) c"),
            ("await load()", "load () await"),
            ("load().await", "load () await"),
            ("Tide { height: 3 }", "Tide ()"),
            ("&Tide{Height: 3}", "Tide ()"),
            ("value as Tide", "value as Tide"),
            ("found ?? other", "found"),
            ("name + \"a\"", "name"),
            ("@harbor.name", "@harbor name"),
            // What compares says yes or no.
            ("a == b", ""),
            ("a < b", ""),
            ("", ""),
        ] {
            assert_eq!(read(text), expected, "{text}");
        }
    }

    #[test]
    fn what_stands_before_a_dot_is_found_from_its_end() {
        for (text, expected) in [
            ("let x = harbor", "harbor"),
            (
                "draw(harbor.tides(3, \"(\")[0]",
                "harbor.tides(3, \"(\")[0]",
            ),
            ("return self.rows", "self.rows"),
            ("x = Harbor::new(1)", "Harbor::new(1)"),
            ("a + b.c", "b.c"),
            ("this->harbor", "this->harbor"),
            ("new Map<string, Tide>()", "Map<string, Tide>()"),
            (
                "tides\n    .iter()\n    .map(f)",
                "tides\n    .iter()\n    .map(f)",
            ),
            ("load()?", "load()?"),
            ("a ? b", "b"),
            ("\"a b\"", "\"a b\""),
            ("x = f\"a\"", "f\"a\""),
            ("(a + b)", "(a + b)"),
            ("a..b", "b"),
            ("x => x", "x"),
            ("key: value", "value"),
            ("@harbor", "@harbor"),
            ("", ""),
        ] {
            assert_eq!(before_dot(text), expected, "{text}");
        }
    }

    #[test]
    fn the_function_that_is_called_is_known_with_the_place_in_it() {
        for (text, expected) in [
            ("draw(", Some((4, 0, 5))),
            ("draw(a, ", Some((4, 1, 7))),
            ("draw(a, f(b, c), [1, 2], ", Some((4, 3, 24))),
            ("harbor.tides(\"a, (b\", ", Some((12, 1, 21))),
            ("draw(a, f(", Some((9, 0, 10))),
            ("draw(a)", None),
            ("if (", Some((3, 0, 4))),
            ("[a, ", None),
            ("draw(a, [b, c, ", Some((4, 1, 7))),
            ("draw(a, { b: 1, c: ", Some((4, 1, 7))),
            ("draw(a, (b) => { c, ", None),
            ("draw(a, |b| { c, ", None),
            ("", None),
        ] {
            assert_eq!(open_call(text), expected, "{text}");
        }
    }
}
