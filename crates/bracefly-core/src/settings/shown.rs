//! What the page of the settings shows of each of them, and how it changes one.
//! The table of the settings has all that it takes, so a new setting needs a row
//! there and nothing here.

use std::borrow::Cow;

use super::table::{FONT_SIZES, FONT_STEP, Kind, Words};
use super::{Group, Setting, Settings, number_value};
use crate::theme::schemes::SCHEMES;
use crate::toml::Value;
use crate::ui::{Command, Language};

/// What the page does with a setting.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Edit {
    /// Puts the default back.
    Reset,
    /// Takes the next higher multiple of the step of a number, or the word
    /// after the chosen one, as far as there is one.
    Up,
    /// The same the other way.
    Down,
    /// Takes the word after the chosen one, round all of them.
    Next,
    /// Takes the word with this number.
    Word(usize),
    /// Takes this value: a number that was typed, or a name from a list.
    To(Value),
}

/// The multiple of `step` next to `number`, the higher one when `up`.
fn multiple_beside(number: f64, step: f64, up: bool) -> f64 {
    let steps = number / step;
    // 1.2 is not quite twelve tenths in binary numbers.
    let nearest = steps.round();
    let steps = if (steps - nearest).abs() < 1e-6 {
        nearest
    } else {
        steps
    };
    let steps = if up {
        steps.floor() + 1.0
    } else {
        steps.ceil() - 1.0
    };
    // Nor is twelve times a tenth 1.2, which the file is to say.
    (steps * step * 1000.0).round() / 1000.0
}

/// What shows for something of the terminal that is as in the editor.
pub(crate) fn as_in_the_editor(language: Language) -> String {
    let (english, german) = ("Same as the editor", "Wie im Editor");
    language.pick(english, german).into_owned()
}

impl Setting {
    /// The group that it stands in.
    pub(crate) const fn group(&self) -> Group {
        self.group
    }

    /// Whether it is that of the updates, which only a build for a release has.
    pub(crate) fn is_of_updates(&self) -> bool {
        self.name == "updates"
    }

