"""The benchmarks: which operation, on numbers of how many bits.

Plimsoll and the judge make the operands themselves, both in the same way from the name and the
size. Once a benchmark is committed it is never changed or removed. New ones may be added.
"""

from typing import NamedTuple


class Benchmark(NamedTuple):
    """One line of the table."""

    group: str
    area: str
    name: str
    bits: int

    def __str__(self) -> str:
        """The name to choose it by."""
        return f"{self.name}-{self.bits}"


SIZES = [53, 113, 256, 1024, 4096, 65_536, 1_000_000]
GROUND = "ground"

# Group, area, sizes, and names. Those that begin with `call_` are calls from Python, where gmpy2
# is the judge. `call_numpy` takes an array of 100,000 doubles.
TABLE: list[tuple[str, str, list[int], list[str]]] = [
    (GROUND, "add and subtract", SIZES, ["add", "sub"]),
    (GROUND, "multiply", SIZES, ["mul", "sqr"]),
    (GROUND, "divide", SIZES, ["div"]),
    (GROUND, "roots", SIZES, ["sqrt", "rec_sqrt"]),
    (GROUND, "fused multiply-add", SIZES, ["fma"]),
    (GROUND, "lists of 1,000", [53, 256, 1024], ["list_add", "list_mul", "sum", "dot"]),
    (GROUND, "decimal text", [53, 1024, 65_536, 1_000_000], ["to_decimal", "from_decimal"]),
    (GROUND, "whole numbers", [53, 1024], ["from_integer", "to_integer", "to_whole"]),
    (GROUND, "fractions", [53, 1024], ["from_fraction", "to_fraction"]),
    (GROUND, "doubles", [53, 1024], ["from_double", "to_double"]),
    (GROUND, "compare", [53, 1024], ["compare"]),
    (
        GROUND,
        "calls from Python",
        [53, 1000],
        ["call_add", "call_mul", "call_div", "call_compare", "call_from_float", "call_to_text"],
    ),
    (GROUND, "NumPy arrays", [53], ["call_numpy_in", "call_numpy_out"]),
]

BENCHMARKS = [
    Benchmark(group, area, name, bits)
    for group, area, sizes, names in TABLE
    for name in names
    for bits in sizes
]
# Products of these sizes are where GMP's machine code sets the pace.
MIDDLE = {"mul", "sqr", "div", "sqrt", "rec_sqrt", "fma"}


def is_middle(benchmark: Benchmark) -> bool:
    """Whether the time is mostly that of one product of 16 to 1,024 digits."""
    return benchmark.name in MIDDLE and 1024 <= benchmark.bits <= 65_536
