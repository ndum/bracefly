use super::{Around, around, members, targets};
use crate::debug::start::Start;
use crate::programs::command::shown;
use crate::testing::Place;
use std::path::Path;

/// What the projects around the file `front` of `place` start, as their names
/// and commands.
fn found(place: &Place, front: &str, language: &str) -> (Vec<String>, Vec<String>) {
    let (own, others) = starts(place, front, language);
    let line = |start: &Start| format!("{}: {}", start.name, shown(&start.run[0]));
    let lines = |starts: &[Start]| starts.iter().map(line).collect();
    (lines(&own), lines(&others))
}

fn starts(place: &Place, front: &str, language: &str) -> (Vec<Start>, Vec<Start>) {
    let front = place.0.join(front);
    let window = Around {
        front: Some(&front),
        root: &place.0,
    };
    around(&window, language)
}

fn folder_of(start: &Start, place: &Place) -> String {
    let inside = start.folder.strip_prefix(&place.0).expect("in the place");
    inside.to_string_lossy().replace('\\', "/")
}

#[test]
fn a_package_of_cargo_starts_the_program_of_the_file_in_front() {
    let place = Place::new("projects-cargo");
    place.write(
        "Cargo.toml",
        "[package]\nname = \"tides\"\ndescription = \"\"\"\nover [lines]\n\"\"\"\n\n[dependencies]\nregex = { version = \"1\" }\n",
    );
    for file in [
        "src/main.rs",
        "src/lib.rs",
        "src/bin/check.rs",
        "src/bin/far/main.rs",
    ] {
        place.write(file, "");
    }
    place.write("examples/one.rs", "");
    place.write("src/bin/readme.md", "");
    let (own, others) = found(&place, "src/lib.rs", "rust");
    assert_eq!(
        own,
        [
            "tides: cargo run --bin tides -- {arguments}",
            "check: cargo run --bin check -- {arguments}",
            "far: cargo run --bin far -- {arguments}",
        ]
    );
    assert!(others.is_empty());
    assert_eq!(
        found(&place, "src/bin/far/main.rs", "rust").0[0],
        "far: cargo run --bin far -- {arguments}"
    );
    // An example is one of them only while it is in front.
    let (own, _) = starts(&place, "examples/one.rs", "rust");
    assert_eq!(own[0].name, "one");
    assert_eq!(shown(&own[0].build[0]), "cargo build --example one");
    let find = own[0].find.as_deref().map(shown);
    assert_eq!(
        find.as_deref(),
        Some("cargo build --example one --message-format=json")
    );
    assert_eq!(own[0].program.as_deref(), Some("{found}"));
    // For a file of another language the project is one of the others.
    let (own, others) = found(&place, "README.md", "markdown");
    assert_eq!((own.len(), others.len()), (0, 3));
}

#[test]
fn a_program_of_cargo_that_is_described_counts_as_that() {
    let place = Place::new("projects-cargo-bin");
    place.write(
        "Cargo.toml",
        "[package]\nname = \"tides\"\ndefault-run = \"serve\"\n\n[[bin]]\nname = \"tide\"\npath = \"src/main.rs\"\n\n[[bin]]\nname = \"serve\"\n",
    );
    place.write("src/main.rs", "");
    place.write("src/bin/serve.rs", "");
    place.write("src/util.rs", "");
    let names = |front: &str| -> Vec<String> {
        let (own, _) = starts(&place, front, "rust");
        own.into_iter().map(|start| start.name).collect()
    };
    assert_eq!(names("src/util.rs"), ["serve", "tide"]);
    assert_eq!(names("src/main.rs"), ["tide", "serve"]);
}

