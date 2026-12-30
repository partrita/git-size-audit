#!/usr/bin/env bash
# Regenerate the committed examples/ outputs (report.txt, report.md, report.json, suggest.txt)
# from a throwaway git repository. File contents and commit timestamps are fixed, so every
# output is byte-for-byte reproducible. Used by CI: after running, `git diff --exit-code -- examples/`
# must be clean.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT_DIR="${GIT_SIZE_AUDIT_DEMO_OUT:-$ROOT/examples}"
mkdir -p "$OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"
PY="${PYTHON:-python3}"

if [ -n "${GIT_SIZE_AUDIT_BIN:-}" ]; then
  BIN="$GIT_SIZE_AUDIT_BIN"
elif [ -x "$ROOT/target/release/git-size-audit" ]; then
  BIN="$ROOT/target/release/git-size-audit"
elif [ -x "$ROOT/target/x86_64-unknown-linux-musl/release/git-size-audit" ]; then
  BIN="$ROOT/target/x86_64-unknown-linux-musl/release/git-size-audit"
elif command -v cargo >/dev/null 2>&1; then
  cargo build --release --quiet --manifest-path "$ROOT/Cargo.toml"
  BIN="$ROOT/target/release/git-size-audit"
else
  echo "::error::no git-size-audit binary found — set GIT_SIZE_AUDIT_BIN or run 'cargo build --release'" >&2
  exit 1
fi

run() { $BIN "$@"; }

expect_exit() {
  local expected="$1"
  shift
  local status=0
  run "$@" >/dev/null 2>&1 || status=$?
  if [ "$status" -ne "$expected" ]; then
    echo "::error::expected exit $expected from '$*' but got $status" >&2
    exit 1
  fi
}

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
REPO="$WORK/demo-repo"
mkdir -p "$REPO"
cd "$REPO"

git init -q -b main
git config user.name "Demo Author"
git config user.email "demo@example.com"
git config commit.gpgsign false

commit() {
  GIT_AUTHOR_DATE="$1" GIT_COMMITTER_DATE="$1" git commit -q -m "$2"
}

gen() { # gen <bytes> <seed> <path> — deterministic pseudo-random payload
  "$PY" - "$1" "$2" "$3" <<'PY'
import random
import sys

size, seed, path = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]
with open(path, "wb") as fh:
    fh.write(random.Random(seed).randbytes(size))
PY
}

mkdir -p src data models assets docs
printf '.DS_Store\n*.tmp\n' > .gitignore
printf '# demo repo\n' > README.md
printf 'def main():\n    return 0\n' > src/app.py
git add -A
commit "2026-01-01T00:00:00Z" "Initial commit: app code and docs"

# 3 MiB training dump — added then deleted; the blob stays in history forever.
gen 3145728 1 data/training_dump.bin
git add -A
commit "2026-01-02T00:00:00Z" "Add training data dump"
git rm -q data/training_dump.bin
printf 'data/\n' >> .gitignore
git add -A
commit "2026-01-03T00:00:00Z" "Remove training dump from the working tree"

# 1.5 MiB logo committed at two paths -> one blob, two paths in HEAD.
gen 1572864 2 assets/logo.png
cp assets/logo.png assets/logo-copy.png
git add -A
commit "2026-01-04T00:00:00Z" "Add logo (committed twice by mistake)"

# 6 MiB model weights still tracked in HEAD.
gen 6291456 3 models/weights.npy
git add -A
commit "2026-01-05T00:00:00Z" "Add model weights"

# 2.2 MiB report draft, later replaced by a 500 KiB version (old blob stays in history).
gen 2306864 4 docs/report.pdf
git add -A
commit "2026-01-06T00:00:00Z" "Add annual report draft"
gen 512000 5 docs/report.pdf
git add -A
commit "2026-01-07T00:00:00Z" "Replace report with the published version"

run scan . --top 3 --format text --output "$OUT_DIR/report.txt"
run scan . --top 3 --format markdown --output "$OUT_DIR/report.md"
run scan . --top 3 --format json --output "$OUT_DIR/report.json"
run suggest . --min-size 1M --output "$OUT_DIR/suggest.txt"

# --fail-over CI gate: largest blob is 6.0 MiB, so 5M fails (exit 1) and 8M passes (exit 0)
expect_exit 1 scan . --fail-over 5M
expect_exit 0 scan . --fail-over 8M

# error paths -> exit 2
expect_exit 2 scan "$WORK"
expect_exit 2 scan . --format yaml
expect_exit 2 scan . --min-size bogus
expect_exit 0 version

echo "examples regenerated: report.txt report.md report.json suggest.txt"
