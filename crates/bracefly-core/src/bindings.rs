//! What the key bindings of macOS do that are neither a key nor a command of
//! the editor: what the system has on Control with K, Y, T and L, and what a
//! user's own key file can name besides. They follow what Apple says of its
//! text system, and where that says nothing the way WebKit has it.
//!
//! The text of a view and the text fields share these rules, as they share
//! those of [`crate::words`]: a rule asks a text for its places, and says
//! what is to be selected, written or deleted.

use std::ops::Range;

use crate::ui::Binding;
use crate::words::CharClass;

/// The places of a text that the rules ask for, in the unit in which it
/// counts them.
pub(crate) trait Places {
    /// Where the grapheme cluster before `at` starts, which can be a line
    /// ending; the start of the text itself.
    fn before(&self, at: usize) -> usize;

    /// Where the cluster at `at` ends.
    fn after(&self, at: usize) -> usize;

    /// The row with `at` as one sees it, without a line ending, and where it
    /// ends with one.
    fn row(&self, at: usize) -> (Range<usize>, usize);

    /// The line with `at` in the same way.
    fn line(&self, at: usize) -> (Range<usize>, usize);

    /// The word at `at`, or the one that ends there.
    fn word(&self, at: usize) -> Option<Range<usize>>;

    /// The text in `range`.
    fn text(&self, range: Range<usize>) -> String;
}

/// What a binding does at one cursor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Deed {
    /// Deletes this, which may be nothing.
    Delete(Range<usize>),
    /// Writes the text in place of the range, with the cursor behind it.
    Write(Range<usize>, String),
    /// Selects from the first place to the second one, where the cursor
    /// goes.
    Select(usize, usize),
}

/// What `binding` does in `text` with the selection from `anchor` to
/// `cursor`, which are the same place without one.
pub(crate) fn deed(binding: Binding, text: &impl Places, (anchor, cursor): (usize, usize)) -> Deed {
    let selection = anchor.min(cursor)..anchor.max(cursor);
    let nothing = Deed::Select(anchor, cursor);
    match binding {
        Binding::DeleteToRowStart
        | Binding::DeleteToRowEnd
        | Binding::DeleteToLineStart
        | Binding::DeleteToLineEnd
            if selection.is_empty() =>
        {
            let to = end_of_deletion(binding, text, cursor);
            Deed::Delete(to.min(cursor)..to.max(cursor))
        }
        Binding::DeleteToRowStart
        | Binding::DeleteToRowEnd
        | Binding::DeleteToLineStart
        | Binding::DeleteToLineEnd
        | Binding::DeleteToMark
        | Binding::DeleteSelection => Deed::Delete(selection),
        Binding::Transpose => swapped(text, &selection).unwrap_or(nothing),
        Binding::Uppercase | Binding::Lowercase | Binding::Capitalize => {
            let words = words_of(text, &selection);
            let old = text.text(words.clone());
            written(words, &old, in_case(&old, binding))
        }
        Binding::SelectWord => {
            let words = words_of(text, &selection);
            Deed::Select(words.start, words.end)
        }
        Binding::SelectRow => {
            let (first, _) = text.row(selection.start);
            Deed::Select(first.start, text.row(last_of(text, &selection)).1)
        }
        Binding::SelectLine => {
            let (first, _) = text.line(selection.start);
            Deed::Select(first.start, text.line(last_of(text, &selection)).1)
        }
        // The edge of the line, or of the next one from there.
        Binding::SelectToLineStart => {
            let (line, _) = text.line(cursor);
            let start = if cursor > line.start {
                line.start
            } else {
                text.line(text.before(cursor)).0.start
            };
            Deed::Select(anchor, start)
        }
        Binding::SelectToLineEnd => {
            let (line, next) = text.line(cursor);
            let end = if cursor < line.end {
                line.end
            } else {
                text.line(next).0.end
            };
            Deed::Select(anchor, end)
        }
        // These need more than the text around the cursor.
        Binding::Yank
        | Binding::SetMark
        | Binding::SelectToMark
        | Binding::SwapWithMark
        | Binding::ScrollRowUp
        | Binding::ScrollRowDown
        | Binding::Center => nothing,
    }
}

