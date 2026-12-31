//! What is typed at the cursors, for the words that complete it, and putting
//! one of them there.

use super::TextView;
use crate::completing::{is_in_name, leads_to_member};
use crate::frame::{Rect, Viewport};
use crate::history::EditKind;
use crate::lang::Language;
use crate::lex::{Token, kind_at};
use crate::names::{self, Call, has_names};
use crate::theme::TokenKind;

/// How much before the cursor is looked at for the word there, in bytes: what
/// is longer is data and no name.
const FAR: usize = 256;

/// How many lines above the cursor a call can have begun whose brackets are open.
const LINES: usize = 40;
/// How many bytes before it that can be, since a line can be as long as a file.
const BYTES: usize = 32 << 10;

/// Adds the `line` with its `tokens` to `text`, with letters in the place of a string
/// and blanks in that of a comment, so that no bracket in them counts.
fn push_plain(text: &mut String, line: &str, tokens: &[Token]) {
    let mut at = 0;
    for (index, token) in tokens.iter().enumerate() {
        let start = token.start.min(line.len());
        let end = tokens.get(index + 1).map_or(line.len(), |next| next.start);
        let end = end.min(line.len());
        let filled = match token.kind {
            TokenKind::String => '_',
            TokenKind::Comment => ' ',
            _ => continue,
        };
        text.push_str(&line[at..start]);
        text.extend(std::iter::repeat_n(filled, end - start));
        at = end;
    }
    text.push_str(&line[at..]);
}

/// The word that ends at the cursor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Typed {
    /// Where it starts, in bytes.
    pub(crate) start: usize,
    /// Its letters, none where no name stands before the cursor.
    pub(crate) text: String,
    /// Whether it stands behind a dot.
    pub(crate) is_member: bool,
    /// The language there.
    pub(crate) language: Language,
    /// Whether it stands in code, and not in prose, a comment or a string.
    pub(crate) is_code: bool,
}

impl TextView {
    /// The word that is typed, with the same letters before every cursor;
    /// `None` when something is selected, when a name goes on behind a cursor,
    /// or when the cursors stand behind different words.
    pub(crate) fn typed_word(&mut self) -> Option<Typed> {
        let cursors = self.all_cursors();
        if cursors.iter().any(|cursor| cursor.selection().is_some()) {
            return None;
        }
        let context = self.highlight.context(&self.text, self.cursor);
        let language = context.map_or_else(|| self.language(), |context| context.region.language);
        let signs = language.definition().name_signs();
        let word = |at: usize| {
            let line = self.text.line_to_byte(self.text.byte_to_line(at));
            let from = self.text.floor_char_boundary(at.saturating_sub(FAR));
            let before = self.text.slice_to_string(from.max(line)..at);
            let is_over = self.char_at(at).is_some_and(|next| is_in_name(next, signs));
            let name = before.trim_end_matches(|own| is_in_name(own, signs));
            let is_member = leads_to_member(name);
            (!is_over).then(|| (before[name.len()..].to_owned(), is_member))
        };
        let (text, is_member) = word(self.cursor)?;
        if cursors.iter().any(|other| {
            let same = |(own, _): &(String, bool)| *own == text;
            !word(other.cursor).as_ref().is_some_and(same)
        }) {
            return None;
        }
        // A number goes on as one.
        if text.starts_with(char::is_numeric) {
            return None;
        }
        let is_code = context.is_some_and(|context| {
            !context.in_string_or_comment()
                && !context.region.jsx_text
                && !language.is_prose()
                && (!language.is_markup() || self.is_in_tag(self.cursor))
        });
        Some(Typed {
            start: self.cursor - text.len(),
            text,
            is_member,
            language,
            is_code,
        })
    }

    /// The call whose brackets are open before the cursor, with its places in the
    /// text; the language there, and whether the cursor stands in code.
    pub(crate) fn open_call(&mut self) -> Option<(Call, Language, bool)> {
        let context = self.highlight.context(&self.text, self.cursor)?;
        let language = context.region.language;
        if !has_names(language) {
            return None;
        }
        let line = self.text.byte_to_line(self.cursor);
        let near = |line: &usize| self.cursor - self.text.line_to_byte(*line) <= BYTES;
        let first = (line.saturating_sub(LINES)..=line).find(near)?;
        let from = self.text.line_to_byte(first);
        let (mut before, mut tokens) = (String::new(), Vec::new());
        for number in first..=line {
            let end = if number == line {
                self.cursor
            } else {
                self.text.line_to_byte(number + 1)
            };
            let content = self
                .text
                .slice_to_string(self.text.line_to_byte(number)..end);
            tokens.clear();
            self.highlight.tokens(&self.text, number, &mut tokens);
            push_plain(&mut before, &content, &tokens);
        }
        let mut call = names::open_call(&before)?;
        call.start += from;
        call.bracket += from;
        Some((call, language, !context.in_string_or_comment()))
    }

