//! The languages that the user adds. Each is a TOML file that says what the
//! language looks like: its words, comments and quotes, how its files are
//! called and how its blocks begin and end. The shared lexer takes them as it
//! takes those of the program, so that a further language needs neither code
//! nor a new version. A file with the word of a language that the editor knows
//! takes the place of that one.
//!
//! A definition never changes once it is there: a file that changed gives a
//! new one with a number of its own in [`Language::Added`]. So a text, a frame
//! and an icon that still have the one before stay right until they follow.

use std::sync::{PoisonError, RwLock};

use super::definition::{CommentMarks, Definition, Lexer, Run, Usual};
use super::{BUILT_IN, Language};
use crate::described::{self, Both, Field, commands, texts};
use crate::icons::Drawing;
use crate::lex::code::{ANY_CASE, Capitals, FIELDS, Grammar, PLAIN, Quotes};
use crate::lex::words::{LONGEST, Words};
use crate::toml::{self, Problem, Value};
use crate::ui;

/// The most kinds of strings of a language.
const STRINGS: usize = 8;

/// The words among the keywords of a language that the name of a function
/// follows.
const DEFINERS: &[&str] = &[
    "def",
    "defp",
    "defun",
    "fn",
    "fun",
    "func",
    "function",
    "method",
    "proc",
    "procedure",
    "sub",
    "subroutine",
];

/// Those that a path of names follows.
const PATHS: &[&str] = &["import", "module", "namespace", "package", "use", "using"];

/// The colours of the badges, for light and for dark windows.
const COLORS: [[u32; 2]; 6] = [
    [0x2A_66_98, 0x82_BA_EA],
    [0x78_42_C4, 0xC2_9E_F6],
    [0x0A_70_8C, 0x5A_C8_DE],
    [0xB0_30_38, 0xF2_90_94],
    [0x78_5A_2C, 0xDA_BA_88],
    [0x2B_80_55, 0x74_C6_9A],
];

/// The languages that were added since the editor started.
#[derive(Default)]
struct Added {
    /// Each definition at its number.
    definitions: Vec<&'static Definition>,
    /// The numbers of those that count now.
    offered: Vec<u16>,
}

#[cfg(not(test))]
static ADDED: RwLock<Added> = RwLock::new(Added {
    definitions: Vec::new(),
    offered: Vec::new(),
});

// A test runs in a thread of its own and has languages of its own.
#[cfg(test)]
thread_local! {
    static ADDED: RwLock<Added> = RwLock::default();
}

/// What `ask` finds out about the added languages.
fn look<T>(ask: impl FnOnce(&Added) -> T) -> T {
    let with = |added: &RwLock<Added>| ask(&added.read().unwrap_or_else(PoisonError::into_inner));
    #[cfg(not(test))]
    return with(&ADDED);
    #[cfg(test)]
    ADDED.with(with)
}

/// What `change` does with the added languages.
fn change<T>(change: impl FnOnce(&mut Added) -> T) -> T {
    let with =
        |added: &RwLock<Added>| change(&mut added.write().unwrap_or_else(PoisonError::into_inner));
    #[cfg(not(test))]
    return with(&ADDED);
    #[cfg(test)]
    ADDED.with(with)
}

/// The definition with `number`.
pub(super) fn definition(number: u16) -> &'static Definition {
    static NOTHING: Definition = super::plain_text::DEFINITION;
    look(|added| added.definitions.get(usize::from(number)).copied()).unwrap_or(&NOTHING)
}

/// The added languages that count now.
pub(super) fn offered() -> Vec<Language> {
    look(|added| added.offered.iter().copied().map(Language::Added).collect())
}

/// Keeps `definition` for as long as the editor runs, as a language that does
/// not count yet; none when there were too many of them.
#[expect(clippy::large_types_passed_by_value, reason = "it is kept")]
pub(crate) fn add(definition: Definition) -> Option<Language> {
    change(|added| {
        let number = u16::try_from(added.definitions.len()).ok()?;
        added.definitions.push(Box::leak(Box::new(definition)));
        Some(Language::Added(number))
    })
}

/// Has these of the added languages count from now on, and no others; returns
/// whether that changed something.
pub(crate) fn offer(languages: &[Language]) -> bool {
    let number = |language: &Language| match language {
        Language::Added(number) => Some(*number),
        _ => None,
    };
    let numbers: Vec<u16> = languages.iter().filter_map(number).collect();
    change(|added| std::mem::replace(&mut added.offered, numbers.clone()) != numbers)
}

