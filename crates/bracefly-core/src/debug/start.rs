//! What can be started: the file in front, or what the project around it builds
//! and runs. This looks at files only, so that the title bar can say at any
//! time what its button would start; which programs there are for it shows once
//! somebody presses that.

use std::fs;
use std::io::{BufRead, BufReader, Read as _};
use std::path::{Path, PathBuf};

use crate::lang::{Language, program_of};
use crate::near::{self, Content};
use crate::programs::{self, command};

/// The words of a command.
pub(crate) type Words = Vec<String>;

/// Something that can be started.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Start {
    /// What the list of them and the title bar call it.
    pub(crate) name: String,
    /// The folder that it begins in.
    pub(crate) folder: PathBuf,
    /// The file that `{file}` stands for, if it is about one.
    pub(crate) file: Option<PathBuf>,
    /// The word of its language, by which a debugger is chosen.
    pub(crate) language: String,
    /// What runs it: commands one after the other, the last one of which is the
    /// program itself.
    pub(crate) run: Vec<Words>,
    /// What builds it for a debugger.
    pub(crate) build: Vec<Words>,
    /// A command that says where the program is that was built. Its answer is
    /// `{found}`.
    pub(crate) find: Option<Words>,
    /// The program or the file that a debugger starts; `None` for what can only
    /// run.
    pub(crate) program: Option<String>,
    /// What the program gets on its command line.
    pub(crate) arguments: Words,
    /// The variables that it gets.
    pub(crate) variables: Vec<(String, String)>,
}

/// The largest file of a project or a folder that is read for what it starts.
const LARGEST: u64 = 1 << 20;

/// What is in the file at `path`, which says something of a project.
pub(crate) fn read_small(path: &Path) -> Content {
    Content::up_to(path, LARGEST)
}

/// The longest first line that is read of a file.
const FIRST_LINE: u64 = 4096;

/// The first line of the file at `path`; an empty one when there is none.
pub(crate) fn first_line(path: &Path) -> String {
    let mut line = Vec::new();
    // Something else than a file might never say a line.
    let file = near::is_file(path).then(|| fs::File::open(path));
    if let Some(Ok(file)) = file {
        let _ = BufReader::new(file.take(FIRST_LINE)).read_until(b'\n', &mut line);
    }
    String::from_utf8_lossy(&line).trim_end().to_owned()
}

/// The shell that the script at `path` is for, by its first line or else by its
/// `extension`: a name in braces for one of [`programs`]. What is written for sh
/// runs in bash.
fn shell_of(path: &Path, extension: &str) -> &'static str {
    match program_of(&first_line(path)).unwrap_or(extension) {
        "zsh" => "{zsh}",
        "ksh" => "{ksh}",
        _ => "{bash}",
    }
}

/// The words of a command that has no placeholders of the user in it.
pub(super) fn plain(words: &[&str]) -> Words {
    words.iter().map(|word| (*word).to_owned()).collect()
}

/// The name of a file or folder as text.
pub(crate) fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

impl Start {
    /// The start of the file at `path`, in `language`, by itself; `None` when
    /// such a file does not run.
    pub(crate) fn of_file(path: &Path, language: Language) -> Option<Self> {
        let definition = language.definition();
        let run = &definition.run;
        let name = name_of(path);
        let small = name.to_lowercase();
        let extension = path
            .extension()
            .map(|own| own.to_string_lossy().to_lowercase());
        let extension = extension.as_deref().unwrap_or_default();
        // One whose first line names the program has no extension of the
        // language.
        let is_usual = definition.extensions.contains(&extension);
        let runs = if is_usual {
            run.only.is_empty() || run.only.contains(&extension)
        } else {
            !definition.files.contains(&small.as_str())
        };
        let (last, before) = run.steps.split_last().filter(|_| runs)?;
        let words = |line: &&str| -> Words {
            let word = |word: String| match word.as_str() {
                "{shell}" => shell_of(path, extension).to_owned(),
                _ => word,
            };
            command::words(line).into_iter().map(word).collect()
        };
        let mut all: Vec<Words> = run.steps.iter().map(words).collect();
        all.last_mut()?.push(command::ARGUMENTS.to_owned());
        let is_built = last.starts_with("{built}");
        Some(Self {
            name,
            folder: path.parent()?.to_path_buf(),
            file: Some(path.to_path_buf()),
            language: definition.id.to_owned(),
            run: all,
            build: before.iter().map(words).collect(),
            find: None,
            program: Some(if is_built { "{built}" } else { "{file}" }.to_owned()),
            arguments: Vec::new(),
            variables: Vec::new(),
        })
    }

