//! The wildcards of Git's ignore patterns: a port of `dowild` from Git's
//! `wildmatch.c`, so that a pattern matches here exactly what it matches in
//! Git.
//!
//! `*` matches anything but `/`, `?` one character but `/`, `[...]` one
//! character of a set with ranges, `!` or `^` for the other characters and
//! the classes `[:alpha:]` and so on; `\` takes the next character
//! literally. With `pathname`, `**` between slashes or at an end matches
//! any number of folders; without it the text is one name, which has no
//! slash. With `fold`, letters match without regard to case, as Git does
//! with `core.ignoreCase`; Git folds the ASCII letters only, and so does
//! this port.
//!
//! The patterns come from a folder that can be anybody's. Git's code calls
//! itself for each asterisk, so a pattern of many could take any time and any
//! stack, and so could thousands of patterns. Here whoever asks says how many
//! steps all of them may take together, and the calls go only so deep.

use std::cell::Cell;

/// The end of the pattern or the text, as the C code's terminating zero.
const END: char = '\0';
/// How deep the calls go. A pattern that needs more matches nothing; one that
/// somebody wrote needs a few.
const DEEPEST: u32 = 500;

/// The steps that are left for one name, with all patterns that it is held
/// against.
#[derive(Debug)]
pub(crate) struct Steps(Cell<u32>);

impl Steps {
    pub(crate) const fn new(count: u32) -> Self {
        Self(Cell::new(count))
    }

    /// How many there are. With none nobody knows whether a pattern matches.
    pub(crate) const fn left(&self) -> u32 {
        self.0.get()
    }

    /// Takes one, if there is one.
    fn take(&self) -> bool {
        let left = self.0.get();
        self.0.set(left.saturating_sub(1));
        left > 0
    }
}

/// What `dowild` returns: besides a match and a mismatch, the two ways of
/// giving up early that Git's code uses to cut the search short.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wild {
    Match,
    NoMatch,
    AbortAll,
    AbortToStarStar,
}

/// Whether `pattern` matches all of `text`, as far as `steps` say it.
pub(crate) fn wildmatch(
    pattern: &[char],
    text: &[char],
    pathname: bool,
    fold: bool,
    steps: &Steps,
) -> bool {
    let flags = Flags {
        pathname,
        fold,
        steps,
        deep: 0,
    };
    dowild(pattern, 0, text, 0, flags) == Wild::Match
}

#[derive(Clone, Copy)]
struct Flags<'a> {
    pathname: bool,
    fold: bool,
    steps: &'a Steps,
    /// How many calls this one lies in.
    deep: u32,
}

/// The character at `index`, or [`END`] past the end.
fn at(chars: &[char], index: usize) -> char {
    chars.get(index).copied().unwrap_or(END)
}

/// `character` in lower case when the flags fold ASCII letters.
const fn folded(character: char, flags: Flags<'_>) -> char {
    if flags.fold {
        character.to_ascii_lowercase()
    } else {
        character
    }
}

/// The characters with a meaning of their own in a pattern.
const fn is_glob_special(character: char) -> bool {
    matches!(character, '*' | '?' | '[' | '\\')
}

