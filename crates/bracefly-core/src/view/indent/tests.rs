//! Tests of typing and shifting the way a text is indented: with tabs and with
//! other sizes than four spaces.

use std::path::PathBuf;

use super::super::helper_tests::{shown, view};
use super::super::tests::{command, press, press_with, typed, viewport};
use super::TextView;
use crate::editorconfig::Properties;
use crate::file::TextFile;
use crate::indentation::Level::{self, Spaces, Tab};
use crate::lang::Language;
use crate::rope::Rope;
use crate::ui::{Command, Key};

/// A view of `marked` in `language` for which the user chose `level`.
fn with(language: Language, level: Level, marked: &str) -> TextView {
    let mut view = view(language, marked);
    view.choose_level(level);
    view
}

#[test]
fn the_tab_key_gives_what_the_text_is_indented_with() {
    for (level, before, after) in [
        (Spaces(2), "a‸b", "a ‸b"),
        (Spaces(2), "ab‸", "ab  ‸"),
        (Spaces(8), "ab‸", "ab      ‸"),
        // A tab in the text is four cells wide, two before the next stop.
        (Spaces(3), "a\t‸", "a\t  ‸"),
        (Tab(4), "‸ab", "\t‸ab"),
        (Tab(8), "ab‸", "ab\t‸"),
        (Tab(8), "ab¦cd‸ef", "ab\t‸ef"),
        (Spaces(2), "ab¦cd‸ef", "ab  ‸ef"),
    ] {
        let mut view = with(Language::PlainText, level, before);
        press(&mut view, Key::Tab);
        assert_eq!(shown(&view), after, "{level:?}");
    }
    // Several cursors, each up to its own next stop.
    let mut view = with(Language::PlainText, Spaces(4), "a\nbc‸");
    command(&mut view, Command::AddCursorAbove);
    press(&mut view, Key::Tab);
    assert_eq!(shown(&view), "a   ‸\nbc  ");
}

#[test]
fn a_cursor_that_shows_is_in_sight_with_wider_tabs_too() {
    let window = viewport(160);
    let shows = |view: &TextView| view.place_in(&view.grid(&window), view.cursor).is_some();
    let mut view = with(Language::PlainText, Tab(4), &("\t".repeat(9) + "x‸"));
    view.set_wrapping(false);
    view.rewrap(&window, |view| view.choose_level(Tab(8)));
    assert!(shows(&view));
    assert!(view.scrolled().places().1 > 0.0);
    // One that does not show stays where it is, and so does the window.
    let text = "x\n".repeat(40);
    let mut view = with(Language::PlainText, Tab(4), &format!("‸{text}"));
    view.scroll_to_line(20);
    view.rewrap(&window, |view| view.choose_level(Tab(8)));
    assert_eq!((shows(&view), view.first_line()), (false, 20));
}

#[test]
fn enter_writes_another_level_the_way_the_text_is_indented() {
    for (level, before, after) in [
        (Tab(4), "f() {‸}", "f() {\n\t‸\n}"),
        (Tab(4), "\tf() {‸}", "\tf() {\n\t\t‸\n\t}"),
        (Tab(8), "\tf() {‸", "\tf() {\n\t\t‸"),
        // The same level keeps the blanks as they stand.
        (Tab(4), "    a;‸", "    a;\n    ‸"),
        (Spaces(2), "\ta;‸", "\ta;\n\t‸"),
        // Another one is written anew, up to the cell where it ends.
        (Tab(4), "    f() {‸}", "    f() {\n\t\t‸\n    }"),
        (Tab(4), "  f() {‸", "  f() {\n\t  ‸"),
        (Spaces(2), "\tf() {‸}", "\tf() {\n      ‸\n\t}"),
        (Spaces(3), "   f() {‸", "   f() {\n      ‸"),
    ] {
        let mut view = with(Language::JavaScript, level, before);
        press(&mut view, Key::Enter);
        assert_eq!(shown(&view), after, "{level:?}");
    }
}

