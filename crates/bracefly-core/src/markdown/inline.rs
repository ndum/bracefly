//! The running text of a paragraph, a heading or a cell: emphasis, code, links and
//! pictures, by the rules of CommonMark. The parts come out one after the other and
//! not in each other: each has the look of all that is around it.

use std::collections::HashMap;

use super::html::{Markup, Reader, Tags};
use super::{Look, Part, Picture, Run, Target, entities};
use crate::unicode;

/// The addresses that a text defines at one place (`[name]: address`), by their names
/// as [`folded`] has them.
pub(super) type References = HashMap<String, Target>;

/// The longest name of an address, and the deepest that brackets lie in one, both
/// from CommonMark and its programs.
const LONGEST_NAME: usize = 999;
const DEEPEST_BRACKET: usize = 32;

/// A run of signs that can begin or end an emphasis.
#[derive(Clone, Copy, Debug)]
struct Delimiter {
    sign: u8,
    /// How many signs are left of it, and how many it had.
    count: usize,
    whole: usize,
    /// Its place among the parts.
    part: usize,
    opens: bool,
    closes: bool,
    before: Option<usize>,
    after: Option<usize>,
}

/// An open bracket, which can begin a link or a picture.
#[derive(Debug)]
struct Bracket {
    /// Its place among the parts, and that of the text behind it.
    part: usize,
    at: usize,
    is_picture: bool,
    /// Whether a link can still begin there: not in another link.
    is_active: bool,
    /// The last run of signs before it.
    delimiter: Option<usize>,
    /// Whether another one follows it.
    has_inner: bool,
}

/// What reads a running text.
struct Running<'t> {
    text: &'t str,
    at: usize,
    parts: Vec<Part>,
    delimiters: Vec<Delimiter>,
    /// The last of them that is still open.
    last: Option<usize>,
    /// The parts that got a look from an emphasis, from the first to the one behind
    /// the last.
    looks: Vec<(usize, usize, Look)>,
    brackets: Vec<Bracket>,
    /// How many of them can begin a link.
    links: usize,
    /// The numbers of backquotes of which no run follows any more.
    lonely: Vec<usize>,
    tags: Tags,
    markup: Reader,
    references: &'t References,
}

/// The parts of `text`, whose lines are parted by line breaks.
pub(super) fn parts(text: &str, references: &References) -> Vec<Part> {
    let mut running = Running {
        text,
        at: 0,
        parts: Vec::new(),
        delimiters: Vec::new(),
        last: None,
        looks: Vec::new(),
        brackets: Vec::new(),
        links: 0,
        lonely: Vec::new(),
        tags: Tags::default(),
        markup: Reader::default(),
        references,
    };
    while running.at < text.len() {
        running.step();
    }
    running.emphasize(None);
    linked(tidied(running.done()))
}

/// Whether `own` ends the letters that mean nothing but themselves.
const fn is_special(own: u8) -> bool {
    matches!(
        own,
        b'\n' | b'\\' | b'`' | b'*' | b'_' | b'~' | b'[' | b']' | b'!' | b'<' | b'&'
    )
}

/// Whether `own` counts as a sign beside the letters of a word.
fn is_sign(own: char) -> bool {
    !own.is_alphanumeric() && !own.is_whitespace() && !unicode::is_mark(own)
}

impl<'t> Running<'t> {
    fn rest(&self) -> &'t str {
        &self.text[self.at..]
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    /// Adds `text` in the look of the tags around it.
    fn write(&mut self, text: &str) {
        if text.is_empty() || self.tags.hides() {
            return;
        }
        self.parts.push(Part::Run(Run {
            text: text.to_owned(),
            look: self.tags.look,
            link: self.tags.link.clone(),
        }));
    }

