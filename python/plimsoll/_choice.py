"""Takes the fastest build that this processor can run, if the package has more than one.

`tools/wheels.py` puts the build for any x86-64 processor in the usual place, and the other one into
the folder `fast`. The first one is loaded in any case, because it knows how to ask the processor.
Then the other one takes its place, before anything has been computed.

From Sorrel, python/sorrel/_choice.py (Alexios Angel, 2026, LGPL-3.0-or-later).
"""

import importlib
import os
import sys
from pathlib import Path

import plimsoll
from plimsoll import _native

folder = Path(__file__).parent / _native.best_build()
if folder.is_dir() and os.environ.get("PLIMSOLL_BUILD") != "plain":
    plimsoll.__path__.insert(0, str(folder))
    del sys.modules["plimsoll._native"]
    importlib.import_module("plimsoll._native")
