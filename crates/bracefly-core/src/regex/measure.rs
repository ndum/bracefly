//! A measurement of the engine, run by hand in a release build:
//!
//! ```text
//! cargo test --release -p bracefly-core --lib measure_the_regex_engine -- --ignored --nocapture
//! ```
//!
//! The text is the reference samples of the lexers, those of all languages one
//! after the other, repeated to just under 20 MB, searched as one string and as
//! chunks of at most 1 KB, the leaves of a rope in the program; the rope of the
//! test build has leaves of 64 bytes and would not show what the program does.
//! For each pattern: the time to compile it, the time to find every match from
//! the start to the end, the number of matches and the speed, then the same
//! search with the Pike VM alone on the first two megabytes, which shows what
//! the lazy DFA gains. A plain literal is also counted with the standard
//! library's `str::matches` for comparison.

use std::time::{Duration, Instant};

use super::{Haystack, Options, Regex};

/// The samples of all languages repeated to just under `size` bytes.
fn samples(size: usize) -> String {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/lexer-samples");
    let mut all = String::new();
    for name in [
        "sample.jsx",
        "sample.ts",
        "sample.tsx",
        "sample.rs",
        "sample.json",
        "sample.yaml",
        "sample.toml",
        "sample.css",
        "sample.html",
        "sample.md",
        "sample.sh",
    ] {
        let sample = std::fs::read_to_string(folder.join(name)).expect("the sample can be read");
        all.push_str(&sample);
        if !sample.ends_with('\n') {
            all.push('\n');
        }
    }
    all.repeat(size / all.len())
}

/// `text` cut into chunks of at most `size` bytes at character boundaries,
/// as a rope holds it.
fn chunked(text: &str, size: usize) -> Vec<&str> {
    let mut chunks = Vec::new();
    let mut rest = text;
    while rest.len() > size {
        let mut cut = size;
        while !rest.is_char_boundary(cut) {
            cut -= 1;
        }
        let (chunk, tail) = rest.split_at(cut);
        chunks.push(chunk);
        rest = tail;
    }
    chunks.push(rest);
    chunks
}

fn timed<T>(action: impl FnOnce() -> T) -> (T, Duration) {
    let start = Instant::now();
    let value = action();
    (value, start.elapsed())
}

fn ms(duration: Duration) -> String {
    format!("{:.2}", duration.as_secs_f64() * 1000.0)
}

fn speed(bytes: usize, duration: Duration) -> String {
    format!("{:.0}", bytes as f64 / duration.as_secs_f64() / 1_000_000.0)
}

#[test]
#[ignore = "a measurement, run by hand in a release build"]
fn measure_the_regex_engine() {
    let (_, classes) = timed(|| super::charset::words().ranges().len());
    let (_, pairs) = timed(|| super::charset::case_pairs().len());
    println!(
        "first use: the classes \\d \\s \\w {} ms, the pairs of cases {} ms",
        ms(classes),
        ms(pairs)
    );
    let text = samples(20 * 1024 * 1024 - 1);
    let chunks = chunked(&text, 1024);
    let slow_size = text[..2_000_000]
        .rfind('\n')
        .map_or(2_000_000, |line| line + 1);
    let slow_text = &text[..slow_size];
    println!(
        "text: {} bytes, {} lines, {} chunks; the Pike VM alone on the first {} bytes",
        text.len(),
        text.lines().count(),
        chunks.len(),
        slow_size
    );
    let literal = Options {
        literal: true,
        ..Options::default()
    };
    let literal_no_case = Options {
        literal: true,
        ignore_case: true,
        ..Options::default()
    };
    let words = Options {
        whole_words: true,
        ..Options::default()
    };
    let cases: [(&str, Options); 16] = [
        ("function", literal),
        ("function", literal_no_case),
        ("zqxj", literal),
        ("TODO", words),
        ("\\w+", Options::default()),
        ("fn\\s+\\w+", Options::default()),
        ("(\\w+)\\s*=\\s*(\\d+)", Options::default()),
        ("\\b[A-Z][a-z]+\\b", Options::default()),
        (";$", Options::default()),
        ("^\\s*$", Options::default()),
        ("(?i)error|warning|fail", Options::default()),
        ("x\\d{5}y", Options::default()),
        ("(a|b)*c", Options::default()),
        (".*;", Options::default()),
        ("[^\\x00-\\x7F]+", Options::default()),
        ("\"[^\"]*\"", Options::default()),
    ];
    println!(
        "{:<26} {:>8} {:>9} {:>9} {:>7} {:>9} {:>7} {:>9}",
        "pattern", "compile", "matches", "string", "MB/s", "chunks", "MB/s", "Pike MB/s"
    );
    for (pattern, options) in cases {
        let (regex, compile) = timed(|| Regex::with_options(pattern, options).expect("valid"));
        let haystack = Haystack::new(&text);
        let mut cache = regex.cache();
        let (count, whole) = timed(|| regex.find_iter(&mut cache, &haystack).count());
        let states = (
            cache.forward.states(),
            cache.reverse.states(),
            cache.gave_up,
        );
        let pieces = Haystack::from_chunks(chunks.iter().copied());
        let mut cache = regex.cache();
        let (pieces_count, in_chunks) = timed(|| regex.find_iter(&mut cache, &pieces).count());
        assert_eq!(count, pieces_count, "{pattern}");
        let slow_haystack = Haystack::new(slow_text);
        let mut slow_cache = regex.cache();
        let (_, slow) = timed(|| {
            let mut position = 0;
            let mut found = 0;
            while let Some(range) = regex.find_slow(&mut slow_cache, &slow_haystack, position) {
                found += 1;
                position = if range.is_empty() {
                    range.end
                        + slow_text[range.end..]
                            .chars()
                            .next()
                            .map_or(1, char::len_utf8)
                } else {
                    range.end
                };
                if position > slow_text.len() {
                    break;
                }
            }
            found
        });
        let label = if options.literal {
            format!(
                "{pattern} (literal{})",
                if options.ignore_case { ", no case" } else { "" }
            )
        } else if options.whole_words {
            format!("{pattern} (whole words)")
        } else {
            pattern.to_owned()
        };
        println!(
            "{:<26} {:>8} {:>9} {:>9} {:>7} {:>9} {:>7} {:>9}   DFA states {} + {}{}",
            label,
            ms(compile),
            count,
            ms(whole),
            speed(text.len(), whole),
            ms(in_chunks),
            speed(text.len(), in_chunks),
            speed(slow_text.len(), slow),
            states.0,
            states.1,
            if states.2 { ", gave up" } else { "" },
        );
    }
    let accented = text.replace('a', "ä").replace('e', "é");
    let accented_chunks = chunked(&accented, 1024);
    println!(
        "the same text with every a as ä and every e as é: {} bytes",
        accented.len()
    );
    for pattern in ["\\w+", "fünction", "(?i)érror|wärning", "[^\\x00-\\x7F]+"] {
        let regex = Regex::new(pattern).expect("valid");
        let haystack = Haystack::from_chunks(accented_chunks.iter().copied());
        let mut cache = regex.cache();
        let (count, time) = timed(|| regex.find_iter(&mut cache, &haystack).count());
        println!(
            "{:<26} {:>9} matches in {:>8} ms in chunks of 1 KB, {:>5} MB/s",
            pattern,
            count,
            ms(time),
            speed(accented.len(), time)
        );
    }
    let (count, std_time) = timed(|| text.matches("function").count());
    println!(
        "str::matches(\"function\"): {count} matches in {} ms, {} MB/s",
        ms(std_time),
        speed(text.len(), std_time)
    );
}
