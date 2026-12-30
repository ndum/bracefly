//! The languages of the editor and how a file's language is chosen: by its whole
//! name first, then by its longest extension, both without regard to case, then by
//! its first line, else plain text.
//!
//! Each language is a module of its own with its [`Definition`], which holds
//! all that the editor knows of it: how its files are called, its comments and
//! quotes, how it is coloured and indented, and its icon. A further one needs a
//! file in this folder, its `mod` and its line in the list of [`languages`];
//! the rest of the editor asks the definition. The user can add one without a
//! new version, by a file that describes it ([`added`]).

pub(crate) mod added;
mod batch;
mod blocks;
mod c;
mod cmake;
mod cpp;
mod csharp;
mod css;
mod dart;
mod definition;
mod diff;
mod dockerfile;
mod elixir;
mod go;
mod graphql;
mod groovy;
mod haskell;
mod hcl;
mod html;
mod ini;
mod java;
mod javascript;
mod json;
mod json_with_comments;
mod julia;
mod kotlin;
mod latex;
mod less;
mod lua;
mod makefile;
mod markdown;
mod objective_c;
mod perl;
mod php;
mod plain_text;
mod powershell;
mod protobuf;
mod python;
mod r;
mod ruby;
mod rust;
mod scala;
mod scss;
mod shell;
mod sql;
mod svelte;
mod swift;
mod toml;
mod tsx;
mod typescript;
mod visual_basic;
mod vue;
mod xml;
mod yaml;
mod zig;

use std::path::Path;

use crate::ui::Language as UiLanguage;
pub(crate) use blocks::{Blocks, Tags};
pub use definition::CommentMarks;
pub(crate) use definition::{Definition, Lexer, Usual};

/// The program that a first line starting with `#!` names, without its folder.
pub(crate) fn program_of(line: &str) -> Option<&str> {
    let command = line.strip_prefix("#!")?.trim();
    let mut words = command.split_whitespace();
    let program = words.next()?;
    let program = program.rsplit('/').next().unwrap_or(program);
    // `#!/usr/bin/env -S deno run`: the program follows env and its options.
    if program == "env" {
        words.find(|word| !word.starts_with('-'))
    } else {
        Some(program)
    }
}

