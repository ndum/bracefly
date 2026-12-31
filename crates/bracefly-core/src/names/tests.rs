use std::path::Path;

use super::*;
use crate::completing::{Asked, Suggestion, fitting};

/// What is offered where the last `|` stands in the first of `files`, a line for each name;
/// members of something that is known stand behind a dot.
fn offered(files: &[(&str, &str)]) -> Vec<String> {
    let (name, text) = files[0];
    let language = Language::detect(Path::new(name), "");
    let at = text.rfind('|').expect("a cursor");
    let text = format!("{}{}", &text[..at], &text[at + 1..]);
    let before = &text[..at];
    let signs = language.definition().name_signs();
    let typed = before.rsplit(|own| !crate::completing::is_in_name(own, signs));
    let typed = typed.into_iter().next().unwrap_or_default().to_owned();
    let start = at - typed.len();
    let beside: Vec<Beside> = { files[1..].iter() }
        .map(|(name, text)| {
            let language = Language::detect(Path::new(name), "");
            Beside {
                path: Some(name.into()),
                language,
                names: defined_in(&Rope::from(*text), language, Limits::default()),
            }
        })
        .collect();
    let place = Place {
        is_member: crate::completing::leads_to_member(&before[..start]),
        text: Rope::from(text.as_str()),
        language,
        start,
        typed,
        outer: language,
        path: Some(name.into()),
    };
    let around = Around {
        limits: Limits::default(),
        beside: &beside,
        index: None,
    };
    let known = offers(&place, &around);
    let asked = Asked {
        typed: &place.typed,
        is_member: place.is_member,
    };
    let dot = if known.members.is_some() { "." } else { "" };
    let found = fitting(asked, &[], ([].into_iter(), false), &[], &known);
    let row = |own: Suggestion| {
        let row = format!("{dot}{}{} {}", own.text, own.takes, own.gives);
        row.trim_end().to_owned()
    };
    found.into_iter().map(row).collect()
}

const PYTHON: &str = r"class Tide:
    height: float

class Harbor:
    name: str
    _depth = 3

    def __init__(self, name: str, pier=None):
        self.name = name
        self.pier = pier
        self.rows = []
        self.log = open(name)

    def tides(self, days: int = 3) -> list[Tide]:
        return []

    def __str__(self) -> str:
        return self.name

    @staticmethod
    def of(name):
        return Harbor(name)

def find(name) -> Harbor:
    return Harbor(name)
";

const TYPESCRIPT: &str = r#"export interface Tide { height: number; time: Date }
export class Harbor {
  private rows: Tide[] = [];
  constructor(public readonly name: string, private pier?: string) {}
  static async load(name: string): Promise<Harbor> { return new Harbor(name); }
  tides(days: number): Tide[] { return this.rows; }
  async next(): Promise<Tide[]> { return this.rows; }
}
export function find(name: string): Harbor | undefined { return undefined; }
export const HARBORS = ["Husum"];
"#;

const JAVA: &str = r"package tide;
public class Harbor {
    public static final int DEPTH = 3;
    private final String name;
    private List<Tide> rows = new ArrayList<>();
    public Harbor(String name) { this.name = name; }
    public static Harbor of(String name) { return new Harbor(name); }
    public List<Tide> tides(int days) { return rows; }
    public record Tide(double height, LocalTime time) {}
}
";

const GO: &str = r"package harbor

type Tide struct {
	Height float64
}

type Harbor struct {
	Name  string
	tides []Tide
}

func Find(name string) (*Harbor, error) {
	return nil, nil
}

func (h *Harbor) Tides(days int) []Tide {
	return h.tides
}

func (h *Harbor) depth() int {
	return 3
}
";

const CSHARP: &str = r"namespace Tides;
public record Tide(double Height, TimeOnly Time);
public class Harbor(string name)
{
    private int _depth = 3;
    public string Name { get; } = name;
    public List<Tide> Rows { get; set; } = [];
    public static Harbor Of(string name) => new(name);
    public IEnumerable<Tide> Tides(int days) => Rows.Take(days);
    public async Task<Tide> LoadAsync() { return Rows[0]; }
}
";

const RUST: &str = r"pub struct Harbor {
    pub name: String,
    rows: Vec<Tide>,
}

pub struct Tide {
    pub height: f64,
}

pub enum Water {
    High,
    Low,
}

impl Harbor {
    pub const DEPTH: u32 = 3;

    pub fn new(name: &str) -> Self {
        todo!()
    }

    pub fn tides(&self, days: usize) -> &[Tide] {
        &self.rows
    }

    pub fn first(&self) -> Option<Tide> {
        None
    }

    fn sort(&mut self) {}
}
";

const KOTLIN: &str = r"data class Tide(val height: Double, val hour: Int)

class Harbor(val name: String, private val rows: List<Tide>) {
    fun tides(days: Int): List<Tide> = rows.take(days)

    companion object {
        fun of(name: String): Harbor = Harbor(name, listOf())
    }
}
";

const CPP: &str = r"#pragma once
#include <string>
#include <vector>

struct Tide {
    double height;
};

class Harbor {
    int depth = 3;

public:
    explicit Harbor(std::string name);
    static Harbor of(const std::string &name);
    const std::vector<Tide> &tides(int days) const;
    std::string name;
};
";

const SCALA: &str = r"case class Tide(height: Double, at: Instant)

class Harbor(val name: String, private val days: Int = 3) {
  private val rows: List[Tide] = Nil

  def tides(days: Int)(using order: Ordering[Tide]): List[Tide] = rows.take(days)

