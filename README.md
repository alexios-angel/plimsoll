# Plimsoll

Binary floating-point numbers of any precision, in pure Rust, with Python bindings. Every result is
correctly rounded, as in [GNU MPFR](https://www.mpfr.org), which Plimsoll is meant to replace.

The Plimsoll line on a ship's hull shows exactly how deep it may float.

Nothing of that works yet: so far there are only the checks that everything else will have to pass.

## Work on it

You need [uv](https://docs.astral.sh/uv/), [Rust](https://rustup.rs),
[cargo-deny](https://embarkstudios.github.io/cargo-deny/) and [pre-commit](https://pre-commit.com).
Then:

```sh
pre-commit install
./check
```

## Benchmarks

`./bench` asks Plimsoll and a judge the same questions, and compares times, memory and answers. The judge
is MPFR 4.2.2 with GMP 6.3.0, and gmpy2 with the same two for calls from Python. They run in a
[podman](https://podman.io) image, which the first run makes in about ten minutes. Every question is
asked in two settings: `best` uses all that this processor can do, and `small` imitates a cheap machine,
with code for any x86-64 processor, one thread and 512 MB of memory.

```sh
./bench --list
./bench mul to_decimal --setting small
```

The questions are in `benchmarks/questions.py`. They were fixed before any tuning, and none is ever
changed or removed.

## Licence

[LGPL-3.0-or-later](COPYING.LESSER), like MPFR. [NOTICE](NOTICE) names the files with code from
other projects.
