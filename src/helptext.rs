//! Verbatim argparse help / usage text from the Python v0.1.0 CLI (80-column layout),
//! so `--help` output is byte-identical across the rewrite.

pub const TOP_USAGE: &str = "usage: git-size-audit [-h] [--version] {scan,suggest,version} ...";

pub const TOP_HELP: &str = "usage: git-size-audit [-h] [--version] {scan,suggest,version} ...\n\nAudit the full git history for bloated blobs, deleted large files, duplicates\nand per-extension size — and suggest (never run) git filter-repo cleanup\ncommands.\n\npositional arguments:\n  {scan,suggest,version}\n    scan                scan every ref and report where the bytes are\n    suggest             print git filter-repo cleanup commands for review\n                        (never executes them)\n    version             print the version and exit\n\noptions:\n  -h, --help            show this help message and exit\n  --version             show program's version number and exit\n";

pub const SCAN_USAGE: &str = "usage: git-size-audit scan [-h] [--top N] [--min-size SIZE]\n                           [--format {text,json,markdown}] [--fail-over SIZE]\n                           [--output FILE]\n                           [REPO_PATH]";

pub const SCAN_HELP: &str = "usage: git-size-audit scan [-h] [--top N] [--min-size SIZE]\n                           [--format {text,json,markdown}] [--fail-over SIZE]\n                           [--output FILE]\n                           [REPO_PATH]\n\npositional arguments:\n  REPO_PATH             repository path (default: .)\n\noptions:\n  -h, --help            show this help message and exit\n  --top N               show the N largest blobs (0 = all; default 10)\n  --min-size SIZE       only list blobs >= SIZE (e.g. 500K, 1M, 2GiB; default\n                        1M)\n  --format {text,json,markdown}\n                        output format (default: text)\n  --fail-over SIZE      exit 1 if the largest blob in history is larger than\n                        SIZE (CI gate)\n  --output FILE         write the report to FILE instead of stdout\n";

pub const SUGGEST_USAGE: &str = "usage: git-size-audit suggest [-h] [--min-size SIZE] [--output FILE]\n                              [REPO_PATH]";

pub const SUGGEST_HELP: &str = "usage: git-size-audit suggest [-h] [--min-size SIZE] [--output FILE]\n                              [REPO_PATH]\n\npositional arguments:\n  REPO_PATH        repository path (default: .)\n\noptions:\n  -h, --help       show this help message and exit\n  --min-size SIZE  blobs >= SIZE to include in the suggestions (default 1M)\n  --output FILE    write the suggestions to FILE instead of stdout\n";

pub const VERSION_USAGE: &str = "usage: git-size-audit version [-h]";

pub const VERSION_HELP: &str = "usage: git-size-audit version [-h]\n\noptions:\n  -h, --help  show this help message and exit\n";
