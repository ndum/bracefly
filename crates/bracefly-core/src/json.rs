//! JSON, as far as the talk with a debugger and with a server needs it: a value read
//! from a text and written as one.

use std::fmt::{self, Write as _};

/// How deep lists and objects may lie in each other, so that no text can use up
/// the stack.
const DEEPEST: usize = 128;

/// A value.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Json {
    /// Nothing, also in the place of what an object does not have.
    #[default]
    Null,
    Bool(bool),
    Integer(i64),
    Float(f64),
    Text(String),
    List(Vec<Self>),
    /// The names and their values, in the order they were written.
    Object(Vec<(String, Self)>),
}

/// What an object says of a name that it does not have.
static NOTHING: Json = Json::Null;

impl Json {
    /// An object with `fields`.
    pub(crate) fn object<const N: usize>(fields: [(&str, Self); N]) -> Self {
        let fields = fields.into_iter();
        Self::Object(
            fields
                .map(|(name, value)| (name.to_owned(), value))
                .collect(),
        )
    }

    /// Reads `text`, which holds one value; `None` when it does not.
    pub(crate) fn read(text: &str) -> Option<Self> {
        let mut reader = Reader { rest: text };
        let value = reader.value(DEEPEST)?;
        reader.skip_blanks();
        reader.rest.is_empty().then_some(value)
    }

    /// What the object says of `name`; nothing without it.
    pub(crate) fn get(&self, name: &str) -> &Self {
        let Self::Object(fields) = self else {
            return &NOTHING;
        };
        let mut fields = fields.iter();
        let found = fields.find(|(known, _)| known == name);
        found.map_or(&NOTHING, |(_, value)| value)
    }

    /// Gives the object `value` for `name`, in the place of the one it had.
    pub(crate) fn set(&mut self, name: &str, value: Self) {
        let Self::Object(fields) = self else {
            return;
        };
        match fields.iter_mut().find(|(known, _)| known == name) {
            Some((_, old)) => *old = value,
            None => fields.push((name.to_owned(), value)),
        }
    }

    pub(crate) fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    /// The whole number, also when it is written with a point.
    pub(crate) fn as_integer(&self) -> Option<i64> {
        match self {
            Self::Integer(number) => Some(*number),
            #[expect(
                clippy::cast_possible_truncation,
                reason = "a whole number of a few digits"
            )]
            Self::Float(number) if number.fract() == 0.0 && number.abs() < 1e15 => {
                Some(*number as i64)
            }
            _ => None,
        }
    }

    pub(crate) const fn is_true(&self) -> bool {
        matches!(self, Self::Bool(true))
    }

    /// The items of a list; none of anything else.
    pub(crate) fn items(&self) -> &[Self] {
        match self {
            Self::List(items) => items,
            _ => &[],
        }
    }

    /// The names and values of an object; none of anything else.
    pub(crate) fn fields(&self) -> &[(String, Self)] {
        match self {
            Self::Object(fields) => fields,
            _ => &[],
        }
    }
}

impl From<&str> for Json {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<String> for Json {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<bool> for Json {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<i64> for Json {
    fn from(number: i64) -> Self {
        Self::Integer(number)
    }
}

impl From<usize> for Json {
    fn from(number: usize) -> Self {
        Self::Integer(i64::try_from(number).unwrap_or(i64::MAX))
    }
}

impl<T: Into<Self>> From<Vec<T>> for Json {
    fn from(items: Vec<T>) -> Self {
        Self::List(items.into_iter().map(Into::into).collect())
    }
}

/// Writes the value without blanks.
impl fmt::Display for Json {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => formatter.write_str("null"),
            Self::Bool(value) => write!(formatter, "{value}"),
            Self::Integer(number) => write!(formatter, "{number}"),
            Self::Float(number) if number.is_finite() => write!(formatter, "{number}"),
            Self::Float(_) => formatter.write_str("null"),
            Self::Text(text) => write_text(text, formatter),
            Self::List(items) => {
                formatter.write_char('[')?;
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        formatter.write_char(',')?;
                    }
                    item.fmt(formatter)?;
                }
                formatter.write_char(']')
            }
            Self::Object(fields) => {
                formatter.write_char('{')?;
                for (index, (name, value)) in fields.iter().enumerate() {
                    if index > 0 {
                        formatter.write_char(',')?;
                    }
                    write_text(name, formatter)?;
                    formatter.write_char(':')?;
                    value.fmt(formatter)?;
                }
                formatter.write_char('}')
            }
        }
    }
}

