//! Tests of the folders of a repository: what in them leads to another computer, and which
//! files `git` does not know. `\\localhost` stands for another computer here, and nobody asks
//! it for a file.

use std::path::Path;

use super::{Index, Inside, KEPT, LONGEST, READ};
use crate::git::Repository;
#[cfg(windows)]
use crate::git::acts::Act;
use crate::git::config::Own;
use crate::git::reach::Reach;
#[cfg(windows)]
use crate::git::{Failure, State, Task};
#[cfg(windows)]
use crate::testing::Random;
use crate::testing::Trial;

const FAR: &str = "//localhost/bracefly-none";

fn around(trial: &Trial) -> Inside {
    Inside::around(&trial.repository(), &Own::default())
}

/// What the folders of the repository of `trial` lead to, those of `git` first.
fn far(trial: &Trial) -> Vec<String> {
    let reach = Reach::of(&trial.git, &trial.repository()).expect("settings");
    let mut far = [reach.links.far(), &reach.far, &around(trial).far].concat();
    far.sort();
    far.dedup();
    far
}

#[test]
fn a_repository_inside_that_leads_to_another_computer_is_found() {
    let Some(trial) = Trial::new("inside-far") else {
        return;
    };
    trial.write("src/a.txt", "1\n");
    assert_eq!(far(&trial), [""; 0]);
    let named = format!("gitdir: {FAR}/x\n");
    // One that nobody ignores, one that is ignored itself, and one in an ignored folder,
    // where `git` looks for none.
    trial.write(".gitignore", "/out/\n/build/\n");
    trial.write("src/deep/.git", &named);
    trial.write("out/.git", &named);
    trial.write("build/deep/.git", &named);
    // Another one, whose folder is here and names a common one elsewhere, and two that
    // lead nowhere else.
    trial.write("tools/.git/commondir", &format!("{FAR}/y\n"));
    trial.write("near/.git", "gitdir: ../src\n");
    trial.write("text/.git", "nothing of the kind\n");
    let expected = [
        format!("out/.git: {FAR}/x"),
        format!("src/deep/.git: {FAR}/x"),
        format!("tools/.git/commondir: {FAR}/y"),
    ];
    if cfg!(windows) {
        assert_eq!(far(&trial), expected);
    } else {
        // No other system signs in by itself.
        assert_eq!(far(&trial), [""; 0]);
    }
}

/// `git` has rules of its own for what an inner repository says of ignored files: one that is
/// none cannot hide what lies in it.
#[test]
#[cfg(windows)]
fn what_is_no_repository_hides_nothing() {
    let Some(trial) = Trial::new("inside-hides") else {
        return;
    };
    trial.write("a/.git/info/exclude", "/b/\n");
    trial.write("a/b/c/.git", &format!("gitdir: {FAR}/x\n"));
    assert_eq!(far(&trial), [format!("a/b/c/.git: {FAR}/x")]);
}

/// Beyond some folders nobody can say what is there, and the user is asked.
#[test]
#[cfg(windows)]
fn more_folders_than_anybody_looks_into_are_told() {
    let Some(trial) = Trial::new("inside-many") else {
        return;
    };
    for number in 0..super::FOLDERS {
        let folder = trial.root().join(format!("many/{}/{number}", number % 40));
        std::fs::create_dir_all(folder).expect("a folder");
    }
    let expected = format!("{}: ?", trial.root().display());
    assert_eq!(far(&trial), [expected]);
}

fn index_of(folder: &Path) -> Index {
    Index::of(folder, &Own::default())
}

/// What an index calls repositories.
fn modules_of(folder: &Path) -> Vec<String> {
    index_of(folder).modules.into_iter().collect()
}

/// `git` does not go through a link in the working tree, so nobody looks behind one that leads
/// away. But it asks for a file by its path before it asks whether a link stands in the place
/// of its folder. These links lead back to the test, where whoever follows them finds more.
#[test]
#[cfg(windows)]
fn a_link_to_another_computer_is_told_only_where_git_goes_through_it() {
    let Some(trial) = Trial::new("inside-links") else {
        return;
    };
    let named = format!("gitdir: {FAR}/x\n");
    trial.place.write("home/.git", &named);
    trial.place.write("home/a.txt", "far\n");
    trial.place.write("home/deep/.git", &named);
    trial.write("src/a.txt", "1\n");
    trial.write("src/deep/b.txt", "1\n");
    trial.commit("First");
    trial.write("near/.git", "gitdir: ../src\n");
    if !trial.place.link_away("work/away", "home") {
        return;
    }
    let entry = format!("160000,{},away/deep", "1".repeat(40));
    trial.act(&["update-index", "--add", "--cacheinfo", &entry]);
    let end = trial.place.away("home");
    // The folder of a file is one that it goes to, and what lies behind that is not looked at.
    assert_eq!(far(&trial), [format!("away: {end}")]);
    trial.act(&["update-index", "--force-remove", "away/deep"]);
    assert_eq!(far(&trial), [""; 0]);
    std::fs::remove_dir_all(trial.root().join("src")).expect("it goes");
    assert!(trial.place.link_away("work/src", "home"));
    // What leads there by the way of that folder is told of as well.
    assert_eq!(
        far(&trial),
        ["near/.git: ../src".to_owned(), format!("src: {end}")]
    );
}

