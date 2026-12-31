//! The projects of Gradle and Maven, which most programs for the virtual machine of
//! Java are. Each starts by the wrapper that lies in the project, which brings its
//! own version of the tool, or else by the one of the computer.

use std::path::{Component, Path, PathBuf};

use super::{Around, ENTRIES, by_rank, text_of};
use crate::debug::start::{Start, name_of, plain};
use crate::near;
use crate::programs::command::ARGUMENTS;

/// The endings of the files of Gradle: in Groovy and in Kotlin.
const GRADLE: [&str; 2] = ["gradle", "gradle.kts"];
/// What stands in the files of a project whose plugins start a server of Spring
/// Boot, and in those of one that starts a program.
const SPRING: [&str; 4] = [
    "org.springframework.boot",
    "plugins.spring.boot",
    "plugins.springBoot",
    "plugins.springboot",
];
const PROGRAM: [&str; 4] = [
    "\"application\"",
    "'application'",
    "io.ktor.plugin",
    "io.micronaut.application",
];

/// The file of Gradle in `folder` that is called `stem`.
fn file_of_gradle(folder: &Path, stem: &str) -> Option<PathBuf> {
    let mut files = GRADLE
        .iter()
        .map(|end| folder.join(format!("{stem}.{end}")));
    files.find(|path| near::is_file(path))
}

/// Whether the wrapper called `name` lies in `folder`, for either system.
fn has_wrapper(folder: &Path, name: &str) -> bool {
    let mut endings = ["", ".bat", ".cmd"].iter();
    endings.any(|ending| near::is_file(&folder.join(format!("{name}{ending}"))))
}

/// The task that starts what the build file with `text` describes.
fn task_of(text: &str) -> Option<&'static str> {
    let is_comment = |line: &&str| line.starts_with("//") || line.starts_with('*');
    let lines = || text.lines().map(str::trim).filter(|line| !is_comment(line));
    let has = |signs: &[&str]| lines().any(|line| signs.iter().any(|sign| line.contains(sign)));
    if has(&SPRING) {
        return Some("bootRun");
    }
    // In Kotlin the plugin stands there by its name alone.
    let is_named = lines().any(|line| line == "application" || line == "`application`");
    (is_named || has(&PROGRAM)).then_some("run")
}

/// The projects that the file of settings with `text` includes, as Gradle names
/// them.
fn included(text: &str) -> Vec<String> {
    const WORD: &str = "include";
    let mut names = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(WORD) {
        rest = rest[at + WORD.len()..].trim_start_matches([' ', '\t']);
        let end = if rest.starts_with('(') {
            rest.find(')').unwrap_or(rest.len())
        } else if rest.starts_with(['"', '\'']) {
            // A list goes on as long as its lines end with a comma.
            let mut end = 0;
            for line in rest.split_inclusive('\n') {
                end += line.len();
                if !line.trim_end().ends_with(',') {
                    break;
                }
            }
            end
        } else {
            continue;
        };
        // The next one begins behind it, so that no part is read twice.
        let (list, after) = rest.split_at(end);
        let parts = list.split(['"', '\'']).skip(1).step_by(2);
        let parts = parts.take(ENTRIES - names.len());
        names.extend(parts.map(|name| name.trim_start_matches(':').to_owned()));
        rest = after;
    }
    names
}

/// Gradle: the project in the folder and those that it includes, as far as a plugin
/// starts them. All of them begin in the folder of the whole build, where the
/// wrapper lies.
pub(super) fn of_gradle(folder: &Path, around: &Around<'_>) -> Vec<Start> {
    let settings = file_of_gradle(folder, "settings");
    if settings.is_none() && file_of_gradle(folder, "build").is_none() {
        return Vec::new();
    }
    let mut above = folder.ancestors();
    let base = above.find(|above| file_of_gradle(above, "settings").is_some());
    let base = base.unwrap_or(folder);
    let mut projects = vec![folder.to_path_buf()];
    let names = settings.as_deref().and_then(text_of);
    let names = names.as_deref().map_or_default(included);
    // Each part of a name is a folder in the one before.
    projects.extend({ names.iter() }.filter_map(|name| {
        let path = near::reached(folder, &name.replace(':', "/"))?;
        Some(path.components().collect())
    }));
    let program = if has_wrapper(base, "gradlew") {
        "./gradlew"
    } else {
        "gradle"
    };
    let start = |project: PathBuf| {
        let text = text_of(&file_of_gradle(&project, "build")?)?;
        let task = task_of(&text)?;
        let inside = project.strip_prefix(base).unwrap_or(Path::new(""));
        let parts = inside.components().map(Component::as_os_str);
        let path: String = { parts }
            .map(|part| format!("{}:", part.to_string_lossy()))
            .collect();
        let task = if path.is_empty() {
            task.to_owned()
        } else {
            format!(":{path}{task}")
        };
        let is_front = around
            .front
            .is_some_and(|front| front.starts_with(&project));
        let rank = usize::from(!is_front);
        let start = Start {
            name: format!("{} {task}", program.trim_start_matches("./")),
            folder: base.to_path_buf(),
            language: "java".to_owned(),
            run: vec![plain(&[program, &task, &format!("--args={ARGUMENTS}")])],
            ..Start::default()
        };
        Some((rank, start))
    };
    by_rank(projects.into_iter().filter_map(start).collect())
}

