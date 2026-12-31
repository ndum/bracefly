//! The blocks of a text in Markdown: quotes, lists and what stands in them, found
//! line by line as CommonMark describes it. A line first goes on with the blocks that
//! are open, then it can begin others, and what is left of it is text.

use std::ops::Range;

use super::html::{self, Page};
use super::inline::{self, References};
use super::{Alert, Align, Block, COLUMNS, Item, Kind, Part, Row};
use crate::lang::Language;

/// The deepest that quotes and lists lie in each other. What is further in is text.
const DEEPEST: usize = 24;
/// The columns of blanks that make a line one of code, and those of a tab.
const CODE: usize = 4;
const TAB: usize = 4;

/// The place of the text itself among the blocks.
const ROOT: usize = 0;

/// The mark of an entry of a list.
#[derive(Clone, Copy, Debug)]
struct Mark {
    /// The bullet, or what stands behind the number.
    sign: u8,
    number: Option<u64>,
    /// How many columns what stands in the entry is indented.
    indent: usize,
}

/// What a block is while the text is read.
#[derive(Clone, Debug)]
enum Held {
    Root,
    Quote,
    List(Mark),
    Item(Mark),
    Heading(u8),
    Rule,
    /// Code between two fences: the sign and how many of it, the indentation of the
    /// first one, and what stands behind it.
    Fenced {
        sign: u8,
        length: usize,
        indent: usize,
        about: String,
    },
    /// Code by its indentation.
    Indented,
    /// HTML, by the number of its kind.
    Html(u8),
    Paragraph,
    Table(Vec<Align>),
}

#[derive(Debug)]
struct Node {
    held: Held,
    parent: usize,
    /// How many lie around it.
    depth: usize,
    children: Vec<usize>,
    /// The lines from its first one to the one behind the last that has something
    /// of it.
    lines: Range<usize>,
    is_open: bool,
    /// Its lines, each with a line break at its end.
    text: String,
}

/// Whether a line goes on with a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Goes {
    On,
    Not,
    /// The line was its end.
    Ended,
}

/// What reads the blocks.
struct Reader<'t> {
    nodes: Vec<Node>,
    /// The innermost open block.
    tip: usize,
    /// The one that the line goes on with, and whether that is the innermost one or
    /// the others have been closed.
    matched: usize,
    is_settled: bool,
    line: &'t str,
    number: usize,
    /// How far it is read, in bytes and in columns, and whether a tab is read in
    /// part.
    at: usize,
    column: usize,
    is_in_tab: bool,
    /// Where its next letter stands, and how many columns lie before that.
    next: usize,
    next_column: usize,
    indent: usize,
    is_blank: bool,
    references: References,
}

/// The blocks of `text`.
pub(crate) fn read(text: &str) -> Vec<Block> {
    let mut reader = Reader {
        nodes: vec![Node {
            held: Held::Root,
            parent: ROOT,
            depth: 0,
            children: Vec::new(),
            lines: 0..0,
            is_open: true,
            text: String::new(),
        }],
        tip: ROOT,
        matched: ROOT,
        is_settled: true,
        line: "",
        number: 0,
        at: 0,
        column: 0,
        is_in_tab: false,
        next: 0,
        next_column: 0,
        indent: 0,
        is_blank: true,
        references: References::new(),
    };
    let skipped = front_matter(text);
    for (number, line) in text.split('\n').enumerate().skip(skipped) {
        reader.number = number;
        reader.take(line.strip_suffix('\r').unwrap_or(line));
    }
    while reader.tip != ROOT {
        reader.close(reader.tip);
    }
    reader.blocks_in(ROOT)
}