/// Some files `git` reads in the folders of the files, by a name that everybody knows, and one
/// of them it follows where it is a link.
#[test]
#[cfg(windows)]
fn a_link_that_git_reads_by_its_name_is_told() {
    let Some(trial) = Trial::new("inside-names") else {
        return;
    };
    trial.write("src/a.txt", "1\n");
    trial.place.write("home/a.txt", "far\n");
    let end = trial.place.away("home/a.txt");
    let mut expected = Vec::new();
    for (name, is_read) in [
        (".gitmodules", true),
        ("src/.GitAttributes", true),
        ("src/.gitignore", true),
        (".mailmap", true),
        (".git-other", true),
        ("a.txt", false),
        ("git", false),
    ] {
        if !trial.place.link_away(&format!("work/{name}"), "home/a.txt") {
            return;
        }
        if is_read {
            expected.push(format!("{name}: {end}"));
            expected.sort();
        }
        assert_eq!(far(&trial), expected, "{name}");
    }
}

/// Newer versions of `git` have a list of files with references, also for a repository inside
/// of this one and for the one that its working trees share.
#[test]
#[cfg(windows)]
fn a_list_of_references_inside_is_looked_at() {
    let Some(trial) = Trial::new("inside-tables") else {
        return;
    };
    trial.place.repository("work/a/.git");
    trial.write("a/.git/reftable/tables.list", "0x1-0x2.ref\n");
    trial.place.repository("work/b/.git/worktrees/b");
    trial.place.repository("work/b/common");
    trial.write("b/tree/.git", "gitdir: ../.git/worktrees/b\n");
    trial.write("b/.git/worktrees/b/commondir", "../../../common\n");
    assert_eq!(far(&trial), [""; 0]);
    let lists = [
        "a/.git/reftable/tables.list",
        "b/.git/worktrees/b/reftable/tables.list",
        "b/common/reftable/tables.list",
    ];
    for list in lists {
        trial.write(list, &format!("{FAR}/a.ref\n"));
    }
    // Each is told once.
    let mut told = around(&trial).far;
    told.sort();
    assert_eq!(told, lists.map(|list| format!("{list}: {FAR}/a.ref")));
}

/// Git LFS comes with Git for Windows, in the settings of the computer. It takes settings of
/// its own from the folder.
#[test]
#[cfg(windows)]
fn settings_of_lfs_that_name_another_computer_are_told() {
    let Some(trial) = Trial::new("inside-lfs") else {
        return;
    };
    trial.write(
        ".lfsconfig",
        "[lfs]\n\turl = https://example.org/a.git/info/lfs\n",
    );
    trial.write(
        "src/.lfsconfig",
        "[lfs]\n\turl = file://localhost/bracefly-none\n",
    );
    assert_eq!(far(&trial), [""; 0]);
    trial.write(
        ".lfsconfig",
        "[lfs]\n\turl = file://localserver/bracefly-none\n",
    );
    assert_eq!(far(&trial), [".lfsconfig: ?"]);
    trial.place.write("home/a", "far\n");
    std::fs::remove_file(trial.root().join(".lfsconfig")).expect("it goes");
    if trial.place.link_away("work/.lfsconfig", "home/a") {
        let end = trial.place.away("home/a");
        assert_eq!(far(&trial), [format!(".lfsconfig: {end}")]);
    }
}

/// The index of `git` in its second version, with these files; one with a slash at its end is a
/// folder that nobody checked out.
#[cfg(windows)]
fn index(files: &[&str]) -> Vec<u8> {
    let count = u32::try_from(files.len()).expect("a few");
    let mut index = [&b"DIRC\0\0\0\x02"[..], &count.to_be_bytes()].concat();
    for name in files {
        let mode = if name.ends_with('/') {
            0o040_000_u32
        } else {
            0o100_644
        };
        let mut entry = vec![0_u8; 62];
        entry[24..28].copy_from_slice(&mode.to_be_bytes());
        let length = u16::try_from(name.len()).expect("a short name");
        entry[60..62].copy_from_slice(&length.to_be_bytes());
        entry.extend(name.as_bytes());
        entry.resize((entry.len() + 8) & !7, 0);
        index.extend(entry);
    }
    // A part that nobody has to know, and the number of the whole.
    index.extend(b"TREE\0\0\0\x03abc");
    index.extend([0; 20]);
    index
}

/// `git` takes a path of its index as it stands there, whoever wrote it.
#[test]
#[cfg(windows)]
fn a_path_of_the_index_that_leads_out_of_the_folder_is_told() {
    let Some(trial) = Trial::new("inside-odd") else {
        return;
    };
    let folder = trial.root().join(".git");
    let place = folder.join("index");
    let odd = [
        "//localhost/bracefly-none/a",
        "/a",
        "../a",
        "src/../../a",
        "src/./a",
        "src//a",
        "src\\a",
        "C:/a",
        "src/.. /a",
        "src/a.",
        "src/a ",
        "src/.git/a",
        ".GIT/a",
    ];
    for path in odd {
        std::fs::write(&place, index(&["src/a.txt", path])).expect("an index");
        assert_eq!(far(&trial), [format!(".git/index: {path}")]);
    }
    std::fs::write(&place, index(&odd.repeat(5))).expect("an index");
    assert_eq!(far(&trial).len(), odd.len());
    let usual = ["src/a.txt", "src/.a", "src/a b/..c", "whole/", "z..z"];
    std::fs::write(&place, index(&usual)).expect("an index");
    assert_eq!(far(&trial), [""; 0]);
}

