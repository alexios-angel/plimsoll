# Instructions for AI assistants

- Run `./check` before you say that something works. CI runs the same script.
- A wrong bit is the worst fault that Plimsoll can have. Mend it before anything else, and keep the
  question as a small test.
- When something is missing, refuse it by its name. Never return a guess.
- Explain every error bound next to the code, so that a reader can check it. Say why the loop of a new
  function ends.
- Break new code on purpose, and see that a test notices.
- No input may make the library panic. Errors are a `Result`. NaN and infinity are ordinary values.
- Nothing is global. Precision, rounding, flags, limits and constants belong to a `Context`.
- Crates depend on each other one way only. The table is in `tests/test_crates.py`.
- No crate that compiles or links C. Unsafe code only where a benchmark needs it after safe versions
  were measured. The same test holds the list.
- Code may be ported from MPFR, GMP, FLINT and other projects under the LGPL-3.0-or-later or a
  permissive licence. The file keeps their copyright lines and says what was changed, and `NOTICE`
  gets a line. From code that is under the LGPL-3.0-only or the GPL, take ideas but no code.
- MPFR is for tests and comparisons. Plimsoll never calls it.
- The benchmarks are fixed. Add new ones, but never change or remove one.
- Programs read their arguments with `clap` in Rust, without its `derive` feature, and with `argparse`
  in Python.
- Change the README when a command or its behaviour changes.

## Commits

- Hooks check each commit. When one is refused, read every line of the list, mend the message or
  the code, and commit again. Never use `--no-verify`.
- Write `area: do x` as the subject, at most 75 characters. Then say why the change is made, and
  after that what it does, wrapped at 72.
- Write for a reader who has this repository and nothing else. Name no step of a plan, no file that
  git does not track, and nothing that was said in a conversation.
- One logical change to a commit. Do not add a `Signed-off-by` line.
- End with `Co-Authored-By: <your model and version> <noreply@your-maker>`. Name the model, not the
  tool that runs it.
