//! The programs of this computer, as the user's own shell would find them: by
//! the folders of the search path. The layer of the system says what those are
//! at the moment, because an editor that runs for days would know only those of
//! its start, and on macOS none of the user's. One that the settings name goes
//! before those.

pub(crate) mod command;
pub(crate) mod sources;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::near;

/// What the programs that the editor starts find around them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Environment {
    /// The variables that differ from those that the editor has itself.
    pub variables: Vec<(String, String)>,
    /// The folders of the search path, in their order.
    pub path: Vec<PathBuf>,
    /// The endings of the files that are programs, such as `.exe`, in their
    /// order; none where the name alone is that of a program.
    pub endings: Vec<String>,
    /// The programs that the settings name: what the editor calls each, and its
    /// path or the name of another one.
    pub named: Vec<Named>,
    /// The programs in the search path, once somebody listed them.
    pub files: Option<Arc<Files>>,
}

/// The names of the programs in the folders of a search path, each with the place of
/// its folder, in small letters: whether a file has one of them is asked again.
#[derive(Debug, PartialEq, Eq)]
pub struct Files(HashSet<(usize, String)>);

/// A program that the settings name: what the editor calls it, such as `java` or
/// one of [`TOOLS`], and its path or its name.
pub type Named = (String, String);

/// The names in braces that stand for the first of these programs that is
/// there, each with what it is called before anybody has looked for them.
const TOOLS: [(&str, &str, &[&str]); 7] = [
    ("python", "python", &["python3", "python"]),
    ("c", "cc", &["clang", "gcc", "cc"]),
    ("cpp", "c++", &["clang++", "g++", "c++"]),
    ("powershell", "powershell", &["pwsh", "powershell"]),
    ("bash", "bash", &["bash", "sh"]),
    ("zsh", "zsh", &["zsh"]),
    ("ksh", "ksh", &["ksh"]),
];

/// The folders of virtual environments of Python in a project.
const VIRTUAL: [&str; 2] = [".venv", "venv"];

impl Environment {
    /// The same with these programs `named`. What starts others is to find them as
    /// well: their folders stand first in the search path, and what is written in
    /// Java learns which Java it is.
    pub(crate) fn with(mut self, named: Vec<Named>) -> Self {
        const HOME: &str = "JAVA_HOME";
        self.named = named;
        let mut folders: Vec<PathBuf> = Vec::new();
        for (name, _) in &self.named {
            let program = self.find(name);
            let Some(folder) = program.as_deref().and_then(Path::parent) else {
                continue;
            };
            // Every Java has such a file beside the folder of its programs.
            let home = folder.parent().filter(|_| name == "java");
            if let Some(home) = home.filter(|home| home.join("release").is_file()) {
                self.variables.retain(|(known, _)| known != HOME);
                let home = home.to_string_lossy().into_owned();
                self.variables.push((HOME.to_owned(), home));
            }
            if !folders.iter().any(|known| known == folder) {
                folders.push(folder.to_path_buf());
            }
        }
        if folders.is_empty() {
            return self;
        }
        folders.append(&mut self.path);
        self.path = folders;
        // Its folders have other places now.
        self.files = None;
        if let Ok(path) = std::env::join_paths(&self.path) {
            let is_path = |name: &str| name.eq_ignore_ascii_case("PATH");
            self.variables.retain(|(known, _)| !is_path(known));
            let path = path.to_string_lossy().into_owned();
            self.variables.push(("PATH".to_owned(), path));
        }
        self
    }

    /// What the settings say in the place of the program `name`, if they do.
    pub(crate) fn named(&self, name: &str) -> Option<&str> {
        let mut named = self.named.iter();
        let own = named.find(|(known, _)| known == name);
        own.map(|(_, program)| program.as_str())
    }

    /// The program that is called `name`: the one that the settings name for it, a
    /// file at that path, or one of that name in the search path.
    pub(crate) fn find(&self, name: &str) -> Option<PathBuf> {
        self.first_of(&[name])
    }

