use std::path::Path;

use super::{Kind, LONGEST, scan_in};
use crate::lang::Language;
use crate::lex::Limits;
use crate::rope::Rope;

/// A line can have a thousand names of one long type, and a type a thousand fields.
#[test]
fn what_is_kept_of_a_name_has_an_end() {
    let long = "a".repeat(3_000);
    let half = &long[..1_200];
    for (language, text) in [
        (
            Language::Java,
            format!("X<{long}> {}b;\n", "a, ".repeat(300)).repeat(20),
        ),
        (
            Language::Go,
            format!("var {}b {long}\n", "a, ".repeat(300)).repeat(20),
        ),
        (
            Language::TypeScript,
            format!("class {long} {{\n{}}}\n", "  a: b;\n".repeat(500)),
        ),
        (
            Language::Rust,
            format!("fn {half}(a: {half}) -> {half} {{\n}}\n").repeat(20),
        ),
    ] {
        let found = scan_in(
            &Rope::from(text.as_str()),
            (language, language),
            Limits::default(),
            None,
        );
        assert!(found.names.len() > 15, "{language:?} {}", found.names.len());
        for own in &found.names {
            for text in [&own.name, &own.owner, &own.takes, &own.gives] {
                assert!(
                    text.len() <= LONGEST + "\u{2026})".len(),
                    "{language:?} {} {}",
                    own.name,
                    text.len()
                );
            }
        }
    }
}

/// Measures how long files take whose lines have one thing again and again, and two of them.
/// It runs as the measure of the lexers does.
#[test]
#[ignore = "it measures"]
fn how_long_the_names_of_long_lines_take() {
    use crate::lex::long_line_tests::{ALL, long, piece};
    let languages = crate::lang::BUILT_IN.into_iter();
    let languages = languages.filter(|language| crate::names::has_names(*language));
    std::thread::scope(|scope| {
        for language in languages {
            scope.spawn(move || {
                let time = |first: usize, second: usize, lines: usize| {
                    let line = long(piece(first), 9_900) + &long(piece(second), 9_900) + "\n";
                    let text = Rope::from(line.repeat(lines).as_str());
                    let begun = std::time::Instant::now();
                    scan_in(&text, (language, language), Limits::default(), Some(lines));
                    begun.elapsed().as_secs_f64() * 1_000.0
                };
                let mut found = Vec::new();
                for first in 0..ALL {
                    for second in 0..ALL {
                        let taken = time(first, second, 1);
                        if taken > 2.0 {
                            let whole = time(first, second, 25);
                            found.push((whole, taken, piece(first), piece(second)));
                        }
                    }
                }
                found.sort_by(|(one, ..), (other, ..)| other.total_cmp(one));
                for (whole, taken, first, second) in found.iter().take(12) {
                    println!("{whole:8.1} ms for 25 lines, {taken:6.2} for one: {language:?} {first:?} {second:?}");
                }
            });
        }
    });
}

/// What a value begins with alone can have another type than the whole.
#[test]
fn a_long_value_counts_without_its_texts_or_not_at_all() {
    let of = |inner: &str| {
        let text = format!("const v = made({inner}).other(\"x\");\n");
        defined(Language::TypeScript, &text).remove(0)
    };
    assert_eq!(of("\"a\""), "var v -> =made(\"a\").other(\"x\")");
    let long = "a (b) ".repeat(200);
    let texts = format!("`{long}`, '\\'{long}'");
    assert_eq!(of(&texts), "var v -> =made(``, '').other(\"\")");
    assert_eq!(of(&"a.".repeat(400)), "var v");
}

/// Pictures and the like often stand in a text as a single long string.
#[test]
fn a_name_with_a_long_text_counts() {
    let long = "a b(c)".repeat(2_000);
    let text = format!("export const LOGO = \"{long}\";\nconst other = 1;\n");
    let found = defined(Language::TypeScript, &text);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0], "const LOGO -> =\"\"");
    // A line of very many pieces was made by a tool, and nobody reads it.
    let text = format!(
        "const LOGO = [{}];\nconst other = 1;\n",
        "a, ".repeat(2_000)
    );
    assert_eq!(defined(Language::TypeScript, &text).len(), 1);
}

/// What `text` defines, a line for each name.
fn defined(language: Language, text: &str) -> Vec<String> {
    let found = scan_in(
        &Rope::from(text),
        (language, language),
        Limits::default(),
        None,
    );
    { found.names.iter() }
        .map(|own| {
            let kind = match own.kind {
                Kind::Function => "fn",
                Kind::Type => "type",
                Kind::Field => "field",
                Kind::Constant => "const",
                Kind::Variable => "var",
                Kind::Module => "mod",
                Kind::More => "more",
            };
            let dot = if own.owner.is_empty() { "" } else { "." };
            let marks = match (own.is_static, own.is_shut) {
                (false, false) => "",
                (true, false) => "static ",
                (false, true) => "shut ",
                (true, true) => "shut static ",
            };
            let gives = if own.gives.is_empty() {
                String::new()
            } else {
                format!(" -> {}", own.gives)
            };
            format!(
                "{marks}{kind} {}{dot}{}{}{gives}",
                own.owner, own.name, own.takes
            )
        })
        .collect()
}

