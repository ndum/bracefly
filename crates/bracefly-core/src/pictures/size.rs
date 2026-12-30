//! How large a picture is and which way up, from the first bytes of its file.

use super::{Format, Measured, Turn};

/// How far into a file the text of an SVG can begin and how much of it is looked at.
const AHEAD: usize = 64 * 1024;

/// What is known of the picture in `bytes`; `None` for another kind of a file.
pub(crate) fn measured(bytes: &[u8]) -> Option<Measured> {
    let plain = |format, raw| Measured {
        format,
        raw,
        turn: Turn::default(),
    };
    if bytes.starts_with(b"\x89PNG\r\n\x1A\n") {
        let size = (big(bytes, 16)?, big(bytes, 20)?);
        return Some(plain(Format::Png, size));
    }
    if bytes.starts_with(b"\xFF\xD8\xFF") {
        return jpeg(bytes);
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        let size = (little(bytes, 6)?, little(bytes, 8)?);
        return Some(plain(Format::Gif, size));
    }
    if bytes.starts_with(b"BM") {
        let word = |at: usize| Some(little(bytes, at)? | little(bytes, at + 2)? << 16);
        // The height is less than zero where the rows begin at the top.
        let high = word(22)?.cast_signed().unsigned_abs();
        return Some(plain(Format::Bmp, (word(18)?, high)));
    }
    if bytes.starts_with(b"RIFF") && bytes.get(8..12)? == b"WEBP" {
        return Some(plain(Format::WebP, webp(bytes)?));
    }
    Some(plain(Format::Svg, svg(bytes)?))
}

/// The number of four bytes at `at`, the highest one first.
fn big(bytes: &[u8], at: usize) -> Option<u32> {
    let own = bytes.get(at..at + 4)?.try_into().ok()?;
    Some(u32::from_be_bytes(own))
}

/// The number of two bytes at `at`, the lowest one first.
fn little(bytes: &[u8], at: usize) -> Option<u32> {
    let own = bytes.get(at..at + 2)?.try_into().ok()?;
    Some(u32::from(u16::from_le_bytes(own)))
}

/// The same with the highest one first.
fn pair(bytes: &[u8], at: usize) -> Option<u32> {
    let own = bytes.get(at..at + 2)?.try_into().ok()?;
    Some(u32::from(u16::from_be_bytes(own)))
}

/// Goes over the parts of a JPEG up to the one that has the size. How it is turned
/// stands before that.
fn jpeg(bytes: &[u8]) -> Option<Measured> {
    let mut turn = Turn::default();
    let mut at = 2;
    loop {
        // Bytes that fill up stand between two parts.
        while bytes.get(at)? == &0xFF && bytes.get(at + 1)? == &0xFF {
            at += 1;
        }
        let (sign, kind) = (*bytes.get(at)?, *bytes.get(at + 1)?);
        if sign != 0xFF {
            return None;
        }
        // Those have no length.
        if matches!(kind, 0x01 | 0xD0..=0xD8) {
            at += 2;
            continue;
        }
        let length = pair(bytes, at + 2)? as usize;
        let part = bytes.get(at + 4..(at + 2 + length).min(bytes.len()))?;
        match kind {
            0xE1 => turn = exif(part).unwrap_or(turn),
            0xC0..=0xCF if !matches!(kind, 0xC4 | 0xC8 | 0xCC) => {
                return Some(Measured {
                    format: Format::Jpeg,
                    raw: (pair(part, 3)?, pair(part, 1)?),
                    turn,
                });
            }
            // The pixels begin, or the file ends.
            0xD9 | 0xDA => return None,
            _ => {}
        }
        at += 2 + length.max(2);
    }
}

/// How Exif says that a picture is turned.
fn exif(part: &[u8]) -> Option<Turn> {
    let data = part.strip_prefix(b"Exif\0\0")?;
    let is_big = match data.get(..2)? {
        b"MM" => true,
        b"II" => false,
        _ => return None,
    };
    let two = |at: usize| {
        if is_big {
            pair(data, at)
        } else {
            little(data, at)
        }
    };
    let four = |at: usize| {
        let (first, second) = (two(at)?, two(at + 2)?);
        let (high, low) = if is_big {
            (first, second)
        } else {
            (second, first)
        };
        usize::try_from(high << 16 | low).ok()
    };
    let table = four(4)?;
    let count = two(table)? as usize;
    let mut entries = (0..count).map(|index| table + 2 + 12 * index);
    let entry = entries.find(|at| two(*at) == Some(0x0112))?;
    u8::try_from(two(entry + 8)?).ok().map(Turn::of)
}