/// Declares the languages in the order in which the list of Change Language
/// shows them: plain text, then by their names. Each has its definition in
/// the module that is named behind it.
macro_rules! languages {
    ($($(#[$about:meta])* $name:ident in $module:ident,)*) => {
        /// A language: one that the editor brings along, or one of the user.
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
        pub enum Language {
            $($(#[$about])* $name,)*
            /// One that the user added, by its number among those.
            Added(u16),
        }

        /// The languages of the program, in the same order.
        pub const BUILT_IN: [Language; [$(Language::$name),*].len()] = [$(Language::$name),*];

        impl Language {
            /// All that the editor knows of it.
            pub(crate) fn definition(self) -> &'static Definition {
                match self {
                    $(Self::$name => {
                        static DEFINITION: Definition = $module::DEFINITION;
                        &DEFINITION
                    })*
                    Self::Added(number) => added::definition(number),
                }
            }
        }
    };
}

languages! {
    /// Plain text, which is not coloured.
    #[default]
    PlainText in plain_text,
    /// The batch files of Windows.
    Batch in batch,
    /// C.
    C in c,
    /// C#.
    CSharp in csharp,
    /// C++, also in the headers that C shares with it.
    Cpp in cpp,
    /// CMake.
    CMake in cmake,
    /// CSS.
    Css in css,
    /// Dart.
    Dart in dart,
    /// Patches.
    Diff in diff,
    /// The files that Docker builds an image from.
    Dockerfile in dockerfile,
    /// Elixir.
    Elixir in elixir,
    /// Go.
    Go in go,
    /// GraphQL.
    GraphQl in graphql,
    /// Groovy, also the build files of Gradle and Jenkins.
    Groovy in groovy,
    /// Haskell.
    Haskell in haskell,
    /// HCL, the language of Terraform.
    Hcl in hcl,
    /// HTML.
    Html in html,
    /// INI files and the settings, properties and lists that look like them.
    Ini in ini,
    /// Java.
    Java in java,
    /// JavaScript, with JSX in every JavaScript file.
    JavaScript in javascript,
    /// JSON, whose comments the lexer reads but the comment commands do not
    /// write.
    Json in json,
    /// JSON with comments.
    JsonWithComments in json_with_comments,
    /// Julia.
    Julia in julia,
    /// Kotlin.
    Kotlin in kotlin,
    /// LaTeX.
    Latex in latex,
    /// Less.
    Less in less,
    /// Lua.
    Lua in lua,
    /// Makefiles.
    Makefile in makefile,
    /// Markdown.
    Markdown in markdown,
    /// Objective-C, also with C++.
    ObjectiveC in objective_c,
    /// Perl.
    Perl in perl,
    /// PHP between its tags, and HTML around them.
    Php in php,
    /// PowerShell.
    PowerShell in powershell,
    /// Protocol Buffers.
    Protobuf in protobuf,
    /// Python.
    Python in python,
    /// R.
    R in r,
    /// Ruby.
    Ruby in ruby,
    /// Rust.
    Rust in rust,
    /// Scala.
    Scala in scala,
    /// SCSS, the language of Sass with braces.
    Scss in scss,
    /// Shell scripts of sh, bash, zsh and ksh.
    Shell in shell,
    /// SQL.
    Sql in sql,
    /// The components of Svelte.
    Svelte in svelte,
    /// Swift.
    Swift in swift,
    /// TOML.
    Toml in toml,
    /// TypeScript with JSX.
    Tsx in tsx,
    /// TypeScript without JSX.
    TypeScript in typescript,
    /// Visual Basic, also that of scripts.
    VisualBasic in visual_basic,
    /// The components of Vue.
    Vue in vue,
    /// XML and the many formats that are written in it.
    Xml in xml,
    /// YAML.
    Yaml in yaml,
    /// Zig.
    Zig in zig,
}

/// The block marks of comments between JSX tags.
pub const JSX_COMMENT: (&str, &str) = ("{/*", "*/}");

/// The extensions of the files that the editor knows, in small letters. The
/// systems are told of them, so that they offer it in Open with: on Windows by
/// registering, on macOS by the document types of the bundle.
pub fn extensions() -> impl Iterator<Item = &'static str> {
    let of = |language: Language| language.definition().extensions;
    BUILT_IN.into_iter().flat_map(of).copied()
}

/// The languages to choose from: plain text, then the others by their names. One
/// that the user added stands in the place of the one with the same word.
#[must_use]
pub fn offered() -> Vec<Language> {
    let place = |language: Language| {
        let name = language.definition().name.to_lowercase();
        (language.id() != Language::PlainText.id(), name)
    };
    let mut all = BUILT_IN.to_vec();
    for own in added::offered() {
        all.retain(|other| other.id() != own.id());
        let own_place = place(own);
        let before = all.partition_point(|other| place(*other) <= own_place);
        all.insert(before, own);
    }
    all
}

/// The first language of which `is_it` holds; those of the user come first.
fn known(is_it: impl Fn(&Definition) -> bool) -> Option<Language> {
    let mut all = added::offered().into_iter().chain(BUILT_IN);
    all.find(|language| is_it(language.definition()))
}

impl Language {
    /// The language of the file at `path` whose first line is `first_line`.
    #[must_use]
    pub fn detect(path: &Path, first_line: &str) -> Self {
        let name = path.file_name().map(|name| name.to_string_lossy());
        let name = name.unwrap_or_default().to_lowercase();
        Self::by_name(path, &name)
            .or_else(|| Self::by_extension(path, &name))
            .or_else(|| Self::by_first_line(first_line))
            .unwrap_or_default()
    }

    /// The language that the whole file name gives, if any; `name` is that
    /// of `path` in small letters.
    fn by_name(path: &Path, name: &str) -> Option<Self> {
        known(|of| of.files.contains(&name))
            .or_else(|| known(|of| of.also.is_some_and(|is_it| is_it(path, name))))
    }

    /// The language that the file's extension gives, if any, or else what
    /// stands before it.
    fn by_extension(path: &Path, name: &str) -> Option<Self> {
        let extension = path.extension()?.to_string_lossy().to_lowercase();
        known(|of| of.extensions.contains(&extension.as_str()))
            .or_else(|| known(|of| of.stems.iter().any(|stem| name.starts_with(stem))))
    }

    /// The language that a first line starting with `#!` names, if any, or
    /// that of a declaration of XML.
    fn by_first_line(line: &str) -> Option<Self> {
        let begins = known(|of| of.first_lines.iter().any(|start| line.starts_with(start)));
        if begins.is_some() {
            return begins;
        }
        // `python3.14` is Python.
        let version = |character: char| character.is_ascii_digit() || character == '.';
        let program = program_of(line)?.trim_end_matches(version).to_lowercase();
        known(|of| of.programs.contains(&program.as_str()))
    }

    /// The name of the language in the interface's language.
    #[must_use]
    pub fn name(self, language: UiLanguage) -> &'static str {
        let definition = self.definition();
        let german = matches!(language, UiLanguage::German | UiLanguage::SwissGerman);
        if german && !definition.german.is_empty() {
            definition.german
        } else {
            definition.name
        }
    }

    /// Its number, which stays the same for as long as the editor runs.
    pub(crate) fn number(self) -> usize {
        match self {
            Self::Added(number) => BUILT_IN.len() + usize::from(number),
            _ => BUILT_IN
                .into_iter()
                .position(|own| own == self)
                .unwrap_or(0),
        }
    }

    /// The language with `number`.
    pub(crate) fn numbered(number: usize) -> Self {
        BUILT_IN.get(number).copied().unwrap_or_else(|| {
            let added = u16::try_from(number - BUILT_IN.len());
            added.map_or(Self::PlainText, Self::Added)
        })
    }

    /// The word that names the language in the session file.
    #[must_use]
    pub fn id(self) -> &'static str {
        self.definition().id
    }

    /// The language that the session file names with `id`.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        known(|of| of.id == id)
    }

    /// Whether texts in it are coloured.
    #[must_use]
    pub fn has_lexer(self) -> bool {
        !matches!(self.definition().lexer, Lexer::None)
    }

    /// The marks of comments in the language: a line mark, and the marks that
    /// open and close a block. JSON without comments and plain text have none.
    #[must_use]
    pub fn comment_marks(self) -> CommentMarks {
        self.definition().comments
    }

    /// The quotes that close as the user types: code only.
    #[must_use]
    pub fn closing_quotes(self) -> &'static [char] {
        self.definition().quotes
    }

    /// Whether three quotes open a string that goes over lines, so that the
    /// third one has no closing quote behind it.
    #[must_use]
    pub fn has_long_strings(self) -> bool {
        self.definition().long_strings
    }

    /// Whether the language is prose, where Extend Selection grows by sentences
    /// and paragraphs.
    #[must_use]
    pub fn is_prose(self) -> bool {
        self.definition().is_prose
    }

    /// Whether what stands between its tags is prose.
    #[must_use]
    pub const fn is_markup(self) -> bool {
        matches!(self, Self::Html | Self::Svelte | Self::Vue | Self::Xml)
    }

    /// Whether lines wider than the window are wrapped until the user has it
    /// otherwise for a file: in prose, and code stays in its lines.
    #[must_use]
    pub fn wraps_lines(self) -> bool {
        self.is_prose()
    }

    /// The language of a Markdown code block whose fence names `name`, by the
    /// first word, without regard to case: its id, an extension of its files or
    /// another usual name.
    #[must_use]
    pub fn from_fence(name: &str) -> Option<Self> {
        let is_part = |character: &char| character.is_alphanumeric() || "-+#".contains(*character);
        let word: String = name.trim().chars().take_while(is_part).collect();
        let word = word.to_lowercase();
        Self::from_id(&word)
            .or_else(|| known(|of| of.extensions.contains(&word.as_str())))
            .or_else(|| known(|of| of.fences.contains(&word.as_str())))
    }
}