#[test]
fn a_workspace_of_cargo_starts_the_programs_of_its_members() {
    let place = Place::new("projects-cargo-workspace");
    place.write(
        "Cargo.toml",
        "[workspace]\nmembers = [\"crates/*\", \"tool\"]\n",
    );
    for (folder, name) in [
        ("crates/app", "app"),
        ("crates/core", "core"),
        ("tool", "tool"),
    ] {
        place.write(
            &format!("{folder}/Cargo.toml"),
            format!("[package]\nname = \"{name}\"\n"),
        );
        place.write(&format!("{folder}/src/lib.rs"), "");
    }
    place.write("crates/app/src/main.rs", "");
    place.write("tool/src/main.rs", "");
    place.write("crates/notes.txt", "");
    // A library belongs to nothing that runs, so the first one counts.
    let (own, _) = starts(&place, "crates/core/src/lib.rs", "rust");
    let lines: Vec<String> = own.iter().map(|start| shown(&start.run[0])).collect();
    assert_eq!(
        lines,
        [
            "cargo run -p app --bin app -- {arguments}",
            "cargo run -p tool --bin tool -- {arguments}",
        ]
    );
    // All of them begin in the folder of the workspace.
    assert!(own.iter().all(|start| folder_of(start, &place).is_empty()));
    let (own, _) = starts(&place, "tool/src/lib.rs", "rust");
    let names: Vec<&str> = own.iter().map(|start| start.name.as_str()).collect();
    assert_eq!(names, ["tool", "app"]);
}

#[test]
fn a_list_has_an_end() {
    let place = Place::new("projects-cargo-many");
    place.write("Cargo.toml", "[package]\nname = \"tides\"\n");
    for number in 10..40 {
        place.write(&format!("src/bin/tide{number}.rs"), "");
    }
    let (own, others) = starts(&place, "src/bin/tide39.rs", "rust");
    assert_eq!((own.len(), others.len()), (super::MOST, 0));
    // The one in front is one of them.
    assert_eq!(own[0].name, "tide39");
}

/// A member that a file names again and again is one.
#[test]
fn a_member_that_is_named_many_times_starts_once() {
    let place = Place::new("projects-cargo-doubled");
    let doubled = "\"app\", \"./app\", \"app/\", \"ap*\", ".repeat(100);
    place.write(
        "Cargo.toml",
        format!("[workspace]\nmembers = [{doubled}\"other\"]\n"),
    );
    for name in ["app", "other"] {
        place.write(
            &format!("{name}/Cargo.toml"),
            format!("[package]\nname = \"{name}\"\n"),
        );
        place.write(&format!("{name}/src/main.rs"), "fn main() {}\n");
    }
    let (own, others) = starts(&place, "app/src/main.rs", "rust");
    assert_eq!((own.len(), others.len()), (2, 0));
}

#[test]
fn a_module_of_go_starts_the_package_in_front_and_its_commands() {
    let place = Place::new("projects-go");
    place.write("go.mod", "module tides\n");
    place.write("lib/lib.go", "package lib\n");
    place.write("cmd/serve/main.go", "// Serves.\npackage main\r\n");
    place.write("cmd/check/check.go", "package main\n");
    place.write("cmd/none/main_test.go", "package main\n");
    let (own, _) = starts(&place, "lib/lib.go", "go");
    let folders: Vec<String> = own.iter().map(|start| folder_of(start, &place)).collect();
    assert_eq!(folders, ["cmd/check", "cmd/serve"]);
    assert_eq!(shown(&own[0].run[0]), "go run . {arguments}");
    assert_eq!(own[0].program.as_deref(), Some("{folder}"));
    assert!(own[0].build.is_empty());
    let (own, _) = starts(&place, "cmd/serve/main.go", "go");
    assert_eq!(own[0].name, "serve");
    assert_eq!(own.len(), 2);
}

