"""Makes the lists of the standard libraries that the languages installed here tell themselves: those of Python, Java, C#,
Go, PHP and PowerShell. Which names a list has stands in the text files beside this script; what each of them takes and gives comes
from the language, so that nothing in a list is made up. The other lists are written by hand.

    python make.py [python] [java] [csharp] [go] [php] [powershell]

It needs Python 3.13, a JDK, the .NET SDK 10, Go and PHP 8.3 or newer ones in the search path. A name that a language
does not have is told and left out.
"""
import importlib
import inspect
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
TITLES = {"python": "Python", "java": "Java", "csharp": "C#", "go": "Go", "php": "PHP", "powershell": "PowerShell"}


def asked(name):
    """The lines of the file with the names for a list."""
    with open(os.path.join(HERE, name + ".txt"), encoding="utf-8") as file:
        return [line for line in file.read().split("\n") if line and not line.startswith("#")]


def run(*command):
    done = subprocess.run(command, cwd=HERE, capture_output=True, text=True, encoding="utf-8", errors="replace")
    if done.stderr.strip():
        print(done.stderr.strip(), file=sys.stderr)
    return done.stdout.replace("\r\n", "\n").rstrip("\n").split("\n")


def python():
    """Python tells what its functions take; what they give stands beside their names."""
    def taken(own, is_member):
        try:
            text = str(inspect.signature(own))
        except (TypeError, ValueError):
            # Its oldest functions say it in the first line of their description.
            text = re.match(r"\w+(\(.*?\))", (own.__doc__ or "").split("\n")[0])
            text = text.group(1) if text else "()"
        text = re.sub(r" -> .*$", "", text)
        text = re.sub(r"<[^>]*>|9223372036854775807", "…", text)
        parts = [part.strip() for part in text[1:-1].split(", ")] if text != "()" else []
        parts = [part for part in parts if part not in ("/", "")]
        if is_member and parts and parts[0] in ("self", "$self", "cls", "$cls"):
            parts = parts[1:]
        return "(" + ", ".join(parts) + ")"

    def line(holder, word, indent):
        # Some do not even say what they take.
        name, _, rest = word.partition("(")
        if rest:
            own, _, gives = rest.rpartition("):")
            own, gives = (own, gives) if own else (rest.rstrip(")"), "")
            return f"{indent}{name}({own.replace(',', ', ')}) {gives}".rstrip()
        name, _, gives = word.partition(":")
        own = getattr(holder, name, None)
        if own is None and not hasattr(holder, name):
            values = ("name", "stem", "suffix", "parent", "maxlen", "rowcount", "lastrowid", "daemon", "row_factory", "default_factory")
            if name not in values:
                print("Python has no", getattr(holder, "__name__", holder), name, file=sys.stderr)
                return None
        is_value = not callable(own) or isinstance(own, property)
        if isinstance(own, type) and not gives:
            gives = name
        text = name if is_value else name + taken(own, isinstance(holder, type))
        return f"{indent}{text} {gives}".rstrip()

    found = ['type "": str', "type 0: int", "type 0.5: float", "type []<T>: list<T>", "type {}<K, V>: dict<K, V>"]
    for words in asked("python"):
        kind, *names = words.split(" ")
        if kind == "builtins":
            found += [line(__builtins__, name, "") for name in names]
        elif kind == "errors":
            found.append("type BaseException")
            found.append("  args tuple")
            for name in names[1:]:
                found.append(f"type {name}: {getattr(__builtins__, name).__base__.__name__}")
        else:
            head, *members = names
            head, _, real = head.partition("=")
            real, _, base = real.partition(":")
            if kind == "module":
                holder = importlib.import_module(head)
            else:
                path = real or re.sub(r"<.*", "", head)
                module, _, own = path.rpartition(".")
                holder = getattr(importlib.import_module(module) if module else __builtins__, own)
            found.append(f"{kind} {head}" + (f": {base}" if base else ""))
            found += [line(holder, name, "  ") for name in members]
    return [one for one in found if one]


def java():
    return ['type "": String', "type 0: int", "type 0.5: double", "type []<T>", "  length int"] + run("java", "Names.java", "java.txt")


def csharp():
    return ['type "": string', "type 0: int", "type 0.5: double", "type []<T>: Array, IEnumerable<T>"] + run("dotnet", "run", "Names.cs", "csharp.txt")


def go():
    """The documentation of Go has a line for each name."""
    found = ['type "": string', "type 0: int", "type 0.5: float64", "type string", "type error", "  Error() string"]
    found += ["len(v Type) int", "cap(v Type) int", "append(slice []T, elems ...T) []T", "make(t Type, size ...int) Type", "new(T) *T",
              "copy(dst, src []T) int", "delete(m map[K]V, key K)", "close(c chan T)", "panic(v any)", "recover() any", "min(x T, y ...T) T",
              "max(x T, y ...T) T", "clear(t T)", "print(args ...Type)", "println(args ...Type)"]
    members = []
    for words in asked("go"):
        package, *types = words.split(" ")
        found.append("module " + package.rpartition("/")[2])
        for line in run("go", "doc", "-short", package):
            line = line.strip()
            function = re.match(r"func (\w+)(?:\[.*?\])?(\(.*)$", line)
            kind = re.match(r"type (\w+)", line)
            value = re.match(r"(?:const|var) (\w+)(?: (\w+))? ?=", line)
            if function:
                found.append(f"  {function[1]}{function[2]}")
            elif value and value[1][0].isupper():
                found.append(f"  {value[1]} {value[2] or ''}".rstrip())
            elif kind:
                members.append(f"type {kind[1]}")
        for name in types:
            members.append(f"type {name}")
            is_open = False
            for line in run("go", "doc", f"{package}.{name}"):
                function = re.match(r"func \(\w+ \*?" + name + r"(?:\[.*?\])?\) (\w+)(\(.*)$", line)
                if re.match(r"type \w+(\[.*\])? (struct|interface) \{$", line):
                    is_open = True
                elif line.startswith("}"):
                    is_open = False
                elif function:
                    members.append(f"  {function[1]}{function[2]}")
                elif is_open:
                    field = re.match(r"\t([A-Z]\w*)(\(.*|(?:, \w+)* [^/]+)", line)
                    if field and "//" not in field[2]:
                        members.append(f"  {field[1]}{field[2].rstrip()}")
    # A type that has members is named once.
    held = {one for one, after in zip(members, members[1:]) if one.startswith("type ") and after.startswith("  ")}
    seen, kept = set(), []
    for one, after in zip(members, members[1:] + [""]):
        if one.startswith("type "):
            if (one in held and not after.startswith("  ")) or one in seen:
                continue
            seen.add(one)
        kept.append(one)
    # Two types with one letter get a second one, which reads better than a number.
    letters = re.compile(r"(?:(?<=[(\w,] )|(?<=\())([A-Z])([12])\b")
    named = lambda line: letters.sub(lambda own: own[1] + "ab"[int(own[2]) - 1], line)
    return [named(line) for line in found + kept]


def php():
    return ['type "": string', "type string"] + run("php", "names.php", "php.txt")


def powershell():
    return run("powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "names.ps1", "powershell.txt")


if __name__ == "__main__":
    for name in sys.argv[1:] or TITLES:
        lines = [f"// The library of {TITLES[name]}, made by make/make.py."] + globals()[name]()
        with open(os.path.join(HERE, "..", name + ".txt"), "w", encoding="utf-8", newline="\n") as file:
            file.write("\n".join(lines) + "\n")
        print(name, len(lines), "lines", sum(len(line) + 1 for line in lines), "bytes")
