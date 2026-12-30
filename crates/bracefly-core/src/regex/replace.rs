//! The replacement text of a regular expression: `$1` for a group, `${name}`
//! for a named one, `$0` for the whole match, `\n` and `\t`, and `\u` and `\l`
//! for the case of the next character, `\U` and `\L` for that of all that
//! follow up to `\E`. A backslash before a character that is no letter or digit
//! gives that character, so `\$` and `\\` write the two characters with a
//! meaning.
//!
//! A replacement is read once and then written for every match. What the
//! groups hold is copied as the text has it; a line break written in the
//! replacement gets the line ending of the text. Preserve Case gives the
//! result the case of the match.

use std::fmt;
use std::ops::Range;

use super::{Cache, Captures, Haystack, Regex};
use crate::ui::Language;

/// A replacement text, read once for all matches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replacement {
    parts: Vec<Part>,
    /// Whether the result takes the case of the match.
    preserves_case: bool,
}

/// A part of a replacement.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Part {
    /// Text as it goes into the place of the match.
    Text(String),
    /// What the group with this number holds, nothing when it took no part
    /// in the match.
    Group(usize),
    /// The case of the next character.
    Next(Case),
    /// The case of all that follows; `None` ends it.
    Run(Option<Case>),
}

/// Upper or lower case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    Upper,
    Lower,
}

/// Why a replacement is not valid, and the byte offset in it where the
/// trouble starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplacementError {
    /// What is wrong.
    pub kind: ReplacementErrorKind,
    /// Where it is, as a byte offset in the replacement.
    pub at: usize,
}

/// What is wrong with a replacement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplacementErrorKind {
    /// A backslash at the end.
    EscapeAtEnd,
    /// A backslash before a letter or digit without a meaning.
    UnknownEscape,
    /// A `$` that no group follows.
    LoneDollar,
    /// A `${` without its `}`.
    UnclosedName,
    /// The number of a group that the pattern does not have.
    NoGroup(usize),
    /// The name of a group that the pattern does not have.
    NoName,
}

impl Replacement {
    /// `text` as written, for a search without regular expressions; its
    /// line feeds become `ending`.
    #[must_use]
    pub fn literal(text: &str, ending: &str) -> Self {
        Self {
            parts: vec![Part::Text(text.replace('\n', ending))],
            preserves_case: false,
        }
    }

    /// Reads the replacement `text` for the matches of `regex`; the line
    /// breaks it writes become `ending`.
    ///
    /// # Errors
    ///
    /// What is wrong with the text, and where.
    pub fn parse(text: &str, regex: &Regex, ending: &str) -> Result<Self, ReplacementError> {
        let mut parts = Vec::new();
        let mut plain = String::new();
        let mut characters = text.char_indices().peekable();
        while let Some((at, character)) = characters.next() {
            let error = |kind| ReplacementError { kind, at };
            let part = match character {
                '\n' => {
                    plain.push_str(ending);
                    continue;
                }
                '\\' => match characters.next().map(|(_, escaped)| escaped) {
                    None => return Err(error(ReplacementErrorKind::EscapeAtEnd)),
                    // Written, or typed as a line break behind the backslash.
                    Some('n' | '\n') => {
                        plain.push_str(ending);
                        continue;
                    }
                    Some('t') => {
                        plain.push('\t');
                        continue;
                    }
                    Some('u') => Part::Next(Case::Upper),
                    Some('l') => Part::Next(Case::Lower),
                    Some('U') => Part::Run(Some(Case::Upper)),
                    Some('L') => Part::Run(Some(Case::Lower)),
                    Some('E') => Part::Run(None),
                    Some(escaped) if escaped.is_alphanumeric() => {
                        return Err(error(ReplacementErrorKind::UnknownEscape));
                    }
                    Some(escaped) => {
                        plain.push(escaped);
                        continue;
                    }
                },
                '$' => match characters.next().map(|(_, next)| next) {
                    Some('{') => {
                        let start = at + 2;
                        let length = text[start..]
                            .find('}')
                            .ok_or(error(ReplacementErrorKind::UnclosedName))?;
                        while characters.next().is_some_and(|(_, next)| next != '}') {}
                        Part::Group(
                            group_named(&text[start..start + length], regex).map_err(error)?,
                        )
                    }
                    Some(digit) if digit.is_ascii_digit() => {
                        let mut group = digit.to_digit(10).unwrap_or(0) as usize;
                        // More digits belong to the number while the pattern
                        // has such a group, as in Java.
                        while let Some(more) = characters
                            .peek()
                            .and_then(|(_, next)| next.to_digit(10))
                            .map(|digit| group * 10 + digit as usize)
                            .filter(|&number| number < regex.group_count())
                        {
                            group = more;
                            characters.next();
                        }
                        if group >= regex.group_count() {
                            return Err(error(ReplacementErrorKind::NoGroup(group)));
                        }
                        Part::Group(group)
                    }
                    _ => return Err(error(ReplacementErrorKind::LoneDollar)),
                },
                _ => {
                    plain.push(character);
                    continue;
                }
            };
            if !plain.is_empty() {
                parts.push(Part::Text(std::mem::take(&mut plain)));
            }
            parts.push(part);
        }
        if !plain.is_empty() {
            parts.push(Part::Text(plain));
        }
        Ok(Self {
            parts,
            preserves_case: false,
        })
    }