#[test]
fn a_project_of_dotnet_starts_when_it_makes_a_program() {
    let place = Place::new("projects-dotnet");
    let program = "<Project Sdk=\"Microsoft.NET.Sdk\">\n<OutputType>Exe</OutputType>\n</Project>";
    place.write("App/App.csproj", program);
    place.write(
        "Web/Web.csproj",
        "<Project Sdk=\"Microsoft.NET.Sdk.Web\"></Project>",
    );
    place.write(
        "Lib/Lib.csproj",
        "<Project Sdk=\"Microsoft.NET.Sdk\"></Project>",
    );
    let (own, _) = starts(&place, "Lib/Tide.cs", "csharp");
    let names: Vec<&str> = own.iter().map(|start| start.name.as_str()).collect();
    assert_eq!(names, ["App", "Web"]);
    let (own, _) = starts(&place, "Web/Pages/Tide.cs", "csharp");
    assert_eq!(folder_of(&own[0], &place), "Web");
    assert_eq!(
        shown(&own[0].run[0]),
        "dotnet run --project Web.csproj -- {arguments}"
    );
    let find = own[0].find.as_deref().map(shown);
    assert_eq!(
        find.as_deref(),
        Some("dotnet msbuild Web.csproj -getProperty:TargetPath")
    );
    assert_eq!(own.len(), 2);
    // Nobody looks into every folder of a window that has nothing to do with
    // it, which can be the home of the user.
    let (own, others) = starts(&place, "notes.txt", "plain-text");
    assert!(own.is_empty() && others.is_empty());
    place.write("Tides.slnx", "");
    let (_, others) = starts(&place, "notes.txt", "plain-text");
    assert_eq!(others.len(), 2);
    // Only from the folder of the window on somebody looks deeper.
    place.write("App/Tools/Tool.csproj", program);
    let (own, _) = starts(&place, "App/Tide.cs", "csharp");
    let names: Vec<&str> = own.iter().map(|start| start.name.as_str()).collect();
    assert_eq!(names, ["App", "Web"]);
}

#[test]
fn a_package_of_swift_starts_its_programs() {
    let place = Place::new("projects-swift");
    place.write(
        "Package.swift",
        "let package = Package(name: \"Tides\", targets: [\n  .target(name: \"Core\"),\n  .executableTarget(\n    name: \"tides\", dependencies: [\"Core\"]),\n])\n",
    );
    place.write("Sources/check/main.swift", "");
    place.write("Sources/Core/Core.swift", "");
    let (own, _) = starts(&place, "Sources/check/main.swift", "swift");
    let lines: Vec<String> = own.iter().map(|start| shown(&start.run[0])).collect();
    assert_eq!(
        lines,
        ["swift run check {arguments}", "swift run tides {arguments}"]
    );
    assert_eq!(own[1].program.as_deref(), Some("{found}/tides"));
}

#[test]
fn the_scripts_of_a_package_run_with_its_own_tool() {
    let place = Place::new("projects-npm");
    place.write(
        "package.json",
        r#"{"name":"x","scripts":{"build":"vite build","prebuild":"x","start":"node .","predict":"y","dev":"vite"}}"#,
    );
    let (own, others) = found(&place, "src/a.tsx", "tsx");
    assert!(own.is_empty());
    assert_eq!(
        others,
        [
            "npm run dev: npm run dev",
            "npm run start: npm run start",
            "npm run build: npm run build",
            "npm run predict: npm run predict",
        ]
    );
    place.write("pnpm-lock.yaml", "");
    assert_eq!(
        found(&place, "a.ts", "typescript").1[0],
        "pnpm run dev: pnpm run dev"
    );
    let (_, others) = starts(&place, "a.ts", "typescript");
    assert_eq!(others[0].program, None);
    place.write("package.json", "{ broken");
    assert!(found(&place, "a.ts", "typescript").1.is_empty());
}

/// The list is chosen from by the names in it.
#[test]
fn starts_of_two_folders_with_one_name_can_be_told_apart() {
    let place = Place::new("projects-names");
    let package = r#"{"scripts":{"dev":"x"}}"#;
    for name in [
        "package.json",
        "sites/package.json",
        "sites/web/package.json",
    ] {
        place.write(name, package);
    }
    place.write("sites/web/Makefile", "run:\n");
    let names = |front: &str| -> Vec<String> {
        let (_, others) = starts(&place, front, "typescript");
        others.into_iter().map(|start| start.name).collect()
    };
    let root = place.0.file_name().expect("a name").to_string_lossy();
    let of_root = format!("npm run dev ({root})");
    assert_eq!(
        names("sites/web/a.ts"),
        ["npm run dev", "make run", "npm run dev (sites)", &of_root]
    );
    assert_eq!(names("a.ts"), ["npm run dev"]);
}

#[test]
fn make_runs_its_rule_for_that() {
    let place = Place::new("projects-make");
    place.write("Makefile", "run := 1\nall:\n\tcc a.c\n");
    assert_eq!(found(&place, "a.c", "c").1, ["make: make"]);
    place.write("Makefile", "all:\n\tcc a.c\nrun : all\n\t./a\n");
    assert_eq!(
        found(&place, "Makefile", "makefile").0,
        ["make run: make run"]
    );
}

