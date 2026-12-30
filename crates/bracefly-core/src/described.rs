//! Files in which a person describes something for the editor: a language of
//! their own, a debugger, a tool that formats or what is started in a folder.
//! Each is TOML whose names are [`Field`]s. A new file has all of them with
//! what they mean, and a line that says nothing sensible is told and costs only
//! itself.

use crate::lang;
use crate::toml::{self, Problem, Value};
use crate::ui::Language;

/// A sentence or a part of one in English and in German.
pub(crate) type Both = (&'static str, &'static str);

/// What such a file can say of a `T`.
pub(crate) struct Field<T: 'static> {
    pub(crate) name: &'static str,
    /// What it is, for a new file.
    pub(crate) about: Both,
    /// What it takes, for a new file's reader and for whoever wrote something else.
    pub(crate) takes: Both,
    /// Its value in a new file, and whether it counts there. The others are
    /// comments.
    pub(crate) example: &'static str,
    pub(crate) is_usual: bool,
    /// Gives it to the `T`, if that takes the value.
    pub(crate) set: fn(&mut T, &Value) -> bool,
}

impl<T> Field<T> {
    /// The field as it stands in a new file in `language`, with `value` in the
    /// place of the example.
    pub(crate) fn written(&self, language: Language, value: Option<&str>) -> String {
        let about = language.pick(self.about.0, self.about.1);
        let off = if self.is_usual || value.is_some() {
            ""
        } else {
            "# "
        };
        let (name, value) = (self.name, value.unwrap_or(self.example));
        format!("\n# {about}\n{off}{name} = {value}\n")
    }
}

/// What is wrong on `line`, where `name` is none of `fields` or one that takes
/// no such value.
pub(crate) fn problem<T>(fields: &[Field<T>], line: usize, name: &str) -> Problem {
    let field = fields.iter().find(|field| field.name == name);
    let (english, german) = match field {
        Some(Field { takes, .. }) => (
            format!("Invalid value for {name}. Allowed: {}.", takes.0),
            format!("Ungültiger Wert für {name}. Erlaubt: {}.", takes.1),
        ),
        None => (
            format!("Unknown field: {name}."),
            format!("Unbekanntes Feld: {name}."),
        ),
    };
    Problem::new(line, english, german)
}

/// Reads a file whose names are `fields`: what `text` says of a `T`, and the
/// lines that do not count.
///
/// # Errors
///
/// As [`toml::parse`].
pub(crate) fn read<T: Default>(
    text: &str,
    fields: &[Field<T>],
) -> Result<(T, Vec<Problem>), toml::Error> {
    let (table, entries) = toml::read(text)?;
    let (mut read, mut problems) = (T::default(), Vec::new());
    for entry in entries {
        let name = entry.key.join(".");
        let field = fields.iter().find(|field| field.name == name);
        let found = field.zip(toml::get(&table, &name));
        if !found.is_some_and(|(field, value)| (field.set)(&mut read, value)) {
            problems.push(problem(fields, entry.line, &name));
        }
    }
    Ok((read, problems))
}

/// A text of a new file about `fields`, below what `about` says of it.
pub(crate) fn new_file<T>(about: Both, fields: &[Field<T>], language: Language) -> String {
    let mut text = language.pick(about.0, about.1).into_owned();
    for field in fields {
        text.push_str(&field.written(language, None));
    }
    text
}

/// `value` as a text that is not empty.
pub(crate) fn text(value: &Value) -> Option<String> {
    let text = value.as_str().map(str::trim);
    text.filter(|text| !text.is_empty()).map(str::to_owned)
}

/// The words of the languages that a list names, each as the editor calls it. A
/// language of the user can come later than what is described for it.
pub(crate) fn languages(value: &Value) -> Option<Vec<String>> {
    let id = |word: String| match lang::Language::from_fence(&word) {
        Some(language) => language.id().to_owned(),
        None => word.to_lowercase(),
    };
    let words = value.as_array().and_then(texts)?;
    Some(words.into_iter().map(id).collect())
}

/// A system that a description can be for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum System {
    Windows,
    MacOs,
}

impl System {
    /// What a field for it is about, what it takes, and an example.
    pub(crate) const ABOUT: Both = (
        "Operating system this file applies to",
        "Betriebssystem, für das diese Datei gilt",
    );
    pub(crate) const TAKES: Both = ("\"windows\" or \"macos\"", "\"windows\" oder \"macos\"");
    pub(crate) const EXAMPLE: &'static str = "\"windows\"";

    /// The one that `value` names.
    pub(crate) fn of(value: &Value) -> Option<Self> {
        match value.as_str()? {
            "windows" => Some(Self::Windows),
            "macos" => Some(Self::MacOs),
            _ => None,
        }
    }

    /// Whether it is the one that `is_macos` or is Windows.
    pub(crate) fn is_it(self, is_macos: bool) -> bool {
        (self == Self::MacOs) == is_macos
    }
}

/// The texts of a list, if it holds nothing else.
pub(crate) fn texts(values: &[Value]) -> Option<Vec<String>> {
    let text = |value: &Value| value.as_str().map(str::to_owned);
    values.iter().map(text).collect()
}

/// The commands that `value` has, one alone or a list; none of them is empty.
pub(crate) fn commands(value: &Value) -> Option<Vec<String>> {
    let one = value.as_str().map(|line| vec![line.to_owned()]);
    let lines = one.or_else(|| texts(value.as_array()?))?;
    let is_right = !lines.is_empty() && lines.iter().all(|line| !line.trim().is_empty());
    is_right.then_some(lines)
}
