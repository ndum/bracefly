//! Tests of the ignore rules: the patterns of Git's documentation, the
//! order of the sources, folders opened below the top of a repository and
//! repositories inside the folder.

use std::path::Path;

use super::{Environment, Named, OF_NAME, Pattern, Rules, Steps};
use crate::testing::Place;

/// An empty folder of its own for one test.
fn place(test: &str) -> Place {
    Place::new(&format!("ignore-{test}"))
}

/// An environment with `home` as the home folder and nothing else, so that
/// the user's own Git files stay out of the tests.
fn environment(home: &Path) -> Environment {
    Environment {
        home: Some(home.to_path_buf()),
        xdg_config: None,
    }
}

/// Whether the entry at `relative` below the folder of `rules`, at `root`,
/// is ignored, found by walking down to it as the folder features do.
fn ignored(rules: &Rules, root: &Path, relative: &str, folder: bool) -> bool {
    let mut rules = rules.clone();
    let mut path = root.to_path_buf();
    let names: Vec<&str> = relative.split('/').collect();
    let (last, folders) = names.split_last().expect("a path");
    for name in folders {
        path.push(name);
        if rules.ignored(name, true) {
            return true;
        }
        rules = rules.enter(name, &path);
    }
    rules.ignored(last, folder)
}

/// Whether `pattern` matches the entry `name` at `path`.
fn is_match(pattern: &Pattern, path: &[char], name: &[char], is_folder: bool) -> bool {
    let entry = Named {
        name,
        is_folder,
        fold: false,
        steps: &Steps::new(OF_NAME),
    };
    pattern.matches(&entry, path)
}

fn pattern_matches(pattern: &str, path: &str, folder: bool) -> bool {
    let pattern = Pattern::parse(pattern).expect("a pattern");
    let path: Vec<char> = path.chars().collect();
    let name_start = path
        .iter()
        .rposition(|&c| c == '/')
        .map_or(0, |index| index + 1);
    is_match(&pattern, &path, &path[name_start..], folder)
}

#[test]
fn lines_become_patterns_as_in_git() {
    assert_eq!(Pattern::parse(""), None);
    assert_eq!(Pattern::parse("# a comment"), None);
    assert_eq!(Pattern::parse("   "), None);
    let hash = Pattern::parse("\\#hash").expect("a pattern");
    let name = ['#', 'h', 'a', 's', 'h'];
    assert!(is_match(&hash, &name, &name, false));
    let negative = Pattern::parse("!keep.o").expect("a pattern");
    assert!(negative.negative && negative.name_only);
    let literal = Pattern::parse("\\!x").expect("a pattern");
    assert!(!literal.negative);
    assert_eq!(Pattern::parse("trail  ").map(|p| p.text.len()), Some(5));
    assert_eq!(Pattern::parse("trail\\ ").map(|p| p.text.len()), Some(7));
    let folder = Pattern::parse("out/").expect("a pattern");
    assert!(folder.folders_only && folder.name_only);
    let anchored = Pattern::parse("/top").expect("a pattern");
    assert!(!anchored.name_only);
    assert_eq!(anchored.text, ['t', 'o', 'p']);
}

#[test]
fn the_examples_of_gits_documentation_match() {
    // `doc/frotz/` matches the folder doc/frotz but not a/doc/frotz;
    // `frotz/` matches frotz and a/frotz when they are folders.
    assert!(pattern_matches("doc/frotz/", "doc/frotz", true));
    assert!(!pattern_matches("doc/frotz/", "a/doc/frotz", true));
    assert!(!pattern_matches("doc/frotz/", "doc/frotz", false));
    assert!(pattern_matches("frotz/", "frotz", true));
    assert!(pattern_matches("frotz/", "a/frotz", true));
    assert!(!pattern_matches("frotz/", "a/frotz", false));
    // `foo/*` matches foo/test.json and the folder foo/bar, but not
    // foo/bar/hello.c.
    assert!(pattern_matches("foo/*", "foo/test.json", false));
    assert!(pattern_matches("foo/*", "foo/bar", true));
    assert!(!pattern_matches("foo/*", "foo/bar/hello.c", false));
    // `doc/frotz` and `/doc/frotz` are the same.
    assert!(pattern_matches("/doc/frotz", "doc/frotz", false));
    assert!(pattern_matches("doc/frotz", "doc/frotz", false));
    assert!(!pattern_matches("doc/frotz", "a/doc/frotz", false));
    // `**/foo` anywhere, `abc/**` everything inside, `a/**/b` across
    // folders.
    assert!(pattern_matches("**/foo", "foo", false));
    assert!(pattern_matches("**/foo", "x/y/foo", true));
    assert!(pattern_matches("**/foo/bar", "x/foo/bar", false));
    assert!(pattern_matches("abc/**", "abc/x/y.txt", false));
    assert!(!pattern_matches("abc/**", "abc", true));
    assert!(pattern_matches("a/**/b", "a/b", false));
    assert!(pattern_matches("a/**/b", "a/x/y/b", false));
    // A pattern without a slash matches names at any depth.
    assert!(pattern_matches("*.o", "x/y/z.o", false));
    assert!(pattern_matches("hello.*", "src/hello.c", false));
}

