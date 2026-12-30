#!/usr/bin/env python3
"""A made-up module.

It has {braces} that are no code, and a \t tab.
"""
from __future__ import annotations

import os.path as path
from collections.abc import (
    Iterable,
)

MAX_SIZE: int = 1_000
RATIO = .5e-3 + 0x1F + 3j


@dataclass(frozen=True)
class Point(Base, metaclass=Meta):
    x: float = 0.0
    name: str = 'it\'s'

    @property
    def length(self) -> float:
        # The square root.
        return (self.x ** 2 + self.y ** 2) ** 0.5

    async def fetch(self, url: str, *, timeout=None) -> bytes:
        async with self.session.get(url) as response:
            return await response.read()


def show(items: Iterable[Point], sep=", ") -> None:
    for index, item in enumerate(items):
        print(f"{index:>3}: {item.name!r} {{x}} {item.x + 1:.2f}", end="\n")
        print(f'{", ".join(str(i) for i in items)}')
    raw = r"\d+\s*" + rb'\x00' + rf"{path}\n"
    match raw:
        case "a" | "b":
            pass
        case [first, *_]:
            match = first
        case _:
            raise ValueError(raw) from None
    return lambda x: x if not x else None


text = f"""
  {MAX_SIZE}
""" "\N{BULLET} \u00e9"
long = "one \
two"
