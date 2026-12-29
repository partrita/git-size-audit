# git-size-audit report

`git-size-audit` 0.1.0 — full-history blob audit of `.`

| Fact | Value |
|---|---|
| HEAD | `eb2930c3b0ac (main)` |
| Scope | all refs (`git rev-list --objects --all`) |
| Objects scanned | 29 (9 blobs) |
| Unique blob data | **13.2 MiB** |
| ↳ from HEAD | 6 blobs, 8.0 MiB |
| ↳ history only (deleted) | 3 blobs, 5.2 MiB |
| Duplicate blobs in HEAD | 1 blob(s), 1.5 MiB wasted on extra paths |
| Threshold | 1.0 MiB (showing top 3 of 4 matching blobs) |

## Largest blobs (>=1.0 MiB)

| Size | Status | Ext | Paths | Blob | Path |
|---:|---|---|---:|---|---|
| 6.0 MiB | live | `.npy` | 1 | `530b000c21d7` | `models/weights.npy` |
| 3.0 MiB | deleted | `.bin` | - | `1a66da547554` | `data/training_dump.bin` |
| 2.2 MiB | deleted | `.pdf` | - | `9a5238a01554` | `docs/report.pdf` |

<sub>top 3 of 4 matching blobs — rerun with `--top 0` for all.</sub>

## Bytes by extension

| Extension | Blobs | Bytes | Share |
|---|---:|---:|---:|
| `.npy` | 1 | 6.0 MiB | 45% |
| `.bin` | 1 | 3.0 MiB | 23% |
| `.pdf` | 2 | 2.7 MiB | 20% |
| `.png` | 1 | 1.5 MiB | 11% |
| `(none)` | 2 | 38 B | 0% |
| `.py` | 1 | 25 B | 0% |
| `.md` | 1 | 12 B | 0% |

## Insights

- 3 blob(s) (5.2 MiB) are reachable from history but not from HEAD — files deleted in a later commit stay in every clone until history is rewritten.
- 1 blob(s) are referenced by more than one path in HEAD — 1.5 MiB is wasted on duplicate checkouts of identical content.
- A single blob (models/weights.npy, 6.0 MiB) holds 45% of all unique blob bytes.
