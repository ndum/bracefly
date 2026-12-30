//! What screen readers and other programs learn of a window.
//!
//! The editor draws its windows itself, so that the system knows nothing of what is in
//! them. Whatever draws a part of the window describes it in the same go, as long as
//! somebody wants to know ([`crate::frame::Viewport::describes`]), so that both always say
//! the same. Such a description is a [`Part`], which can have parts of its own.
//!
//! [`Window`] makes one tree of all of them. A part keeps its number in it from one frame to
//! the next, and two windows tell what is new between them. The layers of the systems
//! translate that for UI Automation and for NSAccessibility.

mod acts;
mod news;
#[cfg(test)]
mod tests;
mod text;
mod window;

pub use acts::Act;
pub use news::News;
pub use text::{Row, Span, Text, Unit};
pub use window::{Node, Window};

use crate::frame::Rect;

/// What a part of the window is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Role {
    /// The window itself.
    Window,
    /// Parts that belong together.
    #[default]
    Group,
    /// Buttons in a row.
    Toolbar,
    /// The names of the menus.
    MenuBar,
    /// One of them.
    Menu,
    /// The tabs of files, terminals or lists.
    TabList,
    /// One of them.
    Tab,
    /// The files of a folder or the parts of a variable.
    Tree,
    /// One of them.
    TreeItem,
    /// Rows of which one is chosen.
    List,
    /// One of them.
    ListItem,
    /// What does something when it is pressed.
    Button,
    /// A button that stays pressed.
    Toggle,
    /// A setting that is on or off.
    Switch,
    /// A box with a tick.
    CheckBox,
    /// A few words of which one counts.
    Choice,
    /// One of them.
    Option,
    /// A number with buttons for a lower and a higher one.
    Number,
    /// A value that comes from a list.
    Picker,
    /// A text that one types into.
    Field,
    /// A text that says something.
    Label,
    /// One that says what comes below it.
    Heading,
    /// A text that leads somewhere.
    Link,
    /// A picture.
    Picture,
    /// The bar at the lower edge.
    StatusBar,
}

/// How a part is at the moment. What a part of its kind cannot be is `None`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// Whether what is typed goes there.
    pub has_keys: bool,
    /// Whether Enter takes it while the keys are in the field above its list.
    pub is_active: bool,
    /// Whether it is the chosen one among its like.
    pub is_selected: Option<bool>,
    /// Whether it is switched on or ticked.
    pub is_on: Option<bool>,
    /// Whether what lies in it shows.
    pub is_open: Option<bool>,
    /// Whether it can do nothing at the moment.
    pub is_disabled: bool,
    /// Whether it tells of something wrong.
    pub is_wrong: bool,
    /// Whether it is told at once when it changes, wherever the keys are.
    pub is_live: bool,
    /// Whether nobody may hear what one types there.
    pub is_secret: bool,
}

/// A part of the window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    /// What it is.
    pub role: Role,
    /// What it is called.
    pub name: String,
    /// What else there is to say of it.
    pub about: String,
    /// The number, the name from a list or the keys that it shows.
    pub value: String,
    /// Where it lies in the window, in physical pixels.
    pub rect: Rect,
    /// How it is.
    pub state: State,
    /// Which one it is of how many, counted from one.
    pub place: Option<(usize, usize)>,
    /// How deep it lies in a tree, and the level of a heading, counted from one.
    pub level: Option<usize>,
    /// The text that one can read and select in it.
    pub text: Option<Box<Text>>,
    /// Whether its name does not show, so that the pointer that rests there is told it.
    pub is_unnamed: bool,
    /// The keys that do the same as a press on it.
    pub keys: String,
    /// Where a press opens and closes it, for a part that a press elsewhere only chooses.
    pub opens_at: Option<(f32, f32)>,
    /// What tells it from the others beside it, where its name does not.
    key: Option<u64>,
    /// The part of the window that it belongs to, by which the parts are read; zero for one
    /// that nobody told.
    rank: u8,
    /// What lies in it.
    pub parts: Vec<Self>,
}