/// How many lines the front matter has at the start of `text`, with its fences. What
/// stands right behind the first one has to look like it, because `---` is a line
/// across the page as well.
fn front_matter(text: &str) -> usize {
    let mut lines = text.split('\n').map(str::trim_end);
    let first = lines.next().unwrap_or_default();
    let sign = match first {
        "---" => ':',
        "+++" => '=',
        _ => return 0,
    };
    let mut behind = lines.clone().skip_while(|line| line.starts_with('#'));
    let own = behind.next().unwrap_or_default();
    let is_in_name = |own: char| own.is_alphanumeric() || "_-.\"'".contains(own);
    let rest = own.trim_start_matches(is_in_name);
    let has_name = rest.len() < own.len() && rest.trim_start().starts_with(sign);
    if !(has_name || sign == '=' && own.starts_with('[')) {
        return 0;
    }
    let is_end = |line: &str| line == first || (first == "---" && line == "...");
    lines.position(is_end).map_or(0, |place| place + 2)
}

impl<'t> Reader<'t> {
    /// Looks where the next letter of the line stands.
    fn look(&mut self) {
        let (mut at, mut column) = (self.at, self.column);
        let bytes = self.line.as_bytes();
        while let Some(own) = bytes.get(at) {
            match own {
                b' ' => column += 1,
                b'\t' => column += TAB - column % TAB,
                _ => break,
            }
            at += 1;
        }
        self.is_blank = at == bytes.len();
        (self.next, self.next_column) = (at, column);
        self.indent = column - self.column;
    }

    /// Reads on by `count` columns, of a tab a part where it has more.
    fn advance(&mut self, count: usize) {
        let mut count = count;
        while count > 0
            && let Some(own) = self.line.as_bytes().get(self.at)
        {
            let width = if *own == b'\t' {
                TAB - self.column % TAB
            } else {
                1
            };
            self.is_in_tab = width > count;
            self.column += width.min(count);
            self.at += usize::from(!self.is_in_tab);
            count -= width.min(count);
        }
    }

    /// Reads up to the next letter.
    const fn skip_blanks(&mut self) {
        (self.at, self.column) = (self.next, self.next_column);
        self.is_in_tab = false;
        self.indent = 0;
    }

    /// Reads all of the line.
    const fn skip_line(&mut self) {
        self.at = self.line.len();
        self.is_in_tab = false;
    }