    /// Whether what stands before `at` has a colour of its own in its line, as
    /// the names in a tag do and the text between tags does not.
    fn is_in_tag(&self, at: usize) -> bool {
        let line = self.text.byte_to_line(at);
        let start = self.text.line_to_byte(line);
        let mut tokens = Vec::new();
        self.highlight.tokens(&self.text, line, &mut tokens);
        at > start && kind_at(&tokens, at - start - 1) != TokenKind::Text
    }

    /// Puts `word` in the place of the letters `typed` before every cursor, as
    /// one step of undo. Where other letters stand there, nothing changes.
    pub(crate) fn complete(&mut self, typed: &str, word: &str, viewport: &Viewport) {
        self.for_each_cursor(viewport, |view, _| {
            let start = view.cursor.checked_sub(typed.len());
            let Some(start) = start.filter(|at| view.text.is_char_boundary(*at)) else {
                return false;
            };
            if view.text.slice_to_string(start..view.cursor) != typed {
                return false;
            }
            view.replace(start..view.cursor, word, EditKind::Other, viewport);
            true
        });
    }

    /// The cell in which byte `at` of the text shows, in physical pixels from
    /// the corner of the text area; `None` when it is out of sight.
    pub(crate) fn rect_of(&self, at: usize, viewport: &Viewport) -> Option<Rect> {
        let grid = self.grid(viewport);
        let (top, cell) = self.place_in(&grid, at)?;
        Some(Rect {
            x: grid.x(cell),
            y: top,
            width: viewport.text.cell_width,
            height: viewport.text.line_height,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{click, command, press, typed, viewport};
    use super::{TextView, Typed};
    use crate::lang::Language;
    use crate::rope::Rope;
    use crate::ui::{Command, Key};

    fn view(text: &str, language: Language) -> TextView {
        let mut view = TextView::new(Rope::from(text));
        view.set_language(language);
        view
    }

    /// The word before the sign `|` in `text`, which is not of it.
    fn before(text: &str, language: Language) -> Option<Typed> {
        let at = text.find('|').expect("a cursor");
        let mut view = view(&text.replace('|', ""), language);
        view.put_cursor(at);
        view.typed_word()
    }

    #[test]
    fn the_word_before_the_cursor_is_found_with_what_leads_to_it() {
        for (text, language, word, is_member, is_code) in [
            ("let ti|", Language::Rust, "ti", false, true),
            ("tide.ho|;", Language::Rust, "ho", true, true),
            ("tide::ho|)", Language::Rust, "ho", true, true),
            ("0..ho|", Language::Rust, "ho", false, true),
            ("a->größ|", Language::Cpp, "größ", true, true),
            ("x = |", Language::Python, "", false, true),
            ("// ti|", Language::Rust, "ti", false, false),
            ("let a = \"ti|\";", Language::Rust, "ti", false, false),
            ("ti|", Language::PlainText, "ti", false, false),
            ("ti|", Language::Markdown, "ti", false, false),
            (
                "```rust\nlet ti|\n```",
                Language::Markdown,
                "ti",
                false,
                true,
            ),
            ("a { back-gr|", Language::Css, "back-gr", false, true),
            ("back-gr|", Language::Rust, "gr", false, true),
            ("$ti|", Language::JavaScript, "$ti", false, true),
            ("<di|", Language::Html, "di", false, true),
            ("<p>some te|", Language::Html, "te", false, false),
            ("a = <b>te|</b>;", Language::Tsx, "te", false, false),
        ] {
            let found = before(text, language).unwrap_or_else(|| panic!("{text}"));
            let expected = (word, is_member, is_code);
            assert_eq!(
                (&*found.text, found.is_member, found.is_code),
                expected,
                "{text}"
            );
            let at = text.find('|').expect("a cursor");
            assert_eq!(found.start, at - word.len(), "{text}");
        }
        // The language is that of the place.
        let found = before("```python\nti|\n```", Language::Markdown).expect("a word");
        assert_eq!(found.language, Language::Python);
        // In the middle of a name and in a number nothing is completed.
        assert_eq!(before("ti|de", Language::Rust), None);
        assert_eq!(before("a = 12p|", Language::Rust), None);
    }

    #[test]
    fn a_word_comes_to_every_cursor_and_undo_brings_the_letters_back() {
        let mut view = view("\n\n", Language::JavaScript);
        command(&mut view, Command::AddCursorBelow);
        assert_eq!(view.cursor_count(), 2);
        typed(&mut view, "geb");
        assert_eq!(view.typed_word().expect("a word").text, "geb");
        view.complete("geb", "getElementById", &viewport(160));
        assert_eq!(view.text.to_string(), "getElementById\ngetElementById\n");
        typed(&mut view, "(");
        command(&mut view, Command::Undo);
        command(&mut view, Command::Undo);
        assert_eq!(view.text.to_string(), "geb\ngeb\n");
        // Behind different words nothing can be completed.
        press(&mut view, Key::Escape);
        typed(&mut view, "x");
        command(&mut view, Command::AddCursorBelow);
        assert_eq!(view.typed_word(), None);
        // Neither can it be in the place of a selection.
        press(&mut view, Key::Escape);
        assert!(view.typed_word().is_some());
        command(&mut view, Command::SelectAll);
        assert_eq!(view.typed_word(), None);
    }

    /// A cursor can have gone elsewhere since the letters were read.
    #[test]
    fn a_word_goes_only_where_its_letters_stand() {
        for (text, at, expected) in [
            ("geb", 3, "getElementById"),
            ("abc", 3, "abc"),
            ("geb", 2, "geb"),
            // The letters would begin in the middle of a character.
            ("\u{6F22}\u{E9}", 5, "\u{6F22}\u{E9}"),
        ] {
            let mut view = view(text, Language::JavaScript);
            view.put_cursor(at);
            view.complete("geb", "getElementById", &viewport(160));
            assert_eq!(view.text.to_string(), expected, "{text}, {at}");
        }
    }

    #[test]
    fn the_cell_of_a_place_is_where_it_is_drawn() {
        let mut view = view("one\n\ttwo\n", Language::PlainText);
        let window = viewport(160);
        let cell = view.rect_of(5, &window).expect("a cell");
        let font = window.text;
        assert_eq!((cell.y, cell.width), (font.line_height, font.cell_width));
        let left = view.text_left(&window);
        assert_eq!(cell.x, left + 4.0 * font.cell_width);
        click(&mut view, 1, 4.0, 1.0, false);
        assert_eq!(view.cursor, 5);
        assert_eq!(view.rect_of(100, &window).map(|cell| cell.y), None);
    }

    /// Where the call around the sign `|` in `text` begins, with its line, and whether
    /// the cursor stands in code; `None` for no call.
    fn call(text: &str, language: Language) -> Option<(String, bool)> {
        let at = text.find('|').expect("a cursor");
        let whole = text.replace('|', "");
        let mut view = view(&whole, language);
        view.put_cursor(at);
        let (call, _, is_code) = view.open_call()?;
        Some((whole[call.start..call.bracket].to_owned(), is_code))
    }

    #[test]
    fn a_call_is_found_through_strings_comments_and_lines() {
        use Language::{Markdown, PlainText, Python, Rust, TypeScript};
        for (text, language, expected) in [
            ("draw(|", Rust, Some(("draw", true))),
            ("draw(a, |);", Rust, Some(("draw", true))),
            ("draw(\"(b\", '(', |", Rust, Some(("draw", true))),
            ("draw(\"(|b\")", Rust, Some(("draw", false))),
            // In a comment and behind one, over lines with both endings.
            ("draw(a, // other(\n    |", Rust, Some(("draw", true))),
            ("draw(a, /* other( */ |", Rust, Some(("draw", true))),
            (
                "draw(\r\n    a, # other(\r\n    |",
                Python,
                Some(("draw", true)),
            ),
            ("draw(a, `${other(|)}`)", TypeScript, Some(("other", true))),
            ("draw(a, `${b}(`, |", TypeScript, Some(("draw", true))),
            ("println!(|", Rust, Some(("println!", true))),
            (
                "new Map<string, number>(|",
                TypeScript,
                Some(("Map<string, number>", true)),
            ),
            ("draw(a)|", Rust, None),
            ("draw(|", PlainText, None),
            ("draw(|", Markdown, None),
        ] {
            let expected = expected.map(|(name, is_code)| (name.to_owned(), is_code));
            assert_eq!(call(text, language), expected, "{text}");
        }
        // A call that begins too far above is not looked for.
        let far = |lines: usize| format!("draw(\n{}|", "    a,\n".repeat(lines));
        assert!(call(&far(39), Rust).is_some());
        assert_eq!(call(&far(40), Rust), None);
        // Nor is one above a line without an end, but one behind that is.
        let long = format!("\"{}\",", "a".repeat(super::BYTES));
        assert_eq!(call(&format!("draw(\n{long}\n|"), Rust), None);
        let behind = call(&format!("other(\n{long}\ndraw(|"), Rust);
        assert_eq!(behind, Some(("draw".to_owned(), true)));
    }
}
