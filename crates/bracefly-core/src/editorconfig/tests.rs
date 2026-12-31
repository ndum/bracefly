use super::pattern::Pattern;
use super::{Config, Conventions, Properties, STEPS};
use crate::encoding::Encoding;
use crate::file::LineEnding;
use crate::testing::{Place, Random};

/// The cases of the core tests of the EditorConfig project for its patterns:
/// the name of a section, the files that belong to it, and files that do
/// not.
const PATTERNS: &[(&str, &[&str], &[&str])] = &[
    // star.in
    ("a*e.c", &["ace.c", "ae.c", "abcde.c"], &["a/e.c"]),
    (
        "Bar/*",
        &["Bar/foo.txt", "Bar/.editorconfig"],
        &["bat/Bar/foo.txt", "bat/Bar/.editorconfig"],
    ),
    (
        "*",
        &["Bar/foo.txt", ".editorconfig", "a/b/.editorconfig"],
        &[],
    ),
    // question.in
    ("som?.c", &["some.c"], &["som.c", "something.c", "som/.c"]),
    // brackets.in
    ("[ab].a", &["a.a"], &["c.a"]),
    ("[!ab].b", &["c.b"], &["a.b"]),
    ("[d-g].c", &["f.c"], &["h.c"]),
    ("[!d-g].d", &["h.d"], &["f.d"]),
    ("[abd-g].e", &["e.e"], &["c.e"]),
    ("[-ab].f", &["-.f"], &["c.f"]),
    ("ab[e/]cd.i", &["ab[e/]cd.i"], &["ab/cd.i", "abecd.i"]),
    ("ab[/c", &["ab[/c"], &["ab/c"]),
    ("[\\]ab].g", &["].g", "a.g"], &["\\.g"]),
    ("[ab]].g", &["b].g"], &["b.g"]),
    ("[!\\]ab].g", &["c.g"], &["].g"]),
    ("[!ab]].g", &["c].g"], &["a].g"]),
    // braces.in
    (
        "*.{py,js,html}",
        &["test.py", "test.js", "test.html"],
        &["test.pyc"],
    ),
    ("{single}.b", &["{single}.b"], &[".b", "single.b"]),
    ("{}.c", &["{}.c"], &[".c"]),
    ("a{b,c,}.d", &["a.d", "ab.d", "ac.d"], &["a,.d"]),
    ("a{,b,,c,}.e", &["a.e", "ab.e", "ac.e"], &["a,.e"]),
    ("{.f", &["{.f"], &[".f"]),
    (
        "{word,{also},this}.g",
        &["word.g", "{also}.g", "this.g"],
        &["word,this}.g", "{also,this}.g"],
    ),
    (
        "{{a,b},c}.k",
        &["a.k", "b.k", "c.k"],
        &["{{a,b},c}.k", "{a,b}.k"],
    ),
    (
        "{a,{b,c}}.l",
        &["a.l", "b.l", "c.l"],
        &["{a,{b,c}}.l", "{b,c}.l"],
    ),
    ("{},b}.h", &["{},b}.h"], &["b.h"]),
    (
        "{{,b,c{d}.i",
        &["{{,b,c{d}.i"],
        &["{.i", "b.i", "c{d.i", ".i"],
    ),
    ("{a\\,b,cd}.txt", &["a,b.txt", "cd.txt"], &["a.txt"]),
    ("{e,\\},f}.txt", &["e.txt", "}.txt", "f.txt"], &[]),
    ("{g,\\\\,i}.txt", &["g.txt", "\\.txt", "i.txt"], &[]),
    (
        "{some,a{*c,b}[ef]}.j",
        &[
            "some.j", "abe.j", "abf.j", "ace.j", "acf.j", "abce.j", "abcf.j",
        ],
        &["abg.j", "acg.j", "abcg.j", "ae.j", ".j"],
    ),
    (
        "{3..120}",
        &["3", "15", "60", "120"],
        &["1", "5a", "121", "060"],
    ),
    (
        "{aardvark..antelope}",
        &["{aardvark..antelope}"],
        &["a", "aardvark", "agreement", "antelope", "antimatter"],
    ),
    // star_star.in
    (
        "a**z.c",
        &[
            "a/z.c", "amnz.c", "am/nz.c", "a/mnz.c", "amn/z.c", "a/mn/z.c",
        ],
        &[],
    ),
    (
        "b/**z.c",
        &["b/z.c", "b/mnz.c", "b/mn/z.c"],
        &["bmnz.c", "bm/nz.c", "bmn/z.c"],
    ),
    (
        "c**/z.c",
        &["c/z.c", "cmn/z.c", "c/mn/z.c"],
        &["cmnz.c", "cm/nz.c", "c/mnz.c"],
    ),
    (
        "d/**/z.c",
        &["d/z.c", "d/mn/z.c"],
        &["dmnz.c", "dm/nz.c", "d/mnz.c", "dmn/z.c"],
    ),
    // utf8char.in
    ("中文.txt", &["中文.txt"], &["中.txt"]),
    // filetree: slashes and brackets in names of folders and files
    (
        "path/separator",
        &["path/separator"],
        &["nested/path/separator"],
    ),
    ("/top/of/path", &["top/of/path"], &["not/top/of/path"]),
    ("windows\\separator", &[], &["windows/separator"]),
    ("windows\\\\separator2", &[], &["windows/separator2"]),
    (
        "/test1/file.{java,js,rb}",
        &["test1/file.java"],
        &["a/test1/file.java"],
    ),
    ("test1/file.{java,js,rb}", &["test1/file.java"], &[]),
    ("*.{java,js,rb}", &["test1/file.java"], &["test1/file.jav"]),
    // comments and blanks belong to a name
    ("test\\;.c", &["test;.c"], &[]),
    ("test\\#.c", &["test#.c"], &[]),
    (" test 7 ", &[" test 7 "], &["test 7"]),
];

