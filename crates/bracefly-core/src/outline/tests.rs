use super::{Place, around, of};
use crate::lang::{BUILT_IN, Language};
use crate::lex::Limits;
use crate::rope::Rope;

/// The outline of `text` in `language`: a line for each place, indented by its
/// depth, with the word before its name. Each name stands where the outline says
/// it does.
fn outline(language: Language, text: &str) -> Vec<String> {
    let places = of(&Rope::from(text), language, Limits::default());
    let line = |place: &Place| {
        let there = &text[place.at..];
        let name = place.name.trim_end_matches('\u{2026}');
        // The name of a tag has a sign before it that the text has not.
        let is_there = there.starts_with(name)
            || (!place.kind.is_empty() && there.starts_with(name.strip_prefix('#').unwrap_or(name)))
            // A heading of Markdown is named without the signs in it.
            || language == Language::Markdown;
        assert!(is_there, "{place:?}");
        let blank = if place.kind.is_empty() { "" } else { " " };
        let depth = "  ".repeat(place.depth);
        format!("{depth}{}{blank}{}", place.kind, place.name)
    };
    places.iter().map(line).collect()
}

#[test]
fn rust_has_its_functions_types_and_what_they_belong_to() {
    let text = "use std::fmt;\nmod tides;\n\npub(crate) struct Tide {\n    height: u32,\n}\n\n\
                impl<T: Into<u32>> From<T> for Tide {\n    fn from(height: T) -> Self {\n        \
                println!(\"{}\", 1);\n        fn inner() {}\n    }\n}\n\nunsafe impl Tide\nwhere\n{\n}\n\
                pub enum Kind { High, Low }\ntype Pair = (u32, u32);\nfn all(from: impl Read) -> impl Iterator<Item = u32> {}\n// fn none() {}\n\
                macro_rules! tide { () => {} }\nstruct Unit;\n";
    assert_eq!(
        outline(Language::Rust, text),
        [
            "mod tides",
            "struct Tide",
            "impl From<T> for Tide",
            "  from",
            "    inner",
            "impl Tide",
            "enum Kind",
            "type Pair",
            "all",
            "tide",
            "struct Unit",
        ]
    );
}

#[test]
fn the_languages_of_the_web_have_functions_classes_and_types() {
    let text = "import type { Tide } from './tide';\nimport type Ebb from './ebb';\n\n\
                export class Table<T> extends Base {\n  #rows = [];\n  constructor(rows) {}\n  \
                async load() {\n    const inner = () => 1;\n  }\n}\n\ninterface Row {\n  height: number;\n}\n\
                export type Kind = 'high' | 'low';\nenum Side { Left }\nfunction draw() {}\n\
                const paint = (row) => {\n};\nconst rows = 1;\nmodule.exports = { draw };\n\
                namespace App.Views {\n}\n";
    assert_eq!(
        outline(Language::TypeScript, text),
        [
            "class Table",
            "  constructor",
            "  load",
            "    inner",
            "interface Row",
            "type Kind",
            "enum Side",
            "draw",
            "paint",
            "namespace App.Views",
        ]
    );
    let css = "/* a { */\n.tide, .table > td {\n  color: red;\n}\n@media (width > 10px) {\n  \
               .tide:hover { color: blue }\n}\n#{$name}-row {\n}\n";
    assert_eq!(
        outline(Language::Scss, css),
        [
            ".tide, .table > td",
            "@media (width > 10px)",
            "  .tide:hover",
            "#{$name}-row",
        ]
    );
    let html = "<body>\n  <h1 class=\"x\">Tides of <b>today</b></h1>\n  <section id=\"table\">\n    \
                <h2>Table</h2>\n    <!-- <h2>None</h2> -->\n  </section>\n</body>\n";
    assert_eq!(
        outline(Language::Html, html),
        ["h1 Tides of <b>today", "section #table", "  h2 Table"]
    );
}