#[test]
fn only_the_folders_of_the_window_count() {
    let place = Place::new("projects-root");
    place.write("Makefile", "all:\n");
    place.write("window/src/a.c", "");
    place.write("window/src/Makefile", "all:\n");
    place.write("window/Makefile", "run:\n");
    let root = place.0.join("window");
    let look = |front: Option<&Path>| {
        let window = Around { front, root: &root };
        let (own, _) = around(&window, "makefile");
        let folder = |start: &Start| folder_of(start, &place);
        own.iter().map(folder).collect::<Vec<_>>()
    };
    let front = root.join("src").join("a.c");
    assert_eq!(look(Some(&front)), ["window/src", "window"]);
    assert_eq!(look(None), ["window"]);
    // A file from elsewhere has no projects here but that of the window.
    assert_eq!(look(Some(&place.0.join("a.c"))), ["window"]);
}

#[test]
fn a_build_of_gradle_starts_what_its_plugins_start() {
    let place = Place::new("projects-gradle");
    let main = "src/main/java/App.java";
    place.write(main, "");
    place.write("build.gradle", "plugins {\n    id 'java'\n}\n");
    // Without a plugin that starts something there is nothing to start.
    assert_eq!(found(&place, main, "java"), (vec![], vec![]));
    for (text, task) in [
        ("plugins {\n    id 'application'\n}\n", "run"),
        ("apply plugin: \"application\"\n", "run"),
        (
            "plugins { id 'org.springframework.boot' version '4.0.0' }",
            "bootRun",
        ),
        ("plugins { alias(libs.plugins.spring.boot) }", "bootRun"),
        // Spring Boot brings what the other one starts as well.
        (
            "plugins {\n id 'application'\n id 'org.springframework.boot'\n}",
            "bootRun",
        ),
    ] {
        place.write("build.gradle", text);
        let line = format!("gradle {task}: gradle {task} --args={{arguments}}");
        assert_eq!(found(&place, main, "java").0, [line], "{text}");
    }
    place.write("build.gradle", "plugins {\n    // id 'application'\n}\n");
    assert!(found(&place, main, "java").0.is_empty());
    // In Kotlin, with the wrapper of the project.
    std::fs::remove_file(place.0.join("build.gradle")).expect("a file");
    place.write(
        "build.gradle.kts",
        "plugins {\n    kotlin(\"jvm\")\n    application\n}\n",
    );
    place.write("gradlew.bat", "");
    let line = "gradlew run: ./gradlew run --args={arguments}";
    assert_eq!(found(&place, main, "kotlin").0, [line]);
    // For a file of another language it is one of the others.
    assert_eq!(found(&place, "README.md", "markdown").1, [line]);
}

#[test]
fn a_build_of_several_projects_starts_each_from_its_folder() {
    let place = Place::new("projects-gradle-many");
    place.write(
        "settings.gradle.kts",
        "rootProject.name = \"tides\"\nincludeBuild(\"logic\")\ninclude(\n    \":app\",\n    \"lib\",\n    \"tools:check\",\n)\n",
    );
    place.write("gradlew", "#!/bin/sh\n");
    let plugin = "plugins {\n    application\n}\n";
    place.write("app/build.gradle.kts", plugin);
    place.write("lib/build.gradle.kts", "plugins {\n    `java-library`\n}\n");
    place.write("tools/check/build.gradle.kts", plugin);
    let app = "gradlew :app:run: ./gradlew :app:run --args={arguments}";
    let check = "gradlew :tools:check:run: ./gradlew :tools:check:run --args={arguments}";
    // That of the file in front comes first, and each of them once.
    let front = "tools/check/src/main/java/Check.java";
    assert_eq!(found(&place, front, "java").0, [check, app]);
    let (own, _) = starts(&place, "app/src/main/java/App.java", "java");
    let names: Vec<&str> = own.iter().map(|start| start.name.as_str()).collect();
    assert_eq!(names, ["gradlew :app:run", "gradlew :tools:check:run"]);
    assert!(own.iter().all(|start| folder_of(start, &place).is_empty()));
    // A window with one of the projects alone finds the whole build above it.
    let inside = Place(place.0.join("app"));
    let (own, _) = starts(&inside, "src/main/java/App.java", "java");
    std::mem::forget(inside);
    assert_eq!((own.len(), own[0].folder.as_path()), (1, place.0.as_path()));
    assert_eq!(
        shown(&own[0].run[0]),
        "./gradlew :app:run --args={arguments}"
    );
    // The list in the other language of Gradle, over two lines.
    std::fs::remove_file(place.0.join("settings.gradle.kts")).expect("a file");
    place.write("settings.gradle", "include 'app',\n    'tools:check'\n");
    assert_eq!(found(&place, "README.md", "markdown").1, [app, check]);
    // Where the folder of the whole starts something itself, that comes first for a
    // file beside it.
    place.write("build.gradle", "plugins { id 'application' }\n");
    let whole = "gradlew run: ./gradlew run --args={arguments}";
    let (_, others) = found(&place, "README.md", "markdown");
    assert_eq!(others, [whole, app, check]);
}

