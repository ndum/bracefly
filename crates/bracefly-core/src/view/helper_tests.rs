//! Tests of the helpers: closing quotes by the language and the tokens, the
//! matching bracket by the tokens, indentation on Enter and when a block ends,
//! the comment commands, and Extend and Shrink Selection, with what happens
//! without tokens.

use super::TextView;
use super::tests::{command, press, typed};
use crate::lang::Language;
use crate::rope::Rope;
use crate::ui::{Command, Key};

/// The mark of the cursor in the texts of these tests.
const CURSOR: char = '‸';
/// The mark of the other end of a selection.
const ANCHOR: char = '¦';

/// A view of `marked` in `language`, with the cursor where `‸` stands and
/// the selection from `¦`, the marks taken out.
pub(super) fn view(language: Language, marked: &str) -> TextView {
    let mut cursor = None;
    let mut anchor = None;
    let mut text = String::new();
    for character in marked.chars() {
        match character {
            CURSOR => cursor = Some(text.len()),
            ANCHOR => anchor = Some(text.len()),
            _ => text.push(character),
        }
    }
    let mut view = TextView::new(Rope::from(text.as_str()));
    view.choose_language(language);
    view.cursor = cursor.unwrap_or(0);
    view.anchor = anchor;
    view
}

/// The text of `view` with the marks of its primary cursor and selection.
pub(super) fn shown(view: &TextView) -> String {
    let mut text = view.text.slice_to_string(0..view.text.len_bytes());
    let cursor = view.cursor;
    match view.anchor.filter(|anchor| *anchor != cursor) {
        Some(anchor) if anchor > cursor => {
            text.insert(anchor, ANCHOR);
            text.insert(cursor, CURSOR);
        }
        Some(anchor) => {
            text.insert(cursor, CURSOR);
            text.insert(anchor, ANCHOR);
        }
        None => text.insert(cursor, CURSOR),
    }
    text
}

/// Whatever changes a text, it has the colours then that it would have if it
/// had just been opened.
#[test]
fn the_colors_follow_every_change() {
    let viewport = crate::testing::viewport(400);
    let colors = |view: &mut TextView| -> Vec<(char, crate::frame::Color)> {
        let glyphs = crate::testing::glyphs_of(&crate::ui::App::frame(view, &viewport));
        let shown = glyphs
            .iter()
            .filter(|glyph| !glyph.character.is_ascii_digit());
        shown.map(|glyph| (glyph.character, glyph.color)).collect()
    };
    let text = "let a = \"one\";\n‸let b = 'c'; // d\nfn e() {}\n";
    let mut view = view(Language::Rust, text);
    colors(&mut view);
    let check = |view: &mut TextView, change: &str| {
        let mut fresh = TextView::new(view.text.clone());
        fresh.choose_language(Language::Rust);
        assert_eq!(colors(view), colors(&mut fresh), "after {change}");
    };
    for text in ["/", "*", "\n", "x"] {
        typed(&mut view, text);
        check(&mut view, text);
    }
    for change in [
        Command::Undo,
        Command::MoveLineDown,
        Command::DuplicateLine,
        Command::CommentLine,
        Command::DeleteLine,
        Command::Undo,
        Command::Undo,
        Command::Undo,
        Command::Redo,
    ] {
        assert!(command(&mut view, change), "{change:?}");
        check(&mut view, &format!("{change:?}"));
    }
}

/// Types `text` into a view of `marked` in `language` and shows the result.
fn after_typing(language: Language, marked: &str, text: &str) -> String {
    let mut view = view(language, marked);
    for character in text.chars() {
        typed(&mut view, &character.to_string());
    }
    shown(&view)
}

