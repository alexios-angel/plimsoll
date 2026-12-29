"""The package as Python sees it: the way in and out. That results are right is tested in Rust."""

import copy
import math
import operator
import pickle
import random
import re
import signal
import struct
import subprocess
import sys
import threading
import time
from decimal import Decimal
from fractions import Fraction
from pathlib import Path
from typing import Any

import numpy as np
import pytest
from plimsoll import Context, Flags, LimitReached, Unsupported, mpf

DOUBLES = Context(prec=53)
OPERATORS = [operator.add, operator.sub, operator.mul, operator.truediv]


def random_doubles(count, seed):
    """Finite doubles with all 53 bits, from the whole range of exponents."""
    source = random.Random(seed)
    while count:
        x = struct.unpack("d", source.randbytes(8))[0]
        if math.isfinite(x) and abs(x) >= sys.float_info.min:
            count -= 1
            yield x


def exactly(x):
    # Before Python 3.14, Fraction only takes the numbers that it knows.
    return Fraction(*x.as_integer_ratio())


def test_a_first_look():
    c = Context(prec=53)
    assert str(c.fdiv(1, 3, rounding="u")) == "0.33333333333333337"
    third = c.fdiv(1, 3)
    assert (str(third), third.direction, third.prec) == ("0.3333333333333333", -1, 53)
    assert c.flags == Flags(inexact=True)
    assert repr(c.mpf("0.1")) == "mpf('0.1')"
    assert repr(Context(24, "d", emin=-100)) == "Context(prec=24, rounding='d', emin=-100)"


def test_the_examples_in_the_readme():
    text = (Path(__file__).parent.parent / "README.md").read_text(encoding="utf-8")
    examples = re.findall(r"```python\n(.*?)```", text, re.DOTALL)
    assert sum("plimsoll" in example for example in examples) == 1
    for example in examples:
        exec(example, {})


def test_text_is_what_python_writes():
    for x in random_doubles(20_000, 1):
        assert str(DOUBLES.mpf(x)) == repr(x)
        assert DOUBLES.mpf(repr(x)) == x
    for exponent in range(-1022, 1024):
        # Just below a power of two, numbers are twice as dense as above.
        x = DOUBLES.mpf(2.0**exponent)
        assert DOUBLES.mpf(str(x)) == x
        assert len(str(x)) <= len(repr(2.0**exponent))
    special = [0.0, -0.0, math.inf, -math.inf, math.nan, 1e16, 123456789012345680.0, 5.0, 1e-5]
    assert [str(DOUBLES.mpf(x)) for x in special] == [repr(x) for x in special]


def test_arithmetic_is_that_of_doubles():
    small = [math.ldexp(math.frexp(x)[0], math.frexp(x)[1] % 90) for x in random_doubles(6000, 2)]
    for x, y in zip(small[::2], small[1::2], strict=True):
        a, b = DOUBLES.mpf(x), DOUBLES.mpf(y)
        for step in [*OPERATORS, operator.mod]:
            result = step(x, y)
            assert step(a, b) == result
            assert step(a, y) == result
            assert step(x, b) == result
        assert (-a, abs(a), +a) == (-x, abs(x), x)
        assert (a < b, a <= b, a > b, a >= b, a == b) == (x < y, x <= y, x > y, x >= y, x == y)


def check_operators(x, y):
    for step in OPERATORS:
        if step is operator.truediv and y == 0:
            continue
        exact = step(exactly(x), exactly(y))
        result: Any = step(x, y)
        assert result == result.context.mpf(exact)
        assert result.direction == (result > exact) - (result < exact)


def test_fractions_stay_exact_until_the_end():
    c = Context(prec=20)
    source = random.Random(3)
    for _ in range(500):
        x = c.mpf(source.randrange(-1000, 1000))
        y = Fraction(source.randrange(1, 1000), source.randrange(1, 1000))
        check_operators(x, y)
        check_operators(y, x)
        assert (x < y, x == y, x > y) == (int(x) < y, int(x) == y, int(x) > y)
    third = Fraction(1, 3)
    assert c.fadd(third, third) == c.mpf(Fraction(2, 3))