#[cfg(test)]
mod tests {
    use super::{BUILT_IN, Definition, Language};
    use crate::ui::Language as UiLanguage;
    use std::path::Path;

    fn detect(path: &str, first_line: &str) -> Language {
        Language::detect(Path::new(path), first_line)
    }

    #[test]
    fn the_name_wins_over_the_extension_and_the_extension_over_the_first_line() {
        assert_eq!(detect("/p/tsconfig.json", ""), Language::JsonWithComments);
        assert_eq!(
            detect("/p/tsconfig.base.json", ""),
            Language::JsonWithComments
        );
        assert_eq!(detect("/p/TSConfig.JSON", ""), Language::JsonWithComments);
        assert_eq!(
            detect("/p/.vscode/settings.json", ""),
            Language::JsonWithComments
        );
        assert_eq!(detect("/p/package.json", ""), Language::Json);
        assert_eq!(detect("/p/.eslintrc", ""), Language::JsonWithComments);
        assert_eq!(detect("/srv/.bashrc", ""), Language::Shell);
        assert_eq!(detect("/p/PKGBUILD", ""), Language::Shell);
        assert_eq!(detect("/p/a.rs", "#!/bin/sh"), Language::Rust);
        assert_eq!(detect("/p/App.JSX", ""), Language::JavaScript);
        assert_eq!(detect("/p/a.mts", ""), Language::TypeScript);
        assert_eq!(detect("/p/a.tsx", ""), Language::Tsx);
        assert_eq!(detect("/p/notes.txt", "#!/bin/bash"), Language::PlainText);
        assert_eq!(detect("/p/README", "hello"), Language::PlainText);
    }