/// Whoever writes an index by hand can have two programs read something else in it. So one is
/// read only where it has no second meaning.
#[test]
#[cfg(windows)]
fn an_index_that_can_be_read_in_two_ways_is_told() {
    let Some(trial) = Trial::new("inside-two-ways") else {
        return;
    };
    let place = trial.root().join(".git/index");
    let write = |bytes: &[u8]| std::fs::write(&place, bytes).expect("an index");
    let whole = index(&["a.txt", "src/b.txt"]);
    write(&whole);
    assert_eq!(far(&trial), [""; 0]);
    let changed = |at: usize, bytes: &[u8]| {
        let mut other = whole.clone();
        other[at..at + bytes.len()].copy_from_slice(bytes);
        other
    };
    // The first entry begins behind twelve bytes, and its marks behind sixty more.
    for wrong in [
        // Its name is longer than up to the zero, or shorter.
        changed(72, &[0, 200]),
        changed(72, &[0, 4]),
        // The mark of the third version, behind which two more bytes stand.
        changed(72, &[0x40, 5]),
        // It ends too early, or too late.
        whole[..whole.len() - 1].to_vec(),
        [&whole[..], b"a"].concat(),
        // Another version, and very many parts without anything in them.
        changed(7, &[5]),
        [
            &whole[..whole.len() - 20],
            &b"AAAA\0\0\0\0".repeat(200),
            &[0; 20],
        ]
        .concat(),
    ] {
        write(&wrong);
        assert_eq!(far(&trial), [".git/index: ?"], "{:?}", &wrong[60..90]);
    }
    // A name that is no text, for which `git` takes another one.
    write(&changed(74, b"\xE9/a.t"));
    assert_eq!(far(&trial), [".git/index: \u{FFFD}/a.t"]);
    // `git` goes by its table of places only with several threads.
    let threads = trial.git.read(&trial.root(), &["config", "index.threads"]);
    assert_eq!(threads.expect("a setting"), b"1\n");
}

/// An index as somebody could write it by hand: what `git` does not need holds anything, and
/// now and then something is wrong.
#[cfg(windows)]
fn index_by_hand(random: &mut Random) -> Vec<u8> {
    const NAMES: [&str; 14] = [
        "A/b.txt",
        "a",
        "a.txt",
        "a/b",
        "a/b/c.txt",
        "a/b/d",
        "a/c",
        "b/a",
        "b/a/",
        "deep/er/x",
        "deep/x",
        "z z/.a",
        "\u{E9}/\u{FC}.rs",
        "~",
    ];
    const PARTS: [&[u8; 4]; 10] = [
        b"TREE", b"REUC", b"EOIE", b"IEOT", b"UNTR", b"FSMN", b"link", b"sdir", b"JUNK", b"junk",
    ];
    fn any(random: &mut Random, count: usize) -> Vec<u8> {
        let byte = |_| u8::try_from(random.below(256)).unwrap_or(0);
        (0..count).map(byte).collect()
    }
    let version = random.pick(&[2_u8, 2, 3, 4, 4]);
    let mut names: Vec<String> = Vec::new();
    names.resize_with(random.below(7), || random.pick(&NAMES).to_owned());
    // Of these the marks do not say how long they are, and much of one is not in the other.
    if random.below(2) == 0 {
        let long = "long/".to_owned() + &"l".repeat(4_085 + random.below(10));
        names.push(format!("{long}{}", "a".repeat(130 + random.below(300))));
        names.push(long + "b");
    }
    names.sort();
    names.dedup();
    let count = u32::try_from(names.len()).expect("a few");
    let mut index = [&b"DIRC\0\0\0"[..], &[version], &count.to_be_bytes()].concat();
    let mut last = "";
    for name in &names {
        let begun = index.len();
        let modes = [0o100_644_u32, 0o100_755, 0o120_000, 0o160_000, 0o040_000];
        let mut state = any(random, 60);
        state[24..28].copy_from_slice(&random.pick(&modes).to_be_bytes());
        index.extend(state);
        let length = match random.below(60) {
            0 => random.below(5_000),
            1 => name.len() + 1,
            _ => name.len(),
        };
        let marks = random.pick(&[0, 0, 0x8000, 0x1000, 0x2000, 0x3000]);
        let is_longer = random.below(4) == 0;
        let marks = if is_longer { marks | 0x4000 } else { marks };
        let length = u16::try_from(length.min(0xFFF)).expect("a few bits");
        index.extend((length | marks).to_be_bytes());
        if is_longer {
            index.extend(random.pick(&[[0, 0], [0x40, 0], [0x20, 0], [0x60, 0]]));
        }
        if version == 4 {
            // As much of the last name as both share, or less.
            let mut both = name.bytes().zip(last.bytes());
            let shared = both.position(|(one, other)| one != other);
            let shared = shared.unwrap_or(name.len().min(last.len()));
            let kept = shared - random.below(shared.min(2) + 1);
            let gone = last.len() - kept;
            if gone >= 128 {
                index.push(u8::try_from((gone >> 7) - 1).expect("a short name") | 128);
            }
            index.push(u8::try_from(gone & 127).expect("seven bits"));
            index.extend(&name.as_bytes()[kept..]);
            index.push(0);
        } else {
            index.extend(name.bytes());
            index.push(0);
            let zeros = (8 - (index.len() - begun) % 8) % 8;
            index.extend(any(random, zeros));
        }
        last = name;
    }
    for _ in 0..random.below(4) {
        let part = random.pick(&PARTS);
        let length = random.below(40);
        index.extend(part);
        index.extend(u32::try_from(length).expect("short").to_be_bytes());
        index.extend(any(random, length));
    }
    index.extend(any(random, 20));
    if random.below(3) == 0 {
        return crate::testing::damaged(&index, random);
    }
    index
}

