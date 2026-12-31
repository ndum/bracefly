//! A drawing that keeps to itself. An SVG can name pictures, shapes, styles and letters
//! that lie elsewhere, and whether a system loads them is not in our hands. So whatever
//! leads out of the drawing becomes blanks before a system gets it, and there is
//! nothing left to load.
//!
//! A drawing can also show a part of itself again, and in that part others. Ten times
//! ten on a few levels are more than any computer draws, and nobody can stop a system
//! that has begun. So the parts are counted first, each as often as it shows, and a
//! picture in the drawing is measured like one outside of it.

use std::collections::HashMap;
use std::ops::Range;

use super::{Format, MOST_PIXELS, measured};

/// The attributes that name something else.
const NAMES: [&[u8]; 3] = [b"href", b"src", b"base"];
/// How many parts a drawing may show again, besides those that stand in its file once.
/// A hundred thousand take seconds.
const AGAIN: u64 = 50_000;
/// So many pixels of a picture in the drawing count as one part.
const PIXELS: u64 = 10_000;
/// How much the names in the drawing may add to it with what they stand for, in bytes.
const ADDED: usize = 16 << 20;

/// The drawing in `bytes` without what lies outside of it; `None` for one that hides
/// some of its letters, behind which such a name could stand, and for one that nobody
/// could draw in a useful time.
pub(super) fn alone(mut bytes: Vec<u8>) -> Option<Vec<u8>> {
    if has_hidden_letters(&bytes) {
        return None;
    }
    for name in NAMES {
        clear(&mut bytes, name, value_at);
    }
    clear(&mut bytes, b"url(", |bytes, from| {
        let end = bytes[from..].iter().position(|own| *own == b')');
        Some(from..end.map_or(bytes.len(), |end| from + end))
    });
    let mut from = 0;
    while let Some(at) = find(&bytes, from, b"@import") {
        from = at + b"@import".len();
        bytes[at..from].fill(b' ');
    }
    // It could take the place of a letter in a style.
    for own in &mut bytes {
        if *own == b'\\' {
            *own = b' ';
        }
    }
    shown_again(&bytes)
        .is_some_and(|again| again <= AGAIN)
        .then_some(bytes)
}

/// An element that others can show by its name, or the whole drawing: how many parts lie
/// in it, without those in others with a name, and which others it shows, those that lie
/// in it as well.
#[derive(Default)]
struct Group {
    parts: u64,
    shows: Vec<usize>,
}

