//! The two values of Git's configuration that the ignore rules need:
//! `core.excludesFile`, the global excludes file, and `core.ignoreCase`. Only
//! the `[core]` section is read; includes, conditional includes and lines
//! continued with a backslash are not followed.

/// The values read, each `None` while no file set it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Core {
    pub(super) excludes_file: Option<String>,
    pub(super) ignore_case: Option<bool>,
}

impl Core {
    /// Reads the `[core]` values of the configuration `text`; a value set
    /// there replaces the one read before, as Git's later files override
    /// its earlier ones.
    pub(super) fn read(&mut self, text: &str) {
        let mut in_core = false;
        for line in text.lines() {
            let mut line = line.trim_start();
            if line.starts_with('[') {
                let Some(end) = line.find(']') else {
                    in_core = false;
                    continue;
                };
                let header = line[1..end].trim();
                // `[core]` only; a subsection such as `[core "x"]` or
                // `[core.x]` is another section.
                in_core = header.eq_ignore_ascii_case("core");
                line = line[end + 1..].trim_start();
            }
            if !in_core || line.is_empty() || line.starts_with(['#', ';']) {
                continue;
            }
            let key_end = line
                .find(|character: char| !(character.is_ascii_alphanumeric() || character == '-'))
                .unwrap_or(line.len());
            let key = &line[..key_end];
            let rest = line[key_end..].trim_start();
            let value = match rest.strip_prefix('=') {
                Some(value) => Some(parse_value(value)),
                // A key without a value is a boolean that is true.
                None if rest.is_empty() || rest.starts_with(['#', ';']) => None,
                None => continue,
            };
            if key.eq_ignore_ascii_case("excludesfile") {
                if let Some(value) = value {
                    self.excludes_file = Some(value);
                }
            } else if key.eq_ignore_ascii_case("ignorecase") {
                self.ignore_case = match value {
                    None => Some(true),
                    Some(value) => parse_bool(&value),
                };
            }
        }
    }
}

/// A value after its `=`: whitespace around it dropped, quotes joined,
/// the escapes `\\`, `\"`, `\n`, `\t` and `\b` resolved, and a comment
/// outside quotes cut off.
fn parse_value(text: &str) -> String {
    let mut value = String::new();
    // The length of the value without the spaces that end it outside
    // quotes.
    let mut kept = 0;
    let mut quoted = false;
    let mut characters = text.trim_start().chars();
    while let Some(character) = characters.next() {
        match character {
            '"' => {
                quoted = !quoted;
                kept = value.len();
            }
            '\\' => {
                match characters.next() {
                    Some('n') => value.push('\n'),
                    Some('t') => value.push('\t'),
                    Some('b') => value.push('\u{8}'),
                    Some(other) => value.push(other),
                    None => {}
                }
                kept = value.len();
            }
            '#' | ';' if !quoted => break,
            _ => {
                value.push(character);
                if quoted || !character.is_whitespace() {
                    kept = value.len();
                }
            }
        }
    }
    value.truncate(kept);
    value
}

/// A boolean as Git writes it; `None` for a value that is none.
fn parse_bool(value: &str) -> Option<bool> {
    let value = value.trim();
    if ["true", "yes", "on"]
        .iter()
        .any(|word| value.eq_ignore_ascii_case(word))
    {
        return Some(true);
    }
    if value.is_empty()
        || ["false", "no", "off"]
            .iter()
            .any(|word| value.eq_ignore_ascii_case(word))
    {
        return Some(false);
    }
    value.parse::<i64>().ok().map(|number| number != 0)
}

#[cfg(test)]
mod tests {
    use super::Core;

    #[test]
    fn the_core_section_gives_the_excludes_file_and_the_case() {
        let mut core = Core::default();
        core.read(
            "[user]\n\tname = Someone\n\texcludesFile = ~/wrong\n\
             [Core]\n\tExcludesFile = \"~/.git ignore\" # a comment\n\
             \tignorecase\n[core \"sub\"]\n\tignorecase = false\n",
        );
        assert_eq!(core.excludes_file.as_deref(), Some("~/.git ignore"));
        assert_eq!(core.ignore_case, Some(true));
        core.read("[core] ignoreCase = no\n\texcludesfile = /etc/ignore ; old\n");
        assert_eq!(core.excludes_file.as_deref(), Some("/etc/ignore"));
        assert_eq!(core.ignore_case, Some(false));
        core.read("[core]\n\texcludesfile = D:\\\\tools\\\\git-ignore\n\tignorecase = 1\n");
        assert_eq!(core.excludes_file.as_deref(), Some("D:\\tools\\git-ignore"));
        assert_eq!(core.ignore_case, Some(true));
    }
}