/// What the editor reads in an index has to be what `git` reads there, whoever wrote it:
/// otherwise `git` asks for a path that nobody has looked at. Where the editor cannot read
/// one, or finds something odd, `git` is not called.
#[test]
#[cfg(windows)]
fn git_reads_no_other_paths_in_an_index() {
    let Some(trial) = Trial::new("inside-same") else {
        return;
    };
    let folder = trial.root().join(".git");
    let mut random = Random(0x0DD5_1DE5_0DD5_1DE5);
    let mut held = 0;
    for round in 0..2_000 {
        let bytes = index_by_hand(&mut random);
        std::fs::write(folder.join("index"), &bytes).expect("an index");
        let own = index_of(&folder);
        if !own.is_whole || !own.odd.is_empty() {
            continue;
        }
        let list = trial
            .git
            .read(&trial.root(), &["ls-files", "--stage", "-z"]);
        // What `git` cannot read leads it nowhere.
        let Ok(list) = list else {
            continue;
        };
        let list = String::from_utf8(list).expect("all odd ones are told");
        for entry in list.split_terminator('\0') {
            let (_, path) = entry.split_once('\t').expect("a path");
            let path = path.strip_suffix('/').unwrap_or(path);
            assert!(own.has(path), "round {round}: {path} in {bytes:?}");
            for (at, _) in path.match_indices('/') {
                assert!(own.folders.contains(&path[..at]), "round {round}: {path}");
            }
            held += 1;
        }
        if held > 100 {
            return;
        }
    }
    panic!("only {held} paths");
}

/// Where the index has more than anybody keeps, nobody knows any more which folder lies in
/// which, and a link can be among them.
#[test]
#[cfg(windows)]
fn of_an_index_that_is_too_large_nothing_is_asked_for() {
    let Some(trial) = Trial::new("inside-large-index") else {
        return;
    };
    trial.place.write("home/deep/a.txt", "far\n");
    if !trial.place.link_away("work/away", "home") {
        return;
    }
    let many: Vec<String> = (0..KEPT / 300)
        .map(|number| format!("away/deep/{}{number}/a", "long".repeat(80)))
        .collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let place = trial.root().join(".git/index");
    std::fs::write(&place, index(&many)).expect("an index");
    assert_eq!(far(&trial), [".git/index: ?"]);
}

/// `git` asks a folder in the place of a file that it knows whether that is a repository, also
/// where nobody looks for new files.
#[test]
#[cfg(windows)]
fn a_folder_in_the_place_of_a_file_can_be_a_repository() {
    let Some(trial) = Trial::new("inside-instead") else {
        return;
    };
    trial.write(".gitignore", "/out/\n");
    trial.write("out/a", "1\n");
    trial.write("out/other/b", "1\n");
    trial.act(&["add", "-f", "out/a"]);
    let named = format!("gitdir: {FAR}/x\n");
    trial.write("out/other/.git", &named);
    assert_eq!(far(&trial), [""; 0]);
    std::fs::remove_file(trial.root().join("out/a")).expect("it goes");
    trial.write("out/a/.git", &named);
    let mut expected = vec![format!("out/a/.git: {FAR}/x")];
    assert_eq!(far(&trial), expected);
    // Some files are read there as well.
    if trial
        .place
        .link_away("work/out/.gitattributes", "work/.gitignore")
    {
        let end = trial.place.away("work/.gitignore");
        expected.insert(0, format!("out/.gitattributes: {end}"));
        assert_eq!(far(&trial), expected);
    }
}

/// Everything in the folder of a repository can be a link, also in that of one inside of it.
#[test]
#[cfg(windows)]
fn a_link_in_the_folder_of_a_repository_is_told_wherever_it_lies() {
    let Some(trial) = Trial::new("inside-dot-git") else {
        return;
    };
    trial.write("src/a.txt", "1\n");
    trial.commit("First");
    trial
        .place
        .write("home/main", format!("{}\n", "1".repeat(40)));
    trial.place.write("home/index", "none");
    trial.place.repository("work/sub/.git");
    let end = |name: &str| trial.place.away(&format!("home/{name}"));
    let mut expected = Vec::new();
    for (path, name) in [
        (".git/refs/heads/other", "main"),
        (".git/MERGE_HEAD", "main"),
        (".git/index", "index"),
        ("sub/.git/refs/heads/main", "main"),
        ("sub/.git/objects/aa", "main"),
    ] {
        let place = trial.root().join(path);
        std::fs::create_dir_all(place.parent().expect("a folder")).expect("a folder");
        let _ = std::fs::remove_file(place);
        if !trial
            .place
            .link_away(&format!("work/{path}"), &format!("home/{name}"))
        {
            return;
        }
        expected.push(format!("{path}: {}", end(name)));
        let mut told = expected.clone();
        told.sort();
        assert_eq!(far(&trial), told);
    }
}

/// Makes the folder `link` of the repository of `trial` a junction to its folder `to`.
#[cfg(windows)]
fn junction(trial: &Trial, link: &str, to: &str) {
    let [link, to] = [link, to].map(|name| {
        let path: std::path::PathBuf = trial.place.join(name).components().collect();
        path.into_os_string()
    });
    let mut make = std::process::Command::new("cmd");
    make.args(["/c", "mklink", "/J"]).args([link, to]);
    assert!(make.output().expect("the prompt").status.success());
}

