//! What the projects around a file build and run: those of Cargo, Go, .NET, Swift,
//! Gradle, Maven, npm and make. Their files are looked at as far as the names of the
//! programs stand in them; nothing of a project runs for that.

mod jvm;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::start::{Start, Words, name_of, plain, read_small};
use crate::json::Json;
use crate::near;
use crate::programs::command::ARGUMENTS;
use crate::toml::{self, Table, Value};

/// The most programs of a project that are listed, and the most entries of a
/// folder that are looked at.
const MOST: usize = 12;
const ENTRIES: usize = 500;

/// What a kind of project starts from its folder, that which the file in front
/// belongs to first.
type Found = fn(&Path, &Around<'_>) -> Vec<Start>;

/// The kinds of projects: the languages of the files that belong to one, and
/// what it starts.
const KINDS: [(&[&str], Found); 8] = [
    (&["rust"], of_cargo),
    (&["go"], of_go),
    (&["csharp"], of_dotnet),
    (&["swift"], of_swift),
    (&["java", "kotlin", "groovy"], jvm::of_gradle),
    (&["java", "kotlin"], jvm::of_maven),
    (&[], of_npm),
    (&["makefile"], of_make),
];

/// How a project of `language` starts, as somebody would type it.
pub(crate) fn told(language: &str) -> &'static [&'static str] {
    match language {
        "rust" => &["cargo run"],
        "go" => &["go run ."],
        "csharp" => &["dotnet run"],
        "swift" => &["swift run"],
        "java" | "kotlin" => &["gradlew run", "mvnw exec:java"],
        "groovy" => &["gradlew run"],
        "javascript" | "typescript" => &["npm run \u{2026}"],
        "c" | "cpp" => &["make"],
        _ => &[],
    }
}

/// What is known of the window.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Around<'a> {
    /// The file in front.
    pub(crate) front: Option<&'a Path>,
    /// The folder of the window; the folder of the file without one.
    pub(crate) root: &'a Path,
}

impl Around<'_> {
    /// The folders from that of the file in front up to that of the window,
    /// or this one alone for a file from elsewhere.
    fn folders(&self) -> impl Iterator<Item = &Path> {
        let own = self.front.and_then(Path::parent);
        let own = own.filter(|folder| folder.starts_with(self.root));
        let from = own.unwrap_or(self.root);
        { from.ancestors() }.take_while(|folder| folder.starts_with(self.root))
    }
}

/// What the projects around the file in front start, which is in `language`.
/// The first list has what the file belongs to, the nearest project first, and
/// the second one everything else.
pub(crate) fn around(around: &Around<'_>, language: &str) -> (Vec<Start>, Vec<Start>) {
    let (mut own, mut others) = (Vec::<Start>::new(), Vec::new());
    for folder in around.folders() {
        for (languages, found) in &KINDS {
            let is_own = languages.contains(&language);
            for mut start in found(folder, around) {
                let list = if is_own { &own } else { &others };
                if list.iter().any(|known| known.is_like(&start)) {
                    continue;
                }
                // It is chosen by its name, which the same script of another
                // package has as well.
                let mut known = own.iter().chain(&others);
                if known.any(|known| known.name == start.name) {
                    let place = folder.strip_prefix(around.root).ok();
                    let place = place.filter(|place| !place.as_os_str().is_empty());
                    let place = place.or_else(|| around.root.file_name().map(Path::new));
                    let place = place.unwrap_or(folder).to_string_lossy();
                    start.name = format!("{} ({})", start.name, place.replace('\\', "/"));
                }
                if is_own {
                    own.push(start);
                } else {
                    others.push(start);
                }
            }
        }
    }
    own.truncate(MOST);
    others.truncate(MOST);
    (own, others)
}

/// The text of the file at `path`, if it is there and not beyond measure.
fn text_of(path: &Path) -> Option<String> {
    read_small(path).text()
}

/// The entries of `folder` in the order of their names.
fn entries(folder: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = near::entries(folder).take(ENTRIES).collect();
    paths.sort_unstable();
    paths
}

/// The file `named` in `folder`, if there is one.
fn file_in(folder: &Path, named: &str) -> Option<PathBuf> {
    near::reached(folder, named).filter(|path| path.is_file())
}

