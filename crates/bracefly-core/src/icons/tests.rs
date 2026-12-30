use super::paths::tests::is_read;
use super::{EXTENSIONS, Icon, NAMES, Tint, rasterize};
use crate::frame::Color;
use crate::lang::{BUILT_IN, Language, extensions};
use crate::theme::{Appearance, TokenKind};

/// Every icon that has a drawing.
pub(crate) fn all() -> Vec<Icon> {
    let mut all = vec![
        Icon::Files,
        Icon::Find,
        Icon::Settings,
        Icon::History,
        Icon::Branch,
        Icon::Terminal,
        Icon::Look,
        Icon::Letter,
        Icon::Keyboard,
        Icon::Save,
        Icon::Languages,
        Icon::Shortcut,
        Icon::About,
        Icon::Shield,
        Icon::Lines,
        Icon::Halves,
        Icon::Preview,
        Icon::Done,
        Icon::Passed,
        Icon::Failed,
        Icon::Pending,
        Icon::Warning,
        Icon::Globe,
        Icon::Private,
        Icon::Server,
        Icon::People,
        Icon::Request,
        Icon::Fetch,
        Icon::Pull,
        Icon::Push,
        Icon::Run,
        Icon::Bug,
        Icon::Resume,
        Icon::StepOver,
        Icon::StepInto,
        Icon::StepOut,
        Icon::Stop,
        Icon::Here,
        Icon::Add,
        Icon::More,
        Icon::Hide,
        Icon::Close,
        Icon::Unsaved,
        Icon::Opened,
        Icon::Closed,
        Icon::Minimize,
        Icon::Maximize,
        Icon::Restore,
        Icon::CloseWindow,
        Icon::Folder,
        Icon::File,
        Icon::Text,
        Icon::Lock,
        Icon::Git,
        Icon::Picture,
        Icon::Archive,
        Icon::Document,
        Icon::Font,
        Icon::Media,
        Icon::Key,
        Icon::Table,
        Icon::Program,
        Icon::Function,
        Icon::Type,
        Icon::Field,
        Icon::Constant,
        Icon::Variable,
        Icon::Module,
    ];
    all.extend(BUILT_IN.map(Icon::Code));
    all
}

#[test]
fn every_icon_can_be_read_and_shows_something_inside_its_square() {
    for icon in all() {
        let parts = icon.parts();
        assert!(!parts.is_empty(), "{icon:?}");
        for part in parts {
            assert!(!part.shapes.is_empty(), "{icon:?}");
            for shape in &part.shapes {
                assert!(is_read(&shape.path), "{icon:?}: {}", shape.path);
            }
            for side in [16, 20, 24, 32, 48] {
                let bitmap = rasterize(&part.shapes, side).expect("something shows");
                assert_eq!((bitmap.width, bitmap.height), (side, side));
                assert_eq!(bitmap.data.len(), (side * side) as usize);
                // Nothing reaches the edge of the square.
                let last = side as usize - 1;
                let at_edge = bitmap.data.iter().enumerate().any(|(at, byte)| {
                    let (row, column) = (at / (last + 1), at % (last + 1));
                    *byte > 0x40
                        && [row, column]
                            .iter()
                            .any(|place| *place == 0 || *place == last)
                });
                assert!(!at_edge, "{icon:?} at {side}");
            }
        }
    }
}

/// A name in the list of suggestions has the colour there that it gets in the text.
#[test]
fn the_sign_of_a_name_has_the_colour_of_code() {
    for (icon, kind) in [
        (Icon::Function, TokenKind::Call),
        (Icon::Type, TokenKind::Type),
        (Icon::Field, TokenKind::Property),
    ] {
        for appearance in [Appearance::Light, Appearance::Dark] {
            let color = appearance.palette().token(kind);
            let parts = icon.parts();
            let letter = parts.last().expect("a letter");
            assert_eq!(letter.tint.color(appearance, color), color, "{icon:?}");
            assert!(letter.tint != Tint::Given, "{icon:?}");
        }
    }
}

#[test]
fn a_file_has_the_icon_of_its_name() {
    for (name, icon) in [
        ("main.rs", Icon::Code(Language::Rust)),
        ("MAIN.RS", Icon::Code(Language::Rust)),
        ("Cargo.toml", Icon::Code(Language::Toml)),
        ("Cargo.lock", Icon::Lock),
        ("package.json", Icon::Code(Language::Json)),
        ("package-lock.json", Icon::Lock),
        ("Dockerfile.dev", Icon::Code(Language::Dockerfile)),
        (".gitignore", Icon::Git),
        (".editorconfig", Icon::Code(Language::Ini)),
        ("logo.svg", Icon::Picture),
        ("a.tar.gz", Icon::Archive),
        ("LICENSE", Icon::Text),
        ("notes.txt", Icon::Text),
        ("notes.unknown", Icon::File),
        ("notes", Icon::File),
        ("png", Icon::File),
        ("a.", Icon::File),
        ("", Icon::File),
    ] {
        assert_eq!(Icon::of_file(name), icon, "{name}");
    }
}

#[test]
fn the_lists_of_names_are_in_small_letters_and_name_each_once() {
    let words = |list: &[(Icon, &[&'static str])]| -> Vec<&'static str> {
        list.iter()
            .flat_map(|(_, words)| words.iter().copied())
            .collect()
    };
    let mut known = words(EXTENSIONS);
    // Only a picture made of text belongs to a language, too.
    let shared: Vec<_> = extensions().filter(|one| known.contains(one)).collect();
    assert_eq!(shared, ["svg"]);
    known.extend(words(NAMES));
    for (index, word) in known.iter().enumerate() {
        assert_eq!(word.to_lowercase(), *word);
        assert!(!known[..index].contains(word), "{word}");
    }
}

#[test]
fn a_part_takes_the_opacity_of_the_icon() {
    let own = Tint::Own(
        Color::rgb(10, 20, 30),
        Color::rgb(40, 50, 60).with_alpha(100),
    );
    let asked = Color::rgb(1, 2, 3).with_alpha(51);
    let (light, dark) = (Appearance::Light, Appearance::Dark);
    assert_eq!(Tint::Given.color(light, asked), asked);
    assert_eq!(
        own.color(light, asked),
        Color::rgb(10, 20, 30).with_alpha(51)
    );
    assert_eq!(
        own.color(dark, asked),
        Color::rgb(40, 50, 60).with_alpha(20)
    );
    let whole = Color::rgb(1, 2, 3);
    assert_eq!(own.color(light, whole), Color::rgb(10, 20, 30));
}
