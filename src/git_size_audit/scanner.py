"""Scan a git repository's full history (all refs) and summarise where the bytes are."""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path, PurePosixPath

from . import __version__
from .gitio import (
    GitError,  # noqa: F401 - re-exported for callers/tests
    head_state,
    head_tree_blobs,
    iter_batch_check,
    iter_rev_list_objects,
    resolve_repo,
)
from .sizes import format_size

DEFAULT_MIN_SIZE = 1024 * 1024  # 1 MiB
DEFAULT_TOP = 10


def extension_of(path: str) -> str:
    """Lower-case suffix of a path (``.PNG`` → ``.png``); empty string when there is none."""
    return PurePosixPath(path).suffix.lower()


@dataclass(frozen=True)
class BlobEntry:
    """One unique blob (git stores a blob once no matter how many commits/paths reference it)."""

    sha: str
    size: int
    path: str
    live: bool
    ext: str
    paths: int  # number of paths in HEAD that reference this blob (0 when only in history)

    @property
    def status(self) -> str:
        return "live" if self.live else "deleted"

    @property
    def size_human(self) -> str:
        return format_size(self.size)


@dataclass(frozen=True)
class ExtensionStat:
    ext: str
    blobs: int
    bytes: int


@dataclass(frozen=True)
class GateResult:
    fail_over: int
    largest_size: int
    largest_path: str
    passed: bool

    @property
    def fail_over_human(self) -> str:
        return format_size(self.fail_over)

    @property
    def largest_size_human(self) -> str:
        return format_size(self.largest_size)


@dataclass(frozen=True)
class ScanResult:
    version: str
    repo: str
    branch: str | None
    head: str | None
    min_size: int
    top: int
    object_count: int
    blob_count: int
    blob_bytes: int
    live_blob_count: int
    live_blob_bytes: int
    history_only_blob_count: int
    history_only_blob_bytes: int
    duplicate_blob_count: int
    duplicate_wasted_bytes: int
    matching_blob_count: int
    largest_blobs: tuple[BlobEntry, ...]  # top N blobs with size >= min_size, largest first
    largest_blob: BlobEntry | None  # absolute largest blob regardless of min_size (for the gate)
    extensions: tuple[ExtensionStat, ...]  # all blobs, largest total bytes first
    insights: tuple[str, ...]
    gate: GateResult | None


class _PathRecorder:
    """Tiny iterable that records blob paths from rev-list while feeding ids to batch-check."""

    def __init__(self, repo_path: Path) -> None:
        self.repo_path = repo_path
        self.paths: dict[str, str] = {}

    def __iter__(self):
        for oid, path in iter_rev_list_objects(self.repo_path):
            if path:
                self.paths[oid] = path
            yield oid


