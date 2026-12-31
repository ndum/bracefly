//! What stands before a dot, and what belongs to it, as far as the texts tell.

use std::cell::{Cell, OnceCell};
use std::collections::HashMap;

use super::expression::{Step, steps};
use super::scan::Scan;
use super::typed::{LIST, TABLE, Type, inside, split, with_types};
use super::{Defined, Kind, Shape, Types};

/// How many names may lead from one to the next, so that two that stand for each
/// other end.
const DEEPEST: usize = 12;
/// How many expressions are followed for one of them, and for all that is asked at once:
/// a file can hold values that lead to each other a thousand times.
const FOR_ONE: usize = 200;
const FOR_ALL: usize = 20_000;
/// How many names are looked at for all that is asked at once: a type can have as many
/// members as a file has names, and each step of an expression looks for one of them.
const LOOKS: usize = 2_000_000;
/// The most types that one is built on.
const BASES: usize = 100;
/// The most steps of an expression.
const STEPS: usize = 60;
/// The types that hold a value that can be missing or has to be waited for.
const HOLDS: [&str; 10] = [
    "Option",
    "Result",
    "Optional",
    "Future",
    "Promise",
    "Task",
    "ValueTask",
    "Awaitable",
    "Coroutine",
    "Ok",
];

/// What stands before a dot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Holder {
    /// A value of a type.
    Value(Type),
    /// The type itself.
    Type(Type),
    /// A module, by its name.
    Module(String),
}

/// A name that belongs to something, with what it gives there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Member<'a> {
    pub(super) own: &'a Defined,
    pub(super) gives: String,
}

/// Names by one of their texts, each with the next one that has the same, so that the
/// order in which they count stays.
#[derive(Default)]
struct Places<'a> {
    ends: HashMap<&'a str, (usize, usize)>,
    next: Vec<Option<usize>>,
}

impl<'a> Places<'a> {
    fn of(texts: impl Iterator<Item = &'a str>) -> Self {
        let mut found = Self::default();
        for (place, text) in texts.enumerate() {
            found.next.push(None);
            let ends = found.ends.entry(text).or_insert((place, place));
            if ends.1 != place {
                found.next[ends.1] = Some(place);
                ends.1 = place;
            }
        }
        found
    }

    /// The places of what has this text.
    fn with(&self, text: &str) -> impl Iterator<Item = usize> {
        let first = self.ends.get(text).map(|(first, _)| *first);
        std::iter::successors(first, |place| self.next[*place])
    }
}

/// All that is known where somebody types.
pub(super) struct Knowing<'a> {
    pub(super) shape: Shape,
    /// The text itself, and the line of the cursor in it.
    pub(super) own: &'a Scan,
    pub(super) line: usize,
    /// The name that others have for the text.
    pub(super) module: &'a str,
    /// The names of the text, of the other texts and of the library, in the order
    /// in which they count.
    names: Vec<&'a Defined>,
    /// The files by the names that they have as modules.
    files: Vec<(&'a str, &'a [Defined])>,
    by_name: OnceCell<Places<'a>>,
    by_owner: OnceCell<Places<'a>>,
    by_module: OnceCell<Places<'a>>,
    /// How many expressions can still be followed, for the one that is asked and in all, and
    /// how many names can still be looked at.
    left: Cell<(usize, usize)>,
    looks: Cell<usize>,
}

impl<'a> Knowing<'a> {
    /// What is known at `line` of the text that defines `own` and that others call
    /// `module`, with the other `files` and the `library`.
    pub(super) fn new(
        shape: Shape,
        (own, line): (&'a Scan, usize),
        module: &'a str,
        files: Vec<(&'a str, &'a [Defined])>,
        library: &'a [Defined],
    ) -> Self {
        let of_files = files.iter().flat_map(|(_, names)| names.iter());
        Self {
            shape,
            own,
            line,
            module,
            names: own.names.iter().chain(of_files).chain(library).collect(),
            files,
            by_name: OnceCell::new(),
            by_owner: OnceCell::new(),
            by_module: OnceCell::new(),
            left: Cell::new((0, FOR_ALL)),
            looks: Cell::new(LOOKS),
        }
    }

    /// Takes one of the looks that are left; `false` without any.
    fn look(&self) -> bool {
        let left = self.looks.get().checked_sub(1);
        self.looks.set(left.unwrap_or(0));
        left.is_some()
    }

    pub(super) fn all(&self) -> impl Iterator<Item = &'a Defined> {
        self.names.iter().copied()
    }

