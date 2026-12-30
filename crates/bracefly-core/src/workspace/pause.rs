//! How long automatic saving waits: until nothing was typed for the pause of
//! the settings, by default a second. Every save writes the whole file, so a
//! very large one waits longer, a second for each further 20 MB; so that this
//! comes to an end, it is saved a minute after its first change at the latest,
//! also while the user goes on typing.

use std::time::{Duration, Instant};

/// Up to how many bytes a text waits for the pause of the settings alone, and
/// for how many more of them, begun or whole, it waits a second longer.
const LARGE: usize = 20_000_000;

/// How long after its first change a larger text is saved at the latest; no
/// pause of the settings is longer than that.
const LATEST: Duration = Duration::from_secs(60);

/// Since when a text has changes that no write has taken up yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Unsaved {
    /// The first of them.
    first: Instant,
    /// The last one.
    last: Instant,
    /// Whether they are saved without a pause.
    is_due: bool,
}

impl Unsaved {
    /// A change at `now`, after those of `before` that still wait.
    pub(super) fn again(before: Option<Self>, now: Instant) -> Self {
        Self {
            first: before.map_or(now, |before| before.first),
            last: now,
            is_due: false,
        }
    }

    /// The changes of `before`, which are to be saved at once, as from `now`.
    pub(super) fn at_once(before: Option<Self>, now: Instant) -> Self {
        Self {
            is_due: true,
            ..Self::again(before, now)
        }
    }

    /// When a text of `length` bytes is to be saved, with the `pause` of the
    /// settings.
    pub(super) fn due(self, length: usize, pause: Duration) -> Instant {
        if self.is_due {
            return self.last;
        }
        let further = length.saturating_sub(LARGE).div_ceil(LARGE);
        if further == 0 {
            return self.last + pause;
        }
        let longer = Duration::from_secs(u64::try_from(further).unwrap_or(u64::MAX));
        (self.last + pause.saturating_add(longer).min(LATEST)).min(self.first + LATEST)
    }
}

#[cfg(test)]
mod tests {
    use super::{LARGE, Unsaved};
    use std::time::{Duration, Instant};

    #[test]
    fn a_very_large_text_waits_longer_but_not_for_good() {
        let start = Instant::now();
        let after = |seconds: f64| start + Duration::from_secs_f64(seconds);
        let pause = Duration::from_secs(1);
        // A change at the start and another one ten seconds later.
        let once = Unsaved::again(None, start);
        let twice = Unsaved::again(Some(once), after(10.0));
        for (length, wait) in [
            (0, 1.0),
            (LARGE, 1.0),
            (LARGE + 1, 2.0),
            (2 * LARGE, 2.0),
            (2 * LARGE + 1, 3.0),
            (5 * LARGE, 5.0),
            (50 * LARGE, 50.0),
        ] {
            assert_eq!(once.due(length, pause), after(wait), "{length}");
            let latest = if length > LARGE { 60.0 } else { f64::MAX };
            let wait = (10.0 + wait).min(latest);
            assert_eq!(twice.due(length, pause), after(wait), "{length}");
        }
        assert_eq!(once.due(usize::MAX, pause), after(60.0));
        // While the user goes on typing, only the small text waits on.
        let typing = (1..600).fold(once, |unsaved, tenth| {
            Unsaved::again(Some(unsaved), after(f64::from(tenth) / 10.0))
        });
        assert_eq!(typing.due(LARGE, pause), after(60.9));
        assert_eq!(typing.due(2 * LARGE, pause), after(60.0));
        // The pause of the settings counts for all of them.
        let pause = Duration::from_millis(1500);
        assert_eq!(once.due(LARGE, pause), after(1.5));
        assert_eq!(once.due(3 * LARGE, pause), after(3.5));
        let pause = Duration::from_secs(60);
        assert_eq!(once.due(LARGE, pause), after(60.0));
        assert_eq!(once.due(3 * LARGE, pause), after(60.0));
    }

    #[test]
    fn what_is_to_be_saved_at_once_waits_for_no_pause() {
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        let pause = Duration::from_secs(1);
        let typed = Unsaved::again(None, start);
        let left = Unsaved::at_once(Some(typed), after(3));
        for length in [0, 50 * LARGE] {
            assert_eq!(left.due(length, pause), after(3));
        }
        // What is typed after that waits again, and its minute goes on.
        let back = Unsaved::again(Some(left), after(30));
        assert_eq!(back.due(LARGE, pause), after(31));
        assert_eq!(back.due(50 * LARGE, pause), after(60));
        let left = Unsaved::at_once(None, after(3));
        assert_eq!(left.due(50 * LARGE, pause), after(3));
    }
}
