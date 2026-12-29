"""Render a :class:`ScanResult` as text, JSON or Markdown. Output is deterministic."""

from __future__ import annotations

import json

from .scanner import ScanResult
from .sizes import format_size

TOOL_NAME = "git-size-audit"
FORMATS = ("text", "json", "markdown")


def short_sha(sha: str) -> str:
    return sha[:12]


def head_label(result: ScanResult) -> str:
    if not result.head:
        return "(no commits)"
    if result.branch:
        return f"{short_sha(result.head)} ({result.branch})"
    return f"{short_sha(result.head)} (detached HEAD)"


def _table(headers: list[str], rows: list[list[str]], right: set[int]) -> list[str]:
    widths = [len(h) for h in headers]
    for row in rows:
        for i, cell in enumerate(row):
            widths[i] = max(widths[i], len(cell))
    lines = []

    def fmt(cells: list[str]) -> str:
        parts = []
        for i, cell in enumerate(cells):
            if i in right:
                parts.append(cell.rjust(widths[i]))
            else:
                parts.append(cell.ljust(widths[i]))
        return "  " + "  ".join(parts).rstrip()

    lines.append(fmt(headers))
    for row in rows:
        lines.append(fmt(row))
    return lines


def _threshold_line(result: ScanResult) -> str:
    if result.top == 0:
        return f"{format_size(result.min_size)} (all {result.matching_blob_count} matching blobs shown)"
    if result.matching_blob_count > len(result.largest_blobs):
        return (
            f"{format_size(result.min_size)} (showing top {len(result.largest_blobs)} of "
            f"{result.matching_blob_count} matching blobs)"
        )
    return f"{format_size(result.min_size)} (all {result.matching_blob_count} matching blobs shown)"


def _gate_line(result: ScanResult) -> str | None:
    gate = result.gate
    if gate is None:
        return None
    if gate.passed:
        return f"PASS (largest blob {gate.largest_size_human} <= {gate.fail_over_human})"
    where = f": {gate.largest_path}" if gate.largest_path else ""
    return f"FAIL (largest blob {gate.largest_size_human} > {gate.fail_over_human}{where})"


def render_text(result: ScanResult) -> str:
    lines: list[str] = [
        f"{TOOL_NAME} {result.version} — repository size audit",
        "",
        f"Repository      : {result.repo}",
        f"HEAD            : {head_label(result)}",
        "Scope           : all refs (git rev-list --objects --all)",
        f"Objects scanned : {result.object_count} ({result.blob_count} blobs)",
        f"Unique blob data: {format_size(result.blob_bytes)}",
        f"  from HEAD     : {result.live_blob_count} blobs, {format_size(result.live_blob_bytes)}",
        f"  history only  : {result.history_only_blob_count} blobs, {format_size(result.history_only_blob_bytes)}",
    ]
    if result.duplicate_blob_count:
        lines.append(
            f"Duplicate blobs : {result.duplicate_blob_count} blob(s), "
            f"{format_size(result.duplicate_wasted_bytes)} wasted on extra paths in HEAD"
        )
    else:
        lines.append("Duplicate blobs : 0")
    lines.append(f"Threshold       : {_threshold_line(result)}")
    gate_line = _gate_line(result)
    if gate_line is not None:
        lines.append(f"Fail-over gate  : {gate_line}")
    lines.append("")

    lines.append(f"Largest blobs (>={format_size(result.min_size)})")
    if result.largest_blobs:
        rows = []
        for entry in result.largest_blobs:
            rows.append(
                [
                    entry.size_human,
                    entry.status,
                    entry.ext or "(none)",
                    str(entry.paths) if entry.live else "-",
                    short_sha(entry.sha),
                    entry.path or "(unknown path)",
                ]
            )
        lines.extend(_table(["SIZE", "STATUS", "EXT", "PATHS", "BLOB", "PATH"], rows, right={3}))
        if result.matching_blob_count > len(result.largest_blobs) and result.top != 0:
            lines.append(
                f"  (top {len(result.largest_blobs)} of {result.matching_blob_count} matching blobs; "
                "use --top 0 for all)"
            )
    else:
        lines.append(f"  No blobs >= {format_size(result.min_size)}.")
    lines.append("")

    lines.append(f"Bytes by extension (all {result.blob_count} blobs)")
    if result.extensions and result.blob_bytes > 0:
        rows = []
        for stat in result.extensions:
            share = round(stat.bytes * 100 / result.blob_bytes)
            rows.append(
                [
                    stat.ext or "(none)",
                    str(stat.blobs),
                    format_size(stat.bytes),
                    f"{share}%",
                ]
            )
        lines.extend(_table(["EXT", "BLOBS", "BYTES", "SHARE"], rows, right={1, 2, 3}))
    else:
        lines.append("  (no blobs)")
    lines.append("")

    lines.append("Insights")
    if result.insights:
        for insight in result.insights:
            lines.append(f"  - {insight}")
    else:
        lines.append("  (none)")
    lines.append("")
    return "\n".join(lines)


def _md_escape(text: str) -> str:
    return text.replace("|", "\\|")


def _md_code(text: str) -> str:
    return f"`{_md_escape(text)}`"