/// A text of the folder `samples`, with the names that it defines in a list beside it.
macro_rules! sample {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!("samples/", $name)),
            include_str!(concat!("samples/", $name, ".names")),
        )
    };
}

const SAMPLES: &[(&str, &str, &str)] = &[
    sample!("c.c"),
    sample!("cpp.cpp"),
    sample!("csharp.cs"),
    sample!("dart.dart"),
    sample!("go.go"),
    sample!("groovy.groovy"),
    sample!("java.java"),
    sample!("javascript.js"),
    sample!("kotlin.kt"),
    sample!("lua.lua"),
    sample!("objective_c.m"),
    sample!("php.php"),
    sample!("powershell.ps1"),
    sample!("python.py"),
    sample!("r.r"),
    sample!("ruby.rb"),
    sample!("rust.rs"),
    sample!("scala.scala"),
    sample!("shell.sh"),
    sample!("swift.swift"),
    sample!("typescript.ts"),
    sample!("zig.zig"),
];

/// With `BRACEFLY_WRITE_SAMPLES` the lists are written anew, to be looked through.
#[test]
fn each_language_says_what_it_defines() {
    for (name, text, expected) in SAMPLES {
        let language = Language::detect(Path::new(name), "");
        let found = defined(language, &text.replace('\r', "")).join("\n") + "\n";
        if std::env::var_os("BRACEFLY_WRITE_SAMPLES").is_some() {
            let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/src/names/scan/samples");
            let path = Path::new(folder).join(format!("{name}.names"));
            std::fs::write(path, found).expect("a list");
            continue;
        }
        assert_eq!(found, expected.replace('\r', ""), "{name}");
    }
}

/// The variables that count in `text` at the line with a `§`, each with its type.
fn variables(language: Language, text: &str) -> String {
    let line = text.lines().position(|line| line.contains('§'));
    let text = Rope::from(text.replace('§', "").as_str());
    let found = scan_in(&text, (language, language), Limits::default(), line);
    let row = |own: &super::Local| format!("{} {}", own.name, own.gives);
    let rows: Vec<String> = found.locals.iter().map(row).collect();
    rows.iter()
        .map(|row| row.trim_end())
        .collect::<Vec<_>>()
        .join(", ")
}

#[test]
fn a_variable_counts_in_its_function() {
    let rust = "fn far(first: &Point, second: &mut Boat) {\n    let third = 1;\n}\n\n\
                fn main(own: &'a mut Harbor) {\n    let all = 3;\n    a§\n}\n\n\
                fn other(last: i32) {}\n";
    assert_eq!(
        variables(Language::Rust, rust),
        "own &'a mut Harbor, all =3"
    );
    let inner = "function outer(a, { b }) {\n  const c = 1;\n  function inner(d) {\n    \
                 const e = 2;\n  }\n  b§\n}\n";
    assert_eq!(variables(Language::JavaScript, inner), "a, b, c =1");
    let script = "def area(width, *height):\n    return width\n\nsize = area(2, 3)\ns§\n";
    assert_eq!(variables(Language::Python, script), "size =area(2, 3)");
    // Neither the lines of the preprocessor nor a label end a function.
    let c = "int open(struct boat *own, int count)\n{\n    int found = 0;\n#ifdef MORE\n    \
             int more = 1;\n#endif\n    goto out;\nout:\n    f§\n}\n";
    let all = "own struct boat *, count int, found int, more int";
    assert_eq!(variables(Language::C, c), all);
}

#[test]
#[ignore = "reads the files of a folder"]
fn read_a_folder() {
    let root = std::path::PathBuf::from(std::env::var("FOLDER").expect("a folder"));
    let (files, _) = crate::walk::files(&root, false, 100_000);
    let (mut bytes, mut names, mut count) = (0, 0, 0);
    let mut text_of_names = 0;
    let mut time = std::time::Duration::ZERO;
    let mut slowest = (std::time::Duration::ZERO, String::new());
    for file in files {
        let path = root.join(&file);
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let language = Language::detect(&path, text.lines().next().unwrap_or_default());
        if language.definition().outline != crate::outline::Style::Code || text.len() > 1 << 20 {
            continue;
        }
        let rope = Rope::from(text.as_str());
        if std::env::var_os("TELL").is_some() {
            eprintln!("NOW {file}");
        }
        let begun = std::time::Instant::now();
        let found = scan_in(&rope, (language, language), Limits::default(), None);
        let own = begun.elapsed();
        time += own;
        if own > slowest.0 {
            slowest = (own, file);
        }
        count += 1;
        bytes += text.len();
        names += found.names.len();
        text_of_names += found
            .names
            .iter()
            .map(|own| own.name.len() + own.owner.len() + own.takes.len() + own.gives.len() + 80)
            .sum::<usize>();
        let half = rope.len_lines() / 2;
        let _ = scan_in(&rope, (language, language), Limits::default(), Some(half));
    }
    println!(
        "{count} files, {} KB, {names} names, {} KB of them, {time:?}, slowest {slowest:?}",
        bytes / 1024,
        text_of_names / 1024
    );
}