/// `git` goes through some links of Windows as through a folder, and one can lead to a folder
/// that it ignores by its own name.
#[test]
#[cfg(windows)]
fn an_ignored_folder_is_looked_into_where_a_link_leads_there() {
    let Some(trial) = Trial::new("inside-junction") else {
        return;
    };
    trial.write(".gitignore", "/out/\n");
    trial.write("out/deep/.git", &format!("gitdir: {FAR}/x\n"));
    assert_eq!(far(&trial), [""; 0]);
    junction(&trial, "work/link", "work/out");
    let told = far(&trial);
    assert!(
        told.len() == 1 && told[0].ends_with(&format!(".git: {FAR}/x")),
        "{told:?}"
    );
}

/// Somebody can keep a folder on another drive, and `git` does not see the difference.
#[test]
#[cfg(windows)]
fn a_junction_is_a_folder_where_that_can_be_told() {
    let Some(trial) = Trial::new("inside-elsewhere") else {
        return;
    };
    trial.write(".gitignore", "node_modules/\n");
    trial.place.write("store/a.js", "1\n");
    trial.place.write("store/deep/b.js", "1\n");
    junction(&trial, "work/node_modules", "store");
    trial.write("app/c.js", "1\n");
    junction(&trial, "work/app/shared", "store");
    trial.act(&["add", ".gitignore", "app/c.js", "app/shared/a.js"]);
    let new = around(&trial).new;
    assert_eq!(
        (new, new_for_git(&trial)),
        (
            vec!["app/shared/deep/b.js".to_owned()],
            vec!["app/shared/deep/b.js".to_owned()]
        )
    );
}

/// Before the files of another commit come, ignored folders count as well: that commit can
/// have a repository there, and `git` looks for the one that it takes the place of.
#[test]
#[cfg(windows)]
fn ignored_folders_count_before_files_are_written() {
    let Some(trial) = Trial::new("inside-everywhere-far") else {
        return;
    };
    trial.write(".gitignore", "/out/\n");
    trial.write("a.txt", "1\n");
    trial.commit("First");
    trial.act(&["branch", "other"]);
    trial.write("out/deep/.git", &format!("gitdir: {FAR}/x\n"));
    trial.write("b.txt", "1\n");
    assert_eq!(far(&trial), [""; 0]);
    let everywhere = Inside::everywhere(&trial.repository(), &Own::default());
    let expected = [format!("out/deep/.git: {FAR}/x")];
    assert_eq!(
        (&everywhere.far[..], everywhere.new.len()),
        (&expected[..], 0)
    );
    // Nobody waits for them without an end, and what is left can be anything.
    let short = Inside::of(
        &trial.repository(),
        &Own::default(),
        Some(std::time::Instant::now()),
    );
    assert_eq!(short.far, [format!("{}: ?", trial.root().display())]);
    // Whoever only looks or fetches is not asked.
    let known = trial.known();
    let told = |writes_files: bool| known.own_now(&trial.git, &[], writes_files).map(|_| ());
    assert_eq!(told(false), Ok(()));
    let distrusted = Failure::Distrusted(trial.root(), expected.to_vec());
    assert_eq!(told(true), Err(distrusted.clone()));
    let act = |act: Act| act.run(&trial.git, &known, &[], &Task::default());
    for writes in [
        Act::Switch(trial.branch("other")),
        Act::Merge(trial.branch("other")),
        Act::Pull(true),
        Act::Abort(State::Merge),
        Act::Continue(State::Merge, Vec::new()),
    ] {
        assert_eq!(act(writes), Err(distrusted.clone()));
    }
    assert!(act(Act::Create("new".to_owned())).is_ok());
}

/// The fourth version of an index says of each path how much of the last one it keeps. So a
/// few bytes can stand for a long path, and many of them for more than there is memory.
#[test]
fn an_index_with_very_long_paths_ends_soon() {
    let place = crate::testing::Place::new("inside-long");
    let whole = |mut index: Vec<u8>| {
        index.extend([0; 20]);
        index
    };
    let entry = |kept: &[u8], name: &[u8]| {
        let mut entry = vec![0_u8; 62];
        entry[24..28].copy_from_slice(&0o160_000_u32.to_be_bytes());
        // Longer than there is room for.
        entry[60..62].copy_from_slice(&[0x0F, 0xFF]);
        entry.extend(kept);
        entry.extend(name);
        entry.push(0);
        entry
    };
    let head = |count: u32| [&b"DIRC\0\0\0\x04"[..], &count.to_be_bytes()].concat();
    let long = "a/".repeat(LONGEST / 2 - 10);
    let mut many = head(5_000);
    many.extend(entry(&[0], long.as_bytes()));
    for number in 0..4_999 {
        // The last four signs are others.
        many.extend(entry(&[4], format!("{number:04}").as_bytes()));
    }
    let mut longer = head(2);
    longer.extend(entry(&[0], long.as_bytes()));
    longer.extend(entry(&[0], "b".repeat(100).as_bytes()));
    // Two folders by turns: each of them is known, and has to be gone through all the same.
    let mut again = head(5_000);
    let wide = "a".repeat(LONGEST - 100) + "/aa/a";
    again.extend(entry(&[0], wide.as_bytes()));
    for number in 0..4_999 {
        again.extend(entry(&[4], if number % 2 == 0 { b"bb/a" } else { b"aa/a" }));
    }
    for index in [many, longer, again] {
        place.write(".git/index", whole(index));
        let index = index_of(&place.join(".git"));
        assert!(!index.is_whole);
        assert!(index.size < KEPT + 2 * LONGEST, "{}", index.size);
        assert!(index.read < READ + 2 * LONGEST, "{}", index.read);
    }
}

