//! Where the values of variables stand while a program is stopped: each behind
//! the last line up to the one where the program stands that names the
//! variable, within the function that it stands in.
//!
//! Nobody tells the editor where that function begins, because no debugger
//! knows it. It is found by the indentation: the lines above that are indented
//! less lead out of the blocks, up to the one that begins a function.

use super::TextView;
use crate::lex::{Token, kind_at};
use crate::theme::TokenKind;

/// How many lines above are looked at, at the most, and how many bytes of them.
const FAR: usize = 2000;
const BYTES: usize = 512 << 10;
/// How long a value is at the most, in characters.
const LONGEST: usize = 60;
/// What stands between two of them.
const BETWEEN: &str = "   ";

/// The words that begin a block with a bracket and are no function.
const CONTROL: &[&str] = &[
    "if",
    "else",
    "elif",
    "for",
    "foreach",
    "while",
    "until",
    "switch",
    "match",
    "loop",
    "do",
    "try",
    "catch",
    "finally",
    "except",
    "with",
    "using",
    "lock",
    "synchronized",
    "unsafe",
    "case",
    "when",
    "guard",
    "repeat",
    "return",
    "select",
    "defer",
    "unless",
    "fixed",
];

/// Names that stand for the object that a function belongs to and are on nearly
/// every line.
const OWN_OBJECT: &[&str] = &["self", "this", "cls"];

/// A line of the text as it is looked at.
struct Line {
    text: String,
    /// The cells of blanks before it; `None` for a blank line.
    indentation: Option<usize>,
}

fn is_part(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '_' | '$')
}

/// The first word of `text`.
fn first_word(text: &str) -> &str {
    let text = text.trim_start_matches(['}', ' ', '\t']);
    let end = text.find(|character| !is_part(character));
    &text[..end.unwrap_or(text.len())]
}

impl TextView {
    fn looked_at(&self, line: usize) -> Line {
        let text = self.text.slice_to_string(self.content(line));
        let blanks = text.len() - text.trim_start_matches([' ', '\t']).len();
        let width = self.tab_width();
        let cells = text[..blanks].chars().fold(0, |cells, blank| match blank {
            '\t' => cells + width - cells % width,
            _ => cells + 1,
        });
        let is_blank = blanks == text.len();
        Line {
            text,
            indentation: (!is_blank).then_some(cells),
        }
    }

    /// The tokens of `line`, whose state is known.
    fn tokens_of(&self, line: usize) -> Vec<Token> {
        let mut tokens = Vec::new();
        self.highlight.tokens(&self.text, line, &mut tokens);
        tokens
    }

    /// Whether `line`, number `number`, begins a function: it defines a name, or
    /// it opens a block behind something in brackets and no word of its own
    /// says that it is another kind of block. `opens` when the bracket stands
    /// alone on the next line.
    fn begins_function(&self, number: usize, line: &Line, opens: bool) -> bool {
        let tokens = self.tokens_of(number);
        let defines = tokens.iter().enumerate().any(|(index, token)| {
            let end = tokens
                .get(index + 1)
                .map_or(line.text.len(), |next| next.start);
            let behind = line.text.get(end..).unwrap_or_default();
            // The macros of Rust have the same colour.
            token.kind == TokenKind::Function && !behind.starts_with('!')
        });
        if defines {
            return true;
        }
        let text = line.text.trim_end();
        let has_block = opens || text.ends_with('{');
        has_block && text.contains('(') && !CONTROL.contains(&first_word(text))
    }

    /// The first line of the function around `here`; the first one that is
    /// looked at for a program that stands in none.
    fn function_start(&self, here: usize) -> usize {
        let mut level = self.looked_at(here).indentation;
        let mut opens = false;
        let first = self.farthest_from(here);
        for number in (first..here).rev() {
            let line = self.looked_at(number);
            let Some(own) = line.indentation else {
                continue;
            };
            let known = *level.get_or_insert(own);
            if own >= known {
                continue;
            }
            let text = line.text.trim();
            if text == "{" {
                // What it belongs to stands above.
                opens = true;
                continue;
            }
            if text.starts_with([')', ']']) {
                // The end of a head over several lines, which begins as far in.
                level = Some(own + 1);
                continue;
            }
            level = Some(own);
            if self.begins_function(number, &line, opens) {
                return number;
            }
            opens = false;
        }
        first
    }

    /// The first line that is looked at for line `here`.
    fn farthest_from(&self, here: usize) -> usize {
        let start = self.text.line_to_byte(here);
        let far = self.text.floor_char_boundary(start.saturating_sub(BYTES));
        let line = self.text.byte_to_line(far);
        // That one can begin before it.
        let whole = line + usize::from(far > 0);
        here.saturating_sub(FAR).max(whole.min(here))
    }