    /// The names that are called `name`.
    fn called(&self, name: &str) -> impl Iterator<Item = &'a Defined> {
        self.places_of(name).map(|place| self.names[place])
    }

    /// Their places among all names.
    fn places_of(&self, name: &str) -> impl Iterator<Item = usize> {
        let places = self
            .by_name
            .get_or_init(|| Places::of(self.all().map(|own| &*own.name)));
        places.with(name).take_while(|_| self.look())
    }

    /// The names that belong to `owner`.
    fn belonging_to(&self, owner: &str) -> impl Iterator<Item = &'a Defined> {
        let places = self
            .by_owner
            .get_or_init(|| Places::of(self.all().map(|own| &*own.owner)));
        let own = places.with(owner).take_while(|_| self.look());
        own.map(|place| self.names[place])
    }

    /// What the files define that others call `module`.
    fn files_of(&self, module: &str) -> impl Iterator<Item = &'a [Defined]> {
        let places = self
            .by_module
            .get_or_init(|| Places::of(self.files.iter().map(|own| own.0)));
        let own = places.with(module).take_while(|_| self.look());
        own.map(|place| self.files[place].1)
    }

    /// Begins with something new that is asked, for which there are expressions left.
    fn begin(&self) {
        let (_, all) = self.left.get();
        self.left.set((FOR_ONE.min(all), all));
    }

    /// Takes one of the expressions that are left.
    fn take_one(&self) -> Option<()> {
        let (one, all) = self.left.get();
        self.left.set((one.checked_sub(1)?, all.checked_sub(1)?));
        Some(())
    }

    /// What the expression `text` stands for. With `is_path` it leads to a type or
    /// a module, as what stands before two colons does, and a variable of the same
    /// name counts for nothing.
    pub(super) fn holder(&self, text: &str, is_path: bool) -> Option<Holder> {
        self.begin();
        // The sign of a name in JavaScript that only its type uses.
        let bare = text.replace('#', "");
        let text = bare.as_str();
        if is_path {
            let last = text.rsplit("::").next().unwrap_or(text);
            return self.free(last.trim(), "", false, DEEPEST).or_else(|| {
                let is_own = self.shape.own.contains(&last);
                is_own.then(|| self.expression(last, DEEPEST)).flatten()
            });
        }
        self.expression(text, DEEPEST)
    }

    fn expression(&self, text: &str, deep: usize) -> Option<Holder> {
        let deep = deep.checked_sub(1)?;
        self.take_one()?;
        let steps = steps(text);
        if steps.len() > STEPS {
            return None;
        }
        let (first, rest) = steps.split_first()?;
        let mut rest = rest.iter().peekable();
        let is_called = |next: Option<&&Step<'_>>| matches!(next, Some(Step::Call));
        let mut now = match first {
            Step::Name(name, types) => {
                let called = is_called(rest.peek());
                self.named(name, types, called, deep)?
            }
            Step::Text => Holder::Value(Type::named("\"\"")),
            Step::Number(number) => {
                let is_whole = !number.contains('.') || number.contains("..");
                Holder::Value(Type::named(if is_whole { "0" } else { "0.5" }))
            }
            Step::List(inner) => {
                let mut list = Type::named(LIST);
                // It holds what its first value is.
                if let Some(Holder::Value(held)) = self.expression(split(inner, ',')[0], deep) {
                    list.of = vec![self.plain(&held)];
                }
                Holder::Value(list)
            }
            Step::Table => Holder::Value(Type::named(TABLE)),
            Step::Holds(inner, open) => {
                let held = split(inner, ',');
                let name = match (open, held.len()) {
                    ('[', _) => LIST,
                    (_, 1) => "Set",
                    _ => TABLE,
                };
                Holder::Value(Type::with(name, &held))
            }
            Step::Inner(inner) => self.expression(inner, deep)?,
            Step::Call | Step::Item | Step::Taken | Step::As(_) | Step::Awaited => return None,
        };
        while let Some(step) = rest.next() {
            now = match step {
                Step::Name(name, types) => {
                    let called = is_called(rest.peek());
                    match (self.member(&now, name, types, called, deep), now) {
                        (Some(found), _) => found,
                        // `Harbor.new` of Ruby, and where nobody has seen the function.
                        (None, Holder::Type(own)) if *name == "new" => Holder::Value(own),
                        _ => return None,
                    }
                }
                // An object of the type; what a function gives is known already.
                Step::Call => match now {
                    Holder::Type(own) => Holder::Value(own),
                    now => now,
                },
                Step::Item => match now {
                    Holder::Value(own) => Holder::Value(self.item(&own)?),
                    Holder::Type(own) => Holder::Type(own),
                    Holder::Module(_) => return None,
                },
                Step::Taken | Step::Awaited => match now {
                    Holder::Value(own) => Holder::Value(taken_out(own)),
                    now => now,
                },
                Step::As(of) => Holder::Value(Type::read(of)?),
                Step::Text
                | Step::Number(_)
                | Step::List(_)
                | Step::Table
                | Step::Holds(..)
                | Step::Inner(_) => {
                    return None;
                }
            };
        }
        Some(now)
    }

    /// `own` as somebody would write it: a string has a sign for its type in the lists
    /// of the libraries.
    fn plain(&self, own: &Type) -> String {
        let is_sign = !own
            .name
            .starts_with(|own: char| own.is_alphabetic() || own == '_');
        let known = self.called(&own.name).find(|other| is_type(other));
        match known.filter(|_| is_sign) {
            // What it holds is not known.
            Some(known) if own.of.is_empty() => {
                known.gives.split('<').next().unwrap_or_default().to_owned()
            }
            _ if own.of.is_empty() => own.name.clone(),
            _ => format!("{}<{}>", own.name, own.of.join(", ")),
        }
    }

    /// Whether `own` is defined in a file that belongs to the same module as the text.
    pub(super) fn is_near(&self, own: &Defined) -> bool {
        let is_in = |names: &[Defined]| names.as_ptr_range().contains(&std::ptr::from_ref(own));
        is_in(&self.own.names) || self.files_of(self.module).any(is_in)
    }

    /// What one of the values in `of` is.
    fn item(&self, of: &Type) -> Option<Type> {
        if let Some(held) = of.held().and_then(Type::read) {
            return Some(held);
        }
        // What the type is built on can say it, as `class Tides(list[Tide])`.
        { self.called(&of.name) }
            .filter(|own| is_type(own))
            .flat_map(|own| split(&own.gives, ','))
            .find_map(|base| Type::read(base)?.held().and_then(Type::read))
    }

    /// What the name `name` stands for where the cursor is.
    fn named(&self, name: &str, types: &str, called: bool, deep: usize) -> Option<Holder> {
        let around = self.own.around.as_deref();
        if self.shape.own.contains(&name) {
            let own = around.map(Type::named)?;
            // `Self` and `static` stand for the type.
            let is_type = name.starts_with(char::is_uppercase) || matches!(name, "cls" | "static");
            return Some(if is_type {
                Holder::Type(own)
            } else {
                Holder::Value(own)
            });
        }
        // `@height` of Ruby, and where nobody has to say whose something is.
        let is_silent = matches!(self.shape.types, Types::Before)
            || self.shape.own == ["this"] && self.shape.types == Types::BehindColon;
        let of_object = |name: &str| {
            let around = around.map(|own| Holder::Value(Type::named(own)))?;
            self.member(&around, name, "", called, deep)
        };
        if let Some(name) = name.strip_prefix('@') {
            return of_object(name);
        }
        let near = self.own.locals.iter().rev();
        let local = { near }.find(|local| local.name == name && local.line <= self.line);
        if let Some(local) = local.filter(|local| !local.gives.is_empty()) {
            let object = self.object(name, &local.gives);
            return object.or_else(|| self.given(&local.gives, None, deep));
        }
        if is_silent && let Some(found) = of_object(name) {
            return Some(found);
        }
        self.free(name, types, called, deep)
    }

    /// The object `name` that is written out with names of its own, by what `gives` it.
    fn object(&self, name: &str, gives: &str) -> Option<Holder> {
        let has_names = || self.belonging_to(name).next().is_some();
        let is_object = gives.starts_with("={") && has_names();
        is_object.then(|| Holder::Value(Type::named(name)))
    }

    /// What `name` stands for that belongs to nothing: a type, a module, or what
    /// stands outside of all.
    fn free(&self, name: &str, types: &str, called: bool, deep: usize) -> Option<Holder> {
        let known = self.own.modules.iter().find(|(own, _)| own == name);
        let name = known.map_or(name, |(_, module)| module.as_str());
        let is_it = |own: &&Defined| is_alone(own) || own.kind == Kind::Type;
        // A module and a type in it can have one name, as `datetime` of Python; what the
        // text imports says which one is meant.
        let is_module = |own: &&Defined| (own.kind == Kind::Module) == known.is_some();
        let likely = self.called(name).filter(is_it).filter(is_module);
        let others = self
            .called(name)
            .filter(is_it)
            .filter(|own| !is_module(own));
        for own in likely.chain(others) {
            match own.kind {
                Kind::Type => return Some(Holder::Type(with(own, types))),
                Kind::Module => return Some(Holder::Module(name.to_owned())),
                Kind::Function if called => return self.given(&own.gives, None, deep),
                Kind::Constant | Kind::Variable if !own.gives.is_empty() => {
                    let object = self.object(name, &own.gives);
                    return object.or_else(|| self.given(&own.gives, None, deep));
                }
                _ => {}
            }
        }
        // `"net/http"` of Go and `./tide` of JavaScript, by their last part.
        let stem = name.rsplit(['/', '.']).next().unwrap_or(name);
        let is_file = self.files_of(stem).next().is_some();
        is_file.then(|| Holder::Module(stem.to_owned()))
    }

    /// The type that `gives` says of a name, as it shows; nothing where that is not
    /// known.
    pub(super) fn shown(&self, gives: &str) -> String {
        if !gives.starts_with(['=', '*']) || gives.starts_with("*const") {
            return gives.to_owned();
        }
        self.begin();
        match self.given(gives, None, DEEPEST) {
            Some(Holder::Value(own)) => {
                let own = self.plain(&own);
                let is_type = own.starts_with(|own: char| !own.is_ascii_digit() && own != '"');
                if is_type { own } else { String::new() }
            }
            _ => String::new(),
        }
    }

    /// What `gives` says of a name, which is a type, a value or something that holds
    /// one. In the names that belong to `of` a type can stand for that.
    fn given(&self, gives: &str, of: Option<&Type>, deep: usize) -> Option<Holder> {
        if let Some(value) = gives.strip_prefix('=') {
            return self.expression(value, deep);
        }
        if let Some(value) = gives.strip_prefix('*') {
            // A pointer of C looks the same, but a type can stand for itself.
            let held = match self.expression(value, deep) {
                Some(Holder::Value(own)) => self.item(&own),
                _ => None,
            };
            return held.or_else(|| Type::read(value)).map(Holder::Value);
        }
        let own = Type::read(gives)?;
        let is_of = matches!(&*own.name, "Self" | "self" | "this" | "static");
        let own = of.filter(|_| is_of).cloned().unwrap_or(own);
        Some(Holder::Value(own))
    }

    /// What the member `name` of `of` stands for.
    fn member(
        &self,
        of: &Holder,
        name: &str,
        types: &str,
        called: bool,
        deep: usize,
    ) -> Option<Holder> {
        let deep = deep.checked_sub(1)?;
        if let Holder::Module(module) = of {
            // A module in the module.
            let whole = format!("{module}.{name}");
            if { self.called(&whole) }.any(|own| own.kind == Kind::Module) {
                return Some(Holder::Module(whole));
            }
        }
        let member = self.member_called(of, name, called);
        #[cfg(test)]
        self.hold_against_all(of, (name, called), member.as_ref());
        let member = member?;
        // A function that is not called is none of what it gives, but in Ruby nobody
        // sees the difference, and in Scala one without brackets has none in a call.
        let is_value = member.own.kind != Kind::Function
            || called
            || self.shape.assigns
            || member.own.takes.is_empty();
        if !is_value {
            return None;
        }
        if member.own.kind == Kind::Type {
            return Some(Holder::Type(with(member.own, types)));
        }
        // `collect::<Vec<Tide>>()`, and `get<Tide>()`
        if !types.is_empty() && (member.gives.is_empty() || is_open(&member.gives)) {
            return Type::read(split(types, ',')[0]).map(Holder::Value);
        }
        let held = match of {
            Holder::Value(own) | Holder::Type(own) => Some(own),
            Holder::Module(_) => None,
        };
        self.given(&member.gives, held, deep)
    }

    /// The first of the [`Self::members`] of `of` with this `name`: a function where it is
    /// `called` and something else where it is not, as far as there is one.
    fn member_called(&self, of: &Holder, name: &str, called: bool) -> Option<Member<'a>> {
        // JavaScript has a sign before what only the type itself uses.
        let hidden = format!("#{name}");
        let mut places: Vec<usize> = self.places_of(name).collect();
        places.extend(self.places_of(&hidden));
        places.sort_unstable();
        let named: Vec<&'a Defined> = places.into_iter().map(|at| self.names[at]).collect();
        // A field and a function can have the same name.
        let is_meant = |own: &Defined| (own.kind == Kind::Function) == called;
        let mut other: Option<Member<'a>> = None;
        let mut found = None;
        let mut take = |own: &'a Defined, gives: &dyn Fn() -> String| {
            let member = || Member {
                own,
                gives: gives(),
            };
            if is_meant(own) {
                found = Some(member());
            } else if other.is_none() {
                other = Some(member());
            }
            found.is_none()
        };
        match of {
            Holder::Module(module) => {
                let of_list = format!("{module}.");
                let listed = named.iter().filter(|own| *own.owner == *of_list);
                let files: Vec<&[Defined]> = self.files_of(module).collect();
                let in_files = named.iter().filter(|own| {
                    let is_in = |names: &&[Defined]| {
                        names
                            .as_ptr_range()
                            .contains(&std::ptr::from_ref::<Defined>(own))
                    };
                    is_of_module(own) && self.look() && files.iter().any(is_in)
                });
                let mut all = listed.chain(in_files);
                all.all(|own| take(own, &|| own.gives.to_string()));
            }
            Holder::Value(own) | Holder::Type(own) => self.each_base(own, |own, names| {
                let mut of_type = named.iter().filter(|member| *member.owner == *own.name);
                of_type.all(|member| take(member, &|| with_types(&member.gives, names, &own.of)))
            }),
        }
        found.or(other)
    }

    /// Holds what [`Self::member_called`] found against the list of all members, where that is
    /// no very long one.
    #[cfg(test)]
    fn hold_against_all(
        &self,
        of: &Holder,
        (name, called): (&str, bool),
        found: Option<&Member<'a>>,
    ) {
        let looks = self.looks.replace(usize::MAX);
        if looks > 0 && self.names.len() < 9_000 {
            let all = self.members(of);
            let named = |member: &&Member<'_>| member.own.name.trim_start_matches('#') == name;
            let is_meant = |member: &&Member<'_>| (member.own.kind == Kind::Function) == called;
            let first = all.iter().filter(named).find(is_meant);
            assert_eq!(
                found,
                first.or_else(|| all.iter().find(named)),
                "{of:?}.{name}"
            );
        }
        self.looks.set(looks);
    }

    /// Goes through the type `of` and what it is built on, the first one first, for as long
    /// as `goes_on` says. That gets each one with the names in the brackets of its type.
    fn each_base(&self, of: &Type, mut goes_on: impl FnMut(&Type, &[String]) -> bool) {
        let mut open = vec![of.clone()];
        let mut seen: Vec<String> = Vec::new();
        while let Some(own) = open.pop() {
            if seen.contains(&own.name) || seen.len() > 4 * DEEPEST {
                continue;
            }
            seen.push(own.name.clone());
            let types: Vec<&Defined> = { self.called(&own.name) }
                .filter(|other| is_type(other))
                .collect();
            let names = types.iter().find(|own| !own.takes.is_empty());
            let names = names.map_or_else(Vec::new, |own| names_of(&own.takes));
            if !goes_on(&own, &names) {
                return;
            }
            // What it is built on comes after it, the first one first.
            let bases = types.iter().flat_map(|own| split(&own.gives, ','));
            let bases = bases.map(|base| with_types(base, &names, &own.of));
            let bases = bases.filter_map(|base| Type::read(&base)).take(BASES);
            let bases: Vec<Type> = bases.collect();
            open.extend(bases.into_iter().rev());
        }
    }

    /// What belongs to `of`, in the order in which it is defined, each name once.
    pub(super) fn members(&self, of: &Holder) -> Vec<Member<'a>> {
        self.members_by(of, false)
    }

    /// The same, `with_ways` with each way to call a function.
    fn members_by(&self, of: &Holder, with_ways: bool) -> Vec<Member<'a>> {
        let of = match of {
            Holder::Module(name) => return self.of_module(name),
            Holder::Value(own) | Holder::Type(own) => own,
        };
        let mut found: Vec<Member<'a>> = Vec::new();
        // Whose the first one of each name is, for functions and for others.
        let mut known: HashMap<(&str, bool), &str> = HashMap::new();
        self.each_base(of, |own, names| {
            for member in self.belonging_to(&own.name) {
                let key = (&*member.name, member.kind == Kind::Function);
                let is_first = !known.contains_key(&key);
                let owner = *known.entry(key).or_insert(&member.owner);
                if !(is_first || with_ways && *owner == *member.owner) {
                    continue;
                }
                found.push(Member {
                    own: member,
                    gives: with_types(&member.gives, names, &own.of),
                });
            }
            true
        });
        found
    }

    /// The names of the module `name`: a list of the library, or a file.
    fn of_module(&self, name: &str) -> Vec<Member<'a>> {
        let of_list = format!("{name}.");
        let of_list = self.belonging_to(&of_list);
        let of_files = self.files_of(name).flatten().take_while(|_| self.look());
        let of_files = of_files.filter(|own| is_of_module(own));
        { of_list.chain(of_files) }
            .map(|own| Member {
                own,
                gives: own.gives.to_string(),
            })
            .collect()
    }

    /// The functions that `text` can call, each with the type of what it gives there.
    pub(super) fn functions(&self, text: &str) -> Vec<Member<'a>> {
        let steps = steps(text);
        let Some((Step::Name(name, _), before)) = steps.split_last() else {
            return Vec::new();
        };
        // A macro of Rust has a sign behind its name.
        let is_named = |own: &Defined| {
            let bare = own.name.trim_start_matches('#');
            *bare == **name || bare.strip_suffix('!') == Some(*name)
        };
        let is_function = |own: &&Defined| own.kind == Kind::Function && is_named(own);
        let as_member = |own: &'a Defined| Member {
            own,
            gives: self.shown(&own.gives),
        };
        if before.is_empty() {
            let is_free = |own: &&Defined| is_alone(own) && is_function(own);
            // What makes an object of a type.
            let makes = |own: &&Defined| {
                let is_maker = matches!(
                    &*own.name,
                    "__init__" | "constructor" | "__construct" | "init"
                ) || own.name == own.owner;
                own.kind == Kind::Function && *own.owner == **name && is_maker
            };
            let around = self.own.around.as_deref().unwrap_or_default();
            let is_own =
                |own: &&Defined| !around.is_empty() && *own.owner == *around && is_function(own);
            let all = self
                .all()
                .filter(|own| is_free(own) || makes(own) || is_own(own));
            return all.map(as_member).collect();
        }
        // The text before the name, up to its dot.
        let at = text.rfind(name).unwrap_or(0);
        let before = text[..at].trim_end_matches(['.', ':', '>', '-', '?', '!', ' ']);
        let is_path = text[..at].trim_end().ends_with("::");
        let Some(holder) = self.holder(before, is_path) else {
            return Vec::new();
        };
        let members = self.members_by(&holder, true).into_iter();
        members.filter(|member| is_function(&member.own)).collect()
    }
}

