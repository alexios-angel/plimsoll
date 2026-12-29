<p align="center">
  <img src="docs/banner.svg" width="100%" alt="Plimsoll: as many digits as you want, every last bit right. The name is painted on the hull of a ship, and the sea reaches exactly up to the Plimsoll mark beside it.">
</p>

<p align="center">
  <a href="https://github.com/alexios-angel/plimsoll/actions/workflows/ci.yml"><img src="https://github.com/alexios-angel/plimsoll/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="COPYING.LESSER"><img src="https://img.shields.io/badge/license-LGPL--3.0--or--later-blue" alt="License: LGPL-3.0-or-later"></a>
  <img src="https://img.shields.io/badge/Rust-1.91%2B-blue?logo=rust" alt="Rust 1.91 or newer">
  <img src="https://img.shields.io/badge/Python-3.11%2B-blue?logo=python&logoColor=white" alt="Python 3.11 or newer">
</p>

**Plimsoll is a library for arbitrary-precision floating-point arithmetic with correct rounding**, written in
pure Rust, with bindings for Python. It follows [GNU MPFR](https://www.mpfr.org), the library behind Julia's
`BigFloat`, SageMath's real numbers and the constants in GCC: the same results, bit for bit, with the same
rounding directions and the same flags.

The Plimsoll line on a ship's hull shows exactly how deep it may float.

- **Any precision.** Every result has as many bits as you ask for, from 1 to hundreds of millions.
- **Correct rounding.** A result is the exact mathematical value, rounded once, in one of five rounding modes. The
  direction of the rounding is returned with it.
- **No global state.** Precision, rounding, exponent range, flags and limits belong to a context that the caller
  owns.
- **Pure Rust.** It needs neither a C compiler nor GMP, and all but three files are safe Rust.
- **Reproducible.** The same question gives the same bits on every platform.
- **Under control.** Long calls accept limits on time and memory, and can be cancelled.
- **Checked against MPFR,** with a million random questions at a time, and against exact fractions.

> [!NOTE]
> **Plimsoll is in early development.** Arithmetic, roots, comparisons and conversions are complete, in Rust and in
> Python. Constants and elementary functions such as `exp` and `sin` come next: see [Features](#features). The API may
> still change. The packages are on the [releases page](https://github.com/alexios-angel/plimsoll/releases), and not on
> crates.io or PyPI yet.

**Contents:** [Installation](#installation) · [Usage](#usage) · [When 53 bits are not
enough](#when-53-bits-are-not-enough) · [Coming from MPFR](#coming-from-mpfr) · [Features](#features) ·
[Performance](#performance) · [How it works](#how-it-works) · [Verification](#verification) · [Extending
Plimsoll](#extending-plimsoll) · [Contributing](#contributing) · [Licence](#licence-and-acknowledgements)

## Installation

**Rust,** version 1.91 or newer:

```sh
cargo add plimsoll-number --git https://github.com/alexios-angel/plimsoll
```

**Python,** version 3.11 or newer, on Linux or Windows, with an x86-64 or a 64-bit ARM processor:

```sh
pip install plimsoll-float --no-index --find-links https://github.com/alexios-angel/plimsoll/releases/expanded_assets/v0.1.0
```

On x86-64, the package holds two builds, a general one and one for processors of about 2015 or later. `import plimsoll`
selects the right one. The newest code, and other platforms such as macOS, need [Rust](https://rustup.rs) as well:

```sh
pip install git+https://github.com/alexios-angel/plimsoll
```

<details>
<summary><b>The fastest build</b> for x86-64 processors with AVX2</summary>

By default, the compiler produces code for any x86-64 processor. In Rust, `RUSTFLAGS="-C target-cpu=native"` lets it use
everything that the processor of this machine offers.

For Python, the packages of a release have it already. `tools/wheels.py` makes one from the newest code. This needs
[uv](https://docs.astral.sh/uv/):

```sh
git clone https://github.com/alexios-angel/plimsoll
cd plimsoll
tools/wheels.py
pip install dist/plimsoll_float-*.whl
```

</details>

## Usage

### Rust

```rust
use plimsoll_number::{Context, Float, Result, Round, div, next_above, sqrt, sum, to_text};
use std::cmp::Ordering;

fn main() -> Result<()> {
    let (one, three) = (Float::from(1), Float::from(3));
    let mut c = Context::new(53)?; // as many bits as a double

    // A third never ends, so it has to be rounded. This one is a hair too low, and says so.
    let (low, direction) = div(&one, &three, &mut c)?;
    assert_eq!(low.to_f64(Round::Nearest), 0.3333333333333333);
    assert_eq!(direction, Ordering::Less);

    // Rounded up, it becomes the next number there is. So the true third lies between the two.
    c.rounding = Round::Up;
    let (high, direction) = div(&one, &three, &mut c)?;
    assert_eq!(high.to_f64(Round::Nearest), 0.33333333333333337);
    assert_eq!(direction, Ordering::Greater);
    assert_eq!(high, next_above(&low, &mut c)?);

    // A list is added up as if that were a single step. With doubles, this sum would be 0.
    let list = [1e100, 1.0, -1e100].map(Float::from);
    assert_eq!(sum(&list, &mut c)?, (one, Ordering::Equal));

    // The square root of 2, with 301,031 decimal digits. It takes a few hundredths of a second.
    let mut c = Context::new(1_000_000)?;
    let (root, _) = sqrt(&Float::from(2), &mut c)?;
    let (text, _) = to_text(&root, 10, None, &mut c)?;
    assert!(text.digits.starts_with("141421356237309504880168872420969807856967187537694"));
    Ok(())
}
```

Every operation is a function that takes its operands and a context, and returns the result with the direction in which it
was rounded. There are five rounding modes:

| `c.rounding` | A result between two numbers goes | 1/3 | -1/3 | In MPFR |
|---|---|---|---|---|
| `Nearest` | to the nearest one, and in a tie to the even one | 0.3333333333333333 | -0.3333333333333333 | `RNDN` |
| `Up` | up | 0.33333333333333337 | -0.3333333333333333 | `RNDU` |
| `Down` | down | 0.3333333333333333 | -0.33333333333333337 | `RNDD` |
| `Zero` | towards 0 | 0.3333333333333333 | -0.3333333333333333 | `RNDZ` |
| `Away` | away from 0 | 0.33333333333333337 | -0.33333333333333337 | `RNDA` |

In a clone of this repository, `cargo doc --no-deps --open` builds the reference. Every public function has an example
there, and all examples run as tests.

### Python

```python
from fractions import Fraction
from plimsoll import Context

c = Context(prec=53)  # as many bits as a float
third = c.fdiv(1, 3)
assert str(third) == "0.3333333333333333"
assert third.direction == -1  # slightly below the true value
assert str(c.fdiv(1, 3, rounding="u")) == "0.33333333333333337"
assert c.flags.inexact

# Operators round as the context says. An int, a float and a Fraction go in with their exact value.
assert third * 3 == 1
assert third != Fraction(1, 3)  # comparisons don't round
assert c.fsum([1e100, 1, -1e100]) == 1

# 1,000 decimal digits of the square root of 2
c = Context(prec=3325)
assert str(c.sqrt(2)).startswith("1.41421356237309504880168872420969807856967187537694")
```

- **Functions are methods of a context.** They have the names that [mpmath](https://mpmath.org) uses, such as `mpf`,
  `fadd`, `sqrt`, `fsum` and `nstr`. What mpmath doesn't have keeps MPFR's name, such as `fma`. `help(Context)` lists
  them all.
- **Rounding modes are mpmath's letters:** `n` nearest, `c` up, `f` down, `d` towards 0 and `u` away from 0. The last one
  is not MPFR's `RNDU`.
- **Options for a single call:** every function that returns a number or a text accepts `prec=` and `rounding=` to override
  the context, and `seconds=` and `megabytes=` as limits.
- **NumPy arrays** go in and come out: `c.sqrt(array)` returns an array of numbers.
- **Numbers and contexts** can be copied and pickled.
- **Printing** gives the shortest text that reads back as the same number, like Python's own `float`.
- **Long calls** release the GIL and stop on Ctrl-C.

## When 53 bits are not enough

Start with 4 and 4.25, and compute each following number from the last two:

```python
x, y = 4, 4.25
for step in range(98):
    x, y = y, 108 - (815 - 1500 / x) / y
print(y)  # 100.0
```

This prints 100, in Python and in every other language that computes with ordinary doubles. The correct result is 5.

A double has 53 bits, or about 16 decimal digits, so every step is rounded. In this loop, each step makes the earlier
errors 20 times larger, and after a dozen steps nothing else is left. The remedy is more precision:

```rust
use plimsoll_number::{Context, Float, Result, Round, div, sub};

fn end_of_the_loop(bits: u64) -> Result<f64> {
    let mut c = Context::new(bits)?;
    let (mut x, mut y) = (Float::from(4), Float::from(4.25));
    for _ in 0..98 {
        // Each operation also says how it was rounded, which doesn't matter here: _.
        let (z, _) = div(&Float::from(1500), &x, &mut c)?;
        let (z, _) = sub(&Float::from(815), &z, &mut c)?;
        let (z, _) = div(&z, &y, &mut c)?;
        let (z, _) = sub(&Float::from(108), &z, &mut c)?;
        (x, y) = (y, z);
    }
    Ok(y.to_f64(Round::Nearest))
}

fn main() -> Result<()> {
    for bits in [53, 113, 256, 420, 432, 512] {
        println!("{bits} bits: {}", end_of_the_loop(bits)?);
    }
    assert_eq!(end_of_the_loop(53)?, 100.0);
    assert_eq!(end_of_the_loop(512)?, 5.0);
    Ok(())
}
```

```text
53 bits: 100
113 bits: 100
256 bits: 100
420 bits: 0.5778369667351099
432 bits: 5.000596902023632
512 bits: 5
```

Note that 53, 113 and 256 bits agree with each other, and all three are wrong: agreement between two precisions proves
nothing. That is why Plimsoll never rounds a result because it *looks* settled. Every approximation inside it carries a
bound for its error, and [the proof of that bound stands next to the code](docs/how-it-works.md#when-is-a-result-certain).

<details>
<summary>Why 20 times, and why it takes about 424 bits</summary>

The sequence is due to Jean-Michel Muller. William Kahan analyses it in section 5 of
["How Futile are Mindless Assessments of Roundoff in Floating-Point
Computation?"](https://people.eecs.berkeley.edu/~wkahan/Mindless.pdf) (2006). After n steps, it has arrived at

```text
a · 3ⁿ⁺¹ + b · 5ⁿ⁺¹ + c · 100ⁿ⁺¹
────────────────────────────────
 a · 3ⁿ  +  b · 5ⁿ  +  c · 100ⁿ
```

With 4 and 4.25 at the start, c is 0, and the term with 5 wins. A rounding error makes c a tiny number instead. From then
on, its share grows 100 / 5 = 20 times faster than that of the 5. Each step costs log₂ 20 ≈ 4.32 bits that way, and 98
steps cost 424.

</details>

<details>
<summary>Terms used in this document</summary>

| Term | Meaning |
|---|---|
| bit | a digit that is 0 or 1. Ten bits are worth about three decimal digits |
| floating point | digits and a position for the point, as in 1.5 · 10³, only with bits. Tiny and huge numbers get equally many digits |
| precision | how many bits a number keeps |
| double, `f64` | the usual floating-point number of nearly every language, with 53 bits |
| rounding | taking a neighbouring number when the exact result has too many digits |
| correctly rounded | the result is the neighbour that exact arithmetic would select. No result of that precision is better |
| direction, *ternary value* | whether a result is below, equal to or above the exact one |
| [MPFR](https://www.mpfr.org), [GMP](https://gmplib.org) | the C libraries that most software uses for long numbers. MPFR is built on GMP |

</details>

## Coming from MPFR

The results are MPFR's, with the same directions and flags. What differs is who owns the settings:

| MPFR | Plimsoll |
|---|---|
| `mpfr_init2(r, 200)` | `let mut c = Context::new(200)?;` The precision is part of the context, not of the result |
| `mpfr_add(r, a, b, MPFR_RNDN)` | `let (r, direction) = add(&a, &b, &mut c)?;` |
| the same in a loop, where `r` keeps its memory | `add_to(&mut r, &a, &b, &mut c)?` |
| the ternary value: negative, 0 or positive | `Ordering::Less`, `Equal` or `Greater` |
| `mpfr_add_ui`, `mpfr_add_d` and so on | `add` with `Float::from(3)` or `Float::from(2.5)`, which are exact |
| `mpfr_inexflag_p()` | `c.flags.inexact` |
| `mpfr_set_emin`, `mpfr_set_emax` | `c.exponents = ExponentRange::new(-1073, 1024)?;` |
| `mpfr_set_str(r, "0.1", 10, MPFR_RNDN)` | `from_text("0.1", 10, &mut c)?` |
| `mpfr_get_str` | `to_text(&x, 10, None, &mut c)?` |
| thread-safe, if it was built that way | one context for each thread |

- **Errors are a `Result`:** a precision of 0, text that is not a number, a limit that was reached. NaN and overflow are
  ordinary results. No input makes the library panic.
- **Time limits.** With `c.limits = Limits::none().with_seconds(2.0)?`, a call gives up after about two seconds.
  `with_interrupt` takes a function that decides when to stop.
- **Memory limits.** With `Limits::none().with_bytes(100_000_000)`, a call that would need more than 100 MB, its result
  included, returns an error before it takes them.
- **[All 349 functions of MPFR](docs/functions.md)** are listed with their state and their name in Plimsoll.

## Features

The last two columns give the *slowest* benchmark of each area, as its time divided by MPFR's. *Faster* means at least 10%
less time than MPFR, *level* within 10%, and *close* at most 1.5 times the time.

| Area | Rust | Python | Against MPFR, at best | On a small machine |
|---|---|---|---|---|
| Sums and differences | yes | yes | close: 1.30 | close: 1.27 |
| Products and squares | yes | yes | close: 1.27 | close: 1.37 |
| Quotients | yes | yes | close: 1.32 | close: 1.35 |
| √x, 1/√x, hypotenuse | yes | yes | close: 1.26 | close: 1.32 |
| Fused multiply-add | yes | yes | close: 1.13 | level: 1.01 |
| Sums and dot products of lists, rounded once | yes | yes | close: 1.14 | close: 1.19 |
| Comparisons, next number up or down | yes | yes | close: 1.13 | level: 1.06 |
| Text to and from any base from 2 to 62 | yes | yes | faster: 0.79 | faster: 0.86 |
| Conversions to and from doubles | yes | yes | faster: 0.62 | faster: 0.65 |
| Whole numbers: conversions, rounding, remainders | yes | yes | close: 1.20 | close: 1.30 |
| Conversions to and from fractions | yes | yes | close: 1.12 | level: 0.97 |
| Flags, exponent range, subnormal numbers of IEEE formats | yes | yes | – | – |
| Constants and elementary functions: π, exp, log, powers, sin | next | next | – | – |
| Special functions: gamma, zeta, erf, Bessel, Airy | planned | planned | – | – |
| Formatted output, portable file format, random numbers | planned | planned | – | – |

**Platforms.** For every change, the tests run on Linux and Windows, both on x86-64 and on 64-bit ARM. Emulated, they also pass
on RISC-V, s390x, 32-bit ARM and 32-bit x86, with identical results. On macOS, they
have passed as well, but don't run for every change. The speed on ARM is unmeasured.

**Not planned for now:** complex numbers, intervals, and a C interface.

## Performance

Each number is Plimsoll's time divided by MPFR's: 0.50 means half the time. **Bold** marks a time that is at least 10%
shorter. The reference is MPFR 4.2.2 with GMP 6.3.0 and its assembly code, built for the same processor.

| Bits | 53 | 113 | 256 | 1,024 | 4,096 | 65,536 | 1,000,000 |
|---|---|---|---|---|---|---|---|
| a + b | 0.99 | 1.05 | **0.84** | 1.05 | **0.90** | **0.84** | **0.71** |
| a − b | 1.11 | 1.22 | **0.77** | 1.23 | 1.15 | 1.04 | 1.30 |
| a × b | 1.08 | 1.03 | **0.81** | 0.95 | 1.13 | **0.56** | **0.40** |
| a² | 1.27 | 1.26 | 0.95 | **0.89** | 1.18 | **0.67** | **0.39** |
| a ÷ b | 1.32 | 1.01 | **0.81** | 1.00 | 1.16 | **0.69** | **0.37** |
| √a | 1.26 | 1.15 | **0.53** | **0.88** | 1.07 | 1.03 | **0.44** |
| 1/√a | **0.40** | **0.55** | **0.67** | 1.11 | 1.10 | **0.68** | **0.44** |
| a × b + c | **0.75** | 0.93 | 0.94 | 1.13 | **0.83** | **0.53** | **0.40** |

| Bits | 53 | 1,024 | 65,536 | 1,000,000 |
|---|---|---|---|---|
| to decimal text | **0.59** | **0.40** | **0.47** | **0.27** |
| from decimal text | **0.73** | **0.79** | **0.67** | **0.46** |

These are times of one thread on a laptop (Intel Core Ultra 9 185H) that also had other work to do. `./bench` repeats the
measurement on your machine.

<details>
<summary>The same on a small machine: code for any x86-64 processor, 512 MB of memory</summary>

| Bits | 53 | 113 | 256 | 1,024 | 4,096 | 65,536 | 1,000,000 |
|---|---|---|---|---|---|---|---|
| a + b | 1.24 | 1.16 | **0.84** | **0.81** | **0.84** | **0.81** | **0.63** |
| a − b | 1.20 | 1.27 | **0.80** | **0.89** | 0.91 | **0.84** | 1.22 |
| a × b | 1.10 | 1.18 | **0.74** | **0.79** | 1.23 | **0.73** | **0.46** |
| a² | 1.37 | 1.34 | 0.91 | **0.76** | 1.29 | **0.73** | **0.38** |
| a ÷ b | 1.35 | 1.12 | **0.80** | **0.89** | 1.14 | 0.91 | **0.49** |
| √a | 1.32 | 1.31 | **0.56** | 0.95 | 0.96 | 1.10 | **0.66** |
| 1/√a | **0.44** | **0.57** | **0.72** | 1.09 | 1.26 | **0.85** | **0.63** |
| a × b + c | **0.77** | **0.61** | **0.83** | 0.91 | 1.01 | **0.67** | **0.51** |

| Bits | 53 | 1,024 | 65,536 | 1,000,000 |
|---|---|---|---|---|
| to decimal text | **0.60** | **0.40** | **0.51** | **0.33** |
| from decimal text | **0.72** | **0.76** | **0.86** | **0.54** |

</details>

<details>
<summary>Lists of 1,000 numbers, and other conversions</summary>

| Bits | 53 | 256 | 1,024 |
|---|---|---|---|
| add two lists | 1.05 | **0.81** | 1.14 |
| multiply two lists | 1.06 | **0.65** | 0.97 |
| sum of a list | **0.56** | **0.56** | **0.60** |
| dot product | **0.17** | **0.29** | **0.58** |

| Bits | 53 | 1,024 |
|---|---|---|
| from a double | **0.51** | **0.49** |
| to a double | **0.62** | **0.60** |
| from a whole number | 1.20 | 1.19 |
| to a whole number | **0.20** | **0.29** |
| from a fraction | **0.28** | 1.12 |
| to a fraction | **0.53** | 0.92 |
| round to a whole number | **0.51** | 1.20 |
| compare | 1.13 | 1.02 |

</details>

<details>
<summary>Calls from Python, compared with gmpy2</summary>

| Bits and build | 53, fast | 1,000, fast | 53, general | 1,000, general |
|---|---|---|---|---|
| a + b | 1.27 | 1.38 | 1.23 | 1.26 |
| a * b | 1.20 | 1.37 | 1.21 | 1.27 |
| a / b | 1.20 | 1.13 | 1.21 | 1.14 |
| a < b | 1.02 | **0.88** | **0.90** | **0.87** |
| from a float | **0.38** | **0.46** | **0.43** | **0.48** |
| to the shortest text | **0.24** | **0.38** | **0.23** | **0.36** |
| 100,000 doubles from NumPy | **0.23** | – | **0.22** | – |
| 100,000 numbers to NumPy | **0.34** | – | **0.27** | – |

In a short sum, most of the time goes into creating and freeing a Python object, not into the arithmetic.

</details>

## How it works

```mermaid
flowchart LR
    A(["operands"]) --> B["compute a few<br>digits more than needed"]
    B --> C{"can the remaining error<br>change the rounding?"}
    C -- "no" --> D["round once and<br>return the direction"]
    C -- "yes" --> E["compute more digits,<br>or the exact result"]
    E --> C
    D --> F(["result"])
```

The question in the middle is answered by a proof, not by a guess, and one piece of code does the rounding for all
operations.

- **Up to 256 bits,** a number needs no memory allocation, and each length has its own straight-line code.
- **Longer products** first compute only their upper half, which is nearly always enough.
- **Very long products** use a Fourier transform in floating point. Its result is still exact, because the rounding errors
  are proven to stay below one half.
- **Three files contain `unsafe` code:** [two](crates/plimsoll-digits/src/rows_x86.rs) with
  [assembly loops](crates/plimsoll-digits/src/square_x86.rs) from GMP for newer x86-64 processors, and
  [one](crates/plimsoll-py/src/object.rs) that creates objects for Python.

[How Plimsoll works](docs/how-it-works.md) explains all of this in detail.

## Verification

- **Against MPFR.** `./compare` asks Plimsoll and MPFR the same million random questions and compares every bit, every
  direction and every flag. A third of the questions are constructed to be hard: exact results, ties, results next to a
  tie, and both ends of the exponent range.
- **Against exact fractions.** All pairs of numbers of up to 6 bits over a small range of exponents, in all five rounding
  modes, together with triples, remainders and conversions: 61 million results in each test run.
- **Against mistakes in the tests.** `tests/break.py` plants more than 100 mistakes in the code, one at a time, and reports
  every one that no test notices. Each file that contains code has at least one.
- **By proof.** Every error bound is derived next to the code that relies on it.

In a few rare cases, `./compare` found that MPFR 4.2.2 deviates from its own manual: a flag that is not raised, for example,
or a tiny `a * b + c * d` that is rounded to 0 although the smallest number is closer. These cases are listed with their
proofs in [`faults.rs`](crates/plimsoll-bench/src/faults.rs) and counted separately.

[The status page](docs/status.md) names the command that proves each claim of this document.

## Extending Plimsoll

These are the three most common changes. Each recipe is complete, and [a test](tests/test_howtos.py) follows its steps in a
copy of the repository.

<details>
<summary><b>Add a function</b></summary>

Say you want the average of two numbers. With a sum and then a half, the sum is rounded, and it could
become infinite on the way. But `fmma` computes `a * b + c * d` and rounds only once, and a half is
exact. So the whole function fits into one line.

New file `crates/plimsoll-number/src/average.rs`:

````rust,ignore
//! The number in the middle between two others.

use crate::{Context, Float, Result, fmma};
use std::cmp::Ordering;

/// `(a + b) / 2`, and the direction in which it was rounded.
///
/// ```
/// use plimsoll_number::{Context, Float, average};
/// let mut c = Context::new(53).unwrap();
/// assert_eq!(average(&Float::from(1), &Float::from(4), &mut c).unwrap().0, Float::from(2.5));
/// ```
pub fn average(a: &Float, b: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    let half = Float::from(0.5);
    // Only the exact sum of both products is rounded, and it can't leave the exponent range on the way.
    fmma(a, &half, b, &half, c)
}
````

In `crates/plimsoll-number/src/lib.rs`, below `mod approximation;`:

```rust,ignore
mod average;
```

In `crates/plimsoll-number/src/lib.rs`, below `pub use add::{add, add_to, add_whole, sub, sub_to, sub_whole, whole_sub};`:

```rust,ignore
pub use average::average;
```

Then run its example with `cargo test -p plimsoll-number --doc average`. If MPFR has the function too, add a
line to [`operations.rs`](crates/plimsoll-bench/src/operations.rs) and one to
[`answer.c`](benchmarks/judges/answer.c), and `./compare` asks MPFR about it.

</details>

<details>
<summary><b>Add a function to the Python package</b></summary>

The functions for Python are in a table. A new line there makes a method of `Context` that takes ints,
floats, fractions and arrays, and has all the options.

In `crates/plimsoll-py/src/functions.rs`, below `functions! {`:

```rust,ignore
    /// (x + y) / 2, rounded once.
    average(x, y) = number::average;
```

Editors and type checkers read another file.

In `python/plimsoll/_native.pyi`, below `    def dim(self, x: _Input, y: _Input, /, **options: Unpack[Options]) -> _Array: ...`:

```python-stub
    @overload
    def average(self, x: _Number, y: _Number, /, **options: Unpack[Options]) -> _mpf: ...
    @overload
    def average(self, x: _Input, y: _Input, /, **options: Unpack[Options]) -> _Array: ...
```

Then add a test.

New file `tests/test_average.py`:

```python-test
import numpy
from plimsoll import Context


def test_the_average_is_rounded_once():
    c = Context(prec=53)
    assert c.average(1, 4) == 2.5
    a, b = numpy.array([1, 1e308]), numpy.array([2, 1e308])
    assert c.average(a, b).tolist() == [1.5, 1e308]
```

`uv run pytest tests/test_average.py` builds everything again and runs it.

</details>

<details>
<summary><b>Add a faster loop for one kind of processor</b></summary>

Plimsoll is built twice for x86-64: once for every processor, and once for those with AVX2, ADX and
more. `cfg!(target_feature = "...")` tells a function in which build it is, so it can take another way
there. Both ways are ordinary safe Rust, and a test compares them.

Say you want to count the bits of a long number that are 1. Newer processors have an instruction for
that. The others have to add the bits up in groups, and it is faster to do that for several digits at once.

New file `crates/plimsoll-digits/src/ones.rs`:

````rust,ignore
//! How many bits are 1.

/// Counts the bits that are 1.
///
/// ```
/// assert_eq!(plimsoll_digits::ones(&[0b1011, u64::MAX]), 67);
/// ```
#[must_use]
pub fn ones(digits: &[u64]) -> u64 {
    if cfg!(target_feature = "popcnt") { one_by_one(digits) } else { in_groups(digits) }
}

/// One instruction for each digit, where the processor has it.
fn one_by_one(digits: &[u64]) -> u64 {
    digits.iter().map(|digit| u64::from(digit.count_ones())).sum()
}

/// Every byte first counts its own bits, at most 8. So 31 digits can be added up before a byte is full.
fn in_groups(digits: &[u64]) -> u64 {
    const PAIRS: u64 = 0x5555_5555_5555_5555;
    const FOURS: u64 = 0x3333_3333_3333_3333;
    const BYTES: u64 = 0x0f0f_0f0f_0f0f_0f0f;
    let mut sum = 0;
    for group in digits.chunks(31) {
        let mut bytes = 0;
        for &digit in group {
            let pairs = (digit & PAIRS) + ((digit >> 1) & PAIRS);
            let fours = (pairs & FOURS) + ((pairs >> 2) & FOURS);
            bytes += (fours + (fours >> 4)) & BYTES;
        }
        sum += bytes.to_le_bytes().iter().map(|&byte| u64::from(byte)).sum::<u64>();
    }
    sum
}

#[cfg(test)]
mod tests {
    #[test]
    fn both_ways_agree() {
        let mut random = plimsoll_base::Random::new(1);
        for count in 0..200 {
            let digits = random.digits(count, count % 4);
            assert_eq!(super::one_by_one(&digits), super::in_groups(&digits));
        }
        assert_eq!(super::in_groups(&[u64::MAX; 100]), 6400);
    }
}
````

In `crates/plimsoll-digits/src/lib.rs`, below `mod multiply;`:

```rust,ignore
mod ones;
```

In `crates/plimsoll-digits/src/lib.rs`, below `pub use multiply::{multiply, square};`:

```rust,ignore
pub use ones::ones;
```

Test it in both builds:

```sh
cargo test -p plimsoll-digits ones::
RUSTFLAGS="-C target-cpu=x86-64-v3" cargo test -p plimsoll-digits ones:: --target-dir target/fast
```

Keep the second way only if `./bench` shows that it is faster. Machine code is the last resort: it needs
`unsafe`, a benchmark that is slower than MPFR without it, and a line in the list in
[`test_crates.py`](tests/test_crates.py). [`rows_x86.rs`](crates/plimsoll-digits/src/rows_x86.rs) shows
how that looks.

</details>

## Contributing

Bug reports and contributions are welcome. A result with a wrong bit is the most serious bug that Plimsoll can have:
please report it with the operands, the precision and the rounding mode. [CONTRIBUTING.md](CONTRIBUTING.md) describes the
setup, the checks and the tools for comparing and measuring.

## Licence and acknowledgements

Plimsoll is free software under the [GNU Lesser General Public License](COPYING.LESSER), version 3 or any later version,
like MPFR and GMP. It contains code derived from both projects: [NOTICE](NOTICE) names each file and its origin.

Recommended reading:

- Richard Brent and Paul Zimmermann, [*Modern Computer
  Arithmetic*](https://members.loria.fr/PZimmermann/mca/pub226.html), Cambridge University Press, 2010.
- Jean-Michel Muller and others, *Handbook of Floating-Point Arithmetic*, 2nd edition, Birkhäuser, 2018.
- Laurent Fousse, Guillaume Hanrot, Vincent Lefèvre, Patrick Pélissier and Paul Zimmermann, "MPFR: A multiple-precision
  binary floating-point library with correct rounding", ACM Transactions on Mathematical Software 33, 2007.
