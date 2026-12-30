//! The HTML in a text of Markdown. It is read as far as READMEs use it: pictures,
//! also one for the dark, breaks, links, bold and its kin, headings, lists, tables
//! and quotes, and what stands in the middle. Of any other tag the text in it shows,
//! of scripts and styles nothing. No tag has anything loaded.
//!
//! A blank line ends a stretch of HTML but not the blocks that are open in it: what
//! follows in Markdown stands in that cell or in the middle. So a [`Page`] takes both.

use super::inline::tidied;
use super::{Align, Block, Item, Kind, Length, Look, Part, Picture, Row, Run, Target, entities};
use crate::lang::Language;

/// The deepest that tags count in each other.
const DEEPEST: usize = 48;
/// The highest number that a list begins with, as in Markdown.
const HIGHEST: u64 = 999_999_999;

/// What stands at a `<`.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Markup {
    Begin(Tag),
    End(String),
    /// A comment, an instruction or a declaration, of which nothing shows.
    Nothing,
}

/// A tag that begins something, with its name in small letters.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Tag {
    name: String,
    values: Vec<(String, String)>,
}

impl Tag {
    /// The one of the name `name` that says nothing else.
    fn named(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            values: Vec::new(),
        }
    }

    /// What it says for `name`.
    fn value(&self, name: &str) -> Option<&str> {
        let found = self.values.iter().find(|(own, _)| own == name);
        found.map(|(_, value)| value.as_str())
    }

    /// Whether links lead to it by the name `name`.
    pub(super) fn is_named(&self, name: &str) -> bool {
        let mut names = ["id", "name"].into_iter();
        names.any(|own| self.value(own) == Some(name))
    }

    /// On which side it wants what is in it.
    fn align(&self) -> Option<Align> {
        let style = self.value("style").unwrap_or_default();
        let wished = self.value("align").or_else(|| {
            let (_, behind) = style.split_once("text-align")?;
            let value = behind.trim_start().strip_prefix(':')?;
            value.split(';').next()
        })?;
        match wished.trim().to_ascii_lowercase().as_str() {
            "center" | "middle" => Some(Align::Center),
            "right" => Some(Align::Right),
            "left" => Some(Align::Left),
            _ => None,
        }
    }
}

/// Reads the markup of a text. It remembers which signs that end something do not
/// come any more, so that a text full of beginnings is not gone over for each of them.
#[derive(Debug, Default)]
pub(super) struct Reader {
    gone: Vec<&'static str>,
}

impl Reader {
    /// Where `end` ends in `text`, from byte `from` on.
    fn until(&mut self, text: &str, from: usize, end: &'static str) -> Option<usize> {
        if self.gone.contains(&end) {
            return None;
        }
        let found = text[from..].find(end);
        if found.is_none() {
            self.gone.push(end);
        }
        found.map(|at| from + at + end.len())
    }

    /// The markup at the start of `text`, which begins with `<`, and where it ends.
    pub(super) fn at_start(&mut self, text: &str) -> Option<(Markup, usize)> {
        let nothing = |end| (Markup::Nothing, end);
        for whole in ["<!-->", "<!--->"] {
            if text.starts_with(whole) {
                return Some(nothing(whole.len()));
            }
        }
        for (begin, end) in [("<!--", "-->"), ("<?", "?>"), ("<![CDATA[", "]]>")] {
            if text.starts_with(begin) {
                return self.until(text, begin.len(), end).map(nothing);
            }
        }
        if let Some(rest) = text.strip_prefix("<!") {
            let is_one = rest.starts_with(|own: char| own.is_ascii_alphabetic());
            let end = is_one.then(|| self.until(text, 2, ">"));
            return end.flatten().map(nothing);
        }
        if let Some(rest) = text.strip_prefix("</") {
            let name = name_at(rest)?;
            let behind = rest[name.len()..].trim_start();
            behind.strip_prefix('>')?;
            let end = text.len() - behind.len() + 1;
            return Some((Markup::End(name.to_ascii_lowercase()), end));
        }
        let (tag, end) = tag_at(text)?;
        Some((Markup::Begin(tag), end))
    }
}

