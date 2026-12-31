//! Writes the test file of the skeleton.
//!
//! The file holds code-like lines in the style of TypeScript, the same on
//! every run, with now and then a comment in non-ASCII text that every font
//! for code covers (umlauts, accents, guillemets, currency signs).
//!
//! Usage:
//!
//! ```text
//! cargo run -p bracefly-core --example gen_test_file -- [PATH] [LINES] [--crlf]
//! ```
//!
//! Without arguments it writes `target/testdata/large-100000.txt` with
//! 100,000 lines and LF line endings.

use std::fs;
use std::io::{self, BufWriter, Write};
use std::path::PathBuf;
use std::process::ExitCode;

const DEFAULT_LINES: usize = 100_000;

const NOUNS: &[&str] = &[
    "buffer",
    "cache",
    "cursor",
    "document",
    "event",
    "field",
    "file",
    "folder",
    "frame",
    "index",
    "line",
    "list",
    "node",
    "offset",
    "option",
    "range",
    "result",
    "row",
    "scope",
    "selection",
    "setting",
    "state",
    "symbol",
    "token",
    "tree",
    "window",
];
const VERBS: &[&str] = &[
    "apply", "check", "find", "format", "load", "open", "read", "render", "resolve", "scroll",
    "select", "sort", "split", "write",
];
const ADJECTIVES: &[&str] = &[
    "active", "current", "first", "last", "new", "old", "previous", "selected",
];
const NON_ASCII: &[&str] = &[
    "Grösse der Änderung prüfen",
    "«Zitat» und ‹inneres Zitat›",
    "Preis in € oder £, nicht in ¥",
    "café, naïve, façade, señor",
    "Übersicht über die Ölstände",
    "Straße, Maß und Fuß",
];

/// A xorshift64* generator, so that every run writes the same file without an
/// outside crate.
struct Rng(u64);

impl Rng {
    const fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        // The modulo bias is irrelevant for test data.
        usize::try_from(self.next() % n as u64).unwrap_or(0)
    }

    fn pick(&mut self, items: &[&'static str]) -> &'static str {
        items[self.below(items.len())]
    }
}

fn capitalised(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// One line of code-like text, without its line ending.
fn line(rng: &mut Rng) -> String {
    let indent = " ".repeat(2 * rng.below(7));
    let noun = rng.pick(NOUNS);
    let other = rng.pick(NOUNS);
    let verb = rng.pick(VERBS);
    let adjective = rng.pick(ADJECTIVES);
    let body = match rng.below(20) {
        0 | 1 => String::new(),
        2 => format!("// {}", rng.pick(NON_ASCII)),
        3 | 4 => {
            let words: Vec<&str> = (0..2 + rng.below(6))
                .map(|i| {
                    if i % 2 == 0 {
                        rng.pick(VERBS)
                    } else {
                        rng.pick(NOUNS)
                    }
                })
                .collect();
            format!("// {}", words.join(" "))
        }
        5 | 6 => format!(
            "let {noun}{} = \"{adjective} {noun} {other}\";",
            capitalised(other)
        ),
        7 => format!(
            "const {adjective}{} = {verb}{}({noun}, {});",
            capitalised(other),
            capitalised(noun),
            rng.below(256)
        ),
        8 | 9 => format!("if ({noun}.length >= {}) {{", rng.below(100)),
        10 => format!(
            "export function {verb}{}({noun}: {}): void {{",
            capitalised(other),
            capitalised(noun)
        ),
        11 | 12 => format!("return {noun}.{verb}({adjective}{});", capitalised(other)),
        13 => format!(
            "{noun}.{other} = [{}, {}, {}];",
            rng.below(100),
            rng.below(100),
            rng.below(100)
        ),
        14 | 15 => "}".to_owned(),
        16 => "} else {".to_owned(),
        _ => format!(
            "{verb}{}({noun}, {adjective}{});",
            capitalised(noun),
            capitalised(other)
        ),
    };
    if body.is_empty() {
        body
    } else {
        indent + &body
    }
}

fn write_file(path: &PathBuf, lines: usize, ending: &str) -> io::Result<u64> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut out = BufWriter::new(fs::File::create(path)?);
    let mut rng = Rng(0x6E64_752D_6564_6974);
    let mut bytes = 0u64;
    let header = format!("Bracefly test file, version 1, {lines} lines");
    for index in 0..lines {
        let text = if index == 0 {
            header.clone()
        } else {
            line(&mut rng)
        };
        out.write_all(text.as_bytes())?;
        out.write_all(ending.as_bytes())?;
        bytes += (text.len() + ending.len()) as u64;
    }
    out.flush()?;
    Ok(bytes)
}

fn main() -> ExitCode {
    let mut path = PathBuf::from("target/testdata/large-100000.txt");
    let mut lines = DEFAULT_LINES;
    let mut ending = "\n";
    let mut positional = 0;
    for argument in std::env::args().skip(1) {
        if argument == "--crlf" {
            ending = "\r\n";
            continue;
        }
        match positional {
            0 => path = PathBuf::from(&argument),
            1 => match argument.parse() {
                Ok(count) if count > 0 => lines = count,
                _ => {
                    eprintln!("LINES must be a positive number, not {argument:?}");
                    return ExitCode::from(2);
                }
            },
            _ => {
                eprintln!("usage: gen_test_file [PATH] [LINES] [--crlf]");
                return ExitCode::from(2);
            }
        }
        positional += 1;
    }
    match write_file(&path, lines, ending) {
        Ok(bytes) => {
            println!("wrote {lines} lines, {bytes} bytes, to {}", path.display());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("cannot write {}: {error}", path.display());
            ExitCode::FAILURE
        }
    }
}
