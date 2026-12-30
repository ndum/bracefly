//! A list in a dialog, with the field above it that finds something in it: the
//! repositories for a clone, and to whom a new one can belong. The keys stay in the
//! field; Up and Down go through the rows that one can take and pass over the others.

use std::borrow::Cow;

use super::super::input::Input;
use super::super::overlay::Choice;
use super::super::repository::accounts::{Server, shown};
use super::form::{Line, Tone};
use crate::chronicle::calendar::Moment;
use crate::git::service::{Listed, Owner, Visibility};
use crate::git::sites::Site;
use crate::icons::Icon;
use crate::ui::{Key, Language};

/// A row of a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Row {
    /// The name of a server and of the user there, above what it has.
    Heading {
        host: String,
        user: String,
    },
    /// A project at a server.
    Project {
        site: Site,
        listed: Listed,
    },
    /// The address that is typed, or that of a project at GitHub.
    Typed(String),
    /// To sign in once more at a server that does not take what Git has.
    Again(Box<Server>),
    /// A server, to choose it.
    Server(Box<Server>),
    /// Somebody to whom a project can belong: the user by their name, or somebody else.
    User(String),
    Owner(Owner),
    /// Something that is only there to be read.
    Note {
        text: String,
        is_wrong: bool,
    },
}

impl Row {
    /// Whether one can take it.
    pub(super) const fn can_be_taken(&self) -> bool {
        !matches!(self, Self::Heading { .. } | Self::Note { .. })
    }

    /// Whether it stands for the same as `other`, though more may be known of that by now.
    fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Project { site, listed },
                Self::Project {
                    site: at,
                    listed: own,
                },
            ) => site == at && listed.path == own.path,
            _ => self == other,
        }
    }

    /// The address of what a clone takes there.
    pub(super) fn address(&self) -> Option<String> {
        match self {
            Self::Project { site, listed } => Some(site.address_of(&listed.path)),
            Self::Typed(address) => Some(address.clone()),
            _ => None,
        }
    }

    /// How it shows. `moment` says of a time, in seconds from the start of 1970, how long
    /// ago that is.
    pub(super) fn line(&self, moment: impl Fn(i64) -> String, language: Language) -> Line<'_> {
        let item = |icon, name| Line::Item {
            icon: Some(icon),
            before: "",
            name,
            end: Cow::Borrowed(""),
            about: Cow::Borrowed(""),
        };
        match self {
            Self::Heading { host, user } => Line::Heading(host.into(), user.into()),
            Self::Project { site, listed } => {
                let at = listed.path.rfind('/').map_or(0, |at| at + 1);
                let (before, name) = listed.path.split_at(at);
                let when = listed.at.map(moment).unwrap_or_default();
                let (icon, seen) = who_sees(listed.visibility);
                let seen = language.pick(seen.0, seen.1);
                let about = [&*seen, &*when, &*shown(site)].map(str::to_owned);
                let about: Vec<String> = about.into_iter().filter(|own| !own.is_empty()).collect();
                Line::Item {
                    icon: Some(icon),
                    before,
                    name: name.into(),
                    end: when.into(),
                    about: about.join(", ").into(),
                }
            }
            Self::Typed(address) => item(Icon::Globe, address.into()),
            Self::Again(server) => {
                let host = shown(&server.site);
                let english = format!("Sign In to {host} Again\u{2026}");
                let german = format!("Erneut bei {host} anmelden \u{2026}");
                let name = language.pick(&english, &german).into_owned();
                item(Icon::Warning, name.into())
            }
            Self::Server(server) => Line::Item {
                icon: Some(Icon::Server),
                before: "",
                name: shown(&server.site).into(),
                end: server.name().into(),
                about: server.name().into(),
            },
            Self::User(name) => item(Icon::People, name.into()),
            Self::Owner(owner) => item(Icon::People, (&owner.path).into()),
            Self::Note { text, is_wrong } => {
                let tone = if *is_wrong { Tone::Wrong } else { Tone::Plain };
                Line::Note(text.into(), tone)
            }
        }
    }
}

/// The icon for who can see a project, and what it says.
pub(super) const fn who_sees(visibility: Visibility) -> (Icon, (&'static str, &'static str)) {
    match visibility {
        Visibility::Private => (Icon::Private, ("private", "privat")),
        Visibility::Internal => (Icon::People, ("internal", "intern")),
        Visibility::Public => (Icon::Globe, ("public", "öffentlich")),
    }
}

/// How long before the moment `now` the time `at` lies, both in seconds from the start of
/// 1970, for a user whose clock is `ahead` seconds before that of Greenwich.
pub(in crate::workspace) fn ago(at: i64, (now, ahead): (i64, i64), language: Language) -> String {
    Moment::of(at, ahead).ago(Moment::of(now, ahead), now - at, language)
}

