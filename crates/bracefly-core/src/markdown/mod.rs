//! Markdown as what it says: its headings, paragraphs, lists, tables and code, each
//! with the lines of the text that it stands on.
//!
//! It goes by CommonMark 0.31 with what GitHub adds to it: tables, tasks, struck
//! texts, addresses that are links by themselves, and the five kinds of notes. Of
//! HTML counts what READMEs are full of, such as pictures, breaks, links and what
//! stands in the middle; of all other tags only the text shows ([`html`]). Comments
//! and the front matter do not show.
//!
//! Nothing here asks for a file: a picture is the path that the text names.

/// The most columns that a table has.
const COLUMNS: usize = 128;

mod blocks;
mod entities;
mod html;
mod inline;
#[cfg(test)]
mod tests;

use std::ops::Range;
use std::sync::Arc;

use crate::lang::Language;

pub(crate) use blocks::read;

/// How letters look, as a set of what is out of the ordinary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Look(u8);

impl Look {
    pub(crate) const PLAIN: Self = Self(0);
    pub(crate) const BOLD: Self = Self(1);
    pub(crate) const ITALIC: Self = Self(2);
    pub(crate) const STRUCK: Self = Self(4);
    pub(crate) const CODE: Self = Self(8);
    /// The name of a key.
    pub(crate) const KEY: Self = Self(16);

    pub(crate) const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub(crate) const fn has(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

/// Where a press on something leads: an address or a path as the text has it.
pub(crate) type Target = Arc<str>;

/// Letters in one look.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Run {
    pub(crate) text: String,
    pub(crate) look: Look,
    pub(crate) link: Option<Target>,
}

/// How long a side of a picture is to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Length {
    /// So many pixels at 100 %.
    Pixels(u32),
    /// So many hundredths of the width that there is.
    Percent(u32),
}

/// A picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Picture {
    /// Its path or its address.
    pub(crate) source: Target,
    /// The one that takes its place while everything is dark.
    pub(crate) dark: Option<Target>,
    /// What stands there when it does not show.
    pub(crate) name: String,
    pub(crate) width: Option<Length>,
    pub(crate) height: Option<Length>,
    pub(crate) link: Option<Target>,
}

/// A part of a running text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Run(Run),
    /// What follows begins in a new row.
    Break,
    Picture(Picture),
}

/// On which side a text stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// Something that stands below what comes before it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Block {
    /// The lines that it stands on, counted from zero.
    pub(crate) lines: Range<usize>,
    pub(crate) kind: Kind,
}

/// What a block is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A heading with its level, from one to six.
    Heading(u8, Align, Vec<Part>),
    Paragraph(Align, Vec<Part>),
    /// Code, whose first line stands on the line `first`.
    Code {
        language: Language,
        text: String,
        first: usize,
    },
    Quote(Option<Alert>, Vec<Block>),
    List {
        /// The number of its first entry; none for one with bullets.
        start: Option<u64>,
        /// Whether its entries follow each other without room between them.
        is_tight: bool,
        items: Vec<Item>,
    },
    Table {
        columns: usize,
        /// Whether its first row is the head.
        has_head: bool,
        rows: Vec<Row>,
    },
    Rule,
}

/// An entry of a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Item {
    pub(crate) lines: Range<usize>,
    /// Whether it is done, when it is a task.
    pub(crate) task: Option<bool>,
    pub(crate) blocks: Vec<Block>,
}

/// A row of a table, which can have fewer cells than the table has columns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) line: usize,
    /// What stands in each: in Markdown a single paragraph, in HTML anything.
    pub(crate) cells: Vec<Vec<Block>>,
}

/// What kind of a note a quote is, which GitHub shows with a colour and a title.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Alert {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl Alert {
    /// The one that `[!NOTE]` and its kin at the start of a quote name.
    fn named(line: &str) -> Option<Self> {
        let name = line.trim().strip_prefix("[!")?.strip_suffix(']')?;
        let all = [
            ("note", Self::Note),
            ("tip", Self::Tip),
            ("important", Self::Important),
            ("warning", Self::Warning),
            ("caution", Self::Caution),
        ];
        let mut all = all.into_iter();
        let found = all.find(|(own, _)| name.eq_ignore_ascii_case(own));
        found.map(|(_, note)| note)
    }
}

/// The line of `text` on which a tag of HTML has the name `name`, to which links lead
/// as to a heading.
pub(crate) fn line_of(text: &str, name: &str) -> Option<usize> {
    let mut reader = html::Reader::default();
    let mut at = 0;
    while let Some(next) = text[at..].find('<') {
        at += next;
        let (markup, end) = match reader.at_start(&text[at..]) {
            Some((markup, end)) => (Some(markup), end),
            None => (None, 1),
        };
        if let Some(html::Markup::Begin(tag)) = markup
            && tag.is_named(name)
        {
            return Some(text[..at].matches('\n').count());
        }
        at += end;
    }
    None
}

/// The letters of `parts` without their looks.
pub(crate) fn plain(parts: &[Part]) -> String {
    let mut text = String::new();
    for part in parts {
        match part {
            Part::Run(run) => text.push_str(&run.text),
            Part::Break => text.push(' '),
            Part::Picture(picture) => text.push_str(&picture.name),
        }
    }
    text
}
