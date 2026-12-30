//! How one gets what is not there: with a command that the editor puts into the
//! terminal, or on a page. It installs and downloads nothing itself. The debuggers
//! and the tools for formatting say it in their files; here it stands for the
//! programs that run the languages.

use std::path::PathBuf;

use super::Environment;
use super::command;

/// How one gets something.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Source {
    /// The command that installs it.
    pub(crate) install: Option<Vec<String>>,
    /// The page where it is.
    pub(crate) page: Option<String>,
    /// The folder that it belongs into, where that is one of the editor.
    pub(crate) place: Option<PathBuf>,
}

/// The names by which the editor asks for some programs, the commands that install
/// them, that of Windows first, and the page where they are.
type Known = (
    &'static [&'static str],
    &'static [&'static str],
    &'static str,
);

const KNOWN: [Known; 31] = [
    (
        &["java"],
        &[
            "winget install --id EclipseAdoptium.Temurin.25.JDK",
            "brew install --cask temurin@25",
        ],
        "https://adoptium.net/installation",
    ),
    (
        &["gradle"],
        &["brew install gradle"],
        "https://gradle.org/install/",
    ),
    (
        &["mvn"],
        &["brew install maven"],
        "https://maven.apache.org/install.html",
    ),
    (
        &["kotlinc"],
        &["brew install kotlin"],
        "https://kotlinlang.org/docs/command-line.html",
    ),
    (
        &["groovy"],
        &["winget install --id Apache.Groovy.5", "brew install groovy"],
        "https://groovy.apache.org/download.html",
    ),
    (
        &["node", "npm"],
        &["winget install --id OpenJS.NodeJS.LTS", "brew install node"],
        "https://nodejs.org/en/download",
    ),
    (
        &["pnpm"],
        &["npm install --global pnpm"],
        "https://pnpm.io/installation",
    ),
    (
        &["yarn"],
        &["npm install --global yarn"],
        "https://yarnpkg.com/getting-started/install",
    ),
    (
        &["bun"],
        &["npm install --global bun"],
        "https://bun.sh/docs/installation",
    ),
    (
        &["python"],
        &[
            "winget install --id Python.Python.3.14",
            "brew install python",
        ],
        "https://www.python.org/downloads/",
    ),
    (
        &["go"],
        &["winget install --id GoLang.Go", "brew install go"],
        "https://go.dev/dl/",
    ),
    (
        &["cargo", "rustc"],
        &["winget install --id Rustlang.Rustup", "brew install rust"],
        "https://www.rust-lang.org/tools/install",
    ),
    (
        &["dotnet"],
        &[
            "winget install --id Microsoft.DotNet.SDK.10",
            "brew install --cask dotnet-sdk",
        ],
        "https://dotnet.microsoft.com/download",
    ),
    (
        &["c", "cpp", "clang", "gcc", "cc", "clang++", "g++", "c++"],
        &[
            "winget install --id BrechtSanders.WinLibs.POSIX.UCRT",
            "xcode-select --install",
        ],
        "https://winlibs.com",
    ),
    (
        &["make"],
        &[
            "winget install --id ezwinports.make",
            "xcode-select --install",
        ],
        "https://www.gnu.org/software/make/",
    ),
    (
        &["swift", "swiftc"],
        &[
            "winget install --id Swift.Toolchain",
            "xcode-select --install",
        ],
        "https://www.swift.org/install/",
    ),
    (
        &["php"],
        &["winget install --id PHP.PHP.8.5", "brew install php"],
        "https://www.php.net/downloads",
    ),
    (
        &["ruby"],
        &[
            "winget install --id RubyInstallerTeam.RubyWithDevKit.4.0",
            "brew install ruby",
        ],
        "https://www.ruby-lang.org/en/downloads/",
    ),
    (
        &["dart"],
        &[
            "winget install --id Google.DartSDK",
            "brew install dart-sdk",
        ],
        "https://dart.dev/get-dart",
    ),
    (
        &["lua"],
        &["winget install --id DEVCOM.Lua", "brew install lua"],
        "https://www.lua.org/download.html",
    ),
    (
        &["Rscript"],
        &["winget install --id RProject.R", "brew install r"],
        "https://cran.r-project.org",
    ),
    (
        &["powershell", "pwsh"],
        &[
            "winget install --id Microsoft.PowerShell",
            "brew install powershell",
        ],
        "https://learn.microsoft.com/powershell/scripting/install/installing-powershell",
    ),
    (
        &["perl"],
        &[
            "winget install --id StrawberryPerl.StrawberryPerl",
            "brew install perl",
        ],
        "https://www.perl.org/get.html",
    ),
    (
        &["scala"],
        &["brew install scala"],
        "https://www.scala-lang.org/download/",
    ),
    (
        &["zig"],
        &["winget install --id zig.zig", "brew install zig"],
        "https://ziglang.org/download/",
    ),
    (
        &["julia"],
        &[
            "winget install --id Julialang.Juliaup",
            "brew install juliaup",
        ],
        "https://julialang.org/install/",
    ),
    (
        &["elixir"],
        &["brew install elixir"],
        "https://elixir-lang.org/install.html",
    ),
    (
        &["runhaskell"],
        &["brew install ghc"],
        "https://www.haskell.org/ghcup/",
    ),
    // They come with Windows, and no other system has them.
    (
        &["cmd"],
        &[],
        "https://learn.microsoft.com/windows-server/administration/windows-commands/cmd",
    ),
    (
        &["cscript"],
        &[],
        "https://learn.microsoft.com/windows-server/administration/windows-commands/cscript",
    ),
    (
        &["git", "Git Bash"],
        &["winget install --id Git.Git", "xcode-select --install"],
        "https://git-scm.com/downloads",
    ),
];

