use super::{COLORS, FIELDS_OF_A_FILE, add, new_file, offer, read};
use crate::icons::{Drawing, Icon};
use crate::lang::{BUILT_IN, CommentMarks, Language, Usual, offered};
use crate::lex::{State, lex_line};
use crate::theme::TokenKind;
use crate::ui;
use std::path::Path;

/// The language that a file with the name `id` and `text` adds, when nothing
/// is wrong in it; it counts from now on.
fn added(id: &str, text: &str) -> Language {
    let (definition, problems) = read(id, text).expect("the text is TOML");
    assert_eq!(problems, []);
    let language = add(definition).expect("there are few of them");
    assert!(offer(&[language]));
    language
}

/// The words of `line` that show in another colour than text, each with its
/// kind.
fn colored(language: Language, line: &str, state: &mut State) -> Vec<(String, TokenKind)> {
    let mut tokens = Vec::new();
    lex_line(language, line, state, &mut tokens);
    let ends = tokens.iter().skip(1).map(|token| token.start);
    let ends: Vec<usize> = ends.chain([line.len()]).collect();
    let runs = tokens.iter().zip(ends);
    let shown = runs.filter(|(token, _)| token.kind != TokenKind::Text);
    shown
        .map(|(token, end)| (line[token.start..end].to_owned(), token.kind))
        .collect()
}

const ZIG: &str = r#"
name = "Zig"
extensions = ["zig", ".ZON"]
files = ["Zigfile"]
programs = ["Zig"]
keywords = ["const var fn pub return if else", "while"]
line_comment = "//"
strings = ['"', "'"]
indentation = 2
"#;

#[test]
fn a_file_adds_a_language_with_its_words_its_comments_and_its_files() {
    let zig = added("zig", ZIG);
    assert_eq!(zig.name(ui::Language::German), "Zig");
    assert_eq!(zig.id(), "zig");
    for path in ["main.zig", "build.zon", "BUILD.ZIG", "Zigfile", "zigfile"] {
        assert_eq!(Language::detect(Path::new(path), ""), zig, "{path}");
    }
    let script = Language::detect(Path::new("/p/run"), "#!/usr/bin/env zig");
    assert_eq!(script, zig);
    assert_eq!(Language::from_id("zig"), Some(zig));
    assert_eq!(Language::from_fence("zig"), Some(zig));
    assert_eq!(Language::numbered(zig.number()), zig);
    assert_eq!(zig.definition().level, Usual::Spaces(2));
    let marks = CommentMarks {
        line: Some("//"),
        block: None,
    };
    assert_eq!(zig.comment_marks(), marks);
    let shown = colored(zig, "pub fn main() void { // \"x\"", &mut State::default());
    let shown: Vec<_> = shown.iter().map(|(text, kind)| (&**text, *kind)).collect();
    assert_eq!(
        shown,
        [
            ("pub", TokenKind::Keyword),
            ("fn", TokenKind::Keyword),
            ("main", TokenKind::Function),
            ("// \"x\"", TokenKind::Comment),
        ]
    );
    let shown = colored(zig, "return \"a\\n\" + 12; # no", &mut State::default());
    assert_eq!(shown.first().map(|(text, _)| &**text), Some("return"));
    assert_eq!(shown.last(), Some(&("12".to_owned(), TokenKind::Number)));
}

