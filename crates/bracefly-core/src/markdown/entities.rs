//! The characters that HTML names (`&copy;`) or counts (`&#169;`). Of the names only
//! those are known that people write; another one shows as it is typed.

/// The names with their characters, in the order of the names.
const NAMED: &[(&str, char)] = &[
    ("Auml", 'Ä'),
    ("Dagger", '‡'),
    ("Delta", 'Δ'),
    ("Eacute", 'É'),
    ("Omega", 'Ω'),
    ("Ouml", 'Ö'),
    ("Sigma", 'Σ'),
    ("Uuml", 'Ü'),
    ("aacute", 'á'),
    ("acirc", 'â'),
    ("agrave", 'à'),
    ("alpha", 'α'),
    ("amp", '&'),
    ("apos", '\''),
    ("asymp", '≈'),
    ("atilde", 'ã'),
    ("auml", 'ä'),
    ("beta", 'β'),
    ("bull", '•'),
    ("ccedil", 'ç'),
    ("cent", '¢'),
    ("check", '✓'),
    ("copy", '©'),
    ("cross", '✗'),
    ("dagger", '†'),
    ("darr", '↓'),
    ("deg", '°'),
    ("delta", 'δ'),
    ("divide", '÷'),
    ("eacute", 'é'),
    ("ecirc", 'ê'),
    ("egrave", 'è'),
    ("emsp", '\u{2003}'),
    ("ensp", '\u{2002}'),
    ("epsilon", 'ε'),
    ("euml", 'ë'),
    ("euro", '€'),
    ("frac12", '½'),
    ("frac14", '¼'),
    ("frac34", '¾'),
    ("gamma", 'γ'),
    ("ge", '≥'),
    ("gt", '>'),
    ("harr", '↔'),
    ("hearts", '♥'),
    ("hellip", '…'),
    ("iacute", 'í'),
    ("iexcl", '¡'),
    ("infin", '∞'),
    ("iquest", '¿'),
    ("lambda", 'λ'),
    ("laquo", '«'),
    ("larr", '←'),
    ("lbrace", '{'),
    ("lbrack", '['),
    ("ldquo", '“'),
    ("le", '≤'),
    ("lsaquo", '‹'),
    ("lsquo", '‘'),
    ("lt", '<'),
    ("mdash", '—'),
    ("micro", 'µ'),
    ("middot", '·'),
    ("minus", '−'),
    ("mu", 'μ'),
    ("nbsp", '\u{A0}'),
    ("ndash", '–'),
    ("ne", '≠'),
    ("not", '¬'),
    ("ntilde", 'ñ'),
    ("num", '#'),
    ("oacute", 'ó'),
    ("omega", 'ω'),
    ("ouml", 'ö'),
    ("para", '¶'),
    ("permil", '‰'),
    ("pi", 'π'),
    ("plusmn", '±'),
    ("pound", '£'),
    ("prime", '′'),
    ("quot", '"'),
    ("raquo", '»'),
    ("rarr", '→'),
    ("rbrace", '}'),
    ("rbrack", ']'),
    ("rdquo", '”'),
    ("reg", '®'),
    ("rsaquo", '›'),
    ("rsquo", '’'),
    ("sbquo", '‚'),
    ("sect", '§'),
    ("shy", '\u{AD}'),
    ("sigma", 'σ'),
    ("sum", '∑'),
    ("sup2", '²'),
    ("sup3", '³'),
    ("szlig", 'ß'),
    ("theta", 'θ'),
    ("thinsp", '\u{2009}'),
    ("times", '×'),
    ("trade", '™'),
    ("uacute", 'ú'),
    ("uarr", '↑'),
    ("uuml", 'ü'),
    ("vert", '|'),
    ("yen", '¥'),
    ("zwj", '\u{200D}'),
    ("zwnj", '\u{200C}'),
];

/// The most letters that a name or a number has.
const LONGEST: usize = 10;

/// The character that `text`, which begins with `&`, names at its start, and how
/// many bytes the name has with its signs.
pub(super) fn at_start(text: &str) -> Option<(char, usize)> {
    let end = text.bytes().take(LONGEST + 2).position(|own| own == b';')?;
    let name = text[..end].strip_prefix('&')?;
    let own = if let Some(number) = name.strip_prefix('#') {
        let hexadecimal = number.strip_prefix(['x', 'X']);
        let (digits, base) = hexadecimal.map_or((number, 10), |digits| (digits, 16));
        if digits.is_empty() || !digits.bytes().all(|digit| digit.is_ascii_alphanumeric()) {
            return None;
        }
        let code = u32::from_str_radix(digits, base).ok()?;
        // What is no character has the sign for that.
        let is_none = code == 0;
        char::from_u32(code)
            .filter(|_| !is_none)
            .unwrap_or('\u{FFFD}')
    } else {
        let place = NAMED.binary_search_by(|(own, _)| (*own).cmp(name)).ok()?;
        NAMED[place].1
    };
    Some((own, end + 1))
}

/// `text` with the characters in the place of their names.
pub(super) fn replaced(text: &str) -> String {
    let mut told = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        told.push_str(&rest[..at]);
        rest = &rest[at..];
        let (own, end) = at_start(rest).unwrap_or(('&', 1));
        told.push(own);
        rest = &rest[end..];
    }
    told.push_str(rest);
    told
}

#[cfg(test)]
mod tests {
    use super::{NAMED, at_start, replaced};

    #[test]
    fn a_name_is_found_among_the_others() {
        assert!(NAMED.is_sorted_by(|one, other| one.0 < other.0));
        for (text, expected) in [
            ("&amp;", Some(('&', 5))),
            ("&auml;rger", Some(('ä', 6))),
            ("&zwnj;", Some(('\u{200C}', 6))),
            ("&#169; 2026", Some(('©', 6))),
            ("&#xE4;", Some(('ä', 6))),
            ("&#XE4;", Some(('ä', 6))),
            ("&#0;", Some(('\u{FFFD}', 4))),
            ("&#xD800;", Some(('\u{FFFD}', 8))),
            ("&", None),
            ("&;", None),
            ("&#;", None),
            ("&#x;", None),
            ("&#+5;", None),
            ("&nothing;", None),
            ("&amp", None),
            ("& amp;", None),
        ] {
            assert_eq!(at_start(text), expected, "{text}");
        }
        assert_eq!(replaced("a &lt; b &c; &#38;"), "a < b &c; &");
    }
}
