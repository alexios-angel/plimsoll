# Contributing to Plimsoll

Bug reports, questions and pull requests are welcome. For a larger change, please open an issue first, so
that we can agree on the approach before you put work into it.

## Reporting a wrong result

A wrong bit is the most serious bug that Plimsoll can have. A report needs the function, the operands, the
precision, the rounding mode, and the exponent range if it isn't the default one. The form for issues asks
for these. MPFR's answer to the same question is helpful, but not required.

## Setting up

You need [Rust](https://rustup.rs) 1.91 or newer, [uv](https://docs.astral.sh/uv/),
[cargo-deny](https://embarkstudios.github.io/cargo-deny/) and [pre-commit](https://pre-commit.com). Then:

```sh
pre-commit install
./check
```

`./check` runs everything that CI runs: format, lints, licences, and all tests for a general x86-64 processor
and, if yours has the instructions, for a newer one. It takes a few minutes.

## Finding your way

| To | Look at |
|---|---|
| see how a result is rounded | [`round.rs`](crates/plimsoll-number/src/round.rs) |
| read one operation from start to end | [`divide.rs`](crates/plimsoll-number/src/divide.rs) |
| make long products faster | [`plimsoll-digits`](crates/plimsoll-digits/src), with its thresholds in [`switch.rs`](crates/plimsoll-digits/src/switch.rs) |
| know which crate may use which | [`test_crates.py`](tests/test_crates.py) |
| understand the methods | [How Plimsoll works](docs/how-it-works.md) |

The README has [recipes for the most common changes](README.md#extending-plimsoll): a new function, a function
for Python, and a faster loop for one kind of processor.

## Rules for the code

- **Correctness comes first.** Explain every error bound next to the code that relies on it, so that a reader
  can check it. For a function that computes until its rounding is certain, say why that loop ends.
- **Never guess.** A feature that is missing is refused by its name.
- **No panics.** Errors are a `Result`, whatever the input was. NaN and infinity are ordinary values.
- **No global state.** Precision, rounding, flags, limits and constants belong to a `Context`.
- **No C.** No dependency may build or link C, except for what PyO3 needs.
- **`unsafe` is the last resort.** It needs a benchmark that is slower than MPFR without it, and safe versions
  that were measured. [`test_crates.py`](tests/test_crates.py) holds the list of files that may contain it.
- **Test the tests.** Plant a mistake in new code, see that a test notices it, and add it to
  [`breaks.toml`](tests/breaks.toml).

[AGENTS.md](AGENTS.md) has the same rules in the form that AI assistants read.

## Code from other projects

Code may come from MPFR, GMP, FLINT and other projects under the LGPL-3.0-or-later or a permissive licence.
The file keeps their copyright lines and says what was changed, and [NOTICE](NOTICE) gets a line. Code that is
only available under the GPL or the LGPL-3.0-only can't be used.

## Comparing with MPFR

`./compare` asks Plimsoll and MPFR a million random questions, unless told otherwise. When an answer differs,
it reduces the question to a small one and prints it.

```sh
./compare
./compare fma sqrt --count 10000 --seed 7
```

## Measuring speed

`./bench` asks both libraries the same questions, and compares times, memory and results. It uses two settings:
`best` with everything that this processor offers, and `small`, which imitates an inexpensive machine with code
for any x86-64 processor, one thread and 512 MB of memory. For calls from Python, the reference is gmpy2.

```sh
./bench --list
./bench mul to_decimal --setting small
```

The questions are in [`benchmarks/questions.py`](benchmarks/questions.py). They were fixed before any tuning.
New ones may be added, but none is ever changed or removed.

## Testing other platforms

`./platforms` runs the tests on every platform that this machine can run or emulate, and on Windows itself if you
start it in WSL. Each platform answers the same 100,000 random questions, and the hash of all answers has to be the
same everywhere.

```sh
./platforms
./platforms aarch64 windows
```

These three programs run in [Podman](https://podman.io) containers, on Linux or in WSL. The first run builds the
images, which takes about ten minutes. After a change in `benchmarks/judges`, build them again with
`benchmarks/judges/build`.

`./compare`, and `./bench` in its `best` setting, need an x86-64 processor with AVX2 and ADX, which means one of
about 2015 or later.

## Releases

Raise the version in `Cargo.toml` and in the command for installing in the README. When CI has passed, push a tag with
that version, such as `v0.1.0`. [`release.yml`](.github/workflows/release.yml) then builds the packages for Python, tests
each one on its own platform, and drafts a release with them. Write what is new, and publish it.

## Commits

- The subject has the form `area: do something`, with at most 75 characters. The body says why the change is made,
  and then what it does, wrapped at 72 characters.
- Each commit contains one logical change and passes `./check`.
- The hooks check the style of the message and of the Python code. They also ask for the AI model that helped to
  write a commit. If none did, commit with `SKIP=ai-coauthor git commit`.

By contributing, you agree that your work is distributed under the [LGPL-3.0-or-later](COPYING.LESSER).