#[test]
fn quotes_close_by_the_language_of_the_region() {
    assert_eq!(
        after_typing(Language::JavaScript, "x = ‸", "\""),
        "x = \"‸\""
    );
    assert_eq!(after_typing(Language::JavaScript, "x = ‸", "`"), "x = `‸`");
    // The inserted quote is stepped over.
    assert_eq!(
        after_typing(Language::JavaScript, "x = ‸", "\"a\""),
        "x = \"a\"‸"
    );
    // Rust closes only the double quote, Markdown only the backquote, plain
    // text none.
    assert_eq!(after_typing(Language::Rust, "let c = ‸", "'"), "let c = '‸");
    assert_eq!(
        after_typing(Language::Rust, "let s = ‸", "\""),
        "let s = \"‸\""
    );
    assert_eq!(after_typing(Language::Markdown, "Use ‸", "`"), "Use `‸`");
    assert_eq!(after_typing(Language::Markdown, "Say ‸", "\""), "Say \"‸");
    assert_eq!(after_typing(Language::PlainText, "Say ‸", "\""), "Say \"‸");
    // Brackets close everywhere.
    assert_eq!(after_typing(Language::PlainText, "Say ‸", "("), "Say (‸)");
    // A script in HTML closes the quotes of JavaScript.
    assert_eq!(
        after_typing(Language::Html, "<script>x = ‸ </script>", "`"),
        "<script>x = `‸` </script>"
    );
    assert_eq!(
        after_typing(Language::Html, "<p>x ‸ y</p>", "`"),
        "<p>x `‸ y</p>"
    );
    assert_eq!(
        after_typing(Language::Html, "<a href=‸>", "\""),
        "<a href=\"‸\">"
    );
}

#[test]
fn quotes_do_not_close_in_strings_comments_or_after_letters() {
    // Inside a string and a comment the quote stays alone.
    assert_eq!(
        after_typing(Language::JavaScript, "x = \"a ‸ b\";", "'"),
        "x = \"a '‸ b\";"
    );
    assert_eq!(
        after_typing(Language::JavaScript, "// it is ‸", "'"),
        "// it is '‸"
    );
    assert_eq!(
        after_typing(Language::Shell, "echo hi # ‸", "\""),
        "echo hi # \"‸"
    );
    // An unclosed string ends with the typed quote.
    assert_eq!(
        after_typing(Language::JavaScript, "x = \"abc‸", "\""),
        "x = \"abc\"‸"
    );
    // Never right after a letter or digit.
    assert_eq!(after_typing(Language::JavaScript, "don‸", "'"), "don'‸");
    // Brackets still close inside strings.
    assert_eq!(
        after_typing(Language::JavaScript, "x = \"a ‸ b\";", "("),
        "x = \"a (‸) b\";"
    );
}

/// Three quotes open a string that goes over lines.
#[test]
fn the_third_quote_in_a_row_closes_nothing_where_it_opens_a_long_string() {
    for (language, quote, after) in [
        (Language::Python, "\"", "x = \"\"\"‸"),
        (Language::Python, "'", "x = '''‸"),
        (Language::Kotlin, "\"", "x = \"\"\"‸"),
        (Language::Toml, "'", "x = '''‸"),
        // Two in a row are a string without anything in it.
        (Language::JavaScript, "'", "x = '''‸'"),
        (Language::Ruby, "\"", "x = \"\"\"‸\""),
    ] {
        let mut view = view(language, "x = ‸");
        for _ in 0..3 {
            typed(&mut view, quote);
        }
        assert_eq!(shown(&view), after, "{language:?}");
    }
    // The string that it opened is closed by hand.
    let mut view = view(Language::Python, "‸");
    for text in ["\"", "\"", "\"", "ä", "\"", "\"", "\""] {
        typed(&mut view, text);
    }
    assert_eq!(shown(&view), "\"\"\"ä\"\"\"‸");
}

#[test]
fn backspace_takes_an_empty_quote_pair_and_a_selection_gets_surrounded() {
    let mut view = view(Language::JavaScript, "x = ‸");
    typed(&mut view, "'");
    press(&mut view, Key::Backspace);
    assert_eq!(shown(&view), "x = ‸");
    let mut view = view_with_selection();
    typed(&mut view, "'");
    assert_eq!(shown(&view), "x = '¦word‸';");
}

