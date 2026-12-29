"""Byte-size parsing and formatting helpers (binary units, 1 KiB = 1024 B)."""

from __future__ import annotations

import re

_UNITS = {
    "": 1,
    "b": 1,
    "k": 1024,
    "kb": 1024,
    "kib": 1024,
    "m": 1024**2,
    "mb": 1024**2,
    "mib": 1024**2,
    "g": 1024**3,
    "gb": 1024**3,
    "gib": 1024**3,
    "t": 1024**4,
    "tb": 1024**4,
    "tib": 1024**4,
}

_SIZE_RE = re.compile(r"^\s*(\d+(?:\.\d+)?)\s*([a-zA-Z]*)\s*$")
_DISPLAY_UNITS = ("KiB", "MiB", "GiB", "TiB", "PiB", "EiB")


def parse_size(text: str) -> int:
    """Parse ``1024``, ``512K``, ``1.5M``, ``2 GiB`` … into a byte count.

    Units are binary (1 KiB = 1024 bytes), matching ``git filter-repo --strip-blobs-bigger-than``.
    Raises ``ValueError`` for anything that is not a non-negative number with a known unit.
    """
    if not isinstance(text, str):
        raise ValueError(f"invalid size: {text!r}")
    match = _SIZE_RE.match(text)
    if not match:
        raise ValueError(f"invalid size: {text!r} (examples: 1024, 512K, 1.5M, 2GiB)")
    number, unit = match.groups()
    multiplier = _UNITS.get(unit.lower())
    if multiplier is None:
        raise ValueError(f"unknown size unit {unit!r} (use B, K/KiB, M/MiB, G/GiB, T/TiB)")
    return int(round(float(number) * multiplier))


def format_size(num_bytes: int) -> str:
    """Format a byte count for humans: ``0 B``, ``512 B``, ``12.4 MiB``."""
    if num_bytes < 0:
        raise ValueError("size must not be negative")
    if num_bytes < 1024:
        return f"{num_bytes} B"
    value = float(num_bytes)
    for index, unit in enumerate(_DISPLAY_UNITS):
        value /= 1024.0
        if index == len(_DISPLAY_UNITS) - 1 or round(value, 1) < 1024.0:
            return f"{value:.1f} {unit}"
    raise AssertionError("unreachable")


def git_size_arg(num_bytes: int) -> str:
    """Render a byte count the way git-filter-repo accepts it (``1M``, ``512K``, ``10G``, or raw bytes)."""
    if num_bytes < 0:
        raise ValueError("size must not be negative")
    if num_bytes == 0:
        return "0"
    for suffix, multiplier in (("T", 1024**4), ("G", 1024**3), ("M", 1024**2), ("K", 1024)):
        if num_bytes % multiplier == 0:
            return f"{num_bytes // multiplier}{suffix}"
    return str(num_bytes)