/// Whether `own` belongs to no type, but to nothing or to a module of a library, from
/// which a text can import it.
fn is_alone(own: &Defined) -> bool {
    own.owner.is_empty() || own.owner.ends_with('.')
}

/// Whether a file gives `own` to others under its own name.
fn is_of_module(own: &Defined) -> bool {
    own.owner.is_empty() && own.kind != Kind::More
}

/// Whether `own` says something of a type.
const fn is_type(own: &Defined) -> bool {
    matches!(own.kind, Kind::Type | Kind::More)
}

/// The type `own` with the `types` that stand behind its name.
fn with(own: &Defined, types: &str) -> Type {
    let mut found = Type::named(&own.name);
    if !types.is_empty() {
        let of = split(types, ',').into_iter();
        found.of = of.map(|one| one.trim().to_owned()).collect();
    }
    found
}

/// The names in the brackets of a type, such as `T` in `<T: Copy, 'a>`.
fn names_of(takes: &str) -> Vec<String> {
    let inner = takes.get(1..).map_or("", |rest| inside(rest, '>').0);
    let inner = inner.trim_end_matches(']');
    { split(inner, ',').into_iter() }
        .map(|one| {
            let one = one
                .trim()
                .trim_start_matches("typename ")
                .trim_start_matches("class ");
            let one = one.trim_start_matches("out ").trim_start_matches("in ");
            let end = one.find([':', ' ', '=']).unwrap_or(one.len());
            one[..end].to_owned()
        })
        .filter(|one| !one.starts_with('\''))
        .collect()
}

/// Whether what a function gives is only known by who calls it.
fn is_open(gives: &str) -> bool {
    gives.len() == 1 && gives.starts_with(char::is_uppercase)
}

/// What stands in something that can be missing or has to be waited for.
fn taken_out(own: Type) -> Type {
    let is_held = HOLDS.contains(&&*own.name);
    let held = is_held.then(|| own.held().and_then(Type::read)).flatten();
    held.unwrap_or(own)
}
