//! What Markdown says, as a short text for each block: the kind, the lines and what
//! stands in it.

use std::fmt::Write as _;

use super::{Align, Block, Kind, Length, Look, Part, plain, read};

/// `parts` with signs around what has a look: `*bold*`, `/slanted/`, `-struck-`,
/// `code` in backquotes, a key in braces, a link as `<text|address>`, a picture as
/// `{name|path}` and a break as `\`.
fn told(parts: &[Part]) -> String {
    let mut text = String::new();
    for part in parts {
        let (own, link) = match part {
            Part::Break => ("\\".to_owned(), None),
            Part::Picture(picture) => {
                let mut own = format!("{{{}|{}", picture.name, picture.source);
                if let Some(dark) = &picture.dark {
                    let _ = write!(own, "|{dark}");
                }
                for length in [picture.width, picture.height].into_iter().flatten() {
                    let _ = match length {
                        Length::Pixels(count) => write!(own, "|{count}"),
                        Length::Percent(count) => write!(own, "|{count}%"),
                    };
                }
                own.push('}');
                (own, picture.link.clone())
            }
            Part::Run(run) => {
                let mut own = run.text.clone();
                for (look, begin, end) in [
                    (Look::CODE, "`", "`"),
                    (Look::KEY, "{", "}"),
                    (Look::STRUCK, "-", "-"),
                    (Look::ITALIC, "/", "/"),
                    (Look::BOLD, "*", "*"),
                ] {
                    if run.look.has(look) {
                        own = format!("{begin}{own}{end}");
                    }
                }
                (own, run.link.clone())
            }
        };
        match link {
            Some(link) => {
                let _ = write!(text, "<{own}|{link}>");
            }
            None => text.push_str(&own),
        }
    }
    text
}

/// `blocks`, a line for each, indented by `depth`.
fn lines_of(blocks: &[Block], depth: usize, lines: &mut Vec<String>) {
    let before = "  ".repeat(depth);
    for block in blocks {
        let place = format!("{}-{}", block.lines.start, block.lines.end);
        let align = |align: &Align| match align {
            Align::Left => "",
            Align::Center => " center",
            Align::Right => " right",
        };
        match &block.kind {
            Kind::Heading(level, side, parts) => {
                let text = told(parts);
                lines.push(format!("{before}h{level} {place}{}: {text}", align(side)));
            }
            Kind::Paragraph(side, parts) => {
                let text = told(parts);
                lines.push(format!("{before}p {place}{}: {text}", align(side)));
            }
            Kind::Code {
                language,
                text,
                first,
            } => {
                let name = language.name(crate::ui::Language::English);
                lines.push(format!("{before}code {place} {name} {first}: {text:?}"));
            }
            Kind::Quote(note, inner) => {
                let note = note.map_or(String::new(), |note| format!(" {note:?}"));
                lines.push(format!("{before}quote {place}{note}"));
                lines_of(inner, depth + 1, lines);
            }
            Kind::List {
                start,
                is_tight,
                items,
            } => {
                let start = start.map_or(String::new(), |start| format!(" {start}"));
                let room = if *is_tight { "" } else { " loose" };
                lines.push(format!("{before}list {place}{start}{room}"));
                for item in items {
                    let task = match item.task {
                        None => "",
                        Some(false) => " [ ]",
                        Some(true) => " [x]",
                    };
                    let place = format!("{}-{}", item.lines.start, item.lines.end);
                    lines.push(format!("{before}- {place}{task}"));
                    lines_of(&item.blocks, depth + 1, lines);
                }
            }
            Kind::Table {
                columns,
                has_head,
                rows,
            } => {
                let head = if *has_head { "" } else { " without head" };
                lines.push(format!("{before}table {place}{head} {columns}"));
                for row in rows {
                    let cell = |own: &Vec<Block>| match own.as_slice() {
                        [
                            Block {
                                kind: Kind::Paragraph(side, parts),
                                ..
                            },
                        ] => format!("{}{}", told(parts), align(side)),
                        own => {
                            let mut lines = Vec::new();
                            lines_of(own, 0, &mut lines);
                            lines.join("; ")
                        }
                    };
                    let cells: Vec<String> = row.cells.iter().map(cell).collect();
                    lines.push(format!("{before}| {} {}", row.line, cells.join(" | ")));
                }
            }
            Kind::Rule => lines.push(format!("{before}rule {place}")),
        }
    }
}