    /// Its name in the file.
    pub(crate) const fn name(&self) -> &'static str {
        self.name
    }

    /// What the file says of it.
    pub(crate) fn about(&self, language: Language) -> Cow<'static, str> {
        language.pick(self.about.0, self.about.1)
    }

    /// Its name on the page.
    pub(crate) fn label(&self, language: Language) -> Cow<'static, str> {
        language.pick(self.label.0, self.label.1)
    }

    /// The sentence below its name, with the shortcuts that it names from
    /// `shortcut`. Without one of them there is no sentence.
    pub(crate) fn hint(
        &self,
        language: Language,
        shortcut: impl Fn(Command) -> Option<String>,
    ) -> String {
        let mut hint = language.pick(self.hint.0, self.hint.1).into_owned();
        for command in self.keys {
            let Some(keys) = shortcut(*command) else {
                return String::new();
            };
            hint = hint.replacen("{}", &keys, 1);
        }
        hint
    }

    /// Whether it is on or off, which a switch shows.
    pub(crate) const fn is_switch(&self) -> bool {
        matches!(self.kind, Kind::Switch { names: None, .. })
    }

    /// Whether it is a number, which can be typed.
    pub(crate) const fn is_number(&self) -> bool {
        self.steps().is_some()
    }

    /// The bounds of its number, and how far one press goes.
    const fn steps(&self) -> Option<((f64, f64), f64)> {
        match &self.kind {
            Kind::Number { bounds, step, .. } => Some((*bounds, *step)),
            Kind::Size(_) => Some((FONT_SIZES, FONT_STEP)),
            _ => None,
        }
    }

    /// Whether it is the name of a font, of a shell or of a colour scheme.
    pub(crate) const fn is_font(&self) -> bool {
        matches!(self.kind, Kind::Font { .. })
    }

    pub(crate) const fn is_shell(&self) -> bool {
        matches!(self.kind, Kind::Shell(_))
    }

    pub(crate) const fn is_scheme(&self) -> bool {
        matches!(self.kind, Kind::Scheme(_))
    }

    /// Whether it is a name that the page takes from a list.
    pub(crate) const fn has_list(&self) -> bool {
        self.is_font() || self.is_shell() || self.is_scheme()
    }

    /// Whether it can be as in the editor: an empty name or no size stands for that.
    pub(crate) const fn follows(&self) -> bool {
        matches!(
            self.kind,
            Kind::Font { follows: true, .. } | Kind::Size(_) | Kind::Scheme(_)
        )
    }

    /// Whether it follows the editor in `settings`.
    pub(crate) fn is_as_in_the_editor(&self, settings: &Settings) -> bool {
        self.follows() && self.is_usual(settings)
    }

    /// Whether its name in `settings` is `name`.
    pub(crate) fn is_called(&self, name: &str, settings: &Settings) -> bool {
        let own = self.value(settings);
        own.as_str()
            .is_some_and(|own| own.eq_ignore_ascii_case(name))
    }

    /// The names of the words that it takes; none for a number, a name or a
    /// switch.
    const fn words(&self) -> &[Words] {
        match &self.kind {
            Kind::Switch {
                names: Some(names), ..
            } => names,
            Kind::Choice { names, .. } => names,
            Kind::Switch { names: None, .. }
            | Kind::Number { .. }
            | Kind::Size(_)
            | Kind::Font { .. }
            | Kind::Shell(_)
            | Kind::Scheme(_) => &[],
        }
    }

    /// How many values it has to choose from, where these are few.
    const fn count(&self) -> usize {
        match &self.kind {
            Kind::Switch { .. } => 2,
            // The colours of the editor are the first ones.
            Kind::Scheme(_) => 1 + SCHEMES.len(),
            _ => self.words().len(),
        }
    }

    /// The names of these words in `language`.
    pub(crate) fn names(&self, language: Language) -> Vec<Cow<'static, str>> {
        let words = self.words().iter();
        words.map(|name| language.pick(name.0, name.1)).collect()
    }

    /// The number of the word that counts in `settings`.
    pub(crate) fn chosen(&self, settings: &Settings) -> usize {
        match (&self.kind, self.value(settings)) {
            (Kind::Switch { .. }, Value::Boolean(is_on)) => usize::from(is_on),
            (Kind::Choice { words, .. }, Value::String(chosen)) => {
                let place = words.iter().position(|word| *word == chosen);
                place.unwrap_or_default()
            }
            (Kind::Scheme(_), Value::String(chosen)) => {
                let place = SCHEMES.iter().position(|(name, _)| *name == chosen);
                place.map_or(0, |place| place + 1)
            }
            _ => 0,
        }
    }

    /// Its value in `settings`; for a size that is as in the editor the one there.
    fn in_force(&self, settings: &Settings) -> Value {
        match self.kind {
            Kind::Size(_) => number_value(settings.terminal_size()),
            _ => self.value(settings),
        }
    }

    /// Its default as the page writes it.
    pub(crate) fn usual_text(&self, language: Language) -> String {
        if self.follows() {
            return as_in_the_editor(language);
        }
        self.text(&Settings::default(), language)
    }

    /// Its value in `settings` as the page writes it.
    pub(crate) fn text(&self, settings: &Settings, language: Language) -> String {
        match self.in_force(settings) {
            Value::Integer(number) => number.to_string(),
            Value::Float(number) => language.decimal(&number.to_string()),
            Value::String(_) if self.is_as_in_the_editor(settings) => self.usual_text(language),
            Value::String(name) if self.has_list() => name,
            Value::Boolean(is_on) if self.is_switch() => {
                let (english, german) = if is_on { ("On", "Ein") } else { ("Off", "Aus") };
                language.pick(english, german).into_owned()
            }
            _ => {
                let names = self.names(language);
                names[self.chosen(settings)].to_string()
            }
        }
    }

    /// What its number counts, if that needs a word.
    pub(crate) fn unit(&self, language: Language) -> Cow<'static, str> {
        match &self.kind {
            Kind::Number { unit, .. } => language.pick(unit.0, unit.1),
            _ => Cow::Borrowed(""),
        }
    }

    /// From where to where its number goes, which shows while one is typed;
    /// nothing for other settings.
    pub(crate) fn range(&self, language: Language) -> String {
        let Some(((from, to), _)) = self.steps() else {
            return String::new();
        };
        let [from, to] = [from, to].map(|bound| language.decimal(&bound.to_string()));
        format!("{from} {} {to}", language.pick("to", "bis"))
    }

    /// The number that `typed` stands for, with a point or a comma, if the
    /// setting takes it.
    pub(crate) fn typed(&self, typed: &str) -> Option<Value> {
        let number = typed.trim().replace(',', ".");
        let is_plain = |character: char| character.is_ascii_digit() || character == '.';
        let number = number.chars().all(is_plain).then_some(number)?;
        let value = Value::Float(number.parse().ok()?);
        let is_taken = self.is_number() && self.set(&mut Settings::default(), &value);
        is_taken.then_some(value)
    }

    /// Whether it has its default in `settings`.
    pub(crate) fn is_usual(&self, settings: &Settings) -> bool {
        self.value(settings) == self.value(&Settings::default())
    }

    /// The value that `edit` gives it in place of that in `settings`.
    fn after(&self, settings: &Settings, edit: &Edit) -> Value {
        let now = self.in_force(settings);
        let chosen = self.chosen(settings);
        let count = self.count();
        let word = match edit {
            Edit::Reset => return self.value(&Settings::default()),
            Edit::To(value) => return value.clone(),
            Edit::Up | Edit::Down => {
                let up = *edit == Edit::Up;
                if let Some(((bounds, step), number)) = self.steps().zip(now.as_number()) {
                    let next = multiple_beside(number, step, up);
                    return Value::Float(next.clamp(bounds.0, bounds.1));
                }
                if up {
                    (chosen + 1).min(count.saturating_sub(1))
                } else {
                    chosen.saturating_sub(1)
                }
            }
            Edit::Next => (chosen + 1) % count.max(1),
            Edit::Word(index) => *index,
        };
        match &self.kind {
            Kind::Switch { .. } => Value::Boolean(word > 0),
            Kind::Choice { words, .. } => match words.get(word) {
                Some(word) => Value::String((*word).to_owned()),
                None => now,
            },
            Kind::Scheme(_) => {
                let named = word.checked_sub(1).and_then(|place| SCHEMES.get(place));
                Value::String(named.map_or("", |(name, _)| name).to_owned())
            }
            Kind::Number { .. } | Kind::Size(_) | Kind::Font { .. } | Kind::Shell(_) => now,
        }
    }

    /// Whether `edit` would change it.
    pub(crate) fn changes(&self, settings: &Settings, edit: &Edit) -> bool {
        let after = self.edited(settings.clone(), edit);
        self.value(&after) != self.value(settings)
    }

    /// `settings` after `edit` of this one; as they were when it does not
    /// take the value.
    pub(crate) fn edited(&self, settings: Settings, edit: &Edit) -> Settings {
        let value = self.after(&settings, edit);
        let mut settings = settings;
        self.set(&mut settings, &value);
        settings
    }
}
