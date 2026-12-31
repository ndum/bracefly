//! What the files of a folder define. It is gathered on a thread when somebody
//! types the first word, for the languages that go with that of the text, and
//! read again as far as files changed. Of a very large folder a part counts.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use super::Defined;
use super::scan::scan;
use crate::encoding;
use crate::file::is_online_only;
use crate::folder_search::workers;
use crate::lang::Language;
use crate::lex::Limits;
use crate::near::Content;
use crate::panics;
use crate::rope::Rope;
use crate::walk;

/// The largest file that is read, in bytes: what is larger was made by a tool.
const LARGEST: u64 = 512 << 10;
/// The most files and names. The names of a file that has long ones count as more.
const FILES: usize = 20_000;
const NAMES: usize = 100_000;
const USUAL: usize = 100;
/// How long all of them are read: files can be made so that each takes long.
const PATIENCE: Duration = Duration::from_secs(60);
/// The most threads that read files beside each other, so that the others go on.
const THREADS: usize = 4;

/// A file with what it defines.
#[derive(Clone, Debug)]
struct File {
    path: PathBuf,
    /// The name under which others use it.
    module: String,
    /// When it was written, and how long it is.
    stamp: (Option<SystemTime>, u64),
    names: Arc<[Defined]>,
}

/// What the files of a folder define in the languages that go together.
#[derive(Clone, Debug, Default)]
pub(crate) struct Index {
    root: PathBuf,
    files: Vec<File>,
}

/// Whether what is defined in `one` language can be used in the `other`.
pub(crate) fn go_together(one: Language, other: Language) -> bool {
    use Language::{C, Cpp, Groovy, Java, JavaScript, Kotlin, ObjectiveC, Scala, Tsx, TypeScript};
    let group = |own: Language| match own {
        JavaScript | TypeScript | Tsx => 1,
        C | Cpp | ObjectiveC => 2,
        Java | Kotlin | Groovy | Scala => 3,
        _ => 0,
    };
    one == other || (group(one) != 0 && group(one) == group(other))
}

/// The name under which other files use the one at `path`: its own without an
/// extension, or that of its folder where the file stands for that.
pub(crate) fn module_of(path: &Path, language: Language) -> String {
    let name = |path: Option<&Path>| {
        let name = path.and_then(Path::file_stem);
        name.map_or_else(String::new, |name| name.to_string_lossy().into_owned())
    };
    let own = name(Some(path));
    let is_folder = matches!(&*own, "mod" | "__init__" | "index") || language == Language::Go;
    let own = if is_folder { name(path.parent()) } else { own };
    // `tide.service.ts`
    own.split('.').next().unwrap_or_default().to_owned()
}

impl Index {
    /// What the files below `root` define that go with `language`. What `before`
    /// knows of a file that is as it was is taken over.
    pub(crate) fn of(root: &Path, language: Language, before: Option<&Self>) -> Self {
        let (all, _) = walk::files(root, false, walk::LIMIT);
        let mut paths: Vec<(PathBuf, Language)> = { all.iter() }
            .map(|path| root.join(path))
            .filter_map(|path| {
                let own = Language::detect(&path, "");
                go_together(own, language).then_some((path, own))
            })
            .take(FILES)
            .collect();
        paths.sort_unstable_by(|(one, _), (other, _)| one.cmp(other));
        let (next, count) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let begun = Instant::now();
        let read = || {
            let mut found = Vec::new();
            while let Some((path, own)) = paths.get(next.fetch_add(1, Ordering::Relaxed)) {
                if count.load(Ordering::Relaxed) > NAMES || begun.elapsed() > PATIENCE {
                    break;
                }
                if let Some(file) = File::of(path, *own, before) {
                    count.fetch_add(file.weight(), Ordering::Relaxed);
                    found.push(file);
                }
            }
            found
        };
        let threads = workers().min(THREADS).min(paths.len());
        let mut files = thread::scope(|scope| {
            let others: Vec<_> = (1..threads).map(|_| scope.spawn(read)).collect();
            let mut files = read();
            for other in others {
                files.extend(other.join().unwrap_or_else(|reason| panics::go_on(reason)));
            }
            files
        });
        files.sort_unstable_by(|one, other| one.path.cmp(&other.path));
        let root = root.to_path_buf();
        Self { root, files }
    }

    /// The files but those at the paths `without`, each with the name that it has
    /// for others and with what it defines.
    pub(super) fn files(&self, without: &[PathBuf]) -> impl Iterator<Item = (&str, &[Defined])> {
        let listed = |path: &PathBuf| walk::as_listed(&self.root, path);
        let without: Vec<PathBuf> = without.iter().map(listed).collect();
        let files = self.files.iter();
        let files = files.filter(move |file| !without.contains(&file.path));
        files.map(|file| (file.module.as_str(), &*file.names))
    }
}

impl File {
    /// How many names it counts for, by the memory that its own take.
    fn weight(&self) -> usize {
        let size = |own: &Defined| {
            let texts = [&own.name, &own.owner, &own.takes, &own.gives];
            texts.iter().map(|text| text.len()).sum::<usize>()
        };
        let bytes: usize = self.names.iter().map(size).sum();
        self.names.len().max(bytes / USUAL)
    }

