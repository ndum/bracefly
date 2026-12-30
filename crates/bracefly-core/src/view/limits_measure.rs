//! A measurement of the limits of the highlighting, run by hand in a release
//! build:
//!
//! ```text
//! cargo test --release -p bracefly-core --lib measure_the_limits -- --ignored --nocapture
//! ```
//!
//! For each language, its reference sample repeated to just under 20 MB is
//! shown in a text view of 1920 × 1080 pixels: the first frame at the top,
//! the first frame at the end after Ctrl+End (every line lexed), a key typed
//! at line 10 with the next frame, a comment or string opened at line 10
//! that changes the state of every line after it, with the frame there and
//! the first frame at the end again, the memory of the line states and the
//! number of distinct states. Then
//! a screen of minified JavaScript and JSON in lines of 19,999 characters,
//! which are lexed, and of 20,000, which are not, and a text above 20 MB,
//! which is not lexed.
//!
//! Under test the rope has chunks of 64 bytes, so these are not the times of
//! the program. A copy of the project whose tests have the sizes of the
//! program gives those.

use std::time::{Duration, Instant};

use super::TextView;
use super::tests::TestPlatform;
use crate::frame::{FontMetrics, TextFont, Viewport};
use crate::lang::Language;
use crate::lex::Limits;
use crate::rope::Rope;
use crate::ui::{App, Event, Key, Modifiers};

/// A window of 1920 × 1080 pixels with the font of the test viewport.
fn screen() -> Viewport {
    let font = FontMetrics {
        size: 13.0,
        cell_width: 8.0,
        line_height: 16.0,
        ascent: 12.0,
        height: 15.0,
        widths: None,
        is_bold: false,
    };
    Viewport {
        width: 1920,
        height: 1080,
        scale: 1.0,
        text: font,
        text_font: TextFont::Chosen,
        terminal: font,
        terminal_font: TextFont::Chosen,
        interface: font,
        has_ligatures: false,
        appearance: crate::theme::Appearance::Dark,
        chrome: crate::frame::Chrome::default(),
        is_maximized: None,
        describes: false,
    }
}

/// The time `action` takes.
fn timed(action: impl FnOnce()) -> Duration {
    let start = Instant::now();
    action();
    start.elapsed()
}

/// Milliseconds with two places.
fn ms(duration: Duration) -> String {
    format!("{:.2}", duration.as_secs_f64() * 1000.0)
}

/// A view of `text` in `language`.
fn view_of(text: &str, language: Language) -> TextView {
    let mut view = TextView::new(Rope::from(text));
    view.choose_language(language);
    view
}

/// Sends `event` to `view`.
fn send(view: &mut TextView, event: &Event) {
    view.handle(event, &screen(), &mut TestPlatform::default());
}

/// Ctrl with `key`.
fn control(key: Key) -> Event {
    Event::Key {
        key,
        modifiers: Modifiers {
            control: true,
            ..Modifiers::default()
        },
    }
}

/// The sample of `name` repeated to just under `size` bytes.
fn repeated(name: &str, size: usize) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/lexer-samples")
        .join(name);
    let sample = std::fs::read_to_string(path).expect("the sample can be read");
    let sample = if sample.ends_with('\n') {
        sample
    } else {
        format!("{sample}\n")
    };
    sample.repeat(size / sample.len())
}

