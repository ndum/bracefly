//! The text input of macOS: the text that it types and composes, and what it asks of the
//! text around the cursor.

use super::EditorView;
use crate::apple::{
    AnyObject, NSArray, NSAttributedString, NSAttributedStringKey, NSNotFound, NSPoint, NSRange,
    NSRect, NSString, NSUInteger, Own, Retained, Sel,
};
use crate::input::command_event;
use bracefly_core::composition::Composition;
use bracefly_core::ui::Event;

#[expect(
    clippy::missing_const_for_fn,
    clippy::unused_self,
    reason = "macOS asks the object, whatever that needs"
)]
impl EditorView {
    pub(super) fn insert_text(&self, string: &AnyObject, _replacement_range: NSRange) {
        self.compose(None);
        let text = text_of(string);
        if !text.is_empty() {
            self.dispatch(&Event::Text(text));
        }
    }

    pub(super) fn do_command_by_selector(&self, selector: Sel) {
        let name = selector.name().to_string_lossy();
        if let Some(event) = command_event(&name) {
            self.dispatch(&event);
        }
    }

    pub(super) fn set_marked_text(
        &self,
        string: &AnyObject,
        selected_range: NSRange,
        _replacement_range: NSRange,
    ) {
        let start = selected_range.location;
        let chosen = start..start.saturating_add(selected_range.length);
        self.compose(Composition::new(&text_of(string), chosen, start));
    }

    /// The system ends a composition and keeps what it has so far, as if
    /// it had been typed; to drop it, it marks an empty text.
    pub(super) fn unmark_text(&self) {
        self.type_composition();
    }

    /// What is selected in the composition, or its cursor. The text of
    /// the editor counts for nothing here, and so the composition begins
    /// at zero.
    pub(super) fn selected_range(&self) -> NSRange {
        let marked = self.ivars().marked.borrow();
        let own = marked.as_ref().map_or(0..0, Composition::selected);
        NSRange::new(own.start, own.len())
    }

    pub(super) fn marked_range(&self) -> NSRange {
        let marked = self.ivars().marked.borrow();
        marked.as_ref().map_or(NSRange::new(not_found(), 0), |own| {
            NSRange::new(0, own.text().encode_utf16().count())
        })
    }

    pub(super) fn has_marked_text(&self) -> bool {
        self.is_composing()
    }

    pub(super) fn attributed_substring(
        &self,
        _range: NSRange,
        _actual_range: *mut NSRange,
    ) -> Option<Retained<NSAttributedString>> {
        None
    }

    pub(super) fn valid_attributes_for_marked_text(
        &self,
    ) -> Retained<NSArray<NSAttributedStringKey>> {
        NSArray::new()
    }

    /// The rectangle next to which the system shows its windows for the
    /// input, such as the one with the emoji or the proposals of an input
    /// method: the `range` of the composition, the cursor without one, or
    /// the top left corner of the view while none shows.
    pub(super) fn first_rect_for_character_range(
        &self,
        range: NSRange,
        _actual_range: *mut NSRange,
    ) -> NSRect {
        let caret = self.ivars().caret.get().unwrap_or_default();
        let marked = self.ivars().marked.borrow();
        let caret = match (caret.composed, marked.as_ref()) {
            (Some(area), Some(own)) => {
                let end = range.location.saturating_add(range.length);
                own.place_of(range.location..end, area)
            }
            _ => caret.rect,
        };
        self.on_screen(caret)
    }

    pub(super) fn character_index_for_point(&self, _point: NSPoint) -> NSUInteger {
        not_found()
    }
}

/// `NSNotFound` as an index.
const fn not_found() -> NSUInteger {
    NSNotFound.cast_unsigned()
}

/// The text of an `NSString` or `NSAttributedString` from the text input.
fn text_of(string: &AnyObject) -> String {
    if let Some(attributed) = string.downcast_ref::<NSAttributedString>() {
        attributed.string().to_string()
    } else if let Some(own) = string.downcast_ref::<NSString>() {
        own.to_string()
    } else {
        String::new()
    }
}
