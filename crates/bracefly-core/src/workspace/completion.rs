//! The list of words beside the cursor that complete what somebody types. It comes
//! by itself in code once a word has two letters, behind a dot at once where the
//! texts tell what belongs there, and by a command wherever something can be
//! typed.
//!
//! When a word begins, the words and the names of the open texts are gathered on a
//! thread, so that no key waits for them; with every further letter the ones that
//! fit are found in what was gathered. Up, Down and the Page keys choose, Tab and a
//! click take the chosen word. Enter does so too, but not where a known word
//! stands already and nobody has chosen another one: it ends the line there, as
//! somebody expects who only types. Behind two letters it always does, because
//! names as short as `re` or `db` are not among the words that are known; behind a
//! dot of something that is known one letter is enough.

mod draw;
mod gather;
mod parameters;

use gather::{Files, Gathered, Kept};
use parameters::Hint;

use super::overlay::{self, Choice};
use super::slot::Slot;
use super::{Keys, Workspace, search};
use crate::completing::{Asked, SHORTEST, Suggestion, Word, fitting};
use crate::frame::Viewport;
use crate::lang::Language;
use crate::ui::{Command, Event, Key, Modifiers, MouseAction, Platform};
use crate::view::Typed;

/// How many letters bring the list by itself.
const ENOUGH: usize = 2;

/// The list while it shows.
#[derive(Debug)]
struct Shown {
    words: Vec<Suggestion>,
    choice: Choice,
    /// Whether the user chose a word in it.
    is_chosen: bool,
}

/// The word that is being typed.
#[derive(Debug)]
struct Session {
    /// The tab and the version of its text after the last letter.
    tab: u64,
    version: u64,
    typed: Typed,
    /// The first letter of the names that were gathered; none for all of them.
    first: Option<char>,
    /// What is gathered for it, and what a thread is gathering.
    gathered: Option<Gathered>,
    coming: Option<Slot<Gathered>>,
    /// Whether the user asked for the list, and whether they closed it.
    is_asked: bool,
    is_closed: bool,
    shown: Option<Shown>,
}

/// The words that complete what is typed in a window.
#[derive(Debug, Default)]
pub(super) struct Completing {
    session: Option<Session>,
    /// What is known of the other texts as far as it was needed.
    kept: Vec<Kept>,
    /// What the files of the folder define.
    files: Files,
    /// What the function takes that is being called.
    hint: Option<Hint>,
}

impl Completing {
    /// The word is typed to its end.
    pub(super) fn end(&mut self) {
        self.session = None;
    }

    fn shown(&self) -> Option<&Shown> {
        self.session.as_ref()?.shown.as_ref()
    }

    /// Whether the list shows.
    pub(super) fn shows_list(&self) -> bool {
        self.shown().is_some()
    }
}

/// What a language adds: its keywords, and whether they count in any case.
fn keywords(language: Language) -> (impl Iterator<Item = &'static str>, bool) {
    language.definition().keywords()
}

impl Session {
    /// Finds what fits by now.
    fn fill(&mut self) {
        self.shown = None;
        let Some(gathered) = &self.gathered else {
            return;
        };
        let is_enough = self.typed.text.chars().count() >= ENOUGH || gathered.has_members();
        if self.is_closed || !(self.is_asked || is_enough) {
            return;
        }
        let asked = Asked {
            typed: &self.typed.text,
            is_member: self.typed.is_member,
        };
        let others: Vec<&[Word]> = { gathered.others.iter() }
            .map(|other| &*other.words)
            .collect();
        let words = fitting(
            asked,
            &gathered.own,
            keywords(self.typed.language),
            &others,
            &gathered.offers,
        );
        if !words.is_empty() {
            self.shown = Some(Shown {
                words,
                choice: Choice::default(),
                is_chosen: false,
            });
        }
    }

    /// Finds what fits once more, after more of it was gathered: what the user chose
    /// stays so.
    fn refill(&mut self) {
        let before = self.shown.take().filter(|shown| shown.is_chosen);
        self.fill();
        if let Some((shown, before)) = self.shown.as_mut().zip(before) {
            let chosen = &before.words[before.choice.chosen].text;
            if let Some(index) = shown.words.iter().position(|word| word.text == *chosen) {
                (shown.choice.chosen, shown.is_chosen) = (index, true);
            }
        }
    }

    /// Whether what stands before the cursor is a word already.
    fn is_whole(&self) -> bool {
        let text = self.typed.text.as_str();
        let (mut keywords, any_case) = keywords(self.typed.language);
        keywords.any(|known| known == text || (any_case && known.eq_ignore_ascii_case(text))) || {
            self.gathered.as_ref()
        }
        .is_some_and(|gathered| gathered.has(text))
    }

