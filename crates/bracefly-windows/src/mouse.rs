//! What the messages of the mouse say: a point, and a turn of the wheel.

use bracefly_core::ui::{Wheel, WheelUnit};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETWHEELSCROLLCHARS, SPI_GETWHEELSCROLLLINES, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    SystemParametersInfoW,
};

/// The point of a mouse message, in physical pixels of the client area;
/// negative left of or above it while the mouse is captured.
pub(crate) fn point(lparam: LPARAM) -> (i32, i32) {
    let words = lparam.0.cast_unsigned();
    (i32::from(word(words)), i32::from(word(words >> 16)))
}

/// The low word of `value`, which has a sign.
#[expect(clippy::cast_possible_truncation, reason = "the rest is not of it")]
const fn word(value: usize) -> i16 {
    (value as u16).cast_signed()
}

/// The turn of the wheel in the message with `wparam`, a touchpad's parts of a
/// notch included, each notch worth `lines` lines. A wheel turned away from the
/// hand scrolls up, and with Shift held to the left, for wheels that do not
/// tilt; `sideways` is the message of one that does.
pub(crate) fn wheel(wparam: WPARAM, sideways: bool, lines: u32) -> Wheel {
    /// The bit of Shift among the keys that the message names (`MK_SHIFT`).
    const SHIFT: usize = 0x0004;
    /// A page for each notch, among the settings (`WHEEL_PAGESCROLL`).
    const PAGE: u32 = u32::MAX;
    let notches = f32::from(word(wparam.0 >> 16)) / 120.0;
    let (down, right) = if sideways {
        (0.0, notches)
    } else if wparam.0 & SHIFT == 0 {
        (-notches, 0.0)
    } else {
        (0.0, -notches)
    };
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let lines = if lines == PAGE {
        f32::INFINITY
    } else {
        lines as f32
    };
    let unit = WheelUnit::Notches(lines);
    Wheel { down, right, unit }
}

/// The lines that a notch of the wheel scrolls by the system's setting; for
/// a wheel tilted `sideways` the setting names characters, which count as
/// lines, so that fingers move the text as far sideways as down.
pub(crate) fn lines_of_a_notch(sideways: bool) -> u32 {
    let setting = if sideways {
        SPI_GETWHEELSCROLLCHARS
    } else {
        SPI_GETWHEELSCROLLLINES
    };
    // What the system starts with, for the case that it does not answer.
    let mut lines = 3_u32;
    // SAFETY: both settings are written as one number of 32 bits.
    let _ = unsafe {
        SystemParametersInfoW(
            setting,
            0,
            Some((&raw mut lines).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    lines
}

#[cfg(test)]
mod tests {
    use super::wheel;
    use bracefly_core::ui::{Wheel, WheelUnit};
    use windows::Win32::Foundation::WPARAM;

    #[test]
    fn the_wheel_turns_by_notches_and_their_parts() {
        // The high word of the message holds the turn, the low one the keys;
        // Control and a button change nothing.
        let turn =
            |delta: i16, keys: usize| WPARAM(usize::from(delta.cast_unsigned()) << 16 | keys);
        let to = |down: f32, right: f32, lines: f32| {
            let unit = WheelUnit::Notches(lines);
            Wheel { down, right, unit }
        };
        for (delta, keys, sideways, lines, expected) in [
            (-120, 0, false, 3, to(1.0, 0.0, 3.0)),
            (240, 0x0009, false, 5, to(-2.0, 0.0, 5.0)),
            (-30, 0, false, 3, to(0.25, 0.0, 3.0)),
            // With Shift, and with a wheel that tilts.
            (-120, 0x0004, false, 3, to(0.0, 1.0, 3.0)),
            (60, 0x0004, false, 3, to(0.0, -0.5, 3.0)),
            (120, 0, true, 3, to(0.0, 1.0, 3.0)),
            (-60, 0x0004, true, 3, to(0.0, -0.5, 3.0)),
            // A page for each notch, and a wheel that is switched off.
            (-120, 0, false, u32::MAX, to(1.0, 0.0, f32::INFINITY)),
            (-120, 0, false, 0, to(1.0, 0.0, 0.0)),
        ] {
            assert_eq!(
                wheel(turn(delta, keys), sideways, lines),
                expected,
                "{delta}"
            );
        }
    }
}