def scan_repo(
    repo_arg: str,
    *,
    min_size: int = DEFAULT_MIN_SIZE,
    top: int = DEFAULT_TOP,
    fail_over: int | None = None,
) -> ScanResult:
    """Audit every blob reachable from any ref (all branches, tags, stashes) of ``repo_arg``."""
    if min_size < 0:
        raise ValueError("min_size must not be negative")
    if top < 0:
        raise ValueError("top must not be negative")

    repo = resolve_repo(repo_arg)
    head = head_state(repo)
    head_blobs = head_tree_blobs(repo, head.sha) if head.sha else {}

    recorder = _PathRecorder(repo)
    blob_sizes: dict[str, int] = {}
    object_count = 0
    for oid, obj_type, size in iter_batch_check(repo, recorder):
        object_count += 1
        if obj_type == "blob":
            blob_sizes[oid] = size

    entries: list[BlobEntry] = []
    for oid, size in blob_sizes.items():
        head_paths = head_blobs.get(oid, [])
        if head_paths:
            path = head_paths[0]
            live = True
            path_count = len(head_paths)
        else:
            path = recorder.paths.get(oid, "")
            live = False
            path_count = 0
        entries.append(
            BlobEntry(
                sha=oid,
                size=size,
                path=path,
                live=live,
                ext=extension_of(path),
                paths=path_count,
            )
        )

    # Deterministic order: largest first, then path, then object id.
    entries.sort(key=lambda e: (-e.size, e.path, e.sha))

    blob_count = len(entries)
    blob_bytes = sum(e.size for e in entries)
    live_entries = [e for e in entries if e.live]
    history_only = [e for e in entries if not e.live]
    live_blob_count = len(live_entries)
    live_blob_bytes = sum(e.size for e in live_entries)
    history_only_blob_count = len(history_only)
    history_only_blob_bytes = sum(e.size for e in history_only)

    duplicates = [e for e in live_entries if e.paths > 1]
    duplicate_blob_count = len(duplicates)
    duplicate_wasted_bytes = sum((e.paths - 1) * e.size for e in duplicates)

    ext_totals: dict[str, list[int]] = {}
    for entry in entries:
        bucket = ext_totals.setdefault(entry.ext, [0, 0])
        bucket[0] += 1
        bucket[1] += entry.size
    extensions = tuple(
        sorted(
            (ExtensionStat(ext=ext, blobs=count, bytes=total) for ext, (count, total) in ext_totals.items()),
            key=lambda s: (-s.bytes, s.ext),
        )
    )

    matching = [e for e in entries if e.size >= min_size]
    matching_blob_count = len(matching)
    shown = matching if top == 0 else matching[:top]

    largest = entries[0] if entries else None
    gate: GateResult | None = None
    if fail_over is not None:
        gate = GateResult(
            fail_over=fail_over,
            largest_size=largest.size if largest else 0,
            largest_path=largest.path if largest else "",
            passed=largest is None or largest.size <= fail_over,
        )

    insights: list[str] = []
    if not entries:
        insights.append("No blobs found — this repository has no commits yet.")
    else:
        if history_only:
            insights.append(
                f"{history_only_blob_count} blob(s) ({format_size(history_only_blob_bytes)}) are reachable from "
                "history but not from HEAD — files deleted in a later commit stay in every clone until history "
                "is rewritten."
            )
        if duplicate_blob_count:
            insights.append(
                f"{duplicate_blob_count} blob(s) are referenced by more than one path in HEAD — "
                f"{format_size(duplicate_wasted_bytes)} is wasted on duplicate checkouts of identical content."
            )
        if extensions and blob_bytes:
            top_ext = extensions[0]
            share = round(top_ext.bytes * 100 / blob_bytes)
            if share >= 50 and blob_count > 1:
                insights.append(
                    f"{top_ext.ext or '(no extension)'} is the dominant extension: {format_size(top_ext.bytes)} "
                    f"({share}% of unique blob bytes, {top_ext.blobs} blob(s))."
                )
        if largest is not None and blob_bytes and largest.size * 100 / blob_bytes >= 25 and blob_count > 1:
            share = largest.size * 100 / blob_bytes
            insights.append(
                f"A single blob ({largest.path or '(unknown path)'}, {format_size(largest.size)}) holds "
                f"{share:.0f}% of all unique blob bytes."
            )
        if largest is not None and largest.size < min_size:
            insights.append(
                f"No blob reaches the {format_size(min_size)} threshold — the largest is "
                f"{format_size(largest.size)} ({largest.path or '(unknown path)'})."
            )

    return ScanResult(
        version=__version__,
        repo=repo_arg,
        branch=head.branch,
        head=head.sha,
        min_size=min_size,
        top=top,
        object_count=object_count,
        blob_count=blob_count,
        blob_bytes=blob_bytes,
        live_blob_count=live_blob_count,
        live_blob_bytes=live_blob_bytes,
        history_only_blob_count=history_only_blob_count,
        history_only_blob_bytes=history_only_blob_bytes,
        duplicate_blob_count=duplicate_blob_count,
        duplicate_wasted_bytes=duplicate_wasted_bytes,
        matching_blob_count=matching_blob_count,
        largest_blobs=tuple(shown),
        largest_blob=largest,
        extensions=extensions,
        insights=tuple(insights),
        gate=gate,
    )
