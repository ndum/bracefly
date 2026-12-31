//! Which files pictures are, and how large.

use std::fmt::Write as _;
use std::path::Path;

use super::size::measured;
use super::{
    Bitmap, Format, Turn, file_in, is_address, path_in, path_of, read, stamp_of, svg, way_to,
};
use crate::testing::Place;

/// A JPEG of 640 by 480 pixels, with `parts` before the one that says so.
fn jpeg(parts: &[(u8, Vec<u8>)]) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xD8];
    let size = vec![8, 1, 0xE0, 2, 0x80, 3, 0, 0, 0];
    for (kind, own) in parts.iter().chain([&(0xC2, size)]) {
        let length = u16::try_from(own.len() + 2).expect("a short part");
        bytes.extend([0xFF, 0xFF, *kind]);
        bytes.extend(length.to_be_bytes());
        bytes.extend(own);
    }
    bytes
}

/// What Exif says of a picture that is to be turned as `number` says.
fn exif(is_big: bool, number: u16) -> Vec<u8> {
    let two = |own: u16| {
        if is_big {
            own.to_be_bytes()
        } else {
            own.to_le_bytes()
        }
    };
    let four = |own: u32| {
        if is_big {
            own.to_be_bytes()
        } else {
            own.to_le_bytes()
        }
    };
    let mut data = b"Exif\0\0".to_vec();
    data.extend(if is_big { b"MM" } else { b"II" });
    data.extend(two(42));
    data.extend(four(8));
    data.extend(two(2));
    // Something else comes before it.
    for (tag, value) in [(0x010F, 7), (0x0112, number)] {
        data.extend(two(tag));
        data.extend(two(3));
        data.extend(four(1));
        data.extend(two(value));
        data.extend(two(0));
    }
    data
}

#[test]
fn a_picture_says_how_large_it_is() {
    let mut png = b"\x89PNG\r\n\x1A\n\0\0\0\x0DIHDR".to_vec();
    png.extend([0, 0, 5, 0xA0, 0, 0, 3, 0x84, 8, 6]);
    let mut bmp = b"BM".to_vec();
    bmp.resize(18, 0);
    bmp.extend(200_u32.to_le_bytes());
    bmp.extend((-100_i32).to_le_bytes());
    let webp = |kind: &[u8], rest: &[u8]| {
        let mut bytes = b"RIFF\0\0\0\0WEBP".to_vec();
        bytes.extend(kind);
        bytes.extend([0; 4]);
        bytes.extend(rest);
        bytes
    };
    let lossy = webp(b"VP8 ", &[0, 0, 0, 0x9D, 1, 0x2A, 0x40, 1, 0xF0, 0]);
    let whole = webp(b"VP8L", &[0x2F, 0x3F, 0xC1, 0x3B, 0]);
    let more = webp(b"VP8X", &[0, 0, 0, 0, 0x3F, 1, 0, 0xEF, 0, 0]);
    for (bytes, format, size) in [
        (png, Format::Png, (1440, 900)),
        (b"GIF89a\x40\x01\xF0\0".to_vec(), Format::Gif, (320, 240)),
        (bmp, Format::Bmp, (200, 100)),
        (jpeg(&[]), Format::Jpeg, (640, 480)),
        (lossy, Format::WebP, (320, 240)),
        (whole, Format::WebP, (320, 240)),
        (more, Format::WebP, (320, 240)),
    ] {
        let found = measured(&bytes).unwrap_or_else(|| panic!("{format:?}"));
        assert_eq!((found.format, found.size()), (format, size));
        // One that is cut off is no picture, and nothing goes wrong.
        for end in 0..bytes.len() {
            measured(&bytes[..end]);
        }
        assert_eq!(measured(&bytes[..8]), None);
    }
    assert_eq!(measured(b""), None);
    assert_eq!(measured(b"just a text"), None);
}