/// The rows, the chosen one, and what is typed above them.
#[derive(Debug, Default)]
pub(super) struct List {
    pub(super) find: Input,
    rows: Vec<Row>,
    choice: Choice,
    /// Whether the user chose the row, which stays chosen then while others come.
    is_chosen: bool,
}

impl List {
    /// A list in whose field `typed` stands.
    pub(super) fn finding(typed: &str) -> Self {
        let mut find = Input::default();
        find.set(typed);
        Self {
            find,
            ..Self::default()
        }
    }

    pub(super) fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The choice, as it lies in a list that shows `shown` rows.
    pub(super) fn choice(&self, shown: usize) -> Choice {
        let mut choice = self.choice;
        choice.settle(self.rows.len(), shown);
        choice
    }

    /// The first row that shows.
    pub(super) const fn first(&self) -> usize {
        self.choice.first
    }

    /// The chosen row, if one can take it.
    pub(super) fn chosen(&self) -> Option<&Row> {
        let row = self.rows.get(self.choice.chosen);
        row.filter(|row| row.can_be_taken())
    }

    /// Takes `rows` in the place of those before. Without a choice of the user the first one
    /// that can be taken is chosen.
    pub(super) fn fill(&mut self, rows: Vec<Row>) {
        let own = self.chosen().filter(|_| self.is_chosen);
        let own = own.and_then(|own| rows.iter().position(|row| row.is(own)));
        self.is_chosen = own.is_some();
        self.rows = rows;
        if let Some(own) = own {
            self.choice.chosen = own;
        } else {
            let first = self.rows.iter().position(Row::can_be_taken);
            self.choice = Choice::of(first.unwrap_or(0));
        }
    }

    /// Has the first row be chosen again, as when something else is looked for.
    pub(super) const fn start_again(&mut self) {
        self.is_chosen = false;
    }

    /// Chooses the row `index`, if one can take it; returns whether.
    pub(super) fn choose(&mut self, index: usize) -> bool {
        let can = self.rows.get(index).is_some_and(Row::can_be_taken);
        if can {
            self.choice.chosen = index;
            self.is_chosen = true;
        }
        can
    }

    /// Goes by `key` to another row that can be taken, in a list that shows `shown` rows;
    /// returns whether anything moved.
    pub(super) fn step(&mut self, key: Key, shown: usize) -> bool {
        let (count, before) = (self.rows.len(), self.choice);
        let mut choice = self.choice(shown);
        if !choice.key(key, count, shown) {
            return false;
        }
        let can = |index: &usize| self.rows.get(*index).is_some_and(Row::can_be_taken);
        let at = choice.chosen;
        let (mut above, mut below) = ((0..=at).rev(), at..count);
        let next = if matches!(key, Key::Up | Key::PageUp) {
            above.find(can).or_else(|| below.find(can))
        } else {
            below.find(can).or_else(|| above.find(can))
        };
        if let Some(next) = next {
            choice.choose(next, count, shown);
            // What stands above the first one shows with it.
            if next < shown && !(0..next).any(|index| can(&index)) {
                choice.first = 0;
            }
        }
        self.choice = choice;
        self.is_chosen = next.is_some();
        self.choice != before
    }

    /// Scrolls the list, which shows `shown` rows, by `rows`; returns whether it moved.
    pub(super) fn scroll(&mut self, rows: f32, shown: usize) -> bool {
        self.choice.scroll(rows, self.rows.len(), shown)
    }

    /// Has the row nearest to `place` at the top, as the scroll bar does; returns whether
    /// it moved.
    pub(super) fn go(&mut self, place: f64, shown: usize) -> bool {
        self.choice.go(place, self.rows.len(), shown)
    }
}

#[cfg(test)]
mod tests {
    use super::{List, Row};
    use crate::ui::Key;

    fn rows(names: &[&str]) -> Vec<Row> {
        let rows = names.iter().map(|name| Row::Typed((*name).to_owned()));
        rows.collect()
    }

    fn chosen(list: &List) -> Option<String> {
        list.chosen().and_then(Row::address)
    }

    /// The servers answer one after the other, and each time rows can come above.
    #[test]
    fn a_row_stays_chosen_while_others_come() {
        let mut list = List::default();
        list.fill(rows(&["b", "c"]));
        assert_eq!(chosen(&list).as_deref(), Some("b"));
        // Nobody chose that one, so the first one of the new ones is it.
        list.fill(rows(&["a", "b", "c"]));
        assert_eq!(chosen(&list).as_deref(), Some("a"));
        assert!(list.step(Key::Down, 5));
        list.fill(rows(&["0", "a", "b", "c"]));
        assert_eq!(chosen(&list).as_deref(), Some("b"));
        // For something else that is typed the best one is chosen again.
        list.start_again();
        list.fill(rows(&["a", "b"]));
        assert_eq!(chosen(&list).as_deref(), Some("a"));
    }
}
