//! A command as a line: taken apart into its words, with names in braces that
//! stand for something else, such as `{file}`, and put together again for the
//! eyes of the user or for a shell.

/// The words of `line`. One with spaces stands between quotation marks, single
/// or double; nothing else has a meaning, so that a path of Windows is itself.
pub(crate) fn words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    for sign in line.chars() {
        match quote {
            Some(open) if sign == open => quote = None,
            None if matches!(sign, '"' | '\'') => {
                quote = Some(sign);
                word.get_or_insert_default();
            }
            None if sign.is_whitespace() => words.extend(word.take()),
            _ => word.get_or_insert_default().push(sign),
        }
    }
    words.extend(word);
    words
}

/// The word that stands for all arguments of the user.
pub(crate) const ARGUMENTS: &str = "{arguments}";

/// `text` with what `value` gives for each name in braces.
///
/// # Errors
///
/// The name for which it gives nothing.
pub(crate) fn filled(text: &str, value: &dyn Fn(&str) -> Option<String>) -> Result<String, String> {
    let mut filled = String::new();
    let mut rest = text;
    while let Some((before, behind)) = rest.split_once('{') {
        filled.push_str(before);
        let Some((name, after)) = behind.split_once('}') else {
            filled.push('{');
            rest = behind;
            continue;
        };
        let is_name = |sign: char| sign.is_ascii_alphanumeric() || "_+()".contains(sign);
        if name.is_empty() || !name.chars().all(is_name) {
            // Braces that mean themselves.
            filled.push('{');
            rest = behind;
            continue;
        }
        filled.push_str(&value(name).ok_or_else(|| name.to_owned())?);
        rest = after;
    }
    filled.push_str(rest);
    Ok(filled)
}

/// `words` with the `arguments` of the user in the place of [`ARGUMENTS`], and with
/// what `value` gives for every other one. `--` stands before arguments and means
/// nothing without them. In a longer word, such as `--args={arguments}`, they stand
/// as one line, and the word is nothing without them.
///
/// # Errors
///
/// As `value`.
pub(crate) fn with_arguments<E>(
    words: &[String],
    arguments: &[String],
    value: impl Fn(&String) -> Result<String, E>,
) -> Result<Vec<String>, E> {
    let mut all: Vec<String> = Vec::with_capacity(words.len() + arguments.len());
    for word in words {
        if word != ARGUMENTS {
            match word.split_once(ARGUMENTS) {
                None => all.push(value(word)?),
                Some(_) if arguments.is_empty() => {}
                Some((before, after)) => {
                    all.push(format!("{before}{}{after}", shown(arguments)));
                }
            }
            continue;
        }
        if arguments.is_empty() {
            all.pop_if(|last| last == "--");
        }
        all.extend_from_slice(arguments);
    }
    Ok(all)
}

/// `line` with its spaces and quotation marks as a shell of the kind `shell`
/// takes them, by the name of its program without the ending. PowerShell would
/// only say what stands in quotation marks at the start of a line, so that gets
/// its sign for a command.
///
/// A name can come from somebody else, and no word of the line may end it or begin
/// another command. The end of a line would do so in every shell and is left out, and
/// so is what no quotation marks can hold in `cmd`.
pub(crate) fn typed(words: &[String], shell: &str) -> String {
    let shell = shell.to_ascii_lowercase();
    let is_power = matches!(shell.as_str(), "pwsh" | "powershell");
    // PowerShell makes a list of words with a comma, and cmd has names between these.
    let others = match shell.as_str() {
        "cmd" => ",",
        _ if is_power => "%",
        _ => ",%",
    };
    let is_plain =
        |sign: char| sign.is_alphanumeric() || r"_-+./:\=@".contains(sign) || others.contains(sign);
    let mut line = String::new();
    for (index, word) in words.iter().enumerate() {
        if index > 0 {
            line.push(' ');
        }
        let word: String = word.chars().filter(|sign| !sign.is_control()).collect();
        // The other shells take a backslash for something else.
        let is_other = !is_power && shell != "cmd";
        if !word.is_empty() && word.chars().all(is_plain) && !(is_other && word.contains('\\')) {
            line.push_str(&word);
        } else if shell == "cmd" {
            line.push_str(&format!("\"{}\"", word.replace('"', "")));
        } else if is_power {
            let sign = if index == 0 { "& " } else { "" };
            line.push_str(sign);
            line.push('\'');
            for own in word.chars() {
                // It takes the curly ones for the same, and two of them for one.
                if matches!(own, '\'' | '\u{2018}'..='\u{201B}') {
                    line.push(own);
                }
                line.push(own);
            }
            line.push('\'');
        } else {
            line.push_str(&format!("'{}'", word.replace('\'', r"'\''")));
        }
    }
    line
}