/// The name of a tag at the start of `text`.
fn name_at(text: &str) -> Option<&str> {
    let is_in_name = |own: u8| own.is_ascii_alphanumeric() || own == b'-';
    let end = text.bytes().take_while(|own| is_in_name(*own)).count();
    let name = &text[..end];
    name.starts_with(|own: char| own.is_ascii_alphabetic())
        .then_some(name)
}

/// The tag that begins at the start of `text`, and where it ends.
fn tag_at(text: &str) -> Option<(Tag, usize)> {
    let name = name_at(text.strip_prefix('<')?)?;
    let mut tag = Tag {
        name: name.to_ascii_lowercase(),
        ..Tag::default()
    };
    let bytes = text.as_bytes();
    let blanks = |from: usize| {
        let rest = bytes[from..].iter();
        from + rest.take_while(|own| own.is_ascii_whitespace()).count()
    };
    let mut at = 1 + name.len();
    loop {
        let next = blanks(at);
        let rest = &text[next..];
        if rest.starts_with('>') {
            return Some((tag, next + 1));
        }
        if rest.starts_with("/>") {
            return Some((tag, next + 2));
        }
        let is_in_name = |own: u8| own.is_ascii_alphanumeric() || b"_:.-".contains(&own);
        let length = rest.bytes().take_while(|own| is_in_name(*own)).count();
        let begins = rest.starts_with(|own: char| own.is_ascii_alphabetic() || "_:".contains(own));
        if next == at || !begins {
            return None;
        }
        let name = rest[..length].to_ascii_lowercase();
        at = next + length;
        let sign = blanks(at);
        let mut value = "";
        if bytes.get(sign) == Some(&b'=') {
            let start = blanks(sign + 1);
            let rest = &text[start..];
            let quote = rest.chars().next().filter(|own| matches!(own, '"' | '\''));
            if let Some(quote) = quote {
                let length = rest[1..].find(quote)?;
                value = &rest[1..=length];
                at = start + length + 2;
            } else {
                let is_end = |own: char| own.is_ascii_whitespace() || "\"'=<>`".contains(own);
                value = &rest[..rest.find(is_end)?];
                if value.is_empty() {
                    return None;
                }
                at = start + value.len();
            }
        }
        tag.values.push((name, entities::replaced(value)));
    }
}

/// The length that a tag gives for a side of a picture.
fn length(value: &str) -> Option<Length> {
    let digits = value.trim().bytes().take_while(u8::is_ascii_digit).count();
    let (number, unit) = value.trim().split_at(digits);
    let number: u32 = number.parse().ok()?;
    match unit.trim() {
        "%" => Some(Length::Percent(number.min(100))),
        "" | "px" => Some(Length::Pixels(number)),
        unit => unit.starts_with('.').then_some(Length::Pixels(number)),
    }
}

/// What the tags say that are open around some letters.
#[derive(Debug, Default)]
pub(super) struct Tags {
    pub(super) look: Look,
    pub(super) link: Option<Target>,
    /// Their names, each with how it was before.
    open: Vec<(String, Look, Option<Target>)>,
    /// What a `picture` has for the dark and for the light.
    sources: [Option<Target>; 2],
    /// The one whose text does not show.
    hidden: Option<String>,
}

impl Tags {
    /// Whether the text at the moment is one that does not show.
    pub(super) const fn hides(&self) -> bool {
        self.hidden.is_some()
    }

    /// Takes the beginning of `tag`; returns what stands in its place.
    pub(super) fn begin(&mut self, tag: &Tag) -> Option<Part> {
        let name = tag.name.as_str();
        match name {
            "br" => return (!self.hides()).then_some(Part::Break),
            "img" => return self.picture(tag).map(Part::Picture),
            "source" => {
                self.note_source(tag);
                return None;
            }
            // They have no end.
            "area" | "base" | "col" | "embed" | "input" | "link" | "meta" | "param" | "track"
            | "wbr" => return None,
            _ => {}
        }
        if self.open.len() >= DEEPEST {
            return None;
        }
        self.open
            .push((name.to_owned(), self.look, self.link.clone()));
        let look = match name {
            "b" | "strong" | "summary" | "th" | "dt" => Look::BOLD,
            "i" | "em" | "cite" | "dfn" | "var" => Look::ITALIC,
            "s" | "del" | "strike" => Look::STRUCK,
            "code" | "samp" | "tt" => Look::CODE,
            "kbd" => Look::KEY,
            _ => Look::PLAIN,
        };
        self.look = self.look.with(look);
        if name == "a" {
            let target = tag.value("href").map(str::trim);
            self.link = target.filter(|own| !own.is_empty()).map(Target::from);
        }
        if matches!(name, "script" | "style" | "template" | "title") && !self.hides() {
            self.hidden = Some(name.to_owned());
        }
        if name == "picture" {
            self.sources = [None, None];
        }
        None
    }

