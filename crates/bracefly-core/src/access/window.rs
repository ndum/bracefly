//! The parts of a window as one tree, in which each has a number of its own.

use std::hash::{DefaultHasher, Hash, Hasher};

use super::{Part, Role, State, put_in_order};
use crate::frame::{Frame, Rect};

/// A number for `key` that is the same in every frame.
pub(super) fn number_of(key: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    hasher.finish()
}

/// A part in its place in the tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// Its number, which it keeps as long as it is there.
    pub id: u64,
    /// What it is; its own parts are `children`.
    pub part: Part,
    /// The place in the tree of what it is a part of.
    pub parent: Option<usize>,
    /// Those of its own parts.
    pub children: Vec<usize>,
}

/// The window as it was described last.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    /// The window itself first, and each part before its own.
    nodes: Vec<Node>,
    /// The number of each and its place, by the numbers.
    places: Vec<(u64, usize)>,
    /// The parts right below the window from the one that lies above all others down.
    above: Vec<usize>,
    /// What the keys are at: the part that says so or, once one goes through the list
    /// below a field, the row of the list.
    focus: usize,
}

/// A window of which nobody knows more yet than that it is there.
impl Default for Window {
    fn default() -> Self {
        Self::empty(Rect::default())
    }
}

impl Window {
    /// The window in `area` without its parts.
    fn empty(area: Rect) -> Self {
        Self {
            nodes: vec![Node {
                id: 0,
                part: Part::new(Role::Window, "", area),
                parent: None,
                children: Vec::new(),
            }],
            places: vec![(0, 0)],
            above: Vec::new(),
            focus: 0,
        }
    }

    /// The window that `frame` shows, which gives its parts away. `before` is what it was
    /// before.
    #[must_use]
    pub fn of(frame: &mut Frame, area: Rect, before: Option<&Self>) -> Self {
        let (lower, upper) = frame.take_parts();
        let mut own = Self::empty(area);
        let mut lower: Vec<(usize, Part)> = lower.into_iter().enumerate().collect();
        // A box takes the keys, whatever lies below it.
        if upper.iter().any(Part::has_keys) {
            for (_, part) in &mut lower {
                part.lose_keys();
            }
        }
        // They are read as the window is divided, and in each part from the top down.
        put_in_order(&mut lower, |(_, part)| part);
        let mut drawn = Vec::new();
        for (order, part) in lower {
            drawn.push((order, own.nodes.len()));
            own.add(part, 0);
        }
        for part in upper {
            drawn.push((usize::MAX, own.nodes.len()));
            own.add(part, 0);
        }
        drawn.sort_unstable();
        own.above = drawn.into_iter().rev().map(|(_, place)| place).collect();
        own.focus = own.focus_after(before);
        own
    }

    fn add(&mut self, mut part: Part, parent: usize) {
        let parts = std::mem::take(&mut part.parts);
        let key = part.key.take().unwrap_or_else(|| {
            // What says something else every time is known by its place.
            let is_said = matches!(part.role, Role::Label | Role::Heading | Role::Group);
            if is_said {
                number_of(&self.nodes[parent].children.len())
            } else {
                number_of(&part.name)
            }
        });
        let mut id = number_of(&(self.nodes[parent].id, part.role, key));
        let place = self.nodes.len();
        // Of two alike the second one has another number.
        let free = loop {
            match self.place_of(id) {
                Ok(_) => id = number_of(&(id, 1)),
                Err(free) => break free,
            }
        };
        self.places.insert(free, (id, place));
        self.nodes[parent].children.push(place);
        self.nodes.push(Node {
            id,
            part,
            parent: Some(parent),
            children: Vec::new(),
        });
        for own in parts {
            self.add(own, place);
        }
    }

    /// What the keys are at after `before`. In a field with a list below it the keys stay
    /// in the field while one types, and go along with the chosen row once that changes
    /// alone.
    fn focus_after(&self, before: Option<&Self>) -> usize {
        let keys = self.first(|state| state.has_keys).unwrap_or(0);
        let Some(row) = self.first(|state| state.is_active) else {
            return keys;
        };
        let Some(before) = before else {
            return keys;
        };
        let same_field = before.first(|state| state.has_keys);
        let same_field = same_field.is_some_and(|place| {
            let (old, new) = (&before.nodes[place], &self.nodes[keys]);
            old.id == new.id && old.part.text == new.part.text
        });
        let old_row = before.first(|state| state.is_active);
        let old_row = old_row.map(|place| before.nodes[place].id);
        let was_at_row = Some(before.nodes[before.focus].id) == old_row;
        let has_moved = old_row.is_some_and(|old| old != self.nodes[row].id);
        if same_field && (has_moved || was_at_row) {
            row
        } else {
            keys
        }
    }

    /// The first part whose state `is_it`.
    fn first(&self, is_it: impl Fn(&State) -> bool) -> Option<usize> {
        self.nodes.iter().position(|node| is_it(&node.part.state))
    }

    /// The window itself first, and each part before its own.
    #[must_use]
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// The part with the number `id`, if it is still there.
    #[must_use]
    pub fn node(&self, id: u64) -> Option<&Node> {
        let own = self.place_of(id).ok()?;
        Some(&self.nodes[self.places[own].1])
    }

    /// Where the number `id` stands among the numbers, or where it would.
    fn place_of(&self, id: u64) -> Result<usize, usize> {
        self.places.binary_search_by_key(&id, |(own, _)| *own)
    }

    /// What the keys are at, or the window.
    #[must_use]
    pub fn focus(&self) -> &Node {
        &self.nodes[self.focus]
    }

    /// The row of the list below the field with the keys that Enter takes.
    #[must_use]
    pub fn active(&self) -> Option<&Node> {
        let place = self.first(|state| state.is_active)?;
        Some(&self.nodes[place])
    }

    /// The parts of `node`.
    pub fn parts_of(&self, node: &Node) -> impl DoubleEndedIterator<Item = &Node> {
        node.children.iter().map(|place| &self.nodes[*place])
    }

    /// What `node` is a part of.
    #[must_use]
    pub fn parent_of(&self, node: &Node) -> Option<&Node> {
        node.parent.map(|place| &self.nodes[place])
    }

    /// The one behind `node` in what both are parts of, or before it.
    #[must_use]
    pub fn beside(&self, node: &Node, forward: bool) -> Option<&Node> {
        let siblings = &self.parent_of(node)?.children;
        let mut own = siblings.iter();
        let place = own.position(|place| self.nodes[*place].id == node.id)?;
        let next = if forward {
            place + 1
        } else {
            place.checked_sub(1)?
        };
        siblings.get(next).map(|place| &self.nodes[*place])
    }

    /// The smallest part at the point `(x, y)` that lies above all others there.
    #[must_use]
    pub fn at(&self, x: f32, y: f32) -> &Node {
        let is_there = |place: &&usize| {
            let rect = self.nodes[**place].part.rect;
            (rect.x..rect.x + rect.width).contains(&x)
                && (rect.y..rect.y + rect.height).contains(&y)
        };
        let mut own = match self.above.iter().find(is_there) {
            Some(place) => *place,
            None => return &self.nodes[0],
        };
        while let Some(place) = self.nodes[own].children.iter().rev().find(is_there) {
            own = *place;
        }
        &self.nodes[own]
    }
}