#[test]
fn a_project_of_maven_starts_the_program_in_front_or_the_one_that_it_names() {
    let place = Place::new("projects-maven");
    let main = "src/main/java/ch/tides/App.java";
    let text = "package ch.tides;\n\npublic class App {\n    public static void main(String[] args) {\n    }\n}\n";
    place.write(main, text);
    place.write(
        "src/main/java/ch/tides/Tide.java",
        "package ch.tides;\n\nrecord Tide() {}\n",
    );
    place.write("pom.xml", "<project></project>");
    let class = "-Dexec.mainClass=ch.tides.App -Dexec.args={arguments}";
    let line = format!("App.java (mvn): mvn compile exec:java {class}");
    assert_eq!(found(&place, main, "java").0, [line]);
    assert!(
        found(&place, "src/main/java/ch/tides/Tide.java", "java")
            .0
            .is_empty()
    );
    // One that only stands in a comment begins nothing.
    let comment = "src/main/java/Old.java";
    place.write(
        comment,
        "class Old {\n    // static void main(String[] args) {}\n}\n",
    );
    assert!(found(&place, comment, "java").0.is_empty());
    // And one without a package has its own name alone.
    let plain = "src/main/java/Plain.java";
    place.write(plain, "class Plain {\n    static void main() {}\n}\n");
    let (own, _) = starts(&place, plain, "java");
    assert_eq!(own[0].run[0][3], "-Dexec.mainClass=Plain");
    // What the project says itself.
    place.write(
        "pom.xml",
        "<project><properties><exec.mainClass>ch.tides.App</exec.mainClass></properties></project>",
    );
    let line = "mvn exec:java: mvn compile exec:java -Dexec.args={arguments}";
    let other = "src/main/java/ch/tides/Tide.java";
    assert_eq!(found(&place, other, "java").0, [line]);
    // A server of Spring Boot comes first, and the wrapper before the tool.
    place.write(
        "pom.xml",
        "<artifactId>spring-boot-maven-plugin</artifactId>",
    );
    place.write("mvnw.cmd", "");
    let server =
        "mvnw spring-boot:run: ./mvnw spring-boot:run -Dspring-boot.run.arguments={arguments}";
    let line = format!("App.java (mvnw): ./mvnw compile exec:java {class}");
    assert_eq!(found(&place, main, "java").0, [server.to_owned(), line]);
}

#[test]
fn a_module_of_maven_has_the_wrapper_of_the_whole() {
    let place = Place::new("projects-maven-module");
    place.write("pom.xml", "<modules><module>app</module></modules>");
    place.write("mvnw", "#!/bin/sh\n");
    place.write("app/pom.xml", "<project></project>");
    let main = "app/src/main/kotlin/tides.kt";
    place.write(main, "package ch.tides\n\nfun main() {\n}\n");
    let (own, _) = starts(&place, main, "kotlin");
    // The file belongs to the module and not to the project above it.
    assert_eq!(own.len(), 1);
    assert_eq!(folder_of(&own[0], &place), "app");
    assert_eq!(
        shown(&own[0].run[0]),
        "../mvnw compile exec:java -Dexec.mainClass=ch.tides.TidesKt -Dexec.args={arguments}"
    );
}