#[test]
fn a_photo_says_which_way_up_it_is() {
    for is_big in [false, true] {
        for (number, size) in [
            (1, (640, 480)),
            (3, (640, 480)),
            (6, (480, 640)),
            (99, (640, 480)),
        ] {
            let photo = jpeg(&[(0xE0, vec![0; 14]), (0xE1, exif(is_big, number))]);
            let found = measured(&photo).expect("a picture");
            assert_eq!(found.size(), size, "{number} {is_big}");
        }
    }
    // Two rows of three pixels, by the numbers of Exif.
    let pixel = |own: u8| [own, 0, 0, 255];
    let picture: Vec<u8> = (1..=6).flat_map(pixel).collect();
    for (number, expected) in [
        (1, [1, 2, 3, 4, 5, 6]),
        (2, [3, 2, 1, 6, 5, 4]),
        (3, [6, 5, 4, 3, 2, 1]),
        (4, [4, 5, 6, 1, 2, 3]),
        (5, [1, 4, 2, 5, 3, 6]),
        (6, [4, 1, 5, 2, 6, 3]),
        (7, [6, 3, 5, 2, 4, 1]),
        (8, [3, 6, 2, 5, 1, 4]),
    ] {
        let turned = Turn::of(number).done(picture.clone(), (3, 2));
        let first: Vec<u8> = turned.as_chunks::<4>().0.iter().map(|own| own[0]).collect();
        assert_eq!(first, expected, "{number}");
    }
}

#[test]
fn a_drawing_says_its_size_in_its_first_tag() {
    for (text, size) in [
        ("<svg width=\"96\" height='48'>", Some((96, 48))),
        (
            "<?xml version=\"1.0\"?>\n<!DOCTYPE svg>\n<svg viewBox=\"0 0 24 12\">",
            Some((24, 12)),
        ),
        (
            "\u{FEFF}<!-- a < b -->\n<svg width=\"48\" viewBox=\"0,0,24,12\" >",
            Some((48, 24)),
        ),
        (
            "<svg height=\"1in\" viewBox=\"0 0 24 12\">",
            Some((192, 96)),
        ),
        (
            "<svg width=\"100%\" height=\"100%\" viewBox=\"0 0 16 16\">",
            Some((16, 16)),
        ),
        (
            "<svg stroke-width=\"2\" width=\"10pt\" height=\"30px\">",
            Some((13, 30)),
        ),
        ("<svg>", Some((300, 150))),
        ("<svg width=\"0\" height=\"0\">", Some((1, 1))),
        ("<html><svg width=\"1\" height=\"1\">", None),
        ("<svg width=\"1\"", None),
        ("a <svg>", None),
    ] {
        let found = measured(text.as_bytes()).map(|own| own.size());
        assert_eq!(found, size, "{text}");
    }
}

#[test]
fn a_picture_comes_from_the_folder_and_from_nowhere_else() {
    let root = Path::new("/project");
    let folder = Path::new("/project/docs");
    for (text, expected) in [
        ("a.png", Some("/project/docs/a.png")),
        (
            "./b/../a%20b.png?raw=true#top",
            Some("/project/docs/a b.png"),
        ),
        ("../assets/a.png", Some("/project/assets/a.png")),
        ("/assets/a.png", Some("/project/assets/a.png")),
        ("%C3%A4.png", Some("/project/docs/\u{e4}.png")),
        ("100%.png", Some("/project/docs/100%.png")),
        ("../../project/a.png", Some("/project/a.png")),
        // What lies outside, and what leads to a server, a drive or the network.
        ("../../a.png", None),
        ("../../../../../a.png", None),
        ("..", None),
        ("", None),
        ("#top", Some("/project/docs")),
        ("https://a.ch/b.png", None),
        ("HTTP://a.ch/b.png", None),
        ("//a.ch/b.png", None),
        ("%2F%2Fa.ch/b.png", None),
        ("\\\\a.ch\\b\\c.png", None),
        ("a\\b.png", None),
        ("C:/a.png", None),
        ("c%3A/a.png", None),
        ("file:///a.png", None),
        ("data:image/png;base64,AAAA", None),
        ("a.png:stream", None),
        ("a%00.png", None),
    ] {
        let found = file_in(text, folder, root);
        assert_eq!(found.as_deref(), expected.map(Path::new), "{text}");
    }
    assert!(is_address("mailto:a@example.org") && !is_address("a/b:c") && !is_address("a.png"));
    assert_eq!(path_in("a%2"), "a%2");
}

