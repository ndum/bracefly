//! The names that the texts of a project and the libraries of the languages
//! define: what each one is, what it takes and gives, and to which type it
//! belongs. The list of suggestions is made of them, also behind a dot, as far
//! as a text tells what stands before it.
//!
//! No compiler looks at the texts, and nothing of a project runs. A text is
//! read line by line, as the outline does it: the lexers know where a function
//! is defined, indentation says what lies in what, and a language says where it
//! writes the type of something ([`Shape`]). What that leaves out is missing in
//! the list, which is no more than a help while one types.

mod expression;
mod index;
mod knowing;
mod library;
mod pieces;
mod scan;
mod typed;

use std::path::PathBuf;
use std::sync::Arc;

pub(crate) use index::{Index, go_together, module_of};
use knowing::{Holder, Knowing};

use crate::lang::Language;
use crate::lex::Limits;
use crate::rope::Rope;

/// What a name stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    Function,
    Type,
    /// What belongs to an object.
    Field,
    /// What never changes, and the values of an `enum`.
    Constant,
    Variable,
    /// What holds names, such as a file of Python or a package.
    Module,
    /// More of a type that is defined elsewhere, which is no name of its own.
    More,
}

/// A name with what is known of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Defined {
    pub(crate) name: Box<str>,
    pub(crate) kind: Kind,
    /// The type that it belongs to, or with a dot behind it the module of a library;
    /// empty for none.
    pub(crate) owner: Box<str>,
    /// What a function takes, with its brackets, and what stands in those of a
    /// type.
    pub(crate) takes: Box<str>,
    /// The type of a value or of what a function gives, as the text writes it, or
    /// what a type is built on. Behind `=` it is a value that has the type, behind
    /// `*` one that holds such values.
    pub(crate) gives: Box<str>,
    /// Whether it belongs to the type itself and not to its objects.
    pub(crate) is_static: bool,
    /// Whether only the type itself uses it.
    pub(crate) is_shut: bool,
}

/// Where a language writes the type of a field, a variable or a parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Types {
    /// Nowhere.
    Nowhere,
    /// Behind a colon, as in `height: Metres`.
    BehindColon,
    /// Before the name, as in `Metres height`.
    Before,
    /// Behind the name, as in `height Metres`.
    Behind,
}

/// How a language says what something is.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Shape {
    pub(crate) types: Types,
    /// The words for the object in its own functions.
    pub(crate) own: &'static [&'static str],
    /// Whether a name is defined where a value is first given to it, without a
    /// word before it.
    pub(crate) assigns: bool,
    /// The lists of its library ([`library`]).
    pub(crate) library: &'static [&'static str],
}

impl Shape {
    /// Whether names are looked for in a language, which prose and data do not have.
    const fn has_names(self) -> bool {
        self.assigns || !matches!(self.types, Types::Nowhere) || !self.library.is_empty()
    }

    pub(crate) const NONE: Self = Self {
        types: Types::Nowhere,
        own: &[],
        assigns: false,
        library: &[],
    };
    /// Python, Ruby and others in which a value makes a variable.
    pub(crate) const LOOSE: Self = Self {
        types: Types::Nowhere,
        own: &["self"],
        assigns: true,
        library: &[],
    };
    /// C and the many languages after it.
    pub(crate) const TYPE_FIRST: Self = Self {
        types: Types::Before,
        own: &["this"],
        assigns: false,
        library: &[],
    };
    /// Those with a type behind a colon.
    pub(crate) const COLON: Self = Self {
        types: Types::BehindColon,
        own: &["self"],
        assigns: false,
        library: &[],
    };
}

/// How many lines above the one that is typed can belong to its expression.
const LINES: usize = 30;

/// What somebody types, for the names that complete it.
#[derive(Clone, Debug)]
pub(crate) struct Place {
    pub(crate) text: Rope,
    /// The language of the text, and the one there.
    pub(crate) outer: Language,
    pub(crate) language: Language,
    /// Where the typed letters begin, in bytes.
    pub(crate) start: usize,
    /// The letters.
    pub(crate) typed: String,
    /// Whether they stand behind a dot.
    pub(crate) is_member: bool,
    /// Where the text lies, unless it has no file yet.
    pub(crate) path: Option<PathBuf>,
}

