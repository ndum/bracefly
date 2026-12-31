//! A stretch of a text as UI Automation knows it. It stays where it is while the text
//! changes, and ends where that ends.
#![expect(
    non_upper_case_globals,
    reason = "the constants of UI Automation have names of their own"
)]

use std::io::Result;
use std::sync::{Arc, Mutex, PoisonError};

use bracefly_core::access::{Act, Span, Text, Unit};

use super::element::gone;
use super::{Shared, arrays, provider_of};
use crate::win32::{
    BOOL, BSTR, E_INVALIDARG, IRawElementProviderSimple, ITextRangeProvider,
    ITextRangeProvider_Impl, IUnknown, SAFEARRAY, TextPatternRangeEndpoint,
    TextPatternRangeEndpoint_End, TextUnit, TextUnit_Character, TextUnit_Format, TextUnit_Line,
    TextUnit_Paragraph, TextUnit_Word, UIA_IsReadOnlyAttributeId, UIA_TEXTATTRIBUTE_ID,
    UiaGetReservedNotSupportedValue, VARIANT, objects, own_of,
};

/// A stretch of the text of the part `id`.
#[derive(Debug)]
pub(super) struct Stretch {
    shared: Arc<Shared>,
    id: u64,
    span: Mutex<Span>,
}

impl Stretch {
    pub(super) fn new(shared: &Arc<Shared>, id: u64, span: Span) -> Self {
        Self {
            shared: Arc::clone(shared),
            id,
            span: Mutex::new(span),
        }
    }

    fn span(&self) -> Span {
        *self.span.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, span: Span) {
        *self.span.lock().unwrap_or_else(PoisonError::into_inner) = span;
    }

    /// What `look` finds in the text, as long as that is there.
    fn with<T>(&self, look: impl FnOnce(&Text) -> T) -> Result<T> {
        let tree = self.shared.tree().ok_or_else(gone)?;
        let node = tree.node(self.id).ok_or_else(gone)?;
        node.part.text.as_deref().map(look).ok_or_else(gone)
    }

    fn sibling(&self, span: Span) -> ITextRangeProvider {
        Self::new(&self.shared, self.id, span).into()
    }

    /// The place of another stretch of the same text.
    fn of_other(&self, other: Option<&ITextRangeProvider>) -> Result<Span> {
        let place = |other: &Self| (other.id == self.id).then(|| other.span());
        let span = other.and_then(|other| own_of(other, place)).flatten();
        span.ok_or_else(|| E_INVALIDARG.into())
    }
}

objects! {
    Stretch = 0x53be_c4b4_ff9e_42b3_9cc8_96d1_34c1_619b: ITextRangeProvider;
}

/// The unit of the editor for `unit`; for one that it does not have the next larger one.
const fn unit_of(unit: TextUnit) -> Unit {
    match unit {
        TextUnit_Character => Unit::Character,
        TextUnit_Format | TextUnit_Word => Unit::Word,
        TextUnit_Line => Unit::Row,
        TextUnit_Paragraph => Unit::Line,
        _ => Unit::Whole,
    }
}

fn end_of(span: Span, end: TextPatternRangeEndpoint) -> usize {
    if end == TextPatternRangeEndpoint_End {
        span.end
    } else {
        span.start
    }
}

impl ITextRangeProvider_Impl for Stretch {
    fn Clone(&self) -> Result<Option<ITextRangeProvider>> {
        Ok(Some(self.sibling(self.span())))
    }

    fn Compare(&self, range: Option<&ITextRangeProvider>) -> Result<BOOL> {
        let other = self.of_other(range);
        Ok(other.is_ok_and(|other| other == self.span()).into())
    }

    fn CompareEndpoints(
        &self,
        endpoint: TextPatternRangeEndpoint,
        range: Option<&ITextRangeProvider>,
        other_endpoint: TextPatternRangeEndpoint,
    ) -> Result<i32> {
        let other = end_of(self.of_other(range)?, other_endpoint);
        Ok(match end_of(self.span(), endpoint).cmp(&other) {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        })
    }