    /// What of the line is left from its next letter on.
    fn rest(&self) -> &'t str {
        &self.line[self.next..]
    }

    /// Notes that the line has something of `node`.
    fn touch(&mut self, node: usize) {
        let mut node = node;
        loop {
            self.nodes[node].lines.end = self.number + 1;
            if node == ROOT {
                return;
            }
            node = self.nodes[node].parent;
        }
    }

    /// Ends `node`, and with it a paragraph gives its definitions away.
    fn close(&mut self, node: usize) {
        self.nodes[node].is_open = false;
        self.tip = self.nodes[node].parent;
        if matches!(self.nodes[node].held, Held::Paragraph) {
            self.take_references(node);
        }
    }

    /// Ends the blocks that the line does not go on with.
    fn settle(&mut self) {
        if !self.is_settled {
            while self.tip != self.matched {
                self.close(self.tip);
            }
            self.is_settled = true;
        }
    }

    /// Begins a block in the innermost one that can hold it.
    fn add(&mut self, held: Held) -> usize {
        self.settle();
        let is_item = matches!(held, Held::Item(_));
        while !match self.nodes[self.tip].held {
            Held::Root | Held::Quote | Held::Item(_) => !is_item,
            Held::List(_) => is_item,
            _ => false,
        } {
            self.close(self.tip);
        }
        let index = self.nodes.len();
        self.nodes.push(Node {
            held,
            parent: self.tip,
            depth: self.nodes[self.tip].depth + 1,
            children: Vec::new(),
            lines: self.number..self.number + 1,
            is_open: true,
            text: String::new(),
        });
        self.nodes[self.tip].children.push(index);
        self.tip = index;
        self.touch(index);
        index
    }

    /// Adds what is left of the line to the text of `node`.
    fn add_line(&mut self, node: usize) {
        let text = &mut self.nodes[node].text;
        if self.is_in_tab {
            // The columns of the tab that are not read yet.
            text.extend(std::iter::repeat_n(' ', TAB - self.column % TAB));
            self.at += 1;
        }
        text.push_str(&self.line[self.at..]);
        text.push('\n');
        if !self.is_blank {
            self.touch(node);
        }
    }

    /// Reads a line.
    fn take(&mut self, line: &'t str) {
        self.line = line;
        (self.at, self.column, self.is_in_tab) = (0, 0, false);
        let mut container = ROOT;
        while let Some(child) = self.nodes[container].children.last().copied()
            && self.nodes[child].is_open
        {
            self.look();
            match self.goes_on(child) {
                Goes::On => container = child,
                Goes::Not => break,
                Goes::Ended => {
                    self.touch(child);
                    self.close(child);
                    return;
                }
            }
        }
        self.matched = container;
        self.is_settled = container == self.tip;
        let mut takes_text = matches!(
            self.nodes[container].held,
            Held::Fenced { .. } | Held::Indented | Held::Html(_)
        );
        while !takes_text {
            self.look();
            let Some((begun, is_leaf)) = self.begin(container) else {
                self.skip_blanks();
                break;
            };
            (container, takes_text) = (begun, is_leaf);
        }
        let is_left = self.at < line.len() && !self.is_blank;
        if !self.is_settled
            && !self.is_blank
            && matches!(self.nodes[self.tip].held, Held::Paragraph)
        {
            // A paragraph goes on without the marks of what is around it.
            self.add_line(self.tip);
            return;
        }
        self.settle();
        match self.nodes[container].held {
            Held::Fenced { .. } if self.nodes[container].lines.start == self.number => {}
            Held::Fenced { .. } | Held::Indented | Held::Paragraph => self.add_line(container),
            Held::Html(kind) => {
                let raw = &line[self.at.min(line.len())..];
                self.add_line(container);
                if ends_html(kind, raw) {
                    self.close(container);
                }
            }
            Held::Table(_) if is_left => self.add_line(container),
            _ if is_left => {
                let paragraph = self.add(Held::Paragraph);
                self.add_line(paragraph);
            }
            _ => {}
        }
    }

    /// Whether the line goes on with the open block `node`; reads its mark.
    fn goes_on(&mut self, node: usize) -> Goes {
        let is_near = self.indent < CODE;
        let goes = match self.nodes[node].held {
            Held::Root | Held::List(_) => true,
            Held::Quote => {
                let is_one = is_near && self.rest().starts_with('>');
                if is_one {
                    self.pass_quote();
                }
                is_one
            }
            Held::Item(mark) => {
                if self.is_blank {
                    self.skip_blanks();
                    // An entry that begins with an empty line ends with a second one.
                    !self.nodes[node].children.is_empty()
                } else if self.indent >= mark.indent {
                    self.advance(mark.indent);
                    true
                } else {
                    false
                }
            }
            Held::Heading(_) | Held::Rule => false,
            Held::Fenced {
                sign,
                length,
                indent,
                ..
            } => {
                let rest = self.rest();
                let count = rest.bytes().take_while(|own| *own == sign).count();
                if is_near && count >= length && rest[count..].trim().is_empty() {
                    return Goes::Ended;
                }
                // The code is as far to the left as its fence.
                self.advance(indent.min(self.indent));
                true
            }
            Held::Indented => {
                if self.is_blank {
                    self.advance(CODE.min(self.indent));
                } else if !is_near {
                    self.advance(CODE);
                }
                self.is_blank || !is_near
            }
            Held::Html(kind) => !(self.is_blank && kind >= 6),
            Held::Paragraph | Held::Table(_) => !self.is_blank,
        };
        if goes { Goes::On } else { Goes::Not }
    }

    /// Reads the mark of a quote and the blank that belongs to it.
    fn pass_quote(&mut self) {
        self.skip_blanks();
        self.advance(1);
        if matches!(self.line.as_bytes().get(self.at), Some(b' ' | b'\t')) {
            self.advance(1);
        }
    }

    /// The block that the rest of the line begins in `container`, and whether that
    /// takes the rest as its text.
    fn begin(&mut self, container: usize) -> Option<(usize, bool)> {
        if self.is_blank {
            return None;
        }
        let rest = self.rest();
        let is_in_paragraph = matches!(self.nodes[container].held, Held::Paragraph);
        if self.indent >= CODE {
            let is_in_text = matches!(self.nodes[self.tip].held, Held::Paragraph)
                || matches!(self.nodes[container].held, Held::Table(_));
            if is_in_text {
                return None;
            }
            self.advance(CODE);
            return Some((self.add(Held::Indented), true));
        }
        let has_room = self.nodes[container].depth < DEEPEST;
        let first = rest.as_bytes()[0];
        if first == b'>' && has_room {
            self.settle();
            self.pass_quote();
            return Some((self.add(Held::Quote), false));
        }
        if first == b'#'
            && let Some((level, text)) = heading(rest)
        {
            let node = self.add(Held::Heading(level));
            self.nodes[node].text.push_str(text);
            self.skip_line();
            return Some((node, true));
        }
        if matches!(first, b'`' | b'~')
            && let Some(held) = fence(rest, self.indent)
        {
            let node = self.add(held);
            self.skip_line();
            return Some((node, true));
        }
        if first == b'<'
            && let Some(kind) = html_kind(rest)
        {
            // A tag alone on its line ends no paragraph.
            let is_in_text = is_in_paragraph
                || !self.is_settled && matches!(self.nodes[self.tip].held, Held::Paragraph);
            if kind < 7 || !is_in_text {
                return Some((self.add(Held::Html(kind)), true));
            }
        }
        if is_in_paragraph && let Some(level) = underline(rest) {
            self.settle();
            self.take_references(container);
            if !self.nodes[container].text.is_empty() {
                self.nodes[container].held = Held::Heading(level);
                self.touch(container);
                self.skip_line();
                return Some((container, true));
            }
        }
        if is_rule(rest) {
            let node = self.add(Held::Rule);
            self.skip_line();
            return Some((node, true));
        }
        if has_room && let Some(mark) = self.mark(is_in_paragraph) {
            self.settle();
            let same =
                |own: &Mark| (own.sign, own.number.is_some()) == (mark.sign, mark.number.is_some());
            let is_there = matches!(&self.nodes[self.tip].held, Held::List(own) if same(own));
            if !is_there {
                self.add(Held::List(mark));
            }
            return Some((self.add(Held::Item(mark)), false));
        }
        if is_in_paragraph && let Some(table) = self.table(container, rest) {
            self.skip_line();
            return Some((table, true));
        }
        None
    }

    /// Reads the mark of an entry of a list. In the middle of a paragraph only one
    /// with text counts, and of the numbers the one.
    fn mark(&mut self, is_in_paragraph: bool) -> Option<Mark> {
        let rest = self.rest();
        let first = rest.as_bytes()[0];
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let (sign, number, length) = if matches!(first, b'-' | b'+' | b'*') {
            (first, None, 1)
        } else {
            let sign = *rest.as_bytes().get(digits)?;
            if !(1..=9).contains(&digits) || !matches!(sign, b'.' | b')') {
                return None;
            }
            (sign, rest[..digits].parse().ok(), digits + 1)
        };
        let behind = &rest[length..];
        if !(behind.is_empty() || behind.starts_with([' ', '\t'])) {
            return None;
        }
        let is_empty = behind.trim_matches([' ', '\t']).is_empty();
        if is_in_paragraph && (is_empty || number.is_some_and(|number| number != 1)) {
            return None;
        }
        let outside = self.indent;
        self.skip_blanks();
        self.advance(length);
        let start = (self.at, self.column, self.is_in_tab);
        self.look();
        let blanks = self.indent;
        // More than four are the indentation of code in the entry.
        let blanks = if is_empty || blanks > CODE { 1 } else { blanks };
        (self.at, self.column, self.is_in_tab) = start;
        self.advance(blanks);
        Some(Mark {
            sign,
            number,
            indent: outside + length + blanks,
        })
    }

    /// The table that the row of dashes `rest` makes of the last line of the
    /// paragraph `node`.
    fn table(&mut self, node: usize, rest: &str) -> Option<usize> {
        let aligns = aligns(rest)?;
        let text = &self.nodes[node].text;
        let text = text.strip_suffix('\n').unwrap_or(text);
        let start = text.rfind('\n').map_or(0, |at| at + 1);
        let head = text[start..].to_owned();
        let has_bars = head.contains('|') || rest.contains('|');
        if !has_bars || cells(&head).len() != aligns.len() {
            return None;
        }
        self.settle();
        self.nodes[node].text.truncate(start);
        let first = self.number - 1;
        let table = if start == 0 {
            self.nodes[node].held = Held::Table(aligns);
            node
        } else {
            // What stands before it stays a paragraph.
            self.nodes[node].lines.end = first;
            self.close(node);
            let table = self.add(Held::Table(aligns));
            self.nodes[table].lines.start = first;
            table
        };
        let text = &mut self.nodes[table].text;
        text.push_str(&head);
        text.push('\n');
        self.touch(table);
        Some(table)
    }

    /// Takes the definitions of addresses off the start of the paragraph `node`.
    fn take_references(&mut self, node: usize) {
        let own = &mut self.nodes[node];
        let mut at = 0;
        while own.text[at..].starts_with('[')
            && let Some((name, target, length)) = inline::reference_at(&own.text[at..])
        {
            // Of several with one name the first one counts.
            self.references.entry(name).or_insert(target);
            at += length;
        }
        own.lines.start += own.text[..at].matches('\n').count();
        own.text.drain(..at);
    }

    /// The blocks in `node`, as they come out.
    fn blocks_in(&self, node: usize) -> Vec<Block> {
        let mut page = Page::new();
        for child in &self.nodes[node].children {
            self.add_block(*child, &mut page);
        }
        page.finish()
    }

    fn parts(&self, text: &str) -> Vec<Part> {
        inline::parts(text.trim_end(), &self.references)
    }

    /// Adds what `node` is to `page`.
    fn add_block(&self, node: usize, page: &mut Page) {
        let own = &self.nodes[node];
        let kind = match &own.held {
            Held::Root | Held::Item(_) => return,
            Held::Quote => {
                let (note, first) = self.note(node);
                let mut inner = self.blocks_in(node);
                if note.is_some() {
                    // Its first line said what it is.
                    if let Some(block) = inner.first_mut() {
                        block.lines.start += 1;
                        if let Kind::Paragraph(_, parts) = &mut block.kind {
                            *parts = self.parts(first);
                        }
                    }
                    inner.retain(|block| {
                        !matches!(&block.kind, Kind::Paragraph(_, parts) if parts.is_empty())
                    });
                }
                Kind::Quote(note, inner)
            }
            Held::List(mark) => self.list(node, mark.number),
            Held::Heading(level) => {
                Kind::Heading(*level, Align::Left, self.parts(own.text.trim_start()))
            }
            Held::Rule => Kind::Rule,
            Held::Fenced { about, .. } => Kind::Code {
                language: Language::from_fence(about).unwrap_or(Language::PlainText),
                text: own.text.strip_suffix('\n').unwrap_or(&own.text).to_owned(),
                first: own.lines.start + 1,
            },
            Held::Indented => Kind::Code {
                language: Language::PlainText,
                text: own.text.trim_end_matches(['\n', ' ', '\t']).to_owned(),
                first: own.lines.start,
            },
            Held::Html(_) => {
                page.read(own.text.trim_end_matches('\n'), own.lines.start);
                return;
            }
            Held::Paragraph => {
                let parts = self.parts(&own.text);
                if parts.is_empty() {
                    return;
                }
                Kind::Paragraph(Align::Left, parts)
            }
            Held::Table(aligns) => self.rows(node, aligns),
        };
        page.add(Block {
            lines: own.lines.clone(),
            kind,
        });
    }

    /// The kind of the note that the quote `node` is, and the text of its first
    /// paragraph without the line that says so.
    fn note(&self, node: usize) -> (Option<Alert>, &str) {
        let first = self.nodes[node].children.first();
        let first = first.map(|child| &self.nodes[*child]);
        let Some(first) = first.filter(|own| matches!(own.held, Held::Paragraph)) else {
            return (None, "");
        };
        let (line, rest) = first.text.split_once('\n').unwrap_or_default();
        (Alert::named(line), rest)
    }

    /// The list `node`, whose first number is `start`.
    fn list(&self, node: usize, start: Option<u64>) -> Kind {
        let children = &self.nodes[node].children;
        let lines = |node: &usize| &self.nodes[*node].lines;
        // Where a blank line parts two entries or two blocks of one, all of them have
        // room between them.
        let is_parted = |nodes: &[usize]| {
            let mut pairs = nodes.windows(2);
            pairs.any(|pair| lines(&pair[0]).end < lines(&pair[1]).start)
        };
        let mut inner = children.iter().map(|item| &self.nodes[*item].children);
        let is_tight = !is_parted(children) && !inner.any(|own| is_parted(own));
        let items = children.iter().map(|item| self.item(*item));
        Kind::List {
            start,
            is_tight,
            items: items.collect(),
        }
    }

    /// The entry `node` of a list, which is a task when a box stands at its start.
    fn item(&self, node: usize) -> Item {
        let mut blocks = self.blocks_in(node);
        let first = self.nodes[node].children.first();
        let first = first.map(|child| &self.nodes[*child]);
        let first = first.filter(|own| matches!(own.held, Held::Paragraph));
        let task = first.and_then(|own| {
            let boxes = [("[ ]", false), ("[x]", true), ("[X]", true)];
            let mut boxes = boxes.into_iter();
            let (task, is_done) = boxes.find(|(task, _)| own.text.starts_with(task))?;
            let rest = &own.text[task.len()..];
            rest.starts_with([' ', '\t']).then_some((rest, is_done))
        });
        if let Some((rest, _)) = task
            && let Some(Block {
                kind: Kind::Paragraph(_, parts),
                ..
            }) = blocks.first_mut()
        {
            *parts = self.parts(rest.trim_start());
        }
        Item {
            lines: self.nodes[node].lines.clone(),
            task: task.map(|(_, is_done)| is_done),
            blocks,
        }
    }

    /// The table `node`.
    fn rows(&self, node: usize, aligns: &[Align]) -> Kind {
        let own = &self.nodes[node];
        let rows = own.text.lines().enumerate().map(|(index, text)| {
            // The row of dashes stands between the head and the others.
            let line = own.lines.start + index + usize::from(index > 0);
            let cell = |(text, align): (&String, &Align)| {
                vec![Block {
                    lines: line..line + 1,
                    kind: Kind::Paragraph(*align, self.parts(text)),
                }]
            };
            // More cells than the head has do not show.
            let cells = cells(text).iter().zip(aligns).map(cell).collect();
            Row { line, cells }
        });
        Kind::Table {
            columns: aligns.len(),
            has_head: true,
            rows: rows.collect(),
        }
    }
}

