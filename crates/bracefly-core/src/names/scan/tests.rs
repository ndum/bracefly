use std::path::Path;

use super::{Kind, scan_in};
use crate::lang::Language;
use crate::lex::Limits;
use crate::rope::Rope;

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