// What takes a text or a list is a call in the program: nearly every part of the window is
// described, and each time in its place it would take a tenth of a megabyte.
impl Part {
    #[inline(never)]
    pub(crate) fn new(role: Role, name: impl Into<String>, rect: Rect) -> Self {
        Self {
            role,
            name: name.into(),
            rect,
            ..Self::default()
        }
    }

    /// The same with `key` in the place of its name, for a part whose name changes and
    /// for one of several with the same name.
    #[inline(never)]
    pub(crate) fn keyed(mut self, key: impl std::hash::Hash) -> Self {
        self.key = Some(window::number_of(&key));
        self
    }

    #[inline(never)]
    pub(crate) fn about(mut self, about: impl Into<String>) -> Self {
        self.about = about.into();
        self
    }

    #[inline(never)]
    pub(crate) fn valued(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }

    /// One whose name does not show, with the keys that do the same as a press on it.
    #[inline(never)]
    pub(crate) fn unnamed(mut self, keys: &str) -> Self {
        self.is_unnamed = true;
        keys.clone_into(&mut self.keys);
        self
    }

    /// The part that has the keys, if `has_keys`. Among a few words it is the chosen one, to
    /// which an arrow goes.
    pub(crate) fn focused(mut self, has_keys: bool) -> Self {
        let is_choice = self.role == Role::Choice;
        let mut words = self.parts.iter_mut();
        let chosen = words.find(|word| is_choice && word.state.is_selected == Some(true));
        let own = chosen.map_or(&mut self.state, |word| &mut word.state);
        own.has_keys = has_keys;
        self
    }

    pub(crate) const fn selected(mut self, is_selected: bool) -> Self {
        self.state.is_selected = Some(is_selected);
        self
    }

    /// The row of a list that Enter takes, if `is_active`.
    pub(crate) const fn active(mut self, is_active: bool) -> Self {
        self.state.is_active = is_active;
        self.selected(is_active)
    }

    pub(crate) const fn on(mut self, is_on: bool) -> Self {
        self.state.is_on = Some(is_on);
        self
    }

    pub(crate) const fn open(mut self, is_open: bool) -> Self {
        self.state.is_open = Some(is_open);
        self
    }

    pub(crate) const fn enabled(mut self, is_enabled: bool) -> Self {
        self.state.is_disabled = !is_enabled;
        self
    }

    pub(crate) const fn wrong(mut self, is_wrong: bool) -> Self {
        self.state.is_wrong = is_wrong;
        self
    }

    /// One that is told at once when it changes.
    pub(crate) const fn live(mut self) -> Self {
        self.state.is_live = true;
        self
    }

    pub(crate) const fn secret(mut self, is_secret: bool) -> Self {
        self.state.is_secret = is_secret;
        self
    }

    /// The one at `index` of `count`.
    pub(crate) const fn placed(mut self, index: usize, count: usize) -> Self {
        self.place = Some((index + 1, count));
        self
    }

    /// The same with both in one.
    pub(crate) const fn placed_as(self, (index, count): (usize, usize)) -> Self {
        self.placed(index, count)
    }

    /// One of level `level`, counted from zero.
    pub(crate) const fn deep(mut self, level: usize) -> Self {
        self.level = Some(level + 1);
        self
    }

    #[inline(never)]
    pub(crate) fn with(mut self, parts: impl IntoIterator<Item = Self>) -> Self {
        self.parts.extend(parts);
        self
    }

    /// Whether what it says beside its name belongs to that, as in a row of a list.
    const fn is_row(&self) -> bool {
        matches!(self.role, Role::Tab | Role::TreeItem | Role::ListItem)
    }