    /// Reads what begins at its place.
    fn step(&mut self) {
        let rest = self.rest();
        let Some(first) = self.peek() else {
            return;
        };
        if !is_special(first) {
            let end = rest.bytes().position(is_special).unwrap_or(rest.len());
            self.write(&rest[..end]);
            self.at += end;
            return;
        }
        let is_read = match first {
            b'\n' => self.new_line(),
            b'\\' => self.escaped(),
            b'`' => self.code(),
            b'*' | b'_' | b'~' => self.delimiter(first),
            b'[' => self.open_bracket(false),
            b'!' if rest.starts_with("![") => self.open_bracket(true),
            b']' => self.close_bracket(),
            b'<' => self.address() || self.tag(),
            b'&' => self.entity(),
            _ => false,
        };
        if !is_read {
            self.write(&rest[..1]);
            self.at += 1;
        }
    }

    /// The end of a line is a blank, or a break after two blanks.
    fn new_line(&mut self) -> bool {
        self.at += 1;
        let blanks = self.rest().len() - self.rest().trim_start_matches(' ').len();
        self.at += blanks;
        let mut is_break = false;
        if let Some(Part::Run(run)) = self.parts.last_mut()
            && !run.look.has(Look::CODE)
        {
            is_break = run.text.ends_with("  ");
            run.text.truncate(run.text.trim_end_matches(' ').len());
        }
        if is_break {
            self.parts.push(Part::Break);
        } else {
            self.write(" ");
        }
        true
    }

    fn escaped(&mut self) -> bool {
        let next = self.rest()[1..].chars().next();
        match next {
            Some('\n') => {
                self.at += 2;
                self.parts.push(Part::Break);
            }
            Some(sign) if sign.is_ascii_punctuation() => {
                self.write(&self.rest()[1..2]);
                self.at += 2;
            }
            _ => return false,
        }
        true
    }

    /// Code between two runs of as many backquotes.
    fn code(&mut self) -> bool {
        let rest = self.rest();
        let count = run_of(rest, b'`');
        let mut from = count;
        let end = if self.lonely.contains(&count) {
            None
        } else {
            loop {
                let Some(next) = rest[from..].find('`') else {
                    self.lonely.push(count);
                    break None;
                };
                let start = from + next;
                let length = run_of(&rest[start..], b'`');
                from = start + length;
                if length == count {
                    break Some(start);
                }
            }
        };
        let Some(end) = end else {
            self.write(&rest[..count]);
            self.at += count;
            return true;
        };
        let code = rest[count..end].replace('\n', " ");
        // A blank at both ends keeps a backquote away from the others.
        let is_padded = code.len() > 2 && code.starts_with(' ') && code.ends_with(' ');
        let code = if is_padded && !code.trim_matches(' ').is_empty() {
            &code[1..code.len() - 1]
        } else {
            &code
        };
        let look = self.tags.look;
        self.tags.look = look.with(Look::CODE);
        self.write(code);
        self.tags.look = look;
        self.at += end + count;
        true
    }

    fn entity(&mut self) -> bool {
        let Some((own, end)) = entities::at_start(self.rest()) else {
            return false;
        };
        self.write(own.encode_utf8(&mut [0; 4]));
        self.at += end;
        true
    }

    /// An address between angle brackets.
    fn address(&mut self) -> bool {
        let inner = &self.rest()[1..];
        let is_end = |own: char| own.is_whitespace() || own.is_control() || "<>".contains(own);
        let Some(end) = inner.find(is_end) else {
            return false;
        };
        let address = &inner[..end];
        if !inner[end..].starts_with('>') {
            return false;
        }
        let scheme = address.split(':').next().unwrap_or_default();
        let is_scheme = (2..=32).contains(&scheme.len())
            && scheme.len() < address.len()
            && scheme.starts_with(|own: char| own.is_ascii_alphabetic())
            && { scheme.bytes() }.all(|own| own.is_ascii_alphanumeric() || b"+.-".contains(&own));
        let target = if is_scheme {
            address.to_owned()
        } else if is_mail(address) {
            format!("mailto:{address}")
        } else {
            return false;
        };
        let outer = self.tags.link.replace(Target::from(target));
        self.write(address);
        self.tags.link = outer;
        self.at += end + 2;
        true
    }

    fn tag(&mut self) -> bool {
        let Some((markup, end)) = self.markup.at_start(self.rest()) else {
            return false;
        };
        match markup {
            Markup::Begin(tag) => {
                let part = self.tags.begin(&tag);
                self.parts.extend(part);
            }
            Markup::End(name) => self.tags.end(&name),
            Markup::Nothing => {}
        }
        self.at += end;
        true
    }

