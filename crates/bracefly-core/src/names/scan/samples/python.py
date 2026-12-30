import os

LIMIT = 3
names: dict[str, int] = {}


@dataclass(frozen=True, order=True)
class Tide(Water, metaclass=Meta):
    """A class Tide: in words."""
    height: float
    hour: int = 0

    def __init__(self, height, hour=0, *rest, **more) -> None:
        self.height, self.hour = height, hour
        self._shut = True
        local = 3

    @property
    async def is_high(
        self,
        above: float = 3.5,
    ) -> bool:
        def inner(a): ...
        return self.height > above


def draw(rows, *, color="navy"): return rows


class Harbor:
    @staticmethod
    def of(name):
        if name:
            return None
        return Harbor(name)

    @classmethod
    def none(cls):
        return cls()

    @property
    def first(self):
        return self.rows[0]

    @first.setter
    def first(self, own):
        self.rows[0] = own

    def add(self, tide):
        self.rows.append(tide)
        return self


def find(name):
    return Harbor(name)