/// `text` with the signs written out that would hide or move what stands
/// beside them: the ends of lines, those that turn the direction of writing, and
/// those that nobody sees. A command that somebody else wrote shows so what it is.
pub(crate) fn open_to_see(text: &str) -> String {
    let mut open = String::new();
    let mut before = None;
    let mut signs = text.chars().peekable();
    while let Some(sign) = signs.next() {
        let is_hidden = match sign {
            // Some languages and pictures need these between two of their signs.
            '\u{200C}' | '\u{200D}' => {
                let is_own = |beside: Option<char>| beside.is_some_and(|own| !own.is_ascii());
                !(is_own(before) && is_own(signs.peek().copied()))
            }
            '\u{AD}'
            | '\u{61C}'
            | '\u{115F}'
            | '\u{1160}'
            | '\u{180B}'..='\u{180F}'
            | '\u{200B}'..='\u{200F}'
            | '\u{2028}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{3164}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFF9}'..='\u{FFFB}'
            | '\u{E0000}'..='\u{E0FFF}' => true,
            _ => sign.is_control(),
        };
        if is_hidden {
            open.extend(sign.escape_default());
        } else {
            open.push(sign);
        }
        before = Some(sign);
    }
    open
}

/// The same for one line of a question, of `most` signs at the most. A longer one shows
/// its start and its end, so that nobody hides behind the first what stands last.
pub(crate) fn brief(text: &str, most: usize) -> String {
    let open = open_to_see(text);
    let signs: Vec<char> = open.chars().collect();
    if signs.len() <= most {
        return open;
    }
    let end = signs.len() - most / 3;
    let [start, end] = [&signs[..most * 2 / 3], &signs[end..]];
    let [start, end] = [start, end].map(|part| part.iter().collect::<String>());
    format!("{start} \u{2026} {end}")
}