#[test]
fn deeper_files_win_then_info_exclude_then_the_global_file() {
    let root = place("order");
    let home = place("order-home");
    root.repository(".git");
    root.write(".git/info/exclude", "secret\nlocal.txt\n");
    home.write(".config/git/ignore", "*.bak\n!secret\n");
    root.write(".gitignore", "*.txt\r\n!local.txt\r\n");
    root.write("sub/.gitignore", "\u{FEFF}!notes.txt\n");
    let rules = Rules::for_folder_in(&root, &environment(&home));
    assert!(ignored(&rules, &root, "notes.txt", false));
    // The deeper file includes it again.
    assert!(!ignored(&rules, &root, "sub/notes.txt", false));
    assert!(ignored(&rules, &root, "sub/other.txt", false));
    // A `.gitignore` comes before `info/exclude` ...
    assert!(!ignored(&rules, &root, "local.txt", false));
    // ... and `info/exclude` before the global file.
    assert!(ignored(&rules, &root, "secret", false));
    assert!(ignored(&rules, &root, "sub/x.bak", false));
    assert!(!ignored(&rules, &root, "sub/x.rs", false));
}

#[test]
fn an_ignored_folder_hides_what_lies_in_it() {
    let root = place("folders");
    let home = place("folders-home");
    root.write(".gitignore", "out/\nfoo/*\n!foo/keep/x.c\n");
    let rules = Rules::for_folder_in(&root, &environment(&home));
    assert!(ignored(&rules, &root, "out", true));
    assert!(!ignored(&rules, &root, "out", false));
    assert!(ignored(&rules, &root, "src/out/a.c", false));
    // Git cannot include a file again when its folder is excluded.
    assert!(ignored(&rules, &root, "foo/keep/x.c", false));
    assert!(!ignored(&rules, &root, "foo", true));
}

#[test]
fn the_global_file_comes_from_the_configuration_also_outside_a_repository() {
    let root = place("global");
    let home = place("global-home");
    home.write(".gitconfig", "[core]\n\texcludesFile = ~/my-ignore\n");
    home.write("my-ignore", "*.tmp\n");
    root.write(".gitignore", "dist/\n");
    let rules = Rules::for_folder_in(&root, &environment(&home));
    assert!(ignored(&rules, &root, "a/b.tmp", false));
    assert!(ignored(&rules, &root, "dist", true));
    assert!(!ignored(&rules, &root, "a/b.txt", false));
}

#[test]
fn the_opened_folder_takes_the_rules_of_its_repository() {
    let top = place("nested");
    let home = place("nested-home");
    let environment = environment(&home);
    top.repository(".git");
    top.write(".gitignore", "*.log\nbuild/\n*.md\n");
    top.write("src/app.log", "");
    // A folder opened below the top keeps the rules of the top.
    let src = Rules::for_folder_in(&top.join("src"), &environment);
    assert!(src.ignored("app.log", false));
    // A folder opened in an ignored folder starts afresh.
    std::fs::create_dir_all(top.join("build/out")).expect("a folder");
    let build = Rules::for_folder_in(&top.join("build"), &environment);
    assert!(!build.ignored("out", true));
    assert!(!build.ignored("x.log", false));
    // A repository inside the folder has rules of its own.
    top.repository("inner/.git");
    top.write("inner/.gitignore", "*.txt\n");
    let rules = Rules::for_folder_in(&top, &environment);
    assert!(rules.ignored("readme.md", false));
    let inner = rules.enter("inner", &top.join("inner"));
    assert!(!inner.ignored("readme.md", false));
    assert!(inner.ignored("notes.txt", false));
}