fn blocks(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    lines_of(&read(text), 0, &mut lines);
    lines
}

/// The running text of a single paragraph.
fn inline(text: &str) -> String {
    let all = read(text);
    match all.as_slice() {
        [] => String::new(),
        [
            Block {
                kind: Kind::Paragraph(_, parts),
                ..
            },
        ] => told(parts),
        _ => format!("{:?}", blocks(text)),
    }
}

#[test]
fn headings_have_a_level_and_no_signs_at_their_end() {
    assert_eq!(
        blocks("# One\n## Two ##\n###### Six\n####### none\n#none\n#\n### C#\n### a \\#\n"),
        [
            "h1 0-1: One",
            "h2 1-2: Two",
            "h6 2-3: Six",
            "p 3-5: ####### none #none",
            "h1 5-6: ",
            "h3 6-7: C#",
            "h3 7-8: a #",
        ]
    );
    assert_eq!(
        blocks("One\n===\nTwo\nlines *too*\n---\n   Three\n--\n\n=\n---\n"),
        [
            "h1 0-2: One",
            "h2 2-5: Two lines /too/",
            "h2 5-7: Three",
            "h2 8-10: =",
        ]
    );
    // Four blanks make it a text that goes on, and a quote has headings of its own.
    assert_eq!(
        blocks("a\n    # b\n\n> c\n---\n"),
        ["p 0-2: a # b", "quote 3-4", "  p 3-4: c", "rule 4-5"]
    );
}

#[test]
fn a_paragraph_goes_on_until_something_else_begins() {
    assert_eq!(
        blocks("one\n  two  \nthree\\\nfour\n\n\nfive\n***\nsix\n> seven\neight\n\nnine"),
        [
            "p 0-4: one two\\three\\four",
            "p 6-7: five",
            "rule 7-8",
            "p 8-9: six",
            "quote 9-11",
            "  p 9-11: seven eight",
            "p 12-13: nine",
        ]
    );
    assert_eq!(inline("one \ntwo"), "one two");
    assert_eq!(blocks(""), [""; 0]);
    assert_eq!(blocks("\n \n\t\n"), [""; 0]);
    assert_eq!(blocks("a\r\nb\r\n\r\nc\r\n"), ["p 0-2: a b", "p 3-4: c"]);
}

#[test]
fn code_stands_between_fences_or_is_indented() {
    assert_eq!(
        blocks("```rust\nfn a() {}\n\n  b\n```\n~~~ sh -x\n```\n~~~~\nc\n"),
        [
            "code 0-5 Rust 1: \"fn a() {}\\n\\n  b\"",
            "code 5-8 Shell Script 6: \"```\"",
            "p 8-9: c",
        ]
    );
    // The fence can be indented, and one without an end goes to that of its block.
    assert_eq!(
        blocks("  ```\n  a\n    b\n c\n  ```\n> ```\n> d\ne\n\n```\nf"),
        [
            "code 0-5 Plain Text 1: \"a\\n  b\\nc\"",
            "quote 5-7",
            "  code 5-7 Plain Text 6: \"d\"",
            "p 7-8: e",
            "code 9-11 Plain Text 10: \"f\"",
        ]
    );
    assert_eq!(
        blocks("    a\n\n\tb\n     c\n\n\nd\n    e\n"),
        ["code 0-4 Plain Text 0: \"a\\n\\nb\\n c\"", "p 6-8: d e",]
    );
    // A shorter fence in it is a part of the code, and in a quote it is indented from
    // behind the blank that belongs to the mark.
    assert_eq!(
        blocks("~~~~\n~~~\n~~~~\n>     a\n"),
        [
            "code 0-3 Plain Text 1: \"~~~\"",
            "quote 3-4",
            "  code 3-4 Plain Text 3: \"a\"",
        ]
    );
    // A backquote behind the fence makes it code in a text.
    assert_eq!(inline("``` a ``` b"), "`a` b");
}

#[test]
fn quotes_hold_blocks_and_can_be_notes() {
    assert_eq!(
        blocks("> # a\n>b\nc\n>\n> - d\n>> e\n"),
        [
            "quote 0-6",
            "  h1 0-1: a",
            "  p 1-3: b c",
            "  list 4-5",
            "  - 4-5",
            "    p 4-5: d",
            "  quote 5-6",
            "    p 5-6: e",
        ]
    );
    assert_eq!(
        blocks("> [!WARNING]\n> Hot.\n>\n> Really.\n\n> [!tip]\n\n> [!other]\n> a\n"),
        [
            "quote 0-4 Warning",
            "  p 1-2: Hot.",
            "  p 3-4: Really.",
            "quote 5-6 Tip",
            "quote 7-9",
            "  p 7-9: [!other] a",
        ]
    );
}

