<p align="center">
  <img src="docs/banner.svg" width="100%" alt="PLIMSOLL, painted on the hull of a ship. The sea reaches exactly up to its Plimsoll mark, a ring with a line through it. The marks for the load are numbers of bits.">
</p>

<p align="center">
  <a href="../../actions/workflows/ci.yml"><img src="../../actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <img src="https://img.shields.io/badge/Rust-1.91%2B-b7410e?logo=rust" alt="Rust 1.91 or newer">
  <img src="https://img.shields.io/badge/C%20and%20C%2B%2B-none-2ea043" alt="No C or C++">
  <img src="https://img.shields.io/badge/1%2C000%2C000%20questions%20for%20MPFR-0%20wrong%20bits-2ea043" alt="1,000,000 questions for MPFR, 0 wrong bits">
  <a href="COPYING.LESSER"><img src="https://img.shields.io/badge/licence-LGPL--3.0--or--later-555" alt="LGPL-3.0-or-later"></a>
</p>

**Plimsoll computes with numbers as long as you like, and gets every last bit right.** 😎 It is
[GNU MPFR](https://www.mpfr.org), the library behind Julia's `BigFloat`, SageMath's real numbers and
the constants in GCC, written again in pure Rust, with a package for Python.

The Plimsoll line on a ship's hull shows exactly how deep it may float.

- **As many digits as you want.** One bit, 53 like everybody else, or a hundred million.
- **The best answer there is.** Each result is what perfect arithmetic would give, rounded once.
- **It owns up.** Every result says whether it is exact, a hair too low or a hair too high.
- **No hidden settings.** Precision, rounding and flags sit in one value that you hold, so two threads
  can't get in each other's way.

| You are | Start here |
|---|---|
| 🌱 new to all this | [The answer is 5. Your computer says 100](#-the-answer-is-5-your-computer-says-100) |
| 🧪 here to play | [Try it in Rust](#-try-it), or [in Python](#-in-python) |
| 🧭 coming from MPFR | [The same thing in Rust](#-coming-from-mpfr) |
| 🏁 wondering about speed | [How fast is it?](#-how-fast-is-it) |
| 🔬 here for the insides | [How Plimsoll works](docs/how-it-works.md) |
| 🔧 going to change it | [Work on it](#-work-on-it) |

<details>
<summary>📖 <b>New words?</b> Bit, precision, double, correct rounding and others, in plain words</summary>

| Word | What it is |
|---|---|
| bit | a digit that is 0 or 1. Ten of them are worth about three decimal digits |
| floating point | digits plus a place for the point, like 1.5 · 10³, only with bits. The point *floats*, so tiny and huge numbers get equally many digits |
| precision | how many bits a number keeps |
| double, `f64` | the everyday number of nearly every language. It has 53 bits |
| rounding | taking a neighbour when the true result has too many digits |
| correctly rounded | the result is the very neighbour that perfect arithmetic would pick. There is no better one |
| direction, *ternary value* | whether a result is below, equal to or above the true one |
| [MPFR](https://www.mpfr.org), [GMP](https://gmplib.org) | the C libraries that most programs use for long numbers. MPFR stands on GMP |

</details>

> [!NOTE]
> Plimsoll is young. Arithmetic, roots, comparisons and conversions work, in Rust and in Python.
> Functions such as `exp` and `sin` come next. [What works](#-what-works) says what is missing, too.
> Names may still change, and it isn't on crates.io or PyPI yet.

## 🌊 The answer is 5. Your computer says 100

Start with 4 and 4.25. Make the next number from the last two, and do that 98 times:

```python
x, y = 4, 4.25
for step in range(98):
    x, y = y, 108 - (815 - 1500 / x) / y
print(y)  # 100.0
```

Paste it into Python, or write it in any other language: it says 100. With a pen, paper and a lot of
patience, you would see the numbers creep up to 5 instead.

Nothing is broken. An everyday number (a *double*) has room for 53 bits, which is about 16 decimal
digits, so every step is rounded a little. And this loop is mean: each step makes the old errors 20
times larger. After a dozen steps, they are all that is left. 💥

So give the numbers more room. Here is the same loop, with as many bits as you like:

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

With 512 bits, the answer is right. 🎉

**Did you spot the trap?** 53, 113 and 256 bits agree with each other, and all three are wrong. Two
answers that agree prove nothing. So Plimsoll never rounds because something *looks* settled. Each
approximation inside it carries a limit for its own error, and
[the proof stands next to the code](docs/how-it-works.md#when-is-a-result-certain).

<details>
<summary>🤓 Why 20 times, and why it takes about 424 bits</summary>

The loop comes from Jean-Michel Muller. William Kahan takes it apart in section 5 of
["How Futile are Mindless Assessments of Roundoff in Floating-Point
Computation?"](https://people.eecs.berkeley.edu/~wkahan/Mindless.pdf) (2006). After n steps, it has
arrived at

```text
a · 3ⁿ⁺¹ + b · 5ⁿ⁺¹ + c · 100ⁿ⁺¹
────────────────────────────────
 a · 3ⁿ  +  b · 5ⁿ  +  c · 100ⁿ
```

With 4 and 4.25 at the start, c is 0, and the 5 wins. A rounding error makes c a tiny number instead.
From then on, its share grows 100 / 5 = 20 times faster than that of the 5. Each step eats
log₂ 20 ≈ 4.32 bits that way, and 98 steps eat 424.

</details>

## 🧪 Try it

You need [Rust](https://rustup.rs) 1.91 or newer. This makes a program that uses Plimsoll:

```sh
cargo new deep
cd deep
cargo add plimsoll-number --git https://github.com/alexios-angel/plimsoll
```

Put the program from above into `src/main.rs`, and start it with `cargo run --release`. How many bits
does it need for 198 steps instead of 98? (About 860 to come close to 5, and 920 to get all digits
right.)

While this repository is private, cargo needs your GitHub login. With
`export CARGO_NET_GIT_FETCH_WITH_CLI=true`, it lets git take care of that.

There is more to play with:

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

You decide where a result goes when it lies between two numbers. There are five ways:

| `c.rounding` | It goes | 1/3 | -1/3 | In MPFR |
|---|---|---|---|---|
| `Nearest` | to the nearest number, in a tie to the even one | 0.3333333333333333 | -0.3333333333333333 | `RNDN` |
| `Up` | up | 0.33333333333333337 | -0.3333333333333333 | `RNDU` |
| `Down` | down | 0.3333333333333333 | -0.33333333333333337 | `RNDD` |
| `Zero` | towards 0 | 0.3333333333333333 | -0.3333333333333333 | `RNDZ` |
| `Away` | away from 0 | 0.33333333333333337 | -0.33333333333333337 | `RNDA` |

## 🐍 In Python

You need Python 3.11 or newer, and [Rust](https://rustup.rs), because there are no ready-made packages
yet:

```sh
pip install git+https://github.com/alexios-angel/plimsoll
```

That builds Plimsoll for any x86-64 processor. For those of about 2015 or later, there is a faster build.
This needs [uv](https://docs.astral.sh/uv/) as well, and makes a package with both, from which
`import plimsoll` takes the right one:

```sh
git clone https://github.com/alexios-angel/plimsoll
cd plimsoll
tools/wheels.py
pip install dist/plimsoll_float-*.whl
```

```python
from fractions import Fraction
from plimsoll import Context

c = Context(prec=53)  # as many bits as a float
third = c.fdiv(1, 3)
assert str(third) == "0.3333333333333333"
assert third.direction == -1  # a hair too low
assert str(c.fdiv(1, 3, rounding="u")) == "0.33333333333333337"
assert c.flags.inexact

# Operators round as the context says. An int, a float and a Fraction go in with their exact value.
assert third * 3 == 1
assert third != Fraction(1, 3)  # comparisons don't round
assert c.fsum([1e100, 1, -1e100]) == 1

# The loop from the start, with 512 bits.
c = Context(prec=512)
x, y = c.mpf(4), c.mpf(4.25)
for step in range(98):
    x, y = y, 108 - (815 - 1500 / x) / y
assert float(y) == 5
```

- **All functions are methods of a context.** They have mpmath's names, such as `mpf`, `fadd`, `sqrt`,
  `fsum` and `nstr`, or MPFR's if mpmath doesn't have them, such as `fma`. `help(Context)` lists them.
- **The letters for rounding are mpmath's, too:** `n` nearest, `c` up, `f` down, `d` towards 0, `u` away
  from 0. Mind the last one: it is not MPFR's `RNDU`.
- **Each call takes `prec=`, `rounding=`, `seconds=` and `megabytes=`** if it needs something else than
  the context has.
- **NumPy arrays** go in and come out: `c.sqrt(array)` gives an array of numbers.
- **What you see is the shortest text** that gives the same number back, as with Python's own `float`.
- **Long calls** let other threads run, and Ctrl-C stops them.

## 🧭 Coming from MPFR

The results are MPFR's, bit for bit, with the same directions and flags. What differs is who owns the
settings:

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

- **Errors are a `Result`:** a precision of 0, a text that is no number, a limit that was reached. NaN
  and overflow are ordinary results. A panic is a bug, whatever the input was.
- **Long calls can be stopped.** With `c.limits = Limits::none().with_seconds(2.0)?`, a call gives up
  after about two seconds. `with_interrupt` takes a function that says when to stop.
- **Memory has a limit, too, if you want one.** With `Limits::none().with_bytes(100_000_000)`, a call
  that would need more than 100 MB, its result included, is an error before it takes them.
- **[All 349 functions of MPFR](docs/functions.md)** are in a list that says which ones are there.

## 🚦 What works

| Area | In Rust | In Python | Slowest, against MPFR | On a small machine |
|---|---|---|---|---|
| Sums and differences | ✅ | ✅ | 🟠 1.28 | 🟠 1.29 |
| Products and squares | ✅ | ✅ | 🟠 1.25 | 🟠 1.34 |
| Quotients | ✅ | ✅ | 🟠 1.40 | 🟠 1.35 |
| √x, 1/√x and the hypotenuse | ✅ | ✅ | 🟠 1.28 | 🟠 1.33 |
| a × b + c, rounded once | ✅ | ✅ | 🟡 1.10 | 🟡 1.02 |
| Sums and dot products of lists, rounded once | ✅ | ✅ | 🟠 1.14 | 🟠 1.15 |
| Comparing, and the next number up or down | ✅ | ✅ | 🟠 1.15 | 🟡 1.04 |
| From and to text, in any base from 2 to 62 | ✅ | ✅ | 🟢 0.82 | 🟢 0.83 |
| From and to doubles | ✅ | ✅ | 🟢 0.61 | 🟢 0.65 |
| From and to whole numbers, rounding to them, remainders | ✅ | ✅ | 🟠 1.29 | 🟠 1.17 |
| From and to fractions | ✅ | ✅ | 🟠 1.13 | 🟡 1.05 |
| Flags, exponent range, the tiny numbers of IEEE formats | ✅ | ✅ | – | – |
| π, exp, log, powers, sin and their relatives | next | next | | |
| Gamma, zeta, erf, Bessel and Airy functions | later | later | | |
| Formatted output, a file format, random numbers | later | later | | |

The last two columns show the *slowest* benchmark of each area, as its time divided by MPFR's: 🟢 at
least 10% faster, 🟡 level, 🟠 up to 1.5 times as long. Most are faster than that, as
[the tables below](#-how-fast-is-it) show.

Plimsoll gives the same bits everywhere. The tests pass on Linux and Windows with x86-64, with and
without AVX2, and, emulated, on ARM, RISC-V, s390x and 32-bit x86. For macOS and Windows on ARM, it only
compiles so far.

What else is missing:

- **Its speed on ARM is unmeasured.** An emulator shows that the bits are right, not how long they take.
- **Complex numbers and intervals** are for later, if at all.

## 🏁 How fast is it?

Each number is Plimsoll's time divided by MPFR's, so 0.50 means half the time. MPFR 4.2.2 runs with GMP
6.3.0 and its machine code, built for the same processor. Plimsoll needs
`RUSTFLAGS="-C target-cpu=native"` for these times: only then may it use all that your processor can do.

🟢 at least 10% faster · 🟡 level · 🟠 up to 1.5 times as long · 🔴 even longer

| Bits | 53 | 113 | 256 | 1,024 | 4,096 | 65,536 | 1,000,000 |
|---|---|---|---|---|---|---|---|
| a + b | 🟠 1.13 | 🟡 1.05 | 🟢 0.84 | 🟡 1.00 | 🟢 0.89 | 🟢 0.83 | 🟢 0.71 |
| a − b | 🟡 1.09 | 🟠 1.28 | 🟢 0.74 | 🟠 1.20 | 🟠 1.16 | 🟡 1.06 | 🟠 1.20 |
| a × b | 🟡 1.08 | 🟡 1.05 | 🟢 0.81 | 🟡 0.95 | 🟠 1.13 | 🟢 0.55 | 🟢 0.39 |
| a² | 🟠 1.15 | 🟠 1.25 | 🟡 1.00 | 🟢 0.90 | 🟠 1.19 | 🟢 0.66 | 🟢 0.38 |
| a ÷ b | 🟠 1.40 | 🟡 1.00 | 🟢 0.81 | 🟡 0.96 | 🟠 1.15 | 🟢 0.68 | 🟢 0.36 |
| √a | 🟠 1.28 | 🟠 1.16 | 🟢 0.54 | 🟢 0.88 | 🟡 1.07 | 🟡 0.99 | 🟢 0.42 |
| 1/√a | 🟢 0.41 | 🟢 0.54 | 🟢 0.67 | 🟡 1.06 | 🟡 1.07 | 🟢 0.71 | 🟢 0.41 |
| a × b + c | 🟢 0.73 | 🟡 0.95 | 🟢 0.89 | 🟡 1.10 | 🟢 0.84 | 🟢 0.53 | 🟢 0.42 |

| Bits | 53 | 1,024 | 65,536 | 1,000,000 |
|---|---|---|---|---|
| to decimal text | 🟢 0.61 | 🟢 0.40 | 🟢 0.47 | 🟢 0.28 |
| from decimal text | 🟢 0.73 | 🟢 0.82 | 🟢 0.64 | 🟢 0.46 |

Very long products win clearly. Up to 113 bits and around 4,096, MPFR and GMP are hard to beat.

**Take this as a first look.** It is one thread of a laptop (Intel Core Ultra 9 185H) that was busy with
other work. `./bench` measures it on your machine.

<details>
<summary>🐢 The same for a cheap or old machine: code for any x86-64 processor, 512 MB of memory</summary>

| Bits | 53 | 113 | 256 | 1,024 | 4,096 | 65,536 | 1,000,000 |
|---|---|---|---|---|---|---|---|
| a + b | 🟠 1.27 | 🟠 1.11 | 🟢 0.84 | 🟢 0.84 | 🟢 0.85 | 🟢 0.81 | 🟢 0.63 |
| a − b | 🟠 1.17 | 🟠 1.25 | 🟢 0.77 | 🟢 0.88 | 🟡 0.92 | 🟢 0.87 | 🟠 1.29 |
| a × b | 🟠 1.13 | 🟠 1.12 | 🟢 0.74 | 🟢 0.79 | 🟠 1.18 | 🟢 0.77 | 🟢 0.53 |
| a² | 🟠 1.33 | 🟠 1.34 | 🟡 0.91 | 🟢 0.76 | 🟠 1.24 | 🟢 0.77 | 🟢 0.45 |
| a ÷ b | 🟠 1.35 | 🟠 1.16 | 🟢 0.81 | 🟢 0.89 | 🟠 1.12 | 🟢 0.86 | 🟢 0.45 |
| √a | 🟠 1.33 | 🟠 1.31 | 🟢 0.55 | 🟡 0.94 | 🟡 0.95 | 🟠 1.13 | 🟢 0.54 |
| 1/√a | 🟢 0.44 | 🟢 0.58 | 🟢 0.74 | 🟡 1.07 | 🟠 1.19 | 🟢 0.85 | 🟢 0.55 |
| a × b + c | 🟢 0.76 | 🟢 0.63 | 🟢 0.82 | 🟢 0.90 | 🟡 1.02 | 🟢 0.65 | 🟢 0.53 |

| Bits | 53 | 1,024 | 65,536 | 1,000,000 |
|---|---|---|---|---|
| to decimal text | 🟢 0.59 | 🟢 0.39 | 🟢 0.53 | 🟢 0.34 |
| from decimal text | 🟢 0.72 | 🟢 0.76 | 🟢 0.83 | 🟢 0.55 |

</details>

<details>
<summary>🧺 Lists of 1,000 numbers, and other conversions</summary>

| Fast build, bits | 53 | 256 | 1,024 |
|---|---|---|---|
| add two lists | 🟡 1.06 | 🟢 0.78 | 🟠 1.14 |
| multiply two lists | 🟡 1.06 | 🟢 0.62 | 🟡 0.97 |
| sum of a list | 🟢 0.59 | 🟢 0.59 | 🟢 0.60 |
| dot product | 🟢 0.17 | 🟢 0.30 | 🟢 0.56 |

| Fast build, bits | 53 | 1,024 |
|---|---|---|
| from a double | 🟢 0.55 | 🟢 0.48 |
| to a double | 🟢 0.61 | 🟢 0.41 |
| from a whole number | 🟡 1.08 | 🟠 1.29 |
| to a whole number | 🟢 0.21 | 🟢 0.29 |
| from a fraction | 🟢 0.28 | 🟠 1.13 |
| to a fraction | 🟢 0.52 | 🟡 0.95 |
| round to a whole number | 🟢 0.48 | 🟠 1.16 |
| compare | 🟠 1.15 | 🟡 1.05 |

</details>

<details>
<summary>🐍 Calls from Python, compared with gmpy2</summary>

| Bits, build | 53, fast | 1,000, fast | 53, plain | 1,000, plain |
|---|---|---|---|---|
| a + b | 🟠 1.15 | 🟠 1.34 | 🟠 1.27 | 🟠 1.25 |
| a * b | 🟡 1.08 | 🟠 1.32 | 🟠 1.20 | 🟠 1.30 |
| a / b | 🟠 1.14 | 🟠 1.22 | 🟠 1.19 | 🟠 1.15 |
| a < b | 🟡 1.01 | 🟡 0.93 | 🟡 0.94 | 🟢 0.87 |
| from a float | 🟢 0.38 | 🟢 0.46 | 🟢 0.38 | 🟢 0.45 |
| to the shortest text | 🟢 0.23 | 🟢 0.37 | 🟢 0.22 | 🟢 0.36 |
| 100,000 doubles from NumPy | 🟢 0.33 |  | 🟢 0.29 |  |
| 100,000 numbers to NumPy | 🟢 0.31 |  | 🟢 0.32 |  |

Most of the time of a short sum goes into making an object for Python and freeing it again, not into the
sum.

</details>

## 🔬 How it works

```mermaid
flowchart LR
    A(["a, b"]) --> B["compute a few<br>digits too many"]
    B --> C{"could what is still<br>missing change<br>the rounding?"}
    C -- "no" --> D["round once, and<br>say in which direction"]
    C -- "yes" --> E["compute more digits,<br>or all of them"]
    E --> C
    D --> F(["the result"])
```

The trick is the question in the middle. Its answer is proven, not guessed, and one piece of code does
the rounding for all operations.

- **Up to 256 bits,** a number needs no memory of its own, and each length has its own straight code.
- **Longer products** first compute only their upper half. It is nearly always enough.
- **Very long products** go through a Fourier transform in floating point. It is still exact, because a
  proof keeps its errors below one half, and then rounding to whole numbers removes them.
- **Two files hold machine code** for newer x86-64 processors, and one
  [makes objects for Python](crates/plimsoll-py/src/object.rs). Everything else is safe Rust.

[How Plimsoll works](docs/how-it-works.md) goes through all of this, with pictures.

## 🛟 Why believe it?

- **MPFR is asked as well.** `./compare` gives both the same 1,000,000 random questions. A third of
  them are built to be nasty: exact results, ties, a hair beside a tie, the ends of the exponent range.
  Every bit, every direction and every flag is the same.
- **Small numbers are checked completely.** All pairs of numbers of up to 6 bits, over a few exponents
  and in all five roundings, are compared with exact fractions. With triples, remainders and other
  relatives, that makes 61 million results in each test run.
- **The tests are tested.** `tests/break.py` plants more than 100 mistakes in the code, one at a time,
  and looks whether a test notices. Every file with code has at least one.
- **The proofs are next to the code.** Whoever changes a loop sees what its error may be, and why.

`./compare` also turned up a few faults in MPFR itself. Some flags are not raised, for example, and a
tiny `a * b + c * d` can become 0 where the smallest number would be closer. They are in
[`faults.rs`](crates/plimsoll-bench/src/faults.rs), each with its proof, and are counted apart.

## 🔧 Work on it

You need [uv](https://docs.astral.sh/uv/), [Rust](https://rustup.rs),
[cargo-deny](https://embarkstudios.github.io/cargo-deny/) and [pre-commit](https://pre-commit.com).
Then:

```sh
pre-commit install
./check
```

`./check` runs everything that CI runs: format, lints, licences and tests, for a plain processor and,
if yours has the instructions, for a newer one. It takes a few minutes.

| You want to | Look here |
|---|---|
| see how a result is rounded | [`round.rs`](crates/plimsoll-number/src/round.rs) |
| read an operation from start to end | [`divide.rs`](crates/plimsoll-number/src/divide.rs) |
| make long products faster | [`plimsoll-digits`](crates/plimsoll-digits/src), and its switch points in [`switch.rs`](crates/plimsoll-digits/src/switch.rs) |
| know which crate may use which | [`test_crates.py`](tests/test_crates.py) |
| follow the house rules | [`AGENTS.md`](AGENTS.md). They are written for AI assistants, and are just as good for people |

Here are the three changes that people make most often. Each one is complete, and
[a test](tests/test_howtos.py) follows these steps in a copy of the repository.

<details>
<summary>🧮 <b>Add a function</b></summary>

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

In `crates/plimsoll-number/src/lib.rs`, below `pub use add::{add, add_exact, add_to, exact_sub, sub, sub_exact, sub_to};`:

```rust,ignore
pub use average::average;
```

Then run its example with `cargo test -p plimsoll-number --doc average`. If MPFR has the function too, add a
line to [`operations.rs`](crates/plimsoll-bench/src/operations.rs) and one to
[`answer.c`](benchmarks/judges/answer.c), and `./compare` asks MPFR about it.

</details>

<details>
<summary>🐍 <b>Offer it to Python</b></summary>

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
<summary>🏎️ <b>Add a faster loop for one kind of processor</b></summary>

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

**Comparing with MPFR.** `./compare` asks a million questions, unless told otherwise. A difference is
made small and printed.

```sh
./compare
./compare fma sqrt --count 10000 --seed 7
```

**Benchmarks.** `./bench` asks Plimsoll and MPFR the same questions, and compares times, memory and
answers. It does so in two settings: `best` uses all that this processor can do, and `small` imitates
a cheap machine, with code for any x86-64 processor, one thread and 512 MB of memory. For calls from
Python, the judge is gmpy2. The questions are in `benchmarks/questions.py`. They were fixed before any
tuning, and none is ever changed or removed.

```sh
./bench --list
./bench mul to_decimal --setting small
```

**Other platforms.** `./platforms` runs the tests on everything that this machine can imitate, and on
Windows itself if you start it in WSL. Each platform answers the same 100,000 random questions, and the
hash of all answers has to be the same everywhere.

```sh
./platforms
./platforms aarch64 windows
```

All three use [podman](https://podman.io) images: one with MPFR, which the first run of `./bench` makes in
about ten minutes, and one with compilers and emulators, which `./platforms` makes.

## 📜 Licence and thanks

[LGPL-3.0-or-later](COPYING.LESSER), like MPFR. Plimsoll stands on the shoulders of MPFR and GMP, and
some of their code lives on here. [NOTICE](NOTICE) names each file with code from another project.

These books and papers are good places to go deeper:

- Richard Brent and Paul Zimmermann, [*Modern Computer
  Arithmetic*](https://members.loria.fr/PZimmermann/mca/pub226.html): how to compute with long numbers.
- Jean-Michel Muller and others, *Handbook of Floating-Point Arithmetic*: everything about rounding.
- Laurent Fousse and others, "MPFR: A multiple-precision binary floating-point library with correct
  rounding", ACM Transactions on Mathematical Software 33 (2007).