const A_LIST: Both = (
    "a list of words, for example [\"one\", \"two\"]",
    "eine Liste von Wörtern, zum Beispiel [\"eins\", \"zwei\"]",
);

/// All of them, in the order of a new file.
static FIELDS_OF_A_FILE: [Field<Draft>; 15] = [
    Field {
        name: "name",
        about: ("Display name", "Anzeigename"),
        takes: ("a name", "ein Name"),
        example: "\"My Language\"",
        is_usual: true,
        set: |draft, value| {
            let name = value
                .as_str()
                .map(str::trim)
                .filter(|name| !name.is_empty());
            name.map(|name| draft.is_named(name)).is_some()
        },
    },
    Field {
        name: "like",
        about: (
            "Base language. Everything that is not specified here is taken from it",
            "Basissprache. Was hier nicht angegeben ist, wird von ihr übernommen",
        ),
        takes: (
            "a supported language, for example \"c\"",
            "eine unterstützte Sprache, zum Beispiel \"c\"",
        ),
        example: "\"c\"",
        is_usual: false,
        // Read before everything else.
        set: |_, value| value.as_str().and_then(known).is_some(),
    },
    Field {
        name: "extensions",
        about: ("File extensions", "Dateiendungen"),
        takes: A_LIST,
        example: "[\"mine\"]",
        is_usual: true,
        set: |draft, value| {
            let small = |word: String| word.trim_start_matches('.').to_lowercase();
            set(
                &mut draft.definition.extensions,
                words(value).map(|words| words.into_iter().map(small)),
            )
        },
    },
    Field {
        name: "files",
        about: (
            "File names that belong to this language regardless of their extension",
            "Dateinamen, die unabhängig von der Endung zu dieser Sprache gehören",
        ),
        takes: A_LIST,
        example: "[\"Minefile\"]",
        is_usual: false,
        set: |draft, value| {
            let names = value.as_array().and_then(texts);
            set(
                &mut draft.definition.files,
                names.map(|names| names.into_iter().map(|name| name.to_lowercase())),
            )
        },
    },
    Field {
        name: "programs",
        about: (
            "Interpreters named in the first line of a script (#!)",
            "Interpreter aus der ersten Zeile eines Skripts (#!)",
        ),
        takes: A_LIST,
        example: "[\"mine\"]",
        is_usual: false,
        set: |draft, value| {
            let small = |word: String| word.to_lowercase();
            set(
                &mut draft.definition.programs,
                words(value).map(|words| words.into_iter().map(small)),
            )
        },
    },
    Field {
        name: "keywords",
        about: ("Keywords", "Schlüsselwörter"),
        takes: A_LIST,
        example: "[\"if\", \"else\", \"while\", \"return\", \"function\"]",
        is_usual: true,
        set: |draft, value| {
            draft.keywords = short_words(value);
            draft.has_look = true;
            draft.keywords.is_some()
        },
    },
    Field {
        name: "types",
        about: ("Built-in types", "Eingebaute Typen"),
        takes: A_LIST,
        example: "[\"bool\", \"int\", \"string\"]",
        is_usual: false,
        set: |draft, value| {
            draft.types = short_words(value);
            draft.has_look = true;
            draft.types.is_some()
        },
    },
    Field {
        name: "ignore_case",
        about: (
            "Whether keywords are case-insensitive",
            "Ob die Groß-/Kleinschreibung der Schlüsselwörter ignoriert wird",
        ),
        takes: ("true or false", "true oder false"),
        example: "false",
        is_usual: false,
        set: |draft, value| {
            draft.has_look = true;
            value
                .as_bool()
                .map(|is_on| draft.any_case = Some(is_on))
                .is_some()
        },
    },
    Field {
        name: "line_comment",
        about: ("Start of a line comment", "Beginn eines Zeilenkommentars"),
        takes: (
            "one or more characters, for example \"//\"",
            "ein oder mehrere Zeichen, zum Beispiel \"//\"",
        ),
        example: "\"//\"",
        is_usual: true,
        set: |draft, value| {
            let mark = value.as_str().and_then(mark);
            draft.has_look = true;
            mark.map(|mark| draft.definition.comments.line = Some(mark))
                .is_some()
        },
    },
    Field {
        name: "block_comment",
        about: (
            "Start and end of a block comment",
            "Beginn und Ende eines Blockkommentars",
        ),
        takes: (
            "two character sequences, for example [\"/*\", \"*/\"]",
            "zwei Zeichenfolgen, zum Beispiel [\"/*\", \"*/\"]",
        ),
        example: "[\"/*\", \"*/\"]",
        is_usual: false,
        set: |draft, value| {
            draft.has_look = true;
            let marks = value.as_array().and_then(texts).unwrap_or_default();
            let [open, close] = marks.as_slice() else {
                return false;
            };
            let marks = mark(open).zip(mark(close));
            marks
                .map(|marks| draft.definition.comments.block = Some(marks))
                .is_some()
        },
    },
    Field {
        name: "strings",
        about: (
            "String delimiters. Three quotation marks stand for multi-line strings",
            "Begrenzer von Zeichenketten. Drei Anführungszeichen stehen für mehrzeilige \
             Zeichenketten",
        ),
        takes: (
            "a list of delimiters, for example ['\"', \"'\"]",
            "eine Liste von Begrenzern, zum Beispiel ['\"', \"'\"]",
        ),
        example: "['\"', \"'\"]",
        is_usual: false,
        set: |draft, value| {
            draft.has_look = true;
            let quotes = value
                .as_array()
                .and_then(texts)
                .filter(|quotes| quotes.len() <= STRINGS);
            let quotes = quotes.filter(|quotes| quotes.iter().all(|quotes| is_quote(quotes)));
            quotes.map(|quotes| draft.strings(&quotes)).is_some()
        },
    },
    Field {
        name: "indentation",
        about: (
            "Number of spaces per indentation level, or \"tab\"",
            "Anzahl Leerzeichen pro Einrückungsebene oder \"tab\"",
        ),
        takes: (
            "a whole number from 1 to 16, or \"tab\"",
            "eine ganze Zahl von 1 bis 16 oder \"tab\"",
        ),
        example: "4",
        is_usual: false,
        set: |draft, value| {
            let spaces = value
                .as_integer()
                .and_then(|spaces| usize::try_from(spaces).ok());
            let spaces = spaces
                .filter(|spaces| (1..=16).contains(spaces))
                .map(Usual::Spaces);
            let tab = (value.as_str() == Some("tab")).then_some(Usual::Tab);
            spaces
                .or(tab)
                .map(|level| draft.definition.level = level)
                .is_some()
        },
    },
    Field {
        name: "opens",
        about: (
            "Words or characters at the end of a line that start an indented block",
            "Wörter oder Zeichen am Zeilenende, nach denen ein eingerückter Block beginnt",
        ),
        takes: A_LIST,
        example: "[\"then\", \"do\"]",
        is_usual: false,
        set: |draft, value| {
            let Some(all) = words(value) else {
                return false;
            };
            let is_word = |word: &String| {
                word.chars()
                    .all(|sign| sign.is_alphanumeric() || sign == '_')
            };
            let (words, signs): (Vec<String>, Vec<String>) = all.into_iter().partition(is_word);
            let blocks = &mut draft.definition.blocks;
            (blocks.words, blocks.signs) = (keep_all(words), keep_all(signs));
            true
        },
    },
    Field {
        name: "closes",
        about: (
            "Words that end such a block or start its next part, one level less indented",
            "Wörter, die einen solchen Block beenden oder seinen nächsten Teil beginnen, eine \
             Ebene weniger eingerückt",
        ),
        takes: A_LIST,
        example: "[\"end\", \"else\"]",
        is_usual: false,
        set: |draft, value| set(&mut draft.definition.blocks.ends, words(value)),
    },
    Field {
        name: "run",
        about: (
            "Command that runs a file. The commands in a list are run one after the other; a \
             compiler writes the program to {built}",
            "Befehl zum Ausführen einer Datei. Die Befehle einer Liste werden nacheinander \
             ausgeführt; ein Compiler schreibt das Programm nach {built}",
        ),
        takes: (
            "a command, for example \"mine {file}\", or a list of commands",
            "ein Befehl, zum Beispiel \"mine {file}\", oder eine Liste von Befehlen",
        ),
        example: "\"mine {file}\"",
        is_usual: false,
        set: |draft, value| {
            let steps = commands(value).map(keep_all);
            steps
                .map(|steps| draft.definition.run = Run::by(steps))
                .is_some()
        },
    },
];