    /// The replacement with Preserve Case on or off.
    #[must_use]
    pub fn preserving_case(self, preserves_case: bool) -> Self {
        Self {
            preserves_case,
            ..self
        }
    }

    /// Whether the replacement needs the groups of a match.
    fn has_groups(&self) -> bool {
        self.parts
            .iter()
            .any(|part| matches!(part, Part::Group(group) if *group > 0))
    }

    /// Writes what takes the place of `found`, a match of `regex` in
    /// `text`, to `out`.
    pub fn write(
        &self,
        regex: &Regex,
        cache: &mut Cache,
        text: &Haystack<'_>,
        found: &Range<usize>,
        out: &mut String,
    ) {
        let groups = if self.has_groups() {
            regex.captures_of(cache, text, found.clone())
        } else {
            Captures::whole(found)
        };
        if self.preserves_case {
            let mut new = String::new();
            self.write_parts(text, &groups, &mut new);
            let old: String = text.pieces(found.clone()).collect();
            out.push_str(&with_case_of(&old, &new));
        } else {
            self.write_parts(text, &groups, out);
        }
    }

    /// Writes the parts for the match with `groups` in `text` to `out`.
    fn write_parts(&self, text: &Haystack<'_>, groups: &Captures, out: &mut String) {
        let mut writer = Writer {
            out,
            next: None,
            run: None,
        };
        for part in &self.parts {
            match part {
                Part::Text(plain) => writer.push(plain),
                Part::Group(group) => {
                    if let Some(range) = groups.get(*group) {
                        for piece in text.pieces(range) {
                            writer.push(piece);
                        }
                    }
                }
                Part::Next(case) => writer.next = Some(*case),
                Part::Run(case) => {
                    writer.run = *case;
                    if case.is_none() {
                        writer.next = None;
                    }
                }
            }
        }
    }
}

/// The group that `name`, between the braces of `${...}`, stands for: a
/// named one, or one by its number, which a digit may follow this way.
fn group_named(name: &str, regex: &Regex) -> Result<usize, ReplacementErrorKind> {
    if !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit()) {
        let group = name.parse().unwrap_or(usize::MAX);
        return if group < regex.group_count() {
            Ok(group)
        } else {
            Err(ReplacementErrorKind::NoGroup(group))
        };
    }
    regex.group_index(name).ok_or(ReplacementErrorKind::NoName)
}

/// Writes text with the case that the replacement asks for.
struct Writer<'a> {
    out: &'a mut String,
    /// The case of the next character, which goes before that of the run.
    next: Option<Case>,
    /// The case of all characters until it ends.
    run: Option<Case>,
}

impl Writer<'_> {
    fn push(&mut self, text: &str) {
        if self.next.is_none() && self.run.is_none() {
            self.out.push_str(text);
            return;
        }
        for character in text.chars() {
            match self.next.take().or(self.run) {
                Some(Case::Upper) => self.out.extend(character.to_uppercase()),
                Some(Case::Lower) => self.out.extend(character.to_lowercase()),
                None => self.out.push(character),
            }
        }
    }
}