#[test]
fn only_a_file_with_a_picture_is_read() {
    let place = Place::new("pictures");
    std::fs::write(place.join("a.gif"), b"GIF89a\x02\0\x03\0").expect("a file");
    place.write("b.gif", "no picture");
    let (bytes, found) = read(&place.join("a.gif"), &place.0).expect("a picture");
    assert_eq!((bytes.len(), found.size()), (10, (2, 3)));
    for name in ["b.gif", "none.gif", "."] {
        assert!(read(&place.join(name), &place.0).is_none(), "{name}");
    }
    // One without pixels, and one with more than there can be.
    for size in [[0, 0, 3, 0], [0xFF; 4]] {
        let mut bytes = b"GIF89a".to_vec();
        bytes.extend(size);
        std::fs::write(place.join("c.gif"), &bytes).expect("a file");
        assert!(read(&place.join("c.gif"), &place.0).is_none(), "{size:?}");
    }
    // The system gives as many pixels as it was asked for, or none.
    let decode = |_: &[u8], _: Format, _: (u32, u32), (width, height): (u32, u32)| {
        Some(vec![7; 4 * width as usize * height as usize])
    };
    let picture = found.at(&bytes, (4, 6), decode).expect("a picture");
    assert_eq!((picture.width, picture.height), (4, 6));
    assert_ne!(found.at(&bytes, (4, 6), decode), Some(picture));
    assert_eq!(
        found.at(&bytes, (4, 6), |_, _, _, _| Some(vec![0; 9])),
        None
    );
    assert_eq!(found.at(&bytes, (4, 6), |_, _, _, _| None), None);
    // Too few are none either for one that is to be turned.
    let photo = measured(&jpeg(&[(0xE1, exif(true, 6))])).expect("a picture");
    assert_eq!(
        photo.at(&bytes, (4, 6), |_, _, _, _| Some(vec![0; 9])),
        None
    );
    let as_it_lies = |_: &[u8], _: Format, _: (u32, u32), size: (u32, u32)| {
        assert_eq!(size, (6, 4));
        Some(vec![0; 96])
    };
    let picture = photo.at(&bytes, (4, 6), as_it_lies).expect("a picture");
    assert_eq!((picture.width, picture.height), (4, 6));
    assert_eq!(Bitmap::new(0, 1, Vec::new()), None);
}

/// A link could lead to a server, which would learn that somebody reads the text.
#[test]
fn a_link_on_the_way_to_a_picture_is_not_followed() {
    let place = Place::new("pictures-link");
    place.write("other/keep", "");
    std::fs::write(place.join("other/a.gif"), b"GIF89a\x02\0\x03\0").expect("a file");
    place.write("own/keep", "");
    assert!(read(&place.join("other/a.gif"), &place.0).is_some());
    // Behind the first link nothing more is asked.
    let way = way_to(Path::new("/a/b/c/d.png"), Path::new("/a"));
    assert_eq!(way, ["/a/b", "/a/b/c", "/a/b/c/d.png"].map(Path::new));
    place.link("own/there", &place.join("other"));
    let behind = place.join("own/there/a.gif");
    assert!(behind.is_file());
    assert!(read(&behind, &place.0).is_none());
    assert_eq!(stamp_of(&behind, &place.0), None);
    assert!(stamp_of(&place.join("other/a.gif"), &place.0).is_some());
    assert_eq!(stamp_of(&place.join("other"), &place.0), None);
}