    #[test]
    fn a_first_line_names_the_interpreter() {
        assert_eq!(detect("/p/run", "#!/bin/bash -e"), Language::Shell);
        assert_eq!(detect("/p/run", "#!/usr/bin/env zsh"), Language::Shell);
        assert_eq!(
            detect("/p/run", "#!/usr/bin/env node"),
            Language::JavaScript
        );
        assert_eq!(
            detect("/p/run", "#!/usr/bin/env -S deno run"),
            Language::TypeScript
        );
        for (first_line, language) in [
            ("#!/usr/bin/python3", Language::Python),
            ("#!/usr/bin/env python3.14", Language::Python),
            ("#!/usr/bin/env Rscript", Language::R),
            ("#!/usr/bin/pwsh -File", Language::PowerShell),
            ("#!/usr/bin/make -f", Language::Makefile),
            ("#!/usr/bin/env lua5.4", Language::Lua),
            ("#!/usr/bin/ruby", Language::Ruby),
            ("#!/usr/bin/tclsh", Language::PlainText),
            ("<?xml version=\"1.0\"?>", Language::Xml),
        ] {
            assert_eq!(detect("/p/run", first_line), language, "{first_line}");
        }
        assert_eq!(detect("/p/run", "# not a shebang"), Language::PlainText);
    }

    #[test]
    fn fences_and_ids_name_languages() {
        for (fence, language) in [
            ("rust,ignore", Some(Language::Rust)),
            (" TSX ", Some(Language::Tsx)),
            ("js{1,3}", Some(Language::JavaScript)),
            ("C++", Some(Language::Cpp)),
            ("c#", Some(Language::CSharp)),
            ("golang", Some(Language::Go)),
            ("terraform", Some(Language::Hcl)),
            ("python title=\"a.py\"", Some(Language::Python)),
            ("console", None),
            ("", None),
        ] {
            assert_eq!(Language::from_fence(fence), language, "{fence}");
        }
        for language in BUILT_IN {
            assert_eq!(Language::from_id(language.id()), Some(language));
        }
    }

    #[test]
    fn the_languages_stand_in_the_order_of_their_names() {
        let names = BUILT_IN.map(|language| language.name(UiLanguage::English).to_lowercase());
        assert!(names[1..].is_sorted(), "{names:?}");
    }

    /// What two rows named would always be the first one's.
    #[test]
    fn no_two_languages_share_a_name_an_extension_or_a_program() {
        let columns: [fn(&Definition) -> &'static [&'static str]; 6] = [
            |of| of.files,
            |of| of.extensions,
            |of| of.stems,
            |of| of.programs,
            |of| of.first_lines,
            |of| of.fences,
        ];
        for column in columns {
            let words = BUILT_IN
                .map(|language| column(language.definition()))
                .concat();
            let mut own = words.clone();
            own.sort_unstable();
            own.dedup();
            assert_eq!(own.len(), words.len());
            for word in words {
                assert_eq!(word.to_lowercase(), word);
            }
        }
        // A fence is looked up in the ids and the extensions first.
        for language in BUILT_IN {
            let of = language.definition();
            for word in of.fences.iter().chain(of.extensions).chain([&of.id]) {
                assert_eq!(Language::from_fence(word), Some(language), "{word}");
            }
        }
    }

    #[test]
    fn files_without_a_telling_extension_have_their_language() {
        for (path, language) in [
            ("/p/Dockerfile", Language::Dockerfile),
            ("/p/Dockerfile.dev", Language::Dockerfile),
            ("/p/dockerfile.md", Language::Markdown),
            ("/p/api.Dockerfile", Language::Dockerfile),
            ("/p/GNUmakefile", Language::Makefile),
            ("/p/Makefile.win", Language::Makefile),
            ("/p/rules.mk", Language::Makefile),
            ("/p/Jenkinsfile", Language::Groovy),
            ("/p/Gemfile", Language::Ruby),
            ("/p/Gemfile.lock", Language::PlainText),
            ("/p/.env", Language::Ini),
            ("/p/.env.local", Language::Ini),
            ("/p/.gitignore", Language::Ini),
            ("/p/.editorconfig", Language::Ini),
            ("/p/a.h", Language::Cpp),
            ("/p/a.C", Language::C),
            ("/p/a.svg", Language::Xml),
            ("/p/build.gradle.kts", Language::Kotlin),
            ("/p/a.phtml", Language::Php),
        ] {
            assert_eq!(detect(path, ""), language, "{path}");
        }
    }
}
