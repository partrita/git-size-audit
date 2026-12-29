import json

import pytest

from git_size_audit.render import render, render_json, render_markdown, render_text, to_dict
from git_size_audit.scanner import scan_repo


@pytest.fixture
def sample(repo):
    repo.write("README.md", "hello\n")
    repo.commit("init")
    repo.write("big/deleted.bin", b"a" * 2_000_000)
    repo.commit("add big")
    repo.rm("big/deleted.bin")
    repo.commit("remove big")
    repo.write("models/weights.npy", b"w" * 3_000_000)
    repo.commit("weights")
    return scan_repo(str(repo.path), top=1)


def test_text_report_contains_summary_tables_and_insights(sample):
    text = render_text(sample)
    assert text.startswith("git-size-audit 0.1.0 — repository size audit\n")
    assert f"Repository      : {sample.repo}\n" in text
    assert f"HEAD            : {sample.head[:12]} (main)\n" in text
    assert "Scope           : all refs (git rev-list --objects --all)" in text
    assert "Unique blob data:" in text
    assert "history only  : 1 blobs, 1.9 MiB" in text
    assert "Threshold       : 1.0 MiB (showing top 1 of 2 matching blobs)" in text
    assert "Fail-over gate" not in text
    assert "Largest blobs (>=1.0 MiB)" in text
    assert "models/weights.npy" in text
    assert "big/deleted.bin" not in text  # truncated by --top 1
    assert "top 1 of 2 matching blobs; use --top 0 for all" in text
    assert "Bytes by extension (all 3 blobs)" in text
    assert "Insights" in text
    assert "reachable from history but not from HEAD" in text
    assert text.endswith("\n")
    assert render_text(sample) == text  # deterministic


def test_text_report_gate_pass_and_fail(repo):
    repo.write("weights.npy", b"w" * (3 * 1024 * 1024))
    repo.commit("weights")

    failing = scan_repo(str(repo.path), fail_over=2_000_000)
    text = render_text(failing)
    assert "Fail-over gate  : FAIL (largest blob 3.0 MiB > 1.9 MiB: weights.npy)" in text

    passing = scan_repo(str(repo.path), fail_over=4_000_000)
    assert "Fail-over gate  : PASS (largest blob 3.0 MiB <= 3.8 MiB)" in render_text(passing)


def test_text_report_without_matches(repo):
    repo.write("small.txt", "hello")
    repo.commit("small")
    text = render_text(scan_repo(str(repo.path)))
    assert "No blobs >= 1.0 MiB." in text
    assert "all 0 matching blobs shown" in text
    assert "No blob reaches the 1.0 MiB threshold" in text


def test_empty_repo_text_report(repo):
    text = render_text(scan_repo(str(repo.path)))
    assert "HEAD            : (no commits)" in text
    assert "Objects scanned : 0 (0 blobs)" in text
    assert "(no blobs)" in text
    assert "No blobs found — this repository has no commits yet." in text


def test_json_report_structure(sample):
    payload = json.loads(render_json(sample))
    assert payload["tool"] == "git-size-audit"
    assert payload["version"] == "0.1.0"
    assert payload["repo"] == sample.repo
    assert payload["head"] == sample.head
    assert payload["branch"] == "main"
    assert payload["min_size"] == 1024 * 1024
    assert payload["top"] == 1
    summary = payload["summary"]
    assert summary["blobs"] == 3
    assert summary["live_blobs"] == 2
    assert summary["history_only_blobs"] == 1
    assert summary["history_only_bytes"] == 2_000_000
    assert summary["duplicate_blobs"] == 0
    assert summary["matching_blobs"] == 2
    assert len(payload["largest_blobs"]) == 1
    first = payload["largest_blobs"][0]
    assert first == {
        "sha": sample.largest_blobs[0].sha,
        "size": 3_000_000,
        "size_human": "2.9 MiB",
        "status": "live",
        "ext": ".npy",
        "paths": 1,
        "path": "models/weights.npy",
    }
    assert payload["extensions"][0]["ext"] == ".npy"
    assert payload["insights"] == list(sample.insights)
    assert payload["gate"] is None
    assert render_json(sample) == render_json(sample)


def test_json_report_gate_block(repo):
    repo.write("weights.npy", b"w" * 3_000_000)
    repo.commit("weights")
    payload = json.loads(render_json(scan_repo(str(repo.path), fail_over=2_000_000)))
    assert payload["gate"] == {
        "fail_over": 2_000_000,
        "fail_over_human": "1.9 MiB",
        "largest_blob": 3_000_000,
        "largest_blob_human": "2.9 MiB",
        "largest_path": "weights.npy",
        "passed": False,
    }


def test_to_dict_matches_render_json(sample):
    assert to_dict(sample) == json.loads(render_json(sample))


def test_markdown_report(sample):
    md = render_markdown(sample)
    assert md.startswith("# git-size-audit report\n")
    assert "| Fact | Value |" in md
    assert f"`{sample.head[:12]} (main)`" in md
    assert "## Largest blobs (>=1.0 MiB)" in md
    assert "| Size | Status | Ext | Paths | Blob | Path |" in md
    assert "| 2.9 MiB | live | `.npy` | 1 |" in md
    assert "`models/weights.npy`" in md
    assert "top 1 of 2 matching blobs" in md
    assert "## Bytes by extension" in md
    assert "| `.npy` | 1 | 2.9 MiB |" in md
    assert "## Insights" in md
    assert "Fail-over gate" not in md
    assert render_markdown(sample) == md


def test_markdown_gate_and_empty(repo, repo_factory):
    repo.write("weights.npy", b"w" * 3_000_000)
    repo.commit("weights")
    md = render_markdown(scan_repo(str(repo.path), fail_over=2_000_000))
    assert "| Fail-over gate | **FAIL** — largest blob 2.9 MiB > 1.9 MiB (`weights.npy`) |" in md

    empty_repo = repo_factory("empty")
    empty = render_markdown(scan_repo(str(empty_repo.path)))
    assert "| HEAD | `(no commits)` |" in empty
    assert "No blobs found — this repository has no commits yet." in empty
    assert "No blobs >= 1.0 MiB." in empty
    assert "No blobs." in empty


def test_markdown_escapes_pipe_in_paths(repo_factory):
    repo = repo_factory()
    repo.write("a|b.bin", b"x" * 2_000_000)
    repo.commit("pipe in path")
    md = render_markdown(scan_repo(str(repo.path)))
    assert r"`a\|b.bin`" in md


def test_render_dispatch(sample):
    assert render(sample, "text") == render_text(sample)
    assert render(sample, "json") == render_json(sample)
    assert render(sample, "markdown") == render_markdown(sample)
    with pytest.raises(ValueError):
        render(sample, "yaml")