#[test]
fn what_ends_a_block_goes_back_by_cells() {
    for (language, level, before, text, after) in [
        (
            Language::JavaScript,
            Tab(4),
            "\tif (x) {\n\t\ta();\n\t\t‸",
            "}",
            "\tif (x) {\n\t\ta();\n\t}‸",
        ),
        // Four spaces are less deep than two tabs, though more bytes.
        (
            Language::JavaScript,
            Tab(4),
            "    if (x) {\n\t\t‸",
            "}",
            "    if (x) {\n    }‸",
        ),
        // A tab is no less deep than four spaces, though fewer bytes.
        (
            Language::JavaScript,
            Spaces(4),
            "\tif (x) {\n    ‸",
            "}",
            "\tif (x) {\n    }‸",
        ),
        // Without the opening one it goes back by a level.
        (Language::JavaScript, Tab(4), "\t\t‸", "}", "\t}‸"),
        (Language::JavaScript, Tab(4), "      ‸", "}", "  }‸"),
        (Language::JavaScript, Spaces(2), "\t‸", "}", "  }‸"),
        (
            Language::Shell,
            Tab(4),
            "\tif x; then\n\t\techo\n\t\tfi‸",
            ";",
            "\tif x; then\n\t\techo\n\tfi;‸",
        ),
        // The line before is less deep, though it has more bytes.
        (
            Language::Shell,
            Tab(4),
            "if x; then\n    echo\n\t\tfi‸",
            ";",
            "if x; then\n    echo\n\tfi;‸",
        ),
        // This word went back already, though it has more bytes.
        (
            Language::Shell,
            Tab(4),
            "\tif x; then\n\t\techo\n    fi‸",
            ";",
            "\tif x; then\n\t\techo\n    fi;‸",
        ),
    ] {
        let mut view = with(language, level, before);
        typed(&mut view, text);
        assert_eq!(shown(&view), after, "{level:?}");
    }
}

/// The lines of `marked` in `language` after Enter at the cursor.
fn after_enter(language: Language, marked: &str) -> String {
    let mut view = view(language, marked);
    press(&mut view, Key::Enter);
    shown(&view)
}

/// Asserts for each line whether Enter at its end goes a level deeper, by
/// `level` more blanks.
fn check_enter(language: Language, level: &str, deeper: &[&str], as_deep: &[&str]) {
    let lines = deeper.iter().map(|line| (line, level));
    for (line, blanks) in lines.chain(as_deep.iter().map(|line| (line, ""))) {
        let own = &line[..line.len() - line.trim_start().len()];
        let expected = format!("{line}\n{own}{blanks}‸");
        assert_eq!(after_enter(language, &format!("{line}‸")), expected);
    }
}

#[test]
fn enter_goes_deeper_after_a_colon_of_python() {
    let deeper = [
        "if x:",
        "    def f(a: int) -> str:  # note",
        "else:",
        "x = {\"a\":",
        "f(lambda x:",
    ];
    let as_deep = ["x = \":\"", "# if x:", "class A: pass", "x = 1", "\"\"\"a:"];
    check_enter(Language::Python, "    ", &deeper, &as_deep);
    let shown = after_enter(Language::Python, "x = {\"a\":‸}");
    assert_eq!(shown, "x = {\"a\":\n    ‸\n}");
    // A mapping in a line of YAML keeps its brace.
    let shown = after_enter(Language::Yaml, "x: {a:‸}");
    assert_eq!(shown, "x: {a:\n  ‸}");
}

#[test]
fn enter_goes_deeper_after_what_needs_an_end_in_ruby() {
    let deeper = [
        "class A < B",
        "def a(b = 1)",
        "  def self.a?",
        "private def a",
        "x.each do |a, b|",
        "loop do",
        "x.map { |a|",
        "x = if a",
        "x ||= begin",
        "when 1 # note",
        "if a then",
        "rescue A => e",
    ];
    let as_deep = [
        "a if b",
        "def a = 1",
        "def a(b = 1) = b",
        "def a; end",
        "if a then b end",
        "case a",
        "end",
        "x = { a: 1 }",
        "x = \"do\"",
        "ending",
        "a || b",
    ];
    check_enter(Language::Ruby, "  ", &deeper, &as_deep);
    let shown = after_enter(Language::Ruby, "x.map { |a|‸}");
    assert_eq!(shown, "x.map { |a|\n  ‸\n}");
}