/// An index can have the same form with short numbers and with long ones, and another path in
/// each. Only `git` can say which it takes, because it does not ask all of its settings.
#[test]
fn how_long_the_numbers_are_is_known_from_git() {
    let Some(trial) = Trial::new("inside-numbers") else {
        return;
    };
    let mut entry = vec![0_u8; 80];
    entry[24..28].copy_from_slice(&0o100_644_u32.to_be_bytes());
    // With 20 bytes: the length of the path, the path, and a part that hides all the rest.
    entry[60..72].copy_from_slice(b"\0\x01a\0JUNK\0\0\0\x14");
    // With 32 bytes that all belongs to the number.
    entry[72..78].copy_from_slice(b"\0\x03b/c\0");
    let bytes = [&b"DIRC\0\0\0\x02\0\0\0\x01"[..], &entry, &[0; 32]].concat();
    trial.place.write("two/index", bytes);
    for (has_long_numbers, path) in [(false, "a"), (true, "b/c")] {
        let mut own = Own::default();
        own.has_long_numbers = has_long_numbers;
        let index = Index::of(&trial.place.join("two"), &own);
        assert!(index.is_whole && index.files.len() == 1, "{index:?}");
        assert!(index.has(path), "{path}");
    }
    trial.act(&["config", "core.repositoryFormatVersion", "1"]);
    trial.act(&["config", "include.path", "more"]);
    trial.write(".git/more", "[extensions]\n\tobjectFormat = sha256\n");
    let told = trial.act(&["config", "extensions.objectFormat"]);
    assert_eq!((&*told, trial.own().has_long_numbers), ("sha256\n", false));
    trial.act(&["init", "--object-format=sha256", "other"]);
    let other = Repository::around(&trial.root().join("other")).expect("a repository");
    let own = Own::of(&trial.git, &other, &|_| false).expect("settings");
    assert!(own.has_long_numbers);
}

/// Of a folder that nobody checked out an index can list only the folder. `git` takes the files
/// out of the commit once it finds one there, and asks for each by its path.
#[test]
#[cfg(windows)]
fn links_in_a_folder_that_nobody_checked_out_are_told() {
    let Some(trial) = Trial::new("inside-sparse") else {
        return;
    };
    for path in ["a/lfs/x.txt", "a/deep/y.txt", "b/z.txt", "other/z.txt"] {
        trial.write(path, "1\n");
    }
    trial.commit("First");
    trial.act(&["sparse-checkout", "init", "--cone", "--sparse-index"]);
    trial.act(&["sparse-checkout", "set", "other"]);
    let index = index_of(&trial.root().join(".git"));
    assert_eq!(
        (index.is_whole, &index.whole[..]),
        (true, &["a".to_owned(), "b".to_owned()][..])
    );
    assert!(!trial.root().join("a").exists());
    assert_eq!(far(&trial), [""; 0]);
    trial.place.write("home/x.txt", "far\n");
    trial.place.write("near/a.txt", "1\n");
    trial.write(".git/info/exclude", "/a/\n");
    trial.write("a/more/.git", &format!("gitdir: {FAR}/x\n"));
    trial.write("a/lfs/new.txt", "1\n");
    if !trial.place.link_away("work/a/lfs/far", "home") {
        return;
    }
    trial.place.link("work/a/deep", &trial.place.join("near"));
    assert!(trial.place.link_away("near/more", "home"));
    assert!(trial.place.link_away("work/b", "home"));
    let end = trial.place.away("home");
    assert_eq!(
        far(&trial),
        [
            format!("a/deep/more: {end}"),
            format!("a/lfs/far: {end}"),
            format!("a/more/.git: {FAR}/x"),
            format!("b: {end}")
        ]
    );
}

/// The index names repositories that `git` looks at also where they are ignored. It is read
/// here in all its forms, each written by `git` itself.
#[test]
fn the_index_names_repositories_in_every_form() {
    let Some(trial) = Trial::new("inside-index") else {
        return;
    };
    for number in 0..40 {
        trial.write(&format!("src/file number {number}.txt"), "1\n");
    }
    trial.act(&["add", "."]);
    let commit = "1".repeat(40);
    for path in ["src/one", "vendor/a longer name/two", "z"] {
        let entry = format!("160000,{commit},{path}");
        trial.act(&["update-index", "--add", "--cacheinfo", &entry]);
    }
    let folder = trial.root().join(".git");
    let named = ["src/one", "vendor/a longer name/two", "z"];
    for version in ["2", "3", "4"] {
        trial.act(&["update-index", "--index-version", version]);
        // An entry with a mark of the third version.
        trial.act(&["update-index", "--skip-worktree", "src/file number 7.txt"]);
        assert_eq!(modules_of(&folder), named, "{version}");
    }
    // Most of it in another file, and what is new in this one.
    trial.act(&["update-index", "--split-index"]);
    let entry = format!("160000,{commit},new/three");
    trial.act(&["update-index", "--add", "--cacheinfo", &entry]);
    let all = ["new/three", "src/one", "vendor/a longer name/two", "z"];
    assert_eq!(modules_of(&folder), all);
    // With numbers of 32 bytes.
    let other = trial.place.join("work").join("other");
    let made = trial.act(&["init", "--object-format=sha256", "other"]);
    assert!(made.contains("other") || made.is_empty());
    let entry = format!("160000,{},four", "1".repeat(64));
    let other_folder = other.to_string_lossy().into_owned();
    trial.act(&[
        "-C",
        &other_folder,
        "update-index",
        "--add",
        "--cacheinfo",
        &entry,
    ]);
    let mut long = Own::default();
    long.has_long_numbers = true;
    let read = Index::of(&other.join(".git"), &long);
    assert!(
        read.is_whole && read.modules.iter().eq(["four"]),
        "{read:?}"
    );
    assert!(!index_of(&other.join(".git")).is_whole);
    // What is no index names nothing.
    let index = folder.join("index");
    for text in [
        &b""[..],
        b"DIRC",
        b"DIRC\0\0\0\x02\xFF\xFF\xFF\xFFshort",
        b"nothing",
    ] {
        std::fs::write(&index, text).expect("written");
        let read = index_of(&folder);
        assert!(read.modules.is_empty() && !read.is_whole, "{text:?}");
    }
    std::fs::remove_file(&index).expect("it goes");
    assert!(index_of(&folder).is_whole);
}

