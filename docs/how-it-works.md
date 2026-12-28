# How Plimsoll works

This document explains how Plimsoll works inside, from a single number to products of a billion bits. Each
section ends with the source files to read next. They contain the full proofs of what is only sketched here.

- [The crates](#the-crates)
- [A number](#a-number)
- [A context instead of global state](#a-context-instead-of-global-state)
- [When is a result certain?](#when-is-a-result-certain)
- [Products, from short to long](#products-from-short-to-long)
- [Floating point, and still exact](#floating-point-and-still-exact)
- [Quotients and roots](#quotients-and-roots)
- [Sums of lists](#sums-of-lists)
- [Text](#text)
- [Assembly loops](#assembly-loops)
- [How it is tested](#how-it-is-tested)
- [Where the ideas come from](#where-the-ideas-come-from)

## The crates

```mermaid
flowchart TD
    bench["<b>plimsoll-bench</b><br>questions for MPFR, and timing"] --> number
    number["<b>plimsoll-number</b><br>numbers, contexts, rounding, all operations"] --> digits
    digits["<b>plimsoll-digits</b><br>fast loops over lists of 64-bit digits"] --> base
    py["<b>plimsoll-py</b><br>the Python package"] --> number
    base["<b>plimsoll-base</b><br>errors, and limits for long calls"]
```

Dependencies only go down. `plimsoll-digits` computes with long whole numbers, and knows nothing about exponents
or rounding. `plimsoll-number` does the rounding, and leaves the fast loops to the crate below.

**Source:** [`tests/test_crates.py`](../tests/test_crates.py), which fails on any other dependency, and on a crate that
builds or links C.

## A number

A number is ±0.1… · 2^exponent, with as many bits after the point as its precision says:

```text
┌──────────────────────────────────────────────┬──────────┬───────────┬──────┬──────┐
│ 1 to 4 digits of 64 bits, or a list of more  │ exponent │ precision │ kind │ sign │   64 bytes
└──────────────────────────────────────────────┴──────────┴───────────┴──────┴──────┘
```

-6, for example, is -0.11 · 2³ in binary. Its exponent is 3, and its only digit starts with the bits 11.

- **Digits** have 64 bits on every platform, and the lowest one comes first. The highest bit is always
  set, and bits below the precision are 0.
- **Up to 256 bits fit into the number itself,** so nothing has to be allocated.
- **NaN, ±infinity and ±0** are kinds of their own, so they are recognised without looking at any digits.
- **A number doesn't know how it was rounded.** Only the operation reports that.

**Source:** [`float.rs`](../crates/plimsoll-number/src/float.rs)

## A context instead of global state

MPFR keeps its settings in global variables. Plimsoll has none, and a test makes sure of that.

| In MPFR, for the whole program or a thread | In Plimsoll |
|---|---|
| default precision and rounding | `c.precision`, `c.rounding` |
| the smallest and largest exponent | `c.exponents` |
| the flags | `c.flags`. An operation only ever raises them, and you clear them |
| memory that is used again | inside the context |

Two threads use two contexts.

**Source:** [`context.rs`](../crates/plimsoll-number/src/context.rs)

## When is a result certain?

Most results have more digits than fit, or infinitely many. So Plimsoll computes a few digits more than needed,
together with a bound for their error. The numbers of the wanted precision are like marks on a ruler, here for
rounding to the nearest one:

```text
    a number              the middle            the next number
 ──────┼──────────────────────┼──────────────────────┼──────
           ├──●──┤                                              certain: it is rounded to the left
                           ├──●──┤                              not certain: more digits are needed
```

The ● was computed, and the exact result lies somewhere between the two ends beside it. If neither a number
nor a middle lies in that interval, all of it is rounded to the same side, in the same direction. Otherwise,
more digits are needed, or the exact result.

- **The test is cheap.** It looks at the bits after the last one that is kept, and asks whether they are
  nearly all 0 or nearly all 1.
- **It rarely fails.** With 64 extra bits, more digits are needed for about one in 2⁶⁰ random questions.
- **Exact results are never certain,** because the interval around a number contains that number. So
  there is always a second way that recognises them. For a quotient, that is the remainder.
- **The end of the exponent range comes last,** as in MPFR: a result is rounded as if every exponent
  were allowed, and only then is its exponent looked at.

Functions such as `exp` will go through the same question. Their approximations carry their error with
them: multiplying or dividing two of them updates it, by rules that are proven once.

**Source:** [`round.rs`](../crates/plimsoll-number/src/round.rs) has the test,
[`approximation.rs`](../crates/plimsoll-number/src/approximation.rs) the numbers that know their error.

## Products, from short to long

| Length of both numbers | What happens |
|---|---|
| up to 256 bits | straight-line code for 1, 2, 3 and 4 digits |
| up to 1,088 bits | the columns of the upper half, one after the other. The compiler knows each length, so no loop is left |
| up to about 8,000 bits | the schoolbook method, but only the upper half |
| the same in the general build, from about 2,000 bits on | the upper half from a shorter product and two small ones (Mulders), with Karatsuba's method inside |
| longer | a Fourier transform, from about 11,000 bits on in the general build |

**Why only the upper half?** The product of two numbers of n digits has 2n of them, and the lower n are
going to be rounded away. Leaving them out saves nearly half of the work. What is missing then is less
than n units of a digit that lies far below the last bit that counts. If that could matter, the whole
product is computed after all.

Where one method takes over from the next is measured, for both builds.

**Source:** [`columns.rs`](../crates/plimsoll-digits/src/columns.rs),
[`multiply.rs`](../crates/plimsoll-digits/src/multiply.rs),
[`high.rs`](../crates/plimsoll-digits/src/high.rs), and
[`switch.rs`](../crates/plimsoll-digits/src/switch.rs) for the lengths

## Floating point, and still exact

Take 12 · 34 as an example, on a machine whose results are always slightly off. Cut both numbers into pieces,
(1, 2) and (3, 4), and multiply them like polynomials. That gives three pieces:

```text
1·3             =  3      the machine says  2.9999998
1·4 + 2·3       = 10                       10.0000001
2·4             =  8                        7.9999999
```

The exact values are whole numbers, so rounding recovers them: 3, 10 and 8. Putting them together with their
carries gives 300 + 100 + 8 = 408.

A fast Fourier transform finds all pieces of a very long product at once. It works as long as every piece
is wrong by less than 1/2, and that is what
[`transform.rs`](../crates/plimsoll-digits/src/transform.rs) proves: with `s` steps, a piece of the
product of `a` and `b` is wrong by less than

```text
(36·s + 21) · 2⁻⁵³ · |a| · |b|
```

where |a| is the root of the sum of the squares of all pieces. Plimsoll cuts the numbers so finely that
this stays below 1/2:

| Bits in each number | Pieces of the product | Bits in a piece | An error is below |
|---|---|---|---|
| 16,384 | 2,048 | 18 | 0.29 |
| 65,536 | 8,192 | 17 | 0.38 |
| 1,000,000 | 163,840 | 14 | 0.15 |
| 100,000,000 | 20,971,520 | 11 | 0.45 |
| 1,000,000,000 | 268,435,456 | 9 | 0.40 |

A test compares the bound with real errors, for pieces that are as large as they can be. The worst one
reached less than a hundredth of it.

Two more ideas make it fast:

- **Two pieces share one complex number.** The transform works with complex numbers, and the pieces are
  real. Computing modulo xⁿ - i puts one half of them into the imaginary parts, so nothing is wasted.
- **No loop names a vector instruction.** Each one does a single simple thing to whole arrays, and the
  compiler does the rest. So the same safe code runs on every processor.

**Source:** [`convolution.rs`](../crates/plimsoll-digits/src/convolution.rs),
[`transform.rs`](../crates/plimsoll-digits/src/transform.rs)

## Quotients and roots

- **Up to 256 bits,** the first estimate of a digit comes from a table, from ordinary doubles, or from a division of
  128-bit numbers. It is checked and corrected with whole numbers, so every machine gets the same digits.
- **Longer ones** are computed with one digit more than needed, and are wrong by a few units of that
  digit. If that isn't enough, an exact division or root with its remainder decides.
- **Long ones** go through products, by Newton's method: from an approximation of 1/b, one step makes
  another with twice as many right digits.

**Source:** [`divide.rs`](../crates/plimsoll-digits/src/divide.rs),
[`root.rs`](../crates/plimsoll-digits/src/root.rs), and for the short ones
[`fixed.rs`](../crates/plimsoll-digits/src/fixed.rs)

## Sums of lists

Adding a thousand numbers one by one rounds 999 times. `sum` and `dot` round once, and are faster as well.

Each digit is cut into two halves of 32 bits, and each half is added to a counter of 64 bits. That has
room for 2³² numbers, so no carry is needed before the very end, and the order doesn't matter. If the
exponents are too far apart for that, the numbers are sorted, and only as many are added as can matter.

**Source:** [`sum.rs`](../crates/plimsoll-number/src/sum.rs)

## Text

To write 0.1875 in decimal, multiply it by 10 repeatedly. The digits appear in front of the point: 1.875, then
8.75, 7.5 and 5.0. No division is needed. Long numbers are cut in two recursively, so that fast products do
most of the work. Reading text goes the other way.

Both round correctly, with the same test as everything else. `to_text` with `None` for the number of
digits gives enough of them to get the same number back.

**Source:** [`radix.rs`](../crates/plimsoll-digits/src/radix.rs),
[`text.rs`](../crates/plimsoll-number/src/text.rs)

## Assembly loops

x86-64 processors made since about 2014 have two separate carry chains, so they can add two rows of digits at the
same time. Neither Rust nor C can express that. Two files do it with assembly loops from GMP:

| File | What it does | Without it |
|---|---|---|
| [`rows_x86.rs`](../crates/plimsoll-digits/src/rows_x86.rs) | adds a multiple of a list to another list | products of 4,096 bits take twice as long as in MPFR |
| [`square_x86.rs`](../crates/plimsoll-digits/src/square_x86.rs) | squares a list | squares of 1,024 to 65,536 bits take 1.6 times as long |

The compiler includes them when it builds for such a processor, with `-C target-cpu=native` for example. Otherwise
the safe loops run. Both give the same digits, and a test compares them.

## How it is tested

| Test | What it compares with |
|---|---|
| [`small.rs`](../crates/plimsoll-number/tests/small.rs) | exact fractions: all pairs of numbers of up to 6 bits over a few exponents, with triples, remainders and conversions, in all rounding modes: 61 million results |
| [`ways.rs`](../crates/plimsoll-number/tests/ways.rs) | a second way to the same result, for long random numbers |
| [`extreme.rs`](../crates/plimsoll-number/tests/extreme.rs) | the same at both ends of the widest exponent range |
| [`found.rs`](../crates/plimsoll-number/tests/found.rs) | every question that was once answered incorrectly |
| tests inside `plimsoll-digits` | the schoolbook methods for products and quotients, and real errors for the error bounds |
| [`./compare`](../compare) | MPFR 4.2.2: 1,000,000 random questions, a third of them constructed to be hard |
| [`tests/break.py`](../tests/break.py) | nothing: it plants more than 100 mistakes in the code, one at a time, and a test has to fail each time |

When a difference turns up, `./compare` reduces the question to a small one. More digits and a second method then
show which of the two libraries is right.

## Where the ideas come from

| Idea | Source |
|---|---|
| rounding, flags, exponent range | Fousse, Hanrot, Lefèvre, Pélissier and Zimmermann, "MPFR: A multiple-precision binary floating-point library with correct rounding", 2007 |
| more digits until it is certain | Ziv, "Fast evaluation of elementary mathematical functions with correctly rounded last bit", 1991 |
| upper halves of products | Mulders, "On short multiplications and divisions", 2000 |
| division, reciprocals, short products | Brent and Zimmermann, *Modern Computer Arithmetic*, 2010 |
| square roots | Zimmermann, "Karatsuba Square Root", 1999 |
| errors of complex products | Brent, Percival and Zimmermann, "Error bounds on complex floating-point multiplication", 2007 |
| two pieces in one complex number | Percival, "Rapid multiplication modulo the sum and difference of highly composite numbers", 2003 |
| text without division | Bouvier and Zimmermann, "Division-Free Binary-to-Decimal Conversion", 2014 |
| loops in machine code | GMP 6.3.0, by Torbjörn Granlund and others |