/// Another text that is open: where it lies, its language, and what it defines.
#[derive(Clone, Debug)]
pub(crate) struct Beside {
    pub(crate) path: Option<PathBuf>,
    pub(crate) language: Language,
    pub(crate) names: Arc<[Defined]>,
}

/// A name that is offered, with what shows beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Offer {
    pub(crate) name: Box<str>,
    pub(crate) kind: Kind,
    /// What a function takes, without the object that it belongs to.
    pub(crate) takes: String,
    /// The type of what it gives or is.
    pub(crate) gives: String,
}

/// The names that can stand in a place.
#[derive(Clone, Debug, Default)]
pub(crate) struct Offers {
    /// What belongs to the value or the type before the dot, where that is known.
    pub(crate) members: Option<Vec<Offer>>,
    /// The names of the text, of the project and of the library that begin like the
    /// typed letters, those of the text first.
    pub(crate) names: Vec<Offer>,
}

/// The largest text in which names are looked for, in bytes: reading it takes a third
/// of a second.
const LARGEST: usize = 2 << 20;

/// Whether `language` has names that are looked for.
pub(crate) fn has_names(language: Language) -> bool {
    language.definition().shape.has_names()
}

/// What `text` defines, for a [`Beside`].
pub(crate) fn defined_in(text: &Rope, language: Language, limits: Limits) -> Arc<[Defined]> {
    let limits = Limits {
        text: limits.text.min(LARGEST),
        ..limits
    };
    scan::scan(text, language, limits).into()
}

/// What is known of the code around a place: the names of the text itself, of those
/// beside it, of the folder and of the library.
pub(crate) struct Around<'a> {
    pub(crate) limits: Limits,
    pub(crate) beside: &'a [Beside],
    pub(crate) index: Option<&'a Index>,
}

impl Around<'_> {
    /// What `find` finds with all that is known in `place`, and with the names of the
    /// library; `None` in a language without names.
    fn look<T>(
        &self,
        place: &Place,
        find: impl FnOnce(&Knowing<'_>, &[Defined]) -> T,
    ) -> Option<T> {
        let shape = place.language.definition().shape;
        if !shape.has_names() {
            return None;
        }
        let line = place.text.byte_to_line(place.start);
        let limits = Limits {
            text: self.limits.text.min(LARGEST),
            ..self.limits
        };
        let languages = (place.outer, place.language);
        let own = scan::scan_in(&place.text, languages, limits, Some(line));
        // What the open texts say counts before what is saved of them.
        let open: Vec<PathBuf> = { self.beside.iter() }
            .filter_map(|other| other.path.clone())
            .chain(place.path.clone())
            .collect();
        let name = |path: &Option<PathBuf>, language| {
            let name = path.as_ref().map(|path| module_of(path, language));
            name.unwrap_or_default()
        };
        let modules: Vec<String> = { self.beside.iter() }
            .map(|other| name(&other.path, other.language))
            .collect();
        let module = name(&place.path, place.language);
        let mut files: Vec<(&str, &[Defined])> = { modules.iter().zip(self.beside) }
            .map(|(module, other)| (module.as_str(), &*other.names))
            .collect();
        files.extend(self.index.into_iter().flat_map(|index| index.files(&open)));
        let library = library::of(shape.library);
        let knowing = Knowing::new(shape, (&own, line), &module, files, library);
        Some(find(&knowing, library))
    }
}

/// The names that can stand in `place`.
pub(crate) fn offers(place: &Place, around: &Around<'_>) -> Offers {
    let found = around.look(place, |knowing, library| offered(place, knowing, library));
    found.unwrap_or_default()
}

