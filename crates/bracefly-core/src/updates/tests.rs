//! Tests of what a build learns of newer versions. A stand-in signs here; the layers of the
//! systems test the real signatures.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex};

use super::{Fault, Pair, SYSTEM, Source, Update, Version};
use crate::facts::Build;
use crate::system_error::SystemError;
use crate::testing::{Place, in_base64};
use crate::ui::Language;
use crate::web::{Answer, Asker, Request};

/// The key of the tests, 64 times the number one.
pub(crate) const KEY: &str =
    "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQ==";
const ADDRESS: &str = "https://example.org/o/bracefly/releases/latest/download/update.txt";

/// The signature of `data` with the key `key`, which nobody else than a test takes for one.
pub(crate) fn signed(key: &Pair, data: &[u8]) -> Pair {
    let mut own = [0; 64];
    for (index, part) in own.chunks_mut(8).enumerate() {
        let mut hasher = DefaultHasher::new();
        (key, data, index).hash(&mut hasher);
        part.copy_from_slice(&hasher.finish().to_be_bytes());
    }
    own
}

pub(crate) fn verify(key: &Pair, data: &[u8], signature: &Pair) -> bool {
    signed(key, data) == *signature
}

/// The description of the release `version` whose file for this system is `file` with
/// `data`.
pub(crate) fn described(version: &str, file: &str, data: &[u8]) -> Vec<u8> {
    let of = |data: &[u8]| in_base64(&signed(&[1; 64], data));
    let own = of(data);
    let text = format!(
        "version = \"{version}\"\n\n[linux]\nfile = \"other\"\nsignature = \"\"\n\n\
         [{SYSTEM}]\nfile = \"{file}\"\nsignature = \"{own}\"\n"
    );
    format!("{}\n{text}", of(text.as_bytes())).into_bytes()
}

fn source() -> Source {
    let build = Build {
        updates: ADDRESS,
        key: KEY,
        ..Build::default()
    };
    Source::of(&build).expect("a source")
}

/// A server with one file for each path, which notes what it was asked for.
fn server(files: Vec<(&str, Vec<u8>)>) -> (Asker, Arc<Mutex<Vec<Request>>>) {
    let files: Vec<(String, Vec<u8>)> = { files.into_iter() }
        .map(|(path, data)| (path.to_owned(), data))
        .collect();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let noted = Arc::clone(&asked);
    let ask = move |request: &Request| {
        noted.lock().expect("no panic").push(request.clone());
        let file = files.iter().find(|(path, _)| *path == request.path);
        Ok(match file {
            Some((_, data)) => Answer {
                status: 200,
                body: data.clone(),
            },
            None => Answer {
                status: 404,
                body: b"nothing".to_vec(),
            },
        })
    };
    (Arc::new(ask), asked)
}

const FOLDER: &str = "/o/bracefly/releases/latest/download";

fn newer_with(text: Vec<u8>, own: &str) -> Result<Option<(Version, String)>, Fault> {
    let path = format!("{FOLDER}/update.txt");
    let (ask, _) = server(vec![(path.as_str(), text)]);
    let own = Version::of(own).expect("a version");
    let found = source().newer(own, &ask, verify)?;
    Ok(found.map(|release| (release.version, release.file)))
}

#[test]
fn a_version_is_three_numbers() {
    let of = |text: &str| Version::of(text).map(|own| own.to_string());
    assert_eq!(of("1.20.3").as_deref(), Some("1.20.3"));
    for text in [
        "",
        "1",
        "1.2",
        "1.2.3.2026",
        "1.2.x",
        "1..3",
        "-1.2.3",
        "1.2.3-beta",
        " 1.2.3",
        "+1.2.3",
        "1.2.99999999999",
    ] {
        assert_eq!(of(text), None, "{text}");
    }
    let older = |one: &str, other: &str| Version::of(one) < Version::of(other);
    assert!(older("1.9.9", "1.10.0") && older("1.2.3", "2.0.0") && older("0.1.9", "0.1.10"));
    assert!(!older("1.2.3", "1.2.3"));
    assert_eq!(Version::own().to_string(), crate::VERSION);
}