/// `text`, the replacement of `found`, in the case of `found`: Preserve
/// Case, word by word as IntelliJ does it. A word is a run of letters and
/// digits, and the words of `text` beyond those of `found` follow its last
/// one. A word in capitals makes capitals; otherwise the first letter takes
/// the case of the found word's first letter, and the rest stays, except
/// that a rest in capitals becomes small.
fn with_case_of(found: &str, text: &str) -> String {
    let is_part = |character: &char| character.is_alphanumeric();
    let words: Vec<&str> = found
        .split(|character: char| !is_part(&character))
        .filter(|word| !word.is_empty())
        .collect();
    let Some(last) = words.last() else {
        return text.to_owned();
    };
    let mut result = String::with_capacity(text.len());
    let mut following = words.iter();
    let mut rest = text;
    while !rest.is_empty() {
        let word_end = rest
            .find(|character| !is_part(&character))
            .unwrap_or(rest.len());
        if word_end == 0 {
            let next = rest.find(|character| is_part(&character));
            let (between, after) = rest.split_at(next.unwrap_or(rest.len()));
            result.push_str(between);
            rest = after;
            continue;
        }
        let (word, after) = rest.split_at(word_end);
        push_with_case(&mut result, following.next().unwrap_or(last), word);
        rest = after;
    }
    result
}

/// Adds `word` to `result` in the case of the word `found`.
fn push_with_case(result: &mut String, found: &str, word: &str) {
    let capitals = |word: &str| {
        word.chars()
            .filter(|character| character.is_alphabetic())
            .all(char::is_uppercase)
    };
    let Some(first) = found.chars().find(|character| character.is_alphabetic()) else {
        result.push_str(word);
        return;
    };
    if capitals(found) {
        result.push_str(&word.to_uppercase());
        return;
    }
    let mut characters = word.chars();
    if let Some(start) = characters.next() {
        if first.is_uppercase() {
            result.extend(start.to_uppercase());
        } else {
            result.extend(start.to_lowercase());
        }
    }
    if capitals(word) {
        result.push_str(&characters.as_str().to_lowercase());
    } else {
        result.push_str(characters.as_str());
    }
}

impl ReplacementError {
    /// The message for the interface in `language`.
    #[must_use]
    pub fn message(&self, language: Language) -> String {
        let (english, german) = match self.kind {
            ReplacementErrorKind::EscapeAtEnd => (
                "The replacement ends with a backslash; \\\\ writes one",
                "Der Ersatz endet mit einem Backslash; \\\\ schreibt einen",
            ),
            ReplacementErrorKind::UnknownEscape => (
                "Unknown escape sequence in the replacement",
                "Unbekannte Escape-Sequenz im Ersatz",
            ),
            ReplacementErrorKind::LoneDollar => (
                "A group must follow $, such as $1; \\$ writes a dollar",
                "Auf $ muss eine Gruppe folgen, etwa $1; \\$ schreibt ein Dollarzeichen",
            ),
            ReplacementErrorKind::UnclosedName => (
                "A group name is not closed: } is missing",
                "Ein Gruppenname ist nicht geschlossen: } fehlt",
            ),
            ReplacementErrorKind::NoGroup(group) => {
                return language
                    .pick(
                        &format!("The pattern has no group {group}"),
                        &format!("Das Muster hat keine Gruppe {group}"),
                    )
                    .into_owned();
            }
            ReplacementErrorKind::NoName => (
                "The pattern has no group with this name",
                "Das Muster hat keine Gruppe mit diesem Namen",
            ),
        };
        language.pick(english, german).into_owned()
    }
}

impl fmt::Display for ReplacementError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} (at byte {})",
            self.message(Language::English),
            self.at
        )
    }
}

impl std::error::Error for ReplacementError {}

#[cfg(test)]
mod tests {
    use super::super::{Haystack, Regex};
    use super::{Replacement, ReplacementErrorKind as Kind, with_case_of};
    use crate::rope::Rope;
    use crate::ui::Language;

    /// `text` with every match of `pattern` replaced by `replacement`.
    fn replaced(pattern: &str, text: &str, replacement: &str) -> String {
        let regex = Regex::new(pattern).expect("a valid pattern");
        let replacement =
            Replacement::parse(replacement, &regex, "\r\n").expect("a valid replacement");
        let rope = Rope::from(text);
        let haystack = Haystack::from_rope(&rope);
        let found: Vec<_> = regex.find_iter(&mut regex.cache(), &haystack).collect();
        let mut cache = regex.cache();
        let mut out = String::new();
        let mut last = 0;
        for range in found {
            out.push_str(&text[last..range.start]);
            last = range.end;
            replacement.write(&regex, &mut cache, &haystack, &range, &mut out);
        }
        out.push_str(&text[last..]);
        out
    }