impl Environment {
    /// How one gets something: with the first of `commands` whose program is there,
    /// or else on `page`, or without one with the first command that can be for this
    /// system.
    pub(crate) fn source(&self, commands: Vec<Vec<String>>, page: Option<String>) -> Source {
        let other = if self.endings.is_empty() {
            "winget"
        } else {
            "brew"
        };
        let is_for_here = |words: &Vec<String>| words.first().is_some_and(|own| own != other);
        let mut commands: Vec<_> = commands.into_iter().filter(is_for_here).collect();
        let there = commands
            .iter()
            .position(|words| self.find(&words[0]).is_some());
        let place = there.or_else(|| (page.is_none() && !commands.is_empty()).then_some(0));
        Source {
            install: place.map(|place| commands.swap_remove(place)),
            page,
            place: None,
        }
    }

    /// How one gets one of the programs `names`; nothing for those that the editor
    /// knows no more of.
    pub(crate) fn source_of(&self, names: &[String]) -> Source {
        let is_it = |known: &&Known| names.iter().any(|name| known.0.contains(&name.as_str()));
        let known = KNOWN.iter().find(is_it);
        known.map_or_else(Source::default, |(_, commands, page)| {
            let commands = commands.iter().map(|line| command::words(line)).collect();
            self.source(commands, Some((*page).to_owned()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::KNOWN;
    use crate::lang::BUILT_IN;
    use crate::programs::tests::{of_windows, with_programs};
    use crate::programs::{Environment, command};

    fn words(line: &str) -> Vec<String> {
        command::words(line)
    }

    #[test]
    fn a_command_counts_whose_program_is_there_and_otherwise_the_page() {
        let place = with_programs("sources", &["winget.EXE", "pipx.EXE", "brew"]);
        let windows = of_windows(std::slice::from_ref(&place.0));
        let macos = Environment {
            path: vec![place.0.clone()],
            ..Environment::default()
        };
        let install = |environment: &Environment, lines: &[&str], page: Option<&str>| {
            let commands = lines.iter().map(|line| words(line)).collect();
            let source = environment.source(commands, page.map(str::to_owned));
            assert_eq!(source.page.as_deref(), page);
            source.install.map(|words| words.join(" "))
        };
        let all = ["npm i x", "brew install x", "winget install x"];
        let page = Some("https://example.com");
        assert_eq!(
            install(&windows, &all, page).as_deref(),
            Some("winget install x")
        );
        assert_eq!(
            install(&macos, &all, page).as_deref(),
            Some("brew install x")
        );
        // Without its program a command is worth less than a page, and more than
        // nothing, unless it belongs to the other system.
        assert_eq!(install(&windows, &all[..2], page), None);
        assert_eq!(
            install(&windows, &all[..2], None).as_deref(),
            Some("npm i x")
        );
        assert_eq!(install(&windows, &all[1..2], None), None);
        assert_eq!(install(&macos, &all[2..], None), None);
        assert_eq!(install(&macos, &[], page), None);
    }

    #[test]
    fn whatever_runs_a_language_can_be_had() {
        let nowhere = Environment::default();
        for language in BUILT_IN {
            for line in language.definition().run.steps {
                let program = words(line).remove(0);
                let name = program.trim_matches(['{', '}']);
                // What was built is no program to install, and the shell of a
                // script is that of the system or that of Git.
                if matches!(name, "built" | "shell") {
                    continue;
                }
                let names = nowhere.names_of(name);
                let source = nowhere.source_of(&names);
                assert!(source.page.is_some(), "{language:?}: {names:?}");
            }
        }
        // On Windows it has another name.
        let windows = Environment {
            endings: vec![".EXE".to_owned()],
            ..Environment::default()
        };
        assert!(windows.source_of(&windows.names_of("bash")).page.is_some());
        assert_eq!(
            nowhere.source_of(&["mine".to_owned()]),
            super::Source::default()
        );
    }

    #[test]
    fn every_source_is_written_as_one_would_type_it() {
        for (names, commands, page) in &KNOWN {
            assert!(
                !names.is_empty() && page.starts_with("https://"),
                "{names:?}"
            );
            for line in *commands {
                let program = &words(line)[0];
                let is_known = ["winget", "brew", "npm", "xcode-select"];
                assert!(is_known.contains(&program.as_str()), "{line}");
            }
        }
        let mut all: Vec<&str> = KNOWN
            .iter()
            .flat_map(|(names, ..)| *names)
            .copied()
            .collect();
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), count);
    }
}