  def highest: Option[Tide] = rows.lastOption

  def first: Tide = rows.head
}

object Harbor {
  val Limit = 3.5
  def named(name: String): Harbor = new Harbor(name)
}

enum Water:
  case High, Low
";

const ZIG: &str = r#"const std = @import("std");

pub const Tide = struct {
    height: f64,

    const unit = "m";

    pub fn init(height: f64) Tide {
        return .{ .height = height };
    }

    pub fn isHigh(self: Tide, limit: f64) bool {
        return self.height > limit;
    }
};

pub const Water = enum { high, low };

pub fn find(name: []const u8) !?Tide {
    return null;
}

pub fn all(name: []const u8) []const Tide {
    return &.{};
}
"#;

const OBJECTIVE_C: &str = r"#import <Foundation/Foundation.h>

@interface Tide : NSObject
@property (nonatomic) double height;
@end

@interface Harbor : NSObject
@property (nonatomic, copy, readonly) NSString *name;
@property (nonatomic, strong) Tide *highest;
- (NSArray<Tide *> *)tides:(int)days;
@end

typedef NS_ENUM(NSInteger, Water) {
    WaterHigh,
    WaterLow,
};
";

const PHP: &str = r"<?php
class Harbor {
    private array $rows = [];
    public function __construct(public string $name) {}
    public static function of(string $name): Harbor { return new Harbor($name); }
    public function tides(int $days): array { return $this->rows; }
}
";

/// The files that the texts below use, by their paths.
const FILES: &[(&str, &str)] = &[
    ("Harbor.scala", SCALA),
    ("tide.zig", ZIG),
    ("Harbor.h", OBJECTIVE_C),
    ("harbor.py", PYTHON),
    ("harbor.ts", TYPESCRIPT),
    ("Harbor.java", JAVA),
    ("harbor/harbor.go", GO),
    ("Harbor.cs", CSHARP),
    ("harbor.rs", RUST),
    ("Harbor.kt", KOTLIN),
    ("harbor.hpp", CPP),
    ("Harbor.php", PHP),
];

/// A text with its cursor, the files beside it, the first names that are offered there,
/// and how many there are at least; none for exactly these.
type Case = (
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
    usize,
);

