//! The lexers against reference files: every sample in `tests/lexer-samples/`
//! is lexed line by line in the language its name gives, and the kinds of its
//! characters must match the file next to it with `.kinds` appended. That file
//! shows each line of the sample with the kinds below it, one letter per
//! character: c comment, k keyword, s string, n number, p property, f function,
//! m metadata, y type, l call, a space for plain text.
//!
//! `BRACEFLY_LEXER_BLESS=1 cargo test --test lexer_samples` writes the `.kinds`
//! files anew; review them before committing.

use std::path::Path;

use bracefly_core::lang::{BUILT_IN, Language};
use bracefly_core::lex::{State, Token, lex_line};
use bracefly_core::theme::TokenKind;

/// The kinds of `line`'s characters, a letter each, plain text as spaces,
/// without the spaces at the end.
fn kinds(tokens: &[Token], line: &str) -> String {
    let mut out = String::new();
    let mut kind = TokenKind::Text;
    let mut next = 0;
    for (at, _) in line.char_indices() {
        while next < tokens.len() && tokens[next].start <= at {
            kind = tokens[next].kind;
            next += 1;
        }
        out.push(match kind {
            TokenKind::Text => ' ',
            TokenKind::Comment => 'c',
            TokenKind::Keyword => 'k',
            TokenKind::String => 's',
            TokenKind::Number => 'n',
            TokenKind::Property => 'p',
            TokenKind::Function => 'f',
            TokenKind::Metadata => 'm',
            TokenKind::Type => 'y',
            TokenKind::Call => 'l',
        });
    }
    out.trim_end().to_owned()
}

/// The sample and the kinds of its lines, interleaved.
fn lexed(path: &Path) -> String {
    let text = std::fs::read_to_string(path).expect("the sample can be read");
    let first = text.lines().next().unwrap_or("");
    let language = Language::detect(path, first);
    let mut state = State::default();
    let mut out = format!("language: {}\n", language.id());
    for line in text.lines() {
        let mut tokens = Vec::new();
        lex_line(language, line, &mut state, &mut tokens);
        out.push_str(line);
        out.push('\n');
        out.push_str(&kinds(&tokens, line));
        out.push('\n');
    }
    out
}

#[test]
fn every_sample_matches_its_reference() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/lexer-samples");
    let bless = std::env::var_os("BRACEFLY_LEXER_BLESS").is_some();
    let mut samples: Vec<_> = std::fs::read_dir(&folder)
        .expect("the samples can be listed")
        .map(|entry| entry.expect("an entry").path())
        .filter(|path| {
            path.extension()
                .is_none_or(|extension| extension != "kinds")
        })
        .collect();
    samples.sort();
    assert!(!samples.is_empty());
    let mut failed = Vec::new();
    for sample in samples {
        let actual = lexed(&sample);
        let mut reference = sample.clone().into_os_string();
        reference.push(".kinds");
        if bless {
            std::fs::write(&reference, &actual).expect("the reference can be written");
            continue;
        }
        let expected = std::fs::read_to_string(&reference)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        if actual != expected {
            eprintln!("--- {} ---\n{actual}", sample.display());
            failed.push(sample);
        }
    }
    assert!(
        failed.is_empty(),
        "samples that differ from their reference: {failed:?}"
    );
}

#[test]
fn every_language_with_colours_has_a_sample() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/lexer-samples");
    let entries = std::fs::read_dir(&folder).expect("the samples can be listed");
    let seen: Vec<Language> = entries
        .map(|entry| Language::detect(&entry.expect("an entry").path(), ""))
        .collect();
    for language in BUILT_IN.into_iter().filter(|own| own.has_lexer()) {
        assert!(seen.contains(&language), "{} has no sample", language.id());
    }
}
