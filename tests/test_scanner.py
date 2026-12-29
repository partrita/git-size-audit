import subprocess

import pytest

from git_size_audit.gitio import GitError
from git_size_audit.scanner import BlobEntry, extension_of, scan_repo
from git_size_audit.sizes import format_size


def _ext_stat(result, ext):
    matches = [s for s in result.extensions if s.ext == ext]
    assert matches, f"extension {ext!r} missing from {[s.ext for s in result.extensions]}"
    return matches[0]


def test_extension_of():
    assert extension_of("models/weights.npy") == ".npy"
    assert extension_of("PHOTO.PNG") == ".png"
    assert extension_of("archive.tar.gz") == ".gz"
    assert extension_of("Makefile") == ""
    assert extension_of(".gitignore") == ""
    assert extension_of("") == ""


def test_scan_separates_live_deleted_and_duplicates(repo):
    repo.write("README.md", "hello\n")
    repo.commit("init")

    repo.write("big/deleted.bin", b"a" * (2 * 1024 * 1024))
    repo.commit("add big")

    repo.rm("big/deleted.bin")
    repo.write("small.txt", "after\n")
    repo.commit("remove big")

    repo.write("assets/logo.png", b"L" * 1_200_000)
    repo.write("assets/logo-copy.png", b"L" * 1_200_000)
    repo.commit("logo twice")

    repo.write("models/weights.npy", b"w" * (3 * 1024 * 1024))
    head = repo.commit("weights")

    result = scan_repo(str(repo.path))

    assert result.repo == str(repo.path)
    assert result.head == head
    assert result.branch == "main"
    assert result.object_count > result.blob_count
    assert result.blob_count == 5  # README, deleted.bin, small.txt, logo, weights
    assert result.blob_bytes == 6_442_892
    assert format_size(result.blob_bytes) == "6.1 MiB"

    assert result.live_blob_count == 4
    assert result.history_only_blob_count == 1
    assert result.history_only_blob_bytes == 2 * 1024 * 1024

    assert result.duplicate_blob_count == 1
    assert result.duplicate_wasted_bytes == 1_200_000

    assert result.min_size == 1024 * 1024
    assert result.matching_blob_count == 3
    assert [e.path for e in result.largest_blobs] == [
        "models/weights.npy",
        "big/deleted.bin",
        "assets/logo-copy.png",
    ]

    weights, deleted, logo = result.largest_blobs
    assert weights.live and weights.status == "live" and weights.paths == 1
    assert weights.ext == ".npy" and weights.size_human == "3.0 MiB"

    assert not deleted.live and deleted.status == "deleted" and deleted.paths == 0
    assert deleted.ext == ".bin" and deleted.size == 2 * 1024 * 1024

    assert logo.live and logo.paths == 2 and logo.size == 1_200_000
    assert result.largest_blob == weights

    # extension totals cover every blob, not only the ones above the threshold
    assert result.extensions[0].ext == ".npy"
    assert result.extensions[0].bytes == 3 * 1024 * 1024 and result.extensions[0].blobs == 1
    png = _ext_stat(result, ".png")
    assert (png.blobs, png.bytes) == (1, 1_200_000)  # duplicate blob counted once
    assert _ext_stat(result, ".bin").bytes == 2 * 1024 * 1024

    joined = "\n".join(result.insights)
    assert "reachable from history but not from HEAD" in joined
    assert "more than one path in HEAD" in joined
    assert "A single blob" in joined
    assert result.gate is None


def test_scan_extension_summary_sorted_by_bytes(repo):
    repo.write("Makefile", "all:\n")
    repo.write("a.txt", "x" * 500)
    repo.write("b.bin", "b" * 3000)
    repo.write("c.tar.gz", "g" * 2000)
    repo.write("D.PNG", "p" * 1000)
    repo.commit("files")

    result = scan_repo(str(repo.path), min_size=0)
    exts = [s.ext for s in result.extensions]
    assert exts[0] == ".bin"
    assert exts[1] == ".gz"
    assert exts[2] == ".png"
    assert "" in exts
    assert ".PNG" not in exts
    for stat in result.extensions:
        assert stat.bytes == next(e.size for e in result.largest_blobs if e.sha and e.ext == stat.ext)


def test_min_size_and_top_truncation(repo):
    repo.write("tiny.txt", "t" * 100)
    repo.write("medium.bin", "m" * 2000)
    repo.write("large.npy", "l" * 2_000_000)
    repo.write("huge.bin", "h" * 3_000_000)
    repo.commit("sizes")

    everything = scan_repo(str(repo.path), min_size=1, top=0)
    assert everything.matching_blob_count == 4
    assert len(everything.largest_blobs) == 4
    assert [e.size for e in everything.largest_blobs] == [3_000_000, 2_000_000, 2000, 100]

    default_cut = scan_repo(str(repo.path))  # min 1 MiB, top 10
    assert default_cut.matching_blob_count == 2
    assert [e.path for e in default_cut.largest_blobs] == ["huge.bin", "large.npy"]

    top_one = scan_repo(str(repo.path), min_size=1, top=1)
    assert top_one.matching_blob_count == 4
    assert [e.path for e in top_one.largest_blobs] == ["huge.bin"]

    above = scan_repo(str(repo.path), min_size=10_000_000)
    assert above.matching_blob_count == 0
    assert above.largest_blobs == ()
    assert above.largest_blob is not None and above.largest_blob.path == "huge.bin"
    assert any("No blob reaches" in i for i in above.insights)