/// Whatever leads out of a drawing is gone before a system gets it.
#[test]
fn a_drawing_keeps_to_itself() {
    let alone = |text: &str| {
        let own = svg::alone(text.as_bytes().to_vec());
        own.map(|own| String::from_utf8(own).expect("a text"))
    };
    // What it needs of itself stays as it is.
    let whole = "<svg xmlns=\"http://www.w3.org/2000/svg\"><style>a{fill:url(#b)}</style>\
                 <use href=\"#c\"/><image xlink:href='data:image/gif;base64,R0lGODlhQAHwAA=='/>\
                 <text baseline-shift=\"2\">1 &lt; 2 &#39;&#160;&#x2019;</text></svg>";
    assert_eq!(alone(whole).as_deref(), Some(whole));
    for (text, gone) in [
        ("<image href=\"https://a.ch/b.png\"/>", "https://a.ch/b.png"),
        ("<image xlink:href = 'file:///c'/>", "file:///c"),
        ("<use HREF=\"b.svg#c\"/>", "b.svg#c"),
        (
            "<use href='#c' xml:base=\"http://a.ch/b.svg\"/>",
            "http://a.ch/b.svg",
        ),
        (
            "<image href=\"data:image/svg+xml,<svg/>\"/>",
            "data:image/svg+xml,<svg/>",
        ),
        ("<script src=\"d.js\"/>", "d.js"),
        (
            "<a style=\"fill:URL( 'http://a.ch/#b' )\"/>",
            " 'http://a.ch/#b' ",
        ),
        ("<style>@import \"b.css\";</style>", "@import"),
        ("<style>u\\72l(b)</style>", "\\"),
        ("<image href=\"&#160;b\"/>", "&#160;b"),
    ] {
        let expected = text.replacen(gone, &" ".repeat(gone.len()), 1);
        assert_eq!(alone(text), Some(expected), "{text}");
    }
    assert_eq!(
        alone("<a href=\"b\"/><a href=\"#c\"/><a href=\"d\"/>").as_deref(),
        Some("<a href=\" \"/><a href=\"#c\"/><a href=\" \"/>")
    );
    // Letters that stand as numbers or behind names could be any of these.
    for text in [
        "<style>&#117;rl(b)</style>",
        "<a style=\"fill:ur&#x6C;(b)\"/>",
        "<!DOCTYPE svg [<!ENTITY a SYSTEM \"file:///b\">]><svg/>",
        "<!DOCTYPE svg [<!ENTITY a \"rl(\">]><svg/>",
        "<!DOCTYPE svg [<!ENTITY % a \"http://a.ch\">]><svg/>",
        "<!DOCTYPE svg [<!ENTITY a \"http://a.ch\"><!ENTITY b \"http&a;&a;\">]><svg/>",
        "<!ENTITY",
        // What has no end is not drawn.
        "<image href=\"b",
        "<svg><!-- <use href=\"#a\"/>",
    ] {
        assert_eq!(alone(text), None, "{text}");
    }
    let usual = "<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://a.ch/b.dtd\" \
                 [<!ENTITY ns_svg \"http://www.w3.org/2000/svg\">]><svg xmlns=\"&ns_svg;\"/>";
    assert_eq!(alone(usual).as_deref(), Some(usual));
    // A long address for a short name makes a small file a large one.
    let named = |count: usize| {
        let address = format!("http://a.ch/{}", "b".repeat(2000));
        let names = "<a b=\"&c;\"/>".repeat(count);
        let text = format!("<!DOCTYPE svg [<!ENTITY c \"{address}\">]><svg>{names}</svg>");
        alone(&text).is_some()
    };
    assert!(named(8000) && !named(9000));
    // It is what is read.
    let place = Place::new("pictures-alone");
    place.write(
        "a.svg",
        "<svg width=\"1\" height=\"1\"><image href=\"b.png\"/></svg>",
    );
    let (bytes, _) = read(&place.join("a.svg"), &place.0).expect("a picture");
    assert!(!String::from_utf8_lossy(&bytes).contains("b.png"));
}