/// The entries of the folder `named` in `folder`, in the order of their names.
fn entries_in(folder: &Path, named: &str) -> Vec<PathBuf> {
    let own = near::reached(folder, named);
    own.map_or_default(|own| entries(&own))
}

/// The starts in the order of their ranks, of which there are four, zero the
/// first. Those of one rank keep their order.
fn by_rank(starts: Vec<(usize, Start)>) -> Vec<Start> {
    let mut ranks: [Vec<Start>; 4] = Default::default();
    for (rank, start) in starts {
        ranks[rank.min(3)].push(start);
    }
    ranks.into_iter().flatten().collect()
}

/// The edition of Rust that a file in `folder` is written in, by the package of
/// Cargo that it belongs to; without a package the newest one.
pub(crate) fn edition(folder: &Path) -> String {
    const NEWEST: &str = "2024";
    let mut above = folder.ancestors();
    // From the package on the folders above it can have what it takes over.
    let package = above.find_map(|folder| {
        let table = manifest(folder)?;
        toml::get(&table, "package")?.as_table().cloned()
    });
    let Some(package) = package else {
        return NEWEST.to_owned();
    };
    let of = |package: &Table| Some(toml::get(package, "edition")?.as_str()?.to_owned());
    let is_shared = |value: &Value| value.as_table().is_some();
    if !toml::get(&package, "edition").is_some_and(is_shared) {
        // Cargo takes the first one where none is named.
        return of(&package).unwrap_or_else(|| "2015".to_owned());
    }
    let shared = folder.ancestors().find_map(|folder| {
        let table = manifest(folder)?;
        let workspace = toml::get(&table, "workspace")?.as_table()?;
        of(toml::get(workspace, "package")?.as_table()?)
    });
    shared.unwrap_or_else(|| NEWEST.to_owned())
}

/// The description of a package of Cargo in `folder`. The strings over several
/// lines, which the editor's part of TOML does not know, are only prose there.
fn manifest(folder: &Path) -> Option<Table> {
    let mut text = text_of(&folder.join("Cargo.toml"))?;
    for quotes in ["\"\"\"", "'''"] {
        let parts: Vec<&str> = text.split(quotes).collect();
        let kept = parts.iter().step_by(2).copied();
        text = kept.collect::<Vec<_>>().join("\"\"");
    }
    toml::parse(&text).ok()
}

fn text_at<'a>(table: &'a Table, path: &[&str]) -> Option<&'a str> {
    let (last, before) = path.split_last()?;
    let mut table = table;
    for name in before {
        table = toml::get(table, name)?.as_table()?;
    }
    toml::get(table, last)?.as_str()
}

/// The programs of the package of Cargo with this description in `folder`:
/// each with its name, its source and whether it is an example.
fn targets(folder: &Path, manifest: &Table) -> Vec<(String, PathBuf, bool)> {
    let mut targets: Vec<(String, PathBuf, bool)> = Vec::new();
    let Some(package) = text_at(manifest, &["package", "name"]) else {
        return targets;
    };
    let tables = toml::get(manifest, "bin").and_then(Value::as_array);
    for table in tables.into_iter().flatten().filter_map(Value::as_table) {
        let Some(name) = text_at(table, &["name"]) else {
            continue;
        };
        let usual = [
            format!("src/bin/{name}.rs"),
            format!("src/bin/{name}/main.rs"),
            "src/main.rs".to_owned(),
        ];
        let usual = usual.iter().find_map(|named| file_in(folder, named));
        let source = text_at(table, &["path"]);
        let source = source.and_then(|path| near::led_to(folder, path));
        targets.push((name.to_owned(), source.or(usual).unwrap_or_default(), false));
    }
    if let Some(main) = file_in(folder, "src/main.rs") {
        targets.push((package.to_owned(), main, false));
    }
    for (place, is_example) in [("src/bin", false), ("examples", true)] {
        for path in entries_in(folder, place) {
            let is_source = path.extension().is_some_and(|own| own == "rs");
            let main = path.join("main.rs");
            let source = if is_source { path.clone() } else { main };
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            if near::is_file(&source) {
                targets.push((name.into_owned(), source, is_example));
            }
        }
    }
    // One that is described by hand counts and not what its place says.
    let mut kept: Vec<(String, PathBuf, bool)> = Vec::new();
    for target in targets {
        let is_same = |known: &&(String, PathBuf, bool)| {
            (known.0 == target.0 && known.2 == target.2) || same_file(&known.1, &target.1)
        };
        if !kept.iter().any(|known| is_same(&known)) {
            kept.push(target);
        }
    }
    kept
}