    /// Takes the end of the tag `name`.
    pub(super) fn end(&mut self, name: &str) {
        let place = self.open.iter().rposition(|(own, ..)| own == name);
        if let Some(place) = place {
            let (_, look, link) = self.open.swap_remove(place);
            self.open.truncate(place);
            (self.look, self.link) = (look, link);
        }
        self.hidden.take_if(|own| own == name);
        if name == "picture" {
            self.sources = [None, None];
        }
    }

    /// The picture that `tag` names.
    fn picture(&self, tag: &Tag) -> Option<Picture> {
        if self.hides() {
            return None;
        }
        let [dark, light] = self.sources.clone();
        let own = tag.value("src").map(str::trim);
        let own = own.filter(|own| !own.is_empty()).map(Target::from);
        let source = light.or(own)?;
        Some(Picture {
            source,
            dark,
            name: tag.value("alt").unwrap_or_default().trim().to_owned(),
            width: tag.value("width").and_then(length),
            height: tag.value("height").and_then(length),
            link: self.link.clone(),
        })
    }

    /// Notes what the tag `source` has for the dark or for the light.
    fn note_source(&mut self, tag: &Tag) {
        let media = tag.value("media").unwrap_or_default().to_ascii_lowercase();
        let Some((_, scheme)) = media.split_once("prefers-color-scheme") else {
            return;
        };
        // Of several sizes the first one.
        let sources = tag.value("srcset").unwrap_or_default();
        let first = sources.split([' ', ',', '\n']).find(|own| !own.is_empty());
        let place = usize::from(!scheme.contains("dark"));
        self.sources[place] = first.map(Target::from);
    }
}

/// Whether the tag `name` stands below what comes before it.
fn is_block(name: &str) -> bool {
    matches!(
        name,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "body"
            | "caption"
            | "center"
            | "dd"
            | "details"
            | "div"
            | "dl"
            | "dt"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "html"
            | "li"
            | "main"
            | "nav"
            | "ol"
            | "p"
            | "section"
            | "summary"
            | "table"
            | "tbody"
            | "td"
            | "tfoot"
            | "th"
            | "thead"
            | "tr"
            | "ul"
    )
}

/// Whether a line that begins with the tag `name` begins a stretch of HTML, by the
/// list in CommonMark.
pub(super) fn is_of_page(name: &str) -> bool {
    is_block(name)
        || matches!(
            name,
            "base"
                | "basefont"
                | "col"
                | "colgroup"
                | "dialog"
                | "dir"
                | "frame"
                | "frameset"
                | "head"
                | "hr"
                | "iframe"
                | "legend"
                | "link"
                | "menu"
                | "menuitem"
                | "noframes"
                | "optgroup"
                | "option"
                | "param"
                | "search"
                | "title"
                | "track"
        )
}

/// The level of the heading that the tag `name` makes.
fn level(name: &str) -> Option<u8> {
    let digit = name.strip_prefix('h')?.parse().ok()?;
    (1..=6).contains(&digit).then_some(digit)
}

/// The names of the tags that hold the rows of a table.
const OF_ROWS: [&str; 4] = ["table", "thead", "tbody", "tfoot"];

/// A tag that stands around other things, with what it holds so far.
#[derive(Debug, Default)]
struct Frame {
    name: String,
    align: Align,
    /// Whether its cells are those of a head.
    is_head: bool,
    /// The line where it begins.
    first: usize,
    start: Option<u64>,
    blocks: Vec<Block>,
    items: Vec<Item>,
    rows: Vec<Row>,
    cells: Vec<Vec<Block>>,
}

impl Frame {
    /// Adds what stands in it: in a list to the last entry.
    fn put(&mut self, blocks: impl IntoIterator<Item = Block>) {
        for block in blocks {
            match self.items.last_mut() {
                Some(item) => {
                    item.lines.end = item.lines.end.max(block.lines.end);
                    item.blocks.push(block);
                }
                None => self.blocks.push(block),
            }
        }
    }
}

