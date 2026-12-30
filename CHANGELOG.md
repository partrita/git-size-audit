# Changelog

All notable changes to this project are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this project adheres to [Semantic Versioning](https://semver.org/).

## [0.2.0] - 2026-12-30

### Changed

- **Rewritten in pure Rust** — the CLI is now a single statically linked binary (x86_64 Linux musl,
  650,168 B / 0.62 MB, stripped) with zero crate dependencies, no Python runtime, no libc and no C
  compiler needed. The v0.1.0 Python implementation remains in git history at tag `v0.1.0`.
- CLI parity preserved 1:1: `scan` / `suggest` / `version`, every flag (`--top`, `--min-size`,
  `--format`, `--fail-over`, `--output`, `--version`), the text/Markdown/JSON report formats,
  argparse help/usage/error messages and exit codes (`0`/`1`/`2`) are byte-identical to v0.1.0
  output (only the embedded version string changed to `0.2.0`) — verified by an 88-case
  Python-vs-Rust parity harness: 88/88 identical stdout, stderr, exit codes and output files.
- In-crate replacements (no `serde`/`regex`): Python-compatible JSON serializer (`src/json.rs`:
  insertion order, Python float `repr`, 2-space pretty dump), Python `round()` (banker's rounding)
  and `f"{:.1f}"` formatting, `shlex.quote` port for suggested paths, `PurePosixPath.suffix`
  semantics for extension grouping.
- Crate layout: `Cargo.toml`, `src/lib.rs` + `lib`/`main`, `tests/` (Rust integration tests replace
  the pytest suite), obsolete Python packaging (`pyproject.toml`, `src/git_size_audit/`, pytest
  tests) removed.
- `examples/run_demo.sh` now runs the Rust binary (`GIT_SIZE_AUDIT_BIN` or the built release
  binary); committed `examples/` outputs were regenerated for `0.2.0` (content otherwise unchanged).
- `ci/ci.yml` rewritten for Rust CI: `cargo fmt --check`, `cargo clippy --all-targets -D warnings`,
  `cargo test --locked`, release build, demo-reproducibility diff, CLI exit-code smoke tests, and a
  static `x86_64-unknown-linux-musl` build job that uploads the binary as an artifact.
- Known deliberate difference: long options must be spelled out in full (argparse's unambiguous
  prefix abbreviation, e.g. `--form` for `--format`, is not supported).

### Added

- **Benchmarks (Python v0.1.0 → Rust v0.2.0, warm median of 3 runs, byte-identical output)** on a
  deterministic 821-commit / 56,246-object / 48,176-blob synthetic repository (85 MB packed):
  - `scan` (text): **1.023 s → 0.880 s (1.2×)**
  - `scan --format json`: **1.036 s → 0.863 s (1.2×)**
  - `scan --format markdown`: **1.007 s → 0.890 s (1.1×)**
  - `scan --top 0 --min-size 0 --format json` (10.2 MB output): **1.277 s → 0.969 s (1.3×)**
  - `scan --fail-over 1M --format json` (gate fail, exit 1): **1.014 s → 0.869 s (1.2×)**
  - `suggest` (default 1M): **1.029 s → 0.892 s (1.2×)**

  Wall time is dominated by the two read-only git plumbing subprocesses (`git rev-list --objects
  --all` ≈ 0.6 s, `git cat-file --batch-check` ≈ 0.05 s); the tool's own parsing and rendering is
  ~2× faster than the Python implementation.
- 75 Rust tests (20 unit: size parsing/formatting, insertion-ordered JSON, Python `round`/`strip`/repr
  helpers, `extension_of`; 16 CLI end-to-end; 11 text/Markdown/JSON renderers; 13 scanner scenarios
  incl. empty/detached/bare/branch/gate boundaries; 10 suggestion drafts; 5 bundled-demo tests)
  covering every report renderer, CLI exit code and byte-for-byte reproduction of the committed
  `examples/` outputs.
- Prebuilt static binary asset attached to the GitHub Release:
  `git-size-audit-x86_64-unknown-linux-musl`.

### Removed

- `pyproject.toml`, `src/git_size_audit/` (Python package) and `tests/*.py` (pytest suite) — the
  Python v0.1.0 baseline lives at tag `v0.1.0`.

## [0.1.0] - 2026-12-30

### Added

- `git-size-audit scan [REPO_PATH] [--top N] [--min-size SIZE] [--format text|json|markdown] [--fail-over SIZE] [--output FILE]`
  — audits every blob reachable from any ref (`git rev-list --objects --all` + `git cat-file --batch-check`)
  and reports largest blobs, live vs deleted-in-history status, duplicates in `HEAD`, per-extension totals
  and plain-language insights. Works on normal and bare repositories; `REPO_PATH` defaults to `.`.
- `git-size-audit suggest [REPO_PATH] [--min-size SIZE] [--output FILE]` — prints a read-only draft of
  `git filter-repo` cleanup commands: mirror backup, `--strip-blobs-bigger-than`, `--strip-blobs-with-ids`
  (full blob ids listed), `--invert-paths --path` per path, `git rm --cached` for blobs still tracked in
  `HEAD`, prune/verify/publish steps, BFG and Git LFS alternatives, and collaborator warnings. **Never
  executes anything and never modifies the repository.**
- `git-size-audit version`, `--version`, `python -m git_size_audit`.
- Scanning core: object ids and paths streamed from `git rev-list --objects --all`; sizes read in bulk via
  `git cat-file --batch-check` fed through an unlinked temp file as stdin (blob contents are never read,
  no pipe deadlock on large repositories). `HEAD` membership from `git ls-tree -r -z HEAD`, branch from
  `git symbolic-ref`, unborn `HEAD` handled (empty repository → zero blobs, exit 0).
- Reporting: deterministic output (no timestamps, stable sort by size then path then object id);
  text tables with `SIZE / STATUS / EXT / PATHS / BLOB / PATH`, binary human sizes (`12.4 MiB`, `0 B`,
  rounding carries across unit boundaries), extension share percentages; Markdown report with tables and
  pipe-escaped code spans; JSON document with `summary`, `largest_blobs`, `extensions`, `insights`, `gate`.
- Size parsing: `1024`, `512K`, `512KiB`, `1.5M`, `2 GiB`, `2T` … in binary units (`1M = 1 MiB`, matching
  `git filter-repo --strip-blobs-bigger-than`); invalid sizes rejected as usage errors.
- Duplicate detection: one blob id referenced by 2+ paths in `HEAD` counts once in totals and reports the
  wasted bytes as `(paths − 1) × size`; `PATHS` column shows the count.
- History-only bloat: blobs reachable from history but not from `HEAD` (deleted in a later commit,
  replaced, or living only on another branch/tag) are marked `deleted` and summed separately.
- CI gate: `--fail-over SIZE` fails with exit code `1` when the largest blob anywhere in history is strictly
  larger than `SIZE` (equal passes); the report is still emitted (stdout or `--output`) and a one-line
  diagnostic goes to stderr. `gate` is also embedded in text/Markdown/JSON.
- Exit codes: `0` ok, `1` fail-over exceeded, `2` error (path missing, not a git repository, invalid option,
  unwritable `--output`, git failure).
- Demo assets under `examples/`: `run_demo.sh` builds a deterministic throwaway repository (6 MiB tracked
  model, 3 MiB and 2.2 MiB blobs deleted in later commits, 1.5 MiB logo committed at two paths, replaced
  500 KiB report) and regenerates the committed `report.txt`, `report.md`, `report.json`, `suggest.txt`
  byte-for-byte; also exercises `--fail-over 5M` (exit 1), `--fail-over 8M` (exit 0) and error exit codes.
- Test suite (`pytest`, 106 tests) covering size parsing/formatting, scanner totals and statuses, duplicates,
  min-size/top filtering, empty/detached/bare repositories, fail-over boundaries, rendering (text/Markdown/
  JSON), suggestion content and non-execution, CLI exit codes and error paths, and byte-for-byte
  reproduction of the committed demo outputs.
- CI workflow template in `ci/ci.yml` (Python 3.10–3.13, ruff, pytest, demo diff, CLI smoke test, build).
  Keep it out of `.github/workflows/` until a token with `workflows` scope can upload it.

[0.1.0]: https://github.com/partrita/git-size-audit/releases/tag/v0.1.0
