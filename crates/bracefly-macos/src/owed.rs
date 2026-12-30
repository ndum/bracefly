//! Frames that a view was asked for and could not draw, free of system calls,
//! so that the tests run on every system.
//!
//! The editor draws after a change only, so a frame that does not come leaves
//! the window as it was until the next change. The view notes that it owes
//! one, and draws it as soon as it can. Waiting for a drawable that does not
//! come holds the editor for up to a second, so one that the layer refused is
//! asked for again only after a pause, or when the window comes back.

/// What a view owes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Owed {
    #[default]
    Nothing,
    /// A frame: an app was busy, or nobody saw the window.
    Frame,
    /// A frame for which the layer had no drawable.
    Drawable,
}

/// What is known of a window whose view is asked for a frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Window {
    /// Whether it showed a frame before.
    pub(crate) has_shown: bool,
    /// Whether it has the keys.
    pub(crate) has_keys: bool,
    /// Whether macOS shows any of it: other windows can cover it, it can be in
    /// the Dock, and the screen can be locked.
    pub(crate) is_seen: bool,
}

impl Owed {
    /// The view is asked for a frame, which it owes until it is drawn.
    pub(crate) fn asked(self) -> Self {
        self.max(Self::Frame)
    }

    /// The time has come to try again.
    pub(crate) fn again(self) -> Self {
        self.min(Self::Frame)
    }

    /// Whether the frame waits: for the time to try again after there was no
    /// drawable, and else until macOS shows `window`, because the layer of one
    /// that nobody sees gets its drawables back late. macOS can be late to
    /// tell that a window shows, too, so neither its first frame waits for that
    /// nor any of the one with the keys.
    pub(crate) fn waits(self, window: Window) -> bool {
        self == Self::Drawable || !window.is_seen && window.has_shown && !window.has_keys
    }
}

#[cfg(test)]
mod tests {
    use super::{Owed, Window};

    #[test]
    fn a_view_owes_what_it_was_asked_for_until_it_is_drawn() {
        assert_eq!(Owed::default().asked(), Owed::Frame);
        assert_eq!(Owed::Frame.asked(), Owed::Frame);
        // That there was no drawable is not forgotten before it is time.
        assert_eq!(Owed::Drawable.asked(), Owed::Drawable);
        assert_eq!(Owed::Drawable.again(), Owed::Frame);
        assert_eq!(Owed::Frame.again(), Owed::Frame);
        assert_eq!(Owed::Nothing.again(), Owed::Nothing);
    }

    #[test]
    fn a_frame_waits_for_a_window_that_nobody_sees() {
        let all = [false, true];
        for owed in [Owed::Nothing, Owed::Frame] {
            for (has_shown, has_keys, is_seen) in all
                .into_iter()
                .flat_map(|one| all.map(|two| (one, two)))
                .flat_map(|(one, two)| all.map(|three| (one, two, three)))
            {
                let window = Window {
                    has_shown,
                    has_keys,
                    is_seen,
                };
                // One in the back that showed before, and no other.
                let waits = (has_shown, has_keys, is_seen) == (true, false, false);
                assert_eq!(owed.waits(window), waits, "{window:?}");
            }
        }
    }

    #[test]
    fn after_there_was_no_drawable_every_frame_waits_for_its_time() {
        let window = Window {
            has_shown: true,
            has_keys: true,
            is_seen: true,
        };
        let owed = Owed::Drawable;
        assert!(owed.asked().waits(window));
        assert!(!owed.again().waits(window));
    }
}