#[test]
fn other_languages_have_theirs() {
    for (language, text, expected) in [
        (
            Language::Python,
            "from x import type\nclass Tide(Base):\n    def height(self):\n        def inner():\n            pass\n\
             async def main():\n    pass\n",
            &["class Tide", "  height", "    inner", "main"][..],
        ),
        (
            Language::Go,
            "package main\n\nimport \"fmt\"\n\ntype Tide struct {\n\tHeight int\n}\n\nfunc (t *Tide) Print() {\n\tfmt.Println()\n}\n\nfunc main() {\n}\n",
            &["type Tide", "Print", "main"],
        ),
        (
            Language::C,
            "#include <x.h>\nstruct tide;\nstruct tide {\n    int height;\n};\ntypedef struct point { int x; } point;\n\
             struct tide *find(struct tide *all, int count) {\n    struct tide now;\n    return all;\n}\n",
            &["struct tide", "struct point", "find"],
        ),
        (
            Language::Cpp,
            "namespace a::b {\nusing namespace std;\nenum class Side { Left };\nextern template class Table<int>;\ntemplate <class T>\nclass Table : Base {\n    friend struct std::hash<T>;\n    void draw() {}\n};\n\
             template <class T, class U = int> struct Pair { };\ntemplate <class T>\nconcept Low = true;\n}\n",
            &[
                "namespace a::b",
                "class Side",
                "class Table",
                "  draw",
                "struct Pair",
                "concept Low",
            ],
        ),
        (
            Language::Java,
            "package a;\n\npublic class Tide extends Base {\n    private int height(int hour) {\n        return Tide.class.x;\n    }\n    record Pair(int a, int b) {}\n}\nsealed interface Shape permits Tide {}\n",
            &["class Tide", "  height", "  record Pair", "interface Shape"],
        ),
        (
            Language::CSharp,
            "namespace A.B;\n\npublic record struct Tide(int Height);\nclass Table\n{\n    object rows = null;\n    void Draw() { }\n}\n",
            &["namespace A.B", "struct Tide", "class Table", "  Draw"],
        ),
        (
            Language::Kotlin,
            "data class Tide(val height: Int)\nobject Tides : List {\n    fun first() = 1\n}\nval x = object : Y {}\n",
            &["class Tide", "object Tides", "  first"],
        ),
        (
            Language::Dart,
            "mixin Low on Tide {}\nclass Tide extends Base with Low {\n  int height(int hour) => 1;\n}\ntypedef Rows = List<int>;\n",
            &["mixin Low", "class Tide", "  height", "typedef Rows"],
        ),
        (
            Language::Swift,
            "import struct Foundation.Date\nextension Tide: Codable where T: Equatable {\n    class func make() -> Tide { }\n}\nprotocol Shape {}\n",
            &["extension Tide", "  make", "protocol Shape"],
        ),
        (
            Language::Php,
            "<?php\nnamespace App\\Tides;\nclass Tide {\n    public function height(int $hour): int {\n    }\n}\n",
            &["namespace App", "class Tide", "  height"],
        ),
        (
            Language::Ruby,
            "module Tides\n  class Tide < Base\n    def height\n    end\n    class << self\n    end\n  end\nend\n",
            &["module Tides", "  class Tide", "    height"],
        ),
        (
            Language::Shell,
            "#!/bin/sh\ntide() {\n  echo\n}\nfunction ebb {\n}\n",
            &["tide", "ebb"],
        ),
        (
            Language::Sql,
            "CREATE TABLE IF NOT EXISTS tides (\n  id int\n);\ncreate or replace view high as select 1;\nselect * from tides;\n",
            &["table tides", "view high"],
        ),
        (
            Language::Hcl,
            "resource \"aws_vpc\" \"main\" {\n  tags = {\n    a = \"%{ if x }\"\n  }\n}\nlocals {\n}\n",
            &["resource \"aws_vpc\" \"main\"", "  tags", "locals"],
        ),
        (
            Language::Dockerfile,
            "FROM --platform=linux node:22 AS build\nRUN x\nFROM scratch\n",
            &["build", "scratch"],
        ),
        (
            Language::Makefile,
            "all: tides\n\ntides: a.c\n\tcc a.c\n",
            &["all", "tides"],
        ),
    ] {
        assert_eq!(outline(language, text), expected, "{language:?}");
    }
}