/// How many parts the drawing shows besides those that stand in it once. `None` when it
/// shows one within itself, when a picture in it is too large or of another kind, and
/// when it has no end.
fn shown_again(bytes: &[u8]) -> Option<u64> {
    let mut groups = vec![Group::default()];
    // The groups with a name, and which one shows which name.
    let mut names: HashMap<&[u8], Vec<usize>> = HashMap::new();
    let mut wanted: Vec<(usize, &[u8])> = Vec::new();
    // The group of each element that is open, the innermost last.
    let mut open = vec![0];
    let (mut all, mut pixels) = (0, 0);
    let mut at = 0;
    while let Some(start) = bytes[at..].iter().position(|own| *own == b'<') {
        at += start + 1;
        let rest = &bytes[at..];
        let ends = [
            (&b"!--"[..], &b"-->"[..]),
            (b"![CDATA[", b"]]>"),
            (b"?", b"?>"),
        ];
        // Comments and the like, in which nothing shows.
        if let Some((_, end)) = ends.iter().find(|(start, _)| rest.starts_with(start)) {
            at = find(bytes, at, end)? + end.len();
            continue;
        }
        if rest.starts_with(b"!") {
            continue;
        }
        let (length, attributes) = tag(rest)?;
        at += length;
        if rest.starts_with(b"/") {
            if open.len() > 1 {
                open.pop();
            }
            continue;
        }
        let around = open.last().copied().unwrap_or(0);
        let own = |attribute: &&(&[u8], &'_ [u8])| attribute.0.eq_ignore_ascii_case(b"id");
        let id = attributes.iter().find(own).map(|(_, id)| *id);
        let group = id.map_or(around, |id| {
            let new = groups.len();
            groups.push(Group::default());
            groups[around].shows.push(new);
            names.entry(id).or_default().push(new);
            new
        });
        let mut parts = 1;
        for (name, value) in attributes {
            let mut value = value.trim_ascii();
            if name.eq_ignore_ascii_case(b"href") {
                if let Some(shown) = value.strip_prefix(b"#") {
                    wanted.push((group, shown));
                } else if starts_with(value, b"data:image/") {
                    let count = pixels_in(value).filter(|count| *count <= MOST_PIXELS)?;
                    pixels += count;
                    if pixels > MOST_PIXELS {
                        return None;
                    }
                    parts += count / PIXELS;
                }
            }
            // What a colour or an outline takes from elsewhere in the drawing.
            while let Some(from) = find(value, 0, b"url(") {
                value = &value[from + b"url(".len()..];
                let is_around = |own: &u8| own.is_ascii_whitespace() || matches!(own, b'"' | b'\'');
                let start = value.iter().position(|own| !is_around(own));
                let shown = &value[start.unwrap_or(value.len())..];
                let shown = shown.strip_prefix(b"&quot;").unwrap_or(shown);
                if let Some(shown) = shown.strip_prefix(b"#") {
                    let is_end = |own: &u8| is_around(own) || matches!(own, b')' | b'&');
                    let end = shown.iter().position(is_end);
                    wanted.push((group, &shown[..end.unwrap_or(shown.len())]));
                }
            }
        }
        groups[group].parts += parts;
        all += parts;
        if !bytes[..at - 1].ends_with(b"/") {
            open.push(group);
        }
    }
    let mut count = 0;
    for (group, name) in wanted {
        // A name can be written in more than one way.
        if name.contains(&b'&') {
            return None;
        }
        let shown = names.get(name).map_or(&[][..], Vec::as_slice);
        // Each of these is a part at least that shows again. Names that stand often would
        // fill the memory otherwise.
        count += shown.len() as u64;
        if count > AGAIN {
            return None;
        }
        groups[group].shows.extend(shown);
    }
    Some(sum(&groups)?.saturating_sub(all))
}

/// How many parts the first one of `groups` shows, each as often as it does; `None` when
/// one of them shows itself.
fn sum(groups: &[Group]) -> Option<u64> {
    let mut left: Vec<usize> = groups.iter().map(|group| group.shows.len()).collect();
    let mut shown_by: Vec<Vec<usize>> = vec![Vec::new(); groups.len()];
    for (group, own) in groups.iter().enumerate() {
        for shown in &own.shows {
            shown_by[*shown].push(group);
        }
    }
    let mut parts: Vec<u64> = groups.iter().map(|group| group.parts).collect();
    // From those on that show no others.
    let mut ready: Vec<usize> = (0..groups.len())
        .filter(|group| left[*group] == 0)
        .collect();
    while let Some(group) = ready.pop() {
        for by in &shown_by[group] {
            parts[*by] = parts[*by].saturating_add(parts[group]);
            left[*by] -= 1;
            if left[*by] == 0 {
                ready.push(*by);
            }
        }
    }
    left.iter().all(|left| *left == 0).then(|| parts[0])
}

/// The attributes of an element, each with its name behind the colon and its value.
type Attributes<'a> = Vec<(&'a [u8], &'a [u8])>;

/// How long the tag is with which `bytes` begin, with its end, and its attributes; `None`
/// when it has no end.
fn tag(bytes: &[u8]) -> Option<(usize, Attributes<'_>)> {
    let mut attributes = Vec::new();
    // Where the name of the next attribute begins.
    let mut from = 0;
    let mut at = 0;
    loop {
        match bytes.get(at)? {
            b'>' => return Some((at + 1, attributes)),
            quote @ (b'"' | b'\'') => {
                let length = bytes[at + 1..].iter().position(|own| own == quote)?;
                let value = &bytes[at + 1..at + 1 + length];
                let name = bytes[from..at].trim_ascii_end();
                let name = name.strip_suffix(b"=").unwrap_or(name).trim_ascii_end();
                let is_before = |own: &u8| own.is_ascii_whitespace() || *own == b':';
                let start = name.iter().rposition(is_before).map_or(0, |last| last + 1);
                attributes.push((&name[start..], value));
                at += length + 2;
                from = at;
            }
            _ => at += 1,
        }
    }
}

/// How many pixels the picture has that `address` holds itself; `None` when it is not
/// written in the usual way or of a kind whose size is not known.
fn pixels_in(address: &[u8]) -> Option<u64> {
    let comma = address.iter().position(|own| *own == b',')?;
    let (kind, data) = address.split_at(comma);
    let coded = kind.len().checked_sub(b";base64".len())?;
    if !kind[coded..].eq_ignore_ascii_case(b";base64") {
        return None;
    }
    let measured = measured(&from_base64(&data[1..])?)?;
    let (width, height) = measured.raw;
    (measured.format != Format::Svg).then(|| u64::from(width) * u64::from(height))
}

/// The bytes that `text` stands for, four letters for three of them; `None` when there is
/// anything else in it than blanks and ends of lines.
pub(crate) fn from_base64(text: &[u8]) -> Option<Vec<u8>> {
    /// The ends of lines as numbers, which programs for drawing write.
    const LINES: [&[u8]; 6] = [b"&#10;", b"&#13;", b"&#xA;", b"&#xD;", b"&#xa;", b"&#xd;"];
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut count) = (0_u32, 0);
    let mut at = 0;
    while let Some(own) = text.get(at) {
        at += 1;
        let value = match own {
            b'A'..=b'Z' => own - b'A',
            b'a'..=b'z' => own - b'a' + 26,
            b'0'..=b'9' => own - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                let is_rest = |own: &u8| *own == b'=' || own.is_ascii_whitespace();
                return text[at..].iter().all(is_rest).then_some(bytes);
            }
            b'&' => {
                let line = LINES.iter().find(|line| text[at - 1..].starts_with(line))?;
                at += line.len() - 1;
                continue;
            }
            _ if own.is_ascii_whitespace() => continue,
            _ => return None,
        };
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            #[expect(clippy::cast_possible_truncation, reason = "eight bits are left")]
            bytes.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    Some(bytes)
}

