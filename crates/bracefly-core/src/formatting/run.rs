//! A tool at work: it gets the text on its standard input and has some time to
//! give it back formatted. What it gives counts only when it ends well; what it
//! says of a text that it cannot read is told, with the line that it names.
//! This waits, so it is for a thread.

use std::io::Write;
use std::path::Path;
use std::time::Duration;

use super::json;
use crate::rope::Rope;
use crate::streams::{self, Said};
use crate::system_error::SystemError;
use crate::terminal::Running;
use crate::ui::Language;

/// How much a tool may give back: so many times the text and that much more.
/// One that goes on without an end would take all the memory.
const GROWTH: u64 = 16;
const MORE: u64 = 1 << 20;

/// How long a reason is at the most, in characters.
const LONGEST: usize = 240;

/// Why a text was not formatted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Reason {
    /// The editor itself found this in it.
    Fault(json::Fault),
    /// The tool said so.
    Said(String),
    /// It ended with this number and said nothing.
    Code(i32),
    /// It gave nothing back, or something that is no text.
    Nothing,
    /// It did not end in time.
    Late,
    /// The text is larger than what the editor hands to a tool.
    Large,
    /// The system did not start it.
    NotStarted(SystemError),
}

/// A reason, with the line of the text that it is about, counted from one.
pub(crate) type Trouble = (Reason, Option<usize>);

impl Reason {
    /// The reason without the path of `file`, which the text is of: whoever
    /// reads it has that in front of them.
    pub(crate) fn about(self, file: &Path) -> Self {
        let Self::Said(words) = self else {
            return self;
        };
        let path = file.to_string_lossy();
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let words = words.replace(&*path, &name);
        let words = words.replace(&path.replace('\\', "/"), &name);
        let start = format!("{name}: ");
        Self::Said(words.strip_prefix(&start).unwrap_or(&words).to_owned())
    }

    /// What to say of the tool `name`, which did not format a text.
    pub(crate) fn text(&self, name: &str, language: Language) -> String {
        let pick = |english: &str, german: &str| language.pick(english, german).into_owned();
        let with = |text: &str| format!("{name}: {text}");
        match self {
            Self::Fault(fault) => with(&fault.text(language)),
            Self::Said(words) => with(words),
            Self::Code(code) => pick(
                &format!("{name} exited with code {code}."),
                &format!("{name} wurde mit Exitcode {code} beendet."),
            ),
            Self::Nothing => pick(
                &format!("{name} returned no output."),
                &format!("{name} hat keine Ausgabe geliefert."),
            ),
            Self::Late => pick(
                &format!("{name} timed out."),
                &format!("Zeitüberschreitung bei {name}."),
            ),
            Self::Large => pick(
                "The file is too large to be formatted.",
                "Die Datei ist zu groß zum Formatieren.",
            ),
            Self::NotStarted(error) => {
                let english = format!("{name} could not be started:");
                let german = format!("{name} konnte nicht gestartet werden:");
                error.after(&language.pick(&english, &german), language)
            }
        }
    }
}

/// Gives `text` to the tool that `running` is, and returns the one that it
/// makes of it in `patience`. It ends well with zero and with one of `codes`.
///
/// # Errors
///
/// Why there is none.
pub(crate) fn run(
    running: Running,
    text: &Rope,
    codes: &[i32],
    patience: Duration,
) -> Result<String, Trouble> {
    let most = GROWTH * text.len_bytes() as u64 + MORE;
    let mine = text.clone();
    let say = move |input: &mut dyn Write| {
        let mut chunks = mine.chunks(0..mine.len_bytes());
        let _ = chunks.try_for_each(|chunk| input.write_all(chunk.as_bytes()));
    };
    // One byte more tells that there was more.
    let said = streams::gather(running, say, most + 1, patience)
        .map_err(|error| (Reason::NotStarted(error.into()), None))?;
    let Some(Said {
        output: made,
        errors: said,
        code,
    }) = said
    else {
        return Err((Reason::Late, None));
    };
    let said = String::from_utf8_lossy(&said);
    if code != 0 && !codes.contains(&code) {
        // Some say it where the text would be.
        let made = String::from_utf8_lossy(&made);
        let told = [&said, &made]
            .into_iter()
            .find_map(|said| Some((first_words(said)?, said)));
        let Some((words, said)) = told else {
            return Err((Reason::Code(code), None));
        };
        let line = line_in(said).filter(|line| (1..=text.len_lines()).contains(line));
        return Err((Reason::Said(words), line));
    }
    let is_whole = made.len() as u64 <= most;
    let made = String::from_utf8(made).ok().filter(|_| is_whole);
    let Some(mut made) = made else {
        return Err((Reason::Nothing, None));
    };
    if made.starts_with('\u{FEFF}') {
        made.remove(0);
    }
    // One that says nothing of a text that has something in it formatted
    // nothing, whatever it thinks of that.
    let mut chunks = text.chunks(0..text.len_bytes());
    if made.trim().is_empty() && chunks.any(|chunk| !chunk.trim().is_empty()) {
        let words = first_words(&said).map_or(Reason::Nothing, Reason::Said);
        return Err((words, None));
    }
    Ok(made)
}