#[test]
fn headings_tables_and_keys_make_the_outline_of_what_is_no_code() {
    let text = "---\ntitle: x\n---\n# Tides ##\n\nText\n\n### Far\n## Near `code`\n```sh\n# none\n```\n#none\n## \n";
    assert_eq!(
        outline(Language::Markdown, text),
        ["Tides", "  Far", "  Near code"]
    );
    let places = of(&Rope::from(text), Language::Markdown, Limits::default());
    let first: Vec<&str> = places
        .iter()
        .map(|place| &text[place.at..place.at + 4])
        .collect();
    assert_eq!(first, ["Tide", "Far\n", "Near"]);
    // Lines below a paragraph make a heading of it, and code has none.
    let text = "  Tides **now**\n===\nHigh\nand low\n--  \nText\n\n---\n- a\n---\n> b\n---\nc\n-\nd\n    ---\n\n    # e\n\n    f\n---\n<!-- g\nh\n---\n-->\n```md\n# i\nj\n===\n```\n---\n# k\n---\nl\n\n===\nm\n# n\n===\no\n```\np\n```\n---\n\nq <!--\nr\n---\n-->\n";
    assert_eq!(
        outline(Language::Markdown, text),
        ["Tides now", "  High and low", "  c", "k", "n", "  q <!-- r"]
    );
    // One that HTML makes is one, too.
    assert_eq!(
        outline(
            Language::Markdown,
            "<h1 align=\"center\">Tides</h1>\n\n## Far\n"
        ),
        ["Tides", "  Far"]
    );
    assert_eq!(outline(Language::Markdown, "a\n---\n"), ["a"]);
    assert_eq!(outline(Language::Markdown, "---\na: b\n---\n"), [""; 0]);
    let text = "name = \"x\"\n[package]\na = [\n  [1],\n]\n[package.meta] # c\n[[bin]]\nname = 1\n";
    assert_eq!(
        outline(Language::Toml, text),
        ["package", "  package.meta", "bin"]
    );
    // A dot alone does not make a table lie in the one before.
    let text = "[a]\n[b.c]\n[b.c.d.e]\n[b.cd]\n[[f]]\n[[f.g]]\n[[f]]\n[f.g.h]\n";
    assert_eq!(
        outline(Language::Toml, text),
        [
            "a",
            "b.c",
            "  b.c.d.e",
            "b.cd",
            "f",
            "  f.g",
            "f",
            "  f.g.h"
        ]
    );
    let text = "; c\n[core]\n\tbare = false\n[remote \"origin\"]\n";
    assert_eq!(outline(Language::Ini, text), ["core", "remote \"origin\""]);
    let text = "version: 3\nservices:\n  web:\n    image: x\n    ports:\n      - a: 1\n    deep:\n      deeper:\n        deepest:\n          x: 1\n";
    assert_eq!(
        outline(Language::Yaml, text),
        ["version", "services", "  web", "    ports", "    deep"]
    );
    // Neither a comment nor an anchor nor a type is a value, and a text can have
    // lines of its own.
    let text = "a: # c\n  b:   # d\n    c: 1 # e:\n  d: &x\n  e: &x !!map # f\n  g: *x\n  h: >\n    i:\n  j: |2- # k\n     l\n  m: |-\n    n\n  o: \"p:\"\n  q: &x 1\n  r: { # s\n    t: 1 }\n";
    assert_eq!(
        outline(Language::Yaml, text),
        ["a", "  b", "  d", "  e", "  h", "  j", "  m", "  r"]
    );
    let text = "{\n  \"a\": { // b\n    \"c\": [ /* d */\n    ],\n    \"e\": 1 // {\n  }\n}\n";
    assert_eq!(outline(Language::JsonWithComments, text), ["a", "  c"]);
    let text = "{\n  \"name\": \"x\",\n  \"scripts\": {\n    \"dev\": \"vite\",\n    \"deep\": {\n      \"a\": 1\n    }\n  },\n  \"files\": [\n  ]\n}\n";
    assert_eq!(
        outline(Language::Json, text),
        ["name", "scripts", "  deep", "files"]
    );
    assert!(outline(Language::PlainText, "# Text\n").is_empty());
}