/// Matches `p` from `pi` against `t` from `ti`, step by step as Git does.
#[expect(
    clippy::too_many_lines,
    reason = "a faithful port of one C function keeps its shape"
)]
fn dowild(p: &[char], mut pi: usize, t: &[char], mut ti: usize, flags: Flags<'_>) -> Wild {
    let deep = flags.deep + 1;
    if deep > DEEPEST {
        return Wild::AbortAll;
    }
    let flags = Flags { deep, ..flags };
    loop {
        if !flags.steps.take() {
            return Wild::AbortAll;
        }
        let mut p_ch = at(p, pi);
        if p_ch == END {
            break;
        }
        let mut t_ch = at(t, ti);
        if t_ch == END && p_ch != '*' {
            return Wild::AbortAll;
        }
        t_ch = folded(t_ch, flags);
        p_ch = folded(p_ch, flags);
        match p_ch {
            '\\' => {
                // The next character literally; a pattern ending in a
                // backslash matches nothing.
                pi += 1;
                p_ch = at(p, pi);
                if t_ch != p_ch {
                    return Wild::NoMatch;
                }
            }
            '?' => {
                if flags.pathname && t_ch == '/' {
                    return Wild::NoMatch;
                }
            }
            '*' => {
                let match_slash;
                pi += 1;
                if at(p, pi) == '*' {
                    let before = pi.checked_sub(2);
                    while at(p, pi) == '*' && flags.steps.take() {
                        pi += 1;
                    }
                    let after = at(p, pi);
                    let starts_folder = before.is_none_or(|index| p[index] == '/');
                    let ends_folder =
                        after == END || after == '/' || (after == '\\' && at(p, pi + 1) == '/');
                    if starts_folder && ends_folder {
                        // `**/` may match no folder at all.
                        if after == '/' && dowild(p, pi + 1, t, ti, flags) == Wild::Match {
                            return Wild::Match;
                        }
                        match_slash = true;
                    } else {
                        match_slash = !flags.pathname;
                    }
                } else {
                    match_slash = !flags.pathname;
                }
                let next = at(p, pi);
                if next == END {
                    // A trailing `**` matches everything, a trailing `*`
                    // only what has no more slashes.
                    if !match_slash && t[ti..].contains(&'/') {
                        return Wild::AbortToStarStar;
                    }
                    return Wild::Match;
                } else if !match_slash && next == '/' {
                    // One asterisk before a slash matches the rest of one
                    // folder's name; the loop then steps past both slashes.
                    match t[ti..].iter().position(|&character| character == '/') {
                        Some(offset) => ti += offset,
                        None => return Wild::AbortAll,
                    }
                } else {
                    loop {
                        if t_ch == END {
                            break;
                        }
                        if !is_glob_special(next) {
                            // Skip ahead to the literal that follows the
                            // asterisk, within the folder unless `**`.
                            let literal = folded(next, flags);
                            while flags.steps.take() {
                                let character = at(t, ti);
                                if character == END || (!match_slash && character == '/') {
                                    t_ch = character;
                                    break;
                                }
                                t_ch = folded(character, flags);
                                if t_ch == literal {
                                    break;
                                }
                                ti += 1;
                            }
                            if t_ch != literal {
                                return if match_slash {
                                    Wild::AbortAll
                                } else {
                                    Wild::AbortToStarStar
                                };
                            }
                        }
                        let matched = dowild(p, pi, t, ti, flags);
                        if matched != Wild::NoMatch {
                            if !match_slash || matched != Wild::AbortToStarStar {
                                return matched;
                            }
                        } else if !match_slash && t_ch == '/' {
                            return Wild::AbortToStarStar;
                        }
                        ti += 1;
                        t_ch = folded(at(t, ti), flags);
                    }
                    return Wild::AbortAll;
                }
            }
            '[' => {
                pi += 1;
                p_ch = at(p, pi);
                if p_ch == '^' {
                    p_ch = '!';
                }
                let negated = p_ch == '!';
                if negated {
                    pi += 1;
                    p_ch = at(p, pi);
                }
                let mut previous = END;
                let mut matched = false;
                loop {
                    if p_ch == END || !flags.steps.take() {
                        return Wild::AbortAll;
                    }
                    if p_ch == '\\' {
                        pi += 1;
                        p_ch = at(p, pi);
                        if p_ch == END {
                            return Wild::AbortAll;
                        }
                        if t_ch == p_ch {
                            matched = true;
                        }
                    } else if p_ch == '-'
                        && previous != END
                        && at(p, pi + 1) != END
                        && at(p, pi + 1) != ']'
                    {
                        pi += 1;
                        p_ch = at(p, pi);
                        if p_ch == '\\' {
                            pi += 1;
                            p_ch = at(p, pi);
                            if p_ch == END {
                                return Wild::AbortAll;
                            }
                        }
                        if t_ch <= p_ch && t_ch >= previous {
                            matched = true;
                        } else if flags.fold && t_ch.is_ascii_lowercase() {
                            let upper = t_ch.to_ascii_uppercase();
                            if upper <= p_ch && upper >= previous {
                                matched = true;
                            }
                        }
                        // A range is not the start of another range.
                        p_ch = END;
                    } else if p_ch == '[' && at(p, pi + 1) == ':' {
                        let start = pi + 2;
                        let mut end = start;
                        while at(p, end) != END && at(p, end) != ']' && flags.steps.take() {
                            end += 1;
                        }
                        if at(p, end) == END {
                            return Wild::AbortAll;
                        }
                        if end == start || at(p, end - 1) != ':' {
                            // No ":]": the `[` is an ordinary member.
                            pi = start - 2;
                            p_ch = '[';
                            if t_ch == p_ch {
                                matched = true;
                            }
                        } else {
                            let class: String = p[start..end - 1].iter().collect();
                            pi = end;
                            let member = match class.as_str() {
                                "alnum" => t_ch.is_ascii_alphanumeric(),
                                "alpha" => t_ch.is_ascii_alphabetic(),
                                "blank" => t_ch == ' ' || t_ch == '\t',
                                "cntrl" => t_ch.is_ascii_control(),
                                "digit" => t_ch.is_ascii_digit(),
                                "graph" => t_ch.is_ascii_graphic(),
                                "lower" => t_ch.is_ascii_lowercase(),
                                "print" => t_ch.is_ascii_graphic() || t_ch == ' ',
                                "punct" => t_ch.is_ascii_punctuation(),
                                "space" => {
                                    matches!(t_ch, ' ' | '\t' | '\n' | '\x0B' | '\x0C' | '\r')
                                }
                                "upper" => {
                                    t_ch.is_ascii_uppercase()
                                        || (flags.fold && t_ch.is_ascii_lowercase())
                                }
                                "xdigit" => t_ch.is_ascii_hexdigit(),
                                _ => return Wild::AbortAll,
                            };
                            if member {
                                matched = true;
                            }
                            p_ch = END;
                        }
                    } else if t_ch == p_ch {
                        matched = true;
                    }
                    previous = p_ch;
                    pi += 1;
                    p_ch = at(p, pi);
                    if p_ch == ']' {
                        break;
                    }
                }
                if matched == negated || (flags.pathname && t_ch == '/') {
                    return Wild::NoMatch;
                }
            }
            _ => {
                if t_ch != p_ch {
                    return Wild::NoMatch;
                }
            }
        }
        pi += 1;
        ti += 1;
    }
    if at(t, ti) == END {
        Wild::Match
    } else {
        Wild::NoMatch
    }
}