    /// The first of `names` that is a program. What the Store of Windows
    /// installs is no file to look at but only an entry that starts something,
    /// and it is there for programs that are not installed as well, so it comes
    /// last.
    fn first_of(&self, names: &[&str]) -> Option<PathBuf> {
        self.first_by(
            names,
            [&|path| path.is_file(), &|path| {
                path.symlink_metadata().is_ok_and(|entry| !entry.is_dir())
            }],
        )
    }

    /// The first of `names` that one of `kinds` knows, the first kind that knows
    /// any before the next one.
    fn first_by(&self, names: &[&str], kinds: [&dyn Fn(&Path) -> bool; 2]) -> Option<PathBuf> {
        kinds
            .iter()
            .find_map(|is_it| names.iter().find_map(|name| self.look_for(name, is_it)))
    }

    fn look_for(&self, name: &str, is_it: impl Fn(&Path) -> bool) -> Option<PathBuf> {
        let name = self.named(name).unwrap_or(name);
        if name.is_empty() {
            return None;
        }
        // One without an ending of a program has each of them behind it.
        let has_ending = self.endings.is_empty() || self.is_program(name);
        let own = has_ending.then(|| name.to_owned());
        let with_ending = self.endings.iter().map(|ending| format!("{name}{ending}"));
        let names: Vec<String> = own.into_iter().chain(with_ending).collect();
        let is_real = |path: &Path| {
            let is_stand_in = cfg!(target_os = "macos") && is_stand_in(path, Path::new("/"));
            is_it(path) && !is_stand_in
        };
        if name.contains(['/', '\\']) {
            let mut paths = names.iter().map(PathBuf::from);
            return paths.find(|path| is_real(path) && path.is_absolute());
        }
        let folders = self.path.iter().enumerate();
        let mut folders = folders.filter(|(_, folder)| folder.is_absolute());
        folders.find_map(|(place, folder)| {
            let can_be = |name: &&String| {
                let files = self.files.as_ref();
                files.is_none_or(|files| files.0.contains(&(place, name.to_lowercase())))
            };
            let mut paths = names.iter().filter(can_be).map(|name| folder.join(name));
            paths.find(|path| is_real(path))
        })
    }

    /// Whether the name of a file has the ending of a program.
    fn is_program(&self, name: &str) -> bool {
        let ending = Path::new(name).extension();
        ending.is_some_and(|own| {
            let is_own = |ending: &String| own.eq_ignore_ascii_case(ending.trim_start_matches('.'));
            self.endings.iter().any(is_own)
        })
    }

    /// The same with the names of all programs in its search path, for somebody who
    /// looks for many at once: a computer can have a hundred folders there, and each
    /// name that is missing would be asked for in all of them.
    pub(crate) fn listed(mut self) -> Self {
        let mut files = HashSet::new();
        for (place, folder) in self.path.iter().enumerate() {
            let entries = folder.is_absolute().then(|| folder.read_dir());
            for entry in entries.into_iter().flatten().flatten().flatten() {
                let name = entry.file_name().to_string_lossy().to_lowercase();
                if self.endings.is_empty() || self.is_program(&name) {
                    files.insert((place, name));
                }
            }
        }
        self.files = Some(Arc::new(Files(files)));
        self
    }