#[test]
fn only_a_build_for_a_release_looks_somewhere() {
    let of = |updates, key| {
        Source::of(&Build {
            updates,
            key,
            ..Build::default()
        })
    };
    assert_eq!(of("", ""), None);
    assert_eq!(of(ADDRESS, ""), None);
    assert_eq!(of("", KEY), None);
    assert_eq!(of(ADDRESS, "AQEB"), None);
    let own = of(ADDRESS, KEY).expect("a source");
    assert_eq!(own.page(), "https://example.org/o/bracefly/releases/latest");
    // Without encryption only this computer is asked.
    assert_eq!(of("http://example.org/a/update.txt", KEY), None);
    let own = of("http://localhost:80/a/update.txt", KEY).expect("a source");
    assert_eq!(own.page(), "http://localhost:80/a");
    for address in [
        "example.org/a",
        "ftp://example.org/a/b",
        "ftp://localhost/a/b",
        "https://example.org",
    ] {
        assert_eq!(of(address, KEY), None, "{address}");
    }
}

#[test]
fn a_newer_release_is_found_and_its_file_fetched() {
    let name = "Bracefly-1.2.3.bin";
    let text = described("1.2.3", name, b"the program");
    let found = newer_with(text.clone(), "1.2.2").expect("an answer");
    assert_eq!(
        found,
        Some((Version::of("1.2.3").expect("one"), name.to_owned()))
    );
    // The same one and an older one are no news.
    assert_eq!(newer_with(text.clone(), "1.2.3"), Ok(None));
    assert_eq!(newer_with(text.clone(), "2.0.0"), Ok(None));
    let paths = [format!("{FOLDER}/update.txt"), format!("{FOLDER}/{name}")];
    let (ask, asked) = server(vec![
        (paths[0].as_str(), text),
        (paths[1].as_str(), b"the program".to_vec()),
    ]);
    let own = Version::default();
    let release = source()
        .newer(own, &ask, verify)
        .expect("an answer")
        .expect("one");
    let data = source().fetched(&release, &ask, verify);
    assert_eq!(data, Ok(b"the program".to_vec()));
    assert!(source().is_of(&release, b"the program", verify));
    assert!(!source().is_of(&release, b"the programs", verify));
    // Nothing goes along that tells of the user, and the requests may go on.
    let asked = asked.lock().expect("no panic");
    for (request, path) in asked.iter().zip(&paths) {
        assert_eq!((&request.path, &*request.host), (path, "example.org"));
        assert!(request.follows && !request.is_plain && request.body.is_none());
        assert_eq!(
            request.headers,
            [("User-Agent".to_owned(), "Bracefly".to_owned())]
        );
    }
}

#[test]
fn what_the_project_did_not_sign_counts_for_nothing() {
    let good = described("9.0.0", "Bracefly.exe", b"data");
    assert!(newer_with(good.clone(), "1.0.0").is_ok());
    let first = good.iter().position(|own| *own == b'\n').expect("a line");
    // Another version, another file, another key, a line too many, half of it.
    let mut other = good.clone();
    let at = first + b"\nversion = \"".len();
    other[at] = b'8';
    let mut foreign = good.clone();
    foreign[0] = if foreign[0] == b'A' { b'B' } else { b'A' };
    let longer = [good.clone(), b"\n".to_vec()].concat();
    let unsigned = good[first + 1..].to_vec();
    for text in [
        other,
        foreign,
        longer,
        unsigned,
        good[..good.len() - 1].to_vec(),
        good[..first].to_vec(),
        Vec::new(),
        b"\n".to_vec(),
        vec![0xFF; 100],
    ] {
        let shown = String::from_utf8_lossy(&text).into_owned();
        assert_eq!(newer_with(text, "1.0.0"), Err(Fault::Foreign), "{shown}");
    }
    // The file of a release that somebody changed on the way.
    let paths = [
        format!("{FOLDER}/update.txt"),
        format!("{FOLDER}/Bracefly.exe"),
    ];
    let (ask, _) = server(vec![
        (paths[0].as_str(), good),
        (paths[1].as_str(), b"date".to_vec()),
    ]);
    let found = source().newer(Version::default(), &ask, verify);
    let release = found.expect("an answer").expect("one");
    assert_eq!(
        source().fetched(&release, &ask, verify),
        Err(Fault::Foreign)
    );
}

