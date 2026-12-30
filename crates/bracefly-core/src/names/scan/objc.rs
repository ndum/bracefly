//! What only Objective-C has: types from `@interface` to `@end`, their properties, and
//! methods, whose names have parts. Its headers have the extension of those of C++, which
//! has no line like that.

use super::{Holder, Reader, What};
use crate::names::Kind;
use crate::names::pieces::{Piece, behind_bracket};

impl Reader {
    /// Reads `line` where only Objective-C has it so; returns whether that is so.
    pub(super) fn line_of_objc(&mut self, line: &str, pieces: &[Piece<'_>], level: usize) -> bool {
        let first = &pieces[0];
        // The words of the language have a sign before them.
        let word = pieces.get(1).filter(|_| first.is("@"));
        let word = word.map_or("", |word| word.text);
        if matches!(word, "interface" | "implementation" | "protocol") {
            self.type_of_objc(line, &pieces[1..]);
            return true;
        }
        if word == "property" {
            // What stands in the brackets says how it is held.
            let has_words = pieces.get(2).is_some_and(|next| next.is("("));
            let from = if has_words {
                behind_bracket(pieces, 2)
            } else {
                2
            };
            if let Some(owner) = self.owner(false).map(str::to_owned) {
                self.fields(line, &pieces[from..], &owner);
            }
            return true;
        }
        let begins_method =
            first.is_of(&["-", "+"]) && pieces.get(1).is_some_and(|next| next.is("("));
        if begins_method {
            // The first brackets hold what it gives, the others what it takes.
            let mut at = behind_bracket(pieces, 1);
            while let Some(piece) = pieces.get(at) {
                if !piece.is("(") {
                    at += 1;
                    continue;
                }
                let end = behind_bracket(pieces, at);
                if let Some(name) = pieces.get(end).filter(|name| name.is_name()) {
                    let gives = line[piece.end()..pieces[end - 1].at].trim().to_owned();
                    self.add_local(self.number, name.text, &gives);
                }
                at = end;
            }
            let holder = Holder::new(self.number, level, What::Function);
            self.holders.push(holder);
            return true;
        }
        // `typedef NS_ENUM(NSInteger, Kind) {`
        let named = pieces
            .iter()
            .position(|piece| matches!(piece.text, "NS_CLOSED_ENUM" | "NS_ENUM" | "NS_OPTIONS"));
        let Some(open) = named.map(|named| named + 1) else {
            return false;
        };
        let end = behind_bracket(pieces, open).min(pieces.len());
        let Some(name) = pieces[..end].iter().rev().find(|piece| piece.is_name()) else {
            return false;
        };
        self.add((name.text, Kind::Type), "", "", "");
        let mut holder = Holder::new(self.number, level, What::Enum(name.text.to_owned()));
        holder.is_bare = true;
        self.holders.push(holder);
        // The values can stand in the same line.
        if pieces.get(end).is_some_and(|next| next.is("{")) {
            let close = behind_bracket(pieces, end);
            let is_closed = pieces[close - 1].is("}");
            self.cases(
                &pieces[end + 1..close - usize::from(is_closed)],
                name.text,
                true,
            );
        }
        true
    }

    /// The type that begins on `line` and goes on up to its `@end`.
    fn type_of_objc(&mut self, line: &str, pieces: &[Piece<'_>]) {
        let Some(name) = pieces.get(1).filter(|name| name.is_name()) else {
            return;
        };
        // One that is only named there.
        if pieces.last().is_some_and(|last| last.is(";")) {
            return;
        }
        let open = pieces.iter().position(|piece| piece.is("{"));
        let head = &pieces[2..open.unwrap_or(pieces.len())];
        // What is added to a type stands in brackets, and the type itself elsewhere.
        let is_more = head.first().is_some_and(|next| next.is("("));
        let gives = super::line::bases(line, head).replace(" <", ", ");
        let gives = gives.replace(['<', '>'], "");
        if !is_more && pieces[0].text != "implementation" {
            self.add((name.text, Kind::Type), "", "", &gives);
        }
        self.holders.clear();
        self.holders.push(Holder::new(
            self.number,
            0,
            What::Type(name.text.to_owned()),
        ));
        self.is_between = true;
        // The variables of the object can stand in the same line.
        if let Some(open) = open {
            let end = behind_bracket(pieces, open);
            let inner = &pieces[open + 1..end - usize::from(end > open + 1)];
            let to = inner.last().map_or(0, Piece::end);
            self.fields(&line[..to], inner, name.text);
        }
    }
}