/// Cases that the core tests leave open.
const OWN: &[(&str, &[&str], &[&str])] = &[
    // Several stars and folders.
    ("***.c", &["a.c", "a/b.c"], &["a.h"]),
    (
        "**/a/**/b",
        &["a/b", "x/a/b", "x/a/y/z/b"],
        &["xa/b", "a/yb"],
    ),
    ("a/**/", &[], &["a/b", "a"]),
    ("a/", &[], &["a", "a/b"]),
    // A name without an end or with nothing in its brackets.
    ("a[]b", &["a[]b"], &["ab"]),
    ("a[!]b", &["a[!]b"], &["acb"]),
    ("a[b", &["a[b"], &["axb", "ab"]),
    ("a\\", &["a\\"], &["a"]),
    ("[A-\\]]", &["A", "Q", "]"], &["a", "^"]),
    ("[a-]", &["a", "-"], &["b"]),
    ("[g-d]", &[], &["e", "g", "d"]),
    // A set takes no slash, also when it says which characters it lacks.
    ("a[!b]c", &["axc"], &["a/c", "abc"]),
    // Braces that do not come in pairs or close before they open, and
    // commas in sets.
    ("{a,b}}", &["{a,b}}"], &["a}", "b}", "a"]),
    ("}a,b{", &["}a,b{"], &["a", "b"]),
    ("{[,],x}", &[",", "x"], &["[", "[,]"]),
    ("{a/b,c}.d", &["a/b.d", "c.d"], &["x/c.d", "x/a/b.d"]),
    // Numbers with a sign, the wrong way round and inside of others.
    ("{-3..2}", &["-3", "-1", "0", "2"], &["-4", "3", "-", "00"]),
    ("{9..7}", &["7", "8", "9"], &["6", "10"]),
    ("v{1..9}5.c", &["v55.c", "v15.c"], &["v5.c", "v105.c"]),
    (
        "{1..99999999999999999999}",
        &["{1..99999999999999999999}"],
        &["5"],
    ),
    (
        "{1..9223372036854775807}",
        &["9223372036854775807"],
        &["9223372036854775808", "99999999999999999999999"],
    ),
];

