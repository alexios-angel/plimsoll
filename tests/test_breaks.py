"""The list of planted mistakes has to fit the code. break.py makes them, which takes longer."""

import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BREAKS = tomllib.loads((ROOT / "tests/breaks.toml").read_text())["break"]


def test_every_mistake_still_fits():
    for place in BREAKS:
        text = (ROOT / place["file"]).read_text()
        assert text.count(place["old"]) == 1, place["why"]
        assert place["new"] != place["old"], place["why"]


def test_every_mistake_has_a_name_of_its_own():
    names = [place["why"] for place in BREAKS]
    assert len(names) == len(set(names))