#[test]
fn enter_goes_deeper_after_what_needs_an_end_in_lua() {
    let deeper = [
        "if a then",
        "for i = 1, 2 do",
        "else",
        "repeat",
        "function a.b:c(d, ...)",
        "local f = function()",
        "f(1, function(x)",
    ];
    let as_deep = [
        "f(a)",
        "x = function() return f(a)",
        "function a() end",
        "-- then",
        "local x = {}",
    ];
    check_enter(Language::Lua, "    ", &deeper, &as_deep);
    let shown = after_enter(Language::Lua, "f(function()‸)");
    assert_eq!(shown, "f(function()\n    ‸)");
}

#[test]
fn enter_goes_deeper_after_the_parameters_of_a_closure() {
    for (language, parameters) in [
        (Language::Kotlin, "x ->"),
        (Language::Groovy, "a, b ->"),
        (Language::Java, "x ->"),
        (Language::Swift, "x in"),
    ] {
        let shown = after_enter(language, &format!("a.map {{ {parameters}‸}}"));
        assert_eq!(shown, format!("a.map {{ {parameters}\n    ‸\n}}"));
        let shown = after_enter(language, &format!("a.map {{ {parameters} b‸"));
        assert_eq!(shown, format!("a.map {{ {parameters} b\n‸"));
    }
}

#[test]
fn the_recipe_of_a_makefile_begins_with_a_tab() {
    let deeper = ["a: b", "%.o: %.c", "a b:: $(C:.c=.o)", "a:"];
    let as_deep = [
        "A = b",
        "a: B = c",
        ".PHONY: a",
        "\tcc a",
        "include a",
        "# a:",
    ];
    check_enter(Language::Makefile, "\t", &deeper, &as_deep);
    // Whatever is said of tabs elsewhere.
    let spaces = Properties::of_pairs("indent_style = space\nindent_size = 2");
    let mut makefile = view(Language::Makefile, "a: b‸");
    makefile.set_properties(spaces);
    press(&mut makefile, Key::Enter);
    assert_eq!(shown(&makefile), "a: b\n\t‸");
    assert_eq!(makefile.indentation().level(), Tab(2));
}

#[test]
fn enter_goes_deeper_after_a_tag_of_xml_whatever_its_name() {
    let deeper = ["<a>", "<br>", "    <größe b=\"c\">", "<a><b>"];
    let as_deep = [
        "<a/>",
        "<a></a>",
        "<?xml version=\"1.0\"?>",
        "<!-- <a>",
        "<!DOCTYPE a>",
    ];
    check_enter(Language::Xml, "    ", &deeper, &as_deep);
    let shown = after_enter(Language::Xml, "<br>‸</br>");
    assert_eq!(shown, "<br>\n    ‸\n</br>");
    // An element of HTML that has no closing tag opens nothing.
    assert_eq!(after_enter(Language::Html, "<br>‸"), "<br>\n‸");
}

/// What the language is written with, before its lines show something else.
#[test]
fn a_new_text_is_indented_as_is_usual_in_its_language() {
    for (language, level) in [
        (Language::Go, Tab(4)),
        (Language::Makefile, Tab(4)),
        (Language::Ruby, Spaces(2)),
        (Language::Dart, Spaces(2)),
        (Language::Hcl, Spaces(2)),
        (Language::R, Spaces(2)),
        (Language::Yaml, Spaces(2)),
        (Language::Python, Spaces(4)),
        (Language::Java, Spaces(4)),
    ] {
        let view = view(language, "‸");
        assert_eq!(view.indentation().level(), level, "{language:?}");
    }
    let levels = Level::choices(Language::Makefile, [Spaces(3), Tab(16)]);
    assert!(levels.iter().all(|level| matches!(level, Tab(_))));
    let go = view(Language::Go, "a {\n  b\n}\nc {\n  d\n}‸");
    assert_eq!(go.indentation().level(), Spaces(2));
}