/// The words of `value`, a list of them; one text can hold several.
fn words(value: &Value) -> Option<Vec<String>> {
    let texts = texts(value.as_array()?)?;
    let words = texts.iter().flat_map(|text| text.split_whitespace());
    Some(words.map(str::to_owned).collect())
}

/// The same, unless one is too long for a list of the lexer.
fn short_words(value: &Value) -> Option<Vec<String>> {
    words(value).filter(|words| words.iter().all(|word| word.len() < LONGEST))
}

/// `text`, if it can begin or end a comment.
fn mark(text: &str) -> Option<&'static str> {
    let is_sign = |sign: char| !sign.is_whitespace();
    let begins = text
        .chars()
        .next()
        .is_some_and(|first| first.is_ascii_punctuation() && first != '_');
    (begins && text.chars().all(is_sign)).then(|| keep(text))
}

/// Whether `quotes` can open and close a string: one or three of a kind.
fn is_quote(quotes: &str) -> bool {
    ["\"", "'", "`"]
        .iter()
        .any(|quote| quotes == *quote || quotes == quote.repeat(3))
}

/// The language of the program that `word` names: by its own word, by an
/// extension or by another usual name.
fn known(word: &str) -> Option<Language> {
    let word = word.trim().to_lowercase();
    let word = word.as_str();
    let is_it = |language: &Language| {
        let of = language.definition();
        of.id == word || of.extensions.contains(&word) || of.fences.contains(&word)
    };
    BUILT_IN.into_iter().find(is_it)
}

