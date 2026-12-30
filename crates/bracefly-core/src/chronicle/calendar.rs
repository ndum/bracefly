//! Days and times as people read them, for the times in the local history and for what
//! servers tell. The system says only how far the time of the user is from that of
//! Greenwich at a moment; the rest is reckoning.

use crate::ui::Language;

/// The seconds of a day.
pub(crate) const DAY: i64 = 24 * 60 * 60;

/// A moment as the clock and the calendar of the user show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Moment {
    /// The days since the first of January 1970.
    pub(crate) days: i64,
    pub(crate) hour: u8,
    pub(crate) minute: u8,
}

/// A day of the calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Date {
    year: i64,
    /// From one, both.
    month: usize,
    day: usize,
}

const WEEKDAYS: [(&str, &str); 7] = [
    ("Monday", "Montag"),
    ("Tuesday", "Dienstag"),
    ("Wednesday", "Mittwoch"),
    ("Thursday", "Donnerstag"),
    ("Friday", "Freitag"),
    ("Saturday", "Samstag"),
    ("Sunday", "Sonntag"),
];

const MONTHS: [(&str, &str); 12] = [
    ("January", "Januar"),
    ("February", "Februar"),
    ("March", "März"),
    ("April", "April"),
    ("May", "Mai"),
    ("June", "Juni"),
    ("July", "Juli"),
    ("August", "August"),
    ("September", "September"),
    ("October", "Oktober"),
    ("November", "November"),
    ("December", "Dezember"),
];

impl Date {
    /// The day that lies `days` after the first of January 1970, by the
    /// reckoning of Howard Hinnant (chrono-Compatible Low-Level Date Algorithms,
    /// `civil_from_days`): years begin with March, so that the day more of a
    /// leap year is the last one, and 400 of them have the same number of days
    /// everywhere.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a day and a month"
    )]
    const fn after(days: i64) -> Self {
        let days = days + 719_468;
        let era = days.div_euclid(146_097);
        let of_era = days.rem_euclid(146_097);
        let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * year + year / 4 - year / 100);
        let month = (5 * of_year + 2) / 153;
        let day = of_year - (153 * month + 2) / 5 + 1;
        let month = if month < 10 { month + 3 } else { month - 9 };
        Self {
            year: year + era * 400 + (month <= 2) as i64,
            month: month as usize,
            day: day as usize,
        }
    }
}

/// The days from the first of January 1970 to the day `day` of `month` in `year`, by the
/// same reckoning (`days_from_civil`).
const fn days_to(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let of_era = year.rem_euclid(400);
    let month = (month + 9) % 12;
    let of_year = (153 * month + 2) / 5 + day - 1;
    let days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    year.div_euclid(400) * 146_097 + days - 719_468
}

/// The seconds from the start of 1970 to the moment `text`, which is written as servers
/// do: `2026-12-29T14:03:22Z`, also with parts of a second, and with the time ahead of
/// Greenwich in the place of the `Z`. `None` for something else.
pub(crate) fn seconds_in(text: &str) -> Option<i64> {
    let (day, time) = text.split_once('T')?;
    /// The numbers in `text`, each with as many digits as `lengths` says.
    fn numbers<const N: usize>(text: &str, between: char, lengths: [usize; N]) -> Option<[i64; N]> {
        let mut parts = text.split(between);
        let mut numbers = [0; N];
        for (number, length) in numbers.iter_mut().zip(lengths) {
            let part = parts.next()?;
            let is_whole = part.len() == length && part.bytes().all(|byte| byte.is_ascii_digit());
            *number = part.parse().ok().filter(|_| is_whole)?;
        }
        parts.next().is_none().then_some(numbers)
    }
    let [year, month, day] = numbers(day, '-', [4, 2, 2])?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let end = time.find(['Z', '+', '-'])?;
    let (clock, ahead) = time.split_at(end);
    let clock = clock.split_once('.').map_or(clock, |(whole, _)| whole);
    let [hour, minute, second] = numbers(clock, ':', [2, 2, 2])?;
    let ahead = if ahead == "Z" {
        0
    } else {
        let [hours, minutes] = numbers(&ahead[1..], ':', [2, 2])?;
        let ahead = hours * 3600 + minutes * 60;
        if time.as_bytes()[end] == b'-' {
            -ahead
        } else {
            ahead
        }
    };
    let of_day = hour * 3600 + minute * 60 + second;
    Some(days_to(year, month, day) * DAY + of_day - ahead)
}

/// The day `text`, which is written as in `2026-12-27`, as people write it; `None`
/// for something else.
pub(crate) fn written(text: &str, language: Language) -> Option<String> {
    let mut parts = text.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    let month: usize = month.parse().ok()?;
    let (english, german) = MONTHS.get(month.checked_sub(1)?)?;
    let day: usize = day.parse().ok()?;
    Some(if language == Language::English {
        format!("{english} {day}, {year}")
    } else {
        format!("{day}. {german} {year}")
    })
}

