//! The part of TOML that the editor reads and writes: tables and arrays of
//! tables with dotted names, keys bare or quoted, basic and literal strings,
//! decimal numbers with and without a fraction, booleans, arrays and inline
//! tables, and comments. Dates, multi-line strings, numbers in other bases and
//! those that are not finite are refused.
//!
//! The session file belongs to the editor, which writes it as a whole. The
//! settings file belongs to a person: [`change`] writes one value into it and
//! leaves the comments and the order as they are.

use std::borrow::Cow;
use std::fmt::Write as _;
use std::ops::Range;

use crate::ui::Language;

/// The mark that some programs put at the start of a text in UTF-8.
const BYTE_ORDER_MARK: char = '\u{FEFF}';

/// A value of the part of TOML the editor uses.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    /// A basic or literal string.
    String(String),
    /// A decimal integer.
    Integer(i64),
    /// A finite decimal number with a fraction or an exponent.
    Float(f64),
    /// `true` or `false`.
    Boolean(bool),
    /// An array, also an array of tables.
    Array(Vec<Self>),
    /// A table, also an inline table.
    Table(Table),
}

/// A table: its keys and values in the order they were written.
pub(crate) type Table = Vec<(String, Value)>;

/// What is wrong with a text, as a sentence in English and in German.
type Reason = (&'static str, &'static str);

const NOT_UTF_8: Reason = ("Invalid UTF-8.", "Ungültiges UTF-8.");
const NO_NAME: Reason = ("Key expected.", "Schlüssel erwartet.");
const NO_EQUALS: Reason = (
    "Missing = after the key.",
    "Nach dem Schlüssel fehlt ein =.",
);
const NO_VALUE: Reason = ("Missing value after the =.", "Nach dem = fehlt ein Wert.");
const NO_SUCH_VALUE: Reason = ("Invalid value.", "Ungültiger Wert.");
const OPEN_STRING: Reason = ("Unterminated string.", "Zeichenkette nicht abgeschlossen.");
const LONG_STRING: Reason = (
    "Multi-line strings are not supported.",
    "Mehrzeilige Zeichenketten werden nicht unterstützt.",
);
const NO_SUCH_ESCAPE: Reason = ("Invalid escape sequence.", "Ungültige Escapesequenz.");
const NO_SUCH_CHARACTER: Reason = (
    "Invalid Unicode escape sequence.",
    "Ungültige Unicode-Escapesequenz.",
);
const OPEN_ARRAY: Reason = (
    "Missing comma or ] in an array.",
    "In einem Array fehlt ein Komma oder ein ].",
);
const OPEN_INLINE_TABLE: Reason = (
    "Missing comma or } in an inline table.",
    "In einer Inline-Tabelle fehlt ein Komma oder ein }.",
);
const OPEN_HEADER: Reason = (
    "Missing ] in a table header.",
    "In einem Tabellenkopf fehlt ein ].",
);
const MORE: Reason = (
    "Unexpected content at the end of the line.",
    "Unerwarteter Inhalt am Zeilenende.",
);
const TWICE: Reason = ("Duplicate key.", "Doppelter Schlüssel.");
const TOO_MUCH: Reason = (
    "Too deeply nested or too many entries.",
    "Zu tief verschachtelt oder zu viele Einträge.",
);
const NO_TABLE: Reason = (
    "This key already has a value and cannot be a table.",
    "Dieser Schlüssel hat bereits einen Wert und kann keine Tabelle sein.",
);

/// Why a text is not TOML of the part the editor reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Error {
    /// The line, counted from one.
    pub line: usize,
    reason: Reason,
}

impl Error {
    /// What is wrong on the line, as a sentence in `language`.
    #[must_use]
    pub(crate) fn reason(&self, language: Language) -> Cow<'static, str> {
        language.pick(self.reason.0, self.reason.1)
    }
}

/// A line that does not count although it is TOML: its name means nothing
/// there, or it takes no such value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Problem {
    /// Its number, counted from one.
    pub(crate) line: usize,
    /// What is wrong, as a sentence in English and in German.
    text: [String; 2],
}

impl Problem {
    pub(crate) const fn new(line: usize, english: String, german: String) -> Self {
        Self {
            line,
            text: [english, german],
        }
    }

    /// What is wrong there, as a sentence in `language`.
    pub(crate) fn text(&self, language: Language) -> String {
        let [english, german] = &self.text;
        language.pick(english, german).into_owned()
    }
}

/// A key with its value or the header of a table, and where it stands in the
/// text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    /// The parts of the key as it is written there, without the name of its
    /// table, or those of the table's name.
    pub key: Vec<String>,
    /// The line that it begins on, counted from one.
    pub line: usize,
    /// The byte that it begins at.
    start: usize,
    /// The bytes of the value; none for a header.
    value: Option<Range<usize>>,
}

impl Entry {
    /// Whether it is the header of a table.
    #[must_use]
    pub(crate) const fn is_header(&self) -> bool {
        self.value.is_none()
    }
}

impl Value {
    /// The string, if the value is one.
    #[must_use]
    pub(crate) fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(text) => Some(text),
            _ => None,
        }
    }

    /// The integer, if the value is one.
    #[must_use]
    pub(crate) const fn as_integer(&self) -> Option<i64> {
        match self {
            Self::Integer(number) => Some(*number),
            _ => None,
        }
    }

    /// The number, if the value is one.
    #[must_use]
    pub(crate) const fn as_number(&self) -> Option<f64> {
        match self {
            #[expect(clippy::cast_precision_loss, reason = "a number for a setting")]
            Self::Integer(number) => Some(*number as f64),
            Self::Float(number) => Some(*number),
            _ => None,
        }
    }

    /// The boolean, if the value is one.
    #[must_use]
    pub(crate) const fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Boolean(value) => Some(*value),
            _ => None,
        }
    }

    /// The elements, if the value is an array.
    #[must_use]
    pub(crate) fn as_array(&self) -> Option<&[Self]> {
        match self {
            Self::Array(values) => Some(values),
            _ => None,
        }
    }

    /// The table, if the value is one.
    #[must_use]
    pub(crate) const fn as_table(&self) -> Option<&Table> {
        match self {
            Self::Table(table) => Some(table),
            _ => None,
        }
    }
}

/// The value of `key` in `table`.
#[must_use]
pub(crate) fn get<'a>(table: &'a Table, key: &str) -> Option<&'a Value> {
    table
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value)
}

/// Whether a key can hold `character` without quotation marks.
const fn is_bare(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '_' | '-')
}

/// A TOML text and how far it is read.
struct Reader<'a> {
    text: &'a str,
    /// The byte that comes next.
    at: usize,
    /// Its line, counted from one.
    line: usize,
    /// How many arrays and tables lie around it within a value.
    depth: usize,
}