#[test]
fn case_is_ignored_unless_the_repository_says_otherwise() {
    let root = place("case");
    let home = place("case-home");
    root.repository(".git");
    root.write(".gitignore", "*.LOG\nBuild/\n");
    let rules = Rules::for_folder_in(&root, &environment(&home));
    assert!(rules.ignored("x.log", false));
    assert!(rules.ignored("build", true));
    root.write(".git/config", "[core]\n\tignorecase = false\n");
    let rules = Rules::for_folder_in(&root, &environment(&home));
    assert!(!rules.ignored("x.log", false));
    assert!(rules.ignored("x.LOG", false));
    // Its word counts before that of the user.
    home.write(".gitconfig", "[core]\n\tignorecase = true\n");
    let rules = Rules::for_folder_in(&root, &environment(&home));
    assert!(!rules.ignored("x.log", false));
}

/// Each pattern is held against each name of a folder.
#[test]
fn a_list_beyond_measure_counts_for_nothing() {
    let root = place("large");
    let home = place("large-home");
    let line = "*.log\n#";
    let largest = usize::try_from(super::LARGEST).expect("a small number");
    for (length, is_ignored) in [(largest, true), (largest + 1, false)] {
        root.write(
            ".gitignore",
            format!("{line}{}", "x".repeat(length - line.len())),
        );
        let rules = Rules::for_folder_in(&root, &environment(&home));
        assert_eq!(rules.ignored("a.log", false), is_ignored, "{length}");
    }
}

/// Windows would sign in there when the folder is opened.
#[test]
fn a_repository_names_no_list_on_another_computer() {
    let root = place("far");
    let home = place("far-home");
    home.write("list", "*.tmp\n");
    root.repository(".git");
    root.write("own", "*.log\n");
    let rules = |path: &str| {
        let path = path.replace('\\', "\\\\");
        root.write(".git/config", format!("[core]\n\texcludesFile = {path}\n"));
        let rules = Rules::for_folder_in(&root, &environment(&home));
        (rules.ignored("a.tmp", false), rules.ignored("a.log", false))
    };
    // A path within the repository counts from its top, one of the user from their folder.
    assert_eq!(rules("own"), (false, true));
    assert_eq!(rules("~/list"), (true, false));
    #[cfg(windows)]
    {
        let away = home.away("list");
        let read_by_all = std::fs::read_to_string(&away).expect("the system goes there");
        assert_eq!(read_by_all, "*.tmp\n");
        assert_eq!(rules(&away), (false, false));
    }
}

/// A file of a folder can have thousands of patterns, each of which takes its time with a long
/// name, and thousands of names. The window asks for them before it shows the tree.
#[test]
fn many_patterns_come_to_an_end_and_hide_nothing() {
    let root = place("steps");
    let home = place("steps-home");
    let slow = format!("*[{}]b\n", "a-".repeat(60));
    root.write(
        ".gitignore",
        format!("*.log\n{}*.txt\n", slow.repeat(1_900)),
    );
    let rules = Rules::for_folder_in(&root, &environment(&home));
    // The last ones say their word before the steps are gone, and nobody knows of the first.
    assert!(rules.ignored("a.txt", false) && !rules.ignored("a.log", false));
    let begun = std::time::Instant::now();
    let long = "a-".repeat(120);
    for number in 0..2_000 {
        assert!(!rules.ignored(&format!("{long}{number}.log"), false));
    }
    let taken = begun.elapsed();
    assert!(taken.as_secs() < 10, "{taken:?}");
    // All of the folder are gone by now, and those of the next one are new.
    assert!(!rules.ignored("a.txt", false));
    let inner = rules.enter("inner", &root.join("inner"));
    assert!(inner.ignored("a.txt", false));
}

/// Any folder can bring rules, and they are asked for every name.
#[test]
fn damaged_rules_are_asked_soon() {
    let place = place("damaged");
    let environment = environment(&place.join("home"));
    let sample =
        "# none\n*.log\n/target/\n!keep.log\n**/deep/**/x\n[a-z]?[!0-9]*.tmp\n\\#own\n a b \\ \n";
    crate::testing::outlives(&[sample], 0x16, |text| {
        place.write("work/.gitignore", text);
        let root = place.join("work");
        let rules = Rules::for_folder_in(&root, &environment);
        for path in ["a/deep/b/x", "ab1.tmp", "target/a.log"] {
            ignored(&rules, &root, path, false);
        }
    });
}