    /// A run of signs, which can begin or end an emphasis by what stands beside it.
    fn delimiter(&mut self, sign: u8) -> bool {
        let count = run_of(self.rest(), sign);
        let before = self.text[..self.at].chars().next_back().unwrap_or('\n');
        let run = &self.rest()[..count];
        self.at += count;
        let after = self.rest().chars().next().unwrap_or('\n');
        let is_left = !after.is_whitespace()
            && (!is_sign(after) || before.is_whitespace() || is_sign(before));
        let is_right = !before.is_whitespace()
            && (!is_sign(before) || after.is_whitespace() || is_sign(after));
        let (opens, closes) = match sign {
            // Not in the middle of a word, such as a name in code.
            b'_' => (
                is_left && (!is_right || is_sign(before)),
                is_right && (!is_left || is_sign(after)),
            ),
            b'~' if count > 2 => (false, false),
            _ => (is_left, is_right),
        };
        self.write(run);
        if !(opens || closes) || self.tags.hides() {
            return true;
        }
        let index = self.delimiters.len();
        self.delimiters.push(Delimiter {
            sign,
            count,
            whole: count,
            part: self.parts.len() - 1,
            opens,
            closes,
            before: self.last,
            after: None,
        });
        if let Some(last) = self.last {
            self.delimiters[last].after = Some(index);
        }
        self.last = Some(index);
        true
    }

    fn open_bracket(&mut self, is_picture: bool) -> bool {
        let sign = if is_picture { "![" } else { "[" };
        if let Some(last) = self.brackets.last_mut() {
            last.has_inner = true;
        }
        let part = self.parts.len();
        self.write(sign);
        self.at += sign.len();
        if self.parts.len() > part {
            self.links += usize::from(!is_picture);
            self.brackets.push(Bracket {
                part,
                at: self.at,
                is_picture,
                is_active: true,
                delimiter: self.last,
                has_inner: false,
            });
        }
        true
    }

    /// A bracket that closes: what it closes is a link or a picture when an address
    /// or the name of one follows, and otherwise two brackets.
    fn close_bracket(&mut self) -> bool {
        let Some(open) = self.brackets.pop() else {
            return false;
        };
        if !open.is_active {
            return false;
        }
        self.links -= usize::from(!open.is_picture);
        let end = self.at;
        self.at += 1;
        let Some((target, behind)) = self.target_behind(&open, end) else {
            self.at = end;
            return false;
        };
        self.at = behind;
        self.emphasize(open.delimiter);
        if open.is_picture {
            // Each of many pictures in pictures has the names of all those in it.
            let mut name = super::plain(&self.parts[open.part + 1..]);
            name.truncate(name.floor_char_boundary(LONGEST_NAME));
            self.parts.truncate(open.part);
            let is_gone = |(from, ..): &mut (usize, usize, Look)| *from >= open.part;
            while self.looks.pop_if(is_gone).is_some() {}
            self.parts.push(Part::Picture(Picture {
                source: target,
                dark: None,
                name,
                width: None,
                height: None,
                link: self.tags.link.clone(),
            }));
            return true;
        }
        // One that leads nowhere is no link.
        let is_one = |_: &&mut Part| !target.is_empty();
        for part in self.parts[open.part..].iter_mut().filter(is_one) {
            let link = match part {
                Part::Run(run) => &mut run.link,
                Part::Picture(picture) => &mut picture.link,
                Part::Break => continue,
            };
            link.get_or_insert_with(|| Target::clone(&target));
        }
        if let Part::Run(run) = &mut self.parts[open.part] {
            run.text.clear();
        }
        // No link lies in another one.
        let earlier = self.brackets.iter_mut().rev();
        let earlier = earlier.filter(|own| own.is_active && !own.is_picture);
        for bracket in earlier.take(std::mem::take(&mut self.links)) {
            bracket.is_active = false;
        }
        true
    }