/// How deep arrays and tables may lie in each other within a value and by a name, and how
/// many entries a table may have. A folder of anybody can hold a file with any number of
/// them, and reading what is nested takes stack.
const DEEPEST: usize = 64;
const ENTRIES: usize = 10_000;

impl<'a> Reader<'a> {
    const fn error(&self, reason: Reason) -> Error {
        Error {
            line: self.line,
            reason,
        }
    }

    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn next(&mut self) -> Option<char> {
        let character = self.peek()?;
        self.at += character.len_utf8();
        self.line += usize::from(character == '\n');
        Some(character)
    }

    /// Goes past `expected` when it comes next, and says whether it did.
    fn take(&mut self, expected: char) -> bool {
        let is_next = self.peek() == Some(expected);
        if is_next {
            self.next();
        }
        is_next
    }

    /// Goes past the characters of one line that are `wanted`.
    fn take_while(&mut self, wanted: impl Fn(char) -> bool) -> &'a str {
        let rest = self.rest();
        let end = rest.find(|character| !wanted(character));
        let taken = &rest[..end.unwrap_or(rest.len())];
        self.at += taken.len();
        taken
    }

    /// Skips spaces and tabs.
    fn skip_blanks(&mut self) {
        self.take_while(|character| matches!(character, ' ' | '\t'));
    }

    /// Skips spaces, tabs, line breaks and comments.
    fn skip_space(&mut self) {
        loop {
            match self.peek() {
                Some(' ' | '\t' | '\r' | '\n') => {
                    self.next();
                }
                Some('#') => self.skip_comment(),
                _ => return,
            }
        }
    }

    fn skip_comment(&mut self) {
        self.take_while(|character| character != '\n');
    }

    /// Expects the end of a line, after blanks and a comment.
    fn end_of_line(&mut self) -> Result<(), Error> {
        self.skip_blanks();
        if self.peek() == Some('#') {
            self.skip_comment();
        }
        let rest = self.rest();
        if rest.is_empty() || rest.starts_with('\n') || rest.starts_with("\r\n") {
            Ok(())
        } else {
            Err(self.error(MORE))
        }
    }

    /// A key of one or more parts joined by dots.
    fn key(&mut self) -> Result<Vec<String>, Error> {
        let mut parts = Vec::new();
        loop {
            self.skip_blanks();
            let part = if self.take('"') {
                self.basic_string()?
            } else if self.take('\'') {
                self.literal_string()?
            } else {
                let bare = self.take_while(is_bare);
                if bare.is_empty() {
                    return Err(self.error(NO_NAME));
                }
                bare.to_owned()
            };
            parts.push(part);
            if self.depth + parts.len() > DEEPEST {
                return Err(self.error(TOO_MUCH));
            }
            self.skip_blanks();
            if !self.take('.') {
                return Ok(parts);
            }
        }
    }

    /// The rest of a basic string after its opening quote.
    fn basic_string(&mut self) -> Result<String, Error> {
        let mut text = String::new();
        loop {
            text.push_str(self.take_while(|character| !matches!(character, '"' | '\\' | '\n')));
            if self.take('"') {
                return Ok(text);
            }
            if !self.take('\\') {
                return Err(self.error(OPEN_STRING));
            }
            text.push(self.escaped()?);
        }
    }

    /// The character that is written behind a backslash.
    fn escaped(&mut self) -> Result<char, Error> {
        let kind = self.peek();
        let digits = match kind {
            Some('u') => 4,
            Some('U') => 8,
            _ => 0,
        };
        let character = match kind {
            Some('b') => '\u{8}',
            Some('t') => '\t',
            Some('n') => '\n',
            Some('f') => '\u{C}',
            Some('r') => '\r',
            Some(same @ ('"' | '\\')) => same,
            Some('u' | 'U') => {
                let code = self.rest().get(1..=digits).unwrap_or_default();
                let is_number = code.bytes().all(|byte| byte.is_ascii_hexdigit());
                u32::from_str_radix(code, 16)
                    .ok()
                    .filter(|_| is_number)
                    .and_then(char::from_u32)
                    .ok_or_else(|| self.error(NO_SUCH_CHARACTER))?
            }
            _ => return Err(self.error(NO_SUCH_ESCAPE)),
        };
        self.at += 1 + digits;
        Ok(character)
    }

    /// The rest of a literal string after its opening quote.
    fn literal_string(&mut self) -> Result<String, Error> {
        let text = self.take_while(|character| !matches!(character, '\'' | '\n'));
        if self.take('\'') {
            Ok(text.to_owned())
        } else {
            Err(self.error(OPEN_STRING))
        }
    }

    /// The rest of an array after its opening bracket.
    fn array(&mut self) -> Result<Value, Error> {
        let mut values = Vec::new();
        loop {
            self.skip_space();
            if self.take(']') {
                return Ok(Value::Array(values));
            }
            if self.depth == DEEPEST {
                return Err(self.error(TOO_MUCH));
            }
            self.depth += 1;
            values.push(self.value()?);
            self.depth -= 1;
            self.skip_space();
            if !self.take(',') && self.peek() != Some(']') {
                return Err(self.error(OPEN_ARRAY));
            }
        }
    }

    /// The rest of an inline table after its opening brace.
    fn inline_table(&mut self) -> Result<Value, Error> {
        let mut table = Table::new();
        self.skip_blanks();
        if self.take('}') {
            return Ok(Value::Table(table));
        }
        loop {
            let (key, value, _) = self.pair()?;
            insert(&mut table, &key, value).map_err(|reason| self.error(reason))?;
            self.skip_blanks();
            if self.take('}') {
                return Ok(Value::Table(table));
            }
            if !self.take(',') {
                return Err(self.error(OPEN_INLINE_TABLE));
            }
        }
    }

    /// A key, its value and the bytes of the value.
    fn pair(&mut self) -> Result<(Vec<String>, Value, Range<usize>), Error> {
        let key = self.key()?;
        if !self.take('=') {
            return Err(self.error(NO_EQUALS));
        }
        self.skip_blanks();
        let start = self.at;
        // Each part of the name is a table around the value.
        self.depth += key.len();
        let value = self.value()?;
        self.depth -= key.len();
        Ok((key, value, start..self.at))
    }

    /// A value, which begins with the next character.
    fn value(&mut self) -> Result<Value, Error> {
        if self.rest().starts_with("\"\"\"") || self.rest().starts_with("'''") {
            return Err(self.error(LONG_STRING));
        }
        if self.take('"') {
            return self.basic_string().map(Value::String);
        }
        if self.take('\'') {
            return self.literal_string().map(Value::String);
        }
        if self.take('[') {
            return self.array();
        }
        if self.take('{') {
            return self.inline_table();
        }
        let word =
            self.take_while(|character| is_bare(character) || matches!(character, '+' | '.' | ':'));
        match word {
            "" if matches!(
                self.peek(),
                None | Some('\r' | '\n' | '#' | ',' | ']' | '}')
            ) =>
            {
                Err(self.error(NO_VALUE))
            }
            "true" => Ok(Value::Boolean(true)),
            "false" => Ok(Value::Boolean(false)),
            _ => number(word).ok_or_else(|| self.error(NO_SUCH_VALUE)),
        }
    }
}

