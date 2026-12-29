"""Draft cleanup commands for a bloated repository — printed only, never executed."""

from __future__ import annotations

import shlex

from .render import short_sha
from .scanner import DEFAULT_MIN_SIZE, BlobEntry, ScanResult, scan_repo
from .sizes import format_size, git_size_arg

TOOL_NAME = "git-size-audit"

_HEADER_NOTE = (
    "READ-ONLY: git-size-audit only prints the commands below. Nothing here has been executed "
    "and no repository files were touched."
)


def _suggestion_targets(result: ScanResult) -> tuple[list[BlobEntry], list[BlobEntry], list[BlobEntry]]:
    """Split the blobs to discuss into (all, live, deleted), each in display order (largest first)."""
    all_blobs = list(result.largest_blobs)  # top=0 -> every blob >= min_size, sorted largest first
    live = [e for e in all_blobs if e.live]
    deleted = [e for e in all_blobs if not e.live]
    return all_blobs, live, deleted


def _summary_lines(result: ScanResult) -> list[str]:
    lines = [
        "Summary",
        f"  Unique blob data : {format_size(result.blob_bytes)} across {result.blob_count} blobs "
        f"({result.object_count} objects scanned)",
        f"  From HEAD        : {result.live_blob_count} blobs, {format_size(result.live_blob_bytes)}",
        f"  History only     : {result.history_only_blob_count} blobs, "
        f"{format_size(result.history_only_blob_bytes)} (deleted in HEAD, still in every clone)",
    ]
    if result.duplicate_blob_count:
        lines.append(
            f"  Duplicate in HEAD: {result.duplicate_blob_count} blob(s), "
            f"{format_size(result.duplicate_wasted_bytes)} wasted on extra paths"
        )
    else:
        lines.append("  Duplicate in HEAD: 0")
    lines.append(
        f"  Threshold        : blobs >= {format_size(result.min_size)} ({result.matching_blob_count} matching)"
    )
    return lines


def _blob_table(blobs: list[BlobEntry]) -> list[str]:
    headers = ["SIZE", "STATUS", "BLOB", "PATH"]
    rows = [
        [
            entry.size_human,
            entry.status,
            short_sha(entry.sha),
            (entry.path or "(unknown path)") + (f"  (+{entry.paths - 1} more path(s) in HEAD)" if entry.paths > 1 else ""),
        ]
        for entry in blobs
    ]
    widths = [len(h) for h in headers]
    for row in rows:
        for i, cell in enumerate(row):
            widths[i] = max(widths[i], len(cell))

    def fmt(cells: list[str]) -> str:
        return "  " + "  ".join(cell.ljust(widths[i]) for i, cell in enumerate(cells)).rstrip()

    return [fmt(headers), *(fmt(row) for row in rows)]


