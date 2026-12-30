//! Plain text, which is not coloured.

use super::definition::Definition;
use crate::icons::{Drawing, TEXT};
use crate::outline::Style;

pub(super) const DEFINITION: Definition = Definition {
    id: "plain",
    name: "Plain Text",
    german: "Reiner Text",
    extensions: &["txt", "text", "log"],
    is_prose: true,
    outline: Style::None,
    icon: Drawing::Parts(TEXT),
    ..Definition::NEW
};