    fn of(path: &Path, language: Language, before: Option<&Index>) -> Option<Self> {
        let metadata = std::fs::symlink_metadata(path).ok()?;
        // One that lies on a server alone would be fetched from there.
        if metadata.len() > LARGEST || is_online_only(&metadata) {
            return None;
        }
        let stamp = (metadata.modified().ok(), metadata.len());
        if let Some(before) = before {
            let known = before
                .files
                .binary_search_by(|file| file.path.as_path().cmp(path));
            let known = known.ok().map(|at| &before.files[at]);
            if let Some(known) = known.filter(|known| known.stamp == stamp) {
                return Some(known.clone());
            }
        }
        let bytes = Content::up_to(path, LARGEST).bytes()?;
        let start = &bytes[..bytes.len().min(crate::file::START)];
        if encoding::is_not_text(start) {
            return None;
        }
        let text = String::from_utf8_lossy(&bytes);
        let names = scan(&Rope::from(&*text), language, Limits::default());
        Some(Self {
            path: path.to_owned(),
            module: module_of(path, language),
            stamp,
            names: names.into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Place;

    /// The names of an index, each behind that of its module.
    fn names(index: &Index) -> Vec<String> {
        let names = index.files(&[]).flat_map(|(module, names)| {
            names
                .iter()
                .map(move |own| format!("{module}.{}", own.name))
        });
        names.collect()
    }

    #[test]
    fn a_file_has_the_name_that_others_use() {
        for (path, language, expected) in [
            ("src/tide.rs", Language::Rust, "tide"),
            ("src/harbor/mod.rs", Language::Rust, "harbor"),
            ("harbor/__init__.py", Language::Python, "harbor"),
            ("harbor/index.ts", Language::TypeScript, "harbor"),
            ("harbor/tide.service.ts", Language::TypeScript, "tide"),
            ("harbor/find.go", Language::Go, "harbor"),
            ("Harbor.java", Language::Java, "Harbor"),
        ] {
            assert_eq!(module_of(Path::new(path), language), expected, "{path}");
        }
    }

    #[test]
    fn the_languages_that_go_together_are_read_and_no_others() {
        let place = Place::new("index-languages");
        place.write("web/chart.ts", "export function chart() {}\n");
        place.write("web/old.js", "function old() {}\n");
        place.write("web/page.tsx", "export function Page() {}\n");
        place.write("src/tide.rs", "pub fn tide() {}\n");
        place.write("node_modules/far/far.js", "function far() {}\n");
        place.write("web/data.ts", vec![0_u8; 40]);
        let index = Index::of(&place.0, Language::TypeScript, None);
        assert_eq!(names(&index), ["chart.chart", "old.old", "page.Page"]);
        let index = Index::of(&place.0, Language::Rust, None);
        assert_eq!(names(&index), ["tide.tide"]);
        // An open text counts for itself.
        let open = [place.0.join("src/tide.rs")];
        assert_eq!(index.files(&open).count(), 0);
        assert!(names(&Index::of(&place.0, Language::Python, None)).is_empty());
    }

    #[test]
    fn languages_go_together_that_use_each_other() {
        use Language::{C, Cpp, Java, Kotlin, ObjectiveC, Python, Rust, Scala, Tsx, TypeScript};
        for (one, other) in [
            (ObjectiveC, Cpp),
            (C, ObjectiveC),
            (Scala, Java),
            (Kotlin, Scala),
            (Tsx, TypeScript),
            (Python, Python),
        ] {
            assert!(
                go_together(one, other) && go_together(other, one),
                "{one:?}"
            );
        }
        for (one, other) in [(Rust, Python), (Java, Cpp), (Scala, TypeScript)] {
            assert!(!go_together(one, other), "{one:?}");
        }
    }

    #[test]
    fn a_file_that_did_not_change_is_not_read_again() {
        let place = Place::new("index-again");
        for name in ["a", "b", "c"] {
            place.write(&format!("{name}.rs"), format!("pub fn {name}() {{}}\n"));
        }
        let first = Index::of(&place.0, Language::Rust, None);
        assert_eq!(names(&first), ["a.a", "b.b", "c.c"]);
        place.write("b.rs", "pub fn other() {}\n");
        std::fs::remove_file(place.0.join("c.rs")).expect("a file");
        place.write("d.rs", "pub fn d() {}\n");
        let second = Index::of(&place.0, Language::Rust, Some(&first));
        assert_eq!(names(&second), ["a.a", "b.other", "d.d"]);
        let is_same = |at: usize| Arc::ptr_eq(&first.files[at].names, &second.files[at].names);
        assert!(is_same(0) && !is_same(1));
        // A file that is too large is not read at all.
        let large = "pub fn large() {}\n".repeat(LARGEST as usize / 18 + 1);
        place.write("a.rs", large);
        let third = Index::of(&place.0, Language::Rust, Some(&second));
        assert_eq!(names(&third), ["b.other", "d.d"]);
    }
}
