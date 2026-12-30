//! A type as a text writes it, taken apart as far as its members depend on it:
//! its name without what leads to it, and the types in its brackets.

use super::pieces::is_in_name;

/// The words before a type that say how it is held or given, and not what it
/// is.
const BEFORE: [&str; 17] = [
    "any", "async", "const", "dyn", "final", "impl", "in", "inout", "mut", "out", "params",
    "readonly", "ref", "some", "static", "struct", "typename",
];
/// What stands beside the type of something that can be missing.
const NOTHING: [&str; 5] = ["None", "nil", "null", "undefined", "void"];
/// The name of a list whose type is written with brackets alone, and that of a
/// table.
pub(super) const LIST: &str = "[]";
pub(super) const TABLE: &str = "{}";

/// How deep types can lie in each other, and how long the text of one can be, in bytes: a
/// file that somebody made for it must not take the stack or the processor.
const DEEPEST: usize = 32;
const LONGEST: usize = 2 << 10;

/// A type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Type {
    pub(super) name: String,
    /// What stands in its brackets, such as `Tide` for `Vec<Tide>`.
    pub(super) of: Vec<String>,
}

impl Type {
    pub(super) fn named(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            of: Vec::new(),
        }
    }

    pub(super) fn with(name: &str, of: &[&str]) -> Self {
        Self {
            name: name.to_owned(),
            of: of.iter().map(|one| one.trim().to_owned()).collect(),
        }
    }

    /// The type that `text` writes; `None` for what is none or has no members, such
    /// as a function.
    pub(super) fn read(text: &str) -> Option<Self> {
        { text.len() <= LONGEST }.then(|| Self::read_in(text, DEEPEST))?
    }

    fn read_in(text: &str, deep: usize) -> Option<Self> {
        let deep = deep.checked_sub(1)?;
        let mut text = text.trim();
        // References, pointers, lifetimes and what can be missing.
        loop {
            let rest = text
                .trim_start_matches(['&', '*', '?', '^', '\\'])
                .trim_start();
            let rest = match rest.strip_prefix('\'') {
                Some(lifetime) => lifetime.trim_start_matches(is_in_name).trim_start(),
                None => rest,
            };
            let word = rest
                .split(|own| !is_in_name(own))
                .next()
                .unwrap_or_default();
            let is_before = BEFORE.contains(&word) && rest[word.len()..].starts_with([' ', '\t']);
            let rest = if is_before {
                rest[word.len()..].trim_start()
            } else {
                rest
            };
            if rest.len() == text.len() {
                break;
            }
            text = rest;
        }
        // `Failure!Tide` of Zig is the second one unless something goes wrong.
        if let Some((_, behind)) = text.split_once('!')
            && behind.starts_with(|own: char| own.is_alphabetic() || "*?[".contains(own))
        {
            return Self::read_in(behind, deep);
        }
        let either = split(text, '|');
        if either.len() > 1 {
            let is_one = |one: &&&str| !NOTHING.contains(&one.trim());
            let one = either.iter().find(is_one);
            return one.and_then(|one| Self::read_in(one, deep));
        }
        if let Some(inner) = text.strip_prefix('(') {
            let (inner, behind) = inside(inner, ')');
            // What several values are given as counts by the first one.
            let is_function = behind.trim_start().starts_with(['-', '=']);
            let first = split(inner, ',')[0].trim();
            // Go can give it a name.
            let named = first
                .split_once(' ')
                .filter(|(name, _)| name.chars().all(is_in_name));
            let first = named.map_or(first, |(_, first)| first);
            return { !is_function }.then(|| Self::read_in(first, deep))?;
        }
        if let Some(inner) = text.strip_prefix('[') {
            let (inner, behind) = inside(inner, ']');
            let behind = behind.trim_matches(['?', '!', ' ']);
            // The lists of the libraries have a name for it.
            if inner.is_empty() && behind.starts_with('<') {
                let (of, _) = inside(&behind[1..], '>');
                return Some(Self::with(LIST, &split(of, ',')));
            }
            // Go says before it what a list has, Rust and Swift inside.
            if !behind.is_empty() && !behind.starts_with(['=', '{', ',']) {
                return Some(Self::with(LIST, &[behind]));
            }
            let parts = split(inner, ':');
            return Some(match parts.as_slice() {
                [key, value] => Self::with(TABLE, &[key, value]),
                _ => Self::with(LIST, &[split(inner, ';')[0]]),
            });
        }
        let length = text
            .find(|own| !is_in_name(own) && !matches!(own, '.' | ':'))
            .unwrap_or(text.len());
        let (path, behind) = text.split_at(length);
        let name = path.trim_end_matches([':', '.']);
        let name = name.rsplit([':', '.']).next().unwrap_or(name);
        if !name.starts_with(|own: char| own.is_alphabetic() || own == '_') {
            return None;
        }
        let mut found = Self::named(name);
        let mut behind = behind.trim_start();
        let open = behind.chars().next().filter(|own| matches!(own, '<' | '['));
        if let Some(open) = open {
            let close = if open == '<' { '>' } else { ']' };
            let (inner, rest) = inside(&behind[1..], close);
            // `map[string]int` of Go, and `Tide[]` or `Tide[4]`, which are lists.
            if name == "map" && open == '[' {
                return Some(Self::with(TABLE, &[inner, rest]));
            }
            let is_count = inner.trim().chars().all(|own| own.is_ascii_digit());
            if open == '[' && is_count {
                return Some(Self::with(LIST, &[name]));
            }
            found = Self::with(name, &split(inner, ','));
            behind = rest.trim_start();
        }
        if behind.starts_with("[]") {
            let whole = text[..text.len() - behind.len()].trim_end();
            return Some(Self::with(LIST, &[whole]));
        }
        Some(found)
    }

    /// What a list, a table or something that can be missing holds.
    pub(super) fn held(&self) -> Option<&str> {
        // A table holds its values behind its keys, and a result its value first.
        let is_result = matches!(&*self.name, "Result" | "Ok");
        let of = if is_result {
            self.of.first()
        } else {
            self.of.last()
        };
        of.map(|held| {
            // `Iterator<Item = Tide>`
            held.split_once('=')
                .map_or(held.as_str(), |(_, held)| held.trim())
        })
    }
}