/// Whether `pattern` is for the file at `path`.
fn matches(pattern: &Pattern, path: &str) -> bool {
    let path: Vec<char> = path.chars().collect();
    pattern.matches(&path, &mut { STEPS })
}

#[test]
fn sections_match_as_in_the_core_tests() {
    for (name, files, others) in PATTERNS.iter().chain(OWN) {
        let pattern = Pattern::new(name).expect("a pattern");
        for file in *files {
            assert!(
                matches(&pattern, &format!("/{file}")),
                "{name:?} is for {file:?}"
            );
        }
        for file in *others {
            assert!(
                !matches(&pattern, &format!("/{file}")),
                "{name:?} is not for {file:?}"
            );
        }
    }
}

#[test]
fn a_hostile_name_takes_no_time_and_no_stack() {
    let path = format!("/{}", "a".repeat(250));
    for name in [
        "*".repeat(1000),
        "*a".repeat(500),
        "**a".repeat(300),
        "{a,*}".repeat(200),
        "{*,**}".repeat(170),
        "[".repeat(1000),
        "[a-".repeat(300),
        "{1..9}".repeat(170),
        format!("{}{}", "{a,".repeat(60), "}".repeat(60)),
        // A bracket without an end is looked for once and not on every level.
        format!("{}{}{}", "{".repeat(60), "[".repeat(840), "}".repeat(60)),
        format!("{}{}/{}", "{a,".repeat(60), "[".repeat(700), "}".repeat(60)),
    ] {
        let begun = std::time::Instant::now();
        let mut pattern = Pattern::new(&name).expect("a pattern");
        // As many as fit into the largest file.
        for _ in 0..250 {
            pattern = Pattern::new(&name).expect("a pattern");
        }
        for _ in 0..10 {
            matches(&pattern, &path);
        }
        // A machine with other work takes longer, but nothing like what grows with every sign.
        let taken = begun.elapsed();
        assert!(taken.as_secs() < 20, "{taken:?} for {:?}", &name[..9]);
    }
    // As many short ones as the largest file has, for a name of digits. What comes behind the
    // steps that all of them have together says nothing, and what comes before counts.
    let many = "[*{1..9223372036854775807}]\ntab_width=8\n".repeat(6_000);
    let text = format!("[*]\nindent_size = 3\n{many}[*]\nindent_size = 5\n");
    assert!(text.len() < 256 << 10);
    let config = Config::parse(text.as_bytes());
    let begun = std::time::Instant::now();
    let size = |digits: usize| {
        let mut properties = Properties::default();
        let path = format!("/{}", "7".repeat(digits));
        config.apply(&path, &mut properties, &mut { STEPS });
        properties.spaces()
    };
    assert_eq!((size(20), size(4_000)), (Some(5), Some(3)));
    let taken = begun.elapsed();
    assert!(taken.as_secs() < 10, "{taken:?}");
    // Neither do alternatives that say nothing, nor a long list of single characters.
    let signs: String = ('a'..='z').cycle().take(900).collect();
    let empty = format!("{{{}}}", ",".repeat(1_000));
    for many in ["{,,,,,,,,,,}".repeat(80), empty, format!("*[{signs}]")] {
        let many = format!("[{many}]\ntab_width=8\n").repeat(250);
        assert!(many.len() < 256 << 10);
        let begun = std::time::Instant::now();
        let mut steps = STEPS;
        let path = format!("/{}", "7".repeat(4_000));
        Config::parse(many.as_bytes()).apply(&path, &mut Properties::default(), &mut steps);
        let taken = begun.elapsed();
        assert!(steps == 0 && taken.as_secs() < 10, "{steps} {taken:?}");
    }
    assert!(Pattern::new(&"a".repeat(1025)).is_none());
    assert!(Pattern::new(&format!("{}{}", "{a,".repeat(65), "}".repeat(65))).is_none());
}

/// What the file with `text` says of the file at `path`.
fn properties(text: &str, path: &str) -> Properties {
    let mut properties = Properties::default();
    Config::parse(text.as_bytes()).apply(&format!("/{path}"), &mut properties, &mut { STEPS });
    properties
}