/// The project signed it, but the name leads elsewhere or something is missing.
#[test]
fn a_release_has_a_plain_name_and_all_that_belongs_to_it() {
    let long = "a".repeat(101);
    for name in [
        "",
        "..",
        ".hidden",
        "a.",
        "../a.exe",
        "a/b.exe",
        "a\\\\b.exe",
        "C:a.exe",
        "a b.exe",
        "a\u{202E}exe.txt",
        &long,
    ] {
        let text = described("9.0.0", name, b"data");
        assert_eq!(newer_with(text, "1.0.0"), Err(Fault::Foreign), "{name}");
    }
    let signed = |text: &str| {
        let own = in_base64(&signed(&[1; 64], text.as_bytes()));
        format!("{own}\n{text}").into_bytes()
    };
    for text in [
        String::new(),
        "version = \"9.0.0\"\n".to_owned(),
        format!("version = 9\n[{SYSTEM}]\nfile = \"a\"\nsignature = \"{KEY}\"\n"),
        format!("version = \"9.0\"\n[{SYSTEM}]\nfile = \"a\"\nsignature = \"{KEY}\"\n"),
        format!("version = \"9.0.0\"\n[{SYSTEM}]\nfile = \"a\"\n"),
        format!("version = \"9.0.0\"\n[{SYSTEM}]\nfile = \"a\"\nsignature = \"AQEB\"\n"),
        format!("version = \"9.0.0\"\n[other]\nfile = \"a\"\nsignature = \"{KEY}\"\n"),
        "no TOML".to_owned(),
    ] {
        assert_eq!(
            newer_with(signed(&text), "1.0.0"),
            Err(Fault::Foreign),
            "{text}"
        );
    }
    let whole = format!("version = \"9.0.0\"\n[{SYSTEM}]\nfile = \"a\"\nsignature = \"{KEY}\"\n");
    assert!(newer_with(signed(&whole), "1.0.0").is_ok());
}

#[test]
fn a_server_that_does_not_help_is_told_of() {
    let (ask, _) = server(Vec::new());
    let found = source().newer(Version::default(), &ask, verify);
    assert_eq!(found, Err(Fault::Refused(404)));
    let away: Asker = Arc::new(|_: &Request| Err(SystemError::Unreachable));
    let found = source().newer(Version::default(), &away, verify);
    assert_eq!(found, Err(Fault::Unreached(SystemError::Unreachable)));
    let said = |fault: Fault| {
        [Language::English, Language::SwissGerman].map(|language| fault.message(language))
    };
    assert_eq!(
        said(Fault::Refused(503)),
        [
            "The server responded with 503",
            "Der Server antwortete mit 503"
        ]
    );
    assert_eq!(
        said(Fault::Unreached(SystemError::Unreachable)),
        [
            "The network or the server is not reachable",
            "Das Netzwerk oder der Server ist nicht erreichbar"
        ]
    );
    assert_eq!(
        said(Fault::Foreign),
        [
            "The signature of the update is invalid",
            "Die Signatur des Updates ist ungültig"
        ]
    );
}

/// What starts is what was looked at: until then nobody puts another file in its place.
#[test]
fn an_update_is_held_from_the_look_at_it_to_its_start() {
    let place = Place::new("updates-held");
    place.write("setup.exe", "whole");
    let file = place.join("setup.exe");
    let is_whole = |data: &[u8]| data == b"whole";
    let update = Update::of(&file, true, is_whole).expect("an update");
    assert_eq!((&update.file, update.starts_again), (&file, true));
    #[cfg(windows)]
    {
        assert!(std::fs::write(&file, "other").is_err());
        assert!(std::fs::remove_file(&file).is_err());
        assert!(std::fs::rename(&file, place.join("old.exe")).is_err());
    }
    assert_eq!(std::fs::read(&file).expect("it can be read"), b"whole");
    drop(update);
    place.write("setup.exe", "half");
    assert!(Update::of(&file, true, is_whole).is_none());
    assert!(Update::of(&place.join("none.exe"), true, |_| true).is_none());
}

/// Nobody but the project signs one, and yet a server says what is in it before that.
#[test]
fn a_damaged_description_is_no_release() {
    let text = "version = \"9.0.0\"\n\n[windows-x64]\nfile = \"Bracefly-9.0.0-x64-Setup.exe\"\nsignature = \"AAAA\"\n\
                \n[macos-arm64]\nfile = \"Bracefly-9.0.0-arm64.dmg\"\nsignature = \"AAAA\"\n";
    let text = format!("{}\n{text}", in_base64(&[7; 64]));
    crate::testing::outlives(&[&text], 0x0BDA, |text| {
        for is_signed in [false, true] {
            let verify = if is_signed {
                |_: &Pair, _: &[u8], _: &Pair| true
            } else {
                |_: &Pair, _: &[u8], _: &Pair| false
            };
            let release = source().read(text, verify);
            assert!(is_signed || release.is_none());
        }
    });
}
