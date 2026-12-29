import pytest

from git_size_audit.scanner import scan_repo
from git_size_audit.suggest import render_suggestions, suggest_cleanup


@pytest.fixture
def sample(repo):
    repo.write("README.md", "hello\n")
    repo.commit("init")
    repo.write("data/deleted.bin", b"a" * 2_000_000)
    repo.commit("add big")
    repo.rm("data/deleted.bin")
    repo.commit("remove big")
    repo.write("models/weights.npy", b"w" * 3_000_000)
    repo.commit("weights")
    return repo


def test_suggest_drafts_filter_repo_commands_without_running_anything(sample):
    before = sample.git("rev-parse", "HEAD").strip()
    text = suggest_cleanup(str(sample.path))

    assert text.startswith("git-size-audit 0.1.0 — cleanup suggestions for ")
    assert "READ-ONLY" in text
    assert "git clone --mirror <repo-url> repo-backup.git" in text
    assert "pipx install git-filter-repo" in text
    assert "git filter-repo --strip-blobs-bigger-than 1M" in text
    assert "git filter-repo --strip-blobs-with-ids strip-ids.txt" in text
    assert "git filter-repo --invert-paths --path data/deleted.bin" in text
    assert "git filter-repo --invert-paths --path models/weights.npy" in text
    assert "git rm --cached models/weights.npy" in text
    assert "git commit -m 'Stop tracking large file models/weights.npy'" in text
    assert "git reflog expire --expire=now --all && git gc --prune=now --aggressive" in text
    assert "git-size-audit scan . --fail-over 1M" in text
    assert "git push --force --all" in text
    assert "git push --force --tags" in text
    assert "java -jar bfg.jar --strip-blobs-bigger-than 1M" in text
    assert "Every collaborator must re-clone" in text

    # full blob ids of every matching blob are listed for the exact cut
    result = scan_repo(str(sample.path), top=0)
    for entry in result.largest_blobs:
        assert entry.sha in text

    # the live file is handled in step 4, the deleted one is not
    step4 = text.split("4. Large files still tracked in HEAD")[1].split("5. Prune locally")[0]
    assert "models/weights.npy" in step4
    assert "data/deleted.bin" not in step4

    # the repository was not modified
    assert sample.git("rev-parse", "HEAD").strip() == before
    assert sample.git("status", "--porcelain") == ""
    assert (sample.path / "models/weights.npy").exists()


def test_suggest_quotes_paths_with_spaces(sample):
    sample.write("my dir/big file.bin", b"b" * 2_000_000)
    sample.commit("spaced path")
    text = suggest_cleanup(str(sample.path))
    assert "git filter-repo --invert-paths --path 'my dir/big file.bin'" in text
    assert "git rm --cached 'my dir/big file.bin'" in text
    assert "echo 'my dir/big file.bin' >> .gitignore" in text


def test_suggest_with_no_live_blobs_notes_that(repo):
    repo.write("big.bin", b"b" * 2_000_000)
    repo.commit("add")
    repo.rm("big.bin")
    repo.commit("remove")
    text = suggest_cleanup(str(repo.path))
    step4 = text.split("4. Large files still tracked in HEAD")[1].split("5. Prune locally")[0]
    assert "none — every big blob is already deleted from HEAD" in step4
    assert "git rm --cached" not in text


def test_suggest_with_nothing_above_threshold(repo):
    repo.write("small.txt", "hello")
    repo.commit("small")
    text = suggest_cleanup(str(repo.path))
    assert "Nothing to suggest" in text
    assert "no blob reachable from any ref is >= 1.0 MiB" in text
    assert "small.txt" in text
    assert "git filter-repo" not in text
    assert "shallow clones" in text


def test_suggest_on_empty_repository(repo):
    text = suggest_cleanup(str(repo.path))
    assert "no blobs yet" in text
    assert "git filter-repo" not in text


def test_suggest_custom_min_size(repo):
    repo.write("a.bin", b"a" * 1_200_000)
    repo.write("b.bin", b"b" * 2_000_000)
    repo.commit("two")
    text = suggest_cleanup(str(repo.path), min_size=1_500_000)
    assert "blobs >= 1.4 MiB (1 matching)" in text
    assert "git filter-repo --strip-blobs-bigger-than 1500000" in text
    assert "b.bin" in text
    assert "a.bin" not in text


def test_suggest_duplicate_blob_mentions_extra_paths(repo):
    repo.write("assets/logo.png", b"L" * 1_200_000)
    repo.write("assets/logo-copy.png", b"L" * 1_200_000)
    repo.commit("logo twice")
    text = suggest_cleanup(str(repo.path))
    assert "Duplicate in HEAD: 1 blob(s), 1.1 MiB wasted on extra paths" in text
    assert "referenced by 2 paths in HEAD" in text


def test_suggest_negative_min_size(repo):
    with pytest.raises(ValueError):
        suggest_cleanup(str(repo.path), min_size=-1)


def test_render_suggestions_accepts_scan_result(sample):
    result = scan_repo(str(sample.path), top=0)
    text = render_suggestions(result)
    assert text == suggest_cleanup(str(sample.path))