#[cfg(test)]
mod tests {
    use super::{Steps, wildmatch};

    fn path(pattern: &str, text: &str) -> bool {
        let pattern: Vec<char> = pattern.chars().collect();
        let text: Vec<char> = text.chars().collect();
        wildmatch(&pattern, &text, true, false, &Steps::new(100_000))
    }

    fn folded(pattern: &str, text: &str) -> bool {
        let pattern: Vec<char> = pattern.chars().collect();
        let text: Vec<char> = text.chars().collect();
        wildmatch(&pattern, &text, true, true, &Steps::new(100_000))
    }

    /// Cases from Git's own tests of wildmatch (`t/t3070-wildmatch.sh`),
    /// the column for `wildmatch` with paths.
    #[test]
    #[expect(clippy::too_many_lines, reason = "a table")]
    fn the_cases_of_gits_tests_match_as_in_git() {
        let cases: &[(bool, &str, &str)] = &[
            (true, "foo", "foo"),
            (false, "bar", "foo"),
            (true, "", ""),
            (true, "???", "foo"),
            (false, "??", "foo"),
            (true, "*", "foo"),
            (true, "f*", "foo"),
            (false, "*f", "foo"),
            (true, "*foo*", "foo"),
            (true, "*ob*a*r*", "foobar"),
            (true, "*ab", "aaaaaaabababab"),
            (true, "foo\\*", "foo*"),
            (false, "foo\\*bar", "foobar"),
            (true, "f\\\\oo", "f\\oo"),
            (true, "*[al]?", "ball"),
            (false, "[ten]", "ten"),
            (true, "**[!te]", "ten"),
            (false, "**[!ten]", "ten"),
            (true, "t[a-g]n", "ten"),
            (false, "t[!a-g]n", "ten"),
            (true, "t[!a-g]n", "ton"),
            (true, "t[^a-g]n", "ton"),
            (true, "a[]]b", "a]b"),
            (true, "a[]-]b", "a-b"),
            (true, "a[]-]b", "a]b"),
            (false, "a[]-]b", "aab"),
            (true, "a[]a-]b", "aab"),
            (true, "]", "]"),
            (false, "foo*bar", "foo/baz/bar"),
            (false, "foo**bar", "foo/baz/bar"),
            (true, "foo**bar", "foobazbar"),
            (true, "foo/**/bar", "foo/baz/bar"),
            (true, "foo/**/**/bar", "foo/baz/bar"),
            (true, "foo/**/bar", "foo/b/a/z/bar"),
            (true, "foo/**/**/bar", "foo/b/a/z/bar"),
            (true, "foo/**/bar", "foo/bar"),
            (true, "foo/**/**/bar", "foo/bar"),
            (false, "foo?bar", "foo/bar"),
            (false, "foo[/]bar", "foo/bar"),
            (false, "foo[^a-z]bar", "foo/bar"),
            (false, "f[^eiu][^eiu][^eiu][^eiu][^eiu]r", "foo/bar"),
            (true, "f[^eiu][^eiu][^eiu][^eiu][^eiu]r", "foo-bar"),
            (true, "**/foo", "foo"),
            (true, "**/foo", "XXX/foo"),
            (true, "**/foo", "bar/baz/foo"),
            (false, "*/foo", "bar/baz/foo"),
            (false, "**/bar*", "foo/bar/baz"),
            (true, "**/bar/*", "deep/foo/bar/baz"),
            (false, "**/bar/*", "deep/foo/bar/baz/"),
            (true, "**/bar/**", "deep/foo/bar/baz/"),
            (false, "**/bar/*", "deep/foo/bar"),
            (true, "**/bar/**", "deep/foo/bar/"),
            (false, "**/bar**", "foo/bar/baz"),
            (true, "*/bar/**", "foo/bar/baz/x"),
            (false, "*/bar/**", "deep/foo/bar/baz/x"),
            (true, "**/bar/*/*", "deep/foo/bar/baz/x"),
            (false, "a[c-c]st", "acrt"),
            (true, "a[c-c]rt", "acrt"),
            (false, "[!]-]", "]"),
            (true, "[!]-]", "a"),
            (false, "\\", ""),
            (false, "\\", "\\"),
            (false, "*/\\", "XXX/\\"),
            (true, "*/\\\\", "XXX/\\"),
            (true, "foo", "foo"),
            (true, "@foo", "@foo"),
            (false, "@foo", "foo"),
            (true, "\\[ab]", "[ab]"),
            (true, "[[]ab]", "[ab]"),
            (true, "[[:]ab]", "[ab]"),
            (false, "[[::]ab]", "[ab]"),
            (true, "[[:digit]ab]", "[ab]"),
            (true, "[\\[:]ab]", "[ab]"),
            (true, "\\??\\?b", "?a?b"),
            (true, "\\a\\b\\c", "abc"),
            (true, "**/t[o]", "foo/bar/baz/to"),
            (true, "[[:alpha:]][[:digit:]][[:upper:]]", "a1B"),
            (false, "[[:digit:][:upper:][:space:]]", "a"),
            (true, "[[:digit:][:upper:][:space:]]", "A"),
            (true, "[[:digit:][:upper:][:space:]]", "1"),
            (false, "[[:digit:][:upper:][:spaci:]]", "1"),
            (true, "[[:digit:][:upper:][:space:]]", " "),
            (false, "[[:digit:][:upper:][:space:]]", "."),
            (true, "[[:digit:][:punct:][:space:]]", "."),
            (true, "[[:xdigit:]]", "5"),
            (true, "[[:xdigit:]]", "f"),
            (true, "[[:xdigit:]]", "D"),
            (true, "[a-c[:digit:]x-z]", "5"),
            (true, "[a-c[:digit:]x-z]", "b"),
            (true, "[a-c[:digit:]x-z]", "y"),
            (false, "[a-c[:digit:]x-z]", "q"),
            (true, "[\\\\-^]", "]"),
            (false, "[\\\\-^]", "["),
            (true, "[\\-_]", "-"),
            (true, "[\\]]", "]"),
            (false, "[\\]]", "\\]"),
            (false, "[\\]]", "\\"),
            (false, "a[]b", "ab"),
            (false, "a[]b", "a[]b"),
            (false, "ab[", "ab["),
            (false, "[!", "ab"),
            (false, "[-", "ab"),
            (true, "[-]", "-"),
            (false, "[a-", "-"),
            (false, "[!a-", "-"),
            (true, "[--A]", "-"),
            (true, "[--A]", "5"),
            (true, "[ --]", " "),
            (true, "[ --]", "$"),
            (true, "[ --]", "-"),
            (false, "[ --]", "0"),
            (true, "[---]", "-"),
            (true, "[------]", "-"),
            (false, "[a-e-n]", "j"),
            (true, "[a-e-n]", "-"),
            (true, "[!------]", "a"),
            (false, "[]-a]", "["),
            (true, "[]-a]", "^"),
            (false, "[!]-a]", "^"),
            (true, "[!]-a]", "["),
            (true, "[a^bc]", "^"),
            (true, "[a-]b]", "-b]"),
            (false, "[\\]", "\\"),
            (true, "[\\\\]", "\\"),
            (false, "[!\\\\]", "\\"),
            (true, "[A-\\\\]", "G"),
            (false, "b*a", "aaabbb"),
            (false, "*ba*", "aabcaa"),
            (true, "[,]", ","),
            (true, "[\\\\,]", ","),
            (true, "[\\\\,]", "\\"),
            (true, "[,-.]", "-"),
            (false, "[,-.]", "+"),
            (false, "[,-.]", "-.]"),
            (true, "[\\1-\\3]", "2"),
            (true, "[\\1-\\3]", "3"),
            (false, "[\\1-\\3]", "4"),
            (true, "[[-\\]]", "\\"),
            (true, "[[-\\]]", "["),
            (true, "[[-\\]]", "]"),
            (false, "[[-\\]]", "-"),
            (
                true,
                "-*-*-*-*-*-*-12-*-*-*-m-*-*-*",
                "-adobe-courier-bold-o-normal--12-120-75-75-m-70-iso8859-1",
            ),
            (
                false,
                "-*-*-*-*-*-*-12-*-*-*-m-*-*-*",
                "-adobe-courier-bold-o-normal--12-120-75-75-X-70-iso8859-1",
            ),
            (
                false,
                "-*-*-*-*-*-*-12-*-*-*-m-*-*-*",
                "-adobe-courier-bold-o-normal--12-120-75-75-/-70-iso8859-1",
            ),
            (
                true,
                "XXX/*/*/*/*/*/*/12/*/*/*/m/*/*/*",
                "XXX/adobe/courier/bold/o/normal//12/120/75/75/m/70/iso8859/1",
            ),
            (
                false,
                "XXX/*/*/*/*/*/*/12/*/*/*/m/*/*/*",
                "XXX/adobe/courier/bold/o/normal//12/120/75/75/X/70/iso8859/1",
            ),
            (
                true,
                "**/*a*b*g*n*t",
                "abcd/abcdefg/abcdefghijk/abcdefghijklmnop.txt",
            ),
            (
                false,
                "**/*a*b*g*n*t",
                "abcd/abcdefg/abcdefghijk/abcdefghijklmnop.txtz",
            ),
            (false, "*X*i", "foo"),
            (false, "*/*X*/*/*i", "foo/bar"),
            (true, "*/*/*", "foo/bba/arr"),
            (true, "**/**/**", "foo/bb/aa/rr"),
            (false, "*/*/*", "foo/bb/aa/rr"),
            (true, "*X*i", "abcXdefXghi"),
            (false, "*X*i", "ab/cXd/efXg/hi"),
            (true, "*/*X*/*/*i", "ab/cXd/efXg/hi"),
            (true, "**/*X*/**/*i", "ab/cXd/efXg/hi"),
        ];
        for &(expected, pattern, text) in cases {
            assert_eq!(
                path(pattern, text),
                expected,
                "{pattern:?} against {text:?}"
            );
        }
    }