#[test]
fn lists_lie_in_each_other_by_their_indentation() {
    assert_eq!(
        blocks("- a\n  b\n- c\n  - d\n    1. e\n- [x] f\n- [ ] g\n- [ ]h\n"),
        [
            "list 0-8",
            "- 0-2",
            "  p 0-2: a b",
            "- 2-5",
            "  p 2-3: c",
            "  list 3-5",
            "  - 3-5",
            "    p 3-4: d",
            "    list 4-5 1",
            "    - 4-5",
            "      p 4-5: e",
            "- 5-6 [x]",
            "  p 5-6: f",
            "- 6-7 [ ]",
            "  p 6-7: g",
            "- 7-8",
            "  p 7-8: [ ]h",
        ]
    );
    // Another mark begins another list, and a number tells where it begins.
    assert_eq!(
        blocks("- a\n* b\n3. c\n4. d\n5) e\n"),
        [
            "list 0-1",
            "- 0-1",
            "  p 0-1: a",
            "list 1-2",
            "- 1-2",
            "  p 1-2: b",
            "list 2-4 3",
            "- 2-3",
            "  p 2-3: c",
            "- 3-4",
            "  p 3-4: d",
            "list 4-5 5",
            "- 4-5",
            "  p 4-5: e",
        ]
    );
}

#[test]
fn a_blank_line_gives_the_entries_of_a_list_room() {
    let first = |text: &str| blocks(text).remove(0);
    assert_eq!(first("- a\n- b\n"), "list 0-2");
    assert_eq!(first("- a\n\n- b\n"), "list 0-3 loose");
    assert_eq!(first("- a\n\n  b\n- c\n"), "list 0-4 loose");
    assert_eq!(first("- a\n  - b\n\n    c\n- d\n"), "list 0-5");
    assert_eq!(first("- a\n  ```\n  b\n\n\n  ```\n- c\n"), "list 0-7");
    assert_eq!(first("- a\n- b\n\n\nc\n"), "list 0-2");
}

#[test]
fn what_looks_like_an_entry_can_be_text() {
    // In the middle of a paragraph a list begins with a one, and never empty.
    assert_eq!(inline("a\n14. b"), "a 14. b");
    assert_eq!(inline("a\n+\nb"), "a + b");
    assert_eq!(blocks("a\n-\nb"), ["h2 0-2: a", "p 2-3: b"]);
    assert_eq!(
        blocks("a\n1. b\n"),
        ["p 0-1: a", "list 1-2 1", "- 1-2", "  p 1-2: b"]
    );
    assert_eq!(inline("-a"), "-a");
    assert_eq!(inline("1234567890. a"), "1234567890. a");
    // An entry that begins with an empty line, and one with code.
    assert_eq!(
        blocks("-\n  a\n-\n\n  b\n"),
        ["list 0-3", "- 0-2", "  p 1-2: a", "- 2-3", "p 4-5: b",]
    );
    assert_eq!(
        blocks("-     a\n\n  b\n"),
        [
            "list 0-3 loose",
            "- 0-3",
            "  code 0-1 Plain Text 0: \"a\"",
            "  p 2-3: b",
        ]
    );
    // A tab goes on to its stop.
    assert_eq!(
        blocks("-\ta\n\n\tb\n- c\n\n\t\td\n"),
        [
            "list 0-6 loose",
            "- 0-3",
            "  p 0-1: a",
            "  p 2-3: b",
            "- 3-6",
            "  p 3-4: c",
            "  code 5-6 Plain Text 5: \"  d\"",
        ]
    );
}