    /// What stands behind the lines while the program is stopped at line `here`
    /// in a call with these `variables`, each a name and a value.
    pub(crate) fn values_behind(
        &mut self,
        here: usize,
        variables: &[(&str, &str)],
    ) -> Vec<(usize, String)> {
        if here >= self.text.len_lines() {
            return Vec::new();
        }
        let is_named = |(name, value): &&(&str, &str)| {
            let is_word = !name.is_empty() && name.chars().all(is_part);
            is_word && !value.is_empty() && !OWN_OBJECT.contains(name)
        };
        let mut left: Vec<&(&str, &str)> = variables.iter().filter(is_named).collect();
        if left.is_empty() {
            return Vec::new();
        }
        self.highlight.prepare(&self.text, here);
        let start = self.function_start(here);
        // The lines of other functions in between have variables of their own.
        let mut lines: Vec<(usize, Line)> = Vec::new();
        let mut skipped = None;
        for number in start..=here {
            let line = self.looked_at(number);
            let Some(own) = line.indentation else {
                continue;
            };
            if skipped.is_some_and(|level| own > level) {
                continue;
            }
            skipped = None;
            if number > start && number < here {
                let next = self.looked_at(number + 1);
                let opens = next.text.trim() == "{";
                if self.begins_function(number, &line, opens) {
                    // What stands in its brackets is its own as well.
                    skipped = Some(own);
                    continue;
                }
            }
            lines.push((number, line));
        }
        let mut found: Vec<(usize, String)> = Vec::new();
        for (number, line) in lines.iter().rev() {
            if left.is_empty() {
                break;
            }
            let tokens = self.tokens_of(*number);
            let mut values: Vec<String> = Vec::new();
            for (at, word) in words_of(&line.text) {
                let kind = kind_at(&tokens, at);
                let before = line.text[..at].trim_end();
                // A name in a string or behind a dot is another one.
                let is_other = matches!(kind, TokenKind::String | TokenKind::Comment)
                    || before.ends_with(['.', '"', '\'']) && !before.ends_with("..");
                let known = left.iter().position(|(name, _)| *name == word);
                if let Some(known) = known.filter(|_| !is_other) {
                    let (name, value) = left.remove(known);
                    values.push(format!("{name} = {}", shortened(value)));
                }
            }
            if !values.is_empty() {
                found.push((*number, values.join(BETWEEN)));
            }
        }
        found.reverse();
        found
    }
}

/// The words of `text`, each with the byte that it starts at.
fn words_of(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let rest = &text[at..];
        let start = at + rest.find(is_part)?;
        let rest = &text[start..];
        let end = rest.find(|character| !is_part(character));
        at = start + end.unwrap_or(rest.len());
        Some((start, &text[start..at]))
    })
}

/// `value` on one line, and cut where it is long.
fn shortened(value: &str) -> String {
    let mut line = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some((end, _)) = line.char_indices().nth(LONGEST) {
        line.truncate(end);
        line.push('\u{2026}');
    }
    line
}

#[cfg(test)]
mod tests {
    use super::{BYTES, FAR, LONGEST, TextView, shortened};
    use crate::editorconfig::Properties;
    use crate::rope::Rope;
    use std::path::PathBuf;

    /// What stands behind the lines of the file `name` with `text`, counted
    /// from one, when the program stands at line `here`. Each variable has its
    /// own name as its value, in capitals.
    fn behind(name: &str, text: &str, here: usize, names: &[&str]) -> Vec<(usize, String)> {
        let mut view = TextView::new(Rope::from(text));
        view.set_path(PathBuf::from(name), Properties::default());
        let values: Vec<String> = names.iter().map(|name| name.to_uppercase()).collect();
        let variables: Vec<(&str, &str)> = { names.iter().copied() }
            .zip(values.iter().map(String::as_str))
            .collect();
        let found = view.values_behind(here - 1, &variables);
        found
            .into_iter()
            .map(|(line, text)| (line + 1, text))
            .collect()
    }

    fn lines(all: &[(usize, &str)]) -> Vec<(usize, String)> {
        all.iter()
            .map(|(line, text)| (*line, (*text).to_owned()))
            .collect()
    }