/// The decimal number that `word` is, if it is one: an optional sign, digits
/// without a zero before them, an optional fraction and an optional exponent,
/// with underscores between digits.
fn number(word: &str) -> Option<Value> {
    let unsigned = |text| str::strip_prefix(text, ['+', '-']).unwrap_or(text);
    let are_digits = |text: &str| {
        let is_group =
            |group: &str| !group.is_empty() && group.bytes().all(|byte| byte.is_ascii_digit());
        text.split('_').all(is_group)
    };
    let (mantissa, exponent) = match word.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, Some(exponent)),
        None => (word, None),
    };
    let (whole, fraction) = match unsigned(mantissa).split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (unsigned(mantissa), None),
    };
    let is_number = are_digits(whole)
        && (whole == "0" || !whole.starts_with('0'))
        && fraction.is_none_or(are_digits)
        && exponent.is_none_or(|exponent| are_digits(unsigned(exponent)));
    let word = word.replace('_', "");
    match (fraction, exponent) {
        _ if !is_number => None,
        (None, None) => word.parse().ok().map(Value::Integer),
        _ => {
            let number = word.parse().ok().filter(|number: &f64| number.is_finite());
            number.map(Value::Float)
        }
    }
}

/// Puts `value` at the dotted `key` of `table`, making the tables between;
/// a key given twice is an error.
fn insert(table: &mut Table, key: &[String], value: Value) -> Result<(), Reason> {
    let (last, path) = key.split_last().ok_or(NO_NAME)?;
    let target = descend(table, path)?;
    if target.iter().any(|(name, _)| name == last) {
        return Err(TWICE);
    }
    if target.len() == ENTRIES {
        return Err(TOO_MUCH);
    }
    target.push((last.clone(), value));
    Ok(())
}

/// The table at `path` below `table`, made where it is missing; through an
/// array of tables, its last table.
fn descend<'a>(table: &'a mut Table, path: &[String]) -> Result<&'a mut Table, Reason> {
    let Some((first, rest)) = path.split_first() else {
        return Ok(table);
    };
    let index = match table.iter().position(|(name, _)| name == first) {
        Some(index) => index,
        None if table.len() == ENTRIES => return Err(TOO_MUCH),
        None => {
            table.push((first.clone(), Value::Table(Table::new())));
            table.len() - 1
        }
    };
    let next = match &mut table[index].1 {
        Value::Table(inner) => inner,
        Value::Array(values) => match values.last_mut() {
            Some(Value::Table(inner)) => inner,
            _ => return Err(NO_TABLE),
        },
        _ => return Err(NO_TABLE),
    };
    descend(next, rest)
}

/// Opens the table `name` below `root`, with `is_array` as one more of an
/// array.
fn open(root: &mut Table, name: &[String], is_array: bool) -> Result<(), Reason> {
    let (last, path) = name.split_last().ok_or(NO_NAME)?;
    let parent = descend(root, path)?;
    let is_full = parent.len() == ENTRIES;
    let known = parent.iter_mut().find(|(key, _)| key == last);
    match (known.map(|(_, value)| value), is_array) {
        (Some(Value::Array(values)), true) => values.push(Value::Table(Table::new())),
        (Some(Value::Table(_)), false) => {}
        (Some(_), _) => return Err(NO_TABLE),
        (None, _) if is_full => return Err(TOO_MUCH),
        (None, true) => {
            parent.push((last.clone(), Value::Array(vec![Value::Table(Table::new())])));
        }
        (None, false) => parent.push((last.clone(), Value::Table(Table::new()))),
    }
    Ok(())
}

/// Reads `text` as TOML.
///
/// # Errors
///
/// The line and the reason where the text is not TOML of the part the
/// editor reads.
pub(crate) fn parse(text: &str) -> Result<Table, Error> {
    read(text).map(|(table, _)| table)
}

/// The text of a file with `bytes`, which TOML has in UTF-8.
///
/// # Errors
///
/// The first line that is not.
pub(crate) fn text_of(bytes: &[u8]) -> Result<&str, Error> {
    std::str::from_utf8(bytes).map_err(|error| Error {
        line: bytes[..error.valid_up_to()]
            .split(|byte| *byte == b'\n')
            .count(),
        reason: NOT_UTF_8,
    })
}

/// Reads `text` as TOML and tells where each key and each header of a table
/// stands, in their order.
///
/// # Errors
///
/// As [`parse`].
pub(crate) fn read(text: &str) -> Result<(Table, Vec<Entry>), Error> {
    let mut reader = Reader {
        text,
        at: 0,
        line: 1,
        depth: 0,
    };
    reader.take(BYTE_ORDER_MARK);
    let mut root = Table::new();
    let mut entries = Vec::new();
    // The dotted name of the table the next keys go into.
    let mut current: Vec<String> = Vec::new();
    loop {
        reader.skip_space();
        let (start, line) = (reader.at, reader.line);
        // A name is told of on its own line, however long its value is.
        let on_line = |reason| Error { line, reason };
        let (key, value) = if reader.take('[') {
            let is_array = reader.take('[');
            let name = reader.key()?;
            if !reader.take(']') || (is_array && !reader.take(']')) {
                return Err(reader.error(OPEN_HEADER));
            }
            open(&mut root, &name, is_array).map_err(on_line)?;
            current.clone_from(&name);
            (name, None)
        } else if reader.peek().is_some() {
            let (key, value, place) = reader.pair()?;
            let table = descend(&mut root, &current).map_err(on_line)?;
            insert(table, &key, value).map_err(on_line)?;
            (key, Some(place))
        } else {
            return Ok((root, entries));
        };
        reader.end_of_line()?;
        entries.push(Entry {
            key,
            line,
            start,
            value,
        });
    }
}

/// `text` with `value` for `name`, a key of no table, or without that key.
/// Everything else stays as a person wrote it: the comments, the order, the
/// line endings and a byte order mark. A new key goes below the comment that
/// shows it, `# name = …`, or else behind the keys that are there.
///
/// # Errors
///
/// As [`parse`].
pub(crate) fn change(text: &str, name: &str, value: Option<&Value>) -> Result<String, Error> {
    let (_, entries) = read(text)?;
    // Behind the first header every key belongs to a table.
    let header = entries.iter().position(Entry::is_header);
    let keys = &entries[..header.unwrap_or(entries.len())];
    let known = keys.iter().find(|entry| *entry.key == [name]);
    let known = known.and_then(|entry| Some((entry.start, entry.value.clone()?)));
    if let Some((start, place)) = known {
        return Ok(replaced(text, start, &place, value));
    }
    let Some(value) = value else {
        return Ok(text.to_owned());
    };
    let end = header.map_or(text.len(), |index| line_start(text, entries[index].start));
    let at = below_comment(&text[..end], name, keys).unwrap_or(end);
    Ok(with_lines(
        text,
        at,
        &format!("{name} = {}", by_hand(value)),
    ))
}

