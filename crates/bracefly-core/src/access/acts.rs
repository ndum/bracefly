//! What a screen reader has a part of the window do. It goes the way of the mouse, so that
//! nothing can be done from outside that one cannot do in the window itself.

use super::{Node, Role, Span, Window};
use crate::ui::{Event, Key, Modifiers, MouseAction};

/// Something that a program asks a part to do, by the number of the part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// What a press does with it: a button acts, a row is chosen, a file opens.
    Press(u64),
    /// Choose it among its like, which opens no file.
    Choose(u64),
    /// Open or close it, or tick it.
    Turn(u64),
    /// Raise a number by a step, or lower it.
    Step(u64, bool),
    /// Show its menu.
    Menu(u64),
    /// Give it the keys, where it takes some. A text keeps its cursor.
    Focus(u64),
    /// Put the cursor behind this stretch of its text, which is selected.
    Select(u64, Span),
    /// Put this into a field of one line, in the place of what stands there, or as a number.
    Write(u64, String),
}

impl Act {
    /// The part that is asked.
    #[must_use]
    pub const fn id(&self) -> u64 {
        match self {
            Self::Press(id)
            | Self::Choose(id)
            | Self::Turn(id)
            | Self::Step(id, _)
            | Self::Menu(id)
            | Self::Focus(id)
            | Self::Select(id, _)
            | Self::Write(id, _) => *id,
        }
    }

    /// Where it presses in `window`, and how many times in a row; `None` when the part is
    /// gone or nothing is to be pressed.
    #[must_use]
    pub fn place(&self, window: &Window) -> Option<((f32, f32), u32)> {
        let node = window.node(self.id())?;
        let part = &node.part;
        let (rect, middle) = (part.rect, middle_of(node));
        match self {
            // A file opens with the second press.
            Self::Press(_) if part.role == Role::TreeItem && part.state.is_open.is_none() => {
                Some((middle, 2))
            }
            Self::Press(_) | Self::Choose(_) => Some((middle, 1)),
            Self::Turn(_) => Some((part.opens_at.unwrap_or(middle), 1)),
            Self::Step(_, up) => {
                // The buttons for it are as wide as the number is high, at both its ends.
                let aside = rect.height.min(rect.width) / 2.0;
                let x = if *up {
                    rect.x + rect.width - aside
                } else {
                    rect.x + aside
                };
                Some(((x, middle.1), 1))
            }
            Self::Menu(_) => None,
            // A press on a number has it typed anew.
            Self::Write(..) if part.role == Role::Number => Some((middle, 1)),
            Self::Focus(id) | Self::Select(id, _) | Self::Write(id, _) => {
                let is_there = part.role == Role::Field && window.focus().id != *id;
                is_there.then_some((middle, 1))
            }
        }
    }

    /// The events that do it in `window`, one after the other; none when the part is gone
    /// or there is nothing to do.
    #[must_use]
    pub fn events(&self, window: &Window) -> Vec<Event> {
        let Some(node) = window.node(self.id()) else {
            return Vec::new();
        };
        let mut events = Vec::new();
        if let Some(((x, y), presses)) = self.place(window) {
            for clicks in 1..=presses {
                for action in [MouseAction::Press { clicks }, MouseAction::Release] {
                    events.push(Event::Mouse {
                        action,
                        x,
                        y,
                        modifiers: Modifiers::default(),
                    });
                }
            }
        }
        match self {
            Self::Menu(_) => events.push(Event::ContextMenu(Some(middle_of(node)))),
            Self::Select(_, span) => events.push(Event::Select(*span)),
            Self::Write(_, _) if !node.part.is_written() => events.clear(),
            Self::Write(_, text) if node.part.role == Role::Number => {
                // Its unit is no part of what one types.
                let is_of_number = |own: &char| own.is_ascii_digit() || ".,-".contains(*own);
                let number = text.trim().chars().take_while(is_of_number);
                events.push(Event::Text(number.collect()));
                events.push(key(Key::Enter));
            }
            Self::Write(_, text) => {
                let own = node.part.text.as_ref();
                let end = own.map_or(0, |own| own.content.len_bytes());
                events.push(Event::Select(Span { start: 0, end }));
                events.push(if text.is_empty() {
                    key(Key::Delete)
                } else {
                    Event::Text(text.clone())
                });
            }
            // The press moved the cursor.
            Self::Focus(_) if !events.is_empty() => {
                let text = node.part.text.as_ref();
                let selected = text.and_then(|text| text.selected.last());
                events.extend(selected.map(|&(start, end)| Event::Select(Span { start, end })));
            }
            _ => {}
        }
        events
    }
}

fn key(key: Key) -> Event {
    Event::Key {
        key,
        modifiers: Modifiers::default(),
    }
}

fn middle_of(node: &Node) -> (f32, f32) {
    let rect = node.part.rect;
    (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
}