/// The first line of `said` that says something, without what stands before it
/// in most of them.
fn first_words(said: &str) -> Option<String> {
    const BEFORE: [&str; 5] = ["[error]", "error:", "Error:", "ERROR:", "fatal:"];
    let said = streams::without_sequences(said);
    let words = said.lines().find_map(|line| {
        // Some draw a frame around it.
        let is_frame = |sign: char| {
            sign.is_whitespace() || ('\u{2500}'..='\u{257F}').contains(&sign) || sign == '|'
        };
        let mut line = line.trim_matches(is_frame);
        while let Some(rest) = BEFORE.iter().find_map(|before| line.strip_prefix(before)) {
            line = rest.trim_start();
        }
        line.chars()
            .any(char::is_alphanumeric)
            .then(|| line.to_owned())
    })?;
    if words.chars().count() <= LONGEST {
        return Some(words);
    }
    let start: String = words.chars().take(LONGEST).collect();
    Some(format!("{}\u{2026}", start.trim_end()))
}

/// The line that `said` names first, in one of the ways that the tools have:
/// `file:3:5`, `(3:5)`, `(3,5)`, `line 3` or `L:   3`.
fn line_in(said: &str) -> Option<usize> {
    let said = streams::without_sequences(said);
    let bytes = said.as_bytes();
    let mut at = 0;
    while let Some(first) = bytes[at..].iter().position(u8::is_ascii_digit) {
        let start = at + first;
        // The numbers that stand together there, with one sign between two.
        let mut numbers = Vec::new();
        let mut signs = Vec::new();
        at = start;
        loop {
            let digits = bytes[at..].iter().take_while(|byte| byte.is_ascii_digit());
            let end = at + digits.count();
            numbers.push(&said[at..end]);
            at = end;
            match bytes[at..] {
                [sign @ (b':' | b',' | b'.'), next, ..] if next.is_ascii_digit() => {
                    signs.push(sign);
                    at += 1;
                }
                _ => break,
            }
        }
        let before = said[..start].trim_end_matches(' ').as_bytes();
        let is_named = ["line", "l:"].iter().any(|name| {
            let last = before.last_chunk::<4>().map_or(before, |last| last);
            let last = &last[last.len().saturating_sub(name.len())..];
            last.eq_ignore_ascii_case(name.as_bytes())
        });
        // The second one is the column.
        let has_column = matches!(*signs, [b':' | b',']);
        let is_apart = matches!(bytes[..start].last(), None | Some(b':' | b'(' | b' '));
        if is_named || has_column && is_apart {
            return numbers[0].parse().ok();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use super::{GROWTH, MORE, Reason, first_words, line_in, run};
    use crate::rope::Rope;
    use crate::terminal::{Between, Program, Running, Size};
    use crate::ui::Language;

    /// A tool that has ended with a number.
    struct Ended(Option<i32>);

    impl Program for Ended {
        fn resize(&self, _size: Size) {}
        fn runs(&self) -> Option<String> {
            None
        }
        fn code(&self) -> Option<i32> {
            self.0
        }
        fn end(&self) {}
    }

    /// One that writes `output` and `errors` and ends with `code`.
    fn tool(output: &str, errors: &str, code: i32) -> Running {
        Running {
            input: Box::new(std::io::sink()),
            output: Box::new(std::io::Cursor::new(output.to_owned())),
            errors: Some(Box::new(std::io::Cursor::new(errors.to_owned()))),
            program: Arc::new(Ended(Some(code))),
            between: Between::Nothing,
        }
    }

    const LONG: Duration = Duration::from_secs(20);

    #[test]
    fn what_a_tool_gives_counts_when_it_ends_well() {
        let text = Rope::from("a  b\n");
        let of = |output: &str, errors: &str, code: i32| {
            run(tool(output, errors, code), &text, &[8], LONG)
        };
        assert_eq!(of("a b\n", "a warning", 0), Ok("a b\n".to_owned()));
        assert_eq!(of("\u{FEFF}a b\n", "", 8), Ok("a b\n".to_owned()));
        let said = |words: &str| Reason::Said(words.to_owned());
        assert_eq!(
            of("a b\n", "x:1:2: no", 1),
            Err((said("x:1:2: no"), Some(1)))
        );
        // A line that the text does not have is none of it.
        assert_eq!(of("", "x:7:2: no", 1), Err((said("x:7:2: no"), None)));
        assert_eq!(
            of("on the other way", "", 1),
            Err((said("on the other way"), None))
        );
        assert_eq!(of("", "", 3), Err((Reason::Code(3), None)));
        // Nothing for something is no formatted text.
        assert_eq!(of(" \n", "", 0), Err((Reason::Nothing, None)));
        assert_eq!(of("", "nothing done", 0), Err((said("nothing done"), None)));
        assert_eq!(
            run(tool("", "", 0), &Rope::from(" \n"), &[], LONG),
            Ok(String::new())
        );
    }

    /// A text that is cut off would replace the whole one.
    #[test]
    fn more_than_a_tool_can_make_of_a_text_is_no_text() {
        let text = Rope::from("a\n");
        let most = usize::try_from(GROWTH * 2 + MORE).expect("a small number");
        let of = |length: usize| run(tool(&"x".repeat(length), "", 0), &text, &[], LONG);
        assert_eq!(of(most).map(|made| made.len()), Ok(most));
        assert_eq!(of(most + 1), Err((Reason::Nothing, None)));
        // A flood of numbers says its line as fast as a word does.
        let began = Instant::now();
        assert_eq!(line_in(&"7 ".repeat(1 << 19)), None);
        assert!(began.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_tool_without_an_end_is_ended() {
        let (reader, _writer) = std::io::pipe().expect("a pipe");
        let mut endless = tool("", "", 0);
        endless.output = Box::new(reader);
        let began = Instant::now();
        let made = run(endless, &Rope::from("a"), &[], Duration::from_millis(20));
        assert_eq!(made, Err((Reason::Late, None)));
        // One that writes for ever, too.
        let mut endless = tool("", "", 0);
        endless.output = Box::new(std::io::repeat(b'x'));
        let made = run(endless, &Rope::from("a"), &[], Duration::from_millis(200));
        assert_eq!(made, Err((Reason::Late, None)));
        assert!(began.elapsed() < LONG);
    }

    /// What it wrote can be the half of a text.
    #[test]
    fn a_tool_that_closes_its_output_and_goes_on_gives_nothing() {
        let mut silent = tool("a\n", "", 0);
        silent.program = Arc::new(Ended(None));
        let made = run(silent, &Rope::from("a\nb\n"), &[], LONG);
        assert_eq!(made, Err((Reason::Late, None)));
    }

    #[test]
    fn the_whole_text_goes_to_the_tool() {
        let (mut reader, writer) = std::io::pipe().expect("a pipe");
        let text = "line of a text\n".repeat(20_000);
        let mut echo = tool("x", "", 0);
        echo.input = Box::new(writer);
        let got = std::thread::spawn(move || {
            let mut got = String::new();
            std::io::Read::read_to_string(&mut reader, &mut got).expect("a text");
            got
        });
        assert_eq!(
            run(echo, &Rope::from(&*text), &[], LONG),
            Ok("x".to_owned())
        );
        assert_eq!(got.join().expect("read"), text);
    }

    /// What the tools say of a text with an error, each as it says it.
    const SAID: [(&str, &str, usize); 16] = [
        (
            "error: expected one of `.`, `;`, `?`, `}`, or an operator, found `let`\n --> <stdin>:3:5\n  |\n",
            "expected one of `.`, `;`, `?`, `}`, or an operator, found `let`",
            3,
        ),
        (
            "<standard input>:4:2: expected ';', found x\n",
            "<standard input>:4:2: expected ';', found x",
            4,
        ),
        (
            "\u{1B}[31m[error] \u{1B}[39mC:\\work\\a.ts: SyntaxError: ';' expected. (3:15)\n[error]   1 | let\n",
            "C:\\work\\a.ts: SyntaxError: ';' expected. (3:15)",
            3,
        ),
        (
            "error: cannot format -: Cannot parse for target version Python 3.13: 12:4: x = (\n",
            "cannot format -: Cannot parse for target version Python 3.13: 12:4: x = (",
            12,
        ),
        (
            "error: Failed to parse a.py:2:9: Expected ')'\n",
            "Failed to parse a.py:2:9: Expected ')'",
            2,
        ),
        (
            "a.sh:9:1: \"if <cond>\" must be followed by \"then\"\n",
            "a.sh:9:1: \"if <cond>\" must be followed by \"then\"",
            9,
        ),
        (
            "error: could not format from stdin: error parsing: unexpected token `x`. (starting from line 3, character 5 and ending on line 3, character 6)\n",
            "could not format from stdin: error parsing: unexpected token `x`. (starting from line 3, character 5 and ending on line 3, character 6)",
            3,
        ),
        (
            "\u{2577}\n\u{2502} Error: Invalid expression\n\u{2502} \n\u{2502}   on <stdin> line 7, in resource:\n",
            "Invalid expression",
            7,
        ),
        (
            "error: expected value\n  \u{250C}\u{2500} -:5:7\n",
            "expected value",
            5,
        ),
        (
            "Error ./a.cs - Failed to compile so was not formatted.\n  (6,2): error CS1002: ; expected\n",
            "Error ./a.cs - Failed to compile so was not formatted.",
            6,
        ),
        (
            "Could not format because the source could not be parsed:\n\nline 8, column 5 of stdin: Expected to find ';'.\n",
            "Could not format because the source could not be parsed:",
            8,
        ),
        (
            "PHP Parse error:  syntax error, unexpected identifier in - on line 11\n",
            "PHP Parse error:  syntax error, unexpected identifier in - on line 11",
            11,
        ),
        (
            "L:   3 | P:   5 |  PRS | Line 3: Found unparsable section\n",
            "L:   3 | P:   5 |  PRS | Line 3: Found unparsable section",
            3,
        ),
        (
            "<stdin>:10:1: error: expected '}'\n",
            "<stdin>:10:1: error: expected '}'",
            10,
        ),
        ("ERROR: fatal: x at 5:6\n", "x at 5:6", 5),
        ("see (14:2)", "see (14:2)", 14),
    ];

    #[test]
    fn the_words_of_the_tools_are_understood() {
        assert_eq!(line_in("L:   3 | P:   5 |  PRS"), Some(3));
        for (said, words, line) in SAID {
            assert_eq!(first_words(said).as_deref(), Some(words));
            assert_eq!(line_in(said), Some(line), "{said}");
        }
        for said in [
            "",
            "\n--\n",
            "at 12:30:45 nothing",
            "version 3.13.1",
            "port 8080: none",
            "1.2:3.4",
        ] {
            assert_eq!(line_in(said), None, "{said}");
        }
        assert_eq!(first_words("\n --- \n"), None);
        let long = first_words(&"word ".repeat(100)).expect("words");
        assert!(long.ends_with('\u{2026}') && long.chars().count() <= 241);
    }

    #[test]
    fn the_path_of_the_file_is_left_out() {
        let file = std::path::Path::new("/work").join("a.ts");
        let path = file.display();
        let of = |words: &str| Reason::Said(words.to_owned()).about(&file);
        let said = |words: &str| Reason::Said(words.to_owned());
        assert_eq!(of(&format!("{path}: no (3:15)")), said("no (3:15)"));
        assert_eq!(of("/work/a.ts:3:15 no"), said("a.ts:3:15 no"));
        assert_eq!(of(&format!("in {path}: no")), said("in a.ts: no"));
        assert_eq!(Reason::Late.about(&file), Reason::Late);
        assert_eq!(said("no: x").about(std::path::Path::new("")), said("no: x"));
    }

    #[test]
    fn every_reason_has_words_in_both_languages() {
        for (reason, english, german) in [
            (Reason::Said("no".into()), "Ruff: no", "Ruff: no"),
            (
                Reason::Code(2),
                "Ruff exited with code 2.",
                "Ruff wurde mit Exitcode 2 beendet.",
            ),
            (
                Reason::Nothing,
                "Ruff returned no output.",
                "Ruff hat keine Ausgabe geliefert.",
            ),
            (
                Reason::Late,
                "Ruff timed out.",
                "Zeitüberschreitung bei Ruff.",
            ),
            (
                Reason::Large,
                "The file is too large",
                "Die Datei ist zu gross",
            ),
            (
                Reason::NotStarted(crate::system_error::SystemError::Missing),
                "Ruff could not be started:",
                "Ruff konnte nicht gestartet werden:",
            ),
        ] {
            assert!(reason.text("Ruff", Language::English).starts_with(english));
            assert!(
                reason
                    .text("Ruff", Language::SwissGerman)
                    .starts_with(german)
            );
        }
    }
}