#[test]
fn a_file_is_read_as_in_the_core_tests() {
    // Whether `pair` in the section of the file counts.
    let trims = |text: &str| properties(text, "a.c").trims();
    let key = "trim_trailing_whitespace";
    // Blanks around the parts, no blanks, and blanks before the section.
    assert!(trims(&format!("[a.c]\n{key}=true")));
    assert!(trims(&format!("[a.c]\n{key} = true\n")));
    assert!(trims(&format!("  [a.c]  \n \t {key}\t=\ttrue \t\n")));
    // Letters of any size.
    assert!(trims("[a.c]\nTrim_Trailing_WHITESPACE = TrUe\n"));
    // Carriage returns and a byte order mark.
    assert!(trims(&format!("\u{FEFF}[a.c]\r\n{key} = true\r\n")));
    // Comments and lines that are none of the format.
    assert!(trims(&format!(
        "# {key} = false\n[a.c]\n; more\n\n{key} = true\n  # {key} = false\nno pair\n"
    )));
    // What follows a value belongs to it.
    assert!(!trims(&format!("[a.c]\n{key} = true # yes\n")));
    assert!(!trims(&format!("[a.c]\n{key} = true ; yes\n")));
    assert!(!trims(&format!("[a.c]\n{key}: true\n")));
    assert!(!trims(&format!("[a.c]\n{key} =\n")));
    // Sections with the same name come together, and the last one wins.
    assert!(trims(&format!(
        "[a.c]\n{key} = true\n[b.c]\n{key} = false\n[a.c]\nindent_size = 3\n"
    )));
    assert!(!trims(&format!(
        "[*]\n{key} = true\n[*.c]\n{key} = false\n"
    )));
    assert!(trims(&format!("[*.c]\n{key} = false\n[*]\n{key} = true\n")));
    // Before the first section nothing counts but the root.
    assert!(!trims(&format!("{key} = true\n[a.c]\n")));
    // Bytes that are no UTF-8 spoil their line alone.
    let bytes = [
        b"# \xE4\n[a.c]\n\xFF = 1\n".as_slice(),
        key.as_bytes(),
        b"=true",
    ]
    .concat();
    let mut properties = Properties::default();
    Config::parse(&bytes).apply("/a.c", &mut properties, &mut { STEPS });
    assert!(properties.trims());
}

#[test]
fn a_name_of_a_section_without_an_end_takes_its_pairs_from_the_section_before() {
    let text = "[*]\nindent_size = 2\n[*.md\nindent_size = 5\n[*.c] # code\nindent_size = 6\n";
    assert_eq!(properties(text, "a.md").spaces(), Some(2));
    assert_eq!(properties(text, "a.c").spaces(), Some(2));
}

#[test]
fn the_root_counts_before_the_first_section_only() {
    let root = |text: &str| Config::parse(text.as_bytes()).root;
    assert!(root("root = true"));
    assert!(root("; first\nROOT=TrUe\n[*]\n"));
    assert!(!root("root = false\n"));
    assert!(!root("[*]\nroot = true\n"));
    // A value that is none counts for nothing.
    assert!(root("root = true\nroot = yes\n"));
    assert!(!root("root = true\nroot = false\n"));
}