#[test]
fn an_outline_keeps_within_its_limits() {
    let long = format!("fn {}() {{}}\n", "x".repeat(200));
    let [name] = outline(Language::Rust, &long)
        .try_into()
        .expect("one place");
    let name: String = name;
    assert_eq!(name.chars().count(), 121);
    let text = "fn a() {}\n".repeat(3);
    let limits = |text, line| Limits { text, line };
    let count = |limits: Limits| of(&Rope::from(text.as_str()), Language::Rust, limits).len();
    assert_eq!(count(limits(30, 9)), 3);
    assert_eq!(count(limits(29, 9)), 0);
    assert_eq!(count(limits(30, 8)), 0);
    let many = "fn a() {}\n".repeat(20_005);
    assert_eq!(outline(Language::Rust, &many).len(), 20_000);
    // Nothing breaks in the middle of a character, whatever a line holds.
    let mut random = crate::testing::Random(0x0071_11E5);
    let parts = [
        "class ",
        "impl",
        "<",
        ">",
        "::",
        ".",
        "ß",
        "日",
        "#",
        "[",
        "]",
        "{",
        "}",
        "\"",
        "'",
        ":",
        "- ",
        "create table ",
        "from ",
        " as ",
        "<h1",
        ">",
        " id=\"",
        "fn ",
        "é(",
        ")",
        " ",
        "\t",
        "/*",
        "*/",
        "\n",
    ];
    for _ in 0..3000 {
        let text: String = (0..random.below(12)).map(|_| random.pick(&parts)).collect();
        for language in BUILT_IN {
            outline(language, &text);
        }
    }
}

#[test]
fn the_cursor_is_in_the_last_place_before_it() {
    let text = "// c\nfn a() {\n}\nfn b() {\n}\n";
    let places = of(&Rope::from(text), Language::Rust, Limits::default());
    let name = |at: usize| around(&places, at).map(|index| places[index].name.as_str());
    assert_eq!(name(0), None);
    assert_eq!(name(places[0].at), Some("a"));
    assert_eq!(name(places[1].at - 1), Some("a"));
    assert_eq!(name(text.len()), Some("b"));
}