    const TIDES: &str = "\
HAEFEN = {\"hamburg\": 312}

def zeit(minuten):
    stunde, minute = divmod(minuten, 60)
    return f\"{stunde % 24:02}:{minute:02}\"

def tabelle(hafen, anzahl):
    naechste = HAEFEN[hafen]
    zeilen = []
    # nummer is the tide
    for nummer in range(anzahl):
        zeilen.append(zeit(naechste))
        naechste += TIDE
    return zeilen

for zeile in tabelle(\"hafen\", 3):
    print(zeile)
";

    #[test]
    fn each_variable_stands_once_behind_the_last_line_that_names_it() {
        let names = ["hafen", "anzahl", "naechste", "zeilen", "nummer"];
        assert_eq!(
            behind("tides.py", TIDES, 12, &names),
            lines(&[
                (8, "hafen = HAFEN"),
                (11, "nummer = NUMMER   anzahl = ANZAHL"),
                (12, "zeilen = ZEILEN   naechste = NAECHSTE"),
            ])
        );
        // The code in a string counts, and the string does not.
        assert_eq!(
            behind("tides.py", TIDES, 5, &["minuten", "stunde", "minute"]),
            lines(&[
                (4, "minuten = MINUTEN"),
                (5, "stunde = STUNDE   minute = MINUTE")
            ])
        );
        // At the level of the file the functions above have names of their own.
        assert_eq!(
            behind(
                "tides.py",
                TIDES,
                17,
                &["zeile", "minuten", "HAEFEN", "hafen"]
            ),
            lines(&[(1, "HAEFEN = HAEFEN"), (17, "zeile = ZEILE")])
        );
    }

    /// Two thousand lines can be forty megabytes, which nobody reads for a stop.
    #[test]
    fn only_so_much_is_looked_at_above() {
        let line = format!("{}\n", "x".repeat(9_999));
        let text = line.repeat(200) + &"y\n".repeat(100);
        let view = TextView::new(Rope::from(text.as_str()));
        let first = view.farthest_from(200);
        let bytes = view.text.line_to_byte(200) - view.text.line_to_byte(first);
        assert!(bytes <= BYTES && bytes + line.len() > BYTES, "{bytes}");
        assert_eq!([view.farthest_from(0), view.farthest_from(1)], [0, 0]);
        let short = TextView::new(Rope::from("a\n".repeat(5_000).as_str()));
        assert_eq!(short.farthest_from(4_000), 4_000 - FAR);
    }

    #[test]
    fn a_function_is_found_in_languages_with_brackets() {
        let c = "int ebb(int hour) {\n    return hour;\n}\n\nint tide(int minutes)\n{\n    int hour = 0;\n    if (minutes > 60) {\n        hour = 1;\n    }\n    return hour;\n}\n";
        assert_eq!(
            behind("a.c", c, 9, &["minutes", "hour"]),
            lines(&[(8, "minutes = MINUTES"), (9, "hour = HOUR")])
        );
        let rust = "fn ebb(hour: u8) {}\n\nfn tide(\n    minutes: u32,\n    port: &str,\n) -> u32 {\n    println!(\"{port}\");\n    let hour = minutes / 60;\n    hour\n}\n";
        assert_eq!(
            behind("a.rs", rust, 9, &["minutes", "port", "hour", "other"]),
            lines(&[
                (5, "port = PORT"),
                (8, "minutes = MINUTES"),
                (9, "hour = HOUR")
            ])
        );
        let java = "class Tide {\n    int ebb(int hour) {\n        return hour;\n    }\n\n    int tide(int minutes) {\n        for (int i = 0; i < minutes; i++) {\n            sum(i);\n        }\n        return this.hour;\n    }\n}\n";
        // The field of an object is no variable, and neither is what another
        // method calls by the name.
        assert_eq!(
            behind("Tide.java", java, 10, &["minutes", "hour", "this"]),
            lines(&[(7, "minutes = MINUTES")])
        );
        let js = "const ebb = (hour) => {\n  return hour;\n};\nexport function tide(minutes) {\n  const hours = [1].map((one) => {\n    return one + minutes;\n  });\n  return hours;\n}\n";
        assert_eq!(
            behind("a.js", js, 8, &["minutes", "hours", "hour"]),
            lines(&[(4, "minutes = MINUTES"), (8, "hours = HOURS")])
        );
        // In the function inside of it the outer one goes on to count.
        assert_eq!(
            behind("a.js", js, 6, &["one", "minutes"]).last(),
            lines(&[(6, "one = ONE   minutes = MINUTES")]).last()
        );
    }

    #[test]
    fn what_has_no_place_in_the_text_is_left_out() {
        let names = ["special variables", "", "x-y", "self"];
        assert_eq!(
            behind("a.py", "def f(self):\n    self.x = 1\n", 2, &names),
            []
        );
        assert_eq!(behind("a.py", "x = 1\n", 9, &["x"]), []);
        assert_eq!(behind("a.py", "\n\nx = 1\n", 2, &["x"]), []);
        assert_eq!(shortened("a\n  b\tc"), "a b c");
        let long = shortened(&"x".repeat(200));
        assert_eq!(long.chars().count(), LONGEST + 1);
    }
}
