//! What there is to say of the program and of the computer: for the section About
//! of the settings, and as a text for the report of an error, which has nothing in
//! it that tells who the user is.

use std::time::Duration;

use crate::chronicle::calendar;
use crate::ui::{Facts, Language};

/// How the program was built. A build outside of its repository does not know all of
/// it, and what it does not know is empty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Build {
    /// The short name of the commit.
    pub commit: &'static str,
    /// The day, as in `2026-12-27`.
    pub day: &'static str,
    /// The version of Rust.
    pub compiler: &'static str,
    /// Where the description of the newest release lies and the public half of the key that
    /// it is signed with, in Base64 ([`crate::updates`]); empty in a build of one's own.
    pub updates: &'static str,
    /// The key.
    pub key: &'static str,
}

/// All of it, as it was when somebody asked last.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Known {
    pub(crate) build: Build,
    pub(crate) facts: Facts,
    /// The system and its version.
    pub(crate) system: String,
    /// The bytes of the program's own file.
    pub(crate) size: Option<u64>,
    /// The windows and the tabs in all of them.
    pub(crate) windows: usize,
    pub(crate) tabs: usize,
    /// How much larger than at 100 % everything shows.
    pub(crate) scale: f32,
}

/// The processor that the program is made for, and how many threads it runs at
/// once.
pub(crate) fn processor(language: Language) -> String {
    let kind = match std::env::consts::ARCH {
        "x86_64" => "x86-64",
        "aarch64" => "ARM64",
        other => other,
    };
    let count = std::thread::available_parallelism();
    count.map_or(kind.to_owned(), |count| {
        format!("{kind}, {count} {}", language.pick("threads", "Threads"))
    })
}

/// `bytes` with a unit that leaves few digits, by steps of 1024 as both systems
/// have it in their lists of programs.
pub(crate) fn amount(bytes: u64, language: Language) -> String {
    const STEP: f64 = 1024.0;
    #[expect(clippy::cast_precision_loss, reason = "a few digits of it show")]
    let mut amount = bytes as f64;
    let smallest = language.pick("bytes", "Bytes");
    let mut unit = &*smallest;
    for larger in ["KB", "MB", "GB"] {
        if amount < STEP {
            break;
        }
        (amount, unit) = (amount / STEP, larger);
    }
    let text = if amount < 10.0 && unit != smallest {
        format!("{amount:.1}")
    } else {
        format!("{amount:.0}")
    };
    format!("{} {unit}", language.decimal(&text))
}

/// How long the program has run.
pub(crate) fn span(time: Duration, language: Language) -> String {
    let minutes = time.as_secs() / 60;
    let (days, hours, minutes) = (minutes / (24 * 60), minutes / 60 % 24, minutes % 60);
    match (days, hours, minutes) {
        (0, 0, 0) => language
            .pick("less than a minute", "weniger als eine Minute")
            .into_owned(),
        (0, 0, _) => format!("{minutes} min"),
        (0, ..) => format!("{hours} h {minutes} min"),
        (1, ..) => format!("1 {} {hours} h", language.pick("day", "Tag")),
        _ => format!("{days} {} {hours} h", language.pick("days", "Tage")),
    }
}

impl Known {
    /// The version with the commit that it was built from.
    pub(crate) fn version(&self) -> String {
        let version = crate::VERSION;
        match self.build.commit {
            "" => version.to_owned(),
            commit => format!("{version} ({commit})"),
        }
    }

    /// The day of the build.
    pub(crate) fn day(&self, language: Language) -> String {
        calendar::written(self.build.day, language).unwrap_or_default()
    }