#[test]
fn the_width_of_a_level_and_of_a_tab_stand_in_for_each_other() {
    // The spaces of a level and the width of a tab after these lines.
    let of = |lines: &str| {
        let properties = properties(&format!("[*]\n{lines}"), "a");
        (properties.tabs, properties.spaces(), properties.tab_width())
    };
    assert_eq!(of(""), (None, None, None));
    assert_eq!(of("indent_size = 4"), (None, Some(4), Some(4)));
    assert_eq!(of("tab_width = 4"), (None, None, Some(4)));
    assert_eq!(
        of("indent_size = 2\ntab_width = 8"),
        (None, Some(2), Some(8))
    );
    assert_eq!(of("indent_style = space"), (Some(false), None, None));
    assert_eq!(of("indent_style = tab"), (Some(true), None, None));
    assert_eq!(
        of("indent_style = tab\nindent_size = 3"),
        (Some(true), None, Some(3))
    );
    assert_eq!(
        of("indent_style = tab\ntab_width = 2"),
        (Some(true), None, Some(2))
    );
    // A level as wide as a tab: of a level of spaces that says the number.
    assert_eq!(of("indent_size = tab"), (None, None, None));
    assert_eq!(
        of("indent_style = space\nindent_size = tab\ntab_width = 3"),
        (Some(false), Some(3), Some(3))
    );
    assert_eq!(
        of("indent_style = tab\nindent_size = tab\ntab_width = 3"),
        (Some(true), None, Some(3))
    );
    // Values that are taken back.
    assert_eq!(
        of("indent_size = 2\nindent_size = unset"),
        (None, None, None)
    );
    assert_eq!(
        of("indent_size = 2\ntab_width = 8\nindent_size = UnSet"),
        (None, None, Some(8))
    );
    assert_eq!(
        of("indent_style = tab\nindent_style = unset"),
        (None, None, None)
    );
}

#[test]
fn values_that_the_editor_does_not_support_count_for_nothing() {
    let of = |lines: &str| properties(&format!("[*]\n{lines}"), "a");
    assert_eq!(of("indent_size = 4\nindent_size = 17").spaces(), Some(4));
    assert_eq!(of("indent_size = 4\nindent_size = 0").spaces(), Some(4));
    assert_eq!(of("indent_size = 4\nindent_size = -2").spaces(), Some(4));
    assert_eq!(of("indent_size = 16").spaces(), Some(16));
    assert_eq!(of("indent_style = both").tabs, None);
    assert_eq!(of("end_of_line = cr").line_ending, None);
    assert_eq!(
        of("end_of_line = crlf\nend_of_line = cr").line_ending,
        Some(LineEnding::CrLf)
    );
    assert_eq!(of("end_of_line = LF").line_ending, Some(LineEnding::Lf));
    assert_eq!(of("charset = utf-7").encoding, None);
    assert_eq!(of("max_line_length = 80\nfoo = bar"), Properties::default());
    for (value, encoding) in [
        ("latin1", Encoding::Iso8859_1),
        ("utf-8", Encoding::Utf8),
        ("UTF-8-BOM", Encoding::Utf8WithBom),
        ("utf-16le", Encoding::Utf16Le),
        ("utf-16be", Encoding::Utf16Be),
    ] {
        let found = of(&format!("charset = {value}"));
        assert_eq!(found.encoding, Some(encoding));
        let single = if value == "latin1" {
            Encoding::Iso8859_1
        } else {
            Encoding::Windows1252
        };
        assert_eq!(found.single_byte(), single);
    }
    assert_eq!(of("").single_byte(), Encoding::Windows1252);
    assert!(of("insert_final_newline = true").ends_with_break());
    let taken_back = "insert_final_newline = true\ninsert_final_newline = false";
    assert!(!of(taken_back).ends_with_break());
}

#[test]
fn the_nearer_file_wins_up_to_the_root() {
    let place = Place::new("editorconfig");
    place.write(".editorconfig", "[*]\nindent_size = 1\ntab_width = 1\n");
    place.write(
        "a/.editorconfig",
        "root = true\n[*]\nindent_size = 2\ncharset = latin1\n[b/*.c]\nend_of_line = crlf\n",
    );
    place.write(
        "a/b/.editorconfig",
        "[*.c]\nindent_size = 3\n[b/*.c]\nindent_size = 5\n",
    );
    let mut conventions = Conventions::default();
    let found = conventions.of(&place.join("a/b/x.c"));
    assert_eq!(found.spaces(), Some(3));
    assert_eq!(found.line_ending, Some(LineEnding::CrLf));
    assert_eq!(found.encoding, Some(Encoding::Iso8859_1));
    // Above the root nothing counts.
    assert_eq!(found.tab_width(), Some(3));
    assert_eq!(conventions.of(&place.join("a/b/x.h")).spaces(), Some(2));
    assert_eq!(conventions.of(&place.join("a/c/x.c")).line_ending, None);
    assert_eq!(conventions.of(&place.join("x.c")).spaces(), Some(1));
    // Each file is read once.
    place.write("a/.editorconfig", "root = true\n");
    assert_eq!(conventions.of(&place.join("a/x.c")).spaces(), Some(2));
    assert_eq!(
        Conventions::default().of(&place.join("a/x.c")).spaces(),
        None
    );
    // A path without its folders says nothing of the files above.
    assert_eq!(
        Conventions::default().of("x.c".as_ref()),
        Properties::default()
    );
}

