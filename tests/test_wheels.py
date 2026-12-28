"""Tests the choice between two builds, and the script that puts both into one wheel.

From Sorrel, tests/test_wheels.py (Alexios Angel, 2026, LGPL-3.0-or-later).
"""

import os
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

import plimsoll
import pytest
from plimsoll import _native

ROOT = Path(__file__).resolve().parent.parent
sys.path.append(str(ROOT / "tools"))

import wheels  # noqa: E402


def which(folder, **more):
    """Imports the package that is in this folder, and says from where it took the library."""
    program = "import plimsoll as p; print(p._native.__file__, p.Context(prec=53).fdiv(1, 3))"
    env = {name: value for name, value in os.environ.items() if name != "PLIMSOLL_BUILD"}
    done = subprocess.run([sys.executable, "-c", program], cwd=folder, env=env | more,
                          check=True, capture_output=True, text=True)  # fmt: skip
    path, number = done.stdout.rsplit(maxsplit=1)
    assert number == "0.3333333333333333"
    return Path(path).relative_to(folder.resolve() / "plimsoll").parent.as_posix()


def test_the_build_that_was_asked_for_runs():
    expected = os.environ.get("PLIMSOLL_BUILD", plimsoll.build())
    assert plimsoll.build() == expected
    assert _native.best_build() in {expected, "fast"}


@pytest.mark.skipif(not Path("/proc/cpuinfo").exists(), reason="only Linux has this file")
def test_the_processor_is_asked():
    features = set(Path("/proc/cpuinfo").read_text().split())
    expected = "fast" if features >= {"avx2", "bmi2", "fma", "movbe", "adx"} else "plain"
    assert _native.best_build() == expected


@pytest.mark.skipif(_native.best_build() != "fast", reason="it needs a newer processor")
def test_the_best_build_is_taken_if_it_is_there(tmp_path):
    package, library = tmp_path / "plimsoll", Path(_native.__file__)
    ignored = shutil.ignore_patterns("_native.*[!i]", "fast", "__pycache__")
    shutil.copytree(Path(plimsoll.__file__).parent, package, ignore=ignored)
    shutil.copy(library, package)
    assert which(tmp_path) == "."
    (package / "fast").mkdir()
    shutil.copy(library, package / "fast")
    assert which(tmp_path) == "fast"
    assert which(tmp_path, PLIMSOLL_BUILD="plain") == "."


def test_a_wheel_with_two_builds(tmp_path):
    plain, newer, both = (tmp_path / name for name in ("plain", "newer", "both"))
    for path, code in ((plain, "old"), (newer, "new")):
        with zipfile.ZipFile(path, "w") as wheel:
            wheel.writestr("plimsoll/_native.abi3.so", code)
            wheel.writestr("plimsoll/_native.pyi", "")
            wheel.writestr("plimsoll-1.dist-info/RECORD", "plimsoll/_native.abi3.so,sha256=x,3\n")
    wheels.join(plain, newer, both)
    with zipfile.ZipFile(both) as wheel:
        assert wheel.read("plimsoll/_native.abi3.so") == b"old"
        assert wheel.read("plimsoll/fast/_native.abi3.so") == b"new"
        assert wheel.namelist()[-1] == "plimsoll-1.dist-info/RECORD"
        record = wheel.read("plimsoll-1.dist-info/RECORD").decode()
    # printf new | openssl dgst -sha256 -binary | basenc --base64url
    digest = "EVB6Di9eadXfpApiob17buV-a82FxnybhDGzb_8hxDc"
    assert f"plimsoll/fast/_native.abi3.so,sha256={digest},3" in record.splitlines()
    assert record.count("\n") == 2