    fn error(pattern: &str, replacement: &str) -> (Kind, usize) {
        let regex = Regex::new(pattern).expect("a valid pattern");
        let error = Replacement::parse(replacement, &regex, "\n").expect_err("not valid");
        (error.kind, error.at)
    }

    #[test]
    fn groups_go_into_the_replacement() {
        assert_eq!(replaced(r"(\w+)=(\w+)", "a=1, b=2", "$2=$1"), "1=a, 2=b");
        assert_eq!(replaced(r"\w+", "a bc", "<$0>"), "<a> <bc>");
        assert_eq!(
            replaced(r"(?P<key>\w+)=(?<value>\w+)", "a=1", "${value}:${key}"),
            "1:a"
        );
        // A group that took no part gives nothing.
        assert_eq!(replaced("(a)|(b)", "ab", "[$1|$2]"), "[a|][|b]");
        // The braces end the number where a digit follows; without them the
        // number takes the digits that still name a group.
        assert_eq!(replaced("(a)", "a", "${1}0"), "a0");
        assert_eq!(replaced("(a)", "a", "$10"), "a0");
        let ten = "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)";
        assert_eq!(replaced(ten, "abcdefghij", "$10$1$100"), "jaj0");
        // The text between the matches stays, and text beyond ASCII too.
        assert_eq!(replaced("(ä)(ö)", "xäöyäö€", "$2ü$1"), "xöüäyöüä€");
    }

    #[test]
    fn escapes_write_breaks_tabs_and_the_characters_with_a_meaning() {
        // A line break gets the ending of the text, here a CRLF.
        assert_eq!(replaced(", ", "a, b", r"\n"), "a\r\nb");
        assert_eq!(replaced(", ", "a, b", "\n"), "a\r\nb");
        assert_eq!(replaced(", ", "a, b", "\\\n"), "a\r\nb");
        assert_eq!(replaced(", ", "a, b", r"\t\$\\\{\."), "a\t$\\{.b");
        // What a group holds is copied as it is.
        assert_eq!(replaced("(?s)(a.b)", "a\nb", "$1$1"), "a\nba\nb");
    }

    #[test]
    fn the_case_of_the_replacement_changes() {
        assert_eq!(replaced(r"\w+", "hello wORLD", r"\u$0"), "Hello WORLD");
        assert_eq!(replaced(r"\w+", "Hello WORLD", r"\l$0"), "hello wORLD");
        assert_eq!(replaced(r"\w+", "hello wORLD", r"\u\L$0"), "Hello World");
        assert_eq!(replaced(r"\w+", "hello wORLD", r"\L\u$0"), "Hello World");
        assert_eq!(
            replaced(r"(\w+)-(\w+)", "ab-Cd", r"\U$1\E-x\L$2-Y"),
            "AB-xcd-y"
        );
        // A run ends the one before it, and written text changes too.
        assert_eq!(replaced("x", "x", r"\Uab\LCD\EEf"), "ABcdEf");
        // The next character counts across an empty group.
        assert_eq!(replaced("(y?)x", "x", r"\u$1abc"), "Abc");
        assert_eq!(replaced("ß", "ß", r"\U$0"), "SS");
        assert_eq!(replaced("ä", "ä", r"\U$0\E$0"), "Ää");
    }

    #[test]
    fn errors_say_what_is_wrong_and_where() {
        for (pattern, replacement, kind, at) in [
            ("a", "x\\", Kind::EscapeAtEnd, 1),
            ("a", "ä\\q", Kind::UnknownEscape, 2),
            ("(a)", "\\1", Kind::UnknownEscape, 0),
            ("a", "5 $", Kind::LoneDollar, 2),
            ("a", "$x", Kind::LoneDollar, 0),
            ("a", "$$", Kind::LoneDollar, 0),
            ("(?P<n>a)", "${n", Kind::UnclosedName, 0),
            ("(?P<n>a)", "${m}", Kind::NoName, 0),
            ("(a)", "${}", Kind::NoName, 0),
            ("(a)", "$2", Kind::NoGroup(2), 0),
            ("(a)", "x${12}", Kind::NoGroup(12), 1),
        ] {
            assert_eq!(error(pattern, replacement), (kind, at), "{replacement}");
        }
        let regex = Regex::new("(a)").expect("valid");
        let error = Replacement::parse("$3", &regex, "\n").expect_err("no such group");
        assert_eq!(
            error.message(Language::SwissGerman),
            "Das Muster hat keine Gruppe 3"
        );
        assert_eq!(error.to_string(), "The pattern has no group 3 (at byte 0)");
    }

