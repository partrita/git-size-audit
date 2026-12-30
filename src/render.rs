//! Render a [`ScanResult`] as text, JSON or Markdown. Output is deterministic.

use crate::json::{self, JsonValue};
use crate::scanner::ScanResult;
use crate::sizes::{format_size, py_round_int};
use crate::TOOL_NAME;

pub const FORMATS: [&str; 3] = ["text", "json", "markdown"];

pub fn short_sha(sha: &str) -> String {
    sha.chars().take(12).collect()
}

pub fn head_label(result: &ScanResult) -> String {
    let Some(head) = &result.head else {
        return "(no commits)".to_string();
    };
    match &result.branch {
        Some(branch) => format!("{} ({})", short_sha(head), branch),
        None => format!("{} (detached HEAD)", short_sha(head)),
    }
}

fn py_ljust(text: &str, width: usize) -> String {
    let len = text.chars().count();
    if len >= width {
        text.to_string()
    } else {
        let mut out = text.to_string();
        out.extend(std::iter::repeat(' ').take(width - len));
        out
    }
}

fn py_rjust(text: &str, width: usize) -> String {
    let len = text.chars().count();
    if len >= width {
        text.to_string()
    } else {
        let mut out = String::new();
        out.extend(std::iter::repeat(' ').take(width - len));
        out.push_str(text);
        out
    }
}

/// Python `\n`-joined list where the final join keeps a trailing newline only via the
/// caller: Python `"\n".join(lines)` of a list ending with `""` ends with `"\n"`.
fn join_lines(lines: &[String]) -> String {
    lines.join("\n")
}

fn table(headers: &[&str], rows: &[Vec<String>], right: &[usize]) -> Vec<String> {
    let mut widths: Vec<usize> = headers.iter().map(|h| h.chars().count()).collect();
    for row in rows {
        for (i, cell) in row.iter().enumerate() {
            let len = cell.chars().count();
            if len > widths[i] {
                widths[i] = len;
            }
        }
    }
    let fmt = |cells: &[String]| -> String {
        let mut parts: Vec<String> = Vec::with_capacity(cells.len());
        for (i, cell) in cells.iter().enumerate() {
            if right.contains(&i) {
                parts.push(py_rjust(cell, widths[i]));
            } else {
                parts.push(py_ljust(cell, widths[i]));
            }
        }
        let joined = parts.join("  ");
        format!("  {}", joined.trim_end_matches(crate::sizes::py_is_space))
    };
    let mut lines: Vec<String> = Vec::new();
    let header_cells: Vec<String> = headers.iter().map(|h| h.to_string()).collect();
    lines.push(fmt(&header_cells));
    for row in rows {
        lines.push(fmt(row));
    }
    lines
}

fn threshold_line(result: &ScanResult) -> String {
    if result.top == 0 {
        return format!(
            "{} (all {} matching blobs shown)",
            format_size(result.min_size),
            result.matching_blob_count
        );
    }
    if result.matching_blob_count > result.largest_blobs.len() {
        return format!(
            "{} (showing top {} of {} matching blobs)",
            format_size(result.min_size),
            result.largest_blobs.len(),
            result.matching_blob_count
        );
    }
    format!(
        "{} (all {} matching blobs shown)",
        format_size(result.min_size),
        result.matching_blob_count
    )
}

fn gate_line(result: &ScanResult) -> Option<String> {
    let gate = result.gate.as_ref()?;
    if gate.passed {
        return Some(format!(
            "PASS (largest blob {} <= {})",
            gate.largest_size_human(),
            gate.fail_over_human()
        ));
    }
    let where_part = if gate.largest_path.is_empty() {
        String::new()
    } else {
        format!(": {}", gate.largest_path)
    };
    Some(format!(
        "FAIL (largest blob {} > {}{})",
        gate.largest_size_human(),
        gate.fail_over_human(),
        where_part
    ))
}