/// The words as a line for the eyes of the user, which [`words`] would take
/// apart into the same ones.
pub(crate) fn shown(words: &[String]) -> String {
    let word = |word: &String| {
        let is_plain = |sign: char| !(sign.is_whitespace() || matches!(sign, '"' | '\''));
        if !word.is_empty() && word.chars().all(is_plain) {
            word.clone()
        } else if word.contains('"') {
            // What holds both kinds is put together from two parts.
            let parts = word.split('\'').map(|part| format!("'{part}'"));
            parts.collect::<Vec<_>>().join("\"'\"")
        } else {
            format!("\"{word}\"")
        }
    };
    words.iter().map(word).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::{brief, filled, open_to_see, shown, typed, with_arguments, words};

    fn list(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn a_line_is_taken_apart_at_its_spaces() {
        for (line, expected) in [
            ("", &[][..]),
            ("  ", &[]),
            (
                "python a.py  hamburg\t3",
                &["python", "a.py", "hamburg", "3"],
            ),
            (
                r#""C:\Program Files\x.exe" -a"#,
                &[r"C:\Program Files\x.exe", "-a"],
            ),
            (r#"--name='a b'c "" '"'"#, &["--name=a bc", "", "\""]),
            (r"C:\tools\x\ y", &[r"C:\tools\x\", "y"]),
            // A quotation mark without an end goes to the end of the line.
            ("a 'b c", &["a", "b c"]),
        ] {
            assert_eq!(words(line), expected, "{line}");
        }
    }

    #[test]
    fn the_arguments_come_in_their_place() {
        let with = |words: &str, arguments: &[&str]| {
            let arguments = list(arguments);
            let own = |word: &String| {
                if word == "?" {
                    Err(())
                } else {
                    Ok(word.clone())
                }
            };
            with_arguments(&super::words(words), &arguments, own).map(|all| all.join(" "))
        };
        assert_eq!(
            with("run -- {arguments} -v", &["a", "b"]),
            Ok("run -- a b -v".into())
        );
        assert_eq!(with("run -- {arguments} -v", &[]), Ok("run -v".into()));
        // One that the user gives is an argument like the others.
        assert_eq!(with("run {arguments}", &["a", "--"]), Ok("run a --".into()));
        assert_eq!(with("run --", &[]), Ok("run --".into()));
        // In a word that begins otherwise they are one line, as that program takes
        // it apart again.
        let long = "gradle run --args={arguments}";
        assert_eq!(
            with(long, &["a", "two words"]),
            Ok("gradle run --args=a \"two words\"".into())
        );
        assert_eq!(with(long, &[]), Ok("gradle run".into()));
        assert_eq!(with("run ? {arguments}", &[]), Err(()));
    }

    #[test]
    fn nothing_hides_in_a_command() {
        assert_eq!(open_to_see("npm run dev"), "npm run dev");
        assert_eq!(open_to_see("Grüezi 日本 ✓"), "Grüezi 日本 ✓");
        assert_eq!(open_to_see("a\r\nb\tc"), r"a\r\nb\tc");
        assert_eq!(open_to_see("x\u{202E}y\u{2069}"), r"x\u{202e}y\u{2069}");
        for hidden in [
            '\u{2028}',
            '\u{2029}',
            '\u{61C}',
            '\u{200B}',
            '\u{200D}',
            '\u{FEFF}',
            '\u{3164}',
            '\u{E0041}',
            '\u{AD}',
        ] {
            let text = open_to_see(&format!("a{hidden}b"));
            assert_eq!(text, format!("a{}b", hidden.escape_default()));
        }
        // Beside a letter of a command it hides, on whichever side that stands.
        for (text, open) in [
            ("\u{E4}\u{200D}b", "\u{E4}\\u{200d}b"),
            ("a\u{200C}\u{E4}", "a\\u{200c}\u{E4}"),
            ("\u{E4}\u{200D}", "\u{E4}\\u{200d}"),
        ] {
            assert_eq!(open_to_see(text), open);
        }
        // A family is one picture, and Persian has words that this sign parts.
        for text in [
            "\u{1F468}\u{200D}\u{1F469}",
            "\u{645}\u{6CC}\u{200C}\u{62E}",
        ] {
            assert_eq!(open_to_see(text), text);
        }
    }

    /// Somebody could write a command whose end nobody sees.
    #[test]
    fn a_long_line_shows_its_start_and_its_end() {
        assert_eq!(brief("filter.a.clean = b", 160), "filter.a.clean = b");
        let long = format!("filter.a.clean = b {} evil", " ".repeat(500));
        let line = brief(&long, 160);
        assert!(line.starts_with("filter.a.clean = b ") && line.ends_with(" evil"));
        assert!(line.contains('\u{2026}') && line.chars().count() <= 162);
        assert_eq!(brief(&"\u{E4}".repeat(160), 160), "\u{E4}".repeat(160));
    }

    #[test]
    fn what_is_shown_has_the_same_words() {
        for (all, line) in [
            (&["python", "a.py"][..], "python a.py"),
            (&["a b", "", "it's"], r#""a b" "" "it's""#),
            (&[r#"say "it's""#], r#"'say "it'"'"'s"'"#),
        ] {
            assert_eq!(shown(&list(all)), line);
            assert_eq!(words(line), all);
        }
    }

    #[test]
    fn names_in_braces_stand_for_something() {
        let value = |name: &str| match name {
            "file" => Some("a b.py".to_owned()),
            "ProgramFiles(x86)" => Some("C:/x".to_owned()),
            _ => None,
        };
        let filled = |text: &str| filled(text, &value);
        assert_eq!(filled("run {file}!"), Ok("run a b.py!".to_owned()));
        assert_eq!(filled("{file}{file}"), Ok("a b.pya b.py".to_owned()));
        assert_eq!(filled("{ProgramFiles(x86)}/y"), Ok("C:/x/y".to_owned()));
        assert_eq!(filled("{port}"), Err("port".to_owned()));
        // Braces that hold no name mean themselves.
        for text in ["{}", "{ x: 1 }", "a { b", "}{", "{{file"] {
            assert_eq!(filled(text), Ok(text.to_owned()));
        }
    }

    #[test]
    fn each_shell_gets_the_words_as_it_takes_them() {
        let venv = list(&[
            r".venv\Scripts\python.exe",
            "-m",
            "pip",
            "install",
            "debugpy",
        ]);
        let far = list(&[r"C:\My Tools\python.exe", "it's"]);
        assert_eq!(
            typed(&venv, "pwsh"),
            r".venv\Scripts\python.exe -m pip install debugpy"
        );
        assert_eq!(
            typed(&venv, "cmd"),
            r".venv\Scripts\python.exe -m pip install debugpy"
        );
        assert_eq!(
            typed(&venv, "bash"),
            r"'.venv\Scripts\python.exe' -m pip install debugpy"
        );
        assert_eq!(
            typed(&far, "PowerShell"),
            r"& 'C:\My Tools\python.exe' 'it''s'"
        );
        assert_eq!(typed(&far, "cmd"), r#""C:\My Tools\python.exe" "it's""#);
        assert_eq!(typed(&far, "zsh"), r"'C:\My Tools\python.exe' 'it'\''s'");
        assert_eq!(typed(&list(&["a", ""]), "zsh"), "a ''");
        // Whatever a branch is called, it stays one word of the line.
        let name = "a\u{2019};calc;\u{2018}b,c\nd";
        assert_eq!(
            typed(&list(&["git", "push", name]), "pwsh"),
            "git push 'a\u{2019}\u{2019};calc;\u{2018}\u{2018}b,cd'"
        );
        let name = list(&["git", "a\"&calc&\"b", "%PATH%", "a,b"]);
        assert_eq!(typed(&name, "cmd"), "git \"a&calc&b\" \"%PATH%\" a,b");
        assert_eq!(typed(&name[2..], "powershell"), "%PATH% 'a,b'");
        assert_eq!(typed(&name[2..], "bash"), "%PATH% a,b");
    }
}