/// Windows signs in at every computer that it is asked for a file.
#[test]
fn a_project_leads_to_no_other_computer() {
    const FAR: &str = "//localhost/bracefly-none";
    let place = Place::new("projects-far");
    let package = "[package]\nname = \"one\"\n";
    place.write("a/Cargo.toml", package);
    place.write("e/Cargo.toml", package);
    let text = format!(
        "[workspace]\nmembers = [\"a\", \"{FAR}/b\", \"{FAR}/*\", \"./*\"]\n{package}\
         [[bin]]\nname = \"{FAR}/c\"\npath = \"{FAR}/c.rs\"\n[[bin]]\nname = \"d\"\npath = \"d.rs\"\n"
    );
    let manifest = crate::toml::parse(&text).expect("TOML");
    let found = members(&place.0, &manifest);
    let is_near = |path: &Path| path.starts_with(&place.0);
    if cfg!(windows) {
        assert!(
            found.len() == 2 && found.iter().all(|path| is_near(path)),
            "{found:?}"
        );
    }
    let sources: Vec<_> = { targets(&place.0, &manifest).into_iter() }
        .map(|(_, source, _)| source)
        .collect();
    assert_eq!(sources.len(), 2);
    assert!(sources.contains(&place.0.join("d.rs")), "{sources:?}");
    if cfg!(windows) {
        let is_known = |source: &&std::path::PathBuf| !source.as_os_str().is_empty();
        assert!(
            sources.iter().filter(is_known).all(|path| is_near(path)),
            "{sources:?}"
        );
    }
    // Gradle names its projects with colons, and each part can be such a name.
    let plugin = "plugins { id 'application' }";
    place.write("build/app/build.gradle", plugin);
    place.write(
        "build/settings.gradle",
        format!("include ':app', '{FAR}/b', 'app:{FAR}'\n"),
    );
    // A link in the folder can lead there as well.
    place.write("home/app/build.gradle", plugin);
    place.write("home/Cargo.toml", package);
    #[cfg(windows)]
    if place.link_away("build/away", "home/app") && place.link_away("away", "home") {
        let text = "[workspace]\nmembers = [\"a\", \"away\", \"a*\"]\n";
        let manifest = crate::toml::parse(text).expect("TOML");
        assert_eq!(members(&place.0, &manifest), [place.0.join("a")]);
        place.write("build/settings.gradle", "include 'app', 'away'");
    }
    let (own, _) = starts(&Place(place.0.join("build")), "app/A.java", "java");
    assert_eq!(own.len(), 1);
}

/// Each of these took seconds or gigabytes.
#[test]
fn a_project_of_anybody_does_not_take_all_memory() {
    let place = Place::new("projects-many");
    let open = "include(\"a\"\n".repeat(40_000);
    place.write("settings.gradle", &open);
    place.write("a/build.gradle", "plugins { id 'application' }");
    let (own, _) = starts(&place, "a/A.java", "java");
    assert_eq!(own.len(), 1);
    // As many stars as fit, each for the same folder with packages.
    for name in 0..20 {
        place.write(&format!("b/{name}/Cargo.toml"), "[package]\nname = \"x\"\n");
    }
    let stars = "\"b/*\", ".repeat(50_000);
    let text = format!("[workspace]\nmembers = [{stars}]\n");
    let manifest = crate::toml::parse(&text).expect("TOML");
    assert_eq!(members(&place.0, &manifest).len(), 20);
    // Each star can be one for a folder of its own, and all of its entries are looked at.
    for name in 0..60 {
        place.write(
            &format!("c{name}/x/Cargo.toml"),
            "[package]\nname = \"x\"\n",
        );
    }
    let stars: String = (0..60).map(|name| format!("\"c{name}/*\", ")).collect();
    let text = format!("[workspace]\nmembers = [{stars}\"b/1\"]\n");
    let manifest = crate::toml::parse(&text).expect("TOML");
    assert_eq!(members(&place.0, &manifest).len(), 51);
}
