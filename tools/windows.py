"""Runs programs on Windows, from Linux inside of it (WSL). `platforms` uses this.

From Sorrel, tools/windows.py (Alexios Angel, 2026, LGPL-3.0-or-later), and runs one more program.
"""

import shutil
import subprocess
import time
from collections.abc import Generator
from contextlib import contextmanager
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FOLDER = "plimsoll-platforms"
# Python and the packages for the tests go into the same folder, so that nothing else is changed.
SCRIPT = r"""@echo off
cd /d "%~dp0"
set TEMP=%CD%
set TMP=%CD%
set UV_CACHE_DIR=%CD%\uv-cache
set UV_PYTHON_INSTALL_DIR=%CD%\uv-python
set PYTHONUTF8=1
set CODE=0
"""


def is_here() -> bool:
    """Whether there is a Windows around this Linux."""
    return shutil.which("cmd.exe") is not None


def cmd(arguments: list[str], folder: Path | str = "/mnt/c", timeout: int = 60) -> tuple[str, int]:
    """Run a command of Windows. Gives what it printed, and its exit code."""
    text, code = "", 1
    # When Windows is busy, WSL sometimes can't start a program there. It says so then, and nothing
    # has run.
    for _ in range(20):
        done = subprocess.run(
            ["cmd.exe", "/c", *arguments],
            cwd=folder,
            timeout=timeout,
            check=False,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )
        text, code = done.stdout.decode(errors="replace").replace("\r\n", "\n"), done.returncode
        if "UtilAcceptVsock" not in text:
            break
        time.sleep(1)
    return text, code


@contextmanager
def folder() -> Generator[Path]:
    """Make a new folder below the one for temporary files of Windows, and delete it at the end."""
    temp = cmd(["echo %TEMP%"])[0].strip()
    place = subprocess.run(["wslpath", "-u", temp], check=True, stdout=subprocess.PIPE, text=True)
    new = Path(place.stdout.strip()) / FOLDER
    # If it is there already, somebody else uses it, and this stops.
    new.mkdir()
    try:
        yield new
    finally:
        shutil.rmtree(new)


def path_in_container(folder: Path) -> str:
    r"""The path C:\a\b as /a/b. Programs of Windows find it there too, on the drive they run from.

    Some tests have the path of the target folder built in, so it has to be the same in both.
    """
    return "/" + "/".join(folder.parts[3:])


def has_uv() -> bool:
    """Whether Windows has uv, which brings Python and the packages for the tests."""
    return cmd(["where uv"])[1] == 0


def test_rust(folder: Path, timeout: int) -> tuple[str, int]:
    """Run all test programs. Gives what they printed, and an exit code."""
    programs = [*folder.glob("*/debug/deps/*.exe"), *folder.glob("examples-*.exe")]
    names = [str(path.relative_to(folder)).replace("/", "\\") for path in sorted(programs)]
    commands = [f'"{name}" --show-output' for name in names]
    return run_all(folder, "rust.cmd", commands, timeout)


def answer(folder: Path, arguments: list[str], timeout: int) -> tuple[str, int]:
    """Answer random questions without a judge."""
    [program] = folder.glob("*/debug/compare.exe")
    line = " ".join([str(program.relative_to(folder)).replace("/", "\\"), *arguments])
    return run_all(folder, "answer.cmd", [line], timeout)


def test_python(folder: Path, timeout: int) -> tuple[str, int]:
    """Install the wheel, and run the Python tests with both builds in it."""
    copy_repository(folder)
    [wheel] = folder.glob("*.whl")
    # Which crates may use which others is no question for Windows, and it would need Cargo there.
    pytest = ("uv run -q --isolated --no-project --python 3.13 --with numpy --with pytest "
              rf"--with {wheel.name} pytest -q --rootdir=repository repository\tests "
              r"--ignore=repository\tests\test_crates.py")  # fmt: skip
    commands = [f"set PLIMSOLL_BUILD={build}&& {pytest}" for build in ("plain", "fast")]
    return run_all(folder, "python.cmd", commands, timeout)


def run_all(folder: Path, name: str, commands: list[str], timeout: int) -> tuple[str, int]:
    """Run these commands one after the other, all of them even if one fails."""
    lines = "".join(f"echo Running {x.replace('&', '^&')}\n{x} || set CODE=1\n" for x in commands)
    (folder / name).write_text(f"{SCRIPT}{lines}exit /b %CODE%\n", newline="\r\n")
    try:
        return cmd([name], folder, timeout)
    except subprocess.TimeoutExpired as error:
        return (error.stdout or b"").decode(errors="replace") + "\ntoo slow\n", 124


def copy_repository(folder: Path) -> None:
    """Copy the files that git knows, for the Python tests."""
    names = subprocess.run(["git", "ls-files", "-z"], cwd=ROOT, check=True, stdout=subprocess.PIPE)
    for name in names.stdout.decode().split("\0"):
        source, target = ROOT / name, folder / "repository" / name
        if name and source.exists():
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, target)