/// The same for the key `name` of the table `table`. It goes behind the others of
/// that, however the table is written; without one the table comes at the end.
///
/// # Errors
///
/// As [`parse`].
pub(crate) fn change_in(
    text: &str,
    table: &str,
    name: &str,
    value: Option<&Value>,
) -> Result<String, Error> {
    let (_, entries) = read(text)?;
    let mut header: &[String] = &[];
    // The last line of the table, with what stands before the names there.
    let mut last = None;
    for entry in &entries {
        let Some(place) = &entry.value else {
            header = &entry.key;
            if *header == [table] {
                last = Some((entry.start, String::new()));
            }
            continue;
        };
        // Its keys stand below its own name, or below none with that before them.
        let is_apart = !header.is_empty() && *header != [table];
        let mut path = header.iter().chain(&entry.key);
        if is_apart || path.next().is_none_or(|first| first != table) {
            continue;
        }
        let Some(own) = path.next() else {
            // All of it stands on one line, and it stays there.
            let own = parse(&format!("x = {}", &text[place.clone()]))?;
            let own = own.into_iter().next().map(|(_, value)| value);
            let mut own = match own {
                Some(Value::Table(own)) => own,
                _ => Table::new(),
            };
            if value.is_none() && get(&own, name).is_none() {
                return Ok(text.to_owned());
            }
            own.retain(|(known, _)| known != name);
            own.extend(value.map(|value| (name.to_owned(), value.clone())));
            return Ok(replaced(text, entry.start, place, Some(&Value::Table(own))));
        };
        if own == name && path.next().is_none() {
            return Ok(replaced(text, entry.start, place, value));
        }
        let before = if header.is_empty() {
            format!("{table}.")
        } else {
            String::new()
        };
        last = Some((place.end, before));
    }
    let Some(value) = value else {
        return Ok(text.to_owned());
    };
    let mut key = String::new();
    write_key(name, &mut key);
    let line = format!("{key} = {}", by_hand(value));
    Ok(match last {
        Some((at, before)) => {
            let rest = &text[at..];
            let end = rest.find('\n').map_or(text.len(), |end| at + end + 1);
            with_lines(text, end, &format!("{before}{line}"))
        }
        None => {
            let gap = if text.trim().is_empty() { "" } else { "\n" };
            with_lines(text, text.len(), &format!("{gap}[{table}]\n{line}"))
        }
    })
}

/// `value` as a person would write it: a path of Windows without a second
/// backslash for each.
fn by_hand(value: &Value) -> String {
    let mut written = String::new();
    match value {
        Value::String(text)
            if text.contains('\\') && !text.contains('\'') && !text.contains(char::is_control) =>
        {
            let _ = write!(written, "'{text}'");
        }
        value => write_inline(value, &mut written),
    }
    written
}

/// `text` with `value` in the place of the one at `place`, whose key begins at
/// `start`, or without both.
fn replaced(text: &str, start: usize, place: &Range<usize>, value: Option<&Value>) -> String {
    let (taken, written) = match value {
        Some(value) => (place.clone(), by_hand(value)),
        None => (whole_line(text, start..place.end), String::new()),
    };
    format!("{}{written}{}", &text[..taken.start], &text[taken.end..])
}

/// `text` with `lines` at the byte `at`, where a line begins or the text ends, and
/// with the line breaks that it has.
fn with_lines(text: &str, at: usize, lines: &str) -> String {
    let first = text.find('\n').unwrap_or_default();
    let line_break = if text[..first].ends_with('\r') {
        "\r\n"
    } else {
        "\n"
    };
    let (before, after) = text.split_at(at);
    let is_new_line = before.is_empty() || before.ends_with(['\n', BYTE_ORDER_MARK]);
    let gap = if is_new_line { "" } else { line_break };
    let lines = lines.replace('\n', line_break);
    format!("{before}{gap}{lines}{line_break}{after}")
}

/// Where the line begins that has only blanks before `at`.
fn line_start(text: &str, at: usize) -> usize {
    text[..at].trim_end_matches([' ', '\t']).len()
}

/// What goes from `text` with the key and the value at `place`: their line,
/// but not a comment behind them.
fn whole_line(text: &str, place: Range<usize>) -> Range<usize> {
    let rest = &text[place.end..];
    let line = rest.split_inclusive('\n').next().unwrap_or_default();
    match line.find('#') {
        Some(comment) => place.start..place.end + comment,
        None => line_start(text, place.start)..place.end + line.len(),
    }
}

/// Where the line below the last comment in `text` begins that shows how to
/// set `name`; a comment between the lines of a value does not count.
fn below_comment(text: &str, name: &str, keys: &[Entry]) -> Option<usize> {
    let shows = |line: &str| {
        let line = line.trim_start_matches([BYTE_ORDER_MARK, ' ', '\t']);
        let comment = line.strip_prefix('#').unwrap_or_default().trim_start();
        let rest = comment.strip_prefix(name).unwrap_or_default();
        rest.trim_start().starts_with('=')
    };
    let is_free = |at: usize| {
        !keys.iter().any(|entry| {
            let end = entry.value.as_ref().map_or(entry.start, |value| value.end);
            (entry.start..end).contains(&at)
        })
    };
    let mut end = 0;
    let mut below = None;
    for line in text.split_inclusive('\n') {
        let start = end;
        end += line.len();
        if shows(line) && is_free(start) {
            below = Some(end);
        }
    }
    below
}

/// `key` as TOML writes it: bare when it can be, quoted otherwise.
fn write_key(key: &str, out: &mut String) {
    if !key.is_empty() && key.chars().all(is_bare) {
        out.push_str(key);
    } else {
        write_string(key, out);
    }
}

/// `text` as a basic string.
fn write_string(text: &str, out: &mut String) {
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            control if control.is_control() => {
                let _ = write!(out, "\\u{:04X}", u32::from(control));
            }
            other => out.push(other),
        }
    }
    out.push('"');
}