    #[test]
    fn a_literal_replacement_has_no_special_characters() {
        let regex = Regex::new("a").expect("valid");
        let mut out = String::new();
        let literal = Replacement::literal("$1\\n\\U\nb", "\r\n");
        assert!(!literal.has_groups());
        let haystack = Haystack::new("a");
        literal.write(&regex, &mut regex.cache(), &haystack, &(0..1), &mut out);
        assert_eq!(out, "$1\\n\\U\r\nb");
    }

    #[test]
    fn groups_are_read_across_the_chunks_of_a_text() {
        let text = "one two";
        let regex = Regex::new(r"(\w+) (\w+)").expect("valid");
        let replacement = Replacement::parse("$2 $1", &regex, "\n").expect("valid");
        for split in 0..=text.len() {
            for other in split..=text.len() {
                let chunks = [&text[..split], &text[split..other], &text[other..]];
                let haystack = Haystack::from_chunks(chunks);
                let mut out = String::new();
                replacement.write(&regex, &mut regex.cache(), &haystack, &(0..7), &mut out);
                assert_eq!(out, "two one", "{chunks:?}");
                let preserving = Replacement::literal("a b", "\n").preserving_case(true);
                let haystack = Haystack::from_chunks(chunks);
                out.clear();
                preserving.write(&regex, &mut regex.cache(), &haystack, &(0..7), &mut out);
                assert_eq!(out, "a b");
            }
        }
    }

    #[test]
    fn a_text_takes_the_case_of_what_it_replaces() {
        // The cases of IntelliJ's PreserveCaseUtilTest.
        for (found, replacement, expected) in [
            ("Bar", "foo", "Foo"),
            ("Bar", "Foo", "Foo"),
            ("Bar", "FOO", "Foo"),
            ("bar", "foo", "foo"),
            ("bar", "Foo", "foo"),
            ("bar", "FOO", "foo"),
            ("BAR", "foo", "FOO"),
            ("BAR", "Foo", "FOO"),
            ("BAR", "FOO", "FOO"),
            ("Bar", "fooBar", "FooBar"),
            ("bar", "fooBar", "fooBar"),
            ("abc1", "DEF1", "def1"),
            ("Abc1", "DEF1", "Def1"),
            ("ABC1", "DEF1", "DEF1"),
            ("a1", "abc", "abc"),
            ("A1", "abc", "ABC"),
            ("display preferences", "Report", "report"),
            ("DISPLAY PREFERENCES", "Report", "REPORT"),
            ("display Preferences", "Report", "report"),
            ("Display preferences", "Report", "Report"),
            ("USERCODE", "MyTest", "MYTEST"),
            ("UserCode", "MyTest", "MyTest"),
            ("userCode", "MyTest", "myTest"),
            ("report", "display preferences", "display preferences"),
            ("REPORT", "display preferences", "DISPLAY PREFERENCES"),
            ("Report", "display preferences", "Display Preferences"),
            ("Project_Lead_Id", "PROGRAM_LEAD_ID", "Program_Lead_Id"),
            ("niceWeather", "SUN_SHINE", "sun_shine"),
            ("niceweather", "SUN_SHINE", "sun_shine"),
            ("111", "do nothing", "do nothing"),
            ("111", "Do Nothing", "Do Nothing"),
            ("111", "DO NOTHING", "DO NOTHING"),
            ("111", "222", "222"),
            ("Test_String", "string_test", "String_Test"),
            ("Case", "_case", "_Case"),
            (
                "control.search",
                "control.SearchControl",
                "control.searchControl",
            ),
            (
                "control.Search",
                "control.SearchControl",
                "control.SearchControl",
            ),
            // Beyond IntelliJ's own: nothing to follow, and text beyond ASCII.
            ("--", "Foo", "Foo"),
            ("bar", "", ""),
            ("Öl", "über größe", "Über Größe"),
            ("ÖL", "straße", "STRASSE"),
        ] {
            assert_eq!(
                with_case_of(found, replacement),
                expected,
                "{found} and {replacement}"
            );
        }
    }
}