pub fn render_text(result: &ScanResult) -> String {
    let mut lines: Vec<String> = vec![
        format!("{} {} — repository size audit", TOOL_NAME, result.version),
        String::new(),
        format!("Repository      : {}", result.repo),
        format!("HEAD            : {}", head_label(result)),
        "Scope           : all refs (git rev-list --objects --all)".to_string(),
        format!(
            "Objects scanned : {} ({} blobs)",
            result.object_count, result.blob_count
        ),
        format!("Unique blob data: {}", format_size(result.blob_bytes)),
        format!(
            "  from HEAD     : {} blobs, {}",
            result.live_blob_count,
            format_size(result.live_blob_bytes)
        ),
        format!(
            "  history only  : {} blobs, {}",
            result.history_only_blob_count,
            format_size(result.history_only_blob_bytes)
        ),
    ];
    if result.duplicate_blob_count > 0 {
        lines.push(format!(
            "Duplicate blobs : {} blob(s), {} wasted on extra paths in HEAD",
            result.duplicate_blob_count,
            format_size(result.duplicate_wasted_bytes)
        ));
    } else {
        lines.push("Duplicate blobs : 0".to_string());
    }
    lines.push(format!("Threshold       : {}", threshold_line(result)));
    if let Some(gate) = gate_line(result) {
        lines.push(format!("Fail-over gate  : {}", gate));
    }
    lines.push(String::new());

    lines.push(format!(
        "Largest blobs (>={})",
        format_size(result.min_size)
    ));
    if !result.largest_blobs.is_empty() {
        let rows: Vec<Vec<String>> = result
            .largest_blobs
            .iter()
            .map(|entry| {
                vec![
                    entry.size_human(),
                    entry.status().to_string(),
                    if entry.ext.is_empty() {
                        "(none)".to_string()
                    } else {
                        entry.ext.clone()
                    },
                    if entry.live {
                        entry.paths.to_string()
                    } else {
                        "-".to_string()
                    },
                    short_sha(&entry.sha),
                    if entry.path.is_empty() {
                        "(unknown path)".to_string()
                    } else {
                        entry.path.clone()
                    },
                ]
            })
            .collect();
        lines.extend(table(
            &["SIZE", "STATUS", "EXT", "PATHS", "BLOB", "PATH"],
            &rows,
            &[3],
        ));
        if result.matching_blob_count > result.largest_blobs.len() && result.top != 0 {
            lines.push(format!(
                "  (top {} of {} matching blobs; use --top 0 for all)",
                result.largest_blobs.len(),
                result.matching_blob_count
            ));
        }
    } else {
        lines.push(format!("  No blobs >= {}.", format_size(result.min_size)));
    }
    lines.push(String::new());

    lines.push(format!(
        "Bytes by extension (all {} blobs)",
        result.blob_count
    ));
    if !result.extensions.is_empty() && result.blob_bytes > 0 {
        let rows: Vec<Vec<String>> = result
            .extensions
            .iter()
            .map(|stat| {
                let share = py_round_int((stat.bytes as f64) * 100.0 / (result.blob_bytes as f64));
                vec![
                    if stat.ext.is_empty() {
                        "(none)".to_string()
                    } else {
                        stat.ext.clone()
                    },
                    stat.blobs.to_string(),
                    format_size(stat.bytes),
                    format!("{}%", share),
                ]
            })
            .collect();
        lines.extend(table(
            &["EXT", "BLOBS", "BYTES", "SHARE"],
            &rows,
            &[1, 2, 3],
        ));
    } else {
        lines.push("  (no blobs)".to_string());
    }
    lines.push(String::new());

    lines.push("Insights".to_string());
    if !result.insights.is_empty() {
        for insight in &result.insights {
            lines.push(format!("  - {}", insight));
        }
    } else {
        lines.push("  (none)".to_string());
    }
    lines.push(String::new());
    join_lines(&lines)
}

fn md_escape(text: &str) -> String {
    text.replace('|', "\\|")
}

fn md_code(text: &str) -> String {
    format!("`{}`", md_escape(text))
}