const CASES: &[Case] = &[
    (
        "main.php",
        "<?php\nfunction draw($count) {\n    cou|\n}\n",
        &[],
        &["count(Countable|array $value, int $mode = 0) int"],
        0,
    ),
    (
        "main.php",
        "<?php\n$harbor = new Harbor('a');\n$harbor.|",
        &["Harbor.php"],
        &[],
        0,
    ),
    (
        "main.py",
        "from os import getcwd\n\ngetcwd().|",
        &[],
        &[".split(sep=None, maxsplit=-1) list<str>"],
        40,
    ),
    (
        "main.rs",
        "struct Harbor {\n    first: Tide,\n}\nstruct Tide {\n    height: f64,\n}\nimpl Harbor {\n    fn first(&self) -> Harbor {\n        self.first.|\n    }\n}\n",
        &[],
        &[".height f64"],
        0,
    ),
    (
        "main.rs",
        "struct Harbor {\n    first: Tide,\n}\nstruct Tide {\n    height: f64,\n}\nimpl Harbor {\n    fn first(&self) -> Harbor {\n        self.first().|\n    }\n}\n",
        &[],
        &[".first Tide", ".first() Harbor"],
        0,
    ),
    (
        "main.py",
        "import datetime\n\ndatetime.|",
        &[],
        &[
            ".datetime(year, month, day[, hour[, minute[, second[, microsecond[,tzinfo]]]]]) datetime",
            ".date(year, month, day) date",
        ],
        5,
    ),
    (
        "main.py",
        "from datetime import datetime\n\ndatetime.now().|",
        &[],
        &[".now(tz=None) datetime"],
        20,
    ),
    (
        "main.js",
        "const colors = {\n  navy: \"#001f3f\",\n  draw(row) {},\n};\ncolors.|",
        &[],
        &[".navy string", ".draw(row)"],
        0,
    ),
    (
        "main.lua",
        "local Harbor = {}\n\nfunction Harbor.new(name)\nend\n\nfunction Harbor:tides(days)\n  self.|\nend\n",
        &[],
        &[".new(name)", ".tides(days)"],
        0,
    ),
    (
        "main.php",
        "<?php\nfunction draw(array $rows, $color = 'navy') {\n    $co|\n}\n",
        &[],
        &["color string"],
        0,
    ),
    (
        "main.py",
        "pri|",
        &[],
        &["print(*args, sep=' ', end='\\n', file=None, flush=False)"],
        1,
    ),
    (
        "main.py",
        "name = \"Husum\"\nname.|",
        &[],
        &[
            ".split(sep=None, maxsplit=-1) list<str>",
            ".rsplit(sep=None, maxsplit=-1) list<str>",
            ".join(iterable) str",
        ],
        40,
    ),
    (
        "main.py",
        "from harbor import find\n\nharbor = find(\"a\")\nharbor.|",
        &["harbor.py"],
        &[
            ".name str",
            ".pier",
            ".rows list",
            ".log TextIOWrapper",
            ".tides(days: int = 3) list[Tide]",
        ],
        0,
    ),
    (
        "main.py",
        "import harbor\n\nfor tide in harbor.find(\"a\").tides():\n    print(tide.|",
        &["harbor.py"],
        &[".height float"],
        0,
    ),
    (
        "main.py",
        "import harbor as port\n\nport.|",
        &["harbor.py"],
        &[".Tide", ".Harbor", ".find(name) Harbor"],
        0,
    ),
    (
        "main.py",
        "class Harbor:\n    def __init__(self, name: str):\n        self.name = name\n        self._rows = {}\n\n    def show(self):\n        self.|",
        &[],
        &[".name str", "._rows dict", ".show()"],
        0,
    ),
    (
        "main.py",
        "class Harbor:\n    def __init__(self):\n        self.rows = {}\n\n    def show(self):\n        self.rows.|",
        &[],
        &[".get(key, default=None) V", ".keys() Iterable<K>"],
        10,
    ),
    (
        "main.py",
        "with open(\"a\") as file:\n    file.|",
        &[],
        &[".read(size=-1) str", ".readline(size=-1) str"],
        10,
    ),
    (
        "main.py",
        "import os\nos.path.|",
        &[],
        &[".join(path, *paths) str", ".exists(path) bool"],
        16,
    ),
    (
        "main.py",
        "from pathlib import Path\nhome = Path.home() / \"a\"\nhome.|",
        &[],
        &[".exists(*, follow_symlinks=True) bool"],
        30,
    ),
    (
        "main.py",
        "rows = [1.5, 2]\nrows.pop().|",
        &[],
        &[".is_integer() bool"],
        1,
    ),
    (
        "main.py",
        "def draw(height, color=\"navy\"):\n    co|",
        &[],
        &["color str"],
        1,
    ),
    (
        "main.ts",
        "import { find } from './harbor';\nconst harbor = find('a');\nharbor?.|",
        &["harbor.ts"],
        &[
            ".name string",
            ".tides(days: number) Tide[]",
            ".next() Promise<Tide[]>",
        ],
        0,
    ),
    (
        "main.ts",
        "Harbor.|",
        &["harbor.ts"],
        &[".load(name: string) Promise<Harbor>"],
        0,
    ),
    (
        "main.ts",
        "const harbor = new Harbor('a');\nconst rows = await harbor.next();\nrows[0].|",
        &["harbor.ts"],
        &[".height number", ".time Date"],
        0,
    ),
    (
        "main.ts",
        "const names = ['a', 'b'];\nnames.|",
        &[],
        &[".length number", ".at(index) string | undefined"],
        35,
    ),
    (
        "main.ts",
        "const names = ['a', 'b'];\nnames.map((name) => name.trim()).filter(Boolean)\n  .|",
        &[],
        &[".length number"],
        35,
    ),
    (
        "main.ts",
        "const box = document.querySelector('.box');\nbox.classList.|",
        &[],
        &[
            ".add(...tokens)",
            ".remove(...tokens)",
            ".toggle(token, force?) boolean",
        ],
        5,
    ),
    (
        "main.ts",
        "const answer = await fetch('a');\nanswer.|",
        &[],
        &[".ok boolean", ".status number"],
        10,
    ),
    (
        "harbor.ts",
        "export class Harbor {\n  private rows: string[] = [];\n  constructor(private name: string) {}\n  show() {\n    this.|\n  }\n}\n",
        &[],
        &[".rows string[]", ".name string", ".show()"],
        0,
    ),
    (
        "chart.tsx",
        "export function Chart({ rows, color = \"navy\" }: Props) {\n  ro|\n}\n",
        &[],
        &["rows"],
        1,
    ),
    (
        "main.js",
        "const draw = (rows, color = \"navy\") => {\n  color.|\n};\n",
        &[],
        &[".length number"],
        25,
    ),
    (
        "main.js",
        "console.|",
        &[],
        &[".log(...values)", ".error(...values)"],
        15,
    ),
    (
        "Main.java",
        "class Main {\n    public static void main(String[] args) {\n        System.out.|\n    }\n}\n",
        &[],
        &[".println(Object)", ".print(Object)"],
        5,
    ),
    (
        "Main.java",
        "class Main {\n    void run() {\n        Harbor harbor = new Harbor(\"a\");\n        harbor.|\n    }\n}\n",
        &["Harbor.java"],
        &[".tides(int days) List<Tide>"],
        0,
    ),
    (
        "Main.java",
        "class Main {\n    void run() {\n        Harbor.|\n    }\n}\n",
        &["Harbor.java"],
        &[".DEPTH int", ".of(String name) Harbor"],
        0,
    ),
    (
        "Main.java",
        "class Main {\n    void run(Harbor harbor) {\n        for (var tide : harbor.tides(3)) {\n            tide.|\n        }\n    }\n}\n",
        &["Harbor.java"],
        &[".height double", ".time LocalTime"],
        0,
    ),
    (
        "Main.java",
        "class Main {\n    private final Map<String, Integer> counts = new HashMap<>();\n    void run() {\n        counts.|\n    }\n}\n",
        &[],
        &[".get(Object) Integer", ".put(K, V) Integer"],
        15,
    ),
    (
        "Main.java",
        "class Main {\n    void run(List<String> names) {\n        names.stream()\n            .filter(name -> !name.isEmpty())\n            .|\n    }\n}\n",
        &[],
        &[
            ".filter(Predicate<T>) Stream<String>",
            ".map(Function<T, R>) Stream<R>",
        ],
        20,
    ),
    (
        "main.kt",
        "fun main() {\n    val harbor = Harbor.of(\"a\")\n    harbor.|\n}\n",
        &["Harbor.kt"],
        &[".name String", ".tides(days: Int) List<Tide>"],
        0,
    ),
    (
        "main.kt",
        "fun main() {\n    for (tide in Harbor.of(\"a\").tides(3)) {\n        tide.|\n    }\n}\n",
        &["Harbor.kt"],
        &[".height Double", ".hour Int"],
        0,
    ),
    (
        "main.kt",
        "fun main() {\n    val names = listOf(\"a\", \"b\")\n    names.|\n}\n",
        &[],
        &[".get(index) T"],
        70,
    ),
    (
        "main.go",
        "package main\n\nfunc main() {\n\tfmt.|\n}\n",
        &[],
        &[".Append(b []byte, a ...any) []byte"],
        20,
    ),
    (
        "main.go",
        "package main\n\nimport \"tide/harbor\"\n\nfunc main() {\n\town, err := harbor.Find(\"a\")\n\town.|\n}\n",
        &["harbor/harbor.go"],
        &[".Name string", ".Tides(days int) []Tide"],
        0,
    ),
    (
        "main.go",
        "package main\n\nfunc draw(own *Harbor) {\n\tfor _, tide := range own.Tides(3) {\n\t\ttide.|\n\t}\n}\n",
        &["harbor/harbor.go"],
        &[".Height float64"],
        0,
    ),
    (
        "harbor/show.go",
        "package harbor\n\nfunc (h *Harbor) Show() {\n\th.|\n}\n",
        &["harbor/harbor.go"],
        &[
            ".Show()",
            ".Name string",
            ".tides []Tide",
            ".Tides(days int) []Tide",
            ".depth() int",
        ],
        0,
    ),
    (
        "main.go",
        "package main\n\nfunc main() {\n\tharbor.|\n}\n",
        &["harbor/harbor.go"],
        &[".Tide", ".Harbor", ".Find(name string) (*Harbor, error)"],
        0,
    ),
    (
        "Main.cs",
        "class Main\n{\n    void Run()\n    {\n        Console.|\n    }\n}\n",
        &[],
        &[
            ".WriteLine(object value)",
            ".Write(object value)",
            ".ReadLine() string",
        ],
        10,
    ),
    (
        "Main.cs",
        "class Main\n{\n    void Run()\n    {\n        var harbor = new Harbor(\"a\");\n        harbor.|\n    }\n}\n",
        &["Harbor.cs"],
        &[
            ".name string",
            ".Name string",
            ".Rows List<Tide>",
            ".Tides(int days) IEnumerable<Tide>",
            ".LoadAsync() Task<Tide>",
        ],
        0,
    ),
    (
        "Main.cs",
        "class Main\n{\n    async Task Run(Harbor harbor)\n    {\n        var tide = await harbor.LoadAsync();\n        tide.|\n    }\n}\n",
        &["Harbor.cs"],
        &[".Height double", ".Time TimeOnly"],
        0,
    ),
    (
        "Main.cs",
        "class Main\n{\n    void Run(Harbor harbor)\n    {\n        harbor.Rows.|\n    }\n}\n",
        &["Harbor.cs"],
        &[".Add(T item)"],
        60,
    ),
    (
        "main.cpp",
        "int main() {\n    std::vector<std::string> names;\n    for (const auto &name : names) {\n        name.|\n    }\n}\n",
        &[],
        &[".size() size_t", ".length() size_t"],
        25,
    ),
    (
        "main.cpp",
        "int main() {\n    Harbor harbor(\"a\");\n    harbor.|\n}\n",
        &["harbor.hpp"],
        &[
            ".tides(int days) const std::vector<Tide> &",
            ".name std::string",
        ],
        0,
    ),
    (
        "main.cpp",
        "int main() {\n    std::|\n}\n",
        &[],
        &[".cout ostream", ".cerr ostream"],
        100,
    ),
    (
        "main.c",
        "int main(void) {\n    prin|\n}\n",
        &[],
        &["printf(const char *format, ...) int"],
        1,
    ),
    (
        "main.c",
        "typedef struct {\n    double height;\n    int hour;\n} Tide;\n\nvoid draw(Tide *tide) {\n    tide->|\n}\n",
        &[],
        &[".height double", ".hour int"],
        0,
    ),
    (
        "main.php",
        "<?php\n$harbor = new Harbor('a');\n$harbor->|",
        &["Harbor.php"],
        &[".name string", ".tides(int $days) array"],
        0,
    ),
    (
        "main.php",
        "<?php\nHarbor::|",
        &["Harbor.php"],
        &[".of(string $name) Harbor"],
        0,
    ),
    (
        "Harbor.php",
        "<?php\nclass Harbor {\n    private array $rows = [];\n    public function show(): void {\n        $this->|\n    }\n}\n",
        &[],
        &[".rows array", ".show()"],
        0,
    ),
    (
        "main.swift",
        "let names = [\"a\", \"b\"]\nnames.|",
        &[],
        &[".count Int", ".isEmpty Bool", ".first String?"],
        35,
    ),
    (
        "main.rb",
        "names = ['a', 'b']\nnames.|",
        &[],
        &[".each", ".length Integer"],
        80,
    ),
    (
        "main.rb",
        "class Harbor\n  attr_reader :name\n\n  def tides(days)\n  end\nend\n\nharbor = Harbor.new\nharbor.|",
        &[],
        &[".name", ".tides(days)"],
        0,
    ),
    (
        "main.dart",
        "void main() {\n  final names = <String>[];\n  names.|\n}\n",
        &[],
        &[".add(E value)", ".addAll(Iterable<E> iterable)"],
        20,
    ),
    (
        "main.rs",
        "fn main() {\n    let harbor = Harbor::new(\"a\");\n    harbor.|\n}\n",
        &["harbor.rs"],
        &[
            ".name String",
            ".tides(days: usize) &[Tide]",
            ".first() Option<Tide>",
        ],
        0,
    ),
    (
        "main.rs",
        "fn main() {\n    Harbor::|\n}\n",
        &["harbor.rs"],
        &[
            ".DEPTH u32",
            ".new(name: &str) Self",
            ".tides(&self, days: usize) &[Tide]",
            ".first(&self) Option<Tide>",
        ],
        0,
    ),
    (
        "main.rs",
        "fn main() {\n    let water = Water::|\n}\n",
        &["harbor.rs"],
        &[".High Water", ".Low Water"],
        0,
    ),
    (
        "main.rs",
        "fn draw(harbor: &Harbor) {\n    for tide in harbor.tides(3) {\n        tide.|\n    }\n}\n",
        &["harbor.rs"],
        &[".height f64"],
        0,
    ),
    (
        "main.rs",
        "fn main() {\n    let names = vec![String::new()];\n    names.iter().|\n}\n",
        &[],
        &[".next() Option<&T>", ".map(change: F) Iterator<U>"],
        40,
    ),
    (
        "main.rs",
        "fn main() {\n    let tide = harbor.first().unwrap();\n    let harbor = Harbor::new(\"a\");\n    if let Some(tide) = harbor.first() {\n        tide.|\n    }\n}\n",
        &["harbor.rs"],
        &[".height f64"],
        0,
    ),
    (
        "main.rs",
        "fn main() {\n    let total = 3;\n    let text = \"a\".to_owned();\n    t|\n}\n",
        &[],
        &["text String", "total"],
        2,
    ),
    (
        "main.lua",
        "string.|",
        &[],
        &[".format(format, ...) string", ".len(s) number"],
        13,
    ),
    (
        "main.ps1",
        "Get-Ch|",
        &[],
        &["Get-ChildItem(-Path -Filter -File -Directory -FollowSymlink -System)"],
        0,
    ),
    (
        "main.scala",
        "@main def run(): Unit =\n  val harbor = Harbor.named(\"Husum\")\n  harbor.|\n",
        &["Harbor.scala"],
        &[
            ".name String",
            ".tides(days: Int) List[Tide]",
            ".highest Option[Tide]",
            ".first Tide",
        ],
        0,
    ),
    (
        "main.scala",
        "val limit = Harbor.|\n",
        &["Harbor.scala"],
        &[".Limit", ".named(name: String) Harbor"],
        0,
    ),
    (
        "main.scala",
        "def draw(harbor: Harbor): Unit =\n  for {\n    tide <- harbor.tides(3)\n  } tide.|\n",
        &["Harbor.scala"],
        &[".height Double", ".at Instant"],
        0,
    ),
    (
        "main.scala",
        "def draw(harbor: Harbor): Unit =\n  harbor.first.|\n",
        &["Harbor.scala"],
        &[".height Double", ".at Instant"],
        0,
    ),
    (
        "main.scala",
        "val water = Water.|\n",
        &["Harbor.scala"],
        &[".High Water", ".Low Water"],
        0,
    ),
    (
        "main.zig",
        "test \"a tide\" {\n    const tide = Tide.init(3.2);\n    tide.|\n}\n",
        &["tide.zig"],
        &[".height f64", ".isHigh(limit: f64) bool"],
        0,
    ),
    (
        "main.zig",
        "const tide = Tide.|\n",
        &["tide.zig"],
        &[
            ".unit",
            ".init(height: f64) Tide",
            ".isHigh(self: Tide, limit: f64) bool",
        ],
        0,
    ),
    (
        "main.zig",
        "fn draw() void {\n    for (all(\"a\"), 0..) |*tide, index| {\n        tide.|\n    }\n}\n",
        &["tide.zig"],
        &[".height f64", ".isHigh(limit: f64) bool"],
        0,
    ),
    (
        "main.zig",
        "fn draw() !void {\n    if (try find(\"a\")) |tide| {\n        tide.|\n    }\n}\n",
        &["tide.zig"],
        &[".height f64", ".isHigh(limit: f64) bool"],
        0,
    ),
    (
        "main.zig",
        "const water = Water.|\n",
        &["tide.zig"],
        &[".high Water", ".low Water"],
        0,
    ),
    (
        "main.m",
        "void draw(Harbor *harbor) {\n    harbor.highest.|\n}\n",
        &["Harbor.h"],
        &[".height double"],
        0,
    ),
    (
        "main.m",
        "@implementation Harbor {\n    int _count;\n}\n\n- (void)draw:(Tide *)tide {\n    self.|\n}\n@end\n",
        &["Harbor.h"],
        &["._count int", ".name NSString *", ".highest Tide *"],
        0,
    ),
    (
        "main.m",
        "@implementation Harbor\n- (void)draw:(Tide *)tide deep:(int)count {\n    tide.|\n}\n@end\n",
        &["Harbor.h"],
        &[".height double"],
        0,
    ),
    (
        "main.m",
        "int main(void) {\n    int water = Wat|\n}\n",
        &["Harbor.h"],
        &["Water", "WaterHigh Water", "WaterLow Water"],
        0,
    ),
    (
        "main.c",
        "enum water { HIGH, LOW };\ntypedef enum { OPEN, SHUT } State;\ntypedef enum {\n    ODD,\n} Kind;\n\nint main(void) {\n    HI|\n}\n",
        &[],
        &["HIGH water"],
        0,
    ),
    (
        "main.c",
        "typedef enum { OPEN, SHUT } State;\n\nint main(void) {\n    SHU|\n}\n",
        &[],
        &["SHUT State"],
        1,
    ),
    (
        "main.c",
        "typedef enum {\n    ODD,\n    EVEN = 3,\n} Kind;\n\nint main(void) {\n    EVE|\n}\n",
        &[],
        &["EVEN Kind"],
        1,
    ),
    (
        "main.cpp",
        "class Harbor {\npublic:\n    enum Water { High, Low };\n    enum class Side { Left };\n};\n\nint main() {\n    Harbor::|\n}\n",
        &[],
        &[".High Water", ".Low Water"],
        0,
    ),
    ("run.sh", "gre|", &[], &["grep(options pattern file…)"], 1),
];