#[test]
fn tables_have_the_columns_of_their_head() {
    assert_eq!(
        blocks("| a | *b* | c |\n|:--|:-:|--:|\n| 1 | 2 |\n| `x\\|y` | 4 | 5 | 6 |\nd | e\n\nf\n"),
        [
            "table 0-5 3",
            "| 0 a | /b/ center | c right",
            "| 2 1 | 2 center",
            "| 3 `x|y` | 4 center | 5 right",
            "| 4 d | e center",
            "p 6-7: f",
        ]
    );
    // What stands before the head stays a paragraph, and another block ends it.
    assert_eq!(
        blocks("text\na | b\n- | -\n---|---\n1 | 2\n> c\n"),
        [
            "p 0-2: text a | b",
            "list 2-5",
            "- 2-5",
            "  p 2-5: | - ---|--- 1 | 2",
            "quote 5-6",
            "  p 5-6: c",
        ]
    );
    assert_eq!(
        blocks("text\na | b\n---|---\n1 | 2\n> c\n"),
        [
            "p 0-1: text",
            "table 1-4 2",
            "| 1 a | b",
            "| 3 1 | 2",
            "quote 4-5",
            "  p 4-5: c",
        ]
    );
    // The head has as many cells as the dashes, and a row of dashes alone is a line.
    assert_eq!(blocks("a | b\n---"), ["h2 0-2: a | b"]);
    assert_eq!(inline("a\n:-:"), "a :-:");
    assert_eq!(inline("a | b\n---|---|---"), "a | b ---|---|---");
    assert_eq!(blocks("| a |\n| --- |\n"), ["table 0-2 1", "| 0 a"]);
}

#[test]
fn emphasis_goes_by_what_stands_beside_its_signs() {
    for (text, expected) in [
        ("*a* _b_ **c** __d__", "/a/ /b/ *c* *d*"),
        ("***a***", "*/a/*"),
        ("***a** b*", "*/a/*/ b/"),
        ("***a* b**", "*/a/** b*"),
        ("**a *b* c**", "*a **/b/** c*"),
        ("*a **b** c*", "/a /*/b/*/ c/"),
        ("a * b * c", "a * b * c"),
        ("snake_case_name and _a_b", "snake_case_name and _a_b"),
        ("a*b*c", "a/b/c"),
        ("a_b_ c", "a_b_ c"),
        ("**a*", "*/a/"),
        ("*a**", "/a/*"),
        ("*foo**bar**baz*", "/foo/*/bar/*/baz/"),
        ("*foo**bar*", "/foo**bar/"),
        (
            "**Gomphocarpus (*Asclepias*)**",
            "*Gomphocarpus (**/Asclepias/**)*",
        ),
        ("\\*a\\* \\a \\\\", "*a* \\a \\"),
        ("~~a~~ ~b~ ~~~c~~~ ~~d~", "-a- -b- ~~~c~~~ ~~d~"),
        ("**a\nb**", "*a b*"),
        ("*a", "*a"),
        ("**", "**"),
        ("*Menu\u{308}*s", "/Menu\u{308}/s"),
        ("**\u{ab}a\u{bb}** b", "*\u{ab}a\u{bb}* b"),
    ] {
        assert_eq!(inline(text), expected, "{text}");
    }
}

#[test]
fn marks_lie_in_each_other_only_so_deep() {
    for mark in ["> ", "- "] {
        let text = format!("{}a", mark.repeat(20_000));
        let mut depth = 0;
        let mut blocks = read(&text);
        while let Some(block) = blocks.pop() {
            match block.kind {
                Kind::Quote(_, inner) => blocks = inner,
                Kind::List { mut items, .. } => blocks = items.remove(0).blocks,
                _ => break,
            }
            depth += 1;
        }
        assert!((10..30).contains(&depth), "{depth}");
    }
}

/// Each picture has the names of those in it as well.
#[test]
fn the_name_of_a_picture_has_an_end() {
    let text = |times: usize| "![a".repeat(times) + &"](x)".repeat(times);
    let letters = |times: usize| inline(&text(times)).matches('a').count();
    assert_eq!([letters(10), letters(999), letters(3_000)], [10, 999, 999]);
}

#[test]
fn code_in_a_text_keeps_its_signs() {
    for (text, expected) in [
        ("`a` b", "`a` b"),
        ("`` a`b ``", "`a`b`"),
        ("`*a*` *`b`*", "`*a*` /`b`/"),
        ("`a", "`a"),
        ("``a`", "``a`"),
        ("`a\nb`", "`a b`"),
        ("` `", "` `"),
        ("`a `\nb", "`a ` b"),
        ("`\\`", "`\\`"),
        ("`&amp;` &amp; &nope;", "`&amp;` & &nope;"),
        ("a  b\tc `d  e`", "a b c `d  e`"),
    ] {
        assert_eq!(inline(text), expected, "{text}");
    }
}