/// The text up to the bracket `close` that closes what is open before `text`,
/// and what stands behind it.
pub(super) fn inside(text: &str, close: char) -> (&str, &str) {
    let mut depth = 0_usize;
    let mut before = ' ';
    for (at, own) in text.char_indices() {
        // An arrow closes nothing.
        let is_arrow = own == '>' && matches!(before, '-' | '=');
        match own {
            _ if own == close && depth == 0 && !is_arrow => {
                return (&text[..at], &text[at + own.len_utf8()..]);
            }
            '(' | '[' | '{' | '<' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            '>' if !is_arrow => depth = depth.saturating_sub(1),
            _ => {}
        }
        before = own;
    }
    (text, "")
}

/// The parts of `text` between the signs `sign` that lie in no brackets; one at
/// least.
pub(super) fn split(text: &str, sign: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut depth, mut from, mut before) = (0_usize, 0, ' ');
    let mut quote = None;
    for (at, own) in text.char_indices() {
        match own {
            _ if quote.is_some() => {
                if quote == Some(own) && before != '\\' {
                    quote = None;
                }
            }
            '"' | '`' => quote = Some(own),
            '(' | '[' | '{' | '<' => depth += 1,
            '>' if matches!(before, '-' | '=') => {}
            ')' | ']' | '}' | '>' => depth = depth.saturating_sub(1),
            _ if own == sign && depth == 0 => {
                parts.push(&text[from..at]);
                from = at + own.len_utf8();
            }
            _ => {}
        }
        before = own;
    }
    parts.push(&text[from..]);
    parts
}

/// `text` with each of the names `from` in it replaced by what stands at the same
/// place of `to`.
pub(super) fn with_types(text: &str, from: &[String], to: &[String]) -> String {
    let mut made = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let name = rest.find(|own| !is_in_name(own)).unwrap_or(rest.len());
        let (word, behind) = rest.split_at(name);
        let known = from.iter().position(|own| own == word);
        made.push_str(known.and_then(|at| to.get(at)).map_or(word, String::as_str));
        let next = behind.find(is_in_name).unwrap_or(behind.len());
        made.push_str(&behind[..next]);
        rest = &behind[next..];
    }
    made
}

#[cfg(test)]
mod tests {
    use super::{DEEPEST, LONGEST, Type, inside, split, with_types};

    fn read(text: &str) -> String {
        Type::read(text).map_or("none".to_owned(), |own| {
            format!("{}<{}>", own.name, own.of.join("; "))
        })
    }