/// `value` written on one line.
fn write_inline(value: &Value, out: &mut String) {
    match value {
        Value::String(text) => write_string(text, out),
        Value::Integer(number) => {
            let _ = write!(out, "{number}");
        }
        // With its fraction, also when that is zero.
        Value::Float(number) => {
            let _ = write!(out, "{number:?}");
        }
        Value::Boolean(value) => out.push_str(if *value { "true" } else { "false" }),
        Value::Array(values) => {
            out.push('[');
            for (index, value) in values.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                write_inline(value, out);
            }
            out.push(']');
        }
        Value::Table(table) => {
            out.push('{');
            for (index, (key, value)) in table.iter().enumerate() {
                out.push_str(if index > 0 { ", " } else { " " });
                write_key(key, out);
                out.push_str(" = ");
                write_inline(value, out);
            }
            out.push_str(if table.is_empty() { "}" } else { " }" });
        }
    }
}

/// Whether `value` is an array that holds tables only, written as `[[name]]`.
fn is_table_array(value: &Value) -> bool {
    matches!(value, Value::Array(values) if !values.is_empty() && values.iter().all(|value| matches!(value, Value::Table(_))))
}

/// Writes the keys of `table`, then its tables and arrays of tables under
/// the dotted name `path`.
fn write_table(table: &Table, path: &[String], out: &mut String) {
    for (key, value) in table {
        if matches!(value, Value::Table(_)) || is_table_array(value) {
            continue;
        }
        write_key(key, out);
        out.push_str(" = ");
        write_inline(value, out);
        out.push('\n');
    }
    for (key, value) in table {
        let mut name = path.to_vec();
        name.push(key.clone());
        let header = |out: &mut String, array: bool| {
            out.push('\n');
            out.push_str(if array { "[[" } else { "[" });
            for (index, part) in name.iter().enumerate() {
                if index > 0 {
                    out.push('.');
                }
                write_key(part, out);
            }
            out.push_str(if array { "]]\n" } else { "]\n" });
        };
        match value {
            Value::Table(inner) => {
                header(out, false);
                write_table(inner, &name, out);
            }
            Value::Array(values) if is_table_array(value) => {
                for value in values {
                    if let Value::Table(inner) = value {
                        header(out, true);
                        write_table(inner, &name, out);
                    }
                }
            }
            _ => {}
        }
    }
}

