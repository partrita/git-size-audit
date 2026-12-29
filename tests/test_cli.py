import json
import subprocess
import sys

import pytest

from git_size_audit import __version__
from git_size_audit.cli import main


@pytest.fixture
def repo_with_big(repo):
    repo.write("README.md", "hello\n")
    repo.commit("init")
    repo.write("models/weights.npy", b"w" * (3 * 1024 * 1024))
    repo.commit("weights")
    return repo


def test_version_command(capsys):
    assert main(["version"]) == 0
    assert capsys.readouterr().out == f"git-size-audit {__version__}\n"


def test_dash_dash_version_flag(capsys):
    with pytest.raises(SystemExit) as excinfo:
        main(["--version"])
    assert excinfo.value.code == 0
    assert __version__ in capsys.readouterr().out


def test_scan_text_stdout(repo_with_big, capsys):
    assert main(["scan", str(repo_with_big.path)]) == 0
    out = capsys.readouterr().out
    assert "repository size audit" in out
    assert "models/weights.npy" in out
    assert "3.0 MiB" in out


def test_scan_defaults_to_current_directory(repo_with_big, monkeypatch, capsys):
    monkeypatch.chdir(repo_with_big.path)
    assert main(["scan"]) == 0
    out = capsys.readouterr().out
    assert "Repository      : ." in out
    assert "models/weights.npy" in out


def test_scan_json_stdout(repo_with_big, capsys):
    assert main(["scan", str(repo_with_big.path), "--format", "json", "--top", "0"]) == 0
    payload = json.loads(capsys.readouterr().out)
    assert payload["tool"] == "git-size-audit"
    assert payload["largest_blobs"][0]["path"] == "models/weights.npy"
    assert payload["top"] == 0


def test_scan_markdown_stdout(repo_with_big, capsys):
    assert main(["scan", str(repo_with_big.path), "--format", "markdown"]) == 0
    out = capsys.readouterr().out
    assert out.startswith("# git-size-audit report")


def test_scan_output_file(repo_with_big, tmp_path, capsys):
    out_file = tmp_path / "report.json"
    assert main(["scan", str(repo_with_big.path), "--format", "json", "--output", str(out_file)]) == 0
    captured = capsys.readouterr()
    assert captured.out == ""
    assert f"wrote {out_file}" in captured.err
    payload = json.loads(out_file.read_text(encoding="utf-8"))
    assert payload["summary"]["blobs"] == 2


def test_scan_fail_over_exits_1(repo_with_big, capsys):
    assert main(["scan", str(repo_with_big.path), "--fail-over", "1M"]) == 1
    captured = capsys.readouterr()
    assert "Fail-over gate  : FAIL" in captured.out
    assert "fail-over exceeded: largest blob 3.0 MiB > 1.0 MiB (models/weights.npy)" in captured.err


def test_scan_fail_over_passes(repo_with_big, capsys):
    assert main(["scan", str(repo_with_big.path), "--fail-over", "4M"]) == 0
    captured = capsys.readouterr()
    assert "Fail-over gate  : PASS" in captured.out
    assert captured.err == ""


def test_scan_fail_over_with_output_still_exits_1(repo_with_big, tmp_path, capsys):
    out_file = tmp_path / "report.md"
    assert main(["scan", str(repo_with_big.path), "--fail-over", "1M", "--format", "markdown", "--output", str(out_file)]) == 1
    assert "FAIL" in out_file.read_text(encoding="utf-8")
    assert "fail-over exceeded" in capsys.readouterr().err


def test_scan_errors_exit_2(repo_with_big, tmp_path, capsys):
    missing = tmp_path / "missing-repo"
    assert main(["scan", str(missing)]) == 2
    assert "does not exist" in capsys.readouterr().err

    plain = tmp_path / "plain"
    plain.mkdir()
    assert main(["scan", str(plain)]) == 2
    assert "not a git repository" in capsys.readouterr().err


def test_scan_unwritable_output_exits_2(repo_with_big, capsys):
    assert main(["scan", str(repo_with_big.path), "--output", str(repo_with_big.path)]) == 2
    assert "cannot write" in capsys.readouterr().err


@pytest.mark.parametrize(
    "argv",
    [
        ["scan", ".", "--format", "yaml"],
        ["scan", ".", "--min-size", "bogus"],
        ["scan", ".", "--fail-over", "10XB"],
        ["scan", ".", "--top", "-1"],
        ["scan", ".", "--top", "abc"],
        ["suggest", ".", "--min-size", "nope"],
        [],
    ],
)
def test_bad_options_exit_2_via_argparse(argv, capsys):
    with pytest.raises(SystemExit) as excinfo:
        main(argv)
    assert excinfo.value.code == 2


def test_suggest_stdout_and_output(repo_with_big, tmp_path, capsys):
    assert main(["suggest", str(repo_with_big.path)]) == 0
    out = capsys.readouterr().out
    assert "git filter-repo --strip-blobs-bigger-than 1M" in out

    out_file = tmp_path / "suggest.txt"
    assert main(["suggest", str(repo_with_big.path), "--output", str(out_file)]) == 0
    captured = capsys.readouterr()
    assert captured.out == ""
    assert out_file.read_text(encoding="utf-8") == out


def test_suggest_errors_exit_2(tmp_path, capsys):
    missing = tmp_path / "nope"
    assert main(["suggest", str(missing)]) == 2
    assert "does not exist" in capsys.readouterr().err


def test_python_module_entrypoint_version():
    result = subprocess.run(
        [sys.executable, "-m", "git_size_audit", "version"],
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 0
    assert result.stdout == "git-size-audit 0.1.0\n"