/// How far from `at` `binding` deletes: to the edge of the row or the line,
/// and from that edge over what lies behind it, such as the line ending.
fn end_of_deletion(binding: Binding, text: &impl Places, at: usize) -> usize {
    let (edges, end) = match binding {
        Binding::DeleteToRowStart | Binding::DeleteToRowEnd => text.row(at),
        _ => text.line(at),
    };
    match binding {
        Binding::DeleteToRowStart | Binding::DeleteToLineStart if at > edges.start => edges.start,
        Binding::DeleteToRowStart | Binding::DeleteToLineStart => text.before(at),
        _ if at < edges.end => edges.end,
        _ => end,
    }
}

/// Where the last cluster of `selection` starts, or the cursor without one:
/// a selection that ends with a line does not touch the next one.
fn last_of(text: &impl Places, selection: &Range<usize>) -> usize {
    if selection.is_empty() {
        selection.end
    } else {
        text.before(selection.end)
    }
}

/// The word at the cursor, or `selection` with the whole of the words that it
/// has a part of.
fn words_of(text: &impl Places, selection: &Range<usize>) -> Range<usize> {
    if selection.is_empty() {
        return text.word(selection.start).unwrap_or(selection.clone());
    }
    let whole = |at: usize| text.word(at).filter(|word| word.end > at);
    let (first, last) = (whole(selection.start), whole(last_of(text, selection)));
    first.map_or(selection.start, |word| word.start)..last.map_or(selection.end, |word| word.end)
}

/// Swaps the clusters on both sides of the cursor, or at the end of a line the
/// two before it. `None` for a selection and at the start of a line.
fn swapped(text: &impl Places, selection: &Range<usize>) -> Option<Deed> {
    let at = selection.start;
    let (line, _) = text.line(at);
    let end = if at < line.end { text.after(at) } else { at };
    let middle = text.before(end);
    if !selection.is_empty() || middle <= line.start {
        return None;
    }
    let start = text.before(middle);
    let (first, second) = (text.text(start..middle), text.text(middle..end));
    let old = format!("{first}{second}");
    Some(written(start..end, &old, second + &first))
}

/// Writes `new` in place of `range` with the text `old`; where both are alike
/// the cursor only goes behind it.
fn written(range: Range<usize>, old: &str, new: String) -> Deed {
    if old == new {
        Deed::Select(range.end, range.end)
    } else {
        Deed::Write(range, new)
    }
}

/// `text` in the case that `binding` asks for. A word that begins with a
/// capital goes on after an apostrophe, as in `Don't`.
fn in_case(text: &str, binding: Binding) -> String {
    match binding {
        Binding::Uppercase => text.to_uppercase(),
        Binding::Lowercase => text.to_lowercase(),
        _ => {
            let mut changed = String::with_capacity(text.len());
            let mut inside = false;
            for character in text.chars() {
                let is_first = !inside;
                inside = CharClass::of(character) == CharClass::Word
                    || inside && matches!(character, '\'' | '\u{2019}');
                if is_first {
                    changed.extend(character.to_uppercase());
                } else {
                    changed.extend(character.to_lowercase());
                }
            }
            changed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::in_case;
    use crate::ui::Binding;

    #[test]
    fn words_change_their_case() {
        let text = "don\u{2019}t STOP, foo_bar-\u{E4}pfel 2nd";
        let changed = [Binding::Uppercase, Binding::Lowercase, Binding::Capitalize]
            .map(|binding| in_case(text, binding));
        assert_eq!(
            changed,
            [
                "DON\u{2019}T STOP, FOO_BAR-\u{C4}PFEL 2ND",
                "don\u{2019}t stop, foo_bar-\u{E4}pfel 2nd",
                "Don\u{2019}t Stop, Foo_bar-\u{C4}pfel 2nd",
            ]
        );
        assert_eq!(in_case("'a' 'b", Binding::Capitalize), "'A' 'B");
    }
}