pub fn to_dict(result: &ScanResult) -> JsonValue {
    let obj = |entries: Vec<(&str, JsonValue)>| -> JsonValue {
        JsonValue::Object(
            entries
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        )
    };
    let gate_value = match &result.gate {
        None => JsonValue::Null,
        Some(gate) => obj(vec![
            ("fail_over", JsonValue::Int(gate.fail_over)),
            ("fail_over_human", JsonValue::Str(gate.fail_over_human())),
            ("largest_blob", JsonValue::Int(gate.largest_size)),
            (
                "largest_blob_human",
                JsonValue::Str(gate.largest_size_human()),
            ),
            ("largest_path", JsonValue::Str(gate.largest_path.clone())),
            ("passed", JsonValue::Bool(gate.passed)),
        ]),
    };
    obj(vec![
        ("tool", JsonValue::Str(TOOL_NAME.to_string())),
        ("version", JsonValue::Str(result.version.clone())),
        ("repo", JsonValue::Str(result.repo.clone())),
        (
            "head",
            match &result.head {
                Some(h) => JsonValue::Str(h.clone()),
                None => JsonValue::Null,
            },
        ),
        (
            "branch",
            match &result.branch {
                Some(b) => JsonValue::Str(b.clone()),
                None => JsonValue::Null,
            },
        ),
        ("min_size", JsonValue::Int(result.min_size)),
        ("top", JsonValue::Int(result.top as i64)),
        (
            "summary",
            obj(vec![
                ("objects", JsonValue::Int(result.object_count as i64)),
                ("blobs", JsonValue::Int(result.blob_count as i64)),
                ("blob_bytes", JsonValue::Int(result.blob_bytes)),
                (
                    "blob_bytes_human",
                    JsonValue::Str(format_size(result.blob_bytes)),
                ),
                ("live_blobs", JsonValue::Int(result.live_blob_count as i64)),
                ("live_bytes", JsonValue::Int(result.live_blob_bytes)),
                (
                    "history_only_blobs",
                    JsonValue::Int(result.history_only_blob_count as i64),
                ),
                (
                    "history_only_bytes",
                    JsonValue::Int(result.history_only_blob_bytes),
                ),
                (
                    "duplicate_blobs",
                    JsonValue::Int(result.duplicate_blob_count as i64),
                ),
                (
                    "duplicate_wasted_bytes",
                    JsonValue::Int(result.duplicate_wasted_bytes),
                ),
                (
                    "matching_blobs",
                    JsonValue::Int(result.matching_blob_count as i64),
                ),
            ]),
        ),
        (
            "largest_blobs",
            JsonValue::Array(
                result
                    .largest_blobs
                    .iter()
                    .map(|entry| {
                        obj(vec![
                            ("sha", JsonValue::Str(entry.sha.clone())),
                            ("size", JsonValue::Int(entry.size)),
                            ("size_human", JsonValue::Str(entry.size_human())),
                            ("status", JsonValue::Str(entry.status().to_string())),
                            ("ext", JsonValue::Str(entry.ext.clone())),
                            ("paths", JsonValue::Int(entry.paths as i64)),
                            ("path", JsonValue::Str(entry.path.clone())),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "extensions",
            JsonValue::Array(
                result
                    .extensions
                    .iter()
                    .map(|stat| {
                        obj(vec![
                            ("ext", JsonValue::Str(stat.ext.clone())),
                            ("blobs", JsonValue::Int(stat.blobs as i64)),
                            ("bytes", JsonValue::Int(stat.bytes)),
                            ("bytes_human", JsonValue::Str(format_size(stat.bytes))),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "insights",
            JsonValue::Array(
                result
                    .insights
                    .iter()
                    .map(|s| JsonValue::Str(s.clone()))
                    .collect(),
            ),
        ),
        ("gate", gate_value),
    ])
}

pub fn render_json(result: &ScanResult) -> String {
    format!("{}\n", json::dump_pretty(&to_dict(result)))
}

pub fn render_markdown(result: &ScanResult) -> String {
    let mut lines: Vec<String> = vec![
        "# git-size-audit report".to_string(),
        String::new(),
        format!(
            "`{}` {} — full-history blob audit of `{}`",
            TOOL_NAME, result.version, result.repo
        ),
        String::new(),
        "| Fact | Value |".to_string(),
        "|---|---|".to_string(),
        format!("| HEAD | {} |", md_code(&head_label(result))),
        "| Scope | all refs (`git rev-list --objects --all`) |".to_string(),
        format!(
            "| Objects scanned | {} ({} blobs) |",
            result.object_count, result.blob_count
        ),
        format!(
            "| Unique blob data | **{}** |",
            format_size(result.blob_bytes)
        ),
        format!(
            "| ↳ from HEAD | {} blobs, {} |",
            result.live_blob_count,
            format_size(result.live_blob_bytes)
        ),
        format!(
            "| ↳ history only (deleted) | {} blobs, {} |",
            result.history_only_blob_count,
            format_size(result.history_only_blob_bytes)
        ),
    ];
    if result.duplicate_blob_count > 0 {
        lines.push(format!(
            "| Duplicate blobs in HEAD | {} blob(s), {} wasted on extra paths |",
            result.duplicate_blob_count,
            format_size(result.duplicate_wasted_bytes)
        ));
    } else {
        lines.push("| Duplicate blobs in HEAD | 0 |".to_string());
    }
    lines.push(format!(
        "| Threshold | {} |",
        md_escape(&threshold_line(result))
    ));
    if let Some(gate) = &result.gate {
        let gate_text = if gate.passed {
            format!(
                "**PASS** — largest blob {} <= {}",
                gate.largest_size_human(),
                gate.fail_over_human()
            )
        } else {
            let where_part = if gate.largest_path.is_empty() {
                String::new()
            } else {
                format!(" ({})", md_code(&gate.largest_path))
            };
            format!(
                "**FAIL** — largest blob {} > {}{}",
                gate.largest_size_human(),
                gate.fail_over_human(),
                where_part
            )
        };
        lines.push(format!("| Fail-over gate | {} |", gate_text));
    }
    lines.push(String::new());

    lines.push(format!(
        "## Largest blobs (>={})",
        format_size(result.min_size)
    ));
    lines.push(String::new());
    if !result.largest_blobs.is_empty() {
        lines.push("| Size | Status | Ext | Paths | Blob | Path |".to_string());
        lines.push("|---:|---|---|---:|---|---|".to_string());
        for entry in &result.largest_blobs {
            let cells = [
                entry.size_human(),
                entry.status().to_string(),
                md_code(if entry.ext.is_empty() {
                    "(none)"
                } else {
                    &entry.ext
                }),
                if entry.live {
                    entry.paths.to_string()
                } else {
                    "-".to_string()
                },
                md_code(&short_sha(&entry.sha)),
                md_code(if entry.path.is_empty() {
                    "(unknown path)"
                } else {
                    &entry.path
                }),
            ];
            lines.push(format!("| {} |", cells.join(" | ")));
        }
        if result.matching_blob_count > result.largest_blobs.len() && result.top != 0 {
            lines.push(String::new());
            lines.push(format!(
                "<sub>top {} of {} matching blobs — rerun with `--top 0` for all.</sub>",
                result.largest_blobs.len(),
                result.matching_blob_count
            ));
        }
    } else {
        lines.push(format!("No blobs >= {}.", format_size(result.min_size)));
    }
    lines.push(String::new());

    lines.push("## Bytes by extension".to_string());
    lines.push(String::new());
    if !result.extensions.is_empty() && result.blob_bytes > 0 {
        lines.push("| Extension | Blobs | Bytes | Share |".to_string());
        lines.push("|---|---:|---:|---:|".to_string());
        for stat in &result.extensions {
            let share = py_round_int((stat.bytes as f64) * 100.0 / (result.blob_bytes as f64));
            lines.push(format!(
                "| {} | {} | {} | {}% |",
                md_code(if stat.ext.is_empty() {
                    "(none)"
                } else {
                    &stat.ext
                }),
                stat.blobs,
                format_size(stat.bytes),
                share
            ));
        }
    } else {
        lines.push("No blobs.".to_string());
    }
    lines.push(String::new());

    lines.push("## Insights".to_string());
    lines.push(String::new());
    if !result.insights.is_empty() {
        for insight in &result.insights {
            lines.push(format!("- {}", md_escape(insight)));
        }
    } else {
        lines.push("- (none)".to_string());
    }
    lines.push(String::new());
    join_lines(&lines)
}

pub fn render(result: &ScanResult, fmt: &str) -> Result<String, String> {
    match fmt {
        "text" => Ok(render_text(result)),
        "json" => Ok(render_json(result)),
        "markdown" => Ok(render_markdown(result)),
        other => Err(format!("unsupported format: {}", other)),
    }
}
