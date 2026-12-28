"""Follows the three recipes for changes in the README, in a copy of the repository."""

import importlib.util
import os
import re
import shutil
import subprocess
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parent.parent
TREE = ROOT / "target/howtos/tree"
STEP = re.compile(
    r"^(?:New file|In) `(?P<path>[^`]+)`(?:, below `(?P<line>[^`]+)`)?:\n\n"
    r"(?P<fence>`{3,})\S+\n(?P<code>.*?)^(?P=fence)$",
    re.MULTILINE | re.DOTALL,
)


def recipes():
    text = (ROOT / "README.md").read_text(encoding="utf-8")
    parts = re.findall(r"^<details>$(.*?)^</details>$", text, re.MULTILINE | re.DOTALL)
    return [steps for part in parts if (steps := list(STEP.finditer(part)))]


def follow(step):
    path = TREE / step["path"]
    if not step["line"]:
        assert not path.exists(), f"{step['path']} is not new"
        path.write_text(step["code"])
        return
    text, line = path.read_text(), step["line"] + "\n"
    assert text.count("\n" + line) == 1, f"{step['line']} is there {text.count(line)} times"
    path.write_text(text.replace("\n" + line, "\n" + line + step["code"]))


def run(command, **more):
    # What it builds is kept, and nobody else uses it.
    env = os.environ | {"CARGO_TARGET_DIR": str(TREE.parent / "target")} | more
    env.pop("VIRTUAL_ENV", None)
    done = subprocess.run(command.split(), cwd=TREE, env=env, text=True, check=False,
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT)  # fmt: skip
    assert done.returncode == 0, done.stdout
    return done.stdout


def passed(text):
    return sum(int(count) for count in re.findall(r"(\d+) passed", text))


@pytest.fixture(scope="module")
def tree():
    """The repository as it is, with all steps of all recipes."""
    place = importlib.util.spec_from_file_location("breaks", ROOT / "tests/break.py")
    assert place and place.loader
    breaks = importlib.util.module_from_spec(place)
    place.loader.exec_module(breaks)
    breaks.copy_to(TREE)
    found = recipes()
    assert [len(steps) for steps in found] == [3, 3, 3]
    for steps in found:
        for step in steps:
            follow(step)


@pytest.mark.skipif(not shutil.which("cargo"), reason="it needs Rust")
@pytest.mark.usefixtures("tree")
class TestRecipes:
    def test_a_function(self):
        assert passed(run("cargo test --locked -p plimsoll-number --doc average")) == 1

    def test_a_loop_for_one_processor(self):
        for more in ({}, {"RUSTFLAGS": "-C target-cpu=x86-64-v3"}):
            assert passed(run("cargo test --locked -p plimsoll-digits ones::", **more)) == 1

    def test_a_function_for_python(self):
        assert passed(run("uv run --locked pytest -q tests/test_average.py")) == 1
        run("uv run --locked stubtest --mypy-config-file pyproject.toml plimsoll._native")

    def test_the_style(self):
        run("cargo fmt --check")
        run("cargo clippy --locked -p plimsoll-py -- -D warnings")
        run("uv run --locked ruff check .")
