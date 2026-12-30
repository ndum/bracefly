//! The two languages of the interface.

use std::borrow::Cow;

/// The language of the interface, as the system gives it, with the spelling of
/// the region.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    /// English.
    #[default]
    English,
    /// German, written with ß.
    German,
    /// German as written in Switzerland and Liechtenstein, with ss in place of
    /// ß.
    SwissGerman,
}

impl Language {
    /// The language for a system whose preferred language has the tag
    /// `language`, such as "de-DE", and whose region is `region`, such as "CH":
    /// German when the language is German, with ss in Switzerland and
    /// Liechtenstein, and English otherwise.
    #[must_use]
    pub fn from_system(language: &str, region: &str) -> Self {
        let primary = language.split(['-', '_']).next().unwrap_or_default();
        if !primary.eq_ignore_ascii_case("de") {
            return Self::English;
        }
        if region.eq_ignore_ascii_case("CH") || region.eq_ignore_ascii_case("LI") {
            Self::SwissGerman
        } else {
            Self::German
        }
    }

    /// Its tag, as programs write it to each other.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::German => "de",
            Self::SwissGerman => "de-CH",
        }
    }

    /// `english` or `german`, whichever this language reads; the Swiss spelling
    /// replaces ß by ss.
    #[must_use]
    pub fn pick<'a>(self, english: &'a str, german: &'a str) -> Cow<'a, str> {
        match self {
            Self::English => Cow::Borrowed(english),
            Self::German => Cow::Borrowed(german),
            Self::SwissGerman if german.contains('ß') => Cow::Owned(german.replace('ß', "ss")),
            Self::SwissGerman => Cow::Borrowed(german),
        }
    }

    /// `number`, written with a point, as this language writes it: German has
    /// a comma before the decimals.
    #[must_use]
    pub fn decimal(self, number: &str) -> String {
        self.pick(number, &number.replace('.', ",")).into_owned()
    }

    /// So many of a hundred: German has a blank before the sign.
    #[must_use]
    pub fn percent(self, percent: impl Into<u32>) -> String {
        let percent = percent.into();
        let (english, german) = (format!("{percent}%"), format!("{percent} %"));
        self.pick(&english, &german).into_owned()
    }

    /// `text` with the three dots of something that goes on: German has a blank before
    /// them.
    #[must_use]
    pub fn going_on(self, text: &str) -> String {
        let (english, german) = (format!("{text}\u{2026}"), format!("{text} \u{2026}"));
        self.pick(&english, &german).into_owned()
    }

    /// `text` between the quotation marks of this language.
    #[must_use]
    pub fn quoted(self, text: &str) -> String {
        match self {
            Self::English => format!("\u{201C}{text}\u{201D}"),
            Self::German => format!("\u{201E}{text}\u{201C}"),
            Self::SwissGerman => format!("\u{AB}{text}\u{BB}"),
        }
    }
}