    #[test]
    fn a_type_is_read_as_each_language_writes_it() {
        for (text, expected) in [
            ("Tide", "Tide<>"),
            ("&'a mut Vec<Tide>", "Vec<Tide>"),
            (
                "std::collections::HashMap<String, Vec<Tide>>",
                "HashMap<String; Vec<Tide>>",
            ),
            ("Option<&Tide>", "Option<&Tide>"),
            ("Box<dyn Fn(u32) -> u32>", "Box<dyn Fn(u32) -> u32>"),
            ("impl Iterator<Item = Tide>", "Iterator<Item = Tide>"),
            ("[Tide; 4]", "[]<Tide>"),
            ("&[Tide]", "[]<Tide>"),
            // Go
            ("*shop.Item", "Item<>"),
            ("[]*Tide", "[]<*Tide>"),
            ("map[string]Tide", "{}<string; Tide>"),
            ("(*Tide, error)", "Tide<>"),
            // TypeScript
            ("Tide | undefined", "Tide<>"),
            ("null | Tide[]", "[]<Tide>"),
            ("Array<Tide>[]", "[]<Array<Tide>>"),
            ("Promise<Map<string, Tide>>", "Promise<Map<string, Tide>>"),
            ("(event: Tide) => void", "none"),
            // Java, C#, C++
            ("final List<Tide>", "List<Tide>"),
            ("Tide?", "Tide<>"),
            ("const std::string &", "string<>"),
            ("Tide *", "Tide<>"),
            ("Tide[]", "[]<Tide>"),
            // Python
            ("list[Tide]", "list<Tide>"),
            ("dict[str, list[int]]", "dict<str; list[int]>"),
            ("Tide | None", "Tide<>"),
            // Swift
            ("[Tide]?", "[]<Tide>"),
            ("[String: Tide]", "{}<String; Tide>"),
            ("Tide!", "Tide<>"),
            // Zig
            ("!?Tide", "Tide<>"),
            ("Failure!*Tide", "Tide<>"),
            ("anyerror![]const Tide", "[]<const Tide>"),
            // What is none.
            ("3", "none"),
            ("", "none"),
            ("\"tide\"", "none"),
        ] {
            assert_eq!(read(text), expected, "{text}");
        }
    }

    #[test]
    fn a_type_lies_only_so_deep_in_others_and_is_only_so_long() {
        let deep = |count: usize| format!("{}Tide{}", "(".repeat(count), ")".repeat(count));
        assert_eq!(read(&deep(20)), "Tide<>");
        assert_eq!(read(&deep(DEEPEST)), "none");
        assert_eq!(read(&"(".repeat(LONGEST)), "none");
        assert_eq!(read(&format!("Tide<{}>", "a, ".repeat(100))).len(), 306);
        assert_eq!(read(&"a".repeat(LONGEST + 1)), "none");
    }

    #[test]
    fn something_that_holds_others_says_which() {
        for (text, expected) in [
            ("Vec<Tide>", Some("Tide")),
            ("HashMap<String, Tide>", Some("Tide")),
            ("Result<Tide, Error>", Some("Tide")),
            ("Iterator<Item = Tide>", Some("Tide")),
            ("Tide", None),
        ] {
            let found = Type::read(text).expect("a type");
            assert_eq!(found.held(), expected, "{text}");
        }
    }

    #[test]
    fn brackets_and_quotes_hold_together_what_is_in_them() {
        assert_eq!(
            split("a, b<c, d>, (e, f)", ','),
            ["a", " b<c, d>", " (e, f)"]
        );
        assert_eq!(split("sep=\", \", end", ','), ["sep=\", \"", " end"]);
        assert_eq!(split("a -> b, c", ','), ["a -> b", " c"]);
        assert_eq!(split("", ','), [""]);
        assert_eq!(inside("T, U<V>> for", '>'), ("T, U<V>", " for"));
        assert_eq!(inside("Fn(T) -> U> x", '>'), ("Fn(T) -> U", " x"));
        assert_eq!(inside("open", ')'), ("open", ""));
    }

    #[test]
    fn the_types_in_brackets_take_the_place_of_their_names() {
        let names = ["T".to_owned(), "E".to_owned()];
        let own = ["Tide".to_owned(), "Error".to_owned()];
        assert_eq!(with_types("Option<&T>", &names, &own), "Option<&Tide>");
        assert_eq!(
            with_types("Result<T, E>", &names, &own),
            "Result<Tide, Error>"
        );
        assert_eq!(with_types("Type", &names, &own), "Type");
        assert_eq!(with_types("T", &names, &[]), "T");
        assert_eq!(with_types("é T", &names, &own), "é Tide");
    }
}