/// The level and the text of the heading that `line` is.
fn heading(line: &str) -> Option<(u8, &str)> {
    let level = line.bytes().take_while(|own| *own == b'#').count();
    let rest = &line[level..];
    if level > 6 || !(rest.is_empty() || rest.starts_with([' ', '\t'])) {
        return None;
    }
    let text = rest.trim_matches([' ', '\t']);
    // Signs at its end belong to it only without a blank before them.
    let without = text.trim_end_matches('#');
    let is_end = without.is_empty() || without.ends_with([' ', '\t']);
    let text = if is_end { without.trim_end() } else { text };
    Some((u8::try_from(level).ok()?, text))
}

/// The level of the heading that `line` makes of the paragraph before it.
fn underline(line: &str) -> Option<u8> {
    let line = line.trim_end_matches([' ', '\t']);
    let is_of = |sign: u8| line.bytes().all(|own| own == sign);
    match line.as_bytes().first()? {
        b'=' if is_of(b'=') => Some(1),
        b'-' if is_of(b'-') => Some(2),
        _ => None,
    }
}

/// Whether `line` is a line across the page.
fn is_rule(line: &str) -> bool {
    let first = line.as_bytes()[0];
    let mut signs = line.bytes().filter(|own| !matches!(own, b' ' | b'\t'));
    matches!(first, b'-' | b'_' | b'*')
        && line.bytes().filter(|own| *own == first).count() >= 3
        && signs.all(|own| own == first)
}

