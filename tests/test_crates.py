"""The rules for crates: which ones may know each other, no C, no unsafe
code, and no global state.

The checks for C and the table of crates come from Zorn (Alexios Angel, 2026, Apache-2.0 WITH
LLVM-exception).
"""

import json
import re
import subprocess
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# Which other crates of Plimsoll each one may use directly. A new arrow has to be added here.
USES = {
    "plimsoll-base": "",
    "plimsoll-digits": "base",
    "plimsoll-number": "base digits",
    "plimsoll-bench": "base number",
    "plimsoll-py": "number",
}

# Files that may contain unsafe code, and why there is no other way.
UNSAFE: dict[str, str] = {
    "crates/plimsoll-digits/src/rows_x86.rs": (
        "asm! for two chains of carries, which Rust has no words for. With safe loops, products of"
        " 4,096 bits take twice as long as in MPFR"
    ),
    "crates/plimsoll-digits/src/square_x86.rs": (
        "asm! for squares, for the same reason. With only rows_x86.rs in machine code, squares of"
        " 1,024 to 65,536 bits take 1.6 times as long as in MPFR"
    ),
    "crates/plimsoll-py/src/object.rs": (
        "makes the Python object before its value. PyO3's own way copies the value into it, and"
        " sums of 1,000 bits then take 1.8 times as long as in gmpy2"
    ),
}

# Crates that run a program while they are built, and what it does. It has to be read before
# a crate is added here.
BUILD_SCRIPTS: dict[str, str] = {}
C_BUILDERS = {"autotools", "bindgen", "cc", "cmake", "cxx-build", "nasm-rs", "pkg-config", "vcpkg"}


def metadata():
    command = ["cargo", "metadata", "--locked", "--format-version", "1"]
    return json.loads(subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.PIPE).stdout)


def users_of_c(data):
    """The crates that could bring in C, apart from PyO3 and what it needs."""
    nodes = {node["id"]: node["deps"] for node in data["resolve"]["nodes"]}
    todo = [package["id"] for package in data["packages"] if package["source"] is None]
    found, seen = set(), set()
    while todo:
        crate = todo.pop()
        if crate not in seen:
            seen.add(crate)
            todo += [dep["pkg"] for dep in nodes[crate] if dep["name"] != "pyo3"]
    for package in data["packages"]:
        has_script = any("custom-build" in target["kind"] for target in package["targets"])
        is_unread = has_script and package["name"] not in BUILD_SCRIPTS
        is_c = package["links"] or package["name"] in C_BUILDERS
        if package["id"] in seen and (is_c or is_unread):
            found.add(package["name"])
    return found


def test_nothing_builds_or_links_c():
    assert users_of_c(metadata()) == set()


def test_a_crate_with_c_is_noticed():
    changes = [{"links": "z"}, {"name": "cc"}, {"targets": [{"kind": ["custom-build"]}]}]
    for change in changes:
        data = metadata()
        next(p for p in data["packages"] if p["name"] == "plimsoll-base").update(change)
        assert users_of_c(data)


def test_only_the_python_crate_uses_pyo3():
    own = [package for package in metadata()["packages"] if package["source"] is None]
    users = [p["name"] for p in own if any(d["name"] == "pyo3" for d in p["dependencies"])]
    assert users == ["plimsoll-py"]


def test_crates_use_only_what_they_may():
    for package in metadata()["packages"]:
        if package["source"] is None:
            uses = {
                dependency["name"].removeprefix("plimsoll-")
                for dependency in package["dependencies"]
                if dependency["name"].startswith("plimsoll-") and dependency["kind"] != "dev"
            }
            assert uses == set(USES[package["name"]].split()), package["name"]


def test_unsafe_code_is_only_where_it_may_be():
    found = {
        str(path.relative_to(ROOT))
        for path in ROOT.glob("crates/*/src/**/*.rs")
        if re.search(r"^[^/\n]*\bunsafe\b(?!_code)", path.read_text(), re.MULTILINE)
    }
    assert found == set(UNSAFE)


def test_every_crate_forbids_unsafe_code():
    for manifest in ROOT.glob("crates/*/Cargo.toml"):
        name = f"crates/{manifest.parent.name}/"
        if not any(path.startswith(name) for path in UNSAFE):
            assert "[lints]\nworkspace = true" in manifest.read_text(), name


def test_every_file_with_code_has_a_planted_mistake():
    """tests/break.py makes them, and sees whether a test notices."""
    listed = tomllib.loads((ROOT / "tests/breaks.toml").read_text())["break"]
    with_code = {
        str(path.relative_to(ROOT))
        for path in ROOT.glob("crates/*/src/**/*.rs")
        if re.search(r"^[^/\n]*\bfn \w", path.read_text(), re.MULTILINE)
    }
    assert with_code
    assert with_code <= {place["file"] for place in listed}


# A public function, with its documentation and attributes.
PUBLIC = re.compile(r"((?:^ *(?:///|#\[).*\n)*)^ *pub (?:const )?fn ([$\w]+)", re.MULTILINE)


def test_every_public_function_has_an_example():
    """They run as tests. The lint `unreachable_pub` makes sure that `pub` really means public."""
    for name in ("base", "digits", "number"):
        files = ROOT.glob(f"crates/plimsoll-{name}/src/**/*.rs")
        functions = PUBLIC.findall("\n".join(path.read_text() for path in files))
        assert functions
        assert [function for above, function in functions if "```" not in above] == []


# What a call may change is in its arguments. A table that never changes is no state.
STATE = r"\bstatic\s+(mut\b|\w+\s*:[^=]*(Mutex|RwLock|Atomic|Cell|Lock|Lazy))|thread_local!"


def test_nothing_is_global():
    paths = list(ROOT.glob("crates/*/src/**/*.rs"))
    assert paths
    for path in paths:
        code = re.sub(r"//.*", "", path.read_text())
        assert not re.search(STATE, code), path


def test_global_state_is_noticed():
    assert re.search(STATE, "static PI: Mutex<Vec<u64>> = Mutex::new(Vec::new());")
    assert re.search(STATE, "static mut FLAGS: u8 = 0;")
    assert re.search(STATE, "    thread_local! { static A: u8 = 0; }")
    assert not re.search(STATE, "static TABLE: [u64; 2] = [1, 2];")