/// The blocks of a text, of a quote or of an entry, as far as they are read, with the
/// tags that are open around what comes next.
#[derive(Debug)]
pub(super) struct Page {
    /// Those that are open, the innermost last; the first one is the page itself.
    frames: Vec<Frame>,
    /// The running text since the last block, with the lines of its first and of its
    /// last letter.
    parts: Vec<Part>,
    began: usize,
    ended: usize,
    /// The line that the reading is at.
    line: usize,
    tags: Tags,
}

/// Where the text of a `pre` ends that begins at the start of `text`.
fn end_of_code(text: &str) -> usize {
    let mut from = 0;
    while let Some(at) = text[from..].find("</") {
        let place = from + at;
        let name = name_at(&text[place + 2..]).unwrap_or_default();
        if name.eq_ignore_ascii_case("pre") {
            return place;
        }
        from = place + 2;
    }
    text.len()
}

impl Page {
    pub(super) fn new() -> Self {
        Self {
            frames: vec![Frame::default()],
            parts: Vec::new(),
            began: 0,
            ended: 0,
            line: 0,
            tags: Tags::default(),
        }
    }

    /// Reads the stretch of HTML `text`, which begins on the line `first`.
    pub(super) fn read(&mut self, text: &str, first: usize) {
        self.line = first;
        let mut reader = Reader::default();
        let mut at = 0;
        while at < text.len() {
            let rest = &text[at..];
            let next = rest.find('<').unwrap_or(rest.len());
            if next > 0 {
                self.write(&entities::replaced(&rest[..next]));
                self.pass(&rest[..next]);
                at += next;
                continue;
            }
            let Some((markup, end)) = reader.at_start(rest) else {
                self.write("<");
                at += 1;
                continue;
            };
            at += end;
            let raw = &rest[..end];
            match markup {
                Markup::Begin(tag) if tag.name == "pre" => {
                    let behind = &text[at..];
                    let end = end_of_code(behind);
                    self.pass(raw);
                    self.code(&behind[..end]);
                    at += end;
                    continue;
                }
                Markup::Begin(tag) => self.begin(&tag),
                Markup::End(name) => self.end(&name),
                Markup::Nothing => {}
            }
            self.pass(raw);
        }
        self.flush();
        // Of what follows only the blocks count that are open: a link or a hidden text
        // whose end is missing would otherwise take all the rest.
        let blocks = self.frames.iter().skip(1).map(|own| &own.name);
        if !self.tags.open.iter().map(|own| &own.0).eq(blocks) {
            self.tags = Tags::default();
            for frame in self.frames.iter().skip(1) {
                self.tags.begin(&Tag::named(&frame.name));
            }
        }
    }

    /// Adds a block of Markdown, which stands in the tags that are open.
    pub(super) fn add(&mut self, block: Block) {
        // It ends a paragraph of HTML, whose side is not its own then.
        self.close_from(self.open_one(&["p"], &[]));
        self.line = self.line.max(block.lines.end.saturating_sub(1));
        let align = self.last().align;
        let kind = match block.kind {
            Kind::Paragraph(_, parts) => self.text_of(self.dressed(parts), align),
            Kind::Heading(level, _, parts) => Kind::Heading(level, align, self.dressed(parts)),
            kind => kind,
        };
        let lines = block.lines;
        self.last().put([Block { lines, kind }]);
    }

    /// `parts` in the look of the blocks around them, such as the head of a table.
    fn dressed(&self, mut parts: Vec<Part>) -> Vec<Part> {
        for part in &mut parts {
            if let Part::Run(run) = part {
                run.look = run.look.with(self.tags.look);
            }
        }
        parts
    }

    /// A running text, which is a heading in the tag of one.
    fn text_of(&self, parts: Vec<Part>, align: Align) -> Kind {
        let level = self.frames.iter().rev().find_map(|own| level(&own.name));
        match level {
            Some(level) => Kind::Heading(level, align, parts),
            None => Kind::Paragraph(align, parts),
        }
    }

    /// Ends all of it.
    pub(super) fn finish(mut self) -> Vec<Block> {
        while self.frames.len() > 1 {
            self.close();
        }
        self.frames.pop().map(|own| own.blocks).unwrap_or_default()
    }