/// The code that the fence `line` begins, which is indented by `indent`.
fn fence(line: &str, indent: usize) -> Option<Held> {
    let sign = line.as_bytes()[0];
    let length = line.bytes().take_while(|own| *own == sign).count();
    let about = line[length..].trim();
    if length < 3 || (sign == b'`' && about.contains('`')) {
        return None;
    }
    Some(Held::Fenced {
        sign,
        length,
        indent,
        about: about.to_owned(),
    })
}

/// The tags whose text is no Markdown at all, up to their end.
const RAW: [&str; 4] = ["pre", "script", "style", "textarea"];

/// The number of the kind of HTML that `line` begins, by the list in CommonMark.
fn html_kind(line: &str) -> Option<u8> {
    let inner = line.strip_prefix('<')?;
    let is_end = |own: char| !own.is_ascii_alphanumeric();
    let name = inner.strip_prefix('/').unwrap_or(inner);
    let behind = name.find(is_end).unwrap_or(name.len());
    let (name, behind) = name.split_at(behind);
    let name = name.to_ascii_lowercase();
    let ends = behind.is_empty() || behind.starts_with([' ', '\t', '>']);
    if RAW.contains(&name.as_str()) && ends && !inner.starts_with('/') {
        return Some(1);
    }
    for (begin, kind) in [("!--", 2), ("?", 3), ("![CDATA[", 5)] {
        if inner.starts_with(begin) {
            return Some(kind);
        }
    }
    if let Some(rest) = inner.strip_prefix('!') {
        let is_one = rest.starts_with(|own: char| own.is_ascii_alphabetic());
        return is_one.then_some(4);
    }
    if html::is_of_page(&name) && (ends || behind.starts_with("/>")) {
        return Some(6);
    }
    let (_, end) = html::Reader::default().at_start(line)?;
    line[end..].trim().is_empty().then_some(7)
}

