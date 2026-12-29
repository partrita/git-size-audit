from __future__ import annotations

import os
import subprocess
from pathlib import Path

import pytest

BASE_ENV = {
    "GIT_AUTHOR_NAME": "Test Author",
    "GIT_AUTHOR_EMAIL": "test@example.com",
    "GIT_COMMITTER_NAME": "Test Author",
    "GIT_COMMITTER_EMAIL": "test@example.com",
    "GIT_AUTHOR_DATE": "2026-01-01T00:00:00Z",
    "GIT_COMMITTER_DATE": "2026-01-01T00:00:00Z",
    "GIT_CONFIG_GLOBAL": os.devnull,
    "GIT_CONFIG_SYSTEM": os.devnull,
}


class RepoBuilder:
    """Builds a throwaway git repository with deterministic commits."""

    def __init__(self, path: Path) -> None:
        self.path = path

    def git(self, *args: str) -> str:
        env = dict(os.environ)
        env.update(BASE_ENV)
        proc = subprocess.run(
            ["git", "-C", str(self.path), *args],
            capture_output=True,
            text=True,
            env=env,
            check=False,
        )
        if proc.returncode != 0:
            raise AssertionError(f"git {' '.join(args)} failed ({proc.returncode}): {proc.stderr}")
        return proc.stdout

    def write(self, rel: str, content: bytes | str) -> None:
        target = self.path / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        if isinstance(content, str):
            content = content.encode("utf-8")
        target.write_bytes(content)

    def commit(self, message: str = "commit") -> str:
        self.git("add", "-A")
        self.git("commit", "-q", "-m", message)
        return self.git("rev-parse", "HEAD").strip()

    def rm(self, rel: str) -> None:
        self.git("rm", "-q", rel)


def _init_repo(path: Path) -> RepoBuilder:
    env = dict(os.environ)
    env.update(BASE_ENV)
    path.mkdir(parents=True)
    subprocess.run(
        ["git", "init", "-q", "-b", "main", str(path)],
        check=True,
        capture_output=True,
        text=True,
        env=env,
    )
    return RepoBuilder(path)


@pytest.fixture
def repo_factory(tmp_path):
    counter = {"n": 0}

    def _make(name: str = "repo") -> RepoBuilder:
        counter["n"] += 1
        return _init_repo(tmp_path / f"{name}-{counter['n']}")

    return _make


@pytest.fixture
def repo(repo_factory) -> RepoBuilder:
    return repo_factory()
