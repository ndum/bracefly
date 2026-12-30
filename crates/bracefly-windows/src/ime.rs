//! Input methods, for languages such as Chinese, Japanese and Korean. Windows sends the
//! window what one composes, and the editor shows that itself in the text; the proposals
//! show in a window of the input method, which gets its place from the cursor
//! (`caret.rs`). This is the older interface of Windows for them, IMM32, which the input
//! methods for the newer one serve as well.

use std::ops::Range;

use bracefly_core::composition::Composition;
use bracefly_core::ui::Event;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Input::Ime::{
    ATTR_TARGET_CONVERTED, ATTR_TARGET_NOTCONVERTED, CPS_COMPLETE, CS_NOMOVECARET, GCS_COMPATTR,
    GCS_COMPSTR, GCS_CURSORPOS, GCS_RESULTSTR, IME_COMPOSITION_STRING, ISC_SHOWUICOMPOSITIONWINDOW,
    ImmGetCompositionStringW, ImmGetContext, ImmNotifyIME, ImmReleaseContext, NI_COMPOSITIONSTR,
};

/// The `lparam` of a `WM_IME_SETCONTEXT` that leaves everything to Windows but the window
/// with what is composed.
pub(crate) const fn without_own_window(lparam: LPARAM) -> LPARAM {
    // On 64 bits the flag is no sign.
    LPARAM(lparam.0 & !(ISC_SHOWUICOMPOSITIONWINDOW as usize).cast_signed())
}

/// What a `WM_IME_COMPOSITION` with `lparam` means for `window`: a part that is done and
/// typed now, and what is composed after it.
pub(crate) fn events(window: HWND, lparam: LPARAM) -> Vec<Event> {
    // SAFETY: a window of this thread, whose context is given back below.
    let context = unsafe { ImmGetContext(window) };
    if context.is_invalid() {
        return Vec::new();
    }
    // SAFETY: an open context, and a buffer of the length that the first call told.
    let read = |part: IME_COMPOSITION_STRING| unsafe {
        let length = ImmGetCompositionStringW(context, part, None, 0);
        let mut bytes = vec![0_u8; usize::try_from(length).unwrap_or(0)];
        if !bytes.is_empty() {
            let room = u32::try_from(bytes.len()).unwrap_or(0);
            let place = Some(bytes.as_mut_ptr().cast());
            let length = ImmGetCompositionStringW(context, part, place, room);
            bytes.truncate(usize::try_from(length).unwrap_or(0));
        }
        bytes
    };
    // SAFETY: an open context; the place of the cursor is the answer itself.
    let cursor = unsafe { ImmGetCompositionStringW(context, GCS_CURSORPOS, None, 0) };
    let new = IME_COMPOSITION_STRING(u32::try_from(lparam.0).unwrap_or(0));
    let events = told(new, cursor, read);
    // SAFETY: the context of this window, which is not used any more.
    unsafe {
        let _ = ImmReleaseContext(window, context);
    }
    events
}

/// The same for the parts that are `new`, which `read` gives in bytes.
fn told(
    new: IME_COMPOSITION_STRING,
    cursor: i32,
    read: impl Fn(IME_COMPOSITION_STRING) -> Vec<u8>,
) -> Vec<Event> {
    let mut events = Vec::new();
    if (new & GCS_RESULTSTR).0 != 0 {
        let typed = text_of(&read(GCS_RESULTSTR));
        events.push(Event::Composition(None));
        events.extend((!typed.is_empty()).then_some(Event::Text(typed)));
    }
    let of_composed = GCS_COMPSTR | GCS_COMPATTR | GCS_CURSORPOS;
    // One without any part says that it was given up.
    if (new & of_composed).0 != 0 || new.0 == 0 {
        let text = if new.0 == 0 {
            String::new()
        } else {
            text_of(&read(GCS_COMPSTR))
        };
        let chosen = chosen(&read(GCS_COMPATTR));
        // In Korean the cursor stays before the syllable that is not done yet.
        let stays = new.0 & CS_NOMOVECARET != 0;
        let cursor = usize::try_from(cursor & 0xFFFF).unwrap_or(0);
        let cursor = if stays { 0 } else { cursor };
        let composed = Composition::new(&text, chosen, cursor);
        // Nothing more is news after the first part.
        if composed.is_some() || events.is_empty() {
            events.push(Event::Composition(composed));
        }
    }
    events
}