    #[test]
    fn folding_ignores_the_case_of_ascii_letters() {
        assert!(!path("[A-Z]", "a"));
        assert!(folded("[A-Z]", "a"));
        assert!(folded("[a-z]", "A"));
        assert!(folded("[[:upper:]]", "a"));
        assert!(folded("readme.MD", "README.md"));
        assert!(folded("*.TXT", "notes.txt"));
        assert!(!folded("über", "Über"));
    }

    #[test]
    fn without_pathname_an_asterisk_crosses_slashes() {
        let text: Vec<char> = "ab/c".chars().collect();
        for pattern in ["a*c", "a**c"] {
            let pattern: Vec<char> = pattern.chars().collect();
            assert!(
                wildmatch(&pattern, &text, false, false, &Steps::new(100)),
                "{pattern:?}"
            );
            assert!(
                !wildmatch(&pattern, &text, true, false, &Steps::new(100_000)),
                "{pattern:?}"
            );
        }
    }

    /// Each of these took any time or more stack than a thread has.
    #[test]
    fn a_pattern_of_many_asterisks_comes_to_an_end() {
        let deep = "a/".repeat(20) + "b";
        for pattern in [
            "**/".repeat(4000) + "x",
            "**/".repeat(14) + "x",
            "*a".repeat(4000) + "b",
            "*?".repeat(4000) + "b",
            "[a-z]*".repeat(4000) + "/x",
        ] {
            for text in [deep.as_str(), &"a".repeat(250)] {
                assert!(
                    !path(&pattern, text) && !folded(&pattern, text),
                    "{pattern:.20}"
                );
            }
        }
        // What somebody writes has all its asterisks.
        assert!(path("**/a/**/a/**/a/**/b", &deep) && path("*a*a*a*a*a*b", "aaaaaab"));
        assert!(path("**/a*/**/*b", &deep) && !path("**/a*/**/*c", &deep));
    }
}