    fn ExpandToEnclosingUnit(&self, unit: TextUnit) -> Result<()> {
        let span = self.with(|text| text.enclosing(self.span(), unit_of(unit)))?;
        self.set(span);
        Ok(())
    }

    fn FindAttribute(
        &self,
        _attribute: UIA_TEXTATTRIBUTE_ID,
        _value: &VARIANT,
        _backward: bool,
    ) -> Result<Option<ITextRangeProvider>> {
        Ok(None)
    }

    fn FindText(
        &self,
        words: &BSTR,
        backward: bool,
        ignores_case: bool,
    ) -> Result<Option<ITextRangeProvider>> {
        let words = String::from_utf16_lossy(words);
        let found = self.with(|text| text.find(self.span(), &words, backward, ignores_case))?;
        Ok(found.map(|span| self.sibling(span)))
    }

    fn GetAttributeValue(&self, attribute: UIA_TEXTATTRIBUTE_ID) -> Result<VARIANT> {
        if attribute == UIA_IsReadOnlyAttributeId {
            return Ok(self.with(|text| text.is_fixed)?.into());
        }
        // SAFETY: a plain query for the word by which UI Automation knows that there is
        // nothing to say.
        Ok(unsafe { UiaGetReservedNotSupportedValue() }?.into())
    }

    fn GetBoundingRectangles(&self) -> Result<*mut SAFEARRAY> {
        let places = self.with(|text| text.places(self.span()))?;
        let (left, top) = self.shared.corner();
        let numbers = places.into_iter().flat_map(|own| {
            [
                left + f64::from(own.x),
                top + f64::from(own.y),
                f64::from(own.width),
                f64::from(own.height),
            ]
        });
        arrays::of_places(&numbers.collect::<Vec<f64>>())
    }

    fn GetEnclosingElement(&self) -> Result<Option<IRawElementProviderSimple>> {
        Ok(Some(provider_of(&self.shared, self.id)))
    }

    fn GetText(&self, most: i32) -> Result<BSTR> {
        let most = usize::try_from(most).ok();
        let text = self.with(|text| text.read(self.span(), most))?;
        Ok(BSTR::from(&*text))
    }

    fn Move(&self, unit: TextUnit, count: i32) -> Result<i32> {
        let (span, went) = self.with(|text| text.moved(self.span(), unit_of(unit), count))?;
        self.set(span);
        Ok(went)
    }

    fn MoveEndpointByUnit(
        &self,
        endpoint: TextPatternRangeEndpoint,
        unit: TextUnit,
        count: i32,
    ) -> Result<i32> {
        let is_end = endpoint == TextPatternRangeEndpoint_End;
        let (span, went) =
            self.with(|text| text.stretched(self.span(), is_end, unit_of(unit), count))?;
        self.set(span);
        Ok(went)
    }

    fn MoveEndpointByRange(
        &self,
        endpoint: TextPatternRangeEndpoint,
        range: Option<&ITextRangeProvider>,
        other_endpoint: TextPatternRangeEndpoint,
    ) -> Result<()> {
        let at = end_of(self.of_other(range)?, other_endpoint);
        let span = self.span();
        self.set(if endpoint == TextPatternRangeEndpoint_End {
            Span {
                start: span.start.min(at),
                end: at,
            }
        } else {
            Span {
                start: at,
                end: span.end.max(at),
            }
        });
        Ok(())
    }

    fn Select(&self) -> Result<()> {
        self.with(|_| ())?;
        self.shared.ask(Act::Select(self.id, self.span()));
        Ok(())
    }

    fn AddToSelection(&self) -> Result<()> {
        ITextRangeProvider_Impl::Select(self)
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        self.with(|_| ())?;
        self.shared
            .ask(Act::Select(self.id, Span::at(self.span().end)));
        Ok(())
    }

    fn ScrollIntoView(&self, _to_top: bool) -> Result<()> {
        // What one reads shows when the cursor goes there.
        self.with(|_| ())
    }

    fn GetChildren(&self) -> Result<*mut SAFEARRAY> {
        arrays::of_objects::<IUnknown>(&[])
    }
}