def render_suggestions(result: ScanResult) -> str:
    all_blobs, live, deleted = _suggestion_targets(result)
    threshold_human = format_size(result.min_size)
    threshold_arg = git_size_arg(result.min_size)

    lines: list[str] = [
        f"{TOOL_NAME} {result.version} — cleanup suggestions for {result.repo}",
        "",
        _HEADER_NOTE,
        "",
        *_summary_lines(result),
        "",
    ]

    if not all_blobs:
        if not result.blob_count:
            lines.append("Nothing to suggest: this repository has no blobs yet (no commits).")
            lines.append("")
            return "\n".join(lines)
        largest = result.largest_blob
        lines.append(
            f"Nothing to suggest: no blob reachable from any ref is >= {threshold_human} "
            f"(largest: {format_size(largest.size) if largest else '0 B'}, "
            f"{largest.path if largest and largest.path else '(unknown path)'})."
        )
        lines.append("")
        lines.extend(
            [
                "If the clone is still slow, look at the other usual causes:",
                "  - long history with many small edits: shallow clones (git clone --depth 1) or `git gc --prune=now`",
                "  - a big working tree instead of history: compare `du -sh .` with `du -sh .git`",
                "  - stale remote branches or tags you no longer need",
            ]
        )
        lines.append("")
        return "\n".join(lines)

    lines.extend(
        [
            "1. Back up the repository first — history rewriting is destructive and cannot be undone",
            "     git clone --mirror <repo-url> repo-backup.git",
            "",
            "2. Install git-filter-repo (the supported successor to git filter-branch)",
            "     pipx install git-filter-repo        # or: pip install git-filter-repo",
            "",
            "3. Remove large blobs from history — pick ONE approach (a, b or c)",
            f"   3a. Broad cut: drop every blob larger than {threshold_human} from all commits",
            f"         git filter-repo --strip-blobs-bigger-than {threshold_arg}",
            "",
            "   3b. Exact cut: drop only these blob ids from all commits",
            "         git filter-repo --strip-blobs-with-ids strip-ids.txt",
            "       where strip-ids.txt contains one full blob id per line:",
        ]
    )
    for entry in all_blobs:
        lines.append(f"         {entry.sha}  ({entry.size_human}, {entry.status}, {entry.path or '(unknown path)'})")
    lines.append("")

    path_entries: list[BlobEntry] = []
    seen_paths: set[str] = set()
    for entry in all_blobs:
        if entry.path and entry.path not in seen_paths:
            seen_paths.add(entry.path)
            path_entries.append(entry)
    lines.append("   3c. Path cut: drop a specific path from every commit (one command per path)")
    for entry in path_entries:
        lines.append(f"         git filter-repo --invert-paths --path {shlex.quote(entry.path)}")
    lines.append("       (this removes every version of the path; for live files see step 4 first)")
    lines.append("")

    lines.append("4. Large files still tracked in HEAD (live blobs)")
    if live:
        lines.append(
            "   Stripping a live blob deletes its path from the current checkout. If the file is still"
        )
        lines.append(
            "   needed, move it out of git (Git LFS, a release asset, cloud storage) before rewriting history."
        )
        for entry in live:
            quoted = shlex.quote(entry.path)
            extra = f", referenced by {entry.paths} paths in HEAD" if entry.paths > 1 else ""
            lines.append(
                f"     {entry.path or '(unknown path)'}  ({entry.size_human}{extra})"
            )
            lines.append(f"        git rm --cached {quoted}")
            lines.append(f"        echo {quoted} >> .gitignore")
            lines.append(f"        git commit -m {shlex.quote('Stop tracking large file ' + (entry.path or 'blob'))}")
            lines.append("        # then repeat step 3 if the blob should also leave history")
    else:
        lines.append("   (none — every big blob is already deleted from HEAD and lives only in history)")
    lines.append("")

    lines.extend(
        [
            "5. Prune locally, verify, then publish",
            "     git reflog expire --expire=now --all && git gc --prune=now --aggressive",
            f"     git-size-audit scan . --fail-over {threshold_arg}",
            "     git push --force --all",
            "     git push --force --tags",
            "   Every collaborator must re-clone (or hard-reset to the rewritten history); open pull requests",
            "   still point at the old commits.",
            "",
            "Notes",
            "  - Rewriting history changes every commit id: forks, open PRs, tags and pinned SHAs are affected.",
            "    Tell your team before you push the rewrite, and never rewrite a branch you do not control.",
            "  - If git-filter-repo is not allowed, BFG removes the same blobs:",
            f"      java -jar bfg.jar --strip-blobs-bigger-than {threshold_arg}",
            "  - To keep the files but shrink history, use Git LFS instead: `git lfs track '*.npy'`.",
            "",
            f"Blobs covered by these suggestions (>= {threshold_human}, largest first)",
        ]
    )
    lines.extend(_blob_table(all_blobs))
    lines.append("")
    return "\n".join(lines)


def suggest_cleanup(repo_arg: str, *, min_size: int = DEFAULT_MIN_SIZE) -> str:
    """Scan ``repo_arg`` and return a text draft of cleanup commands (never executes anything)."""
    if min_size < 0:
        raise ValueError("min_size must not be negative")
    result = scan_repo(repo_arg, min_size=min_size, top=0)
    return render_suggestions(result)