#[test]
fn links_lead_to_an_address_or_to_a_name_for_one() {
    for (text, expected) in [
        ("[a](b.md)", "<a|b.md>"),
        ("[a *b*](<c d> \"title\") e", "<a |c d></b/|c d> e"),
        ("[a](b(c)d) [e](f 'g')", "<a|b(c)d> <e|f>"),
        ("[a](b c)", "[a](b c)"),
        ("[a]( )", "a"),
        ("[a](<b>\"c\")", "[a](*\"c\")*"),
        ("[a](b\\)c&amp;d)", "<a|b)c&d>"),
        (
            "[a][One] [one][] [ONE]\n\n[one]: x",
            "<a|x> <one|x> <ONE|x>",
        ),
        ("[a] [one]\n\n[one]:\n  <x y>\n  'title'", "[a] <one|x y>"),
        ("[a][b]", "[a][b]"),
        ("[a [b](c) d](e)", "[a <b|c> d](e)"),
        ("[![a](b)](c)", "<{a|b}|c>"),
        ("![a *b* c](d) !e", "{a b c|d} !e"),
        ("*[a*](b)", "*<a*|b>"),
        ("[*a](b)*", "<*a|b>*"),
        (
            "<https://a.ch/b?c> <a@example.org> <a:b c>",
            "<https://a.ch/b?c|https://a.ch/b?c> <a@example.org|mailto:a@example.org> <a:b c>",
        ),
        (
            "https://a.ch/b_c_d.",
            "<https://a.ch/b_c_d|https://a.ch/b_c_d>.",
        ),
        (
            "(www.a.ch/b(c)) xhttps://d",
            "(<www.a.ch/b(c)|https://www.a.ch/b(c)>) xhttps://d",
        ),
        ("`https://a.ch` www.", "`https://a.ch` www."),
        ("www.a https://.a www..a.b", "www.a https://.a www..a.b"),
        ("[https://a.ch](b)", "<https://a.ch|b>"),
    ] {
        assert_eq!(inline(text), expected, "{text}");
    }
    // A definition alone shows nothing, and one behind a text is none.
    assert_eq!(blocks("[a]: b\n[c]: d 'e'\nf\n"), ["p 2-3: f"]);
    assert_eq!(inline("[a]\n\n[a]: b\n[A]: c"), "<a|b>");
    assert_eq!(inline("a\n[b]: c"), "a [b]: c");
    assert_eq!(inline("[a]: b c"), "[a]: b c");
    assert_eq!(inline("[a]: b\n'c' d"), "'c' d");
}

#[test]
fn html_shows_its_text_and_its_pictures() {
    for (text, expected) in [
        ("a <b>b <i>c</i></b> d", "a *b **/c/* d"),
        ("press <kbd>Ctrl</kbd>+<kbd>C</kbd>", "press {Ctrl}+{C}"),
        ("a<br>b<br/>c", "a\\b\\c"),
        ("a <!-- b --> c", "a c"),
        ("<a href=\"x\">b</a>", "<b|x>"),
        (
            "a <img src=b.png alt='c' width=50% height=\"20px\">",
            "a {c|b.png|50%|20}",
        ),
        ("a <nothing>b</nothing> <3 <a", "a b <3 <a"),
        ("**a <b** c", "*a <b* c"),
        ("**a <b title='**'>c", "**a *c*"),
    ] {
        assert_eq!(inline(text), expected, "{text}");
    }
}