#[test]
#[cfg(windows)]
fn an_ignored_repository_of_the_index_is_found_once_that_names_it() {
    let Some(trial) = Trial::new("inside-named") else {
        return;
    };
    trial.write(".gitignore", "/out/\n");
    trial.write("out/deep/.git", &format!("gitdir: {FAR}/x\n"));
    assert_eq!(far(&trial), [""; 0]);
    let entry = format!("160000,{},out/deep", "1".repeat(40));
    trial.act(&["update-index", "--add", "--cacheinfo", &entry]);
    let told = format!("out/deep/.git: {FAR}/x");
    assert_eq!(far(&trial), [told.as_str()]);
    // Two ways lead there where nobody ignores it, and it is told once.
    trial.write(".gitignore", "");
    assert_eq!(around(&trial).far, [told]);
}

/// Other folders with objects, and the files with references of newer versions.
#[test]
#[cfg(windows)]
fn what_lies_beside_the_folder_of_git_is_looked_at_as_well() {
    let Some(trial) = Trial::new("inside-beside") else {
        return;
    };
    trial.write("alt/info/none", "");
    trial.write(".git/objects/info/alternates", "../../alt\n");
    assert_eq!(far(&trial), [""; 0]);
    trial.place.write("home/store/a", "far\n");
    if !trial.place.link_away("work/alt/pack", "home/store") {
        return;
    }
    let link = format!("alt/pack: {}", trial.place.away("home/store"));
    let mut expected = vec![link];
    assert_eq!(far(&trial), expected);
    let tables = ["0x01-0x02-a.ref", "../../L/x.ref", "C:x.ref", "a\\b.ref"];
    trial.write(".git/reftable/tables.list", &(tables.join("\n") + "\n"));
    expected.extend(
        tables[1..]
            .iter()
            .map(|own| format!(".git/reftable/tables.list: {own}")),
    );
    expected.sort();
    assert_eq!(far(&trial), expected);
}

/// The files that `git` itself calls new.
#[cfg(windows)]
fn new_for_git(trial: &Trial) -> Vec<String> {
    let arguments = ["status", "--porcelain=v2", "-z", "--untracked-files=all"];
    let output = trial.act(&arguments);
    let new = output
        .split('\0')
        .filter_map(|part| part.strip_prefix("? "));
    let mut new: Vec<String> = new.map(str::to_owned).collect();
    new.sort();
    new
}

/// The list of new files is that of `git`, whatever lies in the folders.
#[test]
#[cfg(windows)]
fn new_files_are_those_that_git_calls_new() {
    const NAMES: [&str; 14] = [
        "a", "b.txt", "B.log", "\u{D6}l", "o e", "sub", "Sub2", "out", "deep", ".x", "c.txt",
        "d.log", "[e]", "x!",
    ];
    const RULES: [&str; 16] = [
        "*.log",
        "/out/",
        "out",
        "sub/deep",
        "!b.txt",
        "*.txt",
        "!*.txt",
        "deep/",
        "a",
        "**/o e",
        "sub/**",
        "!sub/deep/",
        "\\[e]",
        "\u{F6}l",
        ".x",
        "# none",
    ];
    let mut random = Random(0x1D51_DE00_1D51_DE01);
    let mut count = 0;
    for round in 0..8 {
        let Some(trial) = Trial::new(&format!("inside-new-{round}")) else {
            return;
        };
        let name = |random: &mut Random| NAMES[random.below(NAMES.len())];
        let place = |random: &mut Random| {
            let deep = random.below(4);
            let parts: Vec<&str> = (0..=deep).map(|_| name(random)).collect();
            parts.join("/")
        };
        // What is a file already stays one, and a folder as well.
        let write = |path: &str| {
            let path = trial.root().join(path);
            let folder = path.parent().expect("a folder");
            if std::fs::create_dir_all(folder).is_ok() && !path.is_dir() {
                let _ = std::fs::write(&path, "1\n");
            }
        };
        for _ in 0..40 {
            write(&place(&mut random));
        }
        // Half of them are known.
        trial.act(&["config", "core.ignoreCase", "true"]);
        for _ in 0..12 {
            let path = trial.root().join(place(&mut random));
            if path.is_file() {
                let path = path.to_string_lossy().into_owned();
                trial.act(&["add", "-f", "--", &path]);
            }
        }
        for _ in 0..25 {
            write(&place(&mut random));
        }
        let rules = |random: &mut Random| {
            let rules: Vec<&str> = (0..random.below(5))
                .map(|_| RULES[random.below(RULES.len())])
                .collect();
            rules.join("\n")
        };
        trial.write(".gitignore", &rules(&mut random));
        trial.write(".git/info/exclude", &rules(&mut random));
        for _ in 0..3 {
            let folder = place(&mut random);
            if trial.root().join(&folder).is_dir() {
                trial.write(&format!("{folder}/.gitignore"), &rules(&mut random));
            }
        }
        // Others inside of it, links, empty folders, and files that are gone or a folder now.
        for number in 0..2 {
            let folder = place(&mut random);
            if trial.root().join(&folder).is_dir() {
                trial.place.repository(&format!("work/{folder}/.git"));
            }
            let (link, to) = (format!("link{number}"), place(&mut random));
            let (link, to) = (trial.root().join(link), trial.root().join(to));
            let _ = std::os::windows::fs::symlink_dir(to, link);
            let _ = std::fs::create_dir(trial.root().join(format!("empty{number}")));
            let gone = trial.root().join(place(&mut random));
            if gone.is_file() && std::fs::remove_file(&gone).is_ok() && number == 0 {
                std::fs::create_dir(&gone).expect("a folder");
                std::fs::write(gone.join("in"), "1\n").expect("a file");
            }
        }
        let own = Own::of(&trial.git, &trial.repository(), &|_| true).expect("settings");
        let inside = Inside::around(&trial.repository(), &own);
        let mut new = inside.new.clone();
        new.sort();
        assert_eq!(new, new_for_git(&trial), "round {round}");
        count += new.len();
        assert_eq!((inside.far, inside.is_cut), (Vec::new(), false));
    }
    assert!(
        count > 40 || !crate::testing::has_usual_numbers(),
        "{count}"
    );
}