    /// Counts the lines in `raw`, which was read.
    fn pass(&mut self, raw: &str) {
        self.line += raw.matches('\n').count();
    }

    fn last(&mut self) -> &mut Frame {
        if self.frames.is_empty() {
            self.frames.push(Frame::default());
        }
        let last = self.frames.len() - 1;
        &mut self.frames[last]
    }

    /// Adds `text` to the running one, with a single space for all blanks.
    fn write(&mut self, text: &str) {
        if self.tags.hides() {
            return;
        }
        let mut own = String::with_capacity(text.len());
        for word in text.split_inclusive([' ', '\t', '\n']) {
            let letters = word.trim_end_matches([' ', '\t', '\n']);
            own.push_str(letters);
            if letters.len() < word.len() && !own.ends_with(' ') {
                own.push(' ');
            }
        }
        if self.parts.is_empty() {
            // Where the first letters stand, the blanks before them left out.
            let blanks = &text[..text.len() - text.trim_start().len()];
            self.began = self.line + blanks.matches('\n').count();
        }
        if !text.trim().is_empty() {
            self.ended = self.line + text.trim_end().matches('\n').count();
        }
        self.push(Part::Run(Run {
            text: own,
            look: self.tags.look,
            link: self.tags.link.clone(),
        }));
    }

    fn push(&mut self, part: Part) {
        let is_blank = matches!(&part, Part::Run(run) if run.text.trim().is_empty());
        if self.parts.is_empty() && is_blank {
            return;
        }
        if !matches!(part, Part::Run(_)) {
            self.ended = self.line;
            if self.parts.is_empty() {
                self.began = self.line;
            }
        }
        self.parts.push(part);
    }

    /// Ends the running text, which becomes a paragraph or a heading.
    fn flush(&mut self) {
        let parts = tidied(std::mem::take(&mut self.parts));
        if parts.is_empty() {
            return;
        }
        let lines = self.began..self.ended + 1;
        let align = self.last().align;
        let kind = self.text_of(parts, align);
        self.last().put([Block { lines, kind }]);
    }

    /// The innermost open tag of one of the names `names`, unless one of `walls` is
    /// open in it.
    fn open_one(&self, names: &[&str], walls: &[&str]) -> Option<usize> {
        let mut inner = self.frames.iter().enumerate().skip(1).rev();
        let found = inner.find(|(_, own)| {
            let name = own.name.as_str();
            names.contains(&name) || walls.contains(&name)
        });
        let (place, frame) = found?;
        names.contains(&frame.name.as_str()).then_some(place)
    }

    /// Ends the tag at `place` with all that is open in it.
    fn close_from(&mut self, place: Option<usize>) {
        while let Some(place) = place
            && self.frames.len() > place.max(1)
        {
            self.close();
        }
    }

    fn begin(&mut self, tag: &Tag) {
        let name = tag.name.as_str();
        if name == "hr" {
            self.flush();
            let line = self.line;
            self.last().put([Block {
                lines: line..line + 1,
                kind: Kind::Rule,
            }]);
            return;
        }
        if !is_block(name) || self.tags.hides() {
            if let Some(part) = self.tags.begin(tag) {
                self.push(part);
            }
            return;
        }
        self.flush();
        // Many write no end for these.
        let before = match name {
            "li" => self.open_one(&["li"], &["ul", "ol"]),
            "td" | "th" => self.open_one(&["td", "th"], &["tr", "table"]),
            "tr" => self.open_one(&["tr"], &["table"]),
            "dt" | "dd" => self.open_one(&["dt", "dd"], &["dl"]),
            _ => self.open_one(&["p"], &["li", "td", "th", "div", "blockquote"]),
        };
        self.close_from(before);
        if self.frames.len() >= DEEPEST {
            return;
        }
        if matches!(name, "td" | "th") && self.open_one(&OF_ROWS, &["tr"]).is_some() {
            // A cell without a row begins one.
            self.tags.begin(&Tag::named("tr"));
            self.open("tr".to_owned(), None);
        }
        self.tags.begin(tag);
        let align = if name == "center" {
            Some(Align::Center)
        } else {
            tag.align()
        };
        self.open(name.to_owned(), align);
        let start = tag.value("start").and_then(|start| start.parse().ok());
        let start = start.filter(|start| *start <= HIGHEST);
        let own = self.last();
        (own.is_head, own.start) = (name == "th", start);
    }