/// Whatever the language closes by itself.
#[test]
fn every_quote_surrounds_a_selection_in_every_file() {
    for language in crate::lang::BUILT_IN {
        for quote in ["\"", "'", "`"] {
            assert_eq!(
                after_typing(language, "a ¦b c‸ d", quote),
                format!("a {quote}¦b c‸{quote} d"),
                "{language:?}"
            );
        }
    }
    assert_eq!(after_typing(Language::PlainText, "a ‸", "'"), "a '‸");
    assert_eq!(after_typing(Language::Json, "a ‸", "`"), "a `‸");
}

fn view_with_selection() -> TextView {
    view(Language::JavaScript, "x = ¦word‸;")
}

/// The matching bracket of the one at the cursor in `marked`, prepared as a
/// frame prepares it.
fn match_of(language: Language, marked: &str) -> Option<(usize, usize)> {
    let mut view = view(language, marked);
    let last = view.text.len_lines();
    view.highlight.prepare(&view.text, last);
    view.matching_brackets()
}

#[test]
fn brackets_in_strings_and_comments_are_no_brackets() {
    // The `)` in the string does not count.
    assert_eq!(match_of(Language::JavaScript, "f‸(\")\", x)"), Some((1, 8)));
    assert_eq!(match_of(Language::JavaScript, "f(x, \")\"‸)"), Some((8, 1)));
    // Over lines, past a comment with a bracket.
    assert_eq!(
        match_of(Language::Rust, "fn f() ‸{\n    // }\n    g();\n}\n"),
        Some((7, 27))
    );
    // A bracket in a string has no match.
    assert_eq!(match_of(Language::JavaScript, "x = \"‸(\"; y()"), None);
    // Without tokens every bracket counts.
    assert_eq!(match_of(Language::PlainText, "a‸(\")\", x)"), Some((1, 3)));
}

/// Presses Enter in a view of `marked` in `language` and shows the result.
fn after_enter(language: Language, marked: &str) -> String {
    let mut view = view(language, marked);
    press(&mut view, Key::Enter);
    shown(&view)
}

#[test]
fn enter_goes_a_level_deeper_after_what_opens_a_block() {
    assert_eq!(
        after_enter(Language::JavaScript, "function f() {‸}"),
        "function f() {\n    ‸\n}"
    );
    // A level is what the text shows, here two spaces.
    assert_eq!(
        after_enter(Language::JavaScript, "  if (x) {‸"),
        "  if (x) {\n    ‸"
    );
    assert_eq!(
        after_enter(Language::JavaScript, "if (x) { // note‸"),
        "if (x) { // note\n    ‸"
    );
    // A bracket in a string or a comment opens nothing.
    assert_eq!(after_enter(Language::JavaScript, "x = \"{‸"), "x = \"{\n‸");
    assert_eq!(after_enter(Language::JavaScript, "// {‸"), "// {\n‸");
    // YAML starts with two spaces.
    assert_eq!(after_enter(Language::Yaml, "key:‸"), "key:\n  ‸");
    assert_eq!(after_enter(Language::Yaml, "key: value‸"), "key: value\n‸");
    assert_eq!(
        after_enter(Language::Shell, "if x; then‸"),
        "if x; then\n    ‸"
    );
    assert_eq!(
        after_enter(Language::Shell, "for a in b; do‸"),
        "for a in b; do\n    ‸"
    );
    assert_eq!(after_enter(Language::Shell, "f() {‸}"), "f() {\n    ‸\n}");
    assert_eq!(after_enter(Language::Shell, "echo done‸"), "echo done\n‸");
    assert_eq!(
        after_enter(Language::Html, "<div>‸</div>"),
        "<div>\n    ‸\n</div>"
    );
    assert_eq!(
        after_enter(Language::Html, "<ul class=\"a\">‸"),
        "<ul class=\"a\">\n    ‸"
    );
    assert_eq!(after_enter(Language::Html, "<br>‸"), "<br>\n‸");
    assert_eq!(
        after_enter(Language::Html, "<p>text</p>‸"),
        "<p>text</p>\n‸"
    );
    // Every element of JSX has a closing tag, whatever HTML has of that name, and one
    // without a name holds several.
    for name in ["div", "Link", "Col", "input", ""] {
        for language in [Language::JavaScript, Language::Tsx] {
            assert_eq!(
                after_enter(language, &format!("x = <{name}>‸</{name}>")),
                format!("x = <{name}>\n    ‸\n</{name}>")
            );
        }
    }
    assert_eq!(
        after_enter(Language::JavaScript, "x = <br />‸"),
        "x = <br />\n‸"
    );
    // Markdown keeps the indentation only.
    assert_eq!(after_enter(Language::Markdown, "  see (‸"), "  see (\n  ‸");
}