/// Whether both are the same file as far as their names tell.
fn same_file(one: &Path, other: &Path) -> bool {
    one.components().eq(other.components())
}

/// The folders of the members of a workspace of Cargo in `folder`, up to a
/// number that no workspace has.
fn members(folder: &Path, manifest: &Table) -> Vec<PathBuf> {
    /// How many folders are listed for the members with a star.
    const LISTED: usize = 50;
    let workspace = toml::get(manifest, "workspace").and_then(Value::as_table);
    let listed = workspace.and_then(|table| toml::get(table, "members")?.as_array());
    let names = listed.into_iter().flatten().filter_map(Value::as_str);
    let mut members = Vec::new();
    let mut seen = HashSet::new();
    let mut stars = 0;
    for member in names.take(ENTRIES) {
        // One that is named twice is one member, and nobody reads it again and again.
        let new: Vec<PathBuf> = match member.split_once('*') {
            Some(_) if stars == LISTED => Vec::new(),
            Some((before, _)) => {
                stars += 1;
                let folders = entries_in(folder, before).into_iter();
                let is_package = |path: &PathBuf| near::is_file(&path.join("Cargo.toml"));
                folders.filter(is_package).collect()
            }
            None => near::reached(folder, member).into_iter().collect(),
        };
        let new = new.into_iter().map(|path| path.components().collect());
        members.extend(new.filter(|path: &PathBuf| seen.insert(path.clone())));
        if members.len() >= ENTRIES {
            break;
        }
    }
    members.truncate(ENTRIES);
    members
}

/// Cargo: the programs of a package, and of all packages of a workspace. They
/// begin in the folder of the workspace, as with `cargo run` there.
fn of_cargo(folder: &Path, around: &Around<'_>) -> Vec<Start> {
    let Some(manifest) = manifest(folder) else {
        return Vec::new();
    };
    let mut packages = members(folder, &manifest);
    let is_workspace = !packages.is_empty();
    // The package in the folder itself is one of them.
    packages.insert(0, folder.to_path_buf());
    // One of a workspace shows with it.
    let is_member = |above: &&Path| {
        *above != folder
            && self::manifest(above).is_some_and(|manifest| {
                let members = members(above, &manifest);
                members.iter().any(|member| same_file(member, folder))
            })
    };
    if { around.folders() }.any(|above| folder.starts_with(above) && is_member(&above)) {
        return Vec::new();
    }
    let mut starts = Vec::new();
    for package in &packages {
        let Some(manifest) = self::manifest(package) else {
            continue;
        };
        let name = text_at(&manifest, &["package", "name"]).unwrap_or_default();
        let first = text_at(&manifest, &["package", "default-run"]);
        let is_near = around.front.is_some_and(|front| front.starts_with(package));
        for (target, source, is_example) in targets(package, &manifest) {
            let is_front = around.front.is_some_and(|front| same_file(front, &source));
            // The examples are many and seldom meant.
            if is_example && !is_front {
                continue;
            }
            let kind = if is_example { "--example" } else { "--bin" };
            let with = |command: &str| {
                let mut words = plain(&["cargo", command]);
                if is_workspace {
                    words.extend(plain(&["-p", name]));
                }
                words.extend(plain(&[kind, &target]));
                words
            };
            let mut run = with("run");
            run.extend(plain(&["--", ARGUMENTS]));
            let build = with("build");
            let mut find = build.clone();
            find.push("--message-format=json".to_owned());
            let is_first = first.is_none_or(|first| first == target);
            let is_whole = package.as_path() != folder || !is_workspace;
            let rank = if is_front {
                0
            } else if is_near && is_whole && is_first {
                1
            } else if is_first {
                2
            } else {
                3
            };
            starts.push((
                rank,
                Start {
                    name: target,
                    folder: folder.to_path_buf(),
                    file: None,
                    language: "rust".to_owned(),
                    run: vec![run],
                    build: vec![build],
                    find: Some(find),
                    program: Some("{found}".to_owned()),
                    ..Start::default()
                },
            ));
        }
    }
    by_rank(starts)
}

