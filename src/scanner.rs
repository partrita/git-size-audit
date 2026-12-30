//! Scan a git repository's full history (all refs) and summarise where the bytes are.

use std::collections::HashMap;

use crate::gitio::{self, GitError};
use crate::sizes::{format_size, py_round_int};
use crate::VERSION;

pub const DEFAULT_MIN_SIZE: i64 = 1024 * 1024; // 1 MiB
pub const DEFAULT_TOP: usize = 10;

/// Lower-case suffix of a path (``.PNG`` → ``.png``); empty string when there is none.
/// Mirrors `PurePosixPath(path).suffix.lower()`.
pub fn extension_of(path: &str) -> String {
    // PurePosixPath.name: last component after dropping empty and '.' parts.
    let mut name = "";
    for part in path.split('/') {
        if !part.is_empty() && part != "." {
            name = part;
        }
    }
    let chars: Vec<char> = name.chars().collect();
    if let Some(pos) = name.rfind('.') {
        let i = name[..pos].chars().count();
        if i > 0 && i < chars.len() - 1 {
            return name[pos..].to_lowercase();
        }
    }
    String::new()
}

/// One unique blob (git stores a blob once no matter how many commits/paths reference it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobEntry {
    pub sha: String,
    pub size: i64,
    pub path: String,
    pub live: bool,
    pub ext: String,
    /// number of paths in HEAD that reference this blob (0 when only in history)
    pub paths: usize,
}