impl Moment {
    /// The moment `seconds` after the start of 1970 in Greenwich, where the
    /// clock of the user is `ahead` seconds before that.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "an hour and a minute"
    )]
    pub(crate) const fn of(seconds: i64, ahead: i64) -> Self {
        let local = seconds + ahead;
        let of_day = local.rem_euclid(DAY);
        Self {
            days: local.div_euclid(DAY),
            hour: (of_day / 3600) as u8,
            minute: (of_day / 60 % 60) as u8,
        }
    }

    /// Its time, as in "14.32" in Switzerland and "14:32" elsewhere.
    pub(crate) fn time(self, language: Language) -> String {
        let between = match language {
            Language::SwissGerman => '.',
            Language::English | Language::German => ':',
        };
        format!("{}{between}{:02}", self.hour, self.minute)
    }

    /// How long ago it was, as in "5 min ago", "2 hrs ago", "yesterday", "Monday" and
    /// "December 24", with the year when that is another one: `seconds` lie between it
    /// and `now`.
    pub(crate) fn ago(self, now: Self, seconds: i64, language: Language) -> String {
        let pick = |english: &str, german: &str| language.pick(english, german).into_owned();
        let (minutes, hours) = (seconds / 60, seconds / 3_600);
        match now.days - self.days {
            // The clock of another computer can be ahead.
            ..=0 if minutes < 1 => return pick("just now", "gerade eben"),
            0 if hours < 1 => {
                return pick(
                    &format!("{minutes} min ago"),
                    &format!("vor {minutes} Min."),
                );
            }
            0 if hours == 1 => return pick("1 hr ago", "vor 1 Std."),
            0 => return pick(&format!("{hours} hrs ago"), &format!("vor {hours} Std.")),
            1 => return pick("yesterday", "gestern"),
            _ => {}
        }
        let date = Date::after(self.days);
        let name = |(english, german): (&str, &str)| pick(english, german);
        if (2..7).contains(&(now.days - self.days)) {
            return name(WEEKDAYS[self.weekday()]);
        }
        let (month, day) = (name(MONTHS[date.month - 1]), date.day);
        let is_other_year = date.year != Date::after(now.days).year;
        match (language, is_other_year) {
            (Language::English, false) => format!("{month} {day}"),
            (Language::English, true) => format!("{month} {day}, {}", date.year),
            (_, false) => format!("{day}. {month}"),
            (_, true) => format!("{day}. {month} {}", date.year),
        }
    }

    /// Its place in the week, from Monday on. The first of January 1970 was a Thursday.
    fn weekday(self) -> usize {
        usize::try_from((self.days + 3).rem_euclid(7)).unwrap_or(0)
    }

    /// Its day beside `now`: "Today", "Yesterday" or as in "Thursday, December
    /// 24", with the year when that is another one.
    pub(crate) fn day(self, now: Self, language: Language) -> String {
        let name = |(english, german): (&str, &str)| language.pick(english, german).into_owned();
        match now.days - self.days {
            0 => return name(("Today", "Heute")),
            1 => return name(("Yesterday", "Gestern")),
            _ => {}
        }
        let date = Date::after(self.days);
        let (weekday, month) = (name(WEEKDAYS[self.weekday()]), name(MONTHS[date.month - 1]));
        let day = date.day;
        let text = if language == Language::English {
            format!("{weekday}, {month} {day}")
        } else {
            format!("{weekday}, {day}. {month}")
        };
        if date.year == Date::after(now.days).year {
            return text;
        }
        let between = if language == Language::English {
            ", "
        } else {
            " "
        };
        format!("{text}{between}{}", date.year)
    }
}

#[cfg(test)]
mod tests {
    use super::{DAY, Date, Moment, days_to, seconds_in};
    use crate::ui::Language;

    #[test]
    fn the_moments_of_servers_are_read() {
        for (text, seconds) in [
            ("1970-01-01T00:00:00Z", Some(0)),
            ("1970-01-02T01:02:03Z", Some(DAY + 3723)),
            ("2026-12-29T15:26:07.302Z", Some(1_798_557_967)),
            ("2026-12-29T16:26:07+01:00", Some(1_798_557_967)),
            ("2026-12-29T09:56:07.5-05:30", Some(1_798_557_967)),
            ("1969-12-31T23:59:59Z", Some(-1)),
            ("", None),
            ("2026-12-29", None),
            ("2026-12-29T15:26:07", None),
            ("2026-13-29T15:26:07Z", None),
            ("2026-12-00T15:26:07Z", None),
            ("2026-12-29T15:26Z", None),
            ("2026-12-29T1:26:07Z", None),
            ("+026-12-29T15:26:07Z", None),
            ("2026-12-29T15:26:07+1", None),
            ("2026-12-29T15:26:07+é:00", None),
            ("99999999999999999999-01-01T00:00:00Z", None),
        ] {
            assert_eq!(seconds_in(text), seconds, "{text}");
        }
        // Both ways of reckoning agree on every day of eight hundred years.
        for days in -146_097..146_097 {
            let Date { year, month, day } = Date::after(days);
            let numbers = [month, day].map(|number| i64::try_from(number).expect("a small one"));
            assert_eq!(days_to(year, numbers[0], numbers[1]), days);
        }
    }