#[test]
fn words_that_only_some_languages_have_begin_types_there() {
    for (language, text, expected) in [
        (
            Language::Scala,
            "package tides\nsealed trait Water\ncase object High extends Water\nobject Harbor {\n  def named(name: String) = 1\n}\nval object = 3\n",
            &["trait Water", "object High", "object Harbor", "  named"][..],
        ),
        (
            Language::Zig,
            "const std = @import(\"std\");\npub const Tide = struct {\n    height: f64,\n    pub fn high(self: Tide) bool {\n        const Pair = packed struct { a: u8 };\n        return true;\n    }\n};\nconst Water = union(enum) { high, low };\nconst Failure = error{NoTide};\nfn of(kind: enum { one }) void {}\n",
            &[
                "struct Tide",
                "  high",
                "    struct Pair",
                "union Water",
                "error Failure",
                "of",
            ],
        ),
        (
            Language::ObjectiveC,
            "@class Place;\n@protocol Named;\n@protocol Named <NSObject>\n@end\n@interface Harbor : Place <Named>\n- (void)draw;\n+ (instancetype)of:(NSString *)name days:(int)days;\n@end\n@implementation Harbor\n- (void)draw {\n    int a = - (b)c;\n}\n@end\n",
            &[
                "@protocol Named",
                "@interface Harbor",
                "draw",
                "of",
                "@implementation Harbor",
                "draw",
            ],
        ),
        (
            Language::Elixir,
            "defmodule Tides.Harbor do\n  defimpl String.Chars, for: Harbor do\n    def to_string(harbor), do: harbor.name\n  end\nend\ndefprotocol Named do\nend\n",
            &[
                "defmodule Tides.Harbor",
                "  defimpl String.Chars",
                "    to_string",
                "defprotocol Named",
            ],
        ),
        (
            Language::Haskell,
            "module Tides where\ndata Harbor a = Harbor { rows :: [a] }\nnewtype Metres = Metres Double\nclass (Eq a, Show a) => Named a where\n  nameOf :: a -> String\ninstance Show a => Named (Harbor a) where\n  nameOf = show\ntype Rows a = [a]\ntides :: Int -> [Int]\ntides = id\n",
            &[
                "module Tides",
                "data Harbor",
                "newtype Metres",
                "class Named",
                "instance Named (Harbor a)",
                "type Rows",
                "tides",
            ],
        ),
        (
            Language::Julia,
            "module Tides\nabstract type Place end\nmutable struct Harbor <: Place\n    name::String\nend\nsquare(x) = x * x\nsmall(x::T)::Bool where {T<:Real} = x < 3\n@inline Base.show(io::IO, own::Harbor) = print(io, own.name)\nsquare(3) == 9\nprint(x = 3)\nfunction draw!(rows)\n    half(x) = x / 2\nend\nend\n",
            &[
                "module Tides",
                "type Place",
                "struct Harbor",
                "square",
                "small",
                "show",
                "draw!",
                "  half",
            ],
        ),
        (
            Language::Perl,
            "package Tides::Harbor;\nuse strict;\nsub tides {\n    my $package = 3;\n}\n",
            &["package Tides::Harbor", "tides"],
        ),
        (
            Language::Protobuf,
            "syntax = \"proto3\";\npackage tides;\nmessage Harbor {\n  string message = 1;\n  enum Water { HIGH = 0; }\n}\nservice Tides {\n  rpc Find(Harbor) returns (Harbor);\n}\n",
            &["message Harbor", "  enum Water", "service Tides", "  Find"],
        ),
        (
            Language::GraphQl,
            "type Harbor implements Named { name: String }\ninput Filter { days: Int }\nscalar Date\nquery Tides($days: Int) { harbor { name } }\nfragment Part on Harbor { name }\nmutation { add }\n",
            &[
                "type Harbor",
                "input Filter",
                "scalar Date",
                "query Tides",
                "fragment Part",
            ],
        ),
        (
            Language::VisualBasic,
            "Namespace Tides\n    Public Class Harbor\n        Public Function Find(name As String) As Integer\n        End Function\n    End Class\n    Public Structure Tide\n    End Structure\n    Module Program\n        Sub Main()\n        End Sub\n    End Module\nEnd Namespace\n",
            &[
                "Namespace Tides",
                "  Class Harbor",
                "    Find",
                "  Structure Tide",
                "  Module Program",
                "    Main",
            ],
        ),
        (
            Language::PowerShell,
            "Class Tide {\n}\nenum Water {\n}\nfunction Get-Tide {\n}\n",
            &["Class Tide", "enum Water", "Get-Tide"],
        ),
        (
            Language::Vue,
            "<script setup lang=\"ts\">\nclass Tide {}\nfunction draw(rows: Tide[]) {\n}\n</script>\n<template>\n  <p class=\"a\" id=\"rows\">type name</p>\n</template>\n",
            &["class Tide", "draw", "  p #rows"],
        ),
        (
            Language::Html,
            "<h1>Tides</h1>\n<script>\n  function draw(rows) {}\n</script>\n",
            &["h1 Tides", "  draw"],
        ),
    ] {
        assert_eq!(outline(language, text), expected, "{language:?}");
    }
}

#[test]
fn a_text_in_latex_has_its_chapters_and_a_patch_its_files() {
    let text = "\\documentclass{book}\n\\chapter{Tides}\n\\section*{High {\\em and} low}\n% \\section{none}\n\
                \\subsection[Short]{A longer title}\nText with \\ref{a}.\n\\subsection{}\n\\section{Next}\n\\part{Two}\n\\chapter{Ebb\n";
    assert_eq!(
        outline(Language::Latex, text),
        [
            "Tides",
            "  High {\\em and} low",
            "    A longer title",
            "  Next",
            "Two",
            "  Ebb",
        ]
    );
    let patch = "diff --git a/src/a.rs b/src/a.rs\nindex 1a2b..3c4d 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1 +1 @@\n-one\n\
                 +++ two;\ndiff --git a/old.txt b/new.txt\nrename from old.txt\ndiff --git a/gone.txt b/gone.txt\n--- a/gone.txt\n+++ /dev/null\n";
    assert_eq!(
        outline(Language::Diff, patch),
        ["src/a.rs", "new.txt", "gone.txt"]
    );
    let bare = "--- old/tide.c\t2026-12-01\n+++ new/tide.c\t2026-12-02\n@@ -1 +1 @@\n-a\n+b\n";
    assert_eq!(outline(Language::Diff, bare), ["new/tide.c"]);
}