    /// Its name as it is read aloud: of a row with all that stands in it, and otherwise with
    /// the value, where the systems have no place of their own for one.
    #[must_use]
    pub fn spoken(&self) -> String {
        let (value, about) = match self.role {
            _ if self.is_row() => (self.value.as_str(), self.about.as_str()),
            Role::Label | Role::Heading | Role::Button | Role::Toggle => (self.value.as_str(), ""),
            _ => ("", ""),
        };
        let words = [self.name.as_str(), value, about];
        let words = words.into_iter().filter(|word| !word.is_empty());
        words.collect::<Vec<_>>().join(", ")
    }

    /// What there is to say of it beside its name; nothing where that says it already.
    #[must_use]
    pub fn help(&self) -> &str {
        if self.is_row() { "" } else { &self.about }
    }

    /// Whether a program can put a text into it as a whole: into a field of one line or as
    /// a number.
    #[must_use]
    pub fn is_written(&self) -> bool {
        let is_short = |text: &Text| !text.has_lines && !text.is_fixed;
        match self.role {
            Role::Number => !self.state.is_disabled,
            Role::Field => self.text.as_deref().is_some_and(is_short),
            _ => false,
        }
    }

    /// Moves it and its parts.
    pub(crate) fn shift(&mut self, by: (f32, f32)) {
        let (x, y) = by;
        self.rect.x += x;
        self.rect.y += y;
        if let Some(at) = &mut self.opens_at {
            *at = (at.0 + x, at.1 + y);
        }
        for row in self.text.iter_mut().flat_map(|text| &mut text.rows) {
            row.rect.x += x;
            row.rect.y += y;
            row.stops.iter_mut().for_each(|(_, left)| *left += x);
        }
        self.parts.iter_mut().for_each(|part| part.shift(by));
    }

    /// Gives it the place `rank` among the parts of the window, unless it has one.
    pub(crate) const fn rank_as(&mut self, rank: u8) {
        if self.rank == 0 {
            self.rank = rank;
        }
    }

    /// Whether it or one of its parts has the keys.
    fn has_keys(&self) -> bool {
        self.state.has_keys || self.parts.iter().any(Self::has_keys)
    }

    pub(crate) fn lose_keys(&mut self) {
        self.state.has_keys = false;
        self.parts.iter_mut().for_each(Self::lose_keys);
    }

    /// Cuts it and its parts at the edges of `clip`; returns whether anything of it shows.
    pub(crate) fn cut(&mut self, clip: Rect) -> bool {
        let Some(rect) = common(self.rect, clip) else {
            return false;
        };
        self.rect = rect;
        self.parts.retain_mut(|part| part.cut(clip));
        true
    }
}

/// Puts parts into the order in which they are read: by the part of the window that they
/// belong to, and in it from the top down and from the left to the right. They are drawn
/// nearly in that order, so that each has few steps to its place. `part` finds the part in
/// what is ordered.
pub(crate) fn put_in_order<T>(all: &mut [T], part: impl Fn(&T) -> &Part) {
    let is_before = |one: &Part, other: &Part| {
        let by_rank = one.rank.cmp(&other.rank);
        let by_row = by_rank.then_with(|| one.rect.y.total_cmp(&other.rect.y));
        let order = by_row.then_with(|| one.rect.x.total_cmp(&other.rect.x));
        order.is_lt()
    };
    for index in 1..all.len() {
        let mut place = index;
        while place > 0 && is_before(part(&all[place]), part(&all[place - 1])) {
            all.swap(place - 1, place);
            place -= 1;
        }
    }
}

/// The smallest rectangle around both.
pub(crate) fn around(one: Rect, other: Rect) -> Rect {
    let (left, top) = (one.x.min(other.x), one.y.min(other.y));
    let right = (one.x + one.width).max(other.x + other.width);
    let bottom = (one.y + one.height).max(other.y + other.height);
    Rect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    }
}

/// What both `one` and `other` cover.
fn common(one: Rect, other: Rect) -> Option<Rect> {
    let (left, top) = (one.x.max(other.x), one.y.max(other.y));
    let right = (one.x + one.width).min(other.x + other.width);
    let bottom = (one.y + one.height).min(other.y + other.height);
    (right > left && bottom > top).then_some(Rect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    })
}
