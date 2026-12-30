//! The names of the standard libraries: lists in the folder `library`, which the
//! modules of the languages name. A list has a line for each name:
//!
//! ```text
//! // A comment.
//! print(*values, sep=" ") None
//! type list<T>: Sequence<T>
//!   append(object)
//!   pop(index=-1) T
//! module math
//!   pi float
//!   sqrt(x) float
//! ```
//!
//! A name stands before what it takes, and behind that what it gives or is. What
//! is indented belongs to the type or the module above it. A type can name what
//! it holds, which its members then give, and behind a colon what it is built
//! on. `type "": str` says what a string is, `0` a number, `[]` a list and `{}` a
//! table. What belongs to a module has the name of that with a dot as its owner, because
//! a type can have the same one. The word `static` stands before what belongs to the type itself.

use std::sync::{Mutex, PoisonError};

use super::pieces::is_in_name;
use super::{Defined, Kind};
use crate::lex::is_constant;

/// The names of `list`.
fn read(list: &str) -> Vec<Defined> {
    let mut found = Vec::new();
    let mut owner = String::new();
    let mut is_module = false;
    for line in list.lines() {
        let bare = line.trim();
        if bare.is_empty() || bare.starts_with("//") {
            continue;
        }
        if !line.starts_with(' ') {
            owner.clear();
            is_module = false;
        }
        let head = bare.split_once(' ').filter(|_| !line.starts_with(' '));
        if let Some((word @ ("type" | "module"), rest)) = head {
            let (named, gives) = rest.split_once(": ").unwrap_or((rest, ""));
            let end = named.find('<').unwrap_or(named.len());
            let (name, takes) = named.split_at(end);
            let name = name.trim_end_matches(':');
            name.clone_into(&mut owner);
            is_module = word == "module";
            if is_module {
                owner.push('.');
            }
            let kind = if word == "type" {
                Kind::Type
            } else {
                Kind::Module
            };
            found.push(Defined {
                name: name.into(),
                kind,
                owner: "".into(),
                takes: takes.into(),
                gives: gives.into(),
                is_static: false,
                is_shut: false,
            });
            continue;
        }
        let of_type = bare.strip_prefix("static ");
        let (is_static, bare) = (of_type.is_some(), of_type.unwrap_or(bare));
        let is_part = |own: char| is_in_name(own) || matches!(own, '!' | '?' | '-');
        let end = bare.find(|own| !is_part(own)).unwrap_or(bare.len());
        let (name, rest) = bare.split_at(end);
        let (takes, gives) = match rest.strip_prefix('(') {
            Some(behind) => {
                let (inner, _) = super::typed::inside(behind, ')');
                rest.split_at((inner.len() + 2).min(rest.len()))
            }
            None => ("", rest),
        };
        let is_function = !takes.is_empty();
        let kind = match (is_function, owner.as_str()) {
            (true, _) => Kind::Function,
            (false, _) if is_constant(name) => Kind::Constant,
            // A module names the types that it has.
            _ if is_module && gives.is_empty() && name.contains(char::is_alphabetic) => Kind::Type,
            _ if is_module || owner.is_empty() => Kind::Variable,
            (false, _) => Kind::Field,
        };
        found.push(Defined {
            name: name.into(),
            kind,
            owner: owner.as_str().into(),
            takes: takes.into(),
            gives: gives.trim().into(),
            is_static,
            is_shut: false,
        });
    }
    found
}

/// The names of these `lists`, which are read once.
pub(super) fn of(lists: &'static [&'static str]) -> &'static [Defined] {
    /// What was read, by the address of its lists.
    static KNOWN: Mutex<Vec<(usize, &'static [Defined])>> = Mutex::new(Vec::new());
    if lists.is_empty() {
        return &[];
    }
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let place = lists.as_ptr().addr();
    if let Some((_, names)) = known.iter().find(|(own, _)| *own == place) {
        return names;
    }
    let mut names: Vec<Defined> = Vec::new();
    for list in lists {
        // A type that a list before has counts as that says it.
        let known: Vec<Box<str>> = { names.iter() }
            .filter(|own| own.kind == Kind::Type)
            .map(|own| own.name.clone())
            .collect();
        let is_new = |own: &Defined| {
            let is_type = own.kind == Kind::Type && known.contains(&own.name);
            !is_type && !known.contains(&own.owner)
        };
        names.extend(read(list).into_iter().filter(is_new));
    }
    let names: &'static [Defined] = Box::leak(names.into_boxed_slice());
    known.push((place, names));
    names
}

#[cfg(test)]
mod tests {
    use super::{Kind, of, read};
    use crate::lang::BUILT_IN;

    /// A list has no line that is not read as a name, and no name stands twice in one
    /// type but for the ways to call it.
    #[test]
    fn every_line_of_a_list_is_a_name() {
        let mut lists = 0;
        for language in BUILT_IN {
            for list in language.definition().shape.library {
                lists += 1;
                let lines = list.lines().map(str::trim);
                let lines = lines.filter(|line| !line.is_empty() && !line.starts_with("//"));
                let names = read(list);
                assert_eq!(names.len(), lines.count(), "{language:?}");
                for own in &names {
                    let is_sign = matches!(&*own.name, "\"\"" | "0" | "0.5" | "[]" | "{}");
                    let is_name = own
                        .name
                        .starts_with(|own: char| own.is_alphabetic() || matches!(own, '_' | '$'));
                    assert!(is_sign || is_name, "{language:?}: {own:?}");
                    let is_whole = own.takes.is_empty() || own.takes.ends_with([')', '>']);
                    assert!(is_whole, "{language:?}: {own:?}");
                    let is_twice = |other: &&super::Defined| {
                        (&other.name, &other.owner, other.kind) == (&own.name, &own.owner, own.kind)
                    };
                    // C# has some types with and without what they hold.
                    let is_way = matches!(own.kind, Kind::Function | Kind::Type);
                    let count = names.iter().filter(is_twice).count();
                    assert!(is_way || count == 1, "{language:?}: {own:?}");
                }
            }
        }
        assert!(lists > 18, "{lists}");
    }

    #[test]
    fn a_list_before_another_one_counts_for_a_type_that_both_have() {
        const ONE: &str = "type Tide\n  height Double\n";
        const OTHER: &str = "type Tide\n  depth double\ntype Harbor\n  name String\n";
        let names = of(&[ONE, OTHER]);
        let names: Vec<&str> = names.iter().map(|own| &*own.name).collect();
        assert_eq!(names, ["Tide", "height", "Harbor", "name"]);
    }
}
