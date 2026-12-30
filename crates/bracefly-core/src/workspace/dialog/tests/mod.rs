//! Tests of the dialogs: what they say, how one goes through them by the keys and with
//! the mouse, and what follows. The servers are played.

mod clone;
mod create;
mod sign_in;

use super::super::describing_tests::described;
use super::super::driven::{Driven, whole_window, window};
use super::Target;
use crate::access::Role;
use crate::ui::{Event, Key, Modifiers};

/// What the open dialog says, a line for each part: a field and a choice with what they
/// hold, a button in brackets, a tick with its box, and `>` before what has the keys.
pub(super) fn said(driven: &mut Driven) -> Vec<String> {
    let told = described(&mut driven.workspace, &whole_window());
    let mut lines = Vec::new();
    for node in told.nodes() {
        let (part, state) = (&node.part, &node.part.state);
        // Among a few words the chosen one has them.
        let mut words = told.parts_of(node);
        let is_choice = part.role == Role::Choice;
        let has_keys = state.has_keys || is_choice && words.any(|own| own.part.state.has_keys);
        let keys = if has_keys { ">" } else { "" };
        let wrong = if state.is_wrong { " (wrong)" } else { "" };
        let line = match part.role {
            Role::Heading | Role::Label => format!("{}{wrong}", part.name),
            Role::Choice => format!("{}: {}", part.name, part.value),
            Role::Field => {
                let text = part.text.as_deref().map(|text| text.content.to_string());
                format!("{}: {}{wrong}", part.name, text.unwrap_or_default())
            }
            Role::Button if state.is_disabled => format!("({})", part.name),
            Role::Button => format!("[{}]", part.name),
            Role::CheckBox if state.is_on == Some(true) => format!("[x] {}", part.name),
            Role::CheckBox => format!("[ ] {}", part.name),
            Role::Picker => format!("{} = {}", part.name, part.value),
            Role::ListItem if part.about.is_empty() => format!("- {}", part.name),
            Role::ListItem => format!("- {}, {}", part.name, part.about),
            _ => continue,
        };
        lines.push(format!("{keys}{line}"));
    }
    lines
}

/// Whether one of the lines of the dialog begins with `text`.
pub(super) fn says(driven: &mut Driven, text: &str) -> bool {
    said(driven).iter().any(|line| line.starts_with(text))
}

/// Presses the middle of `target` with the mouse.
pub(super) fn press(driven: &mut Driven, target: Target) {
    let place = driven.workspace.dialog_place(target, &window());
    let place = place.unwrap_or_else(|| panic!("{target:?} is not there"));
    driven.click(place.x + place.width / 2.0, place.y + place.height / 2.0);
}

/// Goes back to the part before with the keys.
pub(super) fn back(driven: &mut Driven) {
    let modifiers = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    let key = Key::Tab;
    driven.send(&Event::Key { key, modifiers });
}

/// The line of the dialog that has the keys.
pub(super) fn at_keys(driven: &mut Driven) -> String {
    let own = said(driven);
    let line = own.iter().find_map(|line| line.strip_prefix('>'));
    line.expect("something has the keys").to_owned()
}

/// The rows of its list, the chosen one with a star before it.
pub(super) fn listed(driven: &mut Driven) -> Vec<String> {
    let told = described(&mut driven.workspace, &whole_window());
    let list = told
        .nodes()
        .iter()
        .find(|node| node.part.role == Role::List);
    let list = list.expect("there is no list");
    let rows = told.parts_of(list).map(|node| {
        let part = &node.part;
        let star = if part.state.is_active { "*" } else { "" };
        match (part.role, part.about.is_empty()) {
            (Role::Heading, _) => format!("= {} {}", part.name, part.about),
            (Role::Label, _) => format!("({})", part.name),
            (_, true) => format!("{star}{}", part.name),
            (_, false) => format!("{star}{}, {}", part.name, part.about),
        }
    });
    rows.collect()
}

/// Does the tasks that were held back, and hands on what they bring.
pub(super) fn let_go(driven: &mut Driven) {
    for task in driven.platform.held.take().expect("the tasks") {
        if let Some(event) = task() {
            driven.send(&event);
        }
    }
}