#[test]
fn without_tokens_the_brackets_decide_about_the_indentation() {
    // Plain text has no tokens, and neither has code above the limits.
    let plain = Language::PlainText;
    assert_eq!(after_enter(plain, "\tf() {‸"), "\tf() {\n\t\t‸");
    assert_eq!(after_enter(plain, "  see ( ‸ )."), "  see ( \n    ‸\n  ).");
    assert_eq!(after_enter(plain, "  see (a‸)."), "  see (a\n  ‸).");
    assert_eq!(after_enter(plain, "then ‸"), "then \n‸");
    let long = format!("/* {} */ {{", "x".repeat(20_000));
    let shown = after_enter(Language::JavaScript, &format!("{long}‸}}"));
    assert_eq!(shown, format!("{long}\n    ‸\n}}"));
    // A closing bracket goes to the line that it closes, and one that closes
    // nothing stays where it is.
    assert_eq!(
        after_typing(plain, "  see (\n      a\n      ‸", ")"),
        "  see (\n      a\n  )‸"
    );
    assert_eq!(after_typing(plain, "a\n    ‸", ")"), "a\n    )‸");
}

#[test]
fn tab_indents_a_line_that_is_selected_with_its_end() {
    // Only a selection inside one line gives way to the tab.
    for (before, after) in [
        ("¦one\n‸two", "¦    one\n‸two"),
        ("one\n¦two‸\n", "one\n    ‸\n"),
        ("o¦ne\nt‸wo", "    o¦ne\n    t‸wo"),
    ] {
        let mut view = view(Language::PlainText, before);
        press(&mut view, Key::Tab);
        assert_eq!(shown(&view), after, "{before:?}");
    }
}

#[test]
fn a_closing_bracket_or_a_shell_word_takes_its_line_back_a_level() {
    assert_eq!(
        after_typing(Language::JavaScript, "if (x) {\n    foo();\n    ‸", "}"),
        "if (x) {\n    foo();\n}‸"
    );
    // To the indentation of the line with the opening bracket.
    assert_eq!(
        after_typing(
            Language::JavaScript,
            "  call(a, {\n      b: 1,\n      ‸",
            "}"
        ),
        "  call(a, {\n      b: 1,\n  }‸"
    );
    // Not inside a string, and not where text comes before it.
    assert_eq!(
        after_typing(Language::JavaScript, "x = `\n    ‸", "}"),
        "x = `\n    }‸"
    );
    assert_eq!(after_typing(Language::JavaScript, "    a‸", ")"), "    a)‸");
    // The shell word goes back once a blank follows it, or at Enter.
    assert_eq!(
        after_typing(Language::Shell, "if x; then\n    echo\n    fi‸", " "),
        "if x; then\n    echo\nfi ‸"
    );
    let mut view = view(Language::Shell, "if x; then\n    echo\n    fi‸");
    press(&mut view, Key::Enter);
    assert_eq!(shown(&view), "if x; then\n    echo\nfi\n‸");
    // A command that starts like one keeps its place.
    assert_eq!(
        after_typing(Language::Shell, "if x; then\n    fi‸", "nd "),
        "if x; then\n    find ‸"
    );
}

/// Runs `command` in a view of `marked` in `language` and shows the result.
fn after_command(language: Language, marked: &str, command_to_run: Command) -> String {
    let mut view = view(language, marked);
    command(&mut view, command_to_run);
    shown(&view)
}