/// Whether the files of Go in `folder` make a program.
fn is_go_program(folder: &Path) -> bool {
    let is_source = |path: &PathBuf| {
        let name = name_of(path);
        name.ends_with(".go") && !name.ends_with("_test.go")
    };
    let is_main = |path: PathBuf| {
        let text = text_of(&path).unwrap_or_default();
        text.lines().any(|line| line.trim_end() == "package main")
    };
    entries(folder).into_iter().filter(is_source).any(is_main)
}

/// Go: the program of the folder of the file in front, that of the module, and
/// those below `cmd`.
fn of_go(folder: &Path, around: &Around<'_>) -> Vec<Start> {
    if !near::is_file(&folder.join("go.mod")) {
        return Vec::new();
    }
    let front = around.front.and_then(Path::parent);
    let front = front.filter(|front| front.starts_with(folder));
    let commands = entries(&folder.join("cmd"));
    let all = front.map(Path::to_path_buf).into_iter();
    let all = all.chain([folder.to_path_buf()]).chain(commands);
    let mut starts: Vec<Start> = Vec::new();
    for package in all.filter(|package| is_go_program(package)) {
        let start = Start {
            name: name_of(&package),
            folder: package,
            language: "go".to_owned(),
            run: vec![plain(&["go", "run", ".", ARGUMENTS])],
            // The debugger of Go builds it itself.
            program: Some("{folder}".to_owned()),
            ..Start::default()
        };
        if !starts.iter().any(|known| known.is_like(&start)) {
            starts.push(start);
        }
    }
    starts
}

/// .NET: the project in the folder, and at the root of the window those one
/// folder deeper. For those the root has to be that of a solution, or the file
/// in front one of C#: nobody looks into every folder of a home for nothing,
/// and macOS would ask the user about some of them.
fn of_dotnet(folder: &Path, around: &Around<'_>) -> Vec<Start> {
    let has = |path: &Path, ending: &str| path.extension().is_some_and(|own| own == ending);
    let is_project = |path: &PathBuf| has(path, "csproj");
    let all = entries(folder);
    let is_solution = all.iter().any(|path| has(path, "sln") || has(path, "slnx"));
    let is_front = around.front.is_some_and(|front| has(front, "cs"));
    let folders = all.iter().filter(|path| path.is_dir());
    let folders: Vec<PathBuf> = if folder == around.root && (is_solution || is_front) {
        folders.cloned().collect()
    } else {
        Vec::new()
    };
    let mut projects: Vec<PathBuf> = all.into_iter().filter(is_project).collect();
    if !folders.is_empty() {
        let folders = folders.into_iter();
        let deeper = folders
            .flat_map(|folder| entries(&folder))
            .filter(is_project);
        projects.extend(deeper.take(MOST));
    }
    let runs = |project: &PathBuf| {
        let text = text_of(project).unwrap_or_default();
        [
            "<OutputType>Exe",
            "<OutputType>WinExe",
            "Microsoft.NET.Sdk.Web",
            "Sdk.Worker",
        ]
        .iter()
        .any(|sign| text.contains(sign))
    };
    let start = |project: PathBuf| {
        let file = name_of(&project);
        let folder = project.parent().unwrap_or(folder).to_path_buf();
        let is_front = around.front.is_some_and(|front| front.starts_with(&folder));
        let start = Start {
            name: file.trim_end_matches(".csproj").to_owned(),
            folder,
            language: "csharp".to_owned(),
            run: vec![plain(&[
                "dotnet",
                "run",
                "--project",
                &file,
                "--",
                ARGUMENTS,
            ])],
            build: vec![plain(&["dotnet", "build", &file])],
            find: Some(plain(&[
                "dotnet",
                "msbuild",
                &file,
                "-getProperty:TargetPath",
            ])),
            program: Some("{found}".to_owned()),
            ..Start::default()
        };
        (usize::from(!is_front), start)
    };
    by_rank(projects.into_iter().filter(runs).map(start).collect())
}

