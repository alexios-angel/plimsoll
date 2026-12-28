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
# Most elementary functions, and what is added for the most common ones.
FEW = [53, 256, 4096, 65_536]
MORE = [113, 1024, 1_000_000]
GROUND = "ground"
ELEMENTARY = "elementary"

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
    (
        ELEMENTARY,
        "exponentials",
        FEW,
        ["exp", "expm1", "exp2", "exp2m1", "exp10", "exp10m1"],
    ),
    (ELEMENTARY, "logarithms", FEW, ["log", "log1p", "log2", "log2p1", "log10", "log10p1"]),
    (
        ELEMENTARY,
        "powers and other roots",
        FEW,
        ["pow", "powr", "pow_si", "rootn_ui", "cbrt", "compound_si"],
    ),
    (
        ELEMENTARY,
        "trigonometric",
        FEW,
        [
            *("sin", "cos", "tan", "sin_cos", "sec", "csc", "cot"),
            *("asin", "acos", "atan", "atan2"),
        ],
    ),
    (
        ELEMENTARY,
        "trigonometric, in turns",
        FEW,
        [
            *("sinpi", "cospi", "tanpi", "asinpi", "acospi", "atanpi", "atan2pi"),
            *("sinu", "cosu", "tanu", "asinu", "acosu", "atanu", "atan2u"),
        ],
    ),
    (
        ELEMENTARY,
        "hyperbolic",
        FEW,
        [
            *("sinh", "cosh", "tanh", "sinh_cosh", "sech", "csch", "coth"),
            *("asinh", "acosh", "atanh"),
        ],
    ),
    (ELEMENTARY, "arithmetic-geometric mean", FEW, ["agm"]),
    (ELEMENTARY, "exponentials", MORE, ["exp"]),
    (ELEMENTARY, "logarithms", MORE, ["log"]),
    (ELEMENTARY, "powers and other roots", MORE, ["pow"]),
    (ELEMENTARY, "trigonometric", MORE, ["sin", "cos", "tan", "atan"]),
    (ELEMENTARY, "hyperbolic", MORE, ["sinh"]),
    # Computed afresh each time, without what was kept from the last time.
    (
        ELEMENTARY,
        "constants",
        [1024, 65_536, 1_000_000],
        ["const_pi", "const_log2", "const_euler", "const_catalan"],
    ),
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