def test_equal_numbers_have_equal_hashes():
    c = Context(prec=2000)
    numbers = [0, 1, -1, 2**61 - 1, 2**61, -(3**500), 0.1, -2.5e-300, 1e300, Fraction(-7, 1 << 700)]
    for x in numbers:
        assert c.mpf(x) == x
        assert hash(c.mpf(x)) == hash(x)
        table: dict[Any, str] = {x: "found"}
        assert table[c.mpf(x)] == "found"
    assert hash(c.mpf(math.inf)) == hash(math.inf)
    assert hash(c.mpf(-math.inf)) == hash(-math.inf)
    nan = c.mpf(math.nan)
    assert nan != nan and not operator.eq(nan, nan) and not nan < 1


def test_numbers_come_in_and_go_out_exactly():
    c = Context(prec=5000)
    big = 3**3000
    for x in [0, 7, -big, big << 100]:
        assert int(c.mpf(x)) == x
        assert c.mpf(x).as_integer_ratio() == (x, 1)
    assert c.mpf(0.1).as_integer_ratio() == (0.1).as_integer_ratio()
    assert exactly(c.mpf(-0.1)) == Fraction(-0.1)
    assert c.mpf(Decimal("0.375")) == 0.375
    assert c.mpf(-40).man_exp == (-5, 3)
    assert c.mpf(0).man_exp == (0, 0)
    assert c.mpf(True) == 1
    assert c.mpf("ff.8", base=16) == 255.5
    assert c.mpf(" 0.75\n") == 0.75
    x = c.mpf(-2.5)
    whole = [int(x), math.trunc(x), math.floor(x), math.ceil(x), round(x)]
    assert whole == [-2, -2, -3, -2, -2]
    assert bool(x) and not c.mpf(-0.0)
    third = Context(prec=200, rounding="c").fdiv(1, 3)
    assert float(third) == math.nextafter(1 / 3, 1)
    with pytest.raises(ValueError):
        int(c.mpf(math.nan))


def test_functions():
    c = DOUBLES
    assert c.sqrt(2) == math.sqrt(2)
    assert c.hypot(3, 4) == 5
    assert c.fma(0.1, 10, -1) == Fraction(0.1) * 10 - 1
    assert c.fmms(3, 5, 2, 7) == 1
    assert [c.sign(x) for x in (-3, 0, 2.5)] == [-1, 0, 1]
    assert c.isnan(c.sign(math.nan))
    assert [c.floor(-2.5), c.ceil(-2.5), c.nint(-2.5), c.round(-2.5), c.trunc(-2.5)] == [
        -3,
        -2,
        -2,
        -3,
        -2,
    ]
    assert c.rint(2.5, rounding="u") == 3
    assert (c.fmod(-7, 3), c.fmodquo(-7, 3), c.remquo(8, 3)) == (2, (-1, -2), (-1, 3))
    assert c.frac(-0.25) == 0.75
    assert c.modf(-3.25) == math.modf(-3.25)
    assert c.frexp(-40) == math.frexp(-40)
    assert c.ldexp(3, -2) == 0.75
    assert c.nextabove(1.0) == math.nextafter(1, 2)
    assert (c.min(1, math.nan), c.max(1, 2), c.dim(5, 3), c.copysign(3, -0.0)) == (1, 2, 2, -3)
    assert (c.cmp(1, 2), c.cmpabs(-3, 2), c.cmp(4, 4)) == (-1, 1, 0)
    assert c.total_order_p(-0.0, 0.0) and not c.total_order_p(0.0, -0.0)
    assert c.fsum([1e100, 1, -1e100]) == 1
    assert c.fdot([1e100, 1], np.array([1.0, 3.0]), rounding="d") == 1e100
    assert c.isint(4) and not c.isint(4.5) and c.signbit(-0.0) and c.isinf(math.inf)
    assert (c.nstr(1 / 3), c.nstr(1 / 3, 3, base=3)) == ("0.333333", "0.100")
    assert c.nstr(2, n=2) == "2.0"


def test_options_hold_for_one_call():
    c = Context(prec=10, rounding="f")
    assert c.fdiv(1, 3, prec=100, rounding="c").prec == 100
    assert c.fdiv(1, 3, rounding="c") > Fraction(1, 3) > c.fdiv(1, 3)
    assert (c.prec, c.rounding) == (10, "f")