fn starts_with(value: &[u8], with: &[u8]) -> bool {
    { value.get(..with.len()) }.is_some_and(|own| own.eq_ignore_ascii_case(with))
}

/// Where `name` stands next in `bytes` from `from` on, in large or small letters.
fn find(bytes: &[u8], from: usize, name: &[u8]) -> Option<usize> {
    let mut places = bytes.get(from..)?.windows(name.len());
    let place = places.position(|own| own.eq_ignore_ascii_case(name))?;
    Some(from + place)
}

/// Fills with blanks what `value` finds behind each `name`, unless it is a part of the
/// drawing.
fn clear(bytes: &mut [u8], name: &[u8], value: fn(&[u8], usize) -> Option<Range<usize>>) {
    let mut from = 0;
    while let Some(at) = find(bytes, from, name) {
        from = at + name.len();
        if let Some(value) = value(bytes, from) {
            from = value.end;
            let own = &mut bytes[value];
            if !is_inside(own) {
                own.fill(b' ');
            }
        }
    }
}

/// The value of an attribute whose name ends at `from`.
fn value_at(bytes: &[u8], from: usize) -> Option<Range<usize>> {
    let rest = bytes[from..].trim_ascii_start();
    let rest = rest.strip_prefix(b"=")?.trim_ascii_start();
    let quote = rest.first().filter(|own| matches!(own, b'"' | b'\''))?;
    let start = bytes.len() - rest.len() + 1;
    let end = rest[1..].iter().position(|own| own == quote);
    Some(start..end.map_or(bytes.len(), |end| start + end))
}

/// Whether `value` names a part of the drawing, or holds what it names, other than
/// another drawing.
fn is_inside(value: &[u8]) -> bool {
    let value = value.trim_ascii_start();
    let value = value
        .strip_prefix(b"\"")
        .or_else(|| value.strip_prefix(b"'"))
        .or_else(|| value.strip_prefix(b"&quot;"))
        .unwrap_or(value);
    let begins = |with: &[u8]| starts_with(value, with);
    let holds = begins(b"data:image/") || begins(b"data:font/") || begins(b"data:application/");
    begins(b"#") || (holds && !begins(b"data:image/svg") && !begins(b"data:application/x"))
}

/// Whether letters of the drawing stand as numbers, or as names that it gives them
/// itself, for which only the addresses of its languages are usual.
fn has_hidden_letters(bytes: &[u8]) -> bool {
    let mut from = 0;
    while let Some(at) = find(bytes, from, b"&#") {
        from = at + 2;
        let rest = &bytes[from..];
        let digits = |rest: &[u8], base: u32| {
            let digits = rest.iter().map_while(|own| char::from(*own).to_digit(base));
            digits.fold(0_u32, |all, own| {
                all.saturating_mul(base).saturating_add(own)
            })
        };
        let code = match rest.first() {
            Some(b'x' | b'X') => digits(&rest[1..], 16),
            _ => digits(rest, 10),
        };
        // Quotes, brackets and blanks have a reason to stand there as numbers.
        if matches!(code, 0x28..=0x3B | 0x3D | 0x3F..=0x7E) {
            return true;
        }
    }
    let mut from = 0;
    let mut longest = 0;
    while let Some(at) = find(bytes, from, b"<!ENTITY") {
        from = at + b"<!ENTITY".len();
        let rest = bytes[from..].trim_ascii_start();
        let name = rest.iter().position(u8::is_ascii_whitespace);
        let value = rest[name.unwrap_or(rest.len())..].trim_ascii_start();
        let quote = value.first().filter(|own| matches!(own, b'"' | b'\''));
        let value = quote.and_then(|quote| value[1..].split(|own| own == quote).next());
        // One that stands for others can grow without an end.
        let is_usual = |own: &&[u8]| own.starts_with(b"http") && !own.contains(&b'&');
        let Some(value) = value.filter(is_usual) else {
            return true;
        };
        longest = longest.max(value.len());
    }
    let is_name = |own: &&u8| **own == b'&';
    longest > 0 && bytes.iter().filter(is_name).count() * longest > ADDED
}