#[test]
#[ignore = "a measurement, run by hand in a release build"]
fn measure_the_limits_of_q114() {
    let cases = [
        ("sample.jsx", Language::JavaScript, "/*"),
        ("sample.ts", Language::TypeScript, "/*"),
        ("sample.tsx", Language::Tsx, "/*"),
        ("sample.rs", Language::Rust, "/*"),
        ("sample.json", Language::Json, "/*"),
        ("sample.yaml", Language::Yaml, "\""),
        ("sample.toml", Language::Toml, "\"\"\""),
        ("sample.css", Language::Css, "/*"),
        ("sample.html", Language::Html, "<!--"),
        ("sample.md", Language::Markdown, "<!--"),
        ("sample.sh", Language::Shell, "'"),
        ("sample.py", Language::Python, "\"\"\""),
        ("sample.java", Language::Java, "/*"),
        ("sample.c", Language::C, "/*"),
        ("sample.cpp", Language::Cpp, "/*"),
        ("sample.cs", Language::CSharp, "/*"),
        ("sample.go", Language::Go, "/*"),
        ("sample.php", Language::Php, "/*"),
        ("sample.sql", Language::Sql, "/*"),
        ("sample.kt", Language::Kotlin, "/*"),
        ("sample.swift", Language::Swift, "/*"),
        ("sample.rb", Language::Ruby, "\""),
        ("sample.r", Language::R, "\""),
        ("sample.dart", Language::Dart, "/*"),
        ("sample.lua", Language::Lua, "--[["),
        ("sample.gradle", Language::Groovy, "/*"),
        ("sample.ps1", Language::PowerShell, "<#"),
        ("sample.tf", Language::Hcl, "/*"),
        ("sample.scss", Language::Scss, "/*"),
        ("sample.less", Language::Less, "/*"),
        ("sample.xml", Language::Xml, "<!--"),
        ("sample.ini", Language::Ini, "#"),
        ("sample.dockerfile", Language::Dockerfile, "#"),
        ("sample.mk", Language::Makefile, "#"),
    ];
    let limits = Limits::default();
    println!(
        "language     MB    lines  top ms  end ms  end2 ms  key ms  open ms  end3 ms  states MB  distinct"
    );
    for (name, language, opener) in cases {
        let text = repeated(name, limits.text - 1024);
        let mut view = view_of(&text, language);
        let lines = view.text.len_lines();
        let top = timed(|| {
            view.frame(&screen());
        });
        send(&mut view, &control(Key::End));
        let end = timed(|| {
            view.frame(&screen());
        });
        let end_again = timed(|| {
            view.frame(&screen());
        });
        send(&mut view, &control(Key::Home));
        for _ in 0..10 {
            send(
                &mut view,
                &Event::Key {
                    key: Key::Down,
                    modifiers: Modifiers::default(),
                },
            );
        }
        view.frame(&screen());
        let key = timed(|| {
            send(&mut view, &Event::Text("x".to_owned()));
            view.frame(&screen());
        });
        let open = timed(|| {
            send(&mut view, &Event::Text(opener.to_owned()));
            view.frame(&screen());
        });
        send(&mut view, &control(Key::End));
        let end_after = timed(|| {
            view.frame(&screen());
        });
        let (states, distinct) = view.highlight.memory();
        println!(
            "{:<11} {:>5.1} {:>8} {:>7} {:>7} {:>8} {:>7} {:>8} {:>8} {:>10.1} {:>9}",
            language.id(),
            text.len() as f64 / 1e6,
            lines,
            ms(top),
            ms(end),
            ms(end_again),
            ms(key),
            ms(open),
            ms(end_after),
            states as f64 / 1e6,
            distinct,
        );
    }
    // A screen of minified JavaScript and JSON: lines at the limit of their
    // length, which are lexed, and just above it, which are not.
    let script: String = (0..2_000)
        .map(|n| {
            format!("function f{n}(a){{return a/2+`x${{a}}`}};const o{n}={{k:\"v\",n:1.5e3}};")
        })
        .collect();
    let data: String = (0..2_000)
        .map(|n| format!("{{\"key{n}\":\"value {n}\",\"number\":{n}.5,\"list\":[true,null]}},"))
        .collect();
    for (source, language) in [(script, Language::JavaScript), (data, Language::Json)] {
        for length in [limits.line, limits.line + 1] {
            let line: String = source.chars().take(length).collect();
            let text = format!("{line}\n").repeat(300);
            let mut view = view_of(&text, language);
            let first = timed(|| {
                view.frame(&screen());
            });
            let again = timed(|| {
                view.frame(&screen());
            });
            println!(
                "{}, lines of {length} characters: first frame {} ms, next frame {} ms",
                language.id(),
                ms(first),
                ms(again)
            );
        }
    }
    // Above the size limit nothing is lexed.
    let text = repeated("sample.jsx", limits.text + 64 * 1024);
    let mut view = view_of(&text, Language::JavaScript);
    send(&mut view, &control(Key::End));
    let end = timed(|| {
        view.frame(&screen());
    });
    println!(
        "{:.1} MB, above the limit: frame at the end {} ms",
        text.len() as f64 / 1e6,
        ms(end)
    );
}