#[test]
fn the_words_that_end_a_block_go_back_a_level() {
    for (language, before, text, after) in [
        (
            Language::Python,
            "if a:\n    b\n    else‸",
            ":",
            "if a:\n    b\nelse:‸",
        ),
        (
            Language::Python,
            "try:\n    a\n    except‸",
            " ",
            "try:\n    a\nexcept ‸",
        ),
        // The block of the line before stands in it.
        (
            Language::Python,
            "    if a: b\n    else‸",
            ":",
            "    if a: b\n    else:‸",
        ),
        (
            Language::Python,
            "if a:\n    elsewhere‸",
            " ",
            "if a:\n    elsewhere ‸",
        ),
        (
            Language::Python,
            "if a:\n    b\n    else‸",
            "x",
            "if a:\n    b\n    elsex‸",
        ),
        (
            Language::Ruby,
            "  case a\n  when‸",
            " ",
            "  case a\n  when ‸",
        ),
        (
            Language::Ruby,
            "case a\nwhen 1\n  b\n  when‸",
            " ",
            "case a\nwhen 1\n  b\nwhen ‸",
        ),
        (
            Language::Ruby,
            "  when 1 then a\n  else‸",
            " ",
            "  when 1 then a\n  else ‸",
        ),
        (Language::Ruby, "a do\n  b\n  end‸", ".", "a do\n  b\nend.‸"),
        (
            Language::Ruby,
            "a do\n  b\n  end‸ c",
            " ",
            "a do\n  b\n  end ‸ c",
        ),
        (
            Language::Lua,
            "f(function()\n    a\n    end‸)",
            ",",
            "f(function()\n    a\nend,‸)",
        ),
        (
            Language::Lua,
            "if a then\n    b\n    elseif‸",
            " ",
            "if a then\n    b\nelseif ‸",
        ),
        (
            Language::Lua,
            "if a then\n    end‸",
            ";",
            "if a then\nend;‸",
        ),
        // The words of one language say nothing in another.
        (
            Language::JavaScript,
            "a {\n    b\n    end‸",
            " ",
            "a {\n    b\n    end ‸",
        ),
        (
            Language::Shell,
            "if a; then\n    b\n    fi‸",
            ")",
            "if a; then\n    b\n    fi)‸",
        ),
    ] {
        let mut view = view(language, before);
        typed(&mut view, text);
        assert_eq!(shown(&view), after, "{language:?} {before:?}");
    }
    // Enter behind them, also behind a bracket that closes around them.
    for (language, before, after) in [
        (Language::Ruby, "def a\n  b\n  end‸", "def a\n  b\nend\n‸"),
        (
            Language::Lua,
            "f(function()\n    a\n    end)‸",
            "f(function()\n    a\nend)\n‸",
        ),
        (
            Language::Lua,
            "function f()\n    end‸",
            "function f()\nend\n‸",
        ),
        // It went back already.
        (
            Language::Lua,
            "    if a then\n        b\n    end‸",
            "    if a then\n        b\n    end\n    ‸",
        ),
    ] {
        assert_eq!(after_enter(language, before), after, "{before:?}");
    }
}

#[test]
fn lines_shift_by_a_level_of_the_text() {
    for (level, before, deeper, less_deep) in [
        (
            Tab(4),
            "¦a\n\n  b\n\t\tc\n     d‸",
            "¦\ta\n\n\t  b\n\t\t\tc\n\t\t d‸",
            "¦a\n\nb\n\tc\n d‸",
        ),
        (
            Tab(8),
            "¦a\n\t  b\n    c‸",
            "¦\ta\n\t\t  b\n\t    c‸",
            "¦a\n  b\nc‸",
        ),
        (
            Spaces(2),
            "¦ a\n   b\n\tc\n    d‸",
            "¦   a\n     b\n      c\n      d‸",
            "¦a\n b\n  c\n  d‸",
        ),
        // Blanks alone are a line like others.
        (Spaces(3), "¦x\n  \ny‸", "¦   x\n     \n   y‸", "¦x\n\ny‸"),
    ] {
        let mut view = with(Language::PlainText, level, before);
        assert!(press_with(&mut view, Key::Tab, false));
        assert_eq!(shown(&view), deeper, "{level:?}");
        command(&mut view, Command::Undo);
        assert_eq!(shown(&view), before);
        assert!(press_with(&mut view, Key::Tab, true));
        assert_eq!(shown(&view), less_deep, "{level:?}");
    }
}

