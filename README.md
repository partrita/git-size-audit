# git-size-audit

[![CI](https://github.com/partrita/git-size-audit/actions/workflows/ci.yml/badge.svg)](https://github.com/partrita/git-size-audit/actions/workflows/ci.yml)
[![GitHub release](https://img.shields.io/github/v/release/partrita/git-size-audit?color=blue)](https://github.com/partrita/git-size-audit/releases)
[![Rust 1.80+](https://img.shields.io/badge/rust-1.80%2B-orange.svg?logo=rust&logoColor=white)](Cargo.toml)
[![pure Rust](https://img.shields.io/badge/pure%20Rust-single%20binary-brightgreen.svg)](Cargo.toml)
[![License: MIT](https://img.shields.io/badge/license-MIT-yellow.svg)](LICENSE)

**Your repo has 40 MB of files. Why is the clone 900 MB?**

Because git never forgets. A 300 MB dataset deleted three years ago still lives in every clone, a model checkpoint committed twice is stored twice in the working tree, and `git gc` cannot help with any of it. `git-size-audit` walks the whole history (every branch, tag and stash) with read-only git plumbing, tells you exactly which blobs are responsible, and **drafts** `git filter-repo` cleanup commands for review — it never executes them and never modifies your repository.

<sub>**v0.2.0 — a pure Rust rewrite (single static binary, zero crate dependencies)** — no Python runtime, no libc,
no C compiler; the only external tool is the `git` CLI you already have. The v0.1.0 Python implementation remains in
git history at tag `v0.1.0`.</sub>

## What it tells you

| Question | How `git-size-audit scan` answers it |
|---|---|
| What are the biggest blobs in history? | `Largest blobs` table (size, status, extension, paths in HEAD, short blob id, path), ranked by size |
| Which big files were deleted but still bloat clones? | `STATUS = deleted` — blobs reachable from history but not from `HEAD`, summed under `history only` |
| What is still tracked in `HEAD`? | `STATUS = live` — blobs reachable from `git ls-tree -r HEAD` |
| Are identical files committed at several paths? | `Duplicate blobs` — one blob referenced by 2+ paths in `HEAD`, with the wasted bytes |
| Which file types eat the space? | `Bytes by extension` — blob count, bytes and share for every extension (all blobs) |
| Why is it big, in one paragraph? | `Insights` — deleted-in-history bloat, duplicates, dominant extension, single-blob dominance |
| Is the repo over budget (CI gate)? | `--fail-over SIZE` → exit code `1` when the largest blob in history exceeds `SIZE` |
| What do I run to fix it? | `suggest` prints `git filter-repo` commands (broad cut, exact blob-id cut, path cut, live-file `git rm --cached`, prune, force-push) with warnings — **print only** |

**How it stays fast and safe** — it never reads blob contents. Object ids and paths come from `git rev-list --objects --all`; sizes come from `git cat-file --batch-check=%(objectname) %(objecttype) %(objectsize)` fed through an unlinked temporary file as stdin (streaming, no pipe deadlock, no `MemoryError` on huge repos). Output is deterministic (no timestamps), so reports can be committed and diffed in CI.

## Install

**Prebuilt static binary (Linux x86_64, musl — no libc, no Python):** download the
`git-size-audit-x86_64-unknown-linux-musl` asset from the
[v0.2.0 release](https://github.com/partrita/git-size-audit/releases/tag/v0.2.0), `chmod +x` it and run it:

```bash
curl -LO https://github.com/partrita/git-size-audit/releases/download/v0.2.0/git-size-audit-x86_64-unknown-linux-musl
chmod +x git-size-audit-x86_64-unknown-linux-musl
mv git-size-audit-x86_64-unknown-linux-musl ~/.local/bin/git-size-audit
git-size-audit scan .
```

**From source** (Rust 1.80+, no dependencies to download):

```bash
git clone https://github.com/partrita/git-size-audit && cd git-size-audit
cargo build --release            # target/release/git-size-audit
# or a fully static musl build:
rustup target add x86_64-unknown-linux-musl
cargo build --release --target x86_64-unknown-linux-musl
```

Requires `git` on `PATH`.

## Quick start

```bash
git-size-audit scan [REPO_PATH] [--top N] [--min-size SIZE] [--format text|json|markdown] [--fail-over SIZE] [--output FILE]
git-size-audit suggest [REPO_PATH] [--min-size SIZE] [--output FILE]
git-size-audit version
```

- `REPO_PATH` defaults to `.` (works on normal and bare repositories).
- `--min-size SIZE` (default `1M`): only list blobs of at least this size; extensions and totals still cover **all** blobs. `SIZE` accepts `1024`, `512K`, `1.5M`, `2GiB` … (binary units, `1M = 1 MiB`, same as `git filter-repo --strip-blobs-bigger-than`).
- `--top N` (default `10`): show the N largest matching blobs; `--top 0` shows all.
- `--format` — `text` (default), `json` for machines, `markdown` for GitHub Step Summaries.
- `--fail-over SIZE` — CI gate: exit `1` if the largest blob anywhere in history is **greater than** `SIZE` (`<= SIZE` passes).
- `--output FILE` — write the report to `FILE` instead of stdout (a `wrote FILE` line goes to stderr).

### Exit codes

| Code | Meaning |
|---:|---|
| `0` | Scan completed (and the fail-over gate passed, if given) |
| `1` | `--fail-over` threshold exceeded (the report is still printed/written before exiting) |
| `2` | Error: not a git repository, path missing, bad option, unwritable `--output`, git failure |

### In CI (GitHub Actions)

```yaml
- name: Audit repository size
  run: |
    curl -fsSL https://github.com/partrita/git-size-audit/releases/download/v0.2.0/git-size-audit-x86_64-unknown-linux-musl -o git-size-audit
    chmod +x git-size-audit
    ./git-size-audit scan . --format markdown --output size-report.md --fail-over 5M

- name: Publish the size report
  if: always()
  run: cat size-report.md >> "$GITHUB_STEP_SUMMARY"
```

The step fails (exit 1) when a blob over 5 MiB exists anywhere in history, and the Step Summary shows the largest blobs, the deleted-but-still-present ones, duplicates, and per-extension totals.

### Enabling the bundled CI workflow

GitHub Actions workflows cannot be pushed with the Pickle GitHub App token (no `workflows` permission), so the workflow lives at [`ci/ci.yml`](ci/ci.yml). To enable it, either:

1. **GitHub web UI** — *Add file → Create new file*, path `.github/workflows/ci.yml`, paste the contents of `ci/ci.yml`, commit on `main`; or
2. **A token with `workflow` scope**:

```bash
mkdir -p .github/workflows
cp ci/ci.yml .github/workflows/ci.yml
git add .github/workflows/ci.yml
git commit -m "ci: enable GitHub Actions workflow"
git push
```

## Example output (from the bundled demo)

`examples/run_demo.sh` builds a throwaway repository with fixed contents and timestamps — a 6 MiB model still tracked in `HEAD`, a 3 MiB dump and an old report deleted in later commits, a 1.5 MiB logo committed at two paths — then runs `scan` and `suggest`. Every committed output under `examples/` is byte-for-byte reproducible (`git diff --exit-code -- examples/` is part of CI).

```bash
bash examples/run_demo.sh
```

`git-size-audit scan . --top 3` (`examples/report.txt`):

```text
git-size-audit 0.2.0 — repository size audit

Repository      : .
HEAD            : eb2930c3b0ac (main)
Scope           : all refs (git rev-list --objects --all)
Objects scanned : 29 (9 blobs)
Unique blob data: 13.2 MiB
  from HEAD     : 6 blobs, 8.0 MiB
  history only  : 3 blobs, 5.2 MiB
Duplicate blobs : 1 blob(s), 1.5 MiB wasted on extra paths in HEAD
Threshold       : 1.0 MiB (showing top 3 of 4 matching blobs)

Largest blobs (>=1.0 MiB)
  SIZE     STATUS   EXT   PATHS  BLOB          PATH
  6.0 MiB  live     .npy      1  530b000c21d7  models/weights.npy
  3.0 MiB  deleted  .bin      -  1a66da547554  data/training_dump.bin
  2.2 MiB  deleted  .pdf      -  9a5238a01554  docs/report.pdf
  (top 3 of 4 matching blobs; use --top 0 for all)

Bytes by extension (all 9 blobs)
  EXT     BLOBS    BYTES  SHARE
  .npy        1  6.0 MiB    45%
  .bin        1  3.0 MiB    23%
  .pdf        2  2.7 MiB    20%
  .png        1  1.5 MiB    11%
  (none)      2     38 B     0%
  .py         1     25 B     0%
  .md         1     12 B     0%

Insights
  - 3 blob(s) (5.2 MiB) are reachable from history but not from HEAD — files deleted in a later commit stay in every clone until history is rewritten.
  - 1 blob(s) are referenced by more than one path in HEAD — 1.5 MiB is wasted on duplicate checkouts of identical content.
  - A single blob (models/weights.npy, 6.0 MiB) holds 45% of all unique blob bytes.
```

`git-size-audit suggest . --min-size 1M` (`examples/suggest.txt`) — note the `READ-ONLY` banner: nothing below is executed:

```text
git-size-audit 0.2.0 — cleanup suggestions for .

READ-ONLY: git-size-audit only prints the commands below. Nothing here has been executed and no repository files were touched.

Summary
  Unique blob data : 13.2 MiB across 9 blobs (29 objects scanned)
  From HEAD        : 6 blobs, 8.0 MiB
  History only     : 3 blobs, 5.2 MiB (deleted in HEAD, still in every clone)
  Duplicate in HEAD: 1 blob(s), 1.5 MiB wasted on extra paths
  Threshold        : blobs >= 1.0 MiB (4 matching)

1. Back up the repository first — history rewriting is destructive and cannot be undone
     git clone --mirror <repo-url> repo-backup.git

2. Install git-filter-repo (the supported successor to git filter-branch)
     pipx install git-filter-repo        # or: pip install git-filter-repo

3. Remove large blobs from history — pick ONE approach (a, b or c)
   3a. Broad cut: drop every blob larger than 1.0 MiB from all commits
         git filter-repo --strip-blobs-bigger-than 1M

   3b. Exact cut: drop only these blob ids from all commits
         git filter-repo --strip-blobs-with-ids strip-ids.txt
       where strip-ids.txt contains one full blob id per line:
         530b000c21d7902ec56557f290cc8c05a93720fa  (6.0 MiB, live, models/weights.npy)
         1a66da547554d35f1dc639af9c9431cd6c0c9971  (3.0 MiB, deleted, data/training_dump.bin)
         9a5238a01554e840ffd89d38e012b9d8316ecc08  (2.2 MiB, deleted, docs/report.pdf)
         eafe05242244ed2ff0d11d35191eaaef3f557d51  (1.5 MiB, live, assets/logo-copy.png)

   3c. Path cut: drop a specific path from every commit (one command per path)
         git filter-repo --invert-paths --path models/weights.npy
         git filter-repo --invert-paths --path data/training_dump.bin
         git filter-repo --invert-paths --path docs/report.pdf
         git filter-repo --invert-paths --path assets/logo-copy.png
       (this removes every version of the path; for live files see step 4 first)

4. Large files still tracked in HEAD (live blobs)
   Stripping a live blob deletes its path from the current checkout. If the file is still
   needed, move it out of git (Git LFS, a release asset, cloud storage) before rewriting history.
     models/weights.npy  (6.0 MiB)
        git rm --cached models/weights.npy
        echo models/weights.npy >> .gitignore
        git commit -m 'Stop tracking large file models/weights.npy'
        # then repeat step 3 if the blob should also leave history
     assets/logo-copy.png  (1.5 MiB, referenced by 2 paths in HEAD)
        git rm --cached assets/logo-copy.png
        echo assets/logo-copy.png >> .gitignore
        git commit -m 'Stop tracking large file assets/logo-copy.png'
        # then repeat step 3 if the blob should also leave history

5. Prune locally, verify, then publish
     git reflog expire --expire=now --all && git gc --prune=now --aggressive
     git-size-audit scan . --fail-over 1M
     git push --force --all
     git push --force --tags
   Every collaborator must re-clone (or hard-reset to the rewritten history); open pull requests
   still point at the old commits.

Notes
  - Rewriting history changes every commit id: forks, open PRs, tags and pinned SHAs are affected.
    Tell your team before you push the rewrite, and never rewrite a branch you do not control.
  - If git-filter-repo is not allowed, BFG removes the same blobs:
      java -jar bfg.jar --strip-blobs-bigger-than 1M
  - To keep the files but shrink history, use Git LFS instead: `git lfs track '*.npy'`.

Blobs covered by these suggestions (>= 1.0 MiB, largest first)
  SIZE     STATUS   BLOB          PATH
  6.0 MiB  live     530b000c21d7  models/weights.npy
  3.0 MiB  deleted  1a66da547554  data/training_dump.bin
  2.2 MiB  deleted  9a5238a01554  docs/report.pdf
  1.5 MiB  live     eafe05242244  assets/logo-copy.png  (+1 more path(s) in HEAD)
```

`--format json` (`examples/report.json`) is a stable document for dashboards and gates:

```json
{
  "tool": "git-size-audit",
  "version": "0.2.0",
  "repo": ".",
  "head": "…",
  "branch": "main",
  "min_size": 1048576,
  "top": 3,
  "summary": {
    "objects": 29, "blobs": 9, "blob_bytes": 13828987, "blob_bytes_human": "13.2 MiB",
    "live_blobs": 6, "live_bytes": 8376379,
    "history_only_blobs": 3, "history_only_bytes": 5452608,
    "duplicate_blobs": 1, "duplicate_wasted_bytes": 1572864,
    "matching_blobs": 4
  },
  "largest_blobs": [
    { "sha": "530b000c21d7…", "size": 6291456, "size_human": "6.0 MiB", "status": "live",
      "ext": ".npy", "paths": 1, "path": "models/weights.npy" }
  ],
  "extensions": [ { "ext": ".npy", "blobs": 1, "bytes": 6291456, "bytes_human": "6.0 MiB" } ],
  "insights": [ "…" ],
  "gate": null
}
```

With `--fail-over 5M` the same scan prints in the header `Fail-over gate  : FAIL (largest blob 6.0 MiB > 5.0 MiB: models/weights.npy)`, adds `"gate": {…, "passed": false}` to JSON, and exits `1`.

## How the numbers are defined

- **Scope**: every object reachable from any ref (`git rev-list --objects --all`) — all branches, tags and stashes, including unreferenced-by-`HEAD` history.
- **Unique blobs**: git stores a blob once per content hash. Total bytes sum each unique blob once, so duplicate commits of identical content do not inflate the total; duplicates show up separately as `Duplicate blobs`.
- **live** = the blob is reachable from `HEAD` (`git ls-tree -r HEAD`). **deleted** = reachable from history but not from `HEAD` (deleted, replaced, or living only on another branch/tag).
- **Duplicate blobs in HEAD**: one blob id referenced by 2+ paths in `HEAD`; `wasted bytes = (paths − 1) × size`.
- **Extensions**: lower-case suffix of the blob's path (`PHOTO.PNG` → `.png`; files without a suffix are grouped as `(none)` in reports and `""` in JSON); computed over all unique blobs.
- **Sizes are logical blob sizes** (what git would store uncompressed), not compressed pack size, so results do not depend on the git/zlib version. Logical size is also what `git filter-repo --strip-blobs-bigger-than` compares against.

## `suggest` — what it prints, and what it will never do

`suggest` runs the same read-only scan and returns a plain text draft. It **never executes** git commands, never touches files, and never installs anything. The draft contains:

1. `git clone --mirror …` backup step,
2. `pipx install git-filter-repo`,
3. three alternative history-rewrite approaches — `--strip-blobs-bigger-than SIZE`, `--strip-blobs-with-ids strip-ids.txt` (full blob ids listed), `--invert-paths --path …` per path,
4. for blobs still tracked in `HEAD`: `git rm --cached`, `.gitignore` line and commit (with a note to move the file to Git LFS / a release asset if it is still needed),
5. local prune + verify (`git-size-audit scan . --fail-over SIZE`) + `git push --force --all` / `--tags`, plus BFG and Git LFS alternatives and collaborator warnings.

If nothing reaches `--min-size`, it says so and lists the other usual causes of a slow clone instead of printing rewrite commands. If the repository has no commits yet, it says that.

## Limitations

- Reports blob sizes only — it does not inspect contents, diffs, or commit metadata.
- `rev-list --objects --all` reports one path per blob; for blobs in `HEAD` the path(s) come from `git ls-tree -r HEAD` (and `paths` counts them). Renames show the path git picked.
- Submodules are skipped (they are commits, not blobs); LFS pointer files are counted by their tiny pointer size, not the LFS object.
- Path length is not truncated in tables; very long paths widen the table rather than being clipped.
- Long options must be spelled out in full (`--format`, not `--form`): the v0.1.0 argparse CLI accepted unambiguous
  prefixes; the Rust CLI does not.

## Benchmarks (Python v0.1.0 → Rust v0.2.0)

Same repository scanned by the Python v0.1.0 baseline (from tag `v0.1.0`, CPython 3.12) and the static Rust v0.2.0
binary, warm median of 3 runs, **byte-identical output** (only the embedded version string differs).

Dataset: a deterministic synthetic repository (`git fast-import`, seed 20261230) with 821 commits, 56,246 objects
(48,176 unique blobs), 85 MB packed — ~4,000 files per commit across 8 directories, deleted big blobs, duplicated
blobs, a side branch and a tag.

| Workload | Python v0.1.0 | Rust v0.2.0 | Speed-up |
|---|---:|---:|---:|
| `scan` bench repo (text) | 1.023 s | 0.880 s | **1.2×** |
| `scan` bench repo (`--format json`) | 1.036 s | 0.863 s | **1.2×** |
| `scan` bench repo (`--format markdown`) | 1.007 s | 0.890 s | **1.1×** |
| `scan --top 0 --min-size 0 --format json` (10.2 MB output) | 1.277 s | 0.969 s | **1.3×** |
| `scan --fail-over 1M --format json` (gate fail, exit 1) | 1.014 s | 0.869 s | **1.2×** |
| `suggest` bench repo (default 1M) | 1.029 s | 0.892 s | **1.2×** |

The wall time is dominated by the two git plumbing subprocesses (`git rev-list --objects --all` alone is ~0.6 s of
the ~0.87 s), so this workload is Amdahl-capped; the tool's own parsing/rendering is ~2× faster than the Python
implementation and the startup cost is effectively zero.

## Development

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test                      # 75 tests: 20 unit, 16 CLI, 11 render, 13 scanner, 10 suggest, 5 demo/examples
bash examples/run_demo.sh       # regenerate examples/ (demo runs the Rust binary; CI checks git diff --exit-code)
cargo build --release --target x86_64-unknown-linux-musl
```

Layout: `src/{cli,gitio,scanner,render,suggest,sizes,helptext,json}.rs` + `src/{lib,main}.rs`, Rust integration
tests in `tests/`, CI workflow in [`ci/ci.yml`](ci/ci.yml) (Rust: fmt, clippy, test, demo diff, static musl build).

## License

MIT © 2026 Taeyoon Kim — see [LICENSE](LICENSE).