/// `table` written as TOML, after the comment `comment` when it is not
/// empty.
#[must_use]
pub(crate) fn write(table: &Table, comment: &str) -> String {
    let mut out = String::new();
    for line in comment.lines() {
        out.push_str("# ");
        out.push_str(line);
        out.push('\n');
    }
    write_table(table, &[], &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::{ENTRIES, TOO_MUCH, Table, Value};
    use super::{change, change_in, get, parse, read, text_of, write};
    use crate::testing::Random;
    use crate::ui::Language;

    fn string(text: &str) -> Value {
        Value::String(text.to_owned())
    }

    #[test]
    fn the_part_of_toml_the_editor_uses_reads_as_toml_says() {
        let text = "\u{FEFF}# a comment\nversion = 1 # after\nname = \"a \\\"b\\\" \\u00E4\\\\\"\nliteral = 'C:\\Users'\n\
                    list = [1, -2,\n  3_000, # a comment in the array\n]\n\"quoted key\" = true\ninline = { a = 1, b = 'x' }\n\
                    dotted.inner = false\n\n[[window]]\nfolder = \"one\"\n[[window.tab]]\npath = \"a\"\n[[window.tab]]\npath = \"b\"\n\
                    [[window]]\nfolder = \"two\"\n[table]\nkey = 'v'\n";
        let table = parse(text).expect("TOML");
        assert_eq!(get(&table, "version"), Some(&Value::Integer(1)));
        assert_eq!(get(&table, "name"), Some(&string("a \"b\" ä\\")));
        assert_eq!(get(&table, "literal"), Some(&string("C:\\Users")));
        assert_eq!(
            get(&table, "list"),
            Some(&Value::Array(vec![
                Value::Integer(1),
                Value::Integer(-2),
                Value::Integer(3000)
            ]))
        );
        assert_eq!(get(&table, "quoted key"), Some(&Value::Boolean(true)));
        let dotted = get(&table, "dotted")
            .and_then(Value::as_table)
            .expect("a table");
        assert_eq!(get(dotted, "inner"), Some(&Value::Boolean(false)));
        let windows = get(&table, "window")
            .and_then(Value::as_array)
            .expect("windows");
        assert_eq!(windows.len(), 2);
        let first = windows[0].as_table().expect("a table");
        assert_eq!(get(first, "folder"), Some(&string("one")));
        let tabs = get(first, "tab").and_then(Value::as_array).expect("tabs");
        assert_eq!(tabs.len(), 2);
        assert_eq!(
            tabs[1].as_table().and_then(|tab| get(tab, "path")),
            Some(&string("b"))
        );
        let second = windows[1].as_table().expect("a table");
        assert_eq!(get(second, "tab"), None);
        assert!(get(&table, "table").and_then(Value::as_table).is_some());
    }

    #[test]
    fn a_file_is_text_in_utf_8() {
        assert_eq!(text_of("a = 'ä'\n".as_bytes()), Ok("a = 'ä'\n"));
        let texts: [(&[u8], usize); 4] = [
            (b"\xE4", 1),
            (b"a = 1\r\nb = '\xE4'\n# \xE4\n", 2),
            (b"\n\n\xFF", 3),
            // It ends within a character.
            (b"a = 1\n# \xC3", 2),
        ];
        for (bytes, line) in texts {
            let error = text_of(bytes).expect_err("no UTF-8");
            assert_eq!(error.line, line);
            assert_eq!(error.reason(Language::English), "Invalid UTF-8.");
            let german = "Ungültiges UTF-8.";
            assert_eq!(error.reason(Language::German), german);
        }
    }

    #[test]
    fn what_is_written_reads_back_the_same() {
        let tab = |path: &str| {
            Value::Table(vec![
                ("path".to_owned(), string(path)),
                ("cursor".to_owned(), Value::Integer(7)),
            ])
        };
        let table: Table = vec![
            ("version".to_owned(), Value::Integer(1)),
            (
                "recent".to_owned(),
                Value::Array(vec![string("C:\\a \"b\""), string("tab\there\nnewline")]),
            ),
            (
                "window".to_owned(),
                Value::Array(vec![
                    Value::Table(vec![
                        ("folder".to_owned(), string("/srv/project")),
                        ("maximized".to_owned(), Value::Boolean(true)),
                        (
                            "tab".to_owned(),
                            Value::Array(vec![tab("a.rs"), tab("b.rs")]),
                        ),
                    ]),
                    Value::Table(vec![("folder".to_owned(), string("ü"))]),
                ]),
            ),
        ];
        let text = write(&table, "The session of Bracefly.");
        assert!(text.starts_with("# The session of Bracefly.\nversion = 1\n"));
        assert!(text.contains("\n[[window.tab]]\npath = \"a.rs\"\n"));
        assert_eq!(parse(&text).expect("TOML"), table);
    }

    #[test]
    fn numbers_read_as_toml_writes_them() {
        let read = |word: &str| {
            let table = parse(&format!("x = {word}\n")).ok()?;
            get(&table, "x").cloned()
        };
        for (word, number) in [
            ("0", 0),
            ("+7", 7),
            ("-0", 0),
            ("1_000", 1000),
            ("-12", -12),
        ] {
            assert_eq!(read(word), Some(Value::Integer(number)), "{word}");
        }
        for (word, number) in [
            ("1.5", 1.5),
            ("-0.25", -0.25),
            ("13.0", 13.0),
            ("0.000_1", 0.000_1),
            ("1_2.5", 12.5),
            ("5e3", 5000.0),
            ("+2E-2", 0.02),
            ("6.5e+0_1", 65.0),
        ] {
            assert_eq!(read(word), Some(Value::Float(number)), "{word}");
            let as_number = read(word).and_then(|value| value.as_number());
            assert_eq!(as_number, Some(number), "{word}");
        }
        assert_eq!(Value::Integer(-3).as_number(), Some(-3.0));
        assert_eq!(string("3").as_number(), None);
        for word in [
            "01",
            "1.",
            ".5",
            "1.e5",
            "1__0",
            "_1",
            "1_",
            "1._5",
            "1.5_",
            "1e",
            "e5",
            "1e5.5",
            "0x10",
            "inf",
            "nan",
            "1e999",
            "--1",
            "+",
            "-",
            "1-2",
            "2026-12-23",
            "07:30:00",
            "13px",
            "99999999999999999999",
        ] {
            assert_eq!(read(word), None, "{word}");
        }
        // A number that is written reads back the same, as the same kind.
        for number in [0.1, 13.0, 1.2, -4.75, 1e21, 5e-9] {
            let text = write(&vec![("x".to_owned(), Value::Float(number))], "");
            assert_eq!(read(&text[4..]), Some(Value::Float(number)), "{text}");
        }
    }

    #[test]
    fn what_the_editor_does_not_read_is_refused_with_its_line_and_the_reason() {
        for (text, line, reason) in [
            ("a = 1\na = 2\n", 2, "Duplicate key."),
            ("a = 1\n\"a\" = [\n1]\n", 2, "Duplicate key."),
            ("x = { a = 1, a = 2 }\n", 1, "Duplicate key."),
            ("x = \"open\n", 1, "Unterminated string."),
            ("x = 'open", 1, "Unterminated string."),
            ("x = \"a\\\"\n", 1, "Unterminated string."),
            ("x = 1 2\n", 1, "Unexpected content at the end of the line."),
            ("[a] b\n", 1, "Unexpected content at the end of the line."),
            (
                "x = 1\ry = 2\n",
                1,
                "Unexpected content at the end of the line.",
            ),
            (
                "[a]\nb = 1\n[a.b]\n",
                3,
                "This key already has a value and cannot be a table.",
            ),
            (
                "a = 1\na.b = 1\n",
                2,
                "This key already has a value and cannot be a table.",
            ),
            (
                "a = [1]\n[[a.b]]\n",
                2,
                "This key already has a value and cannot be a table.",
            ),
            (
                "[a]\n[[a]]\n",
                2,
                "This key already has a value and cannot be a table.",
            ),
            ("x = 0x10\n", 1, "Invalid value."),
            ("x = @\n", 1, "Invalid value."),
            ("\n\nx =\ny = 1\n", 3, "Missing value after the =."),
            ("x = # none\n", 1, "Missing value after the =."),
            ("x = [1,,2]\n", 1, "Missing value after the =."),
            (
                "x = \"\"\"long\"\"\"\n",
                1,
                "Multi-line strings are not supported.",
            ),
            (
                "x = '''long'''\n",
                1,
                "Multi-line strings are not supported.",
            ),
            // The line of the name, not the next one.
            ("font_size\ny = 1\n", 1, "Missing = after the key."),
            ("[a\n]\n", 1, "Missing ] in a table header."),
            ("[[a]\n", 1, "Missing ] in a table header."),
            ("[]\n", 1, "Key expected."),
            ("a. = 1\n", 1, "Key expected."),
            ("= 1\n", 1, "Key expected."),
            ("x = [1\n2]\n", 2, "Missing comma or ] in an array."),
            ("x = [1, 2", 1, "Missing comma or ] in an array."),
            (
                "x = { a = 1 b = 2 }\n",
                1,
                "Missing comma or } in an inline table.",
            ),
            ("x = \"C:\\Fonts\"\n", 1, "Invalid escape sequence."),
            ("x = \"\\u12\"\n", 1, "Invalid Unicode escape sequence."),
            ("x = \"\\u+123\"\n", 1, "Invalid Unicode escape sequence."),
            ("x = \"\\uD800\"\n", 1, "Invalid Unicode escape sequence."),
        ] {
            let error = parse(text).expect_err(text);
            assert_eq!(
                (error.line, &*error.reason(Language::English)),
                (line, reason),
                "{text}"
            );
        }
        let error = parse("x = \"open").expect_err("an open text");
        assert_eq!(
            error.reason(Language::SwissGerman),
            "Zeichenkette nicht abgeschlossen."
        );
        // Written behind a backslash, a character needs all its digits.
        let table = parse("x = \"\\u00e4\\U0001F600\\t\"").expect("TOML");
        assert_eq!(get(&table, "x"), Some(&string("ä\u{1F600}\t")));
    }

    /// A file of anybody could take all of the stack.
    #[test]
    fn what_lies_too_deep_or_is_too_much_is_refused() {
        let deep = |start: &str, middle: &str, end: &str, count: usize| {
            format!("a = {}{middle}{}\n", start.repeat(count), end.repeat(count))
        };
        let dotted = |count: usize| format!("{}a = 1\n", "a.".repeat(count));
        for (kind, few, many) in [
            ("arrays", deep("[", "1", "]", 60), deep("[", "", "]", 4000)),
            (
                "open arrays",
                deep("[", "1", "]", 60),
                deep("[", "", "", 100_000),
            ),
            (
                "tables",
                deep("{a = ", "1", "}", 60),
                deep("{a = ", "", "", 4000),
            ),
            ("names", dotted(60), dotted(30_000)),
            (
                "names in tables",
                deep("{a.a.a.a = ", "1", "}", 15),
                deep("{a.a.a.a = ", "1", "}", 20),
            ),
            (
                "headers",
                format!("[{}a]", "a.".repeat(60)),
                format!("[{}a]", "a.".repeat(4000)),
            ),
        ] {
            assert!(parse(&few).is_ok(), "{kind}: {:?}", parse(&few));
            let error = parse(&many).expect_err(kind);
            assert_eq!((error.line, error.reason), (1, TOO_MUCH), "{kind}");
        }
        // What lies beside each other is not deeper for that.
        let beside = format!("a = [{}]", "{b.c.d = 1}, ".repeat(100));
        assert!(parse(&beside).is_ok(), "{:?}", parse(&beside));
        let many =
            |count: usize| -> String { (0..count).map(|at| format!("a{at} = 1\n")).collect() };
        assert!(parse(&many(ENTRIES)).is_ok());
        let error = parse(&many(ENTRIES + 1)).expect_err("too many");
        assert_eq!((error.line, error.reason), (ENTRIES + 1, TOO_MUCH));
        for more in ["[more]", "[[more]]", "more.a = 1", "[more.a]"] {
            let text = many(ENTRIES) + more;
            assert!(
                parse(&text).is_err_and(|error| error.reason == TOO_MUCH),
                "{more}"
            );
        }
    }

    #[test]
    fn each_key_and_each_header_tells_its_line() {
        let text = "\u{FEFF}# one\na = 1\n\n  \"b c\".d = [\n  1,\n] # after\n[[e.f]]\ng = 2";
        let (_, entries) = read(text).expect("TOML");
        let entries: Vec<_> = entries
            .iter()
            .map(|entry| (entry.key.join("."), entry.line, entry.is_header()))
            .collect();
        let key = |name: &str, line| (name.to_owned(), line, false);
        assert_eq!(
            entries,
            [
                key("a", 2),
                key("b c.d", 4),
                ("e.f".to_owned(), 7, true),
                key("g", 8)
            ]
        );
    }

    #[test]
    fn a_change_leaves_everything_else_as_it_was_written() {
        let changed =
            |text: &str, value: Option<Value>| change(text, "size", value.as_ref()).expect("TOML");
        let number = |number| Some(Value::Integer(number));
        for (text, bigger, without) in [
            // Only the value changes, and a line goes as a whole.
            (
                "# mine\n  size=13# note\nx = 1\n",
                "# mine\n  size=14# note\nx = 1\n",
                "# mine\n  # note\nx = 1\n",
            ),
            (
                "a = 1\r\n\tsize = 13 \r\nx = 1\r\n",
                "a = 1\r\n\tsize = 14 \r\nx = 1\r\n",
                "a = 1\r\nx = 1\r\n",
            ),
            (
                "\u{FEFF}\"size\" = 1.5",
                "\u{FEFF}\"size\" = 14",
                "\u{FEFF}",
            ),
            ("size = [\n1, # one\n]\nx = 1", "size = 14\nx = 1", "x = 1"),
            // A new key stands below the comment that shows it.
            (
                "# The size.\n# size = 13\n\n# x = 1\n",
                "# The size.\n# size = 13\nsize = 14\n\n# x = 1\n",
                "# The size.\n# size = 13\n\n# x = 1\n",
            ),
            (
                "\u{FEFF}#size=13",
                "\u{FEFF}#size=13\nsize = 14\n",
                "\u{FEFF}#size=13",
            ),
            (
                "\u{FEFF}# size = 13\nx = 1\n",
                "\u{FEFF}# size = 13\nsize = 14\nx = 1\n",
                "\u{FEFF}# size = 13\nx = 1\n",
            ),
            // Below the last one, if there are several, also behind blanks.
            (
                "# size = 1\n \t# size = 2\nx = 1\n",
                "# size = 1\n \t# size = 2\nsize = 14\nx = 1\n",
                "# size = 1\n \t# size = 2\nx = 1\n",
            ),
            // Without one it comes last, in the line endings of the file.
            ("", "size = 14\n", ""),
            ("\u{FEFF}", "\u{FEFF}size = 14\n", "\u{FEFF}"),
            ("x = 1", "x = 1\nsize = 14\n", "x = 1"),
            ("x = 1\r\n", "x = 1\r\nsize = 14\r\n", "x = 1\r\n"),
            (
                "# sizes = 1\n# the size = 2\nx = 1\n",
                "# sizes = 1\n# the size = 2\nx = 1\nsize = 14\n",
                "# sizes = 1\n# the size = 2\nx = 1\n",
            ),
            // The same name behind a dot belongs to something else.
            (
                "x.size = 1\nsize = 2\n",
                "x.size = 1\nsize = 14\n",
                "x.size = 1\n",
            ),
            // It never belongs to a table, and never stands inside a value.
            (
                "x = 1\n  [size]\nsize = 2\n# size = 3\n",
                "x = 1\nsize = 14\n  [size]\nsize = 2\n# size = 3\n",
                "x = 1\n  [size]\nsize = 2\n# size = 3\n",
            ),
            (
                "x = [\n# size = 1\n2]\n",
                "x = [\n# size = 1\n2]\nsize = 14\n",
                "x = [\n# size = 1\n2]\n",
            ),
        ] {
            // The table of the last case but one takes the name itself.
            if !text.contains("[size]") {
                let table = parse(bigger).expect("TOML");
                assert_eq!(get(&table, "size"), Some(&Value::Integer(14)), "{text:?}");
            }
            assert_eq!(changed(text, number(14)), bigger, "{text:?}");
            assert_eq!(changed(text, None), without, "{text:?}");
        }
        assert_eq!(
            changed("", Some(string("a \"b\""))),
            "size = \"a \\\"b\\\"\"\n"
        );
        // What is no TOML stays as it is.
        assert!(change("size = 1\nx =\n", "size", None).is_err());
    }

    #[test]
    fn any_change_reads_back_and_keeps_the_rest() {
        let mut random = Random(0x8_6EE7);
        let lines = [
            "",
            "# a comment",
            "# b = 1",
            "  #b=2 # twice",
            "a = 1",
            " \"b\" = 2.5 # with a comment",
            "b = [ 1,\n # b = 3\n 2 ]",
            "c.d = '#'",
            "e = { b = 1 }",
        ];
        for _ in 0..4000 {
            let line_break = ["\n", "\r\n"][random.below(2)];
            let mut text = ["", "\u{FEFF}"][random.below(2)].to_owned();
            for _ in 0..random.below(7) {
                let line = lines[random.below(lines.len())];
                text.push_str(&line.replace('\n', line_break));
                text.push_str(line_break);
            }
            if random.below(4) == 0 {
                text.push_str("[t]");
                text.push_str(line_break);
                text.push_str("b = 7");
            }
            let Ok(mut table) = parse(&text) else {
                continue;
            };
            let value = [None, Some(Value::Integer(9)), Some(string("#"))][random.below(3)].clone();
            let changed = change(&text, "b", value.as_ref()).expect("TOML");
            let mut found = parse(&changed).expect("TOML");
            assert_eq!(get(&found, "b"), value.as_ref(), "{text:?}");
            table.retain(|(name, _)| name != "b");
            found.retain(|(name, _)| name != "b");
            assert_eq!(found, table, "{text:?}");
            // Every comment outside the old value is still there.
            for line in ["# a comment", "# with a comment", "#b=2 # twice"] {
                assert_eq!(
                    changed.matches(line).count(),
                    text.matches(line).count(),
                    "{text:?}"
                );
            }
            let bare = changed.replace("\r\n", "").contains('\n');
            let is_alike = bare == (line_break == "\n") || !text.contains('\n');
            assert!(is_alike || !changed.contains('\n'), "{text:?} {changed:?}");
        }
    }

    #[test]
    fn a_value_in_a_table_changes_where_the_table_stands() {
        let changed = |text: &str, value: Option<Value>| {
            change_in(text, "programs", "java", value.as_ref()).expect("TOML")
        };
        let java = || Some(string("/jdk/java"));
        for (text, with, without) in [
            // The table comes at the end, where there is none.
            ("", "[programs]\njava = \"/jdk/java\"\n", ""),
            (
                "size = 1\r\n",
                "size = 1\r\n\r\n[programs]\r\njava = \"/jdk/java\"\r\n",
                "size = 1\r\n",
            ),
            (
                "size = 1",
                "size = 1\n\n[programs]\njava = \"/jdk/java\"\n",
                "size = 1",
            ),
            // One that is there gets the line behind its last one.
            (
                "[programs]\ngo = \"g\" # mine\n\n[x]\njava = 1\n",
                "[programs]\ngo = \"g\" # mine\njava = \"/jdk/java\"\n\n[x]\njava = 1\n",
                "[programs]\ngo = \"g\" # mine\n\n[x]\njava = 1\n",
            ),
            (
                "[programs]\n# nothing yet\n[x]\n",
                "[programs]\njava = \"/jdk/java\"\n# nothing yet\n[x]\n",
                "[programs]\n# nothing yet\n[x]\n",
            ),
            (
                "[x]\njava = 1\n[programs]",
                "[x]\njava = 1\n[programs]\njava = \"/jdk/java\"\n",
                "[x]\njava = 1\n[programs]",
            ),
            // The value changes in its place, and the line goes as a whole.
            (
                "[programs]\n  java = 'old' # mine\ngo = 'g'\n",
                "[programs]\n  java = \"/jdk/java\" # mine\ngo = 'g'\n",
                "[programs]\n  # mine\ngo = 'g'\n",
            ),
            (
                "[programs]\njava = 'old'\ngo = 'g'\n",
                "[programs]\njava = \"/jdk/java\"\ngo = 'g'\n",
                "[programs]\ngo = 'g'\n",
            ),
            // With dots the table has no line of its own.
            (
                "programs.go = 'g'\nx = 1\n",
                "programs.go = 'g'\nprograms.java = \"/jdk/java\"\nx = 1\n",
                "programs.go = 'g'\nx = 1\n",
            ),
            (
                "programs.\"java\" = 'old'\n",
                "programs.\"java\" = \"/jdk/java\"\n",
                "",
            ),
            // And on one line it stays there.
            (
                "a = 1\nprograms = { go = 'g', java = 'old' } # mine\n",
                "a = 1\nprograms = { go = \"g\", java = \"/jdk/java\" } # mine\n",
                "a = 1\nprograms = { go = \"g\" } # mine\n",
            ),
        ] {
            assert_eq!(changed(text, java()), with, "{text:?}");
            assert_eq!(changed(text, None), without, "{text:?}");
            let table = parse(with).expect("TOML");
            let own = get(&table, "programs").and_then(Value::as_table);
            let own = own.and_then(|own| get(own, "java"));
            assert_eq!(own, java().as_ref(), "{text:?}");
        }
        // What has nothing of that name stays as it was written.
        for text in ["programs = { go = 'g' }\n", "programs = 7\n"] {
            assert_eq!(changed(text, None), text);
        }
        // A name that no bare key can have.
        let text = change_in("", "programs", "a b", java().as_ref()).expect("TOML");
        assert_eq!(text, "[programs]\n\"a b\" = \"/jdk/java\"\n");
        assert!(change_in("x =\n", "programs", "java", None).is_err());
    }

    #[test]
    fn a_path_of_windows_is_written_as_one_reads_it() {
        let written = |text: &str| {
            let text = change("", "x", Some(&string(text))).expect("TOML");
            let table = parse(&text).expect("TOML");
            (text, get(&table, "x").cloned())
        };
        let path = r"C:\Program Files\Java\bin\java.exe";
        assert_eq!(
            written(path),
            (format!("x = '{path}'\n"), Some(string(path)))
        );
        for text in ["C:\\it's\\x", "a\\b\nc", "plain"] {
            let (line, read) = written(text);
            assert!(line.starts_with("x = \""), "{line}");
            assert_eq!(read, Some(string(text)));
        }
    }

    #[test]
    fn any_change_in_a_table_reads_back_and_keeps_the_rest() {
        let mut random = Random(0x9_1C3A);
        let before = [
            "",
            "# a comment\n",
            "a = 1 # one\n",
            "p.b = 2\n",
            "p = { b = 3, c = 4 } # in\n",
        ];
        let after = [
            "",
            "\n[p]\n",
            "[p] # its\n",
            "[q]\nb = 1\n",
            "[p.x]\ny = 1\n",
        ];
        let inside = ["", "b = 5 # five\n", "c = 6\n", "# nothing\n"];
        for _ in 0..4000 {
            let mut text = String::new();
            for _ in 0..random.below(3) {
                text.push_str(before[random.below(before.len())]);
            }
            for _ in 0..random.below(3) {
                text.push_str(after[random.below(after.len())]);
                text.push_str(inside[random.below(inside.len())]);
            }
            if random.below(3) == 0 {
                text = text.replace('\n', "\r\n");
            }
            let Ok(mut table) = parse(&text) else {
                continue;
            };
            let value = [None, Some(string("new"))][random.below(2)].clone();
            let changed = change_in(&text, "p", "b", value.as_ref()).expect("TOML");
            let mut found = parse(&changed).unwrap_or_else(|_| panic!("{text:?} {changed:?}"));
            let own = |table: &Table| {
                let own = get(table, "p").and_then(Value::as_table);
                own.cloned().unwrap_or_default()
            };
            assert_eq!(get(&own(&found), "b"), value.as_ref(), "{text:?}");
            let others = |table: &Table| -> Table {
                let mut own = own(table);
                own.retain(|(name, _)| name != "b");
                own
            };
            assert_eq!(others(&found), others(&table), "{text:?}");
            table.retain(|(name, _)| name != "p");
            found.retain(|(name, _)| name != "p");
            assert_eq!(found, table, "{text:?}");
            for comment in [
                "# a comment",
                "# one",
                "# in",
                "# its",
                "# nothing",
                "# five",
            ] {
                let count = |text: &str| text.matches(comment).count();
                assert_eq!(count(&changed), count(&text), "{text:?} {changed:?}");
            }
        }
    }
}