    /// Where the bracket `open` leads that closes at `end`, by what stands behind it,
    /// and where that ends.
    fn target_behind(&self, open: &Bracket, end: usize) -> Option<(Target, usize)> {
        let behind = &self.text[end + 1..];
        if let Some(inner) = behind.strip_prefix('(')
            && let Some((target, length)) = target_in_brackets(inner)
        {
            return Some((Target::from(target), end + 2 + length));
        }
        let own = &self.text[open.at..end];
        let (name, length) = match name_at(behind) {
            Some((name, length)) if !name.trim().is_empty() => (name, length),
            // The text itself is the name.
            found => (own, found.map_or(0, |(_, length)| length)),
        };
        if (length <= 2 && open.has_inner) || name.len() > LONGEST_NAME {
            return None;
        }
        let target = self.references.get(&folded(name))?;
        Some((Target::clone(target), end + 1 + length))
    }

    /// The place among the bounds for a run that closes: runs are told apart by what
    /// decides whether they fit together.
    const fn slot(own: &Delimiter) -> usize {
        let sign = match own.sign {
            b'*' => 0,
            b'_' => 1,
            _ => 2,
        };
        6 * sign + 3 * own.opens as usize + own.whole % 3
    }

    /// Finds what belongs together of the runs of signs behind `bottom`, and forgets
    /// them.
    fn emphasize(&mut self, bottom: Option<usize>) {
        let mut closer = match bottom {
            Some(bottom) => self.delimiters[bottom].after,
            None => self.first_open(),
        };
        // No run up to there fits one that closes.
        let mut bounds = [bottom; 18];
        while let Some(index) = closer {
            let own = self.delimiters[index];
            if !own.closes {
                closer = own.after;
                continue;
            }
            // Their numbers grow from one to the next, so the bound holds as well when
            // the run that it is about is no longer among them.
            let bound = bounds[Self::slot(&own)];
            let mut opener = own.before;
            while let Some(other) = opener.filter(|_| opener > bound) {
                let one = &self.delimiters[other];
                // Signs that could do both would otherwise leave some behind.
                let is_odd = (own.opens || one.closes)
                    && own.whole % 3 != 0
                    && (one.whole + own.whole) % 3 == 0;
                let fits = if own.sign == b'~' {
                    one.count == own.count
                } else {
                    !is_odd
                };
                if one.sign == own.sign && one.opens && fits {
                    break;
                }
                opener = one.before;
            }
            let Some(other) = opener.filter(|_| opener > bound) else {
                bounds[Self::slot(&own)] = own.before;
                if !own.opens {
                    self.forget(index);
                }
                closer = own.after;
                continue;
            };
            let one = self.delimiters[other];
            let (used, look) = if own.sign == b'~' {
                (own.count, Look::STRUCK)
            } else if one.count >= 2 && own.count >= 2 {
                (2, Look::BOLD)
            } else {
                (1, Look::ITALIC)
            };
            self.looks.push((one.part + 1, own.part, look));
            // Those between the two found nothing.
            self.delimiters[other].after = Some(index);
            self.delimiters[index].before = Some(other);
            for side in [other, index] {
                self.shorten(side, used);
            }
            if self.delimiters[index].count == 0 {
                closer = self.delimiters[index].after;
                self.forget(index);
            }
            if self.delimiters[other].count == 0 {
                self.forget(other);
            }
        }
        self.last = bottom;
        if let Some(bottom) = bottom {
            self.delimiters[bottom].after = None;
        }
    }

    /// The first run of signs that is still open.
    fn first_open(&self) -> Option<usize> {
        let mut first = self.last?;
        while let Some(before) = self.delimiters[first].before {
            first = before;
        }
        Some(first)
    }

    /// Takes `used` signs off the run `index`.
    fn shorten(&mut self, index: usize, used: usize) {
        let own = &mut self.delimiters[index];
        own.count -= used;
        if let Some(Part::Run(run)) = self.parts.get_mut(own.part) {
            run.text.truncate(own.count);
        }
    }

    /// Takes the run `index` out of those that are open.
    fn forget(&mut self, index: usize) {
        let Delimiter { before, after, .. } = self.delimiters[index];
        if let Some(before) = before {
            self.delimiters[before].after = after;
        }
        match after {
            Some(after) => self.delimiters[after].before = before,
            None => self.last = before,
        }
    }

