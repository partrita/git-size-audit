import json
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
EXAMPLES = ROOT / "examples"
OUTPUTS = ("report.txt", "report.md", "report.json", "suggest.txt")


def _run_demo(tmp_path: Path) -> subprocess.CompletedProcess[str]:
    env = dict(os.environ)
    env["GIT_SIZE_AUDIT_DEMO_OUT"] = str(tmp_path)
    env["GIT_SIZE_AUDIT_BIN"] = f"{sys.executable} -m git_size_audit"
    env["PYTHON"] = sys.executable
    return subprocess.run(
        ["bash", str(EXAMPLES / "run_demo.sh")],
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )


def test_run_demo_reproduces_committed_examples(tmp_path):
    result = _run_demo(tmp_path)
    assert result.returncode == 0, result.stderr
    assert "examples regenerated" in result.stdout
    for name in OUTPUTS:
        fresh = (tmp_path / name).read_text(encoding="utf-8")
        committed = (EXAMPLES / name).read_text(encoding="utf-8")
        assert fresh == committed, f"{name} is stale — rerun examples/run_demo.sh"


def test_committed_report_json():
    payload = json.loads((EXAMPLES / "report.json").read_text(encoding="utf-8"))
    assert payload["tool"] == "git-size-audit"
    assert payload["version"] == "0.1.0"
    assert payload["repo"] == "."
    assert payload["branch"] == "main"
    assert payload["min_size"] == 1024 * 1024
    assert payload["top"] == 3
    assert payload["gate"] is None

    summary = payload["summary"]
    assert summary["blobs"] == 9
    assert summary["matching_blobs"] == 4
    assert summary["live_blobs"] == 6
    assert summary["history_only_blobs"] == 3
    assert summary["history_only_bytes"] == 5_452_608  # 3 MiB dump + old report + old .gitignore
    assert summary["duplicate_blobs"] == 1
    assert summary["duplicate_wasted_bytes"] == 1_572_864

    top = payload["largest_blobs"]
    assert [b["path"] for b in top] == ["models/weights.npy", "data/training_dump.bin", "docs/report.pdf"]
    assert top[0]["status"] == "live" and top[0]["size"] == 6_291_456
    assert top[1]["status"] == "deleted" and top[1]["size"] == 3_145_728
    assert top[2]["status"] == "deleted" and top[2]["size"] == 2_306_864

    assert payload["extensions"][0]["ext"] == ".npy"
    assert payload["extensions"][0]["bytes"] == 6_291_456
    assert any("reachable from history but not from HEAD" in i for i in payload["insights"])
    assert any("more than one path in HEAD" in i for i in payload["insights"])


def test_committed_reports_do_not_leak_temp_paths():
    for name in OUTPUTS:
        text = (EXAMPLES / name).read_text(encoding="utf-8")
        assert "/tmp" not in text, f"{name} leaks a temp path"
        assert "demo-repo" not in text, f"{name} leaks the temp repo name"


def test_committed_text_and_markdown_reports():
    text = (EXAMPLES / "report.txt").read_text(encoding="utf-8")
    assert "showing top 3 of 4 matching blobs" in text
    assert "6.0 MiB" in text and "models/weights.npy" in text
    assert "history only  : 3 blobs, 5.2 MiB" in text
    assert "Duplicate blobs : 1 blob(s), 1.5 MiB wasted on extra paths in HEAD" in text
    assert "Bytes by extension (all 9 blobs)" in text

    md = (EXAMPLES / "report.md").read_text(encoding="utf-8")
    assert md.startswith("# git-size-audit report")
    assert "| 6.0 MiB | live | `.npy` | 1 |" in md
    assert "top 3 of 4 matching blobs" in md


def test_committed_suggestions():
    text = (EXAMPLES / "suggest.txt").read_text(encoding="utf-8")
    assert "READ-ONLY" in text
    assert "git filter-repo --strip-blobs-bigger-than 1M" in text
    assert "git filter-repo --strip-blobs-with-ids strip-ids.txt" in text
    assert "git filter-repo --invert-paths --path data/training_dump.bin" in text
    assert "git filter-repo --invert-paths --path docs/report.pdf" in text
    assert "git rm --cached models/weights.npy" in text
    assert "assets/logo-copy.png  (1.5 MiB, referenced by 2 paths in HEAD)" in text
    assert "git-size-audit scan . --fail-over 1M" in text