fn webp(bytes: &[u8]) -> Option<(u32, u32)> {
    match bytes.get(12..16)? {
        b"VP8 " => {
            let size = |at: usize| Some(little(bytes, at)? & 0x3FFF);
            (bytes.get(23..26)? == b"\x9D\x01\x2A").then_some((size(26)?, size(28)?))
        }
        b"VP8L" => {
            let bits = little(bytes, 21)? | little(bytes, 23)? << 16;
            let is_one = bytes.get(20)? == &0x2F;
            is_one.then_some(((bits & 0x3FFF) + 1, (bits >> 14 & 0x3FFF) + 1))
        }
        b"VP8X" => {
            let size =
                |at: usize| Some((little(bytes, at)? | u32::from(*bytes.get(at + 2)?) << 16) + 1);
            Some((size(24)?, size(27)?))
        }
        _ => None,
    }
}

/// The size that the first tag of an SVG gives, or that of what it looks at.
fn svg(bytes: &[u8]) -> Option<(u32, u32)> {
    let start = &bytes[..bytes.len().min(AHEAD)];
    let text = String::from_utf8_lossy(start);
    let text = text.trim_start_matches('\u{FEFF}').trim_start();
    if !text.starts_with('<') {
        return None;
    }
    let at = text.find("<svg")?;
    // Before it only what a text of XML begins with.
    let before = &text[..at];
    let is_head = |own: &str| own.is_empty() || own.starts_with(['?', '!']);
    if !before.split('<').all(|own| is_head(own.trim())) && !before.contains("<!--") {
        return None;
    }
    let tag = &text[at + 4..];
    let tag = &tag[..tag.find('>')?];
    let value = |name: &str| {
        let mut rest = tag;
        loop {
            let place = rest.find(name)?;
            let is_whole = rest[..place].ends_with(|own: char| own.is_whitespace());
            let behind = rest[place + name.len()..].trim_start();
            rest = &rest[place + name.len()..];
            if let Some(behind) = behind.strip_prefix('=').filter(|_| is_whole) {
                let behind = behind.trim_start();
                let quote = behind.chars().next()?;
                let inner = behind.strip_prefix(['"', '\''])?;
                return inner.split(quote).next();
            }
        }
    };
    let number = |text: &str| {
        let end = text.find(|own: char| !(own.is_ascii_digit() || own == '.'));
        let (number, unit) = text.split_at(end.unwrap_or(text.len()));
        let times = match unit.trim() {
            "" | "px" => 1.0,
            "pt" => 4.0 / 3.0,
            "mm" => 96.0 / 25.4,
            "cm" => 960.0 / 25.4,
            "in" => 96.0,
            "em" | "rem" => 16.0,
            _ => return None,
        };
        number.parse::<f64>().ok().map(|number| number * times)
    };
    let sides = (
        value("width").and_then(|own| number(own.trim())),
        value("height").and_then(|own| number(own.trim())),
    );
    let view = value("viewBox").and_then(|own| {
        let numbers = own
            .split([' ', ',', '\n', '\t'])
            .filter(|own| !own.is_empty());
        let numbers: Vec<f64> = numbers.filter_map(|own| own.parse().ok()).collect();
        let is_one = numbers.len() == 4 && numbers[2] > 0.0 && numbers[3] > 0.0;
        is_one.then(|| (numbers[2], numbers[3]))
    });
    let (width, height) = match (sides, view) {
        ((Some(width), Some(height)), _) => (width, height),
        ((Some(width), None), Some((wide, high))) => (width, width * high / wide),
        ((None, Some(height)), Some((wide, high))) => (height * wide / high, height),
        (_, Some(view)) => view,
        // What browsers take.
        _ => (300.0, 150.0),
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped, and never less than zero"
    )]
    let whole = |side: f64| side.round().clamp(1.0, 16_384.0) as u32;
    Some((whole(width), whole(height)))
}
