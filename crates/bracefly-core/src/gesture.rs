//! A modifier key pressed twice in a row: Control, on macOS Option, the second
//! time held, adds cursors with the arrows, and Shift opens Search Everywhere.
//!
//! As in the IntelliJ Platform, each press and each release must come within
//! 300 ms of the one before, and any other key ends the gesture. One that
//! begins within 100 ms after another key is none, because it belongs to the
//! typing.

use crate::ui::{Command, Event, Key, Modifiers};

/// The longest pause between the parts of the gesture, in milliseconds.
const PAUSE: u32 = 300;
/// How long after another key the gesture cannot begin, in milliseconds.
const TYPING: u32 = 100;

/// How far the gesture got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Pressed,
    Released,
    PressedAgain,
}

/// The gesture of one modifier key. Its times are in milliseconds from any
/// start and may wrap around.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DoublePress {
    /// What came last, and when.
    last: Option<(Step, u32)>,
    /// When another key went down last.
    other: Option<u32>,
}

impl DoublePress {
    /// The key went down at `time`; its repeats while it is held do not
    /// count.
    pub fn press(&mut self, time: u32) {
        let within = |since: u32, limit| time.wrapping_sub(since) <= limit;
        self.last = match self.last {
            Some((Step::Released, at)) if within(at, PAUSE) => Some((Step::PressedAgain, time)),
            _ if self.other.is_some_and(|at| within(at, TYPING)) => None,
            _ => Some((Step::Pressed, time)),
        };
    }

    /// The key went up at `time`. Returns whether it was pressed twice, both
    /// times for a moment.
    pub fn release(&mut self, time: u32) -> bool {
        let last = self
            .last
            .take()
            .filter(|(_, at)| time.wrapping_sub(*at) <= PAUSE)
            .map(|(step, _)| step);
        if last == Some(Step::Pressed) {
            self.last = Some((Step::Released, time));
        }
        last == Some(Step::PressedAgain)
    }

    /// Another key went down at `time`, a modifier included: the gesture
    /// ends.
    pub const fn other_key(&mut self, time: u32) {
        self.last = None;
        self.other = Some(time);
    }

    /// What `key` does while the modifier is pressed twice and held: Up and
    /// Down add cursors, and Left, Right, Home and End move them with
    /// selection; `None` for the other keys and while it is not.
    #[must_use]
    pub const fn event(&self, key: Key) -> Option<Event> {
        if !matches!(self.last, Some((Step::PressedAgain, _))) {
            return None;
        }
        Some(match key {
            Key::Up => Event::Command(Command::AddCursorAbove),
            Key::Down => Event::Command(Command::AddCursorBelow),
            Key::Left | Key::Right | Key::Home | Key::End => Event::Key {
                key,
                modifiers: Modifiers {
                    shift: true,
                    control: false,
                    alt: false,
                },
            },
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::DoublePress;
    use crate::ui::{Command, Event, Key, Modifiers};

    #[test]
    fn a_modifier_pressed_twice_and_held_adds_cursors() {
        let mut gesture = DoublePress::default();
        gesture.press(10_000);
        assert_eq!(gesture.event(Key::Down), None);
        assert!(!gesture.release(10_100));
        assert_eq!(gesture.event(Key::Down), None);
        gesture.press(10_400);
        assert_eq!(
            gesture.event(Key::Down),
            Some(Event::Command(Command::AddCursorBelow))
        );
        // While it stays down the arrows add more cursors.
        assert_eq!(
            gesture.event(Key::Up),
            Some(Event::Command(Command::AddCursorAbove))
        );
        for key in [Key::Left, Key::Right, Key::Home, Key::End] {
            let shift = Modifiers {
                shift: true,
                ..Modifiers::default()
            };
            let modifiers = shift;
            assert_eq!(gesture.event(key), Some(Event::Key { key, modifiers }));
        }
        assert_eq!(gesture.event(Key::PageDown), None);
        // Held for longer it was no double press of the key alone.
        assert!(!gesture.release(11_000));
        assert_eq!(gesture.event(Key::Down), None);
    }

    #[test]
    fn a_modifier_pressed_twice_for_a_moment_counts_at_its_second_release() {
        let mut gesture = DoublePress::default();
        gesture.press(1000);
        assert!(!gesture.release(1300));
        gesture.press(1600);
        assert!(gesture.release(1900));
        // The next one begins anew.
        gesture.press(1950);
        assert!(!gesture.release(2000));
        gesture.press(2050);
        assert!(gesture.release(2100));
        // The time may wrap around, between any two parts.
        for before in [50, 150, 250] {
            let part = |part: u32| (u32::MAX - before).wrapping_add(100 * part);
            let mut gesture = DoublePress::default();
            gesture.press(part(0));
            assert!(!gesture.release(part(1)));
            gesture.press(part(2));
            assert!(gesture.release(part(3)), "{before} before the end");
        }
    }

    #[test]
    fn a_long_pause_or_another_key_ends_the_gesture() {
        // Each part comes too late in turn: the first release, the second
        // press, the second release.
        for times in [
            [1000, 1301, 1400, 1500],
            [1000, 1100, 1401, 1500],
            [1000, 1100, 1200, 1501],
        ] {
            let mut gesture = DoublePress::default();
            gesture.press(times[0]);
            assert!(!gesture.release(times[1]));
            gesture.press(times[2]);
            assert!(!gesture.release(times[3]), "{times:?}");
        }
        // Another key comes in between.
        for at in 0..3 {
            let mut gesture = DoublePress::default();
            let other = |gesture: &mut DoublePress, part, time| {
                if part == at {
                    gesture.other_key(time);
                }
            };
            gesture.press(1000);
            other(&mut gesture, 0, 1050);
            assert!(!gesture.release(1100));
            other(&mut gesture, 1, 1150);
            gesture.press(1200);
            other(&mut gesture, 2, 1250);
            assert_eq!(gesture.event(Key::Up), None);
            assert!(!gesture.release(1300), "after part {at}");
        }
    }

    #[test]
    fn the_gesture_does_not_begin_within_the_typing() {
        for (begins, counts) in [(1100, false), (1101, true)] {
            let mut gesture = DoublePress::default();
            gesture.other_key(1000);
            gesture.press(begins);
            assert!(!gesture.release(begins + 50));
            gesture.press(begins + 100);
            assert_eq!(gesture.release(begins + 150), counts, "at {begins}");
        }
    }
}