fn offered(place: &Place, knowing: &Knowing<'_>, library: &[Defined]) -> Offers {
    let own = knowing.own;
    // The variables of PHP and PowerShell have a sign before their names, and nothing
    // else has it.
    let has_signs = matches!(place.language, Language::Php | Language::PowerShell);
    let behind_sign = place.start > 0
        && place
            .text
            .slice_to_string(place.text.floor_char_boundary(place.start - 1)..place.start)
            == "$";
    if place.is_member {
        let members = holder_before(place, knowing).map(|holder| in_order(knowing, &holder, place));
        let members = members.filter(|members| !members.is_empty());
        return Offers {
            members,
            names: Vec::new(),
        };
    }
    let first = place.typed.chars().next();
    let begins = |own: &&Defined| {
        first.is_none_or(|first| {
            let mut letters = own.name.trim_start_matches(['_', '$']).chars();
            let other = letters
                .next()
                .is_some_and(|own| own.to_lowercase().eq(first.to_lowercase()));
            other || own.name.starts_with(first)
        })
    };
    // Fields count alone where nobody has to say whose they are.
    let is_free = |own: &&Defined| match own.kind {
        Kind::Module => true,
        // What a module of the library has is there once it is imported, and then it
        // stands in the text.
        Kind::Type => own.owner.is_empty() || !is_of_library(own, library),
        Kind::More => false,
        _ => own.owner.is_empty() || Some(&*own.owner) == around(knowing),
    };
    let shown = |own: &Defined| {
        // Rust says of a number only by its use what it is.
        let is_open = place.language == Language::Rust && is_number(&own.gives);
        let gives = if is_open {
            String::new()
        } else {
            knowing.shown(&own.gives)
        };
        offer(own, &gives, place.language)
    };
    // The variables of the function around the cursor, the nearest first.
    let locals = own.locals.iter().rev().map(|local| Defined {
        name: local.name.as_str().into(),
        kind: Kind::Variable,
        owner: Box::default(),
        takes: Box::default(),
        gives: local.gives.as_str().into(),
        is_static: false,
        is_shut: false,
    });
    let is_right = |own: &Defined| !has_signs || behind_sign == (own.kind == Kind::Variable);
    let locals: Vec<Defined> = locals.filter(|own| begins(&own) && is_right(own)).collect();
    let names = knowing.all().filter(|own| {
        // A variable of another file is hardly ever meant.
        let is_far =
            own.kind == Kind::Variable && !is_of_library(own, library) && !knowing.is_near(own);
        !is_far
            && own.name.starts_with(pieces::is_in_name)
            && begins(own)
            && is_free(own)
            && is_right(own)
    });
    Offers {
        members: None,
        names: { locals.iter().map(shown) }
            .chain(names.map(shown))
            .collect(),
    }
}

/// Whether what a name `gives` is written as a number.
fn is_number(gives: &str) -> bool {
    { gives.strip_prefix('=') }
        .is_some_and(|value| value.starts_with(|own: char| own.is_ascii_digit()))
}

/// The type around the cursor, whose members count without a word before them in
/// the languages that have it so.
fn around<'a>(knowing: &Knowing<'a>) -> Option<&'a str> {
    let is_so = knowing.shape.types == Types::Before && knowing.shape.own == ["this"];
    knowing.own.around.as_deref().filter(|_| is_so)
}

/// The text that leads to `at`: the line up to there, and those before it that belong
/// to the same expression because each has a dot in front.
fn leading_to(text: &Rope, at: usize) -> String {
    let mut line = text.byte_to_line(at);
    let before = |line: usize| text.slice_to_string(text.line_to_byte(line)..at);
    let mut found = before(line);
    let first = line.saturating_sub(LINES);
    while line > first && found.trim_start().starts_with(['.', '?']) {
        line -= 1;
        found = before(line);
    }
    found
}

/// What stands before the dot in `place`.
fn holder_before(place: &Place, knowing: &Knowing<'_>) -> Option<Holder> {
    let before = leading_to(&place.text, place.start);
    let signs = ["?->", "->", "::", "!!.", "?.", "!.", "."];
    let bare = before.trim_end();
    let sign = signs.iter().find(|sign| bare.ends_with(**sign))?;
    // The dot of PHP joins two texts.
    if place.language == Language::Php && *sign == "." {
        return None;
    }
    let text = expression::before_dot(&bare[..bare.len() - sign.len()]);
    // A number goes on behind its dot.
    if text.is_empty() || text.starts_with(|own: char| own.is_ascii_digit()) {
        return None;
    }
    knowing.holder(text, *sign == "::")
}