/// Whether HTML of `kind` ends with the line `line`.
fn ends_html(kind: u8, line: &str) -> bool {
    match kind {
        1 => {
            let line = line.to_ascii_lowercase();
            { RAW.iter() }.any(|name| line.contains(&format!("</{name}>")))
        }
        2 => line.contains("-->"),
        3 => line.contains("?>"),
        4 => line.contains('>'),
        5 => line.contains("]]>"),
        _ => false,
    }
}

/// The sides of the columns that the row of dashes `line` gives.
fn aligns(line: &str) -> Option<Vec<Align>> {
    let is_one = |own: u8| matches!(own, b'|' | b'-' | b':' | b' ' | b'\t');
    if !line.bytes().all(is_one) {
        return None;
    }
    let cells = cells(line);
    let aligns: Option<Vec<Align>> = { cells.iter() }
        .map(|cell| {
            let (left, right) = (cell.starts_with(':'), cell.ends_with(':'));
            let dashes = cell.trim_matches(':');
            let is_whole = !dashes.is_empty() && dashes.bytes().all(|own| own == b'-');
            is_whole.then_some(match (left, right) {
                (true, true) => Align::Center,
                (false, true) => Align::Right,
                _ => Align::Left,
            })
        })
        .collect();
    aligns.filter(|own| (1..=COLUMNS).contains(&own.len()))
}

/// The texts of the cells of the row `line`, whose bars are not a part of them.
fn cells(line: &str) -> Vec<String> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let mut cells = vec![String::new()];
    let mut signs = line.chars().peekable();
    while let Some(own) = signs.next() {
        match own {
            '\\' if signs.peek() == Some(&'|') => {
                signs.next();
                if let Some(cell) = cells.last_mut() {
                    cell.push('|');
                }
            }
            // The one at the end of the line ends the last cell.
            '|' if signs.peek().is_none() => {}
            '|' => cells.push(String::new()),
            _ => {
                if let Some(cell) = cells.last_mut() {
                    cell.push(own);
                }
            }
        }
    }
    for cell in &mut cells {
        *cell = cell.trim().to_owned();
    }
    cells
}