    /// Has the tag `name` stand around what follows, on its own side or on that of
    /// what is around it.
    fn open(&mut self, name: String, align: Option<Align>) {
        let first = self.line;
        let align = align.unwrap_or(self.last().align);
        self.frames.push(Frame {
            name,
            align,
            first,
            ..Frame::default()
        });
    }

    fn end(&mut self, name: &str) {
        if !is_block(name) || self.tags.hides() {
            self.tags.end(name);
            return;
        }
        self.flush();
        self.close_from(self.open_one(&[name], &[]));
    }

    /// Ends the innermost tag, which hands what it holds to the one around it.
    fn close(&mut self) {
        self.flush();
        let line = self.line;
        let Some(frame) = self.frames.pop() else {
            return;
        };
        self.tags.end(&frame.name);
        // What stands in it without an entry or a cell comes before it.
        let first = frame.blocks.last().map_or(0, |block| block.lines.start);
        let lines = frame.first..line + 1;
        let behind = frame.first.max(first)..line + 1;
        let outer = self.last();
        match (frame.name.as_str(), outer.name.as_str()) {
            ("li", "ul" | "ol") => {
                outer.items.push(Item {
                    lines,
                    task: None,
                    blocks: frame.blocks,
                });
            }
            ("td" | "th", "tr") => {
                // A row whose first cell alone is a head is one of the body.
                let is_first = outer.cells.is_empty();
                outer.is_head = frame.is_head && (is_first || outer.is_head);
                outer.cells.push(frame.blocks);
            }
            ("tr", name) if OF_ROWS.contains(&name) => {
                outer.put(frame.blocks);
                if outer.rows.is_empty() {
                    outer.is_head = frame.is_head;
                }
                outer.rows.push(Row {
                    line: frame.first,
                    cells: frame.cells,
                });
            }
            ("thead" | "tbody" | "tfoot", "table") => {
                outer.put(frame.blocks);
                if outer.rows.is_empty() {
                    outer.is_head = frame.is_head;
                }
                outer.rows.extend(frame.rows);
            }
            ("blockquote", _) if !frame.blocks.is_empty() => {
                let kind = Kind::Quote(None, frame.blocks);
                outer.put([Block { lines, kind }]);
            }
            _ if frame.items.is_empty() && frame.rows.is_empty() => {
                let mut blocks = frame.blocks;
                if !frame.cells.is_empty() {
                    // Without a table they stand where they are in the text.
                    blocks.extend(frame.cells.into_iter().flatten());
                    blocks.sort_by_key(|block| block.lines.start);
                }
                outer.put(blocks);
            }
            _ => {
                outer.put(frame.blocks);
                let kind = if frame.rows.is_empty() {
                    Kind::List {
                        start: (frame.name == "ol").then(|| frame.start.unwrap_or(1)),
                        is_tight: true,
                        items: frame.items,
                    }
                } else {
                    let columns = frame.rows.iter().map(|row| row.cells.len()).max();
                    Kind::Table {
                        columns: columns.unwrap_or(0).clamp(1, super::COLUMNS),
                        has_head: frame.is_head,
                        rows: frame.rows,
                    }
                };
                let lines = behind;
                outer.put([Block { lines, kind }]);
            }
        }
    }

    /// Adds the code of a `pre`.
    fn code(&mut self, raw: &str) {
        self.flush();
        let mut text = String::new();
        let mut reader = Reader::default();
        let mut rest = raw;
        while let Some(at) = rest.find('<') {
            text.push_str(&rest[..at]);
            rest = &rest[at..];
            let end = reader.at_start(rest).map(|(_, end)| end);
            if end.is_none() {
                text.push('<');
            }
            rest = &rest[end.unwrap_or(1)..];
        }
        text.push_str(rest);
        let text = entities::replaced(text.strip_prefix('\n').unwrap_or(&text));
        let lines = self.line..self.line + raw.matches('\n').count() + 1;
        self.pass(raw);
        if !text.trim().is_empty() {
            let first = lines.start + usize::from(raw.starts_with('\n'));
            let text = text.trim_end().to_owned();
            self.last().put([Block {
                lines,
                kind: Kind::Code {
                    language: Language::PlainText,
                    text,
                    first,
                },
            }]);
        }
    }
}