    /// The program that the name `tool` in braces stands for: that of Python
    /// from the virtual environment next to `folder`, up to `root`, if there
    /// is one, and otherwise the one that the settings name for it.
    pub(crate) fn tool(&self, tool: &str, folder: &Path, root: &Path) -> Option<PathBuf> {
        let (.., names) = TOOLS.iter().find(|(name, ..)| *name == tool)?;
        if tool == "python"
            && let Some(own) = virtual_python(folder, root)
        {
            return Some(own);
        }
        if self.named(tool).is_some() {
            return self.find(tool);
        }
        match tool {
            // Where programs have an ending, the usual one has the shorter name.
            "python" if !self.endings.is_empty() => {
                let names: Vec<&str> = names.iter().rev().copied().collect();
                self.first_of(&names)
            }
            // The one in the folder of Windows is for a Linux beside it, which
            // knows the files by other paths. That of Git lies where Git is.
            "bash" if !self.endings.is_empty() => {
                let git = self.find("git")?;
                let mut folders = git.ancestors().skip(1).take(3);
                folders.find_map(|folder| self.find(&folder.join("bin/bash").to_string_lossy()))
            }
            _ => self.first_of(names),
        }
    }

    /// The search path for a program that works in a folder of somebody else, where it has
    /// folders that begin nowhere: without those, because each would be one of that folder.
    pub(crate) fn path_for_others(&self) -> Option<(String, Option<String>)> {
        let is_whole = |folder: &&PathBuf| folder.is_absolute();
        if self.path.iter().all(|folder| folder.is_absolute()) {
            return None;
        }
        let path = std::env::join_paths(self.path.iter().filter(is_whole)).ok()?;
        Some(("PATH".to_owned(), Some(path.to_string_lossy().into_owned())))
    }

    /// What the variable `name` holds: that of the user's shell before that of
    /// the editor.
    pub(crate) fn variable(&self, name: &str) -> Option<String> {
        let mut own = self.variables.iter().rev();
        let own = own.find(|(known, _)| known.eq_ignore_ascii_case(name));
        let own = own.map(|(_, value)| value.clone());
        own.or_else(|| std::env::var(name).ok())
    }

    /// The programs of which the name `tool` in braces needs one; its own
    /// name when it stands for none, or for one that the settings name.
    pub(crate) fn names_of(&self, tool: &str) -> Vec<String> {
        if self.named(tool).is_some() {
            return vec![tool.to_owned()];
        }
        // Windows has another bash, which does not count.
        if tool == "bash" && !self.endings.is_empty() {
            return vec!["Git Bash".to_owned()];
        }
        let own = TOOLS.iter().find(|(name, ..)| *name == tool);
        let names = match own {
            // Any of the compilers will do; the others have two names for one
            // program.
            Some(("c" | "cpp", _, names)) => names.to_vec(),
            Some((_, usual, _)) => vec![*usual],
            None => vec![tool],
        };
        names.into_iter().map(str::to_owned).collect()
    }
}

/// Whether the file at `path` is a script that the system does not start by itself:
/// one that came out of an archive can have lost its mark as a program.
pub(crate) fn needs_shell(path: &Path) -> bool {
    #[cfg(unix)]
    let is_marked = {
        use std::os::unix::fs::PermissionsExt as _;
        let file = path.metadata();
        !file.is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 == 0)
    };
    // Windows goes by the ending of a name.
    #[cfg(not(unix))]
    let is_marked = {
        let _ = path;
        true
    };
    !is_marked && crate::debug::start::first_line(path).starts_with("#!")
}

/// Whether the program of macOS at `path` only says that the real one is missing.
/// Every Mac has such ones for the tools of its developers and for Java, and some of
/// them open a box when they start. `root` is the folder of the system.
fn is_stand_in(path: &Path, root: &Path) -> bool {
    const TOOLS: [&str; 11] = [
        "c++", "cc", "clang", "clang++", "g++", "gcc", "git", "make", "python3", "swift", "swiftc",
    ];
    /// Where the tools are, or where it stands who has them.
    const PLACES: [&str; 3] = [
        "Library/Developer/CommandLineTools",
        "Applications/Xcode.app",
        "var/db/xcode_select_link",
    ];
    const MACHINES: &str = "Library/Java/JavaVirtualMachines";
    let Ok(name) = path.strip_prefix(root.join("usr/bin")) else {
        return false;
    };
    let name = name.to_string_lossy();
    if name == "java" {
        let homes = [Some(root.to_path_buf()), std::env::home_dir()];
        let has_one = |home: PathBuf| {
            let machines = home.join(MACHINES).read_dir();
            machines.is_ok_and(|mut machines| machines.next().is_some())
        };
        return !homes.into_iter().flatten().any(has_one);
    }
    let is_there = |place: &&str| root.join(place).symlink_metadata().is_ok();
    TOOLS.contains(&&*name) && !PLACES.iter().any(is_there)
}