def test_flags():
    c = Context()
    assert c.flags == Flags()
    c.fdiv(1, 0)
    assert c.flags == Flags(divide_by_zero=True)
    assert c.isnan(c.sqrt(-1))
    assert repr(c.flags) == "Flags(divide_by_zero=True, nan=True)"
    c.flags = Flags()
    c.cmp(math.nan, 1)
    assert c.flags == Flags(range=True)


def test_tiny_numbers_of_ieee_formats():
    # Half precision: 11 bits, and the smallest number is 2**-24.
    half = Context(prec=11, emin=-23, emax=16)
    x = half.subnormalize(half.fdiv(1, 3 * 2**20))
    assert x == float(np.float16(1 / (3 * 2**20)))
    assert half.flags.underflow
    assert half.isinf(half.check_range(Context().mpf(1e6)))


def test_arrays():
    c: Any = DOUBLES
    x = np.array([[1.0, 2.0], [0.1, -4.0]])
    result = c.fmul(x, 3)
    assert (result.dtype, result.shape) == (object, (2, 2))
    assert (result == x * 3).all()
    assert (c.fadd(x, np.array([10, 20])) == x + np.array([10, 20])).all()
    assert (c.mpf(x).astype(float) == x).all()
    assert (c.mpf(x) + 1 == x + 1).all()
    assert (c.mpf(x.astype("f4")) == x.astype("f4").astype(float)).all()
    assert (c.sqrt(c.mpf(abs(x))) == np.sqrt(abs(x))).all()
    assert c.mpf(np.array([])).shape == (0,)
    assert [c.mpf(kind(3)) for kind in (np.int8, np.uint64, np.float32, np.longdouble)] == [3] * 4
    long = np.longdouble(1) / 3
    # It has 53, 64, 106 or 113 bits, depending on the processor and the system.
    assert Context(prec=113).mpf(long).as_integer_ratio() == long.as_integer_ratio()
    texts = c.mpf(np.array([["0.1", "-2"], ["1e3", "inf"]]))
    assert (texts == np.array([[0.1, -2], [1000, math.inf]])).all()
    assert (c.mpf(np.array(["ff", "-1"]), base=16) == np.array([255, -1])).all()


def test_numbers_can_be_copied_and_pickled():
    c = Context(prec=300, rounding="f", emin=-5000)
    third = c.fdiv(1, 3)
    assert copy.copy(third) is third and copy.deepcopy([third])[0] is third
    special = [math.inf, -math.inf, -0.0, 2**400, "1e-1400"]
    for x in [third, c.fdiv(-7, 3, prec=1), *map(c.mpf, special)]:
        back, context = pickle.loads(pickle.dumps((x, x.context)))
        assert (back, back.prec, back.direction) == (x, x.prec, x.direction)
        assert c.signbit(back) == c.signbit(x)
        assert back.context is context and repr(context) == repr(c)
    assert c.isnan(pickle.loads(pickle.dumps(c.mpf(math.nan))))
    for same in [copy.copy(c), pickle.loads(pickle.dumps(c))]:
        assert same is not c and repr(same) == repr(c) and same.flags == c.flags != Flags()


def nested():
    """An array with itself inside."""
    array = np.empty(1, dtype=object)
    array[0] = array
    return array