#[test]
fn a_huge_file_and_a_folder_of_the_name_count_for_nothing() {
    let place = Place::new("editorconfig-huge");
    let mut text = "[*]\nindent_size = 3\n".to_owned();
    text.push_str(&"#\n".repeat((256 << 10) / 2));
    place.write(".editorconfig", &text);
    place.write("a/.editorconfig/x", "");
    assert_eq!(Conventions::default().of(&place.join("x.c")).spaces(), None);
    assert_eq!(
        Conventions::default().of(&place.join("a/x.c")).spaces(),
        None
    );
    place.write(".editorconfig", &text[..256 << 10]);
    assert_eq!(
        Conventions::default().of(&place.join("a/x.c")).spaces(),
        Some(3)
    );
}

/// Whether the parts of `path` can be those of `name`, tried one way after
/// the other: slow, and written down after the text of the specification.
fn plainly(name: &[char], path: &[char]) -> bool {
    let Some(&first) = name.first() else {
        return path.is_empty();
    };
    let stars = name.iter().take_while(|&&next| next == '*').count();
    match first {
        '/' if name.starts_with(&['/', '*', '*', '/']) => {
            path.first() == Some(&'/')
                && (0..path.len()).any(|at| path[at] == '/' && plainly(&name[4..], &path[at + 1..]))
        }
        '*' => (0..=path.len()).any(|end| {
            (stars > 1 || !path[..end].contains(&'/')) && plainly(&name[stars..], &path[end..])
        }),
        '?' => path.first().is_some_and(|next| *next != '/') && plainly(&name[1..], &path[1..]),
        '{' => {
            let end = name.iter().position(|next| *next == '}').expect("an end");
            name[1..end]
                .split(|next| *next == ',')
                .any(|part| plainly(&[part, &name[end + 1..]].concat(), path))
        }
        _ => path.first() == Some(&first) && plainly(&name[1..], &path[1..]),
    }
}

#[test]
fn random_names_match_as_if_every_way_were_tried() {
    let mut random = Random(0x2026_1223);
    let mut matched = 0;
    for _ in 0..20_000 {
        let mut name = String::new();
        for _ in 0..random.below(7) {
            name.push_str(random.pick(&["a", "b", "/", "*", "**", "?", "/**/", "{a,*b}", "{,/a}"]));
        }
        let path: String = (0..random.below(8))
            .map(|_| random.pick(&['a', 'b', '/']))
            .collect();
        let path = format!("/{path}");
        let whole = if name.contains('/') {
            format!("/{}", name.strip_prefix('/').unwrap_or(&name))
        } else {
            format!("/**/{name}")
        };
        let expected = plainly(
            &whole.chars().collect::<Vec<_>>(),
            &path.chars().collect::<Vec<_>>(),
        );
        let pattern = Pattern::new(&name).expect("a pattern");
        assert_eq!(matches(&pattern, &path), expected, "{name:?} for {path:?}");
        matched += u32::from(expected);
    }
    assert!(matched > 1000, "{matched} matched");
}

/// Any folder can have one.
#[test]
fn a_damaged_file_is_applied_soon() {
    let sample = "root = true\n\n[*]\nindent_style = space\nindent_size = 2\n\n[*.{rs,md}]\ntab_width = 4\n\
                  \n[lib/**.js]\ncharset = utf-8\n[{a,b{1..9}}[!c-z]?]\nindent_size = tab\n";
    crate::testing::outlives(&[sample], 0xEC, |text| {
        let mut properties = Properties::default();
        Config::parse(text).apply("/lib/deep/a1x.js", &mut properties, &mut { STEPS });
    });
}
