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

## Licence

[LGPL-3.0-or-later](COPYING.LESSER), like MPFR. [NOTICE](NOTICE) names the files with code from
other projects.