WRONG: list[tuple[type[Exception], Any]] = [
    (TypeError, lambda c: c.mpf(1) + "1"),
    (TypeError, lambda c: c.sqrt("2")),
    (TypeError, lambda c: c.sqrt(None)),
    (TypeError, lambda c: c.sqrt(Fraction(1, 3))),
    (TypeError, lambda c: c.sqrt(2, digits=5)),
    (TypeError, lambda c: c.fsum(["1"])),
    (TypeError, lambda c: c.sqrt(np.array(["a"]))),
    (TypeError, lambda c: c.sqrt(np.float64)),
    (TypeError, lambda c: c.sqrt(nested())),
    (TypeError, lambda c: c.mpf(10, base=16)),
    (TypeError, lambda c: c.mpf(np.array([1.5]), base=16)),
    (ValueError, lambda c: Context(prec=0)),
    (ValueError, lambda c: Context(rounding="x")),
    (ValueError, lambda c: c.sqrt(2, prec=0)),
    (ValueError, lambda c: c.mpf(0, prec=0)),
    (ValueError, lambda c: c.sqrt(2, seconds=-1)),
    (ValueError, lambda c: c.sqrt(2, megabytes=-1)),
    (ValueError, lambda c: c.sqrt(2, megabytes=math.nan)),
    (ValueError, lambda c: c.mpf("0.1.2")),
    (ValueError, lambda c: c.mpf("1", base=1)),
    (ValueError, lambda c: c.nstr(1, 0)),
    (ValueError, lambda c: c.mpf(1) + Context(prec=53).mpf(1)),
    (ValueError, lambda c: c.mpf(1) % Context(prec=53).mpf(1)),
    (ValueError, lambda c: c.fdot([1], [1, 2])),
    (Unsupported, lambda c: c.sqrt(1j)),
    (Unsupported, lambda c: round(c.mpf(1), 2)),
    (Unsupported, lambda c: f"{c.mpf(1):.3f}"),
    (OverflowError, lambda c: c.ldexp(1, 1 << 64)),
    (AttributeError, lambda c: setattr(c, "prec", 5)),
]


@pytest.mark.parametrize(("error", "call"), WRONG)
def test_what_makes_no_sense_is_refused(error, call):
    with pytest.raises(error):
        call(DOUBLES)


def test_messages_name_the_type_and_not_everything_in_it():
    wrong: Any = [1.0] * 1000
    with pytest.raises(TypeError, match=r"^expected a number, not list\. .*numpy\.array") as raised:
        DOUBLES.sqrt(wrong)
    assert len(str(raised.value)) < 200


def test_limits():
    x = Context(prec=30_000_000).fdiv(1, 3)
    start = time.monotonic()
    with pytest.raises(LimitReached, match="time"):
        x.context.nstr(x, 9_000_000, seconds=0.05)
    assert time.monotonic() - start < 1
    with pytest.raises(LimitReached, match="memory"):
        x.context.sqrt(x, megabytes=1)
    # Many short calculations are a long call, too.
    with pytest.raises(LimitReached, match="time"):
        DOUBLES.fmul(np.arange(1e6), 3, seconds=0.01)


def test_other_threads_run_meanwhile():
    c = Context(prec=30_000_000)
    steps, is_done = 0, threading.Event()

    def count():
        nonlocal steps
        while not is_done.wait(0.001):
            steps += 1

    thread = threading.Thread(target=count, daemon=True)
    thread.start()
    str(c.fdiv(1, 3))
    is_done.set()
    thread.join()
    assert steps > 5


def test_threads_share_a_context():
    c = Context(prec=300)

    def work():
        for x in range(1, 2000):
            assert c.sqr(c.sqrt(x * x)) == x * x

    threads = [threading.Thread(target=work) for _ in range(4)]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    assert c.flags == Flags()


@pytest.mark.skipif(sys.platform == "win32", reason="Windows can't send Ctrl-C to one process")
def test_ctrl_c_stops_a_long_call():
    code = (
        "import signal\n"
        "from plimsoll import Context\n"
        # What a shell starts in the background ignores Ctrl-C, and so do its children.
        "signal.signal(signal.SIGINT, signal.default_int_handler)\n"
        "x = Context(prec=100_000_000).mpf(3)\n"
        "y = 1 / x\n"
        "print('ready', flush=True)\n"
        "while True: str(y)"
    )
    process = subprocess.Popen(
        [sys.executable, "-c", code], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True
    )
    assert process.stdout is not None
    assert process.stdout.readline() == "ready\n"
    time.sleep(0.3)
    start = time.monotonic()
    process.send_signal(signal.SIGINT)
    try:
        _, errors = process.communicate(timeout=30)
    finally:
        process.kill()
    assert time.monotonic() - start < 1
    assert errors.rstrip().endswith("KeyboardInterrupt")


def test_nothing_falls_back_to_doubles():
    # Fraction would turn both numbers into floats if ours said that it is a numbers.Real.
    with pytest.raises(TypeError):
        DOUBLES.mpf(1) % Fraction(1, 3)


def test_an_operator_leaves_other_types_a_chance():
    class Other:
        def __radd__(self, other):
            return type(other)

    assert DOUBLES.mpf(1) + Other() is mpf