impl BlobEntry {
    pub fn status(&self) -> &'static str {
        if self.live {
            "live"
        } else {
            "deleted"
        }
    }

    pub fn size_human(&self) -> String {
        format_size(self.size)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionStat {
    pub ext: String,
    pub blobs: usize,
    pub bytes: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateResult {
    pub fail_over: i64,
    pub largest_size: i64,
    pub largest_path: String,
    pub passed: bool,
}

impl GateResult {
    pub fn fail_over_human(&self) -> String {
        format_size(self.fail_over)
    }

    pub fn largest_size_human(&self) -> String {
        format_size(self.largest_size)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanResult {
    pub version: String,
    pub repo: String,
    pub branch: Option<String>,
    pub head: Option<String>,
    pub min_size: i64,
    pub top: usize,
    pub object_count: usize,
    pub blob_count: usize,
    pub blob_bytes: i64,
    pub live_blob_count: usize,
    pub live_blob_bytes: i64,
    pub history_only_blob_count: usize,
    pub history_only_blob_bytes: i64,
    pub duplicate_blob_count: usize,
    pub duplicate_wasted_bytes: i64,
    pub matching_blob_count: usize,
    /// top N blobs with size >= min_size, largest first
    pub largest_blobs: Vec<BlobEntry>,
    /// absolute largest blob regardless of min_size (for the gate)
    pub largest_blob: Option<BlobEntry>,
    /// all blobs, largest total bytes first
    pub extensions: Vec<ExtensionStat>,
    pub insights: Vec<String>,
    pub gate: Option<GateResult>,
}

/// Error from `scan_repo`: either a git/input error (exit 2) or a validation error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanError {
    Git(GitError),
    Value(String),
}

impl std::fmt::Display for ScanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ScanError::Git(e) => f.write_str(&e.0),
            ScanError::Value(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for ScanError {}

/// Audit every blob reachable from any ref (all branches, tags, stashes) of ``repo_arg``.
pub fn scan_repo(
    repo_arg: &str,
    min_size: i64,
    top: usize,
    fail_over: Option<i64>,
) -> Result<ScanResult, ScanError> {
    if min_size < 0 {
        return Err(ScanError::Value(
            "min_size must not be negative".to_string(),
        ));
    }
    let repo = gitio::resolve_repo(repo_arg).map_err(ScanError::Git)?;
    let head = gitio::head_state(&repo).map_err(ScanError::Git)?;
    let head_blobs = match &head.sha {
        Some(sha) => gitio::head_tree_blobs(&repo, sha).map_err(ScanError::Git)?,
        None => HashMap::new(),
    };

    let rev = gitio::rev_list_objects(&repo).map_err(ScanError::Git)?;
    let checked = gitio::batch_check(&repo, &rev.oids).map_err(ScanError::Git)?;

    let mut blob_sizes: HashMap<String, i64> = HashMap::new();
    let mut blob_order: Vec<String> = Vec::new();
    let mut object_count: usize = 0;
    for (oid, obj_type, size) in checked {
        object_count += 1;
        if obj_type == "blob" {
            if !blob_sizes.contains_key(&oid) {
                blob_order.push(oid.clone());
            }
            blob_sizes.insert(oid, size);
        }
    }

    let mut entries: Vec<BlobEntry> = Vec::with_capacity(blob_sizes.len());
    for oid in &blob_order {
        let size = blob_sizes[oid];
        let (path, live, path_count) = match head_blobs.get(oid) {
            Some(head_paths) if !head_paths.is_empty() => {
                (head_paths[0].clone(), true, head_paths.len())
            }
            _ => (
                rev.paths.get(oid).cloned().unwrap_or_default(),
                false,
                0usize,
            ),
        };
        entries.push(BlobEntry {
            sha: oid.clone(),
            size,
            ext: extension_of(&path),
            path,
            live,
            paths: path_count,
        });
    }

    // Deterministic order: largest first, then path, then object id.
    entries.sort_by(|a, b| {
        b.size
            .cmp(&a.size)
            .then_with(|| a.path.cmp(&b.path))
            .then_with(|| a.sha.cmp(&b.sha))
    });

    let blob_count = entries.len();
    let blob_bytes: i64 = entries.iter().map(|e| e.size).sum();
    let live_entries: Vec<&BlobEntry> = entries.iter().filter(|e| e.live).collect();
    let history_only: Vec<&BlobEntry> = entries.iter().filter(|e| !e.live).collect();
    let live_blob_count = live_entries.len();
    let live_blob_bytes: i64 = live_entries.iter().map(|e| e.size).sum();
    let history_only_blob_count = history_only.len();
    let history_only_blob_bytes: i64 = history_only.iter().map(|e| e.size).sum();

    let duplicates: Vec<&&BlobEntry> = live_entries.iter().filter(|e| e.paths > 1).collect();
    let duplicate_blob_count = duplicates.len();
    let duplicate_wasted_bytes: i64 = duplicates
        .iter()
        .map(|e| ((e.paths - 1) as i64) * e.size)
        .sum();

    // Per-extension totals (insertion order preserved, then sorted by bytes desc / ext asc).
    let mut ext_index: HashMap<String, usize> = HashMap::new();
    let mut ext_totals: Vec<(String, usize, i64)> = Vec::new();
    for entry in &entries {
        let idx = match ext_index.get(&entry.ext) {
            Some(&idx) => idx,
            None => {
                ext_index.insert(entry.ext.clone(), ext_totals.len());
                ext_totals.push((entry.ext.clone(), 0, 0));
                ext_totals.len() - 1
            }
        };
        ext_totals[idx].1 += 1;
        ext_totals[idx].2 += entry.size;
    }
    let mut extensions: Vec<ExtensionStat> = ext_totals
        .into_iter()
        .map(|(ext, blobs, bytes)| ExtensionStat { ext, blobs, bytes })
        .collect();
    extensions.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.ext.cmp(&b.ext)));

    let matching: Vec<&BlobEntry> = entries.iter().filter(|e| e.size >= min_size).collect();
    let matching_blob_count = matching.len();
    let shown: Vec<BlobEntry> = if top == 0 {
        matching.iter().map(|e| (*e).clone()).collect()
    } else {
        matching.iter().take(top).map(|e| (*e).clone()).collect()
    };

    let largest: Option<BlobEntry> = entries.first().cloned();
    let gate = fail_over.map(|limit| {
        let largest_size = largest.as_ref().map(|e| e.size).unwrap_or(0);
        let largest_path = largest.as_ref().map(|e| e.path.clone()).unwrap_or_default();
        let passed = largest.as_ref().map(|e| e.size <= limit).unwrap_or(true);
        GateResult {
            fail_over: limit,
            largest_size,
            largest_path,
            passed,
        }
    });

    let mut insights: Vec<String> = Vec::new();
    if entries.is_empty() {
        insights.push("No blobs found — this repository has no commits yet.".to_string());
    } else {
        if !history_only.is_empty() {
            insights.push(format!(
                "{} blob(s) ({}) are reachable from history but not from HEAD — files deleted in a later commit stay in every clone until history is rewritten.",
                history_only_blob_count,
                format_size(history_only_blob_bytes)
            ));
        }
        if duplicate_blob_count > 0 {
            insights.push(format!(
                "{} blob(s) are referenced by more than one path in HEAD — {} is wasted on duplicate checkouts of identical content.",
                duplicate_blob_count,
                format_size(duplicate_wasted_bytes)
            ));
        }
        if let Some(top_ext) = extensions.first() {
            if blob_bytes > 0 {
                let share = py_round_int((top_ext.bytes as f64) * 100.0 / (blob_bytes as f64));
                if share >= 50 && blob_count > 1 {
                    let label = if top_ext.ext.is_empty() {
                        "(no extension)".to_string()
                    } else {
                        top_ext.ext.clone()
                    };
                    insights.push(format!(
                        "{} is the dominant extension: {} ({}% of unique blob bytes, {} blob(s)).",
                        label,
                        format_size(top_ext.bytes),
                        share,
                        top_ext.blobs
                    ));
                }
            }
        }
        if let Some(largest) = &largest {
            if blob_bytes > 0
                && (largest.size as f64) * 100.0 / (blob_bytes as f64) >= 25.0
                && blob_count > 1
            {
                let share = (largest.size as f64) * 100.0 / (blob_bytes as f64);
                let path = if largest.path.is_empty() {
                    "(unknown path)"
                } else {
                    largest.path.as_str()
                };
                insights.push(format!(
                    "A single blob ({}, {}) holds {:.0}% of all unique blob bytes.",
                    path,
                    format_size(largest.size),
                    share
                ));
            }
        }
        if let Some(largest) = &largest {
            if largest.size < min_size {
                let path = if largest.path.is_empty() {
                    "(unknown path)"
                } else {
                    largest.path.as_str()
                };
                insights.push(format!(
                    "No blob reaches the {} threshold — the largest is {} ({}).",
                    format_size(min_size),
                    format_size(largest.size),
                    path
                ));
            }
        }
    }

    Ok(ScanResult {
        version: VERSION.to_string(),
        repo: repo_arg.to_string(),
        branch: head.branch,
        head: head.sha,
        min_size,
        top,
        object_count,
        blob_count,
        blob_bytes,
        live_blob_count,
        live_blob_bytes,
        history_only_blob_count,
        history_only_blob_bytes,
        duplicate_blob_count,
        duplicate_wasted_bytes,
        matching_blob_count,
        largest_blobs: shown,
        largest_blob: largest,
        extensions,
        insights,
        gate,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_of_cases() {
        assert_eq!(extension_of("models/weights.npy"), ".npy");
        assert_eq!(extension_of("PHOTO.PNG"), ".png");
        assert_eq!(extension_of("archive.tar.gz"), ".gz");
        assert_eq!(extension_of("Makefile"), "");
        assert_eq!(extension_of(".gitignore"), "");
        assert_eq!(extension_of(""), "");
        assert_eq!(extension_of("foo."), "");
        assert_eq!(extension_of("dir/a.b/"), ".b");
        assert_eq!(extension_of(".a.b"), ".b");
        assert_eq!(extension_of("a..b"), ".b");
        assert_eq!(extension_of("..."), "");
        assert_eq!(extension_of(".."), "");
    }
}