/// A folder with files that `git` knows is one of the repository, whatever lies in it.
#[test]
#[cfg(windows)]
fn a_folder_with_known_files_stays_one_of_the_repository() {
    let Some(trial) = Trial::new("inside-vendor") else {
        return;
    };
    trial.write("vendor/a.txt", "1\n");
    trial.act(&["add", "vendor/a.txt"]);
    trial.place.repository("work/vendor/.git");
    trial.place.repository("work/other/.git");
    trial.write("vendor/new.txt", "1\n");
    trial.write("other/new.txt", "1\n");
    let mut new = around(&trial).new;
    new.sort();
    assert_eq!(new, ["other/", "vendor/new.txt"]);
    assert_eq!(new, new_for_git(&trial));
}

/// Nobody fetched the repository that belongs into this folder. What lies there instead is
/// none of the files of this one, for `git` as well.
#[test]
#[cfg(windows)]
fn what_lies_in_the_place_of_a_repository_is_not_new() {
    let Some(trial) = Trial::new("inside-place") else {
        return;
    };
    let entry = format!("160000,{},deep/sub", "1".repeat(40));
    trial.act(&["update-index", "--add", "--cacheinfo", &entry]);
    trial.write("deep/sub/a.txt", "1\n");
    trial.write("deep/sub/more/b.txt", "1\n");
    trial.write("deep/c.txt", "1\n");
    let new = around(&trial).new;
    assert_eq!(new, ["deep/c.txt"]);
    assert_eq!(new, new_for_git(&trial));
}

/// The user's own list of what is ignored everywhere, also where `git` finds it in a file that
/// the first one names.
#[test]
#[cfg(windows)]
fn what_the_user_ignores_everywhere_is_not_new() {
    let Some(trial) = Trial::new("inside-everywhere") else {
        return;
    };
    let list = trial
        .place
        .join("everywhere")
        .to_string_lossy()
        .replace('\\', "/");
    trial.place.write("everywhere", "*.tmp\n");
    trial.write("a.tmp", "1\n");
    trial.write("b.txt", "1\n");
    let new = || {
        let own = Own::of(&trial.git, &trial.repository(), &|_| true).expect("settings");
        Inside::around(&trial.repository(), &own).new
    };
    assert_eq!(new(), ["a.tmp", "b.txt"]);
    let config = std::fs::read_to_string(trial.place.join("git-config")).expect("settings");
    let more = trial
        .place
        .join("more")
        .to_string_lossy()
        .replace('\\', "/");
    trial.place.write(
        "git-config",
        format!("{config}[include]\n\tpath = {more}\n"),
    );
    trial
        .place
        .write("more", format!("[core]\n\texcludesFile = {list}\n"));
    assert_eq!(
        (new(), new_for_git(&trial)),
        (vec!["b.txt".to_owned()], vec!["b.txt".to_owned()])
    );
}

/// How long the look takes in the repository whose folder `BRACEFLY_MEASURE` names, by hand
/// and in a release build. It comes before the first state of a repository.
#[test]
#[ignore = "a measurement"]
fn how_long_the_look_takes() {
    let root = std::env::var_os("BRACEFLY_MEASURE").expect("a folder");
    let repository = crate::git::Repository::around(Path::new(&root)).expect("a repository");
    for _ in 0..4 {
        let begun = std::time::Instant::now();
        let folders = vec![repository.folder.clone(), repository.common.clone()];
        let links = crate::git::reach::Links::of(&repository, folders);
        println!(
            "{:?} for the links of git, {:?}",
            begun.elapsed(),
            links.far()
        );
        let begun = std::time::Instant::now();
        let index = index_of(&repository.folder);
        let read = begun.elapsed();
        let begun = std::time::Instant::now();
        let inside = Inside::around(&repository, &Own::default());
        let (new, far) = (inside.new.len(), inside.far);
        println!(
            "{:?} with the index, that alone {read:?} for {} files; {new} new ones, {far:?}",
            begun.elapsed(),
            index.files.len()
        );
    }
}