/// Keeps `text` for as long as the editor runs.
fn keep(text: &str) -> &'static str {
    Box::leak(Box::from(text))
}

/// The same for several.
fn keep_all(texts: impl IntoIterator<Item = String>) -> &'static [&'static str] {
    let kept: Vec<&'static str> = texts.into_iter().map(|text| keep(&text)).collect();
    Box::leak(kept.into_boxed_slice())
}

/// Puts `texts` into `place`, if there are any; returns whether it did.
fn set(
    place: &mut &'static [&'static str],
    texts: Option<impl IntoIterator<Item = String>>,
) -> bool {
    texts.map(|texts| *place = keep_all(texts)).is_some()
}

/// A language while its file is read.
struct Draft {
    definition: Definition,
    grammar: Grammar,
    /// Whether the file says how the text looks, which only the shared lexer
    /// can take.
    has_look: bool,
    keywords: Option<Vec<String>>,
    types: Option<Vec<String>>,
    any_case: Option<bool>,
}

impl Draft {
    /// A language with the word `id` that is like another one, or like none.
    fn new(id: &str, like: Option<Language>) -> Self {
        let grammar = Grammar {
            strings: &[Quotes::DOUBLE, Quotes::SINGLE],
            capitals: Capitals::Types,
            has: FIELDS,
            ..PLAIN
        };
        let mut draft = Self {
            definition: Definition {
                quotes: &['"', '\''],
                ..Definition::NEW
            },
            grammar,
            // Nothing is known of its look but what is usual.
            has_look: true,
            keywords: None,
            types: None,
            any_case: None,
        };
        if let Some(like) = like {
            draft.definition = *like.definition();
            draft.has_look = false;
            if let Lexer::Shared(grammar) = draft.definition.lexer {
                draft.grammar = *grammar;
            }
        }
        if draft.definition.id != id {
            // What tells the files of the other one.
            draft.definition = Definition {
                id: keep(id),
                files: &[],
                also: None,
                extensions: &[],
                stems: &[],
                programs: &[],
                first_lines: &[],
                fences: &[],
                run: Run::NOT,
                ..draft.definition
            };
            draft.is_named(id);
        }
        draft
    }

    /// Gives it `name`, and the badge with the first two letters of that.
    fn is_named(&mut self, name: &str) {
        self.definition.name = keep(name);
        self.definition.german = "";
        let is_letter = |sign: &char| sign.is_ascii_alphabetic() || matches!(sign, '+' | '#');
        let letters: String = name.chars().filter(is_letter).take(2).collect();
        let sum: usize = self.definition.id.bytes().map(usize::from).sum();
        if !letters.is_empty() {
            let letters = keep(&letters.to_ascii_uppercase());
            self.definition.icon = Drawing::Badge(letters, COLORS[sum % COLORS.len()]);
        }
    }

