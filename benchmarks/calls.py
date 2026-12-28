"""Times calls from Python, with gmpy2 or with Plimsoll: calls.py NAME BITS SECONDS gmpy2|plimsoll.

It prints the same line as the programs do: the best time, the peak memory, and the answer. The way
to measure comes from Sorrel, benchmarks/calls.py (Alexios Angel, 2026, LGPL-3.0-or-later).
"""

import argparse
import hashlib
import importlib
import random
import timeit
from fractions import Fraction
from pathlib import Path
from typing import Any

import numpy as np

COUNT = 100_000


class Gmpy2:
    """The same objects in gmpy2."""

    def __init__(self, bits: int) -> None:
        """Load the package, and set the precision for the whole program."""
        self.gmpy2: Any = importlib.import_module("gmpy2")
        self.gmpy2.get_context().precision = bits
        self.number = self.gmpy2.mpfr

    def fraction(self, value: Fraction) -> object:
        """A number from a fraction."""
        return self.number(self.gmpy2.mpq(value))

    def from_numpy(self, array: np.ndarray) -> object:
        """Numbers from an array. The loop runs in C."""
        return list(map(self.number, array.tolist()))

    def to_numpy(self, numbers: object) -> np.ndarray:
        """An array of doubles."""
        return np.array(numbers, dtype=float)


class Plimsoll:
    """The same objects in Plimsoll."""

    def __init__(self, bits: int) -> None:
        """Load the package, and make a context."""
        plimsoll: Any = importlib.import_module("plimsoll")
        self.number = plimsoll.Context(prec=bits).mpf
        self.fraction = self.number
        self.from_numpy = self.number

    def to_numpy(self, numbers: object) -> np.ndarray:
        """An array of doubles."""
        return np.asarray(numbers, dtype=float)


def prepare(library: Any, name: str, bits: int) -> tuple[str, dict[str, Any]]:  # noqa: ANN401
    """The statement to time, and the values that it uses."""
    source = random.Random(f"{name} {bits}")
    one = 1 << (bits - 1)
    a, b = (library.fraction(Fraction(one + source.randrange(one), one)) for _ in range(2))
    array = np.array([source.random() for _ in range(COUNT)])
    values = {"a": a, "b": b, "x": source.random(), "number": library.number}
    if name == "call_numpy_in":
        return "read(array)", {"read": library.from_numpy, "array": array}
    if name == "call_numpy_out":
        return "write(v)", {"write": library.to_numpy, "v": library.from_numpy(array)}
    statements = {
        "call_add": "a + b",
        "call_mul": "a * b",
        "call_div": "a / b",
        "call_compare": "a < b",
        "call_from_float": "number(x)",
        "call_to_text": "str(a)",
    }
    return statements[name], values


def answer(name: str, value: Any, values: dict[str, Any]) -> str:  # noqa: ANN401
    """The value as text that doesn't depend on the library."""
    if name == "call_to_text":
        # The texts may differ in length. Each has to give the same number back.
        return str(values["number"](value) == values["a"])
    if name == "call_compare":
        return str(value)
    if name.startswith("call_numpy"):
        array = np.array([float(x) for x in value])
        return hashlib.sha256(array.tobytes()).hexdigest()[:16]
    ratio = tuple(map(int, value.as_integer_ratio()))
    return hashlib.sha256(repr(ratio).encode()).hexdigest()[:16]


def peak_memory() -> int:
    """The most memory that this process has used since it was told to forget the peak, in KiB."""
    status = Path("/proc/self/status").read_text()
    return int(status.split("VmHWM:")[1].split()[0])


def best_time(timer: timeit.Timer, seconds: float) -> float:
    """Repeat the call until the time is used up. Short calls are timed in groups."""
    group, best, spent = 1, float("inf"), 0.0
    while spent < seconds or best == float("inf"):
        taken = timer.timeit(group)
        spent += taken
        if taken < 2e-4:
            group *= 2
        else:
            best = min(best, taken / group)
    return best


def main() -> None:
    """Time the call, and print the line."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("name")
    parser.add_argument("bits", type=int)
    parser.add_argument("seconds", type=float)
    parser.add_argument("library", choices=["gmpy2", "plimsoll"])
    options = parser.parse_args()
    library = (Gmpy2 if options.library == "gmpy2" else Plimsoll)(options.bits)
    statement, values = prepare(library, options.name, options.bits)
    timer = timeit.Timer(statement, globals=values)
    Path("/proc/self/clear_refs").write_text("5")
    best = best_time(timer, options.seconds)
    memory = peak_memory()
    print(f"{best:.9e} {memory} {answer(options.name, eval(statement, values), values)}")


if __name__ == "__main__":
    main()