    /// The commands that run it, for the eyes of the user before anybody has
    /// looked for the programs behind them. The Python of a project itself, not
    /// above `root`, shows with its path, because it is a program of the project.
    pub(crate) fn told(&self, root: &Path) -> Vec<String> {
        let value = |name: &str| Some(self.told_value(name, root));
        let line = |words: &Words| {
            let filled = |word: &String| command::filled(word, &value);
            let all = command::with_arguments(words, &self.arguments, filled);
            command::shown(&all.unwrap_or_default())
        };
        self.run.iter().map(line).collect()
    }

    /// What `name` in braces stands for there. Whoever wrote the start also wrote what some
    /// of the names stand for, so none of those may hide it.
    fn told_value(&self, name: &str, root: &Path) -> String {
        let file = self.file.as_deref();
        let whole = |path: &Path| path.to_string_lossy().into_owned();
        let short = |path: &Path| whole(path.strip_prefix(&self.folder).unwrap_or(path));
        let of_project = || programs::virtual_python(&self.folder, root);
        let known = match name {
            "name" => Some(self.name.clone()),
            "folder" => Some(whole(&self.folder)),
            "project" => Some(whole(self.project(root))),
            "file" => file.map(short),
            "built" => file.map(|file| name_of(&file.with_extension(""))),
            "program" => self.program.as_deref().and_then(|program| {
                // It does not stand in itself.
                let value = |name: &str| {
                    let is_other = name != "program";
                    is_other.then(|| self.told_value(name, root))
                };
                command::filled(program, &value).ok()
            }),
            "python" if let Some(own) = of_project() => Some(short(&own)),
            tool => programs::usual_name(tool).map(str::to_owned),
        };
        // What stands for nothing here is told as it is written.
        known.unwrap_or_else(|| format!("{{{name}}}"))
    }

    /// The folder of the package of npm that it belongs to, and of all packages where they
    /// lie in one of another, but none above `root`; without any its own folder.
    pub(crate) fn project(&self, root: &Path) -> &Path {
        let folder = self.folder.as_path();
        let is_inside = |above: &&Path| above.starts_with(root);
        let above = folder.ancestors().take_while(is_inside);
        let has_package = |above: &&Path| near::is_file(&above.join("package.json"));
        above.filter(has_package).last().unwrap_or(folder)
    }

    /// Whether both start the same program in the same way.
    pub(crate) fn is_like(&self, other: &Self) -> bool {
        (&self.folder, &self.run, &self.file) == (&other.folder, &other.run, &other.file)
    }
}

#[cfg(test)]
mod tests {
    use super::{Content, LARGEST, Start, plain, read_small};
    use crate::lang::Language;
    use crate::testing::Place;
    use std::path::Path;

    fn start(path: &str, first_line: &str) -> Option<Start> {
        let path = Path::new(path);
        Start::of_file(path, Language::detect(path, first_line))
    }

    #[test]
    fn only_a_small_file_is_read() {
        let place = Place::new("small");
        place.write("small", "text");
        let small = read_small(&place.0.join("small")).bytes();
        assert_eq!(small, Some(b"text".to_vec()));
        for (name, length) in [("most", LARGEST), ("large", LARGEST + 1)] {
            let file = std::fs::File::create(place.0.join(name)).expect("a file");
            file.set_len(length).expect("a length");
            let is_read = read_small(&place.0.join(name)).bytes().is_some();
            assert_eq!(is_read, length == LARGEST, "{name}");
        }
        // A folder is no file, and neither is what is not there.
        assert_eq!(read_small(&place.0), Content::Nothing);
        assert_eq!(read_small(&place.0.join("none")), Content::Nothing);
    }

    #[test]
    fn a_script_runs_by_the_program_of_its_language() {
        let python = start("/work/tides.py", "").expect("it runs");
        assert_eq!(python.name, "tides.py");
        assert_eq!(python.folder, Path::new("/work"));
        assert_eq!(python.language, "python");
        assert_eq!(python.run, [plain(&["{python}", "{file}", "{arguments}"])]);
        assert_eq!(python.program.as_deref(), Some("{file}"));
        assert!(python.build.is_empty());
        // Its first line names the program where its name says nothing.
        assert_eq!(
            start("/work/run", "#!/usr/bin/env python3")
                .expect("it runs")
                .language,
            "python"
        );
        assert!(start("/work/run", "").is_none());
    }

