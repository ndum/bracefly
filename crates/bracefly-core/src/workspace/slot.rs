//! A place for what a thread finds out, which the window takes once it is
//! there.

use std::sync::{Arc, Mutex, PoisonError};

use crate::ui::{Event, Platform};

/// The place. What a thread puts into it after nobody wants it any more goes
/// with it.
#[derive(Debug)]
pub(super) struct Slot<T>(Arc<Mutex<Option<T>>>);

impl<T: Send + 'static> Slot<T> {
    /// Has a thread find out `work`, which tells the window with `event` when it
    /// has.
    pub(super) fn of(
        event: Event,
        platform: &mut dyn Platform,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Self {
        let place = Arc::new(Mutex::new(None));
        let filled = Arc::clone(&place);
        platform.run_in_background(Box::new(move || {
            let found = work();
            *filled.lock().unwrap_or_else(PoisonError::into_inner) = Some(found);
            Some(event)
        }));
        Self(place)
    }

    /// One that has `found` from the start.
    pub(super) fn with(found: T) -> Self {
        Self(Arc::new(Mutex::new(Some(found))))
    }

    /// Whether something is there.
    pub(super) fn is_filled(&self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// Takes what is there.
    pub(super) fn take(&self) -> Option<T> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}