#[test]
fn one_that_is_like_another_takes_over_what_its_file_does_not_say() {
    // The words of C++ with one more way to write a comment.
    let shader = added(
        "shader",
        "name = \"Shader\"\nlike = \"cpp\"\nextensions = [\"glsl\"]\n",
    );
    let (cpp, own) = (Language::Cpp.definition(), shader.definition());
    assert_eq!((own.comments, own.quotes), (cpp.comments, cpp.quotes));
    assert_eq!(own.extensions, ["glsl"]);
    assert_eq!((own.id, own.name), ("shader", "Shader"));
    let shown = colored(shader, "template class X;", &mut State::default());
    assert_eq!(shown.len(), 3);
    // One with a lexer of its own, too, as long as the file changes nothing
    // of the look.
    let page = added("page", "like = \"html\"\nextensions = [\"tpl\"]\n");
    let shown = colored(page, "<p class=\"a\">", &mut State::default());
    assert!(shown.contains(&("class".to_owned(), TokenKind::Property)));
    assert_eq!(Language::detect(Path::new("a.html"), ""), Language::Html);
    // The other one goes by an extension or by any usual name as well.
    for (like, of) in [("hpp", Language::Cpp), ("C#", Language::CSharp)] {
        let own = added("other", &format!("like = \"{like}\"\n"));
        assert_eq!(own.comment_marks(), of.comment_marks(), "{like}");
    }
    // With words of its own it goes through the shared lexer.
    let mine = added("mine", "like = \"rust\"\nkeywords = [\"task\"]\n");
    let shown = colored(mine, "task let // a", &mut State::default());
    let shown: Vec<_> = shown.iter().map(|(text, _)| &**text).collect();
    assert_eq!(shown, ["task", "// a"]);
}

/// The rest of the look comes from the other language.
#[test]
fn words_of_its_own_take_the_place_of_those_of_the_other_language() {
    let shown = |text: &str, line: &str| -> Vec<(String, TokenKind)> {
        let own = added("mine", text);
        colored(own, line, &mut State::default())
    };
    let keyword = |word: &str| (word.to_owned(), TokenKind::Keyword);
    let string = ("`a\"b`".to_owned(), TokenKind::String);
    let go = "like = \"go\"\nkeywords = [\"task\"]\n";
    assert_eq!(shown(go, "task `a\"b` var"), [keyword("task"), string]);
    // Those that are keywords only before a declaration, too.
    let sharp = "like = \"c#\"\n";
    assert_eq!(shown(sharp, "partial Name x")[0], keyword("partial"));
    let own = format!("{sharp}keywords = [\"task\"]\n");
    let name = ("Name".to_owned(), TokenKind::Type);
    assert_eq!(shown(&own, "partial Name x task"), [name, keyword("task")]);
    // In the case that the file wants.
    let own = "like = \"sql\"\nkeywords = [\"SELECT\"]\nignore_case = false\n";
    assert_eq!(shown(own, "select SELECT"), [keyword("SELECT")]);
}

/// Its types are its own words, and what else is one shows by the way it is written.
#[test]
fn a_file_says_which_types_a_language_has() {
    let kinds = |text: &str, line: &str| -> Vec<(String, TokenKind)> {
        colored(added("mine", text), line, &mut State::default())
    };
    let of = |word: &str, kind| (word.to_owned(), kind);
    let (keyword, typed, call) = (TokenKind::Keyword, TokenKind::Type, TokenKind::Call);
    let text = "keywords = [\"var proc\"]\ntypes = [\"int\", \"seq bool\"]\n";
    assert_eq!(
        kinds(text, "var x: int = load(Tide, integer)"),
        [
            of("var", keyword),
            of("int", typed),
            of("load", call),
            of("Tide", typed),
        ]
    );
    let (words, _) = added("mine", text).definition().keywords();
    assert_eq!(
        words.collect::<Vec<_>>(),
        ["bool", "int", "proc", "seq", "var"]
    );
    // Where the case says nothing, a capital says nothing of a type.
    let text = "ignore_case = true\nkeywords = [\"var\"]\ntypes = [\"INT\"]\n";
    let expected = [of("VAR", keyword), of("Int", typed), of("Load", call)];
    assert_eq!(kinds(text, "VAR x Int Load(Tide)"), expected);
    // Those of another language stay unless the file has keywords or types of its own.
    for (own, is_type) in [
        ("extensions = [\"mine\"]", true),
        ("types = [\"cell\"]", false),
        ("keywords = [\"cell\"]", false),
    ] {
        let shown = kinds(&format!("like = \"c\"\n{own}\n"), "x = (long)");
        assert_eq!(shown.contains(&of("long", typed)), is_type, "{own}");
    }
    let long = format!("types = [\"{}\"]", "a".repeat(32));
    assert_eq!(read("x", &long).expect("the text is TOML").1.len(), 1);
}

