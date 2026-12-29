# Status

One line for each promise, with the command that proves it. Times were measured on a laptop with an Intel
Core Ultra 9 185H. MPFR is 4.2.2, with GMP 6.3.0.

## Always

| Promise | State | Command |
|---|---|---|
| Format, clippy, Rust and Python tests, all examples, type stubs, licences | exit 0 | `./check` |
| Crates use each other one way only; nothing is global; no crate builds or links C, except PyO3's | tested | `uv run pytest tests/test_crates.py` |
| `unsafe` only in three files: two with loops for x86-64, one where Rust hands numbers to Python | tested | `uv run pytest tests/test_crates.py` |
| A test notices a planted mistake in every file that has code | 129 of 129 | `tests/break.py` |
| The three how-tos of the README work | tested | `uv run pytest tests/test_howtos.py` |
| The wheel for x86-64 holds a plain and a fast build, and picks one itself | tested | `uv run pytest tests/test_wheels.py` |
| The same bits on Linux with and without AVX2, on Windows, and emulated on ARM, RISC-V, s390x and 32-bit x86 | one hash everywhere | `./platforms` |
| All tests of the library pass on real machines with x86-64 and with ARM, under Linux and Windows | tested for every change | [CI](https://github.com/alexios-angel/plimsoll/actions/workflows/ci.yml) |
| No benchmark was changed or removed | see the log | `git log -p -- benchmarks/questions.py` |

## Arithmetic, roots, comparisons, conversions

| Promise | State | Command |
|---|---|---|
| 1,000,000 random questions have MPFR's bits, directions and flags. Half go to the plain build, a third are built to be hard | 0 differ | `./compare --count 1000000` |
| The comparison itself notices wrong answers | tested | `cargo test -p plimsoll-bench` |
| All pairs up to 6 bits in five roundings match exact fractions, and so do triples, remainders and neighbours | 61 million results | `cargo test -p plimsoll-number --test small --test fused -- --nocapture` |
| At least half of 106 benchmarks are at least 10% faster than MPFR | 58 at best, 66 on a small machine | `./bench ground` |
| None takes more than 1.5 times as long | the slowest takes 1.38 | `./bench ground` |
| `int`, `float`, `Fraction` and NumPy arrays go in and out | tested | `uv run pytest tests/test_python.py` |
| Limits on time and memory work, and Ctrl-C stops a call within a second | tested | `uv run pytest tests/test_python.py -k "limit or ctrl"` |

## Constants and elementary functions

| Promise | State | Command |
|---|---|---|
| 200,000 random questions agree with MPFR | not yet | `./compare` |
| At least three quarters of 252 benchmarks are at least 10% faster than MPFR | not yet | `./bench elementary` |

## Special functions

| Promise | State | Command |
|---|---|---|
| 200,000 random questions agree with MPFR | not yet | `./compare` |
| At least three quarters of the benchmarks are at least 10% faster than MPFR | not yet | `./bench special` |

## Everything else

| Promise | State | Command |
|---|---|---|
| Every function of MPFR is there, or is refused by its name | not yet | |
| MPFR's own tests pass | not yet | |