#[test]
fn stretches_of_html_become_blocks() {
    assert_eq!(
        blocks(
            "<p align=\"center\">\n  <img src=\"a.png\" width=\"96\">\n  <br>\n  A &amp;\n  b\n</p>\n\n\
             <h2 align=center>Two</h2>\n\n<!-- hidden\n\nstill -->\nc\n"
        ),
        [
            "p 1-5 center: {|a.png|96}\\A & b",
            "h2 7-8 center: Two",
            "p 12-13: c",
        ]
    );
    // What follows stands in the middle until the tag ends.
    assert_eq!(
        blocks("<div align=\"center\">\n\n# a\n\nb\n\n</div>\n\nc\n"),
        ["h1 2-3 center: a", "p 4-5 center: b", "p 8-9: c"]
    );
    assert_eq!(
        blocks("<details>\n<summary>a</summary>\n\nb\n\n</details>\n"),
        ["p 1-2: *a*", "p 3-4: b"]
    );
    // A paragraph of its own is not in that of the tag.
    assert_eq!(blocks("<p align=\"center\">\n\nb\n\n</p>\n"), ["p 2-3: b"]);
    // Nobody has to write the ends of entries.
    assert_eq!(
        blocks("<ul><li>a<li>b</ul>\n"),
        ["list 0-1", "- 0-1", "  p 0-1: a", "- 0-1", "  p 0-1: b",]
    );
    assert_eq!(
        blocks("<table>\n<tr><th>a</th><th>b</th></tr>\n<tr><td align=right>1<td>2\n</table>\n"),
        ["table 0-4 2", "| 1 *a* | *b*", "| 2 1 right | 2"]
    );
    assert_eq!(
        blocks("<ul>\n<li>a</li>\n<li>b\n<ol start=3><li>c</ol>\n</ul>\n<hr>\n"),
        [
            "list 0-5",
            "- 1-2",
            "  p 1-2: a",
            "- 2-5",
            "  p 2-3: b",
            "  list 3-4 3",
            "  - 3-4",
            "    p 3-4: c",
            "rule 5-6",
        ]
    );
    assert_eq!(
        blocks(
            "<pre><code>a &lt;b&gt;\n  c</code></pre>\n<script>\nd\n</script>\n<style>e</style>\nf\n"
        ),
        ["code 0-2 Plain Text 0: \"a <b>\\n  c\"", "p 6-7: f"]
    );
}

/// A blank line ends a stretch of HTML but none of its tags, and a table that holds
/// Markdown is one table.
#[test]
fn tags_stay_open_around_markdown() {
    let text = "<table>\n<tr>\n<th>One</th>\n<th>Two</th>\n</tr>\n<tr>\n<td>\n\n```rust\na\n```\n\n\
                </td>\n<td>\n\n- b\n\n</td>\n</tr>\n\n<tr><td>c</td></tr>\n</table>\n\nd\n";
    assert_eq!(
        blocks(text),
        [
            "table 0-22 2",
            "| 1 *One* | *Two*",
            "| 5 code 8-11 Rust 9: \"a\" | list 15-16; - 15-16;   p 15-16: b",
            "| 20 c",
            "p 23-24: d",
        ]
    );
    // The widest row says how many columns there are.
    assert_eq!(
        blocks("<table><tr><td>a</td></tr><tr><td>b</td><td>c</td></tr></table>\n"),
        ["table 0-1 without head 2", "| 0 a", "| 0 b | c"]
    );
    // A cell needs no row, and one without a table is a text.
    assert_eq!(
        blocks("<table><td>a<td>b</table>\n"),
        ["table 0-1 without head 2", "| 0 a | b"]
    );
    assert_eq!(
        blocks("<tr><td>a</td><td>b</td></tr>\n"),
        ["p 0-1: a", "p 0-1: b"]
    );
    // What stands in a table and in no cell comes before it.
    assert_eq!(
        blocks("<table>\na\n<tr>b<td>c</td></tr>\n\nd\n\n</table>\n"),
        [
            "p 1-2: a",
            "p 2-3: b",
            "p 4-5: d",
            "table 4-7 without head 1",
            "| 2 c",
        ]
    );
    assert_eq!(
        blocks("<table><thead>a<tr><th>b</th></tr></thead></table>\n"),
        ["p 0-1: a", "table 0-1 1", "| 0 *b*"]
    );
    // In a list it belongs to the entry before it.
    assert_eq!(
        blocks("<ul>\na\n<li>b</li>\n<ul><li>c</li></ul>\n\nd\n\n</ul>\n"),
        [
            "p 1-2: a",
            "list 1-8",
            "- 2-6",
            "  p 2-3: b",
            "  list 3-4",
            "  - 3-4",
            "    p 3-4: c",
            "  p 5-6: d",
        ]
    );
    // So does a heading, and the look of a head, but no link, whose end can stand in
    // what is no stretch of HTML, or be missing.
    assert_eq!(
        blocks("<h2 align=center>\n\na\n\n</h2>\n<a href=b><i>\n\n![](c) d\n\n</i></a>\n\ne\n"),
        ["h2 2-3 center: a", "p 7-8: {|c} d", "p 11-12: e"]
    );
    for text in ["<table><tr><th>", "<table><tr><th><i>"] {
        assert_eq!(
            blocks(&format!("{text}\n\n`a` *b*\n\n</th></tr></table>\n")),
            ["table 0-5 1", "| 0 *`a`** **/b/*"]
        );
    }
    // Without an end it goes as far as what stands in it.
    assert_eq!(
        blocks("<table><td>\n\na\n\nb\n"),
        ["table 0-5 without head 1", "| 0 p 2-3: a; p 4-5: b"]
    );
    let many = format!("<table><tr>{}</table>\n", "<td>a".repeat(200));
    assert_eq!(blocks(&many)[0], "table 0-1 without head 128");
    // No list begins with a number that has no next one.
    let text = "<ol start=18446744073709551615><li>a</ol>\n";
    assert_eq!(blocks(text), ["list 0-1 1", "- 0-1", "  p 0-1: a"]);
    // The text behind one that hides its own shows.
    assert_eq!(blocks("<title>a\n\nb\n"), ["p 2-3: b"]);
}