#[test]
fn comment_line_uses_the_marks_of_the_language_and_toggles() {
    assert_eq!(
        after_command(
            Language::JavaScript,
            "    ¦a();\n      b();‸",
            Command::CommentLine
        ),
        "    ¦// a();\n    //   b();‸"
    );
    assert_eq!(
        after_command(
            Language::JavaScript,
            "    ¦// a();\n    //   b();‸",
            Command::CommentLine
        ),
        "    ¦a();\n      b();‸"
    );
    // Without a selection the cursor goes down a line.
    assert_eq!(
        after_command(Language::Yaml, "ke‸y: 1\nother: 2", Command::CommentLine),
        "# key: 1\nothe‸r: 2"
    );
    // A short line in between does not lose its column.
    let mut short = view(Language::Yaml, "first: ‸1\na\nthird: 3");
    command(&mut short, Command::CommentLine);
    assert_eq!(shown(&short), "# first: 1\na‸\nthird: 3");
    press(&mut short, Key::Down);
    assert_eq!(shown(&short), "# first: 1\na\nthird: 3‸");
    // A language without a line mark wraps each line in block marks.
    assert_eq!(
        after_command(
            Language::Html,
            "¦<p>x</p>\n\n<p>y</p>‸",
            Command::CommentLine
        ),
        "¦<!-- <p>x</p> -->\n\n<!-- <p>y</p> -->‸"
    );
    assert_eq!(
        after_command(Language::Html, "¦<!-- <p>x</p> -->‸", Command::CommentLine),
        "¦<p>x</p>‸"
    );
    assert_eq!(
        after_command(Language::Css, "a‸ { }", Command::CommentLine),
        "/* a‸ { } */"
    );
    // Nothing in JSON without comments and in plain text.
    assert_eq!(
        after_command(Language::Json, "{‸}", Command::CommentLine),
        "{‸}"
    );
    assert_eq!(
        after_command(
            Language::JsonWithComments,
            "‸\"a\": 1",
            Command::CommentLine
        ),
        "‸// \"a\": 1"
    );
    assert_eq!(
        after_command(Language::PlainText, "te‸xt", Command::CommentLine),
        "te‸xt"
    );
}

/// Comment Line takes the cursor to the next line, and so does Redo, so that the next press
/// comments that one.
#[test]
fn redo_of_a_comment_leaves_the_cursor_where_the_comment_did() {
    let mut view = view(Language::Yaml, "a‸: 1\nb: 2\nc: 3");
    assert!(command(&mut view, Command::CommentLine));
    let commented = shown(&view);
    assert_eq!(commented, "# a: 1\nb: ‸2\nc: 3");
    command(&mut view, Command::Undo);
    assert_eq!(shown(&view), "a‸: 1\nb: 2\nc: 3");
    command(&mut view, Command::Redo);
    assert_eq!(shown(&view), commented);
    command(&mut view, Command::CommentLine);
    assert_eq!(shown(&view), "# a: 1\n# b: 2\nc: 3‸");
}

#[test]
fn only_spaces_and_tabs_are_the_indentation_of_a_commented_line() {
    // Other blanks belong to the text: a wide one takes three bytes, more
    // than the smallest indentation of the lines.
    for (language, before, after) in [
        (
            Language::JavaScript,
            "¦ a();\n\u{3000}b();‸",
            "¦//  a();\n// \u{3000}b();‸",
        ),
        (
            Language::Css,
            "¦ a\n\u{3000}b\u{3000}‸",
            "¦/*  a */\n/* \u{3000}b */‸",
        ),
        (
            Language::Css,
            "¦\u{3000}/* a */\n /* b */‸",
            "¦/* \u{3000}/* a */ */\n/*  /* b */ */‸",
        ),
    ] {
        let shown = after_command(language, before, Command::CommentLine);
        assert_eq!(shown, after, "{before:?}");
    }
}