#[test]
fn a_cursor_goes_as_far_as_the_text_of_its_line() {
    for (level, to_do, before, after) in [
        // Behind the blanks it stays at its place in the text.
        (Tab(4), Command::IndentLines, "    a‸b", "\t\ta‸b"),
        (Tab(4), Command::UnindentLines, "        ‸ab", "\t‸ab"),
        (Spaces(4), Command::IndentLines, "‸ab", "    ‸ab"),
        // Between them it goes by as many cells.
        (Spaces(4), Command::IndentLines, "  ‸    a", "      ‸    a"),
        (Spaces(4), Command::UnindentLines, "  ‸    a", "‸  a"),
        (Spaces(4), Command::UnindentLines, "     ‸ a", " ‸ a"),
        (Tab(4), Command::UnindentLines, "\t‸\ta", "‸\ta"),
        (Tab(4), Command::IndentLines, "    ‸    a", "\t\t‸\ta"),
        // The last place before a cell inside a tab.
        (Tab(4), Command::IndentLines, "  ‸      a", "\t‸\t\ta"),
    ] {
        let mut view = with(Language::PlainText, level, before);
        assert!(command(&mut view, to_do), "{before:?}");
        assert_eq!(shown(&view), after, "{level:?}, {to_do:?}");
    }
}

#[test]
fn the_level_is_that_of_the_user_before_that_of_the_text() {
    let mut view = view(Language::Json, "{‸}");
    assert_eq!(view.indentation().level(), Spaces(2));
    view.choose_level(Tab(8));
    assert_eq!(view.indentation().level(), Tab(8));
    // YAML has none, and the next language has it again.
    view.choose_language(Language::Yaml);
    assert_eq!(view.indentation().level(), Spaces(2));
    assert_eq!(view.chosen_level(), Some(Tab(8)));
    view.choose_language(Language::Rust);
    assert_eq!(view.indentation().level(), Tab(8));
    // The level that the text has of itself is no choice, so that it goes
    // on following the text.
    view.choose_level(Spaces(4));
    assert_eq!(view.chosen_level(), None);
    view.choose_language(Language::Json);
    assert_eq!(view.indentation().level(), Spaces(2));
}

#[test]
fn the_level_of_the_text_is_found_when_it_is_read_and_not_while_typing() {
    let file = |text: &str| TextFile {
        text: Rope::from(text),
        ..TextFile::default()
    };
    let properties = Properties::default();
    let mut view = TextView::of_file(file("a {\n  b\n}\n"), PathBuf::from("a.rs"), properties);
    assert_eq!(view.indentation().level(), Spaces(2));
    typed(&mut view, "\tx\n\ty\n\tz\n");
    assert_eq!(view.indentation().level(), Spaces(2));
    // Another program wrote it anew.
    view.reload(file("a {\n\tb\n}\n"));
    assert_eq!(view.indentation().level(), Tab(4));
    // What the `.editorconfig` files say comes first, and a choice of the
    // user before that.
    view.set_properties(Properties::of_pairs(
        "indent_size = 3\nindent_style = space",
    ));
    assert_eq!(view.indentation().level(), Spaces(3));
    view.choose_level(Spaces(5));
    view.set_properties(Properties::of_pairs("indent_style = tab\ntab_width = 8"));
    assert_eq!(view.indentation().level(), Spaces(5));
    assert_eq!(view.own_level(), Tab(8));
    // Another name can bring other properties and another language.
    view.choose_level(Tab(8));
    view.set_path(PathBuf::from("a.yaml"), Properties::default());
    assert_eq!(view.indentation().level(), Spaces(2));
}

#[test]
fn a_tab_shows_as_wide_as_the_text_has_it() {
    let mut view = view(Language::PlainText, "a\tb\n0123456789‸");
    // The cell under the cursor of the second line, and what Go to Line
    // says of the place behind the tab.
    for (width, up, column) in [(1, 3, 3), (2, 3, 3), (4, 2, 5), (8, 1, 9)] {
        view.choose_level(Tab(width));
        assert_eq!(view.line_and_column(2), (1, column), "{width}");
        assert_eq!(view.place_at(1, column), 2, "{width}");
        view.cursor = 4 + 4;
        press(&mut view, Key::Up);
        assert_eq!(view.cursor, up, "{width}");
    }
    // Another width makes the cursor forget the cell it came from.
    view.choose_level(Tab(8));
    view.cursor = 4 + 9;
    press(&mut view, Key::Up);
    assert!(view.goal_column.is_some());
    view.rewrap(&viewport(160), |view| view.choose_level(Tab(2)));
    assert_eq!(view.goal_column, None);
    // The same one does not.
    press(&mut view, Key::Down);
    let goal = view.goal_column;
    assert!(goal.is_some());
    view.set_properties(Properties::of_pairs("indent_style = tab\ntab_width = 2"));
    assert_eq!(view.goal_column, goal);
}