fn write_text(text: &str, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    formatter.write_char('"')?;
    for character in text.chars() {
        match character {
            '"' => formatter.write_str("\\\"")?,
            '\\' => formatter.write_str("\\\\")?,
            '\n' => formatter.write_str("\\n")?,
            '\r' => formatter.write_str("\\r")?,
            '\t' => formatter.write_str("\\t")?,
            control if u32::from(control) < 0x20 => {
                write!(formatter, "\\u{:04x}", u32::from(control))?;
            }
            other => formatter.write_char(other)?,
        }
    }
    formatter.write_char('"')
}

/// A text of which a part has been read.
struct Reader<'a> {
    rest: &'a str,
}

impl Reader<'_> {
    fn skip_blanks(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\t', '\r', '\n']);
    }

    /// Whether `sign` comes next, which is passed then.
    fn takes(&mut self, sign: &str) -> bool {
        let rest = self.rest.strip_prefix(sign);
        self.rest = rest.unwrap_or(self.rest);
        rest.is_some()
    }

    /// The next value, in which others may lie `depth` deep.
    fn value(&mut self, depth: usize) -> Option<Json> {
        self.skip_blanks();
        match self.rest.as_bytes().first()? {
            b'"' => self.text().map(Json::Text),
            b'[' | b'{' if depth == 0 => None,
            b'[' => {
                self.rest = &self.rest[1..];
                let mut items = Vec::new();
                self.separated("]", |reader| {
                    items.push(reader.value(depth - 1)?);
                    Some(())
                })?;
                Some(Json::List(items))
            }
            b'{' => {
                self.rest = &self.rest[1..];
                let mut fields = Vec::new();
                self.separated("}", |reader| {
                    let name = reader.text()?;
                    reader.skip_blanks();
                    if !reader.takes(":") {
                        return None;
                    }
                    fields.push((name, reader.value(depth - 1)?));
                    Some(())
                })?;
                Some(Json::Object(fields))
            }
            b't' => self.takes("true").then_some(Json::Bool(true)),
            b'f' => self.takes("false").then_some(Json::Bool(false)),
            b'n' => self.takes("null").then_some(Json::Null),
            _ => self.number(),
        }
    }

    /// What `item` reads, again and again with commas between, up to `end`.
    fn separated(
        &mut self,
        end: &str,
        mut item: impl FnMut(&mut Self) -> Option<()>,
    ) -> Option<()> {
        self.skip_blanks();
        if self.takes(end) {
            return Some(());
        }
        loop {
            self.skip_blanks();
            item(self)?;
            self.skip_blanks();
            if self.takes(end) {
                return Some(());
            }
            if !self.takes(",") {
                return None;
            }
        }
    }

    fn number(&mut self) -> Option<Json> {
        let is_part = |sign: char| sign.is_ascii_digit() || "+-.eE".contains(sign);
        let length = self.rest.find(|sign| !is_part(sign));
        let (number, rest) = self.rest.split_at(length.unwrap_or(self.rest.len()));
        self.rest = rest;
        // What Rust reads as a number and JSON does not: a sign in front, and a
        // point at an end.
        let is_whole = |sign: char| sign.is_ascii_digit();
        if number.starts_with(['+', '.']) || !number.ends_with(is_whole) {
            return None;
        }
        if let Ok(number) = number.parse() {
            return Some(Json::Integer(number));
        }
        number.parse().ok().map(Json::Float)
    }

    /// The next text, which begins with a quotation mark.
    fn text(&mut self) -> Option<String> {
        if !self.takes("\"") {
            return None;
        }
        let mut text = String::new();
        loop {
            let plain = self.rest.find(['"', '\\'])?;
            text.push_str(&self.rest[..plain]);
            self.rest = &self.rest[plain..];
            if self.takes("\"") {
                return Some(text);
            }
            let mut signs = self.rest[1..].chars();
            let sign = signs.next()?;
            self.rest = signs.as_str();
            text.push(match sign {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'b' => '\u{8}',
                'f' => '\u{C}',
                'u' => self.escaped()?,
                '"' | '\\' | '/' => sign,
                _ => return None,
            });
        }
    }

    /// The character behind `\u`, which is written as one or two units of
    /// UTF-16; the sign for something unknown for a half of a pair.
    fn escaped(&mut self) -> Option<char> {
        let first = self.unit()?;
        let mut units = vec![first];
        if (0xD800..0xDC00).contains(&first) && self.rest.starts_with("\\u") {
            let before = self.rest;
            self.rest = &self.rest[2..];
            let second = self.unit()?;
            if (0xDC00..0xE000).contains(&second) {
                units.push(second);
            } else {
                self.rest = before;
            }
        }
        char::decode_utf16(units)
            .next()
            .map(|character| character.unwrap_or(char::REPLACEMENT_CHARACTER))
    }

    fn unit(&mut self) -> Option<u16> {
        let digits = self.rest.get(..4)?;
        let is_number = digits.bytes().all(|digit| digit.is_ascii_hexdigit());
        let unit = u16::from_str_radix(digits, 16).ok();
        self.rest = &self.rest[4..];
        unit.filter(|_| is_number)
    }
}

