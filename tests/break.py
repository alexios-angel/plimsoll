#!/usr/bin/env -S uv run --no-project
"""Breaks the code on purpose, one place at a time, and shows whether a test notices.

The places are in breaks.toml. This works on a copy of the repository in target/broken.
From Ferrule, tests/break.py and tests/repository.py (Alexios Angel, 2026), with other tests and
with a build for newer processors.
"""

import argparse
import filecmp
import os
import shutil
import signal
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TREE = ROOT / "target/broken/tree"
SKIPPED = {".git", ".venv", "scratch", "target"}
FAST = "-C target-cpu=x86-64-v3 -C target-feature=+adx"
# A break can make a test run for ever.
MINUTES = 5


def files(folder: Path) -> set[Path]:
    """Gives every file that matters, relative to the folder."""
    found = set()
    for place, folders, names in os.walk(folder):
        folders[:] = [name for name in folders if name not in SKIPPED]
        # A link to a folder is among the names.
        found |= {Path(place, name).relative_to(folder) for name in names if name not in SKIPPED}
    return found


def copy_to(tree: Path) -> None:
    """Brings a copy up to date. What is the same keeps its date, so cargo builds little."""
    tree.mkdir(parents=True, exist_ok=True)
    wanted = files(ROOT)
    for name in files(tree) - wanted:
        (tree / name).unlink()
    for name in wanted:
        source, copy = ROOT / name, tree / name
        if not copy.exists() or not filecmp.cmp(source, copy, shallow=False):
            copy.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, copy)


def stop(run: subprocess.Popen[bytes]) -> None:
    """Ends a program that still runs, and all that it has started. A test is a child of cargo."""
    if run.returncode is None:
        os.killpg(run.pid, signal.SIGKILL)


def succeeds(place: dict[str, str], *more: str) -> bool:
    """Runs the tests of a place in the copy. What they build stays there too, so that nobody uses
    it by accident."""
    target, flags = ("fast", FAST) if "fast" in place else ("plain", "")
    env = os.environ | {"CARGO_TARGET_DIR": str(TREE.parent / target), "RUSTFLAGS": flags}
    command = ["cargo", "test", "--quiet", "-p", *place["test"].split(), *more]
    if place["test"].startswith("pytest"):
        command = ["uv", "run", "--locked", "--quiet", *place["test"].split(), "--exitfirst"]
    quiet = subprocess.DEVNULL
    with subprocess.Popen(
        command, cwd=TREE, env=env, stdout=quiet, stderr=quiet, start_new_session=True
    ) as run:
        try:
            return run.wait(60 * MINUTES) == 0
        except subprocess.TimeoutExpired:
            return False
        finally:
            stop(run)


def try_break(place: dict[str, str]) -> str:
    """Breaks one place, runs its tests and repairs it. Gives what is wrong with the tests."""
    path = TREE / place["file"]
    text = path.read_text()
    if text.count(place["old"]) != 1:
        return f"the old text is there {text.count(place['old'])} times"
    path.write_text(text.replace(place["old"], place["new"]))
    try:
        if not place["test"].startswith("pytest") and not succeeds(place, "--no-run"):
            return "it doesn't compile"
        return "NOT NOTICED" if succeeds(place) else ""
    finally:
        path.write_text(text)


def main() -> int:
    """Checks the tests as they are first, because one that always fails notices nothing."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--only", default="", help="only breaks with this text in them")
    only = parser.parse_args().only
    listed = tomllib.loads((ROOT / "tests/breaks.toml").read_text())["break"]
    places = [place for place in listed if only in place["why"] + place["file"]]
    copy_to(TREE)
    for place in {(place["test"], "fast" in place): place for place in places}.values():
        if not succeeds(place):
            print(f"these fail already: {place['test']}")
            return 1
    bad = 0
    for place in places:
        problem = try_break(place)
        bad += bool(problem)
        print(f"{problem or 'noticed'}: {place['why']}", flush=True)
    print(f"{len(places) - bad} of {len(places)} breaks were noticed")
    return 1 if bad or not places else 0


if __name__ == "__main__":
    sys.exit(main())