/// The text in `bytes`, two for each unit.
fn text_of(bytes: &[u8]) -> String {
    let units: Vec<u16> = { bytes.as_chunks::<2>().0.iter() }
        .map(|two| u16::from_ne_bytes(*two))
        .collect();
    String::from_utf16_lossy(&units)
}

/// The units for which the user is choosing another form, out of what `attributes` say of
/// each unit.
fn chosen(attributes: &[u8]) -> Range<usize> {
    let is_chosen = |own: &u8| {
        let own = u32::from(*own);
        own == ATTR_TARGET_CONVERTED || own == ATTR_TARGET_NOTCONVERTED
    };
    let start = attributes.iter().position(is_chosen).unwrap_or(0);
    let length = attributes[start..].iter().take_while(|own| is_chosen(own));
    start..start + length.count()
}

/// Has the input method of `window` type what it composes at once: the cursor goes
/// somewhere else, or the keys to another window.
pub(crate) fn complete(window: HWND) {
    // SAFETY: a window of this thread, whose context is given back.
    unsafe {
        let context = ImmGetContext(window);
        if !context.is_invalid() {
            let _ = ImmNotifyIME(context, NI_COMPOSITIONSTR, CPS_COMPLETE, 0);
            let _ = ImmReleaseContext(window, context);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{chosen, complete, events, told, without_own_window};
    use crate::hidden::HiddenWindow;
    use bracefly_core::composition::Composition;
    use bracefly_core::ui::Event;
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::Input::Ime::{
        COMPOSITIONSTRING, CS_NOMOVECARET, GCS_COMPATTR, GCS_COMPSTR, GCS_CURSORPOS, GCS_RESULTSTR,
        IME_COMPOSITION_STRING, ImmGetContext, ImmLockIMC, ImmLockIMCC, ImmReSizeIMCC,
        ImmReleaseContext, ImmUnlockIMC, ImmUnlockIMCC,
    };

    /// What comes of `new` with `typed` as the part that is done and `composed` as the rest,
    /// whose units have the `attributes`.
    fn after(
        new: IME_COMPOSITION_STRING,
        (typed, composed, attributes): (&str, &str, &[u8]),
        cursor: i32,
    ) -> Vec<Event> {
        let bytes = |text: &str| -> Vec<u8> {
            let units = text.encode_utf16();
            units.flat_map(u16::to_ne_bytes).collect()
        };
        told(new, cursor, |part| match part {
            GCS_RESULTSTR => bytes(typed),
            GCS_COMPSTR => bytes(composed),
            GCS_COMPATTR => attributes.to_vec(),
            _ => panic!("nobody asks for {part:?}"),
        })
    }

    fn text(text: &str) -> Event {
        Event::Text(text.to_owned())
    }

    #[test]
    fn a_message_of_an_input_method_tells_what_is_typed_and_what_is_composed() {
        let all = GCS_COMPSTR | GCS_COMPATTR | GCS_CURSORPOS;
        let composed = |text, chosen, cursor| {
            let own = Composition::new(text, chosen, cursor);
            assert!(own.is_some());
            Event::Composition(own)
        };
        // The letters for the sounds, then the signs, of which two are chosen.
        let given = ("", "\u{306B}\u{307B}", &[0, 0][..]);
        let expected = [composed("\u{306B}\u{307B}", 0..0, 2)];
        assert_eq!(after(all, given, 2), expected);
        let given = ("", "\u{65E5}\u{672C}\u{8A9E}", &[2, 1, 1][..]);
        let expected = [composed("\u{65E5}\u{672C}\u{8A9E}", 1..3, 1)];
        assert_eq!(after(all, given, 0x7_0001), expected);
        // Done, and in Korean the next one begins with the same message.
        let given = ("\u{65E5}", "", &[][..]);
        let expected = [Event::Composition(None), text("\u{65E5}")];
        assert_eq!(after(GCS_RESULTSTR, given, 0), expected);
        assert_eq!(after(GCS_RESULTSTR | all, given, 0), expected);
        let given = ("\u{AC00}", "\u{B098}", &[0][..]);
        let next = composed("\u{B098}", 0..0, 1);
        let expected = [Event::Composition(None), text("\u{AC00}"), next];
        assert_eq!(after(GCS_RESULTSTR | all, given, 1), expected);
        let stays = all | IME_COMPOSITION_STRING(CS_NOMOVECARET);
        let expected = [composed("\u{B098}", 0..0, 0)];
        assert_eq!(after(stays, given, 1), expected);
        // Given up, whatever still stands there, or every letter deleted again.
        let over = [Event::Composition(None)];
        let left = ("", "\u{65E5}", &[0][..]);
        assert_eq!(after(IME_COMPOSITION_STRING(0), left, 0), over);
        let given = ("", "", &[][..]);
        assert_eq!(after(GCS_COMPSTR, given, 0), over);
        // A picture of two units comes whole.
        let given = ("\u{1F600}", "", &[][..]);
        let expected = [Event::Composition(None), text("\u{1F600}")];
        assert_eq!(after(GCS_RESULTSTR, given, 0), expected);
    }

    #[test]
    fn the_part_that_is_chosen_is_one_piece() {
        assert_eq!(chosen(&[]), 0..0);
        assert_eq!(chosen(&[0, 2]), 0..0);
        assert_eq!(chosen(&[2, 1, 3, 2, 1]), 1..3);
        assert_eq!(chosen(&[1]), 0..1);
    }

    /// Writes what `window` composes where an input method does, with the `typed` text of
    /// a part that is done.
    fn write_as_an_input_method(window: HWND, typed: &str, composed: &str, attributes: &[u8]) {
        let units = |text: &str| -> Vec<u16> { text.encode_utf16().collect() };
        let (typed, composed) = (units(typed), units(composed));
        let head = size_of::<COMPOSITIONSTRING>();
        let small = |count: usize| u32::try_from(count).expect("small");
        let of_composed = head + 2 * typed.len();
        let of_attributes = of_composed + 2 * composed.len();
        let form = COMPOSITIONSTRING {
            dwSize: small(of_attributes + attributes.len()),
            dwCompAttrLen: small(attributes.len()),
            dwCompAttrOffset: small(of_attributes),
            dwCompStrLen: small(composed.len()),
            dwCompStrOffset: small(of_composed),
            dwCursorPos: small(composed.len()),
            dwResultStrLen: small(typed.len()),
            dwResultStrOffset: small(head),
            ..COMPOSITIONSTRING::default()
        };
        // SAFETY: the context of a window of this thread, whose memory is made as large as
        // what goes into it.
        unsafe {
            let context = ImmGetContext(window);
            let input = ImmLockIMC(context);
            assert!(!input.is_null());
            let memory = ImmReSizeIMCC((*input).hCompStr, form.dwSize);
            assert!(!memory.is_invalid());
            (*input).hCompStr = memory;
            let start: *mut u8 = ImmLockIMCC(memory).cast();
            start.cast::<COMPOSITIONSTRING>().write_unaligned(form);
            let texts = [(head, &typed), (of_composed, &composed)];
            for (at, text) in texts {
                let from: *const u8 = text.as_ptr().cast();
                start.add(at).copy_from_nonoverlapping(from, 2 * text.len());
            }
            let place = start.add(of_attributes);
            place.copy_from_nonoverlapping(attributes.as_ptr(), attributes.len());
            let _ = ImmUnlockIMCC(memory);
            let _ = ImmUnlockIMC(context);
            let _ = ImmReleaseContext(window, context);
        }
    }

    /// The same as above through the functions of Windows, with the bytes where they stand.
    #[test]
    fn what_an_input_method_wrote_comes_out_of_windows() {
        let window = HiddenWindow::new();
        write_as_an_input_method(
            window.0,
            "\u{65E5}\u{1F600}",
            "\u{672C}\u{8A9E}x",
            &[2, 1, 0],
        );
        let all = GCS_RESULTSTR | GCS_COMPSTR | GCS_COMPATTR | GCS_CURSORPOS;
        let flags = LPARAM(isize::try_from(all.0).expect("small"));
        let composed = Composition::new("\u{672C}\u{8A9E}x", 1..2, 3);
        let expected = [
            Event::Composition(None),
            text("\u{65E5}\u{1F600}"),
            Event::Composition(composed),
        ];
        assert_eq!(events(window.0, flags), expected);
        write_as_an_input_method(window.0, "", "", &[]);
        assert_eq!(events(window.0, flags), [Event::Composition(None)]);
    }

    /// Without an input method there is nothing to read and nothing to end.
    #[test]
    fn a_window_without_a_composition_says_that_there_is_none() {
        let window = HiddenWindow::new();
        let flags = isize::try_from((GCS_COMPSTR | GCS_RESULTSTR).0).expect("small");
        assert_eq!(events(window.0, LPARAM(flags)), [Event::Composition(None)]);
        complete(window.0);
        let all = LPARAM(0xC000_000F);
        assert_eq!(without_own_window(all), LPARAM(0x4000_000F));
    }
}