    /// Whether Enter takes the chosen word and does not end the line.
    fn enter_takes(&self) -> bool {
        let Some(shown) = &self.shown else {
            return false;
        };
        let is_chosen = shown.is_chosen;
        let chosen = shown.words.get(shown.choice.chosen);
        // What belongs to the value before the dot is known in all lengths.
        let is_member = { self.gathered.as_ref() }.is_some_and(Gathered::has_members)
            && chosen.is_some_and(|word| word.kind.is_some());
        let letters = if is_member { 1 } else { SHORTEST };
        let can_be_known = self.typed.text.chars().nth(letters - 1).is_some();
        is_chosen || self.is_asked || can_be_known && !self.is_whole()
    }
}

impl Workspace {
    /// Whether what is typed goes into the active text.
    pub(super) fn types_in_text(&self) -> bool {
        let tab = self.tabs.active();
        let has_bar = tab.is_some_and(|tab| {
            let bar = tab.bar.as_ref();
            bar.is_some_and(search::Bar::has_keys)
        });
        self.keys == Keys::Text
            && !self.is_covered()
            && !has_bar
            && tab.is_some_and(|tab| tab.page.is_none())
            && self.active_text().is_some()
    }

    /// The word before the cursor of the active text, with the version of that.
    fn typed_word(&self) -> Option<(u64, u64, Typed)> {
        let tab = self.tabs.active()?;
        let mut document = tab.doc_mut();
        // What cannot be written is not completed either.
        if document.locked().is_some() {
            return None;
        }
        let view = document.view_of(tab.id);
        let typed = view.typed_word()?;
        Some((tab.id, view.text_version(), typed))
    }

    /// Begins the word that is `typed` in the active text, for which a thread gathers
    /// what completes it.
    fn begin_word(
        &mut self,
        (tab, version, typed): (u64, u64, Typed),
        is_asked: bool,
        platform: &mut dyn Platform,
    ) {
        let coming = self.gather_words(version, &typed, platform);
        self.completing.session = Some(Session {
            tab,
            version,
            first: typed.text.chars().next(),
            typed,
            gathered: None,
            coming,
            is_asked,
            is_closed: false,
            shown: None,
        });
    }

    /// Gathers once more for the word that is typed, because more is known by now.
    fn gather_again(&mut self, platform: &mut dyn Platform) {
        let Some(session) = &self.completing.session else {
            return;
        };
        let (version, typed) = (session.version, session.typed.clone());
        let coming = self.gather_words(version, &typed, platform);
        if let Some(session) = &mut self.completing.session {
            session.first = typed.text.chars().next();
            session.coming = coming;
        }
    }

    /// Follows what the user typed with `event`, and takes what is gathered for
    /// it; returns whether the list changed.
    pub(super) fn follow_completion(&mut self, event: &Event, platform: &mut dyn Platform) -> bool {
        let had = self.completing.shown().is_some();
        let letters = match event {
            Event::Text(text) => Some(text.as_str()),
            _ => None,
        };
        let is_back = matches!(
            event,
            Event::Key {
                key: Key::Backspace,
                ..
            }
        );
        if (letters.is_some() || is_back) && self.types_in_text() {
            self.follow_letters(letters, platform);
        } else if matches!(
            event,
            Event::Focus(false) | Event::MenuOpen(Some(_)) | Event::Select(_)
        ) {
            // A screen reader puts the cursor elsewhere in the same text.
            self.completing.end();
        } else {
            self.leave_stale_word();
        }
        if matches!(event, Event::FilesChanged) {
            self.completing.files.changed();
        }
        if self.completing.files.arrive() {
            self.gather_again(platform);
        }
        if let Some(session) = &mut self.completing.session
            && let Some(gathered) = session.coming.as_ref().and_then(Slot::take)
        {
            session.coming = None;
            self.completing.kept.clone_from(&gathered.others);
            session.gathered = Some(gathered);
            session.refill();
        }
        had || self.completing.shown().is_some()
    }

    /// Ends the word when somebody else changed the text, when another one shows,
    /// or when the keys go elsewhere.
    fn leave_stale_word(&mut self) {
        let Some(session) = &self.completing.session else {
            return;
        };
        let known = Some((session.tab, session.version));
        if self.active_version() != known || !self.types_in_text() {
            self.completing.end();
        }
    }

    /// Follows `letters` that were typed, or a step back without any.
    fn follow_letters(&mut self, letters: Option<&str>, platform: &mut dyn Platform) {
        let session = self.completing.session.take();
        // Without a list nothing has to be known of a step back.
        if letters.is_none() && session.is_none() {
            return;
        }
        let is_on = self.settings().completes_words();
        if !is_on && session.is_none() {
            return;
        }
        let Some(now) = self.typed_word() else {
            return;
        };
        if let Some(mut session) = session.filter(|session| session.tab == now.0) {
            let before = &session.typed.text;
            let goes_on = match letters {
                Some(letters) => {
                    let longer = now.2.text.strip_prefix(before.as_str());
                    longer.is_some_and(|more| !more.is_empty() && more == letters)
                }
                None => before.starts_with(&now.2.text) && now.2.text != *before,
            };
            let is_empty = now.2.text.is_empty() && !now.2.is_member && !session.is_asked;
            if goes_on && !is_empty {
                (_, session.version, session.typed) = now;
                let first = session.typed.text.chars().next();
                let is_other = session.first.is_some() && first != session.first;
                session.fill();
                self.completing.session = Some(session);
                if is_other {
                    self.gather_again(platform);
                }
                return;
            }
        }
        let is_begun = !now.2.text.is_empty() || now.2.is_member;
        if is_on && letters.is_some() && now.2.is_code && is_begun {
            self.begin_word(now, false, platform);
        }
    }