def test_small_repo_insight_and_largest_blob_below_threshold(repo):
    repo.write("a.txt", "a" * 2048)
    repo.commit("small")

    result = scan_repo(str(repo.path))
    assert result.matching_blob_count == 0
    assert result.largest_blobs == ()
    assert result.largest_blob is not None
    assert result.largest_blob.size == 2048
    assert any("No blob reaches the 1.0 MiB threshold" in i for i in result.insights)


def test_empty_repository(repo):
    result = scan_repo(str(repo.path))
    assert result.head is None
    assert result.branch == "main"
    assert result.blob_count == 0
    assert result.blob_bytes == 0
    assert result.largest_blob is None
    assert result.largest_blobs == ()
    assert result.extensions == ()
    assert result.insights == ("No blobs found — this repository has no commits yet.",)
    assert result.gate is None


def test_empty_repository_gate_passes(repo):
    result = scan_repo(str(repo.path), fail_over=1024)
    assert result.gate is not None
    assert result.gate.passed is True
    assert result.gate.largest_size == 0


def test_detached_head_has_no_branch(repo):
    repo.write("root.txt", "r")
    sha = repo.commit("root")
    repo.git("checkout", "-q", "--detach", sha)

    result = scan_repo(str(repo.path))
    assert result.head == sha
    assert result.branch is None
    assert result.live_blob_count == 1


def test_other_branch_blobs_are_scanned_as_history_only(repo):
    repo.write("main.txt", "main")
    repo.commit("main")
    repo.git("checkout", "-q", "-b", "feature")
    repo.write("feature.bin", "f" * 3_000_000)
    repo.commit("feature big file")
    repo.git("checkout", "-q", "main")

    result = scan_repo(str(repo.path))
    assert result.blob_count == 2
    assert result.live_blob_count == 1
    assert result.history_only_blob_count == 1
    assert result.history_only_blob_bytes == 3_000_000
    assert result.largest_blob is not None
    assert result.largest_blob.path == "feature.bin"
    assert not result.largest_blob.live


def test_fail_over_gate_boundaries(repo):
    repo.write("exact.bin", "x" * (1024 * 1024))
    repo.commit("exact 1 MiB")

    at_limit = scan_repo(str(repo.path), fail_over=1024 * 1024)
    assert at_limit.gate is not None
    assert at_limit.gate.passed is True
    assert at_limit.gate.largest_size == 1024 * 1024
    assert at_limit.gate.fail_over_human == "1.0 MiB"

    below = scan_repo(str(repo.path), fail_over=1024 * 1024 - 1)
    assert below.gate is not None
    assert below.gate.passed is False
    assert below.gate.largest_path == "exact.bin"


def test_bare_repository_is_supported(repo, tmp_path):
    repo.write("data.bin", "d" * 2_000_000)
    head = repo.commit("data")
    bare = tmp_path / "clone.git"
    subprocess.run(
        ["git", "clone", "-q", "--bare", str(repo.path), str(bare)],
        check=True,
        capture_output=True,
        text=True,
    )

    result = scan_repo(str(bare))
    assert result.head == head
    assert result.blob_count == 1
    assert result.live_blob_count == 1
    assert result.largest_blob is not None
    assert result.largest_blob.path == "data.bin"


def test_errors_for_bad_paths(tmp_path):
    plain = tmp_path / "not-a-repo"
    plain.mkdir()
    a_file = tmp_path / "file.txt"
    a_file.write_text("x")

    with pytest.raises(GitError, match="does not exist"):
        scan_repo(str(tmp_path / "missing"))
    with pytest.raises(GitError, match="not a directory"):
        scan_repo(str(a_file))
    with pytest.raises(GitError, match="not a git repository"):
        scan_repo(str(plain))


def test_negative_options_rejected(repo):
    repo.write("a.txt", "a")
    repo.commit("a")
    with pytest.raises(ValueError):
        scan_repo(str(repo.path), min_size=-1)
    with pytest.raises(ValueError):
        scan_repo(str(repo.path), top=-1)


def test_scan_is_deterministic(repo):
    repo.write("a.bin", "a" * 1_100_000)
    repo.write("b.bin", "b" * 1_100_000)
    repo.commit("two equal-size blobs")

    first = scan_repo(str(repo.path))
    second = scan_repo(str(repo.path))
    assert first == second
    assert isinstance(first.largest_blobs[0], BlobEntry)
    # equal sizes -> deterministic tie-break by path
    assert [e.path for e in first.largest_blobs] == ["a.bin", "b.bin"]
