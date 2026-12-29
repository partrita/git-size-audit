"""Thin, read-only wrappers around the git CLI — the only external tool this package calls.

Nothing here writes to the repository: every invocation is a read-only plumbing command
(``rev-parse``, ``rev-list``, ``cat-file --batch-check``, ``ls-tree``, ``symbolic-ref``).
Blob *contents* are never read; only object headers (id, type, size).
"""

from __future__ import annotations

import subprocess
import tempfile
from collections.abc import Iterable, Iterator
from dataclasses import dataclass
from pathlib import Path


class GitError(RuntimeError):
    """Raised when git cannot be run, the path is not a repository, or git exits non-zero."""


def _cmd(repo: Path, *args: str) -> list[str]:
    return ["git", "-C", str(repo), *args]


def _run(repo: Path, *args: str) -> subprocess.CompletedProcess[str]:
    try:
        return subprocess.run(_cmd(repo, *args), capture_output=True, text=True, check=False)
    except FileNotFoundError as exc:  # git itself is missing
        raise GitError("git executable not found on PATH") from exc


def run_git(repo: Path, *args: str) -> str:
    """Run a read-only git command and return stdout, raising :class:`GitError` on failure."""
    proc = _run(repo, *args)
    if proc.returncode != 0:
        detail = proc.stderr.strip() or proc.stdout.strip() or f"exit code {proc.returncode}"
        raise GitError(f"git {' '.join(args)} failed: {detail}")
    return proc.stdout


def resolve_repo(path: str) -> Path:
    """Validate that ``path`` is a directory inside a git repository (or a bare repository)."""
    candidate = Path(path).expanduser()
    if not candidate.exists():
        raise GitError(f"path does not exist: {path}")
    if not candidate.is_dir():
        raise GitError(f"not a directory: {path}")
    resolved = candidate.resolve()
    proc = _run(resolved, "rev-parse", "--git-dir")
    if proc.returncode != 0:
        raise GitError(f"not a git repository: {path}")
    return resolved


@dataclass(frozen=True)
class HeadState:
    """Where HEAD points. ``sha`` is ``None`` for an unborn branch (no commits yet)."""

    sha: str | None
    branch: str | None


def head_state(repo: Path) -> HeadState:
    proc = _run(repo, "rev-parse", "--verify", "--quiet", "HEAD")
    sha = proc.stdout.strip() if proc.returncode == 0 else ""
    branch_proc = _run(repo, "symbolic-ref", "--quiet", "--short", "HEAD")
    branch = branch_proc.stdout.strip() if branch_proc.returncode == 0 else ""
    return HeadState(sha=sha or None, branch=branch or None)


def iter_rev_list_objects(repo: Path) -> Iterator[tuple[str, str]]:
    """Yield ``(object_id, path)`` for every object reachable from any ref (``git rev-list --objects --all``).

    Objects referenced by several paths are emitted once by git; the path is the one git reports
    (for blobs that are not in HEAD this is the path the blob was committed under).
    """
    try:
        proc = subprocess.Popen(
            _cmd(repo, "rev-list", "--objects", "--all"),
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
    except FileNotFoundError as exc:
        raise GitError("git executable not found on PATH") from exc
    assert proc.stdout is not None and proc.stderr is not None
    rc = 0
    stderr = ""
    try:
        for raw_line in proc.stdout:
            line = raw_line.rstrip("\n")
            if not line:
                continue
            oid, _, path = line.partition(" ")
            yield oid, path
    finally:
        proc.stdout.close()
        stderr = proc.stderr.read()
        proc.stderr.close()
        rc = proc.wait()
    if rc != 0:
        raise GitError(f"git rev-list --objects --all failed: {stderr.strip() or f'exit code {rc}'}")


def iter_batch_check(repo: Path, object_ids: Iterable[str]) -> Iterator[tuple[str, str, int]]:
    """Yield ``(object_id, object_type, size)`` using ``git cat-file --batch-check``.

    The ids are first spooled to an unlinked temporary file that becomes git's stdin, so large
    repositories never deadlock on a full pipe and object contents are never loaded.
    Lines for missing objects (``<id> missing``) are skipped.
    """
    with tempfile.TemporaryFile(mode="w+", encoding="ascii") as spool:
        for oid in object_ids:
            spool.write(oid)
            spool.write("\n")
        spool.seek(0)
        try:
            proc = subprocess.Popen(
                _cmd(
                    repo,
                    "cat-file",
                    "--batch-check=%(objectname) %(objecttype) %(objectsize)",
                ),
                stdin=spool,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
            )
        except FileNotFoundError as exc:
            raise GitError("git executable not found on PATH") from exc
        assert proc.stdout is not None and proc.stderr is not None
        rc = 0
        stderr = ""
        try:
            for raw_line in proc.stdout:
                parts = raw_line.split()
                if len(parts) != 3 or parts[1] not in {"blob", "tree", "commit", "tag"}:
                    continue
                yield parts[0], parts[1], int(parts[2])
        finally:
            proc.stdout.close()
            stderr = proc.stderr.read()
            proc.stderr.close()
            rc = proc.wait()
        if rc != 0:
            raise GitError(f"git cat-file --batch-check failed: {stderr.strip() or f'exit code {rc}'}")


def head_tree_blobs(repo: Path, head_sha: str) -> dict[str, list[str]]:
    """Map blob id → list of paths reachable from ``head_sha`` (``git ls-tree -r -z``)."""
    output = run_git(repo, "ls-tree", "-r", "-z", head_sha)
    blobs: dict[str, list[str]] = {}
    for entry in output.split("\0"):
        if not entry:
            continue
        meta, sep, path = entry.partition("\t")
        if not sep:
            continue
        fields = meta.split()
        if len(fields) < 3:
            continue
        _mode, obj_type, oid = fields[0], fields[1], fields[2]
        if obj_type != "blob":
            continue  # submodules (type "commit")
        blobs.setdefault(oid, []).append(path)
    return blobs