/// Somebody can write a drawing of two kilobytes that takes all memory and never ends.
#[test]
fn a_drawing_shows_its_parts_only_so_often() {
    let is_drawn = |inside: &str| {
        let text = format!("<svg xmlns=\"http://www.w3.org/2000/svg\">{inside}</svg>");
        svg::alone(text.into_bytes()).is_some()
    };
    // Each level shows the one before as often as `count` says.
    let levels = |levels: usize, count: usize, shows: &dyn Fn(usize) -> String| {
        let mut text = "<g id=\"a0\"><rect width=\"1\" height=\"1\"/></g>".to_owned();
        for level in 1..=levels {
            let shown = shows(level - 1).repeat(count);
            let _ = write!(text, "<g id=\"a{level}\">{shown}</g>");
        }
        text
    };
    let by_use = |level: usize| format!("<use xlink:href=\"#a{level}\"/>");
    let by_outline = |level: usize| format!("<g clip-path=\"url( '#a{level}' )\"/>");
    let by_style = |level: usize| format!("<g style='fill:red;mask:url(&quot;#a{level}&quot;)'/>");
    for shows in [&by_use as &dyn Fn(usize) -> String, &by_outline, &by_style] {
        assert!(is_drawn(&levels(3, 10, shows)));
        assert!(!is_drawn(&levels(5, 10, shows)) && !is_drawn(&levels(60, 2, shows)));
    }
    // A plot with thousands of letters, each of which is a shape that stands there once.
    let letters = "<use x=\"1\" xlink:href=\"#a0\"/>".repeat(20_000);
    assert!(is_drawn(&(levels(0, 0, &by_use) + &letters)));
    // Many parts that stand in the file are as many as the file has.
    assert!(is_drawn(&"<rect/>".repeat(100_000)));
    // One name that thousands of parts have and thousands show: to write down which shows
    // which would take gigabytes.
    let same = "<g id=\"a\"/>".repeat(30_000) + &"<use href=\"#a\"/>".repeat(30_000);
    assert!(!is_drawn(&same));
    let some = "<g id=\"a\"/>".repeat(100) + &"<use href=\"#a\"/>".repeat(100);
    assert!(is_drawn(&some));
    for text in [
        // In a circle.
        "<g id=\"a\"><use href=\"#a\"/></g>",
        "<g id=\"a\"><use href=\"#b\"/></g><g id=\"b\"><use href=\"#a\"/></g>",
        // By a name that is written in another way.
        "<g id=\"\u{E9}\"/><use href=\"#&#xE9;\"/>",
    ] {
        assert!(!is_drawn(text), "{text}");
    }
    // What stands in a comment shows nothing, and an end within quotes is none.
    let hidden = format!(
        "<!-- <g id=\"b\"> --><![CDATA[ <use href=\"#a4\"/> ]]>{}",
        levels(3, 10, &by_use)
    );
    assert!(is_drawn(&hidden));
    let quoted = levels(5, 10, &by_use).replace("<g id", "<g class='>' id");
    assert!(!is_drawn(&quoted));
}

/// `bytes` as four letters for three of them.
fn to_base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for part in bytes.chunks(3) {
        let of = |at: usize| u32::from(part.get(at).copied().unwrap_or(0));
        let bits = of(0) << 16 | of(1) << 8 | of(2);
        for letter in 0..4 {
            let is_there = letter <= part.len();
            let own = LETTERS[(bits >> (18 - 6 * letter) & 63) as usize];
            text.push(if is_there { char::from(own) } else { '=' });
        }
    }
    text
}