/// Swift: the programs that the description of a package names, or those that
/// have a source for the start.
fn of_swift(folder: &Path, around: &Around<'_>) -> Vec<Start> {
    let Some(text) = text_of(&folder.join("Package.swift")) else {
        return Vec::new();
    };
    let sources = folder.join("Sources");
    let mut names: Vec<String> = Vec::new();
    for part in text.split(".executableTarget(").skip(1) {
        // `name: "tides"` comes first, whatever stands between.
        let name = part
            .split_once("name:")
            .and_then(|(_, rest)| rest.split('"').nth(1));
        names.extend(name.map(str::to_owned));
    }
    let with_main = entries(&sources).into_iter();
    let with_main = with_main.filter(|path| near::is_file(&path.join("main.swift")));
    names.extend(with_main.map(|path| name_of(&path)));
    let mut starts: Vec<(usize, Start)> = Vec::new();
    for name in names {
        if starts.iter().any(|(_, known)| known.name == name) {
            continue;
        }
        let own = sources.join(&name);
        let is_front = around.front.is_some_and(|front| front.starts_with(&own));
        let start = Start {
            folder: folder.to_path_buf(),
            language: "swift".to_owned(),
            run: vec![plain(&["swift", "run", &name, ARGUMENTS])],
            build: vec![plain(&["swift", "build", "--product", &name])],
            find: Some(plain(&["swift", "build", "--show-bin-path"])),
            program: Some(format!("{{found}}/{name}")),
            name,
            ..Start::default()
        };
        starts.push((usize::from(!is_front), start));
    }
    by_rank(starts)
}

/// npm and its kin: the scripts of the package, those that begin its work
/// first. They can only run.
fn of_npm(folder: &Path, _: &Around<'_>) -> Vec<Start> {
    let text = text_of(&folder.join("package.json"));
    let Some(package) = text.as_deref().and_then(Json::read) else {
        return Vec::new();
    };
    let locks = [
        ("pnpm-lock.yaml", "pnpm"),
        ("yarn.lock", "yarn"),
        ("bun.lock", "bun"),
        ("bun.lockb", "bun"),
    ];
    let has = |(lock, _): &&(&str, &str)| near::is_file(&folder.join(lock));
    let tool = locks.iter().find(has).map_or("npm", |(_, tool)| tool);
    let scripts = package.get("scripts").fields();
    // What runs before and after another one is no start of its own.
    let is_own = |name: &str| {
        let of = |before: &str| {
            let other = name.strip_prefix(before);
            other.is_some_and(|other| scripts.iter().any(|(known, _)| known == other))
        };
        !of("pre") && !of("post")
    };
    let usual = ["dev", "start", "serve"];
    let start = |name: &str| {
        let words: Words = plain(&[tool, "run", name]);
        let rank = usual.iter().position(|known| *known == name);
        let start = Start {
            name: words.join(" "),
            folder: folder.to_path_buf(),
            language: "javascript".to_owned(),
            run: vec![words],
            ..Start::default()
        };
        (rank.unwrap_or(usual.len()), start)
    };
    let names = scripts.iter().map(|(name, _)| name.as_str());
    let mut starts = by_rank(names.filter(|name| is_own(name)).map(start).collect());
    starts.truncate(MOST);
    starts
}

/// make: its rule `run` or, without one, all that it does by itself.
fn of_make(folder: &Path, _: &Around<'_>) -> Vec<Start> {
    let names = ["GNUmakefile", "makefile", "Makefile"];
    let Some(text) = names.iter().find_map(|name| text_of(&folder.join(name))) else {
        return Vec::new();
    };
    let has_run = text.lines().any(|line| {
        let rest = line.strip_prefix("run").unwrap_or_default().trim_start();
        rest.starts_with(':') && !rest.starts_with(":=")
    });
    let words = plain(if has_run { &["make", "run"] } else { &["make"] });
    vec![Start {
        name: words.join(" "),
        folder: folder.to_path_buf(),
        language: "makefile".to_owned(),
        run: vec![words],
        ..Start::default()
    }]
}

#[cfg(test)]
mod tests;