def to_dict(result: ScanResult) -> dict:
    gate = result.gate
    return {
        "tool": TOOL_NAME,
        "version": result.version,
        "repo": result.repo,
        "head": result.head,
        "branch": result.branch,
        "min_size": result.min_size,
        "top": result.top,
        "summary": {
            "objects": result.object_count,
            "blobs": result.blob_count,
            "blob_bytes": result.blob_bytes,
            "blob_bytes_human": format_size(result.blob_bytes),
            "live_blobs": result.live_blob_count,
            "live_bytes": result.live_blob_bytes,
            "history_only_blobs": result.history_only_blob_count,
            "history_only_bytes": result.history_only_blob_bytes,
            "duplicate_blobs": result.duplicate_blob_count,
            "duplicate_wasted_bytes": result.duplicate_wasted_bytes,
            "matching_blobs": result.matching_blob_count,
        },
        "largest_blobs": [
            {
                "sha": entry.sha,
                "size": entry.size,
                "size_human": entry.size_human,
                "status": entry.status,
                "ext": entry.ext,
                "paths": entry.paths,
                "path": entry.path,
            }
            for entry in result.largest_blobs
        ],
        "extensions": [
            {
                "ext": stat.ext,
                "blobs": stat.blobs,
                "bytes": stat.bytes,
                "bytes_human": format_size(stat.bytes),
            }
            for stat in result.extensions
        ],
        "insights": list(result.insights),
        "gate": None
        if gate is None
        else {
            "fail_over": gate.fail_over,
            "fail_over_human": gate.fail_over_human,
            "largest_blob": gate.largest_size,
            "largest_blob_human": gate.largest_size_human,
            "largest_path": gate.largest_path,
            "passed": gate.passed,
        },
    }


def render_json(result: ScanResult) -> str:
    return json.dumps(to_dict(result), ensure_ascii=False, indent=2) + "\n"


def render_markdown(result: ScanResult) -> str:
    lines: list[str] = [
        "# git-size-audit report",
        "",
        f"`{TOOL_NAME}` {result.version} — full-history blob audit of `{result.repo}`",
        "",
        "| Fact | Value |",
        "|---|---|",
        f"| HEAD | {_md_code(head_label(result))} |",
        "| Scope | all refs (`git rev-list --objects --all`) |",
        f"| Objects scanned | {result.object_count} ({result.blob_count} blobs) |",
        f"| Unique blob data | **{format_size(result.blob_bytes)}** |",
        f"| ↳ from HEAD | {result.live_blob_count} blobs, {format_size(result.live_blob_bytes)} |",
        f"| ↳ history only (deleted) | {result.history_only_blob_count} blobs, "
        f"{format_size(result.history_only_blob_bytes)} |",
    ]
    if result.duplicate_blob_count:
        lines.append(
            f"| Duplicate blobs in HEAD | {result.duplicate_blob_count} blob(s), "
            f"{format_size(result.duplicate_wasted_bytes)} wasted on extra paths |"
        )
    else:
        lines.append("| Duplicate blobs in HEAD | 0 |")
    lines.append(f"| Threshold | {_md_escape(_threshold_line(result))} |")
    gate = result.gate
    if gate is not None:
        if gate.passed:
            gate_text = f"**PASS** — largest blob {gate.largest_size_human} <= {gate.fail_over_human}"
        else:
            where = f" ({_md_code(gate.largest_path)})" if gate.largest_path else ""
            gate_text = (
                f"**FAIL** — largest blob {gate.largest_size_human} > {gate.fail_over_human}{where}"
            )
        lines.append(f"| Fail-over gate | {gate_text} |")
    lines.append("")

    lines.append(f"## Largest blobs (>={format_size(result.min_size)})")
    lines.append("")
    if result.largest_blobs:
        lines.append("| Size | Status | Ext | Paths | Blob | Path |")
        lines.append("|---:|---|---|---:|---|---|")
        for entry in result.largest_blobs:
            lines.append(
                "| "
                + " | ".join(
                    [
                        entry.size_human,
                        entry.status,
                        _md_code(entry.ext or "(none)"),
                        str(entry.paths) if entry.live else "-",
                        _md_code(short_sha(entry.sha)),
                        _md_code(entry.path or "(unknown path)"),
                    ]
                )
                + " |"
            )
        if result.matching_blob_count > len(result.largest_blobs) and result.top != 0:
            lines.append("")
            lines.append(
                f"<sub>top {len(result.largest_blobs)} of {result.matching_blob_count} matching blobs — "
                "rerun with `--top 0` for all.</sub>"
            )
    else:
        lines.append(f"No blobs >= {format_size(result.min_size)}.")
    lines.append("")

    lines.append("## Bytes by extension")
    lines.append("")
    if result.extensions and result.blob_bytes > 0:
        lines.append("| Extension | Blobs | Bytes | Share |")
        lines.append("|---|---:|---:|---:|")
        for stat in result.extensions:
            share = round(stat.bytes * 100 / result.blob_bytes)
            lines.append(
                f"| {_md_code(stat.ext or '(none)')} | {stat.blobs} | {format_size(stat.bytes)} | {share}% |"
            )
    else:
        lines.append("No blobs.")
    lines.append("")

    lines.append("## Insights")
    lines.append("")
    if result.insights:
        for insight in result.insights:
            lines.append(f"- {_md_escape(insight)}")
    else:
        lines.append("- (none)")
    lines.append("")
    return "\n".join(lines)


def render(result: ScanResult, fmt: str) -> str:
    if fmt == "text":
        return render_text(result)
    if fmt == "json":
        return render_json(result)
    if fmt == "markdown":
        return render_markdown(result)
    raise ValueError(f"unsupported format: {fmt}")