    #[test]
    fn a_script_of_the_shell_runs_in_the_one_that_it_is_for() {
        let place = Place::new("start-shell");
        for (name, line, shell) in [
            ("a.sh", "", "{bash}"),
            ("a.zsh", "", "{zsh}"),
            ("a.ksh", "", "{ksh}"),
            ("b.sh", "#!/bin/zsh -f", "{zsh}"),
            ("c.zsh", "#!/usr/bin/env bash", "{bash}"),
            ("d.sh", "#!/bin/sh", "{bash}"),
        ] {
            place.write(name, format!("{line}\necho 1\n"));
            let start = Start::of_file(&place.0.join(name), Language::Shell);
            let start = start.expect("it runs");
            assert_eq!(
                start.run,
                [plain(&[shell, "{file}", "{arguments}"])],
                "{name}"
            );
        }
        let start = Start::of_file(&place.0.join("a.zsh"), Language::Shell);
        assert_eq!(
            start.expect("it runs").told(Path::new("/work")),
            ["zsh a.zsh"]
        );
    }

    #[test]
    fn a_compiler_comes_before_the_program() {
        let c = start("/work/a.c", "").expect("it runs");
        let build = plain(&["{c}", "-g", "-o", "{built}", "{file}"]);
        assert_eq!(c.run, [build.clone(), plain(&["{built}", "{arguments}"])]);
        assert_eq!(c.build, [build]);
        assert_eq!(c.program.as_deref(), Some("{built}"));
        // C++ of today, whichever compiler builds it.
        let cpp = start("/work/a.cpp", "").expect("it runs");
        assert_eq!(cpp.run[0][..2], ["{cpp}", "-std=c++20"]);
        // Java makes a file for its own machine, which no debugger starts.
        let kotlin = start("/work/a.kt", "").expect("it runs");
        assert_eq!(kotlin.run[1][..2], ["java", "-jar"]);
    }

    #[test]
    fn a_start_tells_its_commands_as_somebody_would_type_them() {
        let mut python = start("/work/tides.py", "").expect("it runs");
        assert_eq!(python.told(Path::new("/work")), ["python tides.py"]);
        python.arguments = plain(&["hamburg", "a b"]);
        assert_eq!(
            python.told(Path::new("/work")),
            ["python tides.py hamburg \"a b\""]
        );
        let c = start("/work/a.c", "").expect("it runs");
        assert_eq!(c.told(Path::new("/work")), ["cc -g -o a a.c", "a"]);
        let mut cargo = Start {
            run: vec![plain(&["cargo", "run", "--", "{arguments}"])],
            ..Start::default()
        };
        assert_eq!(cargo.told(Path::new("/work")), ["cargo run"]);
        cargo.arguments = plain(&["3"]);
        assert_eq!(cargo.told(Path::new("/work")), ["cargo run -- 3"]);
        // Braces of the command itself.
        cargo.run = vec![plain(&["awk", "{print} {}", "{arguments}"])];
        assert_eq!(cargo.told(Path::new("/work")), ["awk \"{print} {}\" 3"]);
    }

    #[test]
    fn what_no_program_runs_has_no_start() {
        for name in [
            "a.h",
            "a.hpp",
            "a.jsx",
            "a.tsx",
            "a.pyi",
            "a.psm1",
            "gemfile",
            "Rakefile",
            ".bashrc",
            "a.md",
            "a.json",
            "a.css",
            "Cargo.toml",
            "a",
        ] {
            assert_eq!(start(&format!("/work/{name}"), ""), None, "{name}");
        }
    }

    #[test]
    fn every_language_that_runs_names_its_file_and_what_it_built() {
        for language in crate::lang::BUILT_IN {
            let steps = language.definition().run.steps;
            let Some((last, before)) = steps.split_last() else {
                continue;
            };
            assert!(steps[0].contains("{file}"), "{language:?}");
            assert_eq!(last.contains("{built}"), !before.is_empty(), "{language:?}");
            assert!(
                before.iter().all(|line| line.contains("{built}")),
                "{language:?}"
            );
        }
    }
}