#[test]
fn each_language_offers_what_belongs_there() {
    let mut wrong = Vec::new();
    for (name, text, beside, first, least) in CASES {
        let beside = { beside.iter() }.map(|path| {
            let own = FILES.iter().find(|(known, _)| known == path);
            *own.expect("a file")
        });
        let files: Vec<(&str, &str)> = std::iter::once((*name, *text)).chain(beside).collect();
        let found = offered(&files);
        let is_right = if *least == 0 {
            found == *first
        } else {
            found.len() >= *least
                && found.starts_with(&first.iter().map(ToString::to_string).collect::<Vec<_>>())
        };
        if !is_right {
            let some: Vec<&String> = found.iter().take(first.len().max(6)).collect();
            wrong.push(format!(
                "{name}: {text}\n  {} names: {some:?}\n  not {first:?}",
                found.len()
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Of several functions with one name the first one says what a call gives, and one of the type
/// itself goes before one of the type below it.
#[test]
fn the_first_of_several_functions_with_one_name_counts() {
    const QUAY: &str = r"class Tide {
    int height;
}
class Boat {
    int crew;
}
class Pier {
    Boat take(String name, int more) { return null; }
}
class Quay extends Pier {
    Tide take(int day) { return null; }
    Boat take(String name) { return null; }
}
";
    let text = "class Main {\n    void run(Quay quay) {\n        quay.take(1).|\n    }\n}\n";
    let offered = |quay: &str| offered(&[("Main.java", text), ("Quay.java", quay)]);
    assert_eq!(offered(QUAY), [".height int"]);
    let other = QUAY.replace("    Tide take(int day) { return null; }\n", "");
    assert_eq!(offered(&other), [".crew int"]);
}

/// The ways to call the function in whose brackets `text` ends, each with what is typed
/// in brackets.
fn called(name: &str, text: &str) -> Vec<String> {
    let language = Language::detect(Path::new(name), "");
    let call = open_call(text).expect("a call");
    let place = Place {
        is_member: false,
        text: Rope::from(text),
        outer: language,
        language,
        start: call.bracket,
        typed: String::new(),
        path: None,
    };
    let around = Around {
        limits: Limits::default(),
        beside: &[],
        index: None,
    };
    let row = |way: Way| {
        let typed = way.place_in(&call);
        let takes = way.takes.iter().enumerate().map(|(at, own)| {
            if typed == Some(at) {
                format!("[{own}]")
            } else {
                own.clone()
            }
        });
        let takes = takes.collect::<Vec<_>>().join(", ");
        format!("{}({takes}) {}", way.name, way.gives)
            .trim_end()
            .to_owned()
    };
    ways(&place, &around).into_iter().map(row).collect()
}

#[test]
fn a_call_knows_which_of_the_things_is_typed() {
    let python = "class Harbor:\n    def __init__(self, name: str, pier=None):\n        pass\n\n    def tides(self, days: int, /, deep=True, *, sort=None):\n        pass\n\ndef draw(first, *rows, color=\"navy\"):\n    pass\n\n";
    let rust = "struct Harbor;\nimpl Harbor {\n    fn new(name: &str) -> Self { todo!() }\n    fn tides(&self, days: usize, deep: bool) -> u32 { 3 }\n}\nfn main() {\n    let harbor = Harbor::new(\"a\");\n    ";
    for (name, before, typed, expected) in [
        (
            "a.py",
            python,
            "Harbor(",
            vec!["Harbor([name: str], pier=None)"],
        ),
        (
            "a.py",
            python,
            "Harbor(\"a\", pi",
            vec!["Harbor(name: str, [pier=None])"],
        ),
        (
            "a.py",
            python,
            "Harbor(pier=3",
            vec!["Harbor(name: str, [pier=None])"],
        ),
        (
            "a.py",
            python,
            "Harbor(\"a\").tides(3, ",
            vec!["tides(days: int, /, [deep=True], *, sort=None)"],
        ),
        (
            "a.py",
            python,
            "Harbor(\"a\").tides(3, True, ",
            vec!["tides(days: int, /, deep=True, *, sort=None)"],
        ),
        (
            "a.py",
            python,
            "Harbor(\"a\").tides(3, sort=",
            vec!["tides(days: int, /, deep=True, *, [sort=None])"],
        ),
        // What a type defines anew hides what it is built on.
        (
            "a.py",
            "class Place:\n    def tides(self, days):\n        pass\n\nclass Harbor(Place):\n    def tides(self, days, deep):\n        pass\n\n",
            "Harbor().tides(1, ",
            vec!["tides(days, [deep])"],
        ),
        // What takes many things takes all that follow.
        (
            "a.py",
            python,
            "draw(1, 2, 3, ",
            vec!["draw(first, [*rows], color=\"navy\")"],
        ),
        (
            "a.rs",
            rust,
            "harbor.tides(3, ",
            vec!["tides(days: usize, [deep: bool]) u32"],
        ),
        ("a.rs", rust, "Harbor::new(", vec!["new([name: &str]) Self"]),
        (
            "a.rs",
            rust,
            "println!(\"a\", 3, ",
            vec!["println!(format, [\u{2026}])"],
        ),
        ("a.rs", rust, "nobody(", vec![]),
        (
            "a.rs",
            "struct Harbor;\nimpl Harbor {\n    fn init(name: &str) -> Self { todo!() }\n}\n\n",
            "Harbor::init(",
            vec!["init([name: &str]) Self"],
        ),
        ("a.zig", ZIG, "Tide.init(", vec!["init([height: f64]) Tide"]),
        (
            "a.scala",
            SCALA,
            "Harbor.named(",
            vec!["named([name: String]) Harbor"],
        ),
        (
            "a.py",
            "from math import sqrt\n\n",
            "sqrt(",
            vec!["sqrt([x]) float"],
        ),
        (
            "a.go",
            "package main\n\nfunc main() {\n\t",
            "fmt.Println(1, 2, ",
            vec!["Println([a ...any]) (n int, err error)"],
        ),
        (
            "a.ts",
            "class Harbor { constructor(readonly name: string, days = 3) {} }\n",
            "new Harbor(\"a\", ",
            vec!["Harbor(readonly name: string, [days = 3])"],
        ),
        (
            "A.java",
            "class A {\n    void run(StringBuilder text) {\n        ",
            "text.insert(3, ",
            vec![
                "insert(int, [CharSequence]) StringBuilder",
                "insert(int, [Object]) StringBuilder",
                "insert(int, [String]) StringBuilder",
            ],
        ),
        (
            "a.swift",
            "struct Harbor { init(name: String, days: Int) {} }\n",
            "Harbor(name: \"a\", days: ",
            vec!["Harbor(name: String, [days: Int])"],
        ),
    ] {
        assert_eq!(
            called(name, &format!("{before}{typed}")),
            expected,
            "{typed}"
        );
    }
}

/// All that is done with `text` in `language` where somebody types at byte `at`.
fn asked(text: &str, language: Language, at: usize) {
    let signs = language.definition().name_signs();
    let before = &text[..at];
    let typed = before.rsplit(|own| !crate::completing::is_in_name(own, signs));
    let typed = typed.into_iter().next().unwrap_or_default().to_owned();
    let start = at - typed.len();
    let rope = Rope::from(text);
    let beside = [Beside {
        path: Some("other".into()),
        language,
        names: defined_in(&rope, language, Limits::default()),
    }];
    let around = Around {
        limits: Limits::default(),
        beside: &beside,
        index: None,
    };
    let mut place = Place {
        is_member: crate::completing::leads_to_member(&before[..start]),
        text: rope,
        language,
        start,
        typed,
        outer: language,
        path: None,
    };
    offers(&place, &around);
    if let Some(call) = open_call(before) {
        place.start = call.bracket;
        for way in ways(&place, &around) {
            way.place_in(&call);
        }
    }
}

#[test]
fn no_text_breaks_what_reads_it() {
    let parts = [
        "class ",
        "struct ",
        "enum ",
        "impl ",
        "fn ",
        "def ",
        "func ",
        "function ",
        "const ",
        "let ",
        "var ",
        "val ",
        "type ",
        "typedef ",
        "interface ",
        "@interface ",
        "@property ",
        "@end",
        "object ",
        "case ",
        "for ",
        "if ",
        "return ",
        "self",
        "this",
        "$",
        "@",
        "#",
        "~",
        "a",
        "B",
        "ß",
        "日",
        "é",
        "_",
        "3",
        "0.5",
        "\"",
        "'",
        "`",
        "(",
        ")",
        "[",
        "]",
        "{",
        "}",
        "<",
        ">",
        ".",
        "..",
        "::",
        ":",
        ";",
        ",",
        "=",
        "=>",
        "->",
        "<-",
        ":=",
        "?",
        "!",
        "|",
        "&",
        "*",
        "\\",
        "/",
        "//",
        "/*",
        "*/",
        "-",
        "+",
        " ",
        " ",
        " ",
        "    ",
        "\t",
        "\n",
        "\n",
        "\n",
        "import ",
        "from ",
        " as ",
        "await ",
        "NS_ENUM(",
        "template",
        "operator",
        "macro_rules! ",
    ];
    let seed = std::env::var("SEED")
        .ok()
        .and_then(|own| own.parse().ok())
        .unwrap_or(0x00C0_DE25);
    let rounds = std::env::var("ROUNDS")
        .ok()
        .and_then(|own| own.parse().ok())
        .unwrap_or(800);
    let mut random = crate::testing::Random(seed);
    for round in 0..rounds {
        let text: String = (0..random.below(40)).map(|_| random.pick(&parts)).collect();
        let places: Vec<usize> = (0..=text.len())
            .filter(|at| text.is_char_boundary(*at))
            .collect();
        for language in crate::lang::BUILT_IN {
            // Each language gets a part of the texts, and the ones that have names all.
            if has_names(language) || round % 8 == 0 {
                asked(&text, language, random.pick(&places));
            }
        }
    }
}

#[test]
fn code_with_a_piece_missing_breaks_nothing() {
    let rounds = std::env::var("ROUNDS")
        .ok()
        .and_then(|own| own.parse().ok());
    let mut random = crate::testing::Random(0x0C07_0000_0001);
    for _ in 0..rounds.unwrap_or(40) {
        for (name, text) in FILES {
            let mut place = || {
                let at = random.below(text.len());
                text.ceil_char_boundary(at)
            };
            let (one, other) = (place(), place());
            let end = other.clamp(one, text.floor_char_boundary(one + 40));
            let left = format!("{}{}", &text[..one], &text[end..]);
            let at = left.floor_char_boundary(place().min(left.len()));
            let language = Language::detect(Path::new(name), "");
            asked(&left, language, at);
            asked(&left, language, one);
        }
    }
}

/// A file in the folder can be made to take the stack or the processor.
#[test]
fn a_text_that_was_made_for_it_takes_neither_the_stack_nor_the_time() {
    let many = |part: &str, count: usize| part.repeat(count);
    let numbered = |part: fn(usize) -> String, count| (0..count).map(part).collect::<String>();
    for (name, text) in [
        ("a.rs", format!("impl {}\n\nfn a() {{ b", many("(", 19_000))),
        (
            "a.rs",
            format!(
                "struct A {{ a: {} }}\nfn a(b: A) {{ b.a.",
                many("A<", 9_000)
            ),
        ),
        (
            "a.zig",
            format!("fn a() {} {{\n}}\nfn b() void {{ a().", many("X!", 9_000)),
        ),
        ("a.ts", format!("const a: {}\na.", many("[", 19_000))),
        (
            "a.py",
            format!("class A:\n    a: A\n\nx = A(){}\nx.", many(".a", 9_000)),
        ),
        ("a.js", format!("const a = {}\na.", many("a(", 9_000))),
        ("a.js", format!("{}a.", many("{", 19_000))),
        (
            "a.js",
            format!("{}a.", many("var a={b:c(d,[1,\"x\"])};", 700)),
        ),
        (
            "a.java",
            format!("class A {{ void a({}) {{}} }}\n", many("a<b> c, ", 2_400)),
        ),
        (
            "a.py",
            numbered(
                |own| format!("class A{own}(A{}, A{}):\n    a = 1\n", own + 1, own + 2),
                300,
            ) + "A0().",
        ),
        // A type with as many fields as a file can have, and values with many steps each.
        (
            "a.py",
            format!(
                "class A:\n    a: A\n{}\n{}x",
                numbered(|own| format!("    a{own}: A\n"), 15_000),
                numbered(|own| format!("x{own} = A(){}\n", ".a".repeat(50)), 400),
            ),
        ),
        // One name that all of them have, and as many functions that are the same.
        (
            "a.ts",
            format!(
                "{}{}x.a.a.a.a.",
                numbered(
                    |own| format!("class A{own} {{\n  a: A{};\n}}\n", own + 1),
                    4_000
                ),
                "function b(a: A0) {}\nlet x: A0;\n",
            ),
        ),
        (
            "a.java",
            format!(
                "class A {{\n{}}}\nA.b(",
                numbered(|own| format!("  A b(int a{own}) {{}}\n"), 9_000)
            ),
        ),
    ] {
        asked(&text, Language::detect(Path::new(name), ""), text.len());
    }
}

#[test]
fn values_that_lead_to_each_other_are_followed_only_so_far() {
    // Each value goes through the next one again and again.
    let text = |times: usize| {
        let value = |own: usize| format!(".v{}", own + 1).repeat(times);
        let fields = (0..3).map(|own| format!("    v{own} = A(){}\n", value(own)));
        let fields: String = fields.collect();
        format!("class A:\n{fields}    v3 = A()\n\nA().v0.|")
    };
    let known = |times| {
        let found = offered(&[("a.py", &text(times))]);
        found.first().is_some_and(|first| first.starts_with('.'))
    };
    assert!(known(1) && known(4));
    assert!(!known(12));
    // So are the steps of one value.
    let chain = |steps: usize| format!("class A:\n    a: A\n\nA(){}.|", ".a".repeat(steps));
    let has_steps = |steps| !offered(&[("a.py", &chain(steps))]).is_empty();
    assert!(has_steps(50));
    assert!(!has_steps(80));
}

#[test]
#[ignore = "measures a folder"]
fn offers_in_a_folder() {
    let root = std::path::PathBuf::from(std::env::var("FOLDER").expect("a folder"));
    let file = root.join(std::env::var("FILE").expect("a file"));
    let language = Language::detect(&file, "");
    let begun = std::time::Instant::now();
    let index = Index::of(&root, language, None);
    let count: usize = index.files(&[]).map(|(_, names)| names.len()).sum();
    println!("{count} names in {:?}", begun.elapsed());
    let text = std::fs::read_to_string(&file).expect("a text");
    for typed in std::env::var("TYPED").expect("letters").split(' ') {
        let whole = format!(
            "{text}\n{}\n\t{typed}",
            std::env::var("HEAD").unwrap_or_default()
        );
        let letters = typed
            .rsplit(['.', ':', '('])
            .next()
            .unwrap_or_default()
            .to_owned();
        let place = Place {
            is_member: letters.len() < typed.len(),
            text: Rope::from(whole.as_str()),
            language,
            start: whole.len() - letters.len(),
            typed: letters,
            outer: language,
            path: Some(file.clone()),
        };
        let around = Around {
            limits: Limits::default(),
            beside: &[],
            index: Some(&index),
        };
        let begun = std::time::Instant::now();
        let found = offers(&place, &around);
        println!(
            "{typed}: {:?} members, {} names, {:?}",
            found.members.map(|all| all.len()),
            found.names.len(),
            begun.elapsed()
        );
    }
}
