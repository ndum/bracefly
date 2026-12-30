//! The clock of the user, for the times in the local history.

use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTimeEx,
};

/// The seconds from the start of 1601, from which Windows counts, to that of 1970.
const BETWEEN: i64 = 11_644_473_600;
/// The ticks of a second there.
const TICKS: i64 = 10_000_000;

/// How many seconds the clock of the user is ahead of that of Greenwich at the
/// moment `at`, in seconds since 1970, by the rules that hold in that year; zero
/// where Windows does not say.
pub(crate) fn ahead_of_greenwich(at: i64) -> i64 {
    let Some(local) = local(at) else {
        return 0;
    };
    local - at
}

/// The moment `at` as the clock of the user shows it, as if that were the one of
/// Greenwich.
fn local(at: i64) -> Option<i64> {
    let ticks = at.checked_add(BETWEEN)?.checked_mul(TICKS)?;
    let ticks = u64::try_from(ticks).ok()?;
    #[expect(clippy::cast_possible_truncation, reason = "both halves of a number")]
    let time = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut utc, mut own) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    let mut back = FILETIME::default();
    // SAFETY: every pointer is that of a value that lives until the calls are over,
    // and without a time zone the function takes that of the user.
    unsafe {
        FileTimeToSystemTime(&raw const time, &raw mut utc).ok()?;
        SystemTimeToTzSpecificLocalTimeEx(None, &raw const utc, &raw mut own).ok()?;
        SystemTimeToFileTime(&raw const own, &raw mut back).ok()?;
    }
    let ticks = u64::from(back.dwHighDateTime) << 32 | u64::from(back.dwLowDateTime);
    Some(i64::try_from(ticks).ok()? / TICKS - BETWEEN)
}

#[cfg(test)]
mod tests {
    use super::ahead_of_greenwich;

    /// Which zone the computer has is not known here, but every zone is a number
    /// of quarters of an hour away, less than a day.
    #[test]
    fn the_clock_is_whole_quarters_of_an_hour_away() {
        // In January and in July 2026.
        let ahead = [1_767_700_000, 1_783_400_000].map(ahead_of_greenwich);
        for ahead in ahead {
            assert!(ahead % 900 == 0 && ahead.abs() <= 14 * 3600, "{ahead}");
        }
        // Summer time puts the clock forward by an hour, in the south in January.
        assert!([0, 1800, 3600].contains(&(ahead[0] - ahead[1]).abs()));
        // Moments that Windows does not know.
        assert_eq!(ahead_of_greenwich(i64::MIN), 0);
        assert_eq!(ahead_of_greenwich(i64::MAX), 0);
    }
}