/// A call whose brackets are open where somebody types, by its places in the text
/// that was looked through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Call {
    /// Where the name of the function begins, and where the bracket lies.
    pub(crate) start: usize,
    pub(crate) bracket: usize,
    /// How many things stand before the one that is typed, and the name that this has
    /// before its value, as in `days=3`.
    before: usize,
    name: Option<String>,
}

/// The call whose brackets are open at the end of `text`, in which strings and
/// comments are nothing but letters.
pub(crate) fn open_call(text: &str) -> Option<Call> {
    let (bracket, before, begun) = expression::open_call(text)?;
    let called = expression::called(&text[..bracket]);
    // The sign of a macro is none of its name.
    let bare = expression::without_types(called).trim_end_matches('!');
    let length = bare.len() - bare.trim_end_matches(pieces::is_in_name).len();
    let end = text[..bracket].trim_end().len() - called.len() + bare.len();
    let typed = text[begun..].trim_start();
    let name = typed.trim_start_matches(pieces::is_in_name);
    let behind = name.trim_start();
    let is_named =
        (behind.starts_with('=') && !behind.starts_with("==") && !behind.starts_with("=>"))
            || (behind.starts_with(':') && !behind.starts_with("::"));
    let name = &typed[..typed.len() - name.len()];
    Some(Call {
        start: end - length,
        bracket,
        before,
        name: (is_named && !name.is_empty()).then(|| name.to_owned()),
    })
}

/// A way to call a function: its name, the things that it takes, and the type of what
/// it gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Way {
    pub(crate) name: String,
    pub(crate) takes: Vec<String>,
    pub(crate) gives: String,
}

/// The most ways to call a function.
const MOST_WAYS: usize = 500;

/// The ways to call the function before the bracket that lies at the start of `place`.
/// There are none for one that is just being defined there.
pub(crate) fn ways(place: &Place, around: &Around<'_>) -> Vec<Way> {
    let text = leading_to(&place.text, place.start);
    let called = expression::called(&text);
    let found = around.look(place, |knowing, _| {
        let name = called.trim_end_matches('!');
        let head = knowing.own.head.as_ref();
        if head.is_some_and(|(line, own)| *line == knowing.line && own == name) {
            return Vec::new();
        }
        let functions = knowing.functions(called).into_iter().take(MOST_WAYS);
        let ways = functions.map(|member| {
            let own = member.own;
            // Somebody can call it by its own name as well.
            let is_maker = MAKERS.contains(&&*own.name) && !name.ends_with(&*own.name);
            let takes = shown_takes(own, place.language);
            let inner = takes.trim_start_matches('(').trim_end_matches(')');
            let parts = typed::split(inner, ',').into_iter().map(str::trim);
            Way {
                name: if is_maker { &own.owner } else { &own.name }.to_string(),
                takes: { parts.filter(|part| !part.is_empty()) }
                    .map(str::to_owned)
                    .collect(),
                gives: member.gives,
            }
        });
        let mut ways: Vec<Way> = ways.collect();
        let mut seen = Vec::new();
        ways.retain(|way| {
            let is_new = !seen.contains(way);
            seen.push(way.clone());
            is_new
        });
        ways
    });
    found.unwrap_or_default()
}

impl Way {
    /// Which of the things that the function takes is typed in `call`.
    pub(crate) fn place_in(&self, call: &Call) -> Option<usize> {
        let mut words = self
            .takes
            .iter()
            .map(|own| own.split(|sign| !pieces::is_in_name(sign)));
        if let Some(name) = &call.name
            && let Some(place) = words.position(|mut words| words.any(|word| word == name))
        {
            return Some(place);
        }
        let mut left = call.before;
        for (place, own) in self.takes.iter().enumerate() {
            // Python parts with them what has to be named from what cannot be.
            if own == "/" {
                continue;
            }
            if own == "*" {
                return None;
            }
            let is_many = own.contains("...")
                || own.contains('\u{2026}')
                || (own.starts_with('*') && !own.contains(' '))
                || own.starts_with("params ")
                || own.starts_with("vararg ");
            if left == 0 || is_many {
                return Some(place);
            }
            left -= 1;
        }
        None
    }
}

/// Whether `own` stands in one of the lists of the `library`.
fn is_of_library(own: &Defined, library: &[Defined]) -> bool {
    library.as_ptr_range().contains(&std::ptr::from_ref(own))
}