#[test]
fn a_tag_can_be_what_a_link_leads_to() {
    let text = "a <b\n<a id=\"readme-top\"></a>\n<!-- <i id=d> -->\n\nb <a name='c'>\n";
    assert_eq!(super::line_of(text, "readme-top"), Some(1));
    assert_eq!(super::line_of(text, "c"), Some(4));
    for missing in ["", "d", "readme", "a"] {
        assert_eq!(super::line_of(text, missing), None, "{missing}");
    }
}

#[test]
fn a_picture_can_have_one_for_the_dark() {
    let text = "<picture>\n  <source media=\"(prefers-color-scheme: dark)\" srcset=\"d.png 2x\">\n  \
                <img src=\"a.png\" alt=\"b\">\n</picture>\n";
    assert_eq!(inline(text), "{b|a.png|d.png}");
    let text = "<picture><source media='(prefers-color-scheme:light)' srcset='l.png'>\
                <img src='a.png'></picture> <img src=c.png>";
    assert_eq!(inline(text), "{|l.png} {|c.png}");
}

/// A browser leaves out rows and cells that are in no table, and what is in them stays in its
/// order.
#[test]
fn cells_without_a_table_stand_where_they_are() {
    let text = "<tr>a<td>b\n\n</td>c\n<td>\n\nd\n\n</td>e</tr>\n";
    assert_eq!(
        blocks(text),
        ["p 0-1: a", "p 0-1: b", "p 2-3: c", "p 5-6: d", "p 7-8: e"]
    );
}

#[test]
fn the_front_matter_does_not_show() {
    assert_eq!(blocks("---\na: b\n---\nc\n"), ["p 3-4: c"]);
    assert_eq!(blocks("+++\na = 1\n+++\n\n# c\n"), ["h1 4-5: c"]);
    let text = "---\n# one\nsome-name : b\n\nc\n...\nd\n";
    assert_eq!(blocks(text), ["p 6-7: d"]);
    assert_eq!(blocks("+++\n[a]\n+++\nb\n"), ["p 3-4: b"]);
    // Without an end it is none, nor is what begins with a line across the page.
    assert_eq!(blocks("---\na: b\n"), ["rule 0-1", "p 1-2: a: b"]);
    assert_eq!(
        blocks("---\n\na: b\n\n---\nc\n"),
        ["rule 0-1", "p 2-3: a: b", "rule 4-5", "p 5-6: c"]
    );
    assert_eq!(
        blocks("---\nSome text here: b\n\n---\n"),
        ["rule 0-1", "p 1-2: Some text here: b", "rule 3-4"]
    );
}

#[test]
fn the_letters_alone_make_a_name() {
    let all = read("a **b** `c`\\\n![d](e) [f](g)");
    let Some(Block {
        kind: Kind::Paragraph(_, parts),
        ..
    }) = all.first()
    else {
        panic!("{all:?}");
    };
    assert_eq!(plain(parts), "a b c d f");
}