#[cfg(test)]
mod tests {
    use super::{DEEPEST, Json};

    #[test]
    fn a_value_comes_back_as_it_was() {
        let text =
            r#"{"a":1,"b":[true,false,null,-2.5],"c":{"d":"x\"\\\n\u0001ä😀"},"e":[],"f":{}}"#;
        let value = Json::read(text).expect("JSON");
        assert_eq!(value.to_string(), text);
        assert_eq!(value.get("a").as_integer(), Some(1));
        assert!(value.get("b").items()[0].is_true());
        assert_eq!(
            value.get("c").get("d").as_text(),
            Some("x\"\\\n\u{1}\u{E4}\u{1F600}")
        );
        assert_eq!(value.get("none").get("neither"), &Json::Null);
        assert_eq!(value.get("c").fields().len(), 1);
        assert!(value.items().is_empty() && value.get("b").fields().is_empty());
    }

    #[test]
    fn blanks_escapes_and_numbers_are_read_as_they_are_written() {
        for (text, value) in [
            (
                " [ 1 , 2.0 ,\r\n\t3e2 ] ",
                vec![Json::Integer(1), Json::Float(2.0), Json::Float(300.0)].into(),
            ),
            (
                r#""\u00e4\uD83D\uDE00\/\b\f\r\t""#,
                Json::from("\u{E4}\u{1F600}/\u{8}\u{C}\r\t"),
            ),
            // Half of a pair, alone and before something else.
            (r#""\ud83d""#, Json::from("\u{FFFD}")),
            (r#""\ud83dx\ud83d\u0041""#, Json::from("\u{FFFD}x\u{FFFD}A")),
            ("9223372036854775807", Json::Integer(i64::MAX)),
            (
                "92233720368547758070",
                Json::Float(9.223_372_036_854_776e19),
            ),
            ("-0", Json::Integer(0)),
        ] {
            assert_eq!(Json::read(text), Some(value), "{text}");
        }
        assert_eq!(Json::Float(300.0).as_integer(), Some(300));
        assert_eq!(Json::Float(2.5).as_integer(), None);
        assert_eq!(Json::Float(f64::NAN).to_string(), "null");
    }

    #[test]
    fn what_is_no_json_is_none() {
        for text in [
            "",
            "{",
            "[1,]",
            "[1 2]",
            "{\"a\"}",
            "{\"a\":}",
            "{a:1}",
            "\"x",
            "\"\\x\"",
            "\"\\u12\"",
            "\"\\u+123\"",
            "tru",
            "+1",
            "1.",
            ".5",
            "--1",
            "1 2",
            "nullx",
        ] {
            assert_eq!(Json::read(text), None, "{text}");
        }
        // No text is too deep for the stack.
        let deep = |depth: usize| "[".repeat(depth) + &"]".repeat(depth);
        assert!(Json::read(&deep(DEEPEST)).is_some());
        assert!(Json::read(&deep(DEEPEST + 1)).is_none());
        assert!(Json::read(&"[".repeat(1_000_000)).is_none());
    }

    #[test]
    fn an_object_takes_another_value_for_a_name() {
        let mut value = Json::object([("a", 1_usize.into()), ("b", true.into())]);
        value.set("a", "x".into());
        value.set("c", Json::from(vec!["y"]));
        assert_eq!(value.to_string(), r#"{"a":"x","b":true,"c":["y"]}"#);
        let mut list = Json::List(Vec::new());
        list.set("a", Json::Null);
        assert_eq!(list, Json::List(Vec::new()));
    }

    #[test]
    fn a_damaged_text_ends_soon() {
        let sample =
            r#"{"a": [1, -2.5e3, true, null, "b\u00e9\n\ud83d\ude00"], "c": {"d": {}, "": []}}"#;
        crate::testing::outlives(&[sample, "[[[1, 2], [3]], \"x\"]"], 0x15_0A, |text| {
            let text = String::from_utf8_lossy(text);
            if let Some(read) = Json::read(&text) {
                let told = read.to_string();
                let again = Json::read(&told).map(|own| own.to_string());
                assert_eq!(again, Some(told));
            }
        });
    }
}