#[test]
fn a_file_with_the_word_of_a_known_language_takes_its_place() {
    let before = offered().len();
    let python = added(
        "Python",
        "extensions = [\"py\", \"star\"]\nindentation = \"tab\"\n",
    );
    assert_eq!(python.name(ui::Language::English), "Python");
    assert_eq!(python.definition().level, Usual::Tab);
    assert_eq!(Language::detect(Path::new("BUILD.star"), ""), python);
    assert_eq!(Language::detect(Path::new("a.py"), ""), python);
    // The rest stays as it is, the other files of Python among it.
    assert_eq!(Language::detect(Path::new("SConstruct"), ""), python);
    let is_badge = |icon: &Drawing| matches!(icon, Drawing::Badge("PY", _));
    assert!(is_badge(&python.definition().icon));
    let shown = colored(python, "def f(): pass", &mut State::default());
    assert_eq!(shown.len(), 3);
    // The list has it once.
    let list = offered();
    assert_eq!(list.len(), before);
    assert!(list.contains(&python) && !list.contains(&Language::Python));
    // Without the file the one of the program counts again.
    assert!(offer(&[]));
    assert!(!offer(&[]));
    assert_eq!(Language::from_id("python"), Some(Language::Python));
    // A text that still has the other one shows as before.
    assert_eq!(python.id(), "python");
    // The extension of one is not its word.
    let own = added("rs", "");
    assert_eq!(own.comment_marks(), Language::PlainText.comment_marks());
    assert_eq!(Language::detect(Path::new("a.rs"), ""), Language::Rust);
}

#[test]
fn the_list_shows_an_added_language_at_its_place() {
    let own = added("elm", "name = \"Elm\"");
    let list = offered();
    assert_eq!(list.len(), BUILT_IN.len() + 1);
    assert_eq!(list[0], Language::PlainText);
    let place = list.iter().position(|language| *language == own);
    let place = place.expect("it is in the list");
    assert_eq!(list[place - 1], Language::Elixir);
    assert_eq!(list[place + 1], Language::Go);
}

#[test]
fn strings_go_over_lines_between_three_quotes_and_words_count_in_any_case() {
    let own = added(
        "own",
        "ignore_case = true\nkeywords = [\"BEGIN\", \"End\"]\n\
         strings = ['\"', '\"\"\"']\nline_comment = \";\"\n\
         block_comment = [\"(*\", \"*)\"]\n",
    );
    assert!(own.has_long_strings());
    assert_eq!(own.closing_quotes(), ['"']);
    let mut state = State::default();
    let kinds = |line: &str, state: &mut State| -> Vec<TokenKind> {
        colored(own, line, state)
            .iter()
            .map(|(_, kind)| *kind)
            .collect()
    };
    assert_eq!(
        kinds("begin \"\"\"a", &mut state),
        [TokenKind::Keyword, TokenKind::String]
    );
    assert_eq!(
        kinds("b\"\"\" END ; c", &mut state),
        [TokenKind::String, TokenKind::Keyword, TokenKind::Comment]
    );
    assert_eq!(kinds("(* one", &mut state), [TokenKind::Comment]);
    assert_eq!(
        kinds("two *) end 'x'", &mut state),
        [TokenKind::Comment, TokenKind::Keyword]
    );
}

#[test]
fn blocks_open_and_close_by_the_words_of_the_file() {
    let own = added(
        "blocks",
        "keywords = [\"if then end else\"]\nopens = [\"then\", \"=>\"]\ncloses = [\"end\", \"else\"]\n",
    );
    let blocks = &own.definition().blocks;
    let begins = |line: &str| {
        let mut tokens = Vec::new();
        lex_line(own, line, &mut State::default(), &mut tokens);
        blocks.begins(line, &tokens)
    };
    assert!(begins("if a then") && begins("x =>"));
    assert!(!begins("athen") && !begins("if a") && !begins("\"then"));
    assert!(blocks.ends_with("end", None, "") && blocks.ends_with("else", Some(' '), ""));
    assert!(!blocks.ends_with("ending", None, ""));
}