/// What the name `tool` in braces is called before anybody has looked for a
/// program; `None` when it stands for none.
pub(crate) fn usual_name(tool: &str) -> Option<&'static str> {
    let own = TOOLS.iter().find(|(name, ..)| *name == tool);
    own.map(|(_, usual, _)| *usual)
}

/// The Python of the virtual environment in `folder` or in the next folder
/// above it that has one, not above `root`.
pub(crate) fn virtual_python(folder: &Path, root: &Path) -> Option<PathBuf> {
    let is_inside = |above: &&Path| above.starts_with(root) || *above == folder;
    let mut folders = folder.ancestors().take_while(is_inside);
    folders.find_map(|folder| {
        let mut pythons = VIRTUAL.iter().flat_map(|name| {
            let own = near::reached(folder, name);
            let own = own.into_iter();
            own.flat_map(|own| {
                ["Scripts/python.exe", "bin/python"].map(|python| (own.clone(), python))
            })
        });
        pythons.find_map(|(own, python)| {
            let python = near::reached(&own, python)?;
            python.is_file().then(|| python.components().collect())
        })
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::Environment;
    use crate::testing::{Place, Random};
    use std::path::{Path, PathBuf};

    /// A folder with these programs.
    pub(crate) fn with_programs(name: &str, programs: &[&str]) -> Place {
        let place = Place::new(name);
        for program in programs {
            place.write(program, "");
        }
        place
    }

    /// An environment as on Windows with programs in these folders.
    pub(crate) fn of_windows(path: &[PathBuf]) -> Environment {
        Environment {
            path: path.to_vec(),
            endings: [".COM", ".EXE", ".BAT", ".CMD"].map(str::to_owned).to_vec(),
            ..Environment::default()
        }
    }

    /// One as on macOS.
    fn of_macos(path: &[PathBuf]) -> Environment {
        Environment {
            path: path.to_vec(),
            ..Environment::default()
        }
    }

    #[test]
    fn programs_are_found_in_the_order_of_the_path_and_of_the_endings() {
        let place = with_programs(
            "programs",
            &[
                "one/npm",
                "one/npm.CMD",
                "one/node.EXE",
                "one/tool.py",
                "two/node.EXE",
                "two/go.EXE",
                "two/x.EXE/y",
            ],
        );
        let (one, two) = (place.0.join("one"), place.0.join("two"));
        let path = [PathBuf::from("relative"), one.clone(), two.clone()];
        let environment = of_windows(&path);
        for (name, found) in [
            ("node", Some(one.join("node.EXE"))),
            ("node.EXE", Some(one.join("node.EXE"))),
            // The file for the other shells has no ending and is no program.
            ("npm", Some(one.join("npm.CMD"))),
            ("go", Some(two.join("go.EXE"))),
            // A folder is none, and neither is what has another ending.
            ("x", None),
            ("tool", None),
            ("tool.py", None),
            ("", None),
            // A path that begins nowhere.
            ("two/go", None),
        ] {
            assert_eq!(environment.find(name), found, "{name}");
        }
        let whole = two.join("go").to_string_lossy().into_owned();
        assert_eq!(environment.find(&whole), Some(two.join("go.EXE")));
        // What is only an entry comes after every program, in whichever folder.
        let is_python = |path: &Path| path == two.join("python.EXE");
        let is_entry = |path: &Path| path.starts_with(&one);
        let names = ["python3", "python"];
        assert_eq!(
            environment.first_by(&names, [&is_python, &is_entry]),
            Some(two.join("python.EXE"))
        );
        assert_eq!(
            environment.first_by(&names, [&|_| false, &is_entry]),
            Some(one.join("python3.COM"))
        );
        // A folder that begins nowhere would be another one for every program.
        let here = Environment {
            path: vec![PathBuf::from(".")],
            endings: vec![".toml".to_owned()],
            ..Environment::default()
        };
        assert!(Path::new("./Cargo.toml").is_file());
        assert_eq!(here.find("Cargo"), None);
        // Neither does one that the editor starts in such a folder look there.
        let whole = Environment {
            path: vec![one.clone()],
            ..Environment::default()
        };
        assert_eq!(whole.path_for_others(), None);
        let mixed = Environment {
            path: [".", "bin", ""]
                .map(PathBuf::from)
                .into_iter()
                .chain([one.clone()])
                .collect(),
            ..Environment::default()
        };
        let whole = one.to_string_lossy().into_owned();
        assert_eq!(
            mixed.path_for_others(),
            Some(("PATH".to_owned(), Some(whole)))
        );
        // Where a program has no ending, its name is all.
        let plain = of_macos(&path);
        assert_eq!(plain.find("npm"), Some(one.join("npm")));
        assert_eq!(plain.find("node"), None);
    }

    #[test]
    fn the_python_of_the_project_comes_first() {
        let place = with_programs(
            "programs-python",
            &[
                "tools/python.EXE",
                "tools/python3.EXE",
                "tools/python",
                "tools/python3",
                "tools/clang",
                "tools/gcc",
                "tools/sh",
                "venv/Scripts/python.exe",
                "work/src/deep/a.py",
            ],
        );
        let (root, tools) = (place.0.join("work"), place.0.join("tools"));
        let folder = root.join("src").join("deep");
        let windows = of_windows(std::slice::from_ref(&tools));
        let macos = of_macos(std::slice::from_ref(&tools));
        let python = |environment: &Environment| environment.tool("python", &folder, &root);
        // What lies above the folder of the window is not of the project. The
        // usual one has another name on each system.
        assert_eq!(python(&windows), Some(tools.join("python.EXE")));
        assert_eq!(python(&macos), Some(tools.join("python3")));
        place.write("work/venv/bin/python", "");
        let own = root.join("venv").join("bin").join("python");
        assert_eq!(python(&windows), Some(own));
        place.write("work/src/.venv/Scripts/python.exe", "");
        let own = root
            .join("src")
            .join(".venv")
            .join("Scripts")
            .join("python.exe");
        assert_eq!(python(&macos), Some(own));
        // Links to another computer are none, and the next one counts.
        #[cfg(windows)]
        {
            let nearer = root.join("src").join("deep").join(".venv");
            place.write("home/Scripts/python.exe", "");
            if place.link_away("work/src/deep/.venv", "home") {
                assert!(nearer.join("Scripts").join("python.exe").is_file());
                assert!(!python(&macos).expect("the one above").starts_with(&nearer));
            }
        }
        // The other names stand for the first one that is there.
        let tool = |name: &str| macos.tool(name, &folder, &root);
        assert_eq!(tool("c"), Some(tools.join("clang")));
        assert_eq!(tool("bash"), Some(tools.join("sh")));
        assert_eq!((tool("cpp"), tool("ruby")), (None, None));
    }

    #[test]
    fn the_bash_of_windows_is_that_of_git() {
        let place = with_programs("programs-bash", &["System32/bash.EXE"]);
        let git = place.0.join("Git");
        let environment = of_windows(&[place.0.join("System32"), git.join("cmd")]);
        let bash = || environment.tool("bash", Path::new("/"), Path::new("/"));
        assert_eq!(bash(), None);
        place.write("Git/cmd/git.EXE", "");
        place.write("Git/bin/bash.EXE", "");
        assert!(bash().expect("bash").starts_with(&git));
    }

    fn named(name: &str, program: &str) -> Vec<(String, String)> {
        vec![(name.to_owned(), program.to_owned())]
    }

    #[test]
    fn what_a_mac_has_in_the_place_of_a_program_is_none() {
        let place = with_programs("programs-stand-in", &["usr/bin/clang", "opt/bin/clang"]);
        let root = &place.0;
        let is_none = |path: &str| super::is_stand_in(&root.join(path), root);
        for name in ["clang", "python3", "swiftc", "make"] {
            assert!(is_none(&format!("usr/bin/{name}")), "{name}");
            assert!(!is_none(&format!("opt/bin/{name}")), "{name}");
        }
        // What belongs to the system itself is what it is.
        assert!(!is_none("usr/bin/ruby") && !is_none("usr/bin/zsh"));
        for tools in [
            "Library/Developer/CommandLineTools",
            "Applications/Xcode.app",
        ] {
            std::fs::create_dir_all(root.join(tools)).expect("a folder");
            assert!(!is_none("usr/bin/clang"), "{tools}");
            std::fs::remove_dir_all(root.join(tools)).expect("it goes");
        }
        place.write("var/db/xcode_select_link", "");
        assert!(!is_none("usr/bin/clang"));
        // A Java of its own lies in a folder for them.
        let machines = root.join("Library/Java/JavaVirtualMachines");
        let own = std::env::home_dir().map(|home| home.join("Library/Java"));
        if own.is_none_or(|own| !own.exists()) {
            assert!(is_none("usr/bin/java"));
            std::fs::create_dir_all(&machines).expect("a folder");
            assert!(is_none("usr/bin/java"));
        }
        place.write("Library/Java/JavaVirtualMachines/temurin-25.jdk", "");
        assert!(!is_none("usr/bin/java"));
    }

    #[test]
    fn a_list_of_the_programs_finds_the_same_ones() {
        let mut random = Random(0x9C_11D5);
        let names = ["go", "Node", "tool.py", "python3.14", "x"];
        for round in 0..60 {
            let place = Place::new(&format!("programs-listed-{round}"));
            let mut folders = Vec::new();
            for folder in ["one", "two", "three"] {
                for name in names {
                    let ending = random.pick(&["", ".EXE", ".cmd", ".txt"]);
                    match random.below(4) {
                        0 => place.write(&format!("{folder}/{name}{ending}"), ""),
                        // A folder with such a name is no program.
                        1 => place.write(&format!("{folder}/{name}{ending}/a"), ""),
                        _ => {}
                    }
                }
                folders.push(place.0.join(folder));
            }
            // One that is not there and one that begins nowhere.
            folders.insert(random.below(3), place.0.join("gone"));
            folders.insert(random.below(3), PathBuf::from("one"));
            for environment in [of_windows(&folders), of_macos(&folders)] {
                let listed = environment.clone().listed();
                for name in names
                    .into_iter()
                    .chain(["go.exe", "NODE", "gone", "one/go"])
                {
                    assert_eq!(listed.find(name), environment.find(name), "{name} {round}");
                }
            }
        }
        // Folders that come before the others give them other places.
        let place = with_programs("programs-listed-later", &["one/go.EXE", "own/java.EXE"]);
        let environment = of_windows(&[place.0.join("one")]).listed();
        let java = place.0.join("own").join("java.EXE");
        let named = environment.with(named("java", &java.to_string_lossy()));
        assert_eq!(named.find("go"), Some(place.0.join("one").join("go.EXE")));
    }

    #[test]
    fn a_program_of_the_settings_goes_before_that_of_the_path() {
        let place = with_programs(
            "programs-named",
            &[
                "one/java.EXE",
                "own/java.EXE",
                "one/clang.EXE",
                "one/pypy3.EXE",
            ],
        );
        let (one, own) = (place.0.join("one"), place.0.join("own"));
        let folder = place.0.join("work");
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let with = |name: &str, program: &str| {
            of_windows(std::slice::from_ref(&one)).with(named(name, program))
        };
        let java = with("java", &text(&own.join("java")));
        assert_eq!(java.find("java"), Some(own.join("java.EXE")));
        assert_eq!(java.named("java"), Some(&*text(&own.join("java"))));
        // The others are found as before, and one with a name instead of a path
        // is that program.
        assert_eq!(java.find("clang"), Some(one.join("clang.EXE")));
        let python = with("python", "pypy3");
        let tool = |environment: &Environment, name: &str| environment.tool(name, &folder, &folder);
        assert_eq!(tool(&python, "python"), Some(one.join("pypy3.EXE")));
        // A name in braces can stand for one of several, or for one of the user.
        assert_eq!(tool(&java, "c"), Some(one.join("clang.EXE")));
        let c = with("c", &text(&own.join("java.EXE")));
        assert_eq!(tool(&c, "c"), Some(own.join("java.EXE")));
        let clang = with("clang", &text(&own.join("java.EXE")));
        assert_eq!(tool(&clang, "c"), Some(own.join("java.EXE")));
        // One that is not there is missing, whatever the path has.
        let gone = with("java", &text(&own.join("gone")));
        assert_eq!(gone.find("java"), None);
        assert_eq!(gone.names_of("java"), ["java"]);
        assert_eq!(with("c", "gone").names_of("c"), ["c"]);
        assert_eq!(java.names_of("c"), ["clang", "gcc", "cc"]);
    }

    #[test]
    fn what_starts_others_finds_the_programs_of_the_settings_first() {
        let place = with_programs(
            "programs-path",
            &[
                "one/go",
                "jdk/release",
                "jdk/bin/java",
                "usr/bin/java",
                "own/dlv",
            ],
        );
        let one = place.0.join("one");
        let (java, dlv) = (
            place.0.join("jdk/bin/java"),
            place.0.join("own").join("dlv"),
        );
        let before = Environment {
            variables: vec![
                ("Path".to_owned(), "before".to_owned()),
                ("JAVA_HOME".to_owned(), "before".to_owned()),
                ("TIDE".to_owned(), "high".to_owned()),
            ],
            path: vec![one.clone()],
            ..Environment::default()
        };
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let mut both = named("java", &text(&java));
        both.extend(named("dlv", &text(&dlv)));
        // Two in one folder have one place in the path.
        both.extend(named("gopls", &text(&dlv)));
        both.extend(named("gone", &text(&place.0.join("gone"))));
        let after = before.clone().with(both);
        let folders = [java.parent(), dlv.parent(), Some(&*one)];
        let folders = folders.map(|folder| folder.expect("a folder").to_path_buf());
        assert_eq!(after.path, folders);
        let joined = std::env::join_paths(&folders).expect("a path");
        assert_eq!(
            after.variable("PATH"),
            Some(joined.to_string_lossy().into_owned())
        );
        assert_eq!(after.variable("TIDE").as_deref(), Some("high"));
        assert_eq!(
            after.variable("JAVA_HOME"),
            Some(text(&place.0.join("jdk")))
        );
        assert_eq!(after.variables.len(), 3);
        // Another program that lies beside a Java is none.
        let go = before.clone().with(named("go", &text(&java)));
        assert_eq!(go.variable("JAVA_HOME").as_deref(), Some("before"));
        // That of macOS only looks like one, because it has no home.
        let stub = named("java", &text(&place.0.join("usr/bin/java")));
        let stub = before.clone().with(stub);
        assert_eq!(stub.variable("JAVA_HOME").as_deref(), Some("before"));
        // Nothing of all this without one that is there.
        let without = before.clone().with(named("java", "/nowhere/java"));
        assert_eq!(
            (&without.path, &without.variables),
            (&before.path, &before.variables)
        );
    }
}