/// Texts of all kinds, whole and cut anywhere, come out without a panic, with lines
/// that go on and in the text.
#[test]
fn any_text_can_be_read() {
    fn check(blocks: &[Block], within: &std::ops::Range<usize>, text: &str) {
        let mut from = within.start;
        for block in blocks {
            let lines = &block.lines;
            assert!(
                lines.start >= from && lines.start < lines.end,
                "{lines:?} {text:?}"
            );
            assert!(lines.end <= within.end, "{lines:?} in {within:?} {text:?}");
            from = lines.start;
            match &block.kind {
                Kind::Quote(_, inner) => check(inner, lines, text),
                Kind::List { items, .. } => {
                    for item in items {
                        check(&item.blocks, &item.lines, text);
                    }
                }
                Kind::Table { rows, columns, .. } => {
                    assert!((1..=128).contains(columns), "{text:?}");
                    // What stood behind a cell and in none can come before the table.
                    for cell in rows.iter().flat_map(|row| &row.cells) {
                        check(cell, &(0..lines.end), text);
                    }
                }
                _ => {}
            }
        }
    }
    const PARTS: [&str; 56] = [
        "\n",
        "\n",
        "\n\n",
        " ",
        "  ",
        "    ",
        "\t",
        "a",
        "b c",
        "- ",
        "* ",
        "1. ",
        "2) ",
        "> ",
        ">",
        "#",
        "# ",
        "```",
        "~~~",
        "`",
        "*",
        "**",
        "_",
        "~~",
        "[",
        "]",
        "](",
        ")",
        "![",
        "[a]: b",
        "|",
        "a | b",
        "---|---",
        "---",
        "===",
        "<",
        ">",
        "<b>",
        "</b>",
        "<div>",
        "</div>",
        "<table>",
        "</table>",
        "<tr>",
        "</tr>",
        "<td>",
        "</td>",
        "<th>",
        "<tbody>",
        "<ul>",
        "</ul>",
        "<li>",
        "<blockquote>",
        "&amp;",
        "\\",
        "\u{e4}\u{6f22}",
    ];
    let mut random = crate::testing::Random(7);
    for _ in 0..8000 {
        let count = random.below(24);
        let text: String = (0..count).map(|_| random.pick(&PARTS)).collect();
        let lines = text.split('\n').count();
        check(&read(&text), &(0..lines), &text);
    }
}

/// How long it takes to read large texts, among them some that are made to take long.
/// Run it with `--ignored` in a release build.
#[test]
#[ignore = "it measures"]
fn how_long_it_takes() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../");
    let files = [
        "README.md",
        "CHANGELOG.md",
        "SECURITY.md",
        "THIRD-PARTY-NOTICES.md",
    ];
    let mut texts: Vec<(String, String)> = Vec::new();
    for file in files {
        if let Ok(text) = std::fs::read_to_string(format!("{root}{file}")) {
            texts.push((file.to_owned(), text));
        }
    }
    for part in [
        "*a **a ",
        "a** a* ",
        "[",
        "[a](",
        "![[](a)",
        "`",
        "`` ` ",
        "<",
        "<!--",
        "<b ",
        "<a b='",
        "> ",
        "- ",
        "  - a\n",
        "&",
        "|",
        "a | b\n",
        "https://",
        "www.",
        "\\",
        "_a ",
        "~~a",
        "]",
        "(a(",
        "<div>\n\n",
        "</b>",
        "<b>",
        "[a]: b\n",
        "*_",
        "1. a\n\n",
        "a_b*c",
        "*www.",
        "www.a/*",
        "www.a))))",
        "<table><tr><td>\n\n",
        "<td>",
        "<li>a",
        "<ul>",
    ] {
        texts.push((format!("{part:?}"), part.repeat(500_000 / part.len())));
    }
    for (first, second) in [("_a ", "~x c* y~ "), ("*a ", "_b* "), ("[a", "](b)")] {
        let both = [first, second].map(|part| part.repeat(250_000 / part.len()));
        texts.push((format!("{first:?} and {second:?}"), both.concat()));
    }
    for (name, text) in texts {
        let begun = std::time::Instant::now();
        let count = read(&text).len();
        let time = begun.elapsed();
        println!(
            "{name:>45} {:>8} bytes {count:>7} blocks {time:?}",
            text.len()
        );
    }
}

/// A page can come from anybody.
#[test]
fn a_damaged_text_is_read_soon() {
    let sample = "# One *two*\n\n- [x] a `b` [c](d \"e\")\n  1. ~~f~~\n\n| a | b |\n|---|:-:|\n| 1 | <b>2</b> |\n\n\
                  > quoted <https://a.ch>\n\n```rust\nfn a() {}\n```\n\n[r]: b.md\n<table><tr><td>\n\n**x**\n</td></table>\n";
    crate::testing::outlives(&[sample], 0x3D, |text| {
        let text = String::from_utf8_lossy(text).into_owned();
        read(&text);
    });
}