    /// Asks for the list where the cursor stands (Ctrl+Space); returns whether
    /// there is a text for it.
    fn ask_for_words(&mut self, platform: &mut dyn Platform) -> bool {
        if !self.types_in_text() {
            return false;
        }
        let Some(now) = self.typed_word() else {
            return false;
        };
        self.begin_word(now, true, platform);
        true
    }

    /// An event while a word is typed: the keys that choose in the list and
    /// take a word, the mouse over it, and the command that asks for it.
    /// Everything else goes on as usual, as `None` says, and ends the word,
    /// unless it is typing.
    pub(super) fn completion_event(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        if matches!(event, Event::Command(Command::CompleteWord)) {
            return Some(self.ask_for_words(platform));
        }
        if matches!(event, Event::Command(Command::ShowParameters)) {
            return Some(false);
        }
        self.leave_stale_word();
        if !self.completing.shows_list() && self.closes_parameters(event) {
            return Some(true);
        }
        self.completing.session.as_ref()?;
        let places = self.completion_places(viewport).map(|(places, _)| places);
        let session = self.completing.session.as_mut()?;
        let is_enter = matches!(
            event,
            Event::Key {
                key: Key::Enter,
                ..
            }
        );
        let enter_takes = is_enter && session.enter_takes();
        if let Some((shown, places)) = session.shown.as_mut().zip(places) {
            let (count, rows) = (shown.words.len(), places.rows);
            shown.choice.settle(count, rows);
            let plain = Modifiers::default();
            match event {
                Event::Key { key, modifiers } if *modifiers == plain => match key {
                    Key::Escape => {
                        (session.is_closed, session.shown) = (true, None);
                        return Some(true);
                    }
                    Key::Tab => return Some(self.take_word(None, viewport)),
                    Key::Enter if enter_takes => {
                        return Some(self.take_word(None, viewport));
                    }
                    key => {
                        if shown.choice.key(*key, count, rows) {
                            shown.is_chosen = true;
                            return Some(true);
                        }
                    }
                },
                // The Page keys of macOS come as commands of the text.
                Event::Command(command @ (Command::ScrollPageUp | Command::ScrollPageDown)) => {
                    let is_up = *command == Command::ScrollPageUp;
                    let key = if is_up { Key::PageUp } else { Key::PageDown };
                    shown.is_chosen = true;
                    return Some(shown.choice.key(key, count, rows));
                }
                Event::Mouse {
                    action: MouseAction::Press { .. },
                    x,
                    y,
                    ..
                } if places.contains(*x, *y) => {
                    let row = places.row_at(*y, viewport);
                    let row = row.map(|row| shown.choice.first + row);
                    self.pressed_in_box = true;
                    return Some(match row {
                        Some(row) => self.take_word(Some(row), viewport),
                        None => false,
                    });
                }
                Event::Scroll { wheel, x, y } if places.contains(*x, *y) => {
                    let lines = wheel.rows(rows, overlay::row_height(viewport));
                    return Some(shown.choice.scroll(lines, count, rows));
                }
                _ => {}
            }
        }
        let is_back = |key: &Key| *key == Key::Backspace;
        let goes_on = match event {
            Event::Text(_) => true,
            Event::Key { key, modifiers } => is_back(key) && *modifiers == Modifiers::default(),
            // A drag that began elsewhere, and the button that is let go.
            Event::Mouse { action, .. } => !matches!(action, MouseAction::Press { .. }),
            _ => false,
        };
        if !goes_on {
            self.completing.end();
        }
        None
    }

    /// Puts the chosen word, or the one in `row`, in the place of what is
    /// typed.
    fn take_word(&mut self, row: Option<usize>, viewport: &Viewport) -> bool {
        let Some(session) = self.completing.session.take() else {
            return false;
        };
        let word = session.shown.as_ref().and_then(|shown| {
            let row = row.unwrap_or(shown.choice.chosen);
            shown.words.get(row)
        });
        let text = self.text_area(viewport).zip(self.tabs.active());
        if let (Some(word), Some(((_, text), tab))) = (word, text) {
            let mut document = tab.doc_mut();
            document
                .view_of(tab.id)
                .complete(&session.typed.text, &word.text, &text);
            document.edited();
        }
        true
    }
}

#[cfg(test)]
mod tests;