    /// The parts with the looks that the emphasis gave them.
    fn done(mut self) -> Vec<Part> {
        let all = [Look::BOLD, Look::ITALIC, Look::STRUCK];
        let mut changes = vec![[0_i32; 3]; self.parts.len() + 1];
        for (from, to, look) in self.looks {
            if let Some(place) = all.iter().position(|own| *own == look) {
                changes[from.min(to)][place] += 1;
                changes[to][place] -= 1;
            }
        }
        let mut open = [0_i32; 3];
        for (part, change) in self.parts.iter_mut().zip(changes) {
            for ((open, change), look) in open.iter_mut().zip(change).zip(all) {
                *open += change;
                if let Part::Run(run) = part
                    && *open > 0
                {
                    run.look = run.look.with(look);
                }
            }
        }
        self.parts
    }
}

/// How many `sign` stand at the start of `text`.
fn run_of(text: &str, sign: u8) -> usize {
    text.bytes().take_while(|own| *own == sign).count()
}

/// Whether `text` is an address for a mail.
fn is_mail(text: &str) -> bool {
    let Some((name, host)) = text.split_once('@') else {
        return false;
    };
    let is_in_name =
        |own: u8| own.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&own);
    let is_label = |label: &str| {
        !label.is_empty() && !label.starts_with('-') && !label.ends_with('-') && { label.bytes() }
            .all(|own| own.is_ascii_alphanumeric() || own == b'-')
    };
    !name.is_empty() && name.bytes().all(is_in_name) && host.split('.').all(is_label)
}