#[test]
fn comment_line_uses_the_marks_of_a_handed_over_region() {
    assert_eq!(
        after_command(
            Language::Html,
            "<script>\n  ‸run();\n</script>",
            Command::CommentLine
        ),
        "<script>\n  // run();\n</‸script>"
    );
    assert_eq!(
        after_command(
            Language::Markdown,
            "```sh\n‸echo hi\n```",
            Command::CommentLine
        ),
        "```sh\n# echo hi\n‸```"
    );
    // Between JSX tags the marks are `{/* */}`.
    assert_eq!(
        after_command(
            Language::JavaScript,
            "x = (\n  <div>\n    ¦<Item />‸\n  </div>\n);",
            Command::CommentLine
        ),
        "x = (\n  <div>\n    ¦{/* <Item /> */}‸\n  </div>\n);"
    );
}

#[test]
fn block_comment_wraps_and_unwraps_and_needs_block_marks() {
    assert_eq!(
        after_command(Language::JavaScript, "x = ¦a + b‸;", Command::BlockComment),
        "x = /*¦a + b‸*/;"
    );
    assert_eq!(
        after_command(
            Language::JavaScript,
            "x = ¦/*a + b*/‸;",
            Command::BlockComment
        ),
        "x = ¦a + b‸;"
    );
    // Blanks that are selected with the marks stay.
    assert_eq!(
        after_command(Language::Css, "a {¦  /* b */ ‸}", Command::BlockComment),
        "a {  ¦b‸ }"
    );
    // Without a selection, the line without its indentation.
    assert_eq!(
        after_command(Language::Css, "  color: r‸ed;", Command::BlockComment),
        "  /* color: r‸ed; */"
    );
    assert_eq!(
        after_command(Language::Css, "  /* color: r‸ed; */", Command::BlockComment),
        "  color: r‸ed;"
    );
    // A cursor in a mark goes to its end of the text, and blanks behind the
    // comment stay.
    for (marked, expected) in [
        ("/* color: red; *‸/  ", "color: red;‸  "),
        ("/‸* color: red; */ ", "‸color: red; "),
    ] {
        let found = after_command(Language::Css, marked, Command::BlockComment);
        assert_eq!(found, expected);
    }
    // The shell has no block marks.
    assert_eq!(
        after_command(Language::Shell, "echo ¦hi‸", Command::BlockComment),
        "echo ¦hi‸"
    );
}

#[test]
fn block_comment_a_second_time_takes_its_marks_away() {
    for (language, text, commented) in [
        (Language::JavaScript, "x = ¦a + ü‸;", "x = /*¦a + ü‸*/;"),
        (Language::Html, "<b>¦x\ny‸</b>", "<b><!--¦x\ny‸--></b>"),
        (
            Language::JavaScript,
            "x = <p>¦<b/>‸</p>;",
            "x = <p>{/*¦<b/>‸*/}</p>;",
        ),
        // Braces of the code around it are not marks.
        (Language::JavaScript, "f = {¦a‸}", "f = {/*¦a‸*/}"),
        // Neither is what looks like one half of them.
        (Language::JavaScript, "a = b *¦c‸*/x/", "a = b */*¦c‸*/*/x/"),
    ] {
        let mut view = view(language, text);
        command(&mut view, Command::BlockComment);
        assert_eq!(shown(&view), commented, "{text:?}");
        command(&mut view, Command::BlockComment);
        assert_eq!(shown(&view), text, "{text:?}");
    }
}

/// The selections of a view of `marked` in `language` after each step of
/// Extend Selection, up to the whole text.
fn extended(language: Language, marked: &str) -> Vec<String> {
    let mut view = view(language, marked);
    let mut steps = Vec::new();
    while command(&mut view, Command::ExtendSelection) {
        let range = view.selection_or_cursor();
        steps.push(view.text.slice_to_string(range));
        assert!(steps.len() < 20, "too many steps: {steps:?}");
    }
    steps
}