#[test]
fn a_picture_in_a_drawing_is_measured() {
    let is_drawn = |address: &str, count: usize| {
        let picture = format!("<image id=\"a\" xlink:href=\"{address}\"/>");
        let again = "<use href=\"#a\"/>".repeat(count);
        svg::alone(format!("<svg>{picture}{again}</svg>").into_bytes()).is_some()
    };
    // GIFs with 320 by 240 and with 65,535 by 65,535 pixels.
    assert!(is_drawn("data:image/gif;base64,R0lGODlhQAHwAA==", 100));
    assert!(is_drawn(
        "data:image/gif;BASE64, R0lG&#10;ODlh\nQAHwAA== ",
        100
    ));
    assert!(!is_drawn("data:image/gif;base64,R0lGODlh/////w==", 0));
    // One of 8,000 by 8,000 may show, but not again and again.
    let large = "data:image/gif;base64,R0lGODlhQB9AHw==";
    assert!(is_drawn(large, 1) && !is_drawn(large, 100));
    // Several whose pixels together are more than a number holds.
    let mut png = b"\x89PNG\r\n\x1A\n\0\0\0\rIHDR".to_vec();
    png.extend([0xFF; 8]);
    let many = |count: usize, address: &str| {
        let picture = format!("<image href=\"{address}\"/>").repeat(count);
        svg::alone(format!("<svg>{picture}</svg>").into_bytes()).is_some()
    };
    let huge = format!("data:image/png;base64,{}", to_base64(&png));
    assert!((1..5).all(|count| !many(count, &huge)));
    assert!(many(1, large) && !many(2, large));
    for address in [
        "data:image/gif,GIF89a",
        "data:image/png;base64,AA",
        "data:image/gif;base64,R0lGODlh!!QAHwAA==",
        "data:image/tiff;base64,SUkqAAgAAAA=",
        "data:image/gif;base64,R0lGODlhQAHwAA==R0lGODlh",
    ] {
        assert!(!is_drawn(address, 0), "{address}");
    }
}

#[test]
fn a_text_without_a_folder_has_no_files() {
    let nowhere = Path::new("");
    assert_eq!(file_in("a.png", nowhere, nowhere), None);
    assert_eq!(path_of("a.png", nowhere, nowhere), None);
    assert_eq!(path_of("/a.png", nowhere, nowhere), None);
}

/// A page can come from anybody, and its pictures with it.
#[test]
fn a_damaged_picture_is_measured_soon() {
    let svg = "<?xml version=\"1.0\"?><!DOCTYPE svg><svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 9 9\" \
               width=\"9px\"><defs><g id=\"a\"><path d=\"M1 1h7v7z\"/></g><image href=\"data:image/png;base64,\
               iVBORw0KGgo=\"/></defs><use href=\"#a\"/><style>a{fill:url(#b)}</style></svg>";
    crate::testing::outlives(&[svg], 0x0576, |bytes| {
        let _ = super::measured(bytes).map(|own| own.size());
        let _ = super::svg::alone(bytes.to_vec());
    });
    // The kinds that begin with a number, and what follows it is anything.
    let starts: [&[u8]; 5] = [
        b"\x89PNG\r\n\x1A\n\0\0\0\rIHDR\0\0\0\x10\0\0\0\x10",
        b"\xFF\xD8\xFF\xE1\0\x20Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\xFF\xC0\0\x11\x08\0\x10\0\x10",
        b"GIF89a\x10\0\x10\0",
        b"RIFF\x24\0\0\0WEBPVP8X\x0A\0\0\0\0\0\0\0\x0F\0\0\x0F\0\0",
        b"BM\0\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0\x10\0\0\0\x10\0\0\0",
    ];
    let mut random = crate::testing::Random(0x9_1C7);
    for _ in 0..4000 {
        let bytes = crate::testing::damaged(random.pick(&starts), &mut random);
        let _ = super::measured(&bytes).map(|own| own.size());
    }
}
