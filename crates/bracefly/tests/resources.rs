//! What the program carries besides its code: the icon in the files for both
//! systems, and on Windows the resources that `build.rs` makes.

const WINDOWS_ICON: &[u8] = include_bytes!("../../../assets/icon/bracefly.ico");
const MACOS_ICON: &[u8] = include_bytes!("../../../assets/icon/bracefly.icns");

/// The number at `at` in `bytes`, of `N` bytes, the lowest first.
fn number<const N: usize>(bytes: &[u8], at: usize) -> usize {
    let bytes = &bytes[at..at + N];
    bytes
        .iter()
        .rev()
        .fold(0, |sum, byte| sum << 8 | usize::from(*byte))
}

/// The side of the square PNG picture `picture`, if it is one with colors
/// and transparency.
fn side_of_png(picture: &[u8]) -> Option<usize> {
    let picture = picture.strip_prefix(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")?;
    let side = |at: usize| u32::from_be_bytes(picture[at..at + 4].try_into().expect("four bytes"));
    (side(0) == side(4) && picture[8..10] == [8, 6]).then_some(side(0) as usize)
}

/// The pictures of the icon for Windows with their sides.
fn pictures_for_windows() -> Vec<(usize, &'static [u8])> {
    assert_eq!(WINDOWS_ICON[..4], [0, 0, 1, 0]);
    let count = number::<2>(WINDOWS_ICON, 4);
    let entries = (0..count).map(|index| 6 + 16 * index);
    entries
        .map(|entry| {
            let side = match WINDOWS_ICON[entry] {
                0 => 256,
                side => usize::from(side),
            };
            let start = number::<4>(WINDOWS_ICON, entry + 12);
            let length = number::<4>(WINDOWS_ICON, entry + 8);
            (side, &WINDOWS_ICON[start..start + length])
        })
        .collect()
}

/// Windows shrinks or stretches the next best picture when the one it wants
/// is missing. Those that a window loads at the start are no PNG, which needs
/// a decoder.
#[test]
fn the_icon_for_windows_has_a_picture_for_every_place() {
    let pictures = pictures_for_windows();
    let sides: Vec<usize> = pictures.iter().map(|(side, _)| *side).collect();
    // Title bar, taskbar, Start menu and desktop, each at the scales of a
    // screen from 100 to 400 percent, and the largest view of Explorer.
    let title_bar = [16, 20, 24, 28, 32, 36, 40, 48, 64];
    let taskbar = [24, 30, 36, 42, 48, 54, 60, 72, 96];
    let start_menu = [32, 40, 48, 56, 64, 72, 80, 96, 128];
    let desktop = [48, 60, 72, 96, 120, 144, 192, 256];
    let places = [&title_bar[..], &taskbar, &start_menu, &desktop].concat();
    for side in places {
        assert!(sides.contains(&side), "{side}");
    }
    // A window has a small icon and one of twice the side.
    let at_the_start = [16, 20, 24, 28, 32].map(|side| [side, 2 * side]);
    let at_the_start = at_the_start.concat();
    for (side, picture) in pictures {
        if at_the_start.contains(&side) {
            // The header, twice the height, 32 bits; the pixels, the mask.
            let header = [0, 4, 8].map(|at| number::<4>(picture, at));
            assert_eq!(header, [40, side, 2 * side]);
            assert_eq!(number::<2>(picture, 14), 32);
            let mask = side.div_ceil(32) * 4 * side;
            assert_eq!(picture.len(), 40 + 4 * side * side + mask);
        } else {
            assert_eq!(side_of_png(picture), Some(side));
        }
    }
}

/// Explorer, the taskbar and the task manager read these from the program.
#[cfg(all(windows, target_env = "msvc"))]
#[test]
fn the_program_for_windows_has_its_icon_its_version_and_its_manifest() {
    // Each byte as a character, since the library searches only texts fast.
    let latin = |bytes: &[u8]| {
        bytes
            .iter()
            .map(|byte| char::from(*byte))
            .collect::<String>()
    };
    let program = std::fs::read(env!("CARGO_BIN_EXE_bracefly")).expect("the program");
    let program = latin(&program);
    let has = |bytes: &[u8]| program.contains(&latin(bytes));
    for (side, picture) in pictures_for_windows() {
        assert!(has(picture), "{side}");
    }
    let version = env!("CARGO_PKG_VERSION");
    for (name, value) in [
        ("FileDescription", "Bracefly"),
        ("FileVersion", version),
        ("OriginalFilename", "bracefly.exe"),
        ("ProductName", "Bracefly"),
        ("ProductVersion", version),
    ] {
        // A value begins at a multiple of four bytes, so that one zero or
        // two stand before it.
        let found = ["\0", "\0\0"].iter().any(|zeros| {
            let text = format!("{name}{zeros}{value}\0");
            let wide: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
            has(&wide)
        });
        assert!(found, "{name}");
    }
    // The same as four numbers, for the file and for the product, behind the
    // mark of the block and its own version.
    let [major, minor, patch] = [0, 1, 2].map(|index| {
        let part = version.split('.').nth(index).expect("three numbers");
        part.parse::<u16>().expect("a number").to_le_bytes()
    });
    let numbers = [minor, major, [0, 0], patch].concat();
    let block = [0xFEEF_04BD_u32.to_le_bytes(), 0x0001_0000_u32.to_le_bytes()].concat();
    assert!(has(&[block, numbers.clone(), numbers].concat()));
    let manifest = format!(r#"name="Bracefly" version="{version}.0""#);
    for text in [manifest.as_str(), "PerMonitorV2", "longPathAware"] {
        assert!(has(text.as_bytes()), "{text}");
    }
}

/// macOS takes a size from the code of its picture, so a picture of another
/// size would show too large or too small.
#[test]
fn the_icon_for_macos_has_each_size_once_and_for_retina_displays() {
    let length = |at: usize| {
        let bytes = MACOS_ICON[at..at + 4].try_into().expect("four bytes");
        u32::from_be_bytes(bytes) as usize
    };
    assert_eq!(MACOS_ICON[..4], *b"icns");
    assert_eq!(length(4), MACOS_ICON.len());
    let mut kinds = Vec::new();
    let mut at = 8;
    while at < MACOS_ICON.len() {
        let next = at + length(at + 4);
        let kind = str::from_utf8(&MACOS_ICON[at..at + 4]).expect("a code");
        kinds.push((kind, side_of_png(&MACOS_ICON[at + 8..next])));
        at = next;
    }
    // 128, 256 and 512 points.
    let once = [("ic07", 128), ("ic08", 256), ("ic09", 512)];
    let retina = [("ic13", 256), ("ic14", 512), ("ic10", 1024)];
    assert_eq!(kinds.len(), 6);
    for (kind, side) in once.into_iter().chain(retina) {
        assert!(kinds.contains(&(kind, Some(side))), "{kind}");
    }
}

/// The bundle has the program and the icon under the names that its property
/// list says.
#[test]
fn the_bundle_for_macos_has_the_program_and_the_icon() {
    let list = include_str!("../macos/Info.plist");
    for (key, name) in [
        ("CFBundleExecutable", "bracefly"),
        ("CFBundleIconFile", "bracefly"),
        ("CFBundleName", "Bracefly"),
    ] {
        let entry = format!("<key>{key}</key>\n\t<string>{name}</string>");
        assert!(list.contains(&entry), "{key}");
    }
    let script = include_str!("../../../scripts/bundle-macos.sh");
    for line in [
        "cp target/release/bracefly \"$app/Contents/MacOS/bracefly\"",
        "cp assets/icon/bracefly.icns \"$app/Contents/Resources/\"",
    ] {
        assert!(script.contains(line), "{line}");
    }
}