/// The class of the program in the file at `path` as the virtual machine names it,
/// if it begins one.
fn main_class(path: &Path) -> Option<String> {
    let is_kotlin = path.extension()? == "kt";
    let text = text_of(path)?;
    let begins = |line: &str| {
        if is_kotlin {
            line.starts_with("fun main(") || line.starts_with("suspend fun main(")
        } else {
            line.contains("void main(") && !line.starts_with("//")
        }
    };
    if !text.lines().any(|line| begins(line.trim())) {
        return None;
    }
    let mut lines = text.lines().map(str::trim);
    let package = lines.find_map(|line| line.strip_prefix("package "));
    let package = package.map(|name| name.trim_end_matches(';').trim().to_owned());
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    let class = if is_kotlin {
        // The functions of a file are in a class with its name.
        let mut letters = stem.chars();
        let first = letters.next()?.to_uppercase();
        format!("{}{}Kt", first, letters.as_str())
    } else {
        stem
    };
    Some(match package {
        Some(package) => format!("{package}.{class}"),
        None => class,
    })
}

/// Maven: the server of Spring Boot, the program in front, and the one that the
/// project names. Maven itself starts none; a plugin that it knows does, once the
/// sources are compiled.
pub(super) fn of_maven(folder: &Path, around: &Around<'_>) -> Vec<Start> {
    const PROJECT: &str = "pom.xml";
    let Some(text) = text_of(&folder.join(PROJECT)) else {
        return Vec::new();
    };
    // The wrapper lies in the folder of the whole build.
    let mut above = folder.ancestors().take(4).enumerate();
    let wrapper = above.find(|(_, above)| has_wrapper(above, "mvnw"));
    let program = match wrapper {
        None => "mvn".to_owned(),
        Some((0, _)) => "./mvnw".to_owned(),
        Some((steps, _)) => format!("{}mvnw", "../".repeat(steps)),
    };
    let tool = if wrapper.is_some() { "mvnw" } else { "mvn" };
    let start = |name: String, words: &[&str]| {
        let mut run = plain(&[&program]);
        run.extend(plain(words));
        Start {
            name,
            folder: folder.to_path_buf(),
            language: "java".to_owned(),
            run: vec![run],
            ..Start::default()
        }
    };
    let mut starts = Vec::new();
    if text.contains("spring-boot-maven-plugin") {
        let arguments = format!("-Dspring-boot.run.arguments={ARGUMENTS}");
        let words = ["spring-boot:run", &arguments];
        starts.push(start(format!("{tool} spring-boot:run"), &words));
    }
    let arguments = format!("-Dexec.args={ARGUMENTS}");
    // A file belongs to the nearest project above it.
    let front = around.front.filter(|front| {
        let mut above = front.ancestors().skip(1);
        let own = above.find(|above| near::is_file(&above.join(PROJECT)));
        own == Some(folder)
    });
    let class = front.and_then(|front| Some((name_of(front), main_class(front)?)));
    if let Some((file, class)) = class {
        let class = format!("-Dexec.mainClass={class}");
        let words = ["compile", "exec:java", &class, &arguments];
        starts.push(start(format!("{file} ({tool})"), &words));
    }
    let names_one = text.contains("<exec.mainClass>")
        || text.contains("exec-maven-plugin") && text.contains("<mainClass>");
    if names_one {
        let words = ["compile", "exec:java", &arguments];
        starts.push(start(format!("{tool} exec:java"), &words));
    }
    starts
}

#[cfg(test)]
mod tests {
    use super::{ENTRIES, included};

    #[test]
    fn the_settings_of_gradle_name_only_so_many_projects() {
        let text = "include 'a', ':b:c',\n  'd'\ninclude(\"e\")\nincludeBuild 'f'\n";
        assert_eq!(included(text), ["a", "b:c", "d", "e"]);
        for text in [
            format!("include {}", "'a', ".repeat(2 * ENTRIES)),
            "include 'a'\n".repeat(2 * ENTRIES),
        ] {
            assert_eq!(included(&text).len(), ENTRIES);
        }
    }
}