    /// The screen that the window is on.
    pub(crate) fn screen(&self, language: Language) -> String {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a few hundred at most, and never below nothing"
        )]
        let scale = language.percent((self.scale * 100.0).round() as u32);
        self.facts.screen.map_or(scale.clone(), |(width, height)| {
            format!("{width} \u{D7} {height}, {scale}")
        })
    }

    /// How long the first frame took.
    pub(crate) fn first_frame(&self) -> String {
        let time = self.facts.first_frame;
        time.map(|time| format!("{} ms", time.as_millis()))
            .unwrap_or_default()
    }

    /// The text for a report: in English, which everybody who can mend something
    /// reads, and without names and paths of the user.
    pub(crate) fn report(&self, interface: Language) -> String {
        let english = Language::English;
        let Build { day, compiler, .. } = self.build;
        let mut lines = vec![format!("Bracefly {}", self.version())];
        let mut add = |name: &str, text: String| {
            if !text.is_empty() {
                lines.push(format!("{name}: {text}"));
            }
        };
        let built = [("", day), ("Rust ", compiler)];
        let built = built.into_iter().filter(|(_, text)| !text.is_empty());
        let built: Vec<String> = built.map(|(name, text)| format!("{name}{text}")).collect();
        add("Built", built.join(", "));
        add("System", self.system.clone());
        add("Processor", processor(english));
        add("Graphics", self.facts.graphics.clone());
        add("Screen", self.screen(english).replace('\u{D7}', "x"));
        add("Interface", interface.tag().to_owned());
        add("First frame", self.first_frame());
        let memory = self.facts.memory;
        add(
            "Memory",
            memory.map_or(String::new(), |bytes| amount(bytes, english)),
        );
        let counted = |count: usize, what: &str| {
            let more = if count == 1 { "" } else { "s" };
            format!("{count} {what}{more}")
        };
        let windows = counted(self.windows, "window");
        add("Open", format!("{windows}, {}", counted(self.tabs, "tab")));
        let running = self.facts.running;
        add(
            "Running",
            running.map_or(String::new(), |time| span(time, english)),
        );
        lines.push(String::new());
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::{Build, Known, amount, span};
    use crate::ui::{Facts, Language};
    use std::time::Duration;

    fn known() -> Known {
        Known {
            build: Build {
                commit: "fecc488",
                day: "2026-12-27",
                compiler: "1.101.0",
                ..Build::default()
            },
            facts: Facts {
                graphics: "Direct3D 11, a card".to_owned(),
                screen: Some((2560, 1440)),
                memory: Some(6 << 20),
                first_frame: Some(Duration::from_micros(34_400)),
                running: Some(Duration::from_secs(8040)),
            },
            system: "Windows 11 (10.0.26300)".to_owned(),
            size: Some(5_789_184),
            windows: 1,
            tabs: 4,
            scale: 1.25,
        }
    }

    #[test]
    fn an_amount_has_a_unit_that_leaves_few_digits() {
        for (bytes, english, german) in [
            (0, "0 bytes", "0 Bytes"),
            (900, "900 bytes", "900 Bytes"),
            (1536, "1.5 KB", "1,5 KB"),
            (640 * 1024, "640 KB", "640 KB"),
            (5_789_184, "5.5 MB", "5,5 MB"),
            (61 * 1024 * 1024, "61 MB", "61 MB"),
            (3 << 40, "3072 GB", "3072 GB"),
        ] {
            assert_eq!(amount(bytes, Language::English), english);
            assert_eq!(amount(bytes, Language::SwissGerman), german);
        }
    }

    #[test]
    fn a_span_has_its_two_largest_units() {
        let at = |seconds: u64, language| span(Duration::from_secs(seconds), language);
        for (seconds, english, german) in [
            (59, "less than a minute", "weniger als eine Minute"),
            (60, "1 min", "1 min"),
            (8040, "2 h 14 min", "2 h 14 min"),
            (90_000, "1 day 1 h", "1 Tag 1 h"),
            (180_000, "2 days 2 h", "2 Tage 2 h"),
        ] {
            assert_eq!(at(seconds, Language::English), english);
            assert_eq!(at(seconds, Language::German), german);
        }
    }

    #[test]
    fn a_report_says_what_helps_and_not_who_sends_it() {
        let report = known().report(Language::SwissGerman);
        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(lines[0], format!("Bracefly {} (fecc488)", crate::VERSION));
        assert_eq!(lines[1], "Built: 2026-12-27, Rust 1.101.0");
        assert_eq!(lines[2], "System: Windows 11 (10.0.26300)");
        assert!(lines[3].starts_with("Processor: "));
        assert_eq!(
            lines[4..],
            [
                "Graphics: Direct3D 11, a card",
                "Screen: 2560 x 1440, 125%",
                "Interface: de-CH",
                "First frame: 34 ms",
                "Memory: 6.0 MB",
                "Open: 1 window, 4 tabs",
                "Running: 2 h 14 min",
            ]
        );
        assert!(report.ends_with('\n'));
        // What nobody knows has no line.
        let little = Known {
            scale: 1.0,
            ..Known::default()
        };
        let report = little.report(Language::English);
        for name in [
            "Built",
            "System",
            "Graphics",
            "First frame",
            "Memory usage",
            "Running",
        ] {
            assert!(!report.contains(name), "{report}");
        }
        assert!(report.contains("\nScreen: 100%\n"), "{report}");
    }

    #[test]
    fn the_day_of_the_build_is_written_as_people_do() {
        assert_eq!(known().day(Language::English), "December 27, 2026");
        assert_eq!(known().day(Language::German), "27. Dezember 2026");
        assert_eq!(Known::default().day(Language::German), "");
    }
}