#[test]
fn a_wrong_line_costs_only_itself_and_says_what_it_takes() {
    let (definition, problems) = read(
        "x",
        "name = 3\nlike = \"nothing\"\nextensions = \"x\"\nkeyword = []\nstrings = [\"<\"]\n\
         line_comment = \"rem\"\nblock_comment = [\"/*\"]\nindentation = 20\n\
         [more]\na = 1\n",
    )
    .expect("the text is TOML");
    let lines: Vec<usize> = problems.iter().map(|problem| problem.line).collect();
    assert_eq!(lines, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
    let says = |at: usize, language| problems[at].text(language);
    assert_eq!(
        says(0, ui::Language::English),
        "Invalid value for name. Allowed: a name."
    );
    assert_eq!(
        says(0, ui::Language::German),
        "Ungültiger Wert für name. Erlaubt: ein Name."
    );
    assert_eq!(says(3, ui::Language::English), "Unknown field: keyword.");
    assert_eq!(says(8, ui::Language::German), "Unbekanntes Feld: more.");
    // What is right counts, and the name is that of the file.
    assert_eq!((definition.id, definition.name), ("x", "x"));
    assert!(read("x", "name = ").is_err());
    for quotes in ["", "''", "''''", "a", "'`"] {
        let text = format!("strings = [\"{quotes}\"]\n");
        assert_eq!(read("x", &text).expect("the text is TOML").1.len(), 1);
    }
    // Too long a word is none.
    let long = format!("keywords = [\"{}\"]", "a".repeat(32));
    assert_eq!(read("x", &long).expect("the text is TOML").1.len(), 1);
}

#[test]
fn a_new_file_is_right_and_so_is_every_example_in_it() {
    for language in [ui::Language::English, ui::Language::SwissGerman] {
        let text = new_file(language);
        assert!(read("my-language", &text).is_ok_and(|(_, problems)| problems.is_empty()));
        // With every comment sign in front of a value gone.
        let whole: String = text
            .lines()
            .map(|line| {
                let value = line.strip_prefix("# ").filter(|value| {
                    let name = value.split_once(" = ").map(|(name, _)| name);
                    name.is_some_and(|name| FIELDS_OF_A_FILE.iter().any(|field| field.name == name))
                });
                format!("{}\n", value.unwrap_or(line))
            })
            .collect();
        let (definition, problems) = read("my-language", &whole).expect("the text is TOML");
        assert_eq!(problems, []);
        assert_eq!(definition.name, "My Language");
        assert_eq!(definition.extensions, ["mine"]);
        for field in &FIELDS_OF_A_FILE {
            let line = format!("\n{} = {}\n", field.name, field.example);
            assert!(whole.contains(&line), "{}", field.name);
        }
        assert!(!text.contains('ß') || language != ui::Language::SwissGerman);
    }
}

#[test]
fn every_language_that_is_like_a_known_one_has_its_look() {
    let line = "if x == \"a\" then return 1 end -- # // b";
    for language in BUILT_IN {
        let text = format!("like = \"{}\"", language.id());
        let (definition, problems) = read("other", &text).expect("the text is TOML");
        assert_eq!(problems, [], "{language:?}");
        let own = add(definition).expect("there are few of them");
        let shown = |language| colored(language, line, &mut State::default());
        assert_eq!(shown(own), shown(language), "{language:?}");
    }
}

#[test]
fn the_badge_has_the_first_letters_of_the_name() {
    for (name, letters) in [
        ("Zig", "ZI"),
        ("Objective-C", "OB"),
        ("v", "V"),
        ("C++ 26", "C+"),
    ] {
        let own = added("badge", &format!("name = \"{name}\""));
        let Drawing::Badge(shown, colors) = own.definition().icon else {
            panic!("{name} has a badge");
        };
        assert_eq!(shown, letters);
        assert!(COLORS.contains(&colors));
        // The ground and the letters.
        assert_eq!(Icon::Code(own).parts().len(), 2);
        assert_eq!(Icon::Code(own).parts()[1].shapes.len(), letters.len());
    }
    // Every letter can be drawn.
    for letter in 'A'..='Z' {
        let own = added("badge", &format!("name = \"{letter}\""));
        assert_eq!(Icon::Code(own).parts()[1].shapes.len(), 1, "{letter}");
    }
    let own = added("数", "name = \"数\"");
    assert!(matches!(own.definition().icon, Drawing::Parts(_)));
}
