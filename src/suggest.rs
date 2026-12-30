//! Draft cleanup commands for a bloated repository — printed only, never executed.

use std::collections::HashSet;

use crate::render::short_sha;
use crate::scanner::{scan_repo, BlobEntry, ScanError, ScanResult, DEFAULT_MIN_SIZE};
use crate::sizes::{format_size, git_size_arg};
use crate::TOOL_NAME;

const HEADER_NOTE: &str = "READ-ONLY: git-size-audit only prints the commands below. Nothing here has been executed and no repository files were touched.";

/// Python `shlex.quote` (ASCII safe set `[A-Za-z0-9_@%+=:,./-]`, otherwise single-quoted
/// with embedded quotes turned into `'"'"'`).
pub fn shlex_quote(value: &str) -> String {
    if value.is_empty() {
        return "''".to_string();
    }
    let safe = value.chars().all(|c| {
        c.is_ascii_alphanumeric()
            || matches!(c, '_' | '@' | '%' | '+' | '=' | ':' | ',' | '.' | '/' | '-')
    });
    if safe {
        return value.to_string();
    }
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

fn suggestion_targets(result: &ScanResult) -> (Vec<&BlobEntry>, Vec<&BlobEntry>, Vec<&BlobEntry>) {
    let all_blobs: Vec<&BlobEntry> = result.largest_blobs.iter().collect();
    let live: Vec<&BlobEntry> = all_blobs.iter().copied().filter(|e| e.live).collect();
    let deleted: Vec<&BlobEntry> = all_blobs.iter().copied().filter(|e| !e.live).collect();
    (all_blobs, live, deleted)
}

fn summary_lines(result: &ScanResult) -> Vec<String> {
    let mut lines = vec![
        "Summary".to_string(),
        format!(
            "  Unique blob data : {} across {} blobs ({} objects scanned)",
            format_size(result.blob_bytes),
            result.blob_count,
            result.object_count
        ),
        format!(
            "  From HEAD        : {} blobs, {}",
            result.live_blob_count,
            format_size(result.live_blob_bytes)
        ),
        format!(
            "  History only     : {} blobs, {} (deleted in HEAD, still in every clone)",
            result.history_only_blob_count,
            format_size(result.history_only_blob_bytes)
        ),
    ];
    if result.duplicate_blob_count > 0 {
        lines.push(format!(
            "  Duplicate in HEAD: {} blob(s), {} wasted on extra paths",
            result.duplicate_blob_count,
            format_size(result.duplicate_wasted_bytes)
        ));
    } else {
        lines.push("  Duplicate in HEAD: 0".to_string());
    }
    lines.push(format!(
        "  Threshold        : blobs >= {} ({} matching)",
        format_size(result.min_size),
        result.matching_blob_count
    ));
    lines
}

fn blob_table(blobs: &[&BlobEntry]) -> Vec<String> {
    let headers = ["SIZE", "STATUS", "BLOB", "PATH"];
    let rows: Vec<Vec<String>> = blobs
        .iter()
        .map(|entry| {
            let path_text = if entry.path.is_empty() {
                "(unknown path)".to_string()
            } else {
                entry.path.clone()
            };
            let suffix = if entry.paths > 1 {
                format!("  (+{} more path(s) in HEAD)", entry.paths - 1)
            } else {
                String::new()
            };
            vec![
                entry.size_human(),
                entry.status().to_string(),
                short_sha(&entry.sha),
                format!("{}{}", path_text, suffix),
            ]
        })
        .collect();
    let mut widths: Vec<usize> = headers.iter().map(|h| h.chars().count()).collect();
    for row in &rows {
        for (i, cell) in row.iter().enumerate() {
            let len = cell.chars().count();
            if len > widths[i] {
                widths[i] = len;
            }
        }
    }
    let fmt = |cells: &[String]| -> String {
        let parts: Vec<String> = cells
            .iter()
            .enumerate()
            .map(|(i, cell)| {
                let len = cell.chars().count();
                if len >= widths[i] {
                    cell.clone()
                } else {
                    let mut out = cell.clone();
                    out.extend(std::iter::repeat(' ').take(widths[i] - len));
                    out
                }
            })
            .collect();
        let joined = parts.join("  ");
        format!("  {}", joined.trim_end_matches(crate::sizes::py_is_space))
    };
    let mut lines: Vec<String> = vec![fmt(&headers
        .iter()
        .map(|h| h.to_string())
        .collect::<Vec<String>>())];
    for row in &rows {
        lines.push(fmt(row));
    }
    lines
}

pub fn render_suggestions(result: &ScanResult) -> String {
    let (all_blobs, live, _deleted) = suggestion_targets(result);
    let threshold_human = format_size(result.min_size);
    let threshold_arg = git_size_arg(result.min_size);

    let mut lines: Vec<String> = vec![
        format!(
            "{} {} — cleanup suggestions for {}",
            TOOL_NAME, result.version, result.repo
        ),
        String::new(),
        HEADER_NOTE.to_string(),
        String::new(),
    ];
    lines.extend(summary_lines(result));
    lines.push(String::new());

    if all_blobs.is_empty() {
        if result.blob_count == 0 {
            lines.push(
                "Nothing to suggest: this repository has no blobs yet (no commits).".to_string(),
            );
            lines.push(String::new());
            return lines.join("\n");
        }
        let (largest_size, largest_path) = match &result.largest_blob {
            Some(largest) => (
                format_size(largest.size),
                if largest.path.is_empty() {
                    "(unknown path)".to_string()
                } else {
                    largest.path.clone()
                },
            ),
            None => ("0 B".to_string(), "(unknown path)".to_string()),
        };
        lines.push(format!(
            "Nothing to suggest: no blob reachable from any ref is >= {} (largest: {}, {}).",
            threshold_human, largest_size, largest_path
        ));
        lines.push(String::new());
        lines.extend(
            [
                "If the clone is still slow, look at the other usual causes:",
                "  - long history with many small edits: shallow clones (git clone --depth 1) or `git gc --prune=now`",
                "  - a big working tree instead of history: compare `du -sh .` with `du -sh .git`",
                "  - stale remote branches or tags you no longer need",
            ]
            .iter()
            .map(|s| s.to_string()),
        );
        lines.push(String::new());
        return lines.join("\n");
    }

    lines.extend(
        [
            "1. Back up the repository first — history rewriting is destructive and cannot be undone",
            "     git clone --mirror <repo-url> repo-backup.git",
            "",
            "2. Install git-filter-repo (the supported successor to git filter-branch)",
            "     pipx install git-filter-repo        # or: pip install git-filter-repo",
            "",
            "3. Remove large blobs from history — pick ONE approach (a, b or c)",
            &format!(
                "   3a. Broad cut: drop every blob larger than {} from all commits",
                threshold_human
            ),
            &format!("         git filter-repo --strip-blobs-bigger-than {}", threshold_arg),
            "",
            "   3b. Exact cut: drop only these blob ids from all commits",
            "         git filter-repo --strip-blobs-with-ids strip-ids.txt",
            "       where strip-ids.txt contains one full blob id per line:",
        ]
        .into_iter()
        .map(|s| s.to_string()),
    );
    for entry in &all_blobs {
        let path = if entry.path.is_empty() {
            "(unknown path)".to_string()
        } else {
            entry.path.clone()
        };
        lines.push(format!(
            "         {}  ({}, {}, {})",
            entry.sha,
            entry.size_human(),
            entry.status(),
            path
        ));
    }
    lines.push(String::new());

    let mut path_entries: Vec<&BlobEntry> = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();
    for entry in &all_blobs {
        if !entry.path.is_empty() && !seen_paths.contains(&entry.path) {
            seen_paths.insert(entry.path.clone());
            path_entries.push(*entry);
        }
    }
    lines.push(
        "   3c. Path cut: drop a specific path from every commit (one command per path)"
            .to_string(),
    );
    for entry in &path_entries {
        lines.push(format!(
            "         git filter-repo --invert-paths --path {}",
            shlex_quote(&entry.path)
        ));
    }
    lines.push(
        "       (this removes every version of the path; for live files see step 4 first)"
            .to_string(),
    );
    lines.push(String::new());

    lines.push("4. Large files still tracked in HEAD (live blobs)".to_string());
    if !live.is_empty() {
        lines.push(
            "   Stripping a live blob deletes its path from the current checkout. If the file is still"
                .to_string(),
        );
        lines.push(
            "   needed, move it out of git (Git LFS, a release asset, cloud storage) before rewriting history."
                .to_string(),
        );
        for entry in &live {
            let quoted = shlex_quote(&entry.path);
            let extra = if entry.paths > 1 {
                format!(", referenced by {} paths in HEAD", entry.paths)
            } else {
                String::new()
            };
            let path = if entry.path.is_empty() {
                "(unknown path)".to_string()
            } else {
                entry.path.clone()
            };
            lines.push(format!("     {}  ({}{})", path, entry.size_human(), extra));
            lines.push(format!("        git rm --cached {}", quoted));
            lines.push(format!("        echo {} >> .gitignore", quoted));
            let commit_path = if entry.path.is_empty() {
                "blob"
            } else {
                entry.path.as_str()
            };
            lines.push(format!(
                "        git commit -m {}",
                shlex_quote(&format!("Stop tracking large file {}", commit_path))
            ));
            lines.push(
                "        # then repeat step 3 if the blob should also leave history".to_string(),
            );
        }
    } else {
        lines.push(
            "   (none — every big blob is already deleted from HEAD and lives only in history)"
                .to_string(),
        );
    }
    lines.push(String::new());

    lines.extend(
        [
            "5. Prune locally, verify, then publish".to_string(),
            "     git reflog expire --expire=now --all && git gc --prune=now --aggressive".to_string(),
            format!("     git-size-audit scan . --fail-over {}", threshold_arg),
            "     git push --force --all".to_string(),
            "     git push --force --tags".to_string(),
            "   Every collaborator must re-clone (or hard-reset to the rewritten history); open pull requests".to_string(),
            "   still point at the old commits.".to_string(),
            String::new(),
            "Notes".to_string(),
            "  - Rewriting history changes every commit id: forks, open PRs, tags and pinned SHAs are affected.".to_string(),
            "    Tell your team before you push the rewrite, and never rewrite a branch you do not control.".to_string(),
            "  - If git-filter-repo is not allowed, BFG removes the same blobs:".to_string(),
            format!("      java -jar bfg.jar --strip-blobs-bigger-than {}", threshold_arg),
            "  - To keep the files but shrink history, use Git LFS instead: `git lfs track '*.npy'`.".to_string(),
            String::new(),
            format!(
                "Blobs covered by these suggestions (>= {}, largest first)",
                threshold_human
            ),
        ],
    );
    lines.extend(blob_table(&all_blobs));
    lines.push(String::new());
    lines.join("\n")
}

/// Scan ``repo_arg`` and return a text draft of cleanup commands (never executes anything).
pub fn suggest_cleanup(repo_arg: &str, min_size: i64) -> Result<String, ScanError> {
    if min_size < 0 {
        return Err(ScanError::Value(
            "min_size must not be negative".to_string(),
        ));
    }
    let result = scan_repo(repo_arg, min_size, 0, None)?;
    Ok(render_suggestions(&result))
}

/// Unused import guard: keeps `DEFAULT_MIN_SIZE` referenced for callers.
pub const SUGGEST_DEFAULT_MIN_SIZE: i64 = DEFAULT_MIN_SIZE;