/// The names that make an object, which nobody writes behind a dot.
const MAKERS: [&str; 5] = [
    "__construct",
    "__init__",
    "constructor",
    "init",
    "initialize",
];

/// What belongs to `holder` as it is offered in `place`.
fn in_order(knowing: &Knowing<'_>, holder: &Holder, place: &Place) -> Vec<Offer> {
    let language = place.language;
    let members = knowing.members(holder);
    let around = knowing.own.around.as_deref();
    let has_static = members.iter().any(|member| member.own.is_static);
    let is_value = matches!(holder, Holder::Value(_));
    let is_module = matches!(holder, Holder::Module(_));
    let is_of_object = |own: &Defined| {
        let first = own.takes.trim_start_matches(['(', '&', ' ']);
        let first = first.trim_start_matches("mut ");
        first.starts_with("self")
    };
    let mut offered: Vec<Offer> = Vec::new();
    let says_object = matches!(language, Language::Rust | Language::Zig);
    for member in members {
        let own = member.own;
        // Rust and Zig say of each function whether it needs an object.
        let is_of_value = match own.kind {
            Kind::Function => is_of_object(own),
            kind => kind == Kind::Field,
        };
        if says_object && is_value && !is_of_value {
            continue;
        }
        // Its fields belong to a value alone.
        if says_object && !is_value && own.kind == Kind::Field {
            continue;
        }
        let is_maker = !says_object && (own.name == own.owner || MAKERS.contains(&&*own.name));
        let is_other = !is_module && has_static && own.is_static == is_value;
        // What a type keeps for itself, and what Python and others do not show.
        let is_shut = own.is_shut
            && around != Some(&*own.owner)
            && !(language == Language::Rust && knowing.is_near(own));
        let is_inner = own.name.starts_with("__") && !place.typed.starts_with('_');
        if (is_maker && own.kind == Kind::Function) || is_other || is_shut || is_inner {
            continue;
        }
        // Go gives others only what begins with a capital.
        let is_small = language == Language::Go && own.name.starts_with(char::is_lowercase);
        if (is_small && !knowing.is_near(own))
            || !own
                .name
                .starts_with(|own| pieces::is_in_name(own) || own == '#')
        {
            continue;
        }
        let mut offer = offer(own, &knowing.shown(&member.gives), language);
        // The object is something that it takes where the type stands before it.
        if says_object && !is_value && is_of_object(own) {
            offer.takes = own.takes.to_string();
        }
        offered.push(offer);
    }
    // What makes an object comes before what needs one.
    if says_object && !is_value {
        offered.sort_by_key(|own| own.takes.contains("self"));
    }
    offered
}

/// `own` as it shows, which gives `gives` there.
fn offer(own: &Defined, gives: &str, language: Language) -> Offer {
    let gives = match own.kind {
        Kind::Type | Kind::Module | Kind::More => "",
        _ => gives,
    };
    let has_sign = matches!(language, Language::Php | Language::PowerShell);
    let bare = own.name.strip_prefix('$').filter(|_| has_sign);
    Offer {
        name: bare.map_or_else(|| own.name.clone(), Into::into),
        kind: own.kind,
        takes: shown_takes(own, language),
        gives: gives.to_owned(),
    }
}

/// What a function takes without the object that stands before the dot.
fn shown_takes(own: &Defined, language: Language) -> String {
    let has_object = matches!(language, Language::Rust | Language::Python | Language::Zig);
    if own.kind != Kind::Function {
        return String::new();
    }
    let Some(inner) = own.takes.strip_prefix('(').filter(|_| has_object) else {
        return own.takes.to_string();
    };
    let first = typed::split(inner.trim_end_matches(')'), ',')[0].trim();
    let bare = first
        .trim_start_matches('&')
        .trim_start_matches("mut ")
        .trim_start();
    let bare = bare.split([':', ' ']).next().unwrap_or(bare);
    let is_object =
        !own.owner.is_empty() && matches!(bare, "self" | "cls" | "'_" | "'a") || bare == "self";
    if !is_object {
        return own.takes.to_string();
    }
    let rest = inner[first.len()..].trim_start_matches([',', ' ']);
    format!("({rest}")
}

#[cfg(test)]
mod tests;
