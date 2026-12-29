"""Command-line interface for git-size-audit."""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

from . import __version__
from .gitio import GitError
from .render import FORMATS, render
from .scanner import DEFAULT_MIN_SIZE, DEFAULT_TOP, scan_repo
from .sizes import parse_size
from .suggest import suggest_cleanup

TOOL_NAME = "git-size-audit"
EXIT_OK = 0
EXIT_GATE_FAILED = 1
EXIT_ERROR = 2


class CliError(RuntimeError):
    """Usage-level error that should exit with code 2."""


def _size_arg(text: str) -> int:
    try:
        return parse_size(text)
    except ValueError as exc:
        raise argparse.ArgumentTypeError(str(exc)) from exc


def _top_arg(text: str) -> int:
    try:
        value = int(text)
    except ValueError as exc:
        raise argparse.ArgumentTypeError(f"invalid count: {text!r}") from exc
    if value < 0:
        raise argparse.ArgumentTypeError("--top must be 0 (all) or a positive number")
    return value


def _emit(text: str, output: str | None) -> None:
    if output:
        try:
            Path(output).write_text(text, encoding="utf-8")
        except OSError as exc:
            raise CliError(f"cannot write {output}: {exc.strerror or exc}") from exc
        print(f"wrote {output}", file=sys.stderr)
    else:
        sys.stdout.write(text)


def _cmd_scan(args: argparse.Namespace) -> int:
    result = scan_repo(args.repo, min_size=args.min_size, top=args.top, fail_over=args.fail_over)
    _emit(render(result, args.format), args.output)
    if result.gate is not None and not result.gate.passed:
        gate = result.gate
        where = f" ({gate.largest_path})" if gate.largest_path else ""
        print(
            f"{TOOL_NAME}: fail-over exceeded: largest blob {gate.largest_size_human} > "
            f"{gate.fail_over_human}{where}",
            file=sys.stderr,
        )
        return EXIT_GATE_FAILED
    return EXIT_OK


def _cmd_suggest(args: argparse.Namespace) -> int:
    _emit(suggest_cleanup(args.repo, min_size=args.min_size), args.output)
    return EXIT_OK


def _cmd_version(_args: argparse.Namespace) -> int:
    print(f"{TOOL_NAME} {__version__}")
    return EXIT_OK


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog=TOOL_NAME,
        description=(
            "Audit the full git history for bloated blobs, deleted large files, duplicates and "
            "per-extension size — and suggest (never run) git filter-repo cleanup commands."
        ),
    )
    parser.add_argument("--version", action="version", version=f"%(prog)s {__version__}")
    subparsers = parser.add_subparsers(dest="command", required=True)

    scan_parser = subparsers.add_parser("scan", help="scan every ref and report where the bytes are")
    scan_parser.add_argument("repo", nargs="?", default=".", metavar="REPO_PATH", help="repository path (default: .)")
    scan_parser.add_argument(
        "--top",
        type=_top_arg,
        default=DEFAULT_TOP,
        metavar="N",
        help=f"show the N largest blobs (0 = all; default {DEFAULT_TOP})",
    )
    scan_parser.add_argument(
        "--min-size",
        type=_size_arg,
        default=DEFAULT_MIN_SIZE,
        metavar="SIZE",
        help="only list blobs >= SIZE (e.g. 500K, 1M, 2GiB; default 1M)",
    )
    scan_parser.add_argument(
        "--format",
        choices=FORMATS,
        default="text",
        help="output format (default: text)",
    )
    scan_parser.add_argument(
        "--fail-over",
        type=_size_arg,
        default=None,
        metavar="SIZE",
        help="exit 1 if the largest blob in history is larger than SIZE (CI gate)",
    )
    scan_parser.add_argument("--output", metavar="FILE", help="write the report to FILE instead of stdout")
    scan_parser.set_defaults(func=_cmd_scan)

    suggest_parser = subparsers.add_parser(
        "suggest",
        help="print git filter-repo cleanup commands for review (never executes them)",
    )
    suggest_parser.add_argument(
        "repo", nargs="?", default=".", metavar="REPO_PATH", help="repository path (default: .)"
    )
    suggest_parser.add_argument(
        "--min-size",
        type=_size_arg,
        default=DEFAULT_MIN_SIZE,
        metavar="SIZE",
        help="blobs >= SIZE to include in the suggestions (default 1M)",
    )
    suggest_parser.add_argument("--output", metavar="FILE", help="write the suggestions to FILE instead of stdout")
    suggest_parser.set_defaults(func=_cmd_suggest)

    version_parser = subparsers.add_parser("version", help="print the version and exit")
    version_parser.set_defaults(func=_cmd_version)
    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        return int(args.func(args))
    except (GitError, CliError, ValueError) as exc:
        print(f"{TOOL_NAME}: error: {exc}", file=sys.stderr)
        return EXIT_ERROR