    /// Gives it strings between `quotes`.
    fn strings(&mut self, quotes: &[String]) {
        // Three quotes come first, because one of them would be found in
        // them.
        let (long, short): (Vec<_>, Vec<_>) = quotes.iter().partition(|quotes| quotes.len() == 3);
        let string = |quotes: &&String| {
            let quotes = keep(quotes);
            let string = Quotes::new(quotes, quotes);
            if quotes.len() == 3 {
                string.over_lines()
            } else {
                string
            }
        };
        let strings: Vec<Quotes> = long.iter().chain(&short).map(string).collect();
        self.grammar.strings = Box::leak(strings.into_boxed_slice());
        let signs: Vec<char> = short.iter().flat_map(|quotes| quotes.chars()).collect();
        self.definition.quotes = Box::leak(signs.into_boxed_slice());
        self.definition.long_strings = !long.is_empty();
    }

    /// The language as its file has it.
    fn finish(mut self) -> Definition {
        if !self.has_look {
            return self.definition;
        }
        let CommentMarks { line, block } = self.definition.comments;
        if line.is_none_or(|line| !self.grammar.comments.contains(&line)) {
            self.grammar.comments = keep_all(line.map(str::to_owned));
        }
        self.grammar.block = block;
        if let Some(any_case) = self.any_case {
            self.grammar.has &= !ANY_CASE;
            self.grammar.has |= if any_case { ANY_CASE } else { 0 };
            if any_case {
                // A capital says nothing then.
                self.grammar.capitals = Capitals::Nothing;
            }
        }
        let any_case = self.grammar.has & ANY_CASE != 0;
        let as_written = |mut words: Vec<String>| {
            if any_case {
                for word in &mut words {
                    word.make_ascii_lowercase();
                }
            }
            words
        };
        if let Some(words) = self.keywords.map(as_written) {
            let among = |list: &[&str]| {
                let small = |word: &&String| list.contains(&word.to_ascii_lowercase().as_str());
                Words::of(words.iter().filter(small).cloned().collect())
            };
            (self.grammar.definers, self.grammar.paths) = (among(DEFINERS), among(PATHS));
            self.grammar.contextual = Words::of(Vec::new());
            self.grammar.types = Words::of(Vec::new());
            self.grammar.keywords = Words::of(words);
        }
        if let Some(types) = self.types.map(as_written) {
            // They are words of the language as its keywords are.
            let keywords = self.grammar.keywords.iter().map(str::to_owned);
            self.grammar.keywords = Words::of(keywords.chain(types.iter().cloned()).collect());
            self.grammar.types = Words::of(types);
        }
        self.definition.lexer = Lexer::Shared(Box::leak(Box::new(self.grammar)));
        self.definition
    }
}

/// Reads the file of the language with the word `id`: what `text` says of it,
/// and the lines that do not count, from the first one on.
///
/// # Errors
///
/// As [`toml::parse`].
pub(crate) fn read(id: &str, text: &str) -> Result<(Definition, Vec<Problem>), toml::Error> {
    let (table, entries) = toml::read(text)?;
    let id = id.to_lowercase();
    let like = toml::get(&table, "like").and_then(Value::as_str);
    let mut draft = Draft::new(
        &id,
        like.and_then(known)
            .or_else(|| known(&id).filter(|own| own.id() == id)),
    );
    let mut problems = Vec::new();
    let mut in_table = false;
    for entry in entries {
        // Nothing of a language is a table, so the keys of one are not
        // looked at.
        if in_table && !entry.is_header() {
            continue;
        }
        in_table = entry.is_header();
        let name = entry.key.join(".");
        let field = FIELDS_OF_A_FILE.iter().find(|field| field.name == name);
        let found = field.zip(toml::get(&table, &name));
        if !found.is_some_and(|(field, value)| (field.set)(&mut draft, value)) {
            problems.push(described::problem(&FIELDS_OF_A_FILE, entry.line, &name));
        }
    }
    Ok((draft.finish(), problems))
}

/// The text of a new file, with everything that it can say as a comment
/// behind the first two, in `language`.
pub(crate) fn new_file(language: ui::Language) -> String {
    let about = language.pick(
        "# Custom language. This file is read at startup and whenever it changes. The file\n\
         # name is the identifier of the language after ``` in Markdown code blocks.\n",
        "# Eigene Sprache. Diese Datei wird beim Start und nach jeder Änderung eingelesen.\n\
         # Der Dateiname ist die Kennung der Sprache nach ``` in Codeblöcken von Markdown.\n",
    );
    let mut text = about.into_owned();
    for field in &FIELDS_OF_A_FILE {
        text.push_str(&field.written(language, None));
    }
    text
}

#[cfg(test)]
mod tests;