/// `name` as names of addresses are compared: in small letters and with a single blank
/// for several.
fn folded(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// The name between brackets at the start of `text`, and where it ends with them.
fn name_at(text: &str) -> Option<(&str, usize)> {
    let inner = text.strip_prefix('[')?;
    let mut is_escaped = false;
    for (at, own) in inner.char_indices().take(LONGEST_NAME + 1) {
        match own {
            _ if is_escaped => is_escaped = false,
            '\\' => is_escaped = true,
            '[' => return None,
            ']' => return Some((&inner[..at], at + 2)),
            _ => {}
        }
    }
    None
}

/// The address and, where there is one, the title in round brackets, whose first one
/// is before `inner`: the address, and where the second bracket ends.
fn target_in_brackets(inner: &str) -> Option<(String, usize)> {
    let start = inner.len() - inner.trim_start().len();
    let (target, length) = target_at(&inner[start..])?;
    let behind = start + length;
    let rest = &inner[behind..];
    let after = rest.trim_start();
    let mut end = behind + rest.len() - after.len();
    if !after.starts_with(')') {
        // A title needs a blank before it.
        if end == behind {
            return None;
        }
        end += title_at(after)?;
        end += inner[end..].len() - inner[end..].trim_start().len();
    }
    inner[end..].starts_with(')').then_some((target, end + 1))
}

/// The address at the start of `text`, and where it ends.
fn target_at(text: &str) -> Option<(String, usize)> {
    if let Some(inner) = text.strip_prefix('<') {
        let mut is_escaped = false;
        for (at, own) in inner.char_indices() {
            match own {
                '\n' | '<' if !is_escaped => return None,
                '>' if !is_escaped => return Some((unescaped(&inner[..at]), at + 2)),
                _ => is_escaped = own == '\\' && !is_escaped,
            }
        }
        return None;
    }
    let mut depth = 0;
    let mut end = text.len();
    let mut is_escaped = false;
    for (at, own) in text.char_indices() {
        match own {
            _ if own.is_whitespace() || own.is_control() => {
                end = at;
                break;
            }
            _ if is_escaped => {
                is_escaped = false;
                continue;
            }
            '(' => {
                depth += 1;
                if depth > DEEPEST_BRACKET {
                    return None;
                }
            }
            ')' if depth == 0 => {
                end = at;
                break;
            }
            ')' => depth -= 1,
            _ => {}
        }
        is_escaped = own == '\\';
    }
    (depth == 0).then(|| (unescaped(&text[..end]), end))
}

/// Where the title at the start of `text` ends, which stands in quotes or brackets.
fn title_at(text: &str) -> Option<usize> {
    let close = match text.chars().next()? {
        '"' => '"',
        '\'' => '\'',
        '(' => ')',
        _ => return None,
    };
    let mut is_escaped = false;
    for (at, own) in text.char_indices().skip(1) {
        match own {
            _ if is_escaped => is_escaped = false,
            '\\' => is_escaped = true,
            _ if own == close => return Some(at + 1),
            '(' if close == ')' => return None,
            _ => {}
        }
    }
    None
}

/// `text` without the signs that take the meaning from others, and with the characters
/// that HTML names.
fn unescaped(text: &str) -> String {
    if !text.contains(['\\', '&']) {
        return text.to_owned();
    }
    let mut told = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(own) = rest.chars().next() {
        let next = rest[own.len_utf8()..].chars().next();
        let (own, length) = match own {
            '\\' if next.is_some_and(|next| next.is_ascii_punctuation()) => {
                (next.unwrap_or(own), 2)
            }
            '&' => entities::at_start(rest).unwrap_or((own, 1)),
            _ => (own, own.len_utf8()),
        };
        told.push(own);
        rest = &rest[length..];
    }
    told
}

/// An address that `text` defines at its start for a name, and where that ends with
/// its line.
pub(super) fn reference_at(text: &str) -> Option<(String, Target, usize)> {
    let (name, length) = name_at(text)?;
    if name.trim().is_empty() {
        return None;
    }
    let behind = text[length..].strip_prefix(':')?;
    // At most one line break stands between two of its parts.
    let blanks = |text: &str| {
        let length = text.len() - text.trim_start().len();
        (text[..length].matches('\n').count() < 2).then_some(length)
    };
    let mut at = length + 1 + blanks(behind)?;
    let (target, length) = target_at(&text[at..])?;
    if length == 0 {
        return None;
    }
    at += length;
    // The rest of a line is blank, or no definition ends there.
    let end_of_line = |at: usize| {
        let rest = &text[at..];
        let line = rest.split_inclusive('\n').next().unwrap_or_default();
        line.trim().is_empty().then_some(at + line.len())
    };
    let gap = blanks(&text[at..]).unwrap_or(0);
    let titled = title_at(&text[at + gap..]).filter(|_| gap > 0);
    let end = titled.and_then(|length| end_of_line(at + gap + length));
    let end = end.or_else(|| end_of_line(at))?;
    Some((folded(name), Target::from(target), end))
}

/// `parts` with neighbours of one look joined, a single blank between two words, and
/// none at the ends of a row. Code keeps its blanks.
pub(super) fn tidied(parts: Vec<Part>) -> Vec<Part> {
    let mut tidy: Vec<Part> = Vec::with_capacity(parts.len());
    // Whether a blank there would stand at the start of a row or behind another one.
    let mut is_after_blank = true;
    for part in parts {
        let Part::Run(mut run) = part else {
            is_after_blank = matches!(part, Part::Break);
            if is_after_blank {
                trim_end(&mut tidy);
            }
            tidy.push(part);
            continue;
        };
        if !run.look.has(Look::CODE) {
            if run.text.contains('\t') || run.text.contains("  ") {
                run.text = single_blanks(&run.text);
            }
            if is_after_blank && run.text.starts_with(' ') {
                let blanks = run.text.len() - run.text.trim_start_matches(' ').len();
                run.text.drain(..blanks);
            }
            if run.text.is_empty() {
                continue;
            }
            is_after_blank = run.text.ends_with(' ');
        } else if run.text.is_empty() {
            continue;
        } else {
            is_after_blank = false;
        }
        match tidy.last_mut() {
            Some(Part::Run(last)) if last.look == run.look && last.link == run.link => {
                last.text.push_str(&run.text);
            }
            _ => tidy.push(Part::Run(run)),
        }
    }
    trim_end(&mut tidy);
    while tidy.pop_if(|part| matches!(part, Part::Break)).is_some() {
        trim_end(&mut tidy);
    }
    let first = tidy.iter().position(|part| !matches!(part, Part::Break));
    tidy.drain(..first.unwrap_or(0));
    tidy
}

/// `text` with a single blank for several and for tabs.
fn single_blanks(text: &str) -> String {
    let mut told = String::with_capacity(text.len());
    for own in text.chars() {
        let own = if own == '\t' { ' ' } else { own };
        if own != ' ' || !told.ends_with(' ') {
            told.push(own);
        }
    }
    told
}

/// Takes the blanks off the end of `parts`.
fn trim_end(parts: &mut Vec<Part>) {
    while let Some(Part::Run(run)) = parts.last_mut()
        && !run.look.has(Look::CODE)
    {
        run.text.truncate(run.text.trim_end_matches(' ').len());
        if !run.text.is_empty() {
            return;
        }
        parts.pop();
    }
}

/// `parts` with links on the addresses that stand in them by themselves, as GitHub
/// has them.
fn linked(parts: Vec<Part>) -> Vec<Part> {
    let mut told = Vec::with_capacity(parts.len());
    for part in parts {
        let Part::Run(run) = part else {
            told.push(part);
            continue;
        };
        if run.link.is_some() || run.look.has(Look::CODE) || run.look.has(Look::KEY) {
            told.push(Part::Run(run));
            continue;
        }
        let mut rest = run.text.as_str();
        let own = |text: &str, link| {
            Part::Run(Run {
                text: text.to_owned(),
                look: run.look,
                link,
            })
        };
        while let Some((from, to)) = address_in(rest) {
            if from > 0 {
                told.push(own(&rest[..from], None));
            }
            let address = &rest[from..to];
            let target = if address.starts_with("www.") {
                Target::from(format!("https://{address}"))
            } else {
                Target::from(address)
            };
            told.push(own(address, Some(target)));
            rest = &rest[to..];
        }
        if !rest.is_empty() {
            told.push(own(rest, None));
        }
    }
    told
}

/// The longest address that is one by itself, in bytes.
const LONGEST_ADDRESS: usize = 2048;

/// Where the first address in `text` begins and ends.
fn address_in(text: &str) -> Option<(usize, usize)> {
    let begins = |at: usize| {
        let all = ["https://", "http://", "www."].into_iter();
        let is_first = matches!(text.as_bytes()[at], b'h' | b'w');
        all.filter(|_| is_first)
            .find(|begin| text[at..].starts_with(begin))
    };
    let mut from = 0;
    loop {
        let mut places = (from..text.len()).filter_map(|at| Some((at, begins(at)?)));
        let (start, begin) = places.next()?;
        from = start + begin.len();
        let before = text[..start].chars().next_back();
        if before.is_some_and(|own| !own.is_whitespace() && !"*_~(\"'".contains(own)) {
            continue;
        }
        let rest = &text[start..];
        let rest = &rest[..rest.floor_char_boundary(LONGEST_ADDRESS)];
        let is_blank = |own: char| own.is_whitespace() || own == '<';
        // First what an address needs, so that a text full of beginnings is not gone
        // over to its end for each of them.
        let has_host = |own: &str| {
            let host = &own[begin.len().min(own.len())..];
            let end = |own: char| "/?#".contains(own) || is_blank(own);
            host.starts_with(|own: char| own.is_alphanumeric())
                && (begin != "www." || host.split(end).next().is_some_and(|own| own.contains('.')))
        };
        if !has_host(rest) {
            continue;
        }
        let address = &rest[..rest.find(is_blank).unwrap_or(rest.len())];
        let address = &address[..end_of_address(address)];
        if has_host(address) {
            return Some((start, start + address.len()));
        }
    }
}

/// Where the address at the start of `text` ends: what ends a sentence is no part of
/// it, nor a bracket that was open before.
fn end_of_address(text: &str) -> usize {
    let count = |sign: char| text.matches(sign).count();
    let mut outside = count(')').saturating_sub(count('('));
    let mut end = text.len();
    for own in text.bytes().rev() {
        let is_outside = own == b')' && outside > 0;
        if !(is_outside || b"?!.,:;*_~'\"".contains(&own)) {
            break;
        }
        outside -= usize::from(is_outside);
        end -= 1;
    }
    end
}
