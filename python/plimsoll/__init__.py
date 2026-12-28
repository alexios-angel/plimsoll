"""Floating-point numbers of any precision, correctly rounded."""

from plimsoll import _choice  # noqa: F401  # It has to come first.
from plimsoll._native import Context, Flags, LimitReached, Unsupported, build, mpf

__all__ = ["Context", "Flags", "LimitReached", "Unsupported", "build", "mpf"]