#[test]
fn extend_selection_grows_by_the_steps_of_code() {
    assert_eq!(
        extended(Language::JavaScript, "f(\"hel‸lo world\", [1, 2]);\ng();"),
        [
            "hello",
            "hello world",
            "\"hello world\"",
            "\"hello world\", [1, 2]",
            "(\"hello world\", [1, 2])",
            "f(\"hello world\", [1, 2]);",
            "f(\"hello world\", [1, 2]);\ng();",
        ]
    );
    assert_eq!(
        extended(
            Language::Rust,
            "fn f() {\n    let a‸ = 1;\n    let b = 2;\n}\n"
        ),
        [
            "a",
            "    let a = 1;",
            "    let a = 1;\n    let b = 2;",
            "\n    let a = 1;\n    let b = 2;\n",
            "{\n    let a = 1;\n    let b = 2;\n}",
            "fn f() {\n    let a = 1;\n    let b = 2;\n}",
            "fn f() {\n    let a = 1;\n    let b = 2;\n}\n",
        ]
    );
}

/// The first `count` selections that Extend Selection takes in `marked`.
fn first_steps(language: Language, marked: &str, count: usize) -> Vec<String> {
    let mut steps = extended(language, marked);
    steps.truncate(count);
    steps
}

#[test]
fn extend_selection_takes_a_string_with_the_code_in_it() {
    // A template with a part that has a template of its own.
    let text = "f(`a ${b(`c`)} \\n d‸e`, `f`)";
    assert_eq!(
        first_steps(Language::JavaScript, text, 4),
        [
            "de",
            "a ${b(`c`)} \\n de",
            "`a ${b(`c`)} \\n de`",
            "`a ${b(`c`)} \\n de`, `f`",
        ]
    );
    // From the code in it, over lines of which one is empty.
    let text = "x = `one\n\n${ {a: \"}\", b‸: 1} } two\n`;\ny = `z`;";
    let whole = "`one\n\n${ {a: \"}\", b: 1} } two\n`";
    assert_eq!(
        first_steps(Language::JavaScript, text, 8),
        [
            "b",
            "a: \"}\", b: 1",
            "{a: \"}\", b: 1}",
            " {a: \"}\", b: 1} ",
            "{ {a: \"}\", b: 1} }",
            "${ {a: \"}\", b: 1} } two",
            &whole[1..whole.len() - 1],
            whole,
        ]
    );
    // Variables and commands in a shell, and two strings side by side.
    let text = "echo \"$a (${b}) $(c \"d\" ')') $((1 + 2))$ e‸f\"'g'";
    let inside = "$a (${b}) $(c \"d\" ')') $((1 + 2))$ ef";
    assert_eq!(
        first_steps(Language::Shell, text, 3),
        ["ef", inside, &format!("\"{inside}\"")]
    );
    assert_eq!(
        first_steps(Language::Shell, "echo \"$a\"'g‸ h'\\ i", 3),
        ["g", "g h", "'g h'"]
    );
    assert_eq!(
        first_steps(Language::Shell, "echo \\ \"a‸ b\"\\ c", 3),
        ["a", "a b", "\"a b\""]
    );
    // An escape outside of the strings belongs to none of them.
    let text = "echo \"a\" b\\‸ c 'd'";
    let line = text.replace('‸', "");
    assert_eq!(first_steps(Language::Shell, text, 2), ["\\ ", &line]);
}