    #[test]
    fn a_written_day_reads_as_people_write_it() {
        let day = |text: &str, language| super::written(text, language);
        let first = day("2027-03-01", Language::SwissGerman);
        assert_eq!(first.as_deref(), Some("1. März 2027"));
        let first = day("2027-03-01", Language::English);
        assert_eq!(first.as_deref(), Some("March 1, 2027"));
        for text in [
            "",
            "2027",
            "2027-00-01",
            "2027-13-01",
            "2027-x-01",
            "2027-03-x",
        ] {
            assert_eq!(day(text, Language::English), None, "{text}");
        }
    }

    #[test]
    fn how_long_ago_something_was_goes_from_minutes_to_years() {
        // Monday, the 28th of December 2026, at noon.
        let now = 1_798_459_200;
        let ago = |seconds: i64, language| {
            let then = Moment::of(now - seconds, 0);
            then.ago(Moment::of(now, 0), seconds, language)
        };
        for (seconds, english, german) in [
            (-500, "just now", "gerade eben"),
            (30, "just now", "gerade eben"),
            (300, "5 min ago", "vor 5 Min."),
            (3_700, "1 hr ago", "vor 1 Std."),
            (2 * 3_600, "2 hrs ago", "vor 2 Std."),
            (13 * 3_600, "yesterday", "gestern"),
            (2 * DAY, "Saturday", "Samstag"),
            (6 * DAY, "Tuesday", "Dienstag"),
            (7 * DAY, "December 21", "21. Dezember"),
            (400 * DAY, "November 23, 2025", "23. November 2025"),
        ] {
            assert_eq!(ago(seconds, Language::English), english);
            assert_eq!(ago(seconds, Language::SwissGerman), german);
        }
    }

    #[test]
    fn the_calendar_has_its_leap_years() {
        for (days, year, month, day) in [
            (0, 1970, 1, 1),
            (58, 1970, 2, 28),
            (59, 1970, 3, 1),
            (-1, 1969, 12, 31),
            // 2000 has the 29th of February, and 2100 has none.
            (11_016, 2000, 2, 29),
            (11_017, 2000, 3, 1),
            (47_540, 2100, 2, 28),
            (47_541, 2100, 3, 1),
            (20_814, 2026, 12, 27),
        ] {
            assert_eq!(Date::after(days), Date { year, month, day }, "{days}");
        }
        // Every day follows the one before it.
        let mut before = Date::after(-1000);
        for days in -999..60_000 {
            let date = Date::after(days);
            let is_next = date.day == before.day + 1 && date.month == before.month;
            let is_first = date.day == 1 && before.day >= 28;
            assert!(is_next || is_first, "{before:?} {date:?}");
            before = date;
        }
    }

    #[test]
    fn a_moment_is_told_as_the_user_reads_it() {
        // Sunday, 2026-12-27, 14:32 in Zurich, an hour before Greenwich.
        let now = 1_798_378_320;
        let here = |seconds: i64| Moment::of(seconds, 3600);
        assert_eq!((here(now).hour, here(now).minute), (14, 32));
        let told = |seconds: i64, language| {
            let moment = here(seconds);
            format!(
                "{} {}",
                moment.day(here(now), language),
                moment.time(language)
            )
        };
        for (seconds, english, german, swiss) in [
            (now, "Today 14:32", "Heute 14:32", "Heute 14.32"),
            (now - 14 * 3600, "Today 0:32", "Heute 0:32", "Heute 0.32"),
            (
                now - 15 * 3600,
                "Yesterday 23:32",
                "Gestern 23:32",
                "Gestern 23.32",
            ),
            (
                now - 3 * DAY,
                "Thursday, December 24 14:32",
                "Donnerstag, 24. Dezember 14:32",
                "Donnerstag, 24. Dezember 14.32",
            ),
            (
                now - 400 * DAY,
                "Saturday, November 22, 2025 14:32",
                "Samstag, 22. November 2025 14:32",
                "Samstag, 22. November 2025 14.32",
            ),
        ] {
            let all = [Language::English, Language::German, Language::SwissGerman];
            assert_eq!(
                all.map(|language| told(seconds, language)),
                [english, german, swiss]
            );
        }
        // Behind Greenwich and before 1970.
        assert_eq!(
            Moment::of(-1, -3600),
            Moment {
                days: -1,
                hour: 22,
                minute: 59
            }
        );
    }
}