#[test]
fn extend_selection_finds_the_quotes_of_every_language() {
    for (language, text, inside, whole) in [
        // Quoted keys are strings, with an escape in them, too.
        (
            Language::Json,
            "{\"a \\n b‸c\": 1}",
            "a \\n bc",
            "\"a \\n bc\"",
        ),
        (Language::Yaml, "'a b‸c': 1", "a bc", "'a bc'"),
        (Language::Toml, "\"a b‸c\" = 1", "a bc", "\"a bc\""),
        (Language::JavaScript, "x = {'a b‸c': 1}", "a bc", "'a bc'"),
        // Prefixes and quotes of more than one character.
        (
            Language::Rust,
            "f(br##\"a \"b\" ‸c\"##)",
            "a \"b\" c",
            "br##\"a \"b\" c\"##",
        ),
        (
            Language::Toml,
            "a = \"\"\"\n\nb ‸c\n\"\"\"\nd = 1",
            "\n\nb c\n",
            "\"\"\"\n\nb c\n\"\"\"",
        ),
        (Language::Shell, "echo $'a ‸b'", "a b", "$'a b'"),
        (Language::Html, "<a title=\"b ‸c\">", "b c", "\"b c\""),
        // A character of Rust is full, so what is typed in it would be no
        // string.
        (Language::Rust, "f('‸a', 'b')", "a", "'a'"),
        (Language::Rust, "f('‸\\n')", "\\n", "'\\n'"),
        (Language::Rust, "f('\\n‸', 1)", "\\n", "'\\n'"),
        (Language::Rust, "f(b'\\‸'')", "\\'", "b'\\''"),
        (
            Language::Rust,
            "'\\u{1F6‸00}'",
            "\\u{1F600}",
            "'\\u{1F600}'",
        ),
    ] {
        // A line of a long string comes before all of it.
        let steps = extended(language, text);
        let at = steps.iter().position(|step| step == inside);
        assert_eq!(
            at.map(|at| steps[at + 1].as_str()),
            Some(whole),
            "{steps:?}"
        );
    }
    // One that is not closed has no inside.
    let steps = first_steps(Language::JavaScript, "x = \"a b‸c", 3);
    assert_eq!(steps, ["bc", "\"a bc", "x = \"a bc"]);
    // Beside a character, and in the name of a lifetime, there is none.
    for (text, step) in [
        ("f('\\n'‸, 1)", "'\\n', 1"),
        ("f(‸'\\n', 1)", "'\\n', 1"),
        ("f::<'‸a, 'b>(1)", "a"),
    ] {
        assert_eq!(first_steps(Language::Rust, text, 1), [step], "{text:?}");
    }
    let steps = first_steps(Language::Rust, "f::<'‸a, 'b>(1)", 2);
    assert_eq!(steps, ["a", "f::<'a, 'b>(1)"]);
}

#[test]
fn the_word_of_extend_selection_has_whole_characters() {
    // Marks belong to the letter before them, as for a double click.
    for (text, word) in [
        ("x = u\u{308}b‸er;", "u\u{308}ber"),
        ("x = cafe\u{301}‸;", "cafe\u{301}"),
        ("x = ‸_a1 + b;", "_a1"),
    ] {
        assert_eq!(first_steps(Language::Rust, text, 1), [word], "{text:?}");
    }
}

#[test]
fn extend_selection_grows_by_sentences_and_paragraphs_in_prose() {
    assert_eq!(
        extended(
            Language::Markdown,
            "First one. Second o‸ne here.\nNext line.\n\nNew paragraph."
        ),
        [
            "one",
            "Second one here.",
            "First one. Second one here.",
            "First one. Second one here.\nNext line.",
            "First one. Second one here.\nNext line.\n\nNew paragraph.",
        ]
    );
}

#[test]
fn shrink_selection_goes_back_through_the_steps() {
    let mut view = view(Language::JavaScript, "f(\"hel‸lo\", 1);");
    for _ in 0..3 {
        command(&mut view, Command::ExtendSelection);
    }
    assert_eq!(shown(&view), "f(¦\"hello\", 1‸);");
    command(&mut view, Command::ShrinkSelection);
    assert_eq!(shown(&view), "f(¦\"hello\"‸, 1);");
    command(&mut view, Command::ShrinkSelection);
    command(&mut view, Command::ShrinkSelection);
    assert_eq!(shown(&view), "f(\"hel‸lo\", 1);");
    // Nothing more to take back.
    assert!(!command(&mut view, Command::ShrinkSelection));
    // After a change of the text the steps are gone.
    command(&mut view, Command::ExtendSelection);
    typed(&mut view, "x");
    assert!(!command(&mut view, Command::ShrinkSelection));
}

#[test]
fn extend_selection_works_on_characters_without_tokens() {
    // Above the size limit or without a lexer: word, brackets of every kind,
    // line, paragraph, whole text; plain text is prose.
    assert_eq!(
        extended(Language::PlainText, "a (b‸c) d.\n\nnext"),
        ["bc", "a (bc) d.", "a (bc) d.\n\nnext"]
    );
}
