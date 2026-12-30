//! Thin, read-only wrappers around the git CLI — the only external tool this package calls.
//!
//! Nothing here writes to the repository: every invocation is a read-only plumbing command
//! (``rev-parse``, ``rev-list``, ``cat-file --batch-check``, ``ls-tree``, ``symbolic-ref``).
//! Blob *contents* are never read; only object headers (id, type, size).

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::sizes::py_strip;

/// Raised when git cannot be run, the path is not a repository, or git exits non-zero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitError(pub String);

impl std::fmt::Display for GitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for GitError {}

impl From<String> for GitError {
    fn from(msg: String) -> Self {
        GitError(msg)
    }
}

fn git_cmd(repo: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(repo).args(args);
    cmd
}

fn strip_stdout(bytes: &[u8]) -> String {
    py_strip(&String::from_utf8_lossy(bytes)).to_string()
}

/// Run a read-only git command and return stdout, raising [`GitError`] on failure.
pub fn run_git(repo: &Path, args: &[&str]) -> Result<String, GitError> {
    let output = git_cmd(repo, args).output().map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            GitError("git executable not found on PATH".to_string())
        } else {
            GitError(format!("git {} failed: {}", args.join(" "), err))
        }
    })?;
    if !output.status.success() {
        let stderr = strip_stdout(&output.stderr);
        let stdout = strip_stdout(&output.stdout);
        let detail = if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else {
            format!("exit code {}", output.status.code().unwrap_or(-1))
        };
        return Err(GitError(format!(
            "git {} failed: {}",
            args.join(" "),
            detail
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn expand_user(path: &str) -> String {
    if path == "~" {
        if let Ok(home) = std::env::var("HOME") {
            return home;
        }
    } else if let Some(rest) = path.strip_prefix("~/") {
        if let Ok(home) = std::env::var("HOME") {
            let mut out = home;
            if !out.ends_with('/') {
                out.push('/');
            }
            out.push_str(rest);
            return out;
        }
    }
    path.to_string()
}

/// Validate that ``path`` is a directory inside a git repository (or a bare repository).
pub fn resolve_repo(path: &str) -> Result<PathBuf, GitError> {
    let candidate = PathBuf::from(expand_user(path));
    if !candidate.exists() {
        return Err(GitError(format!("path does not exist: {}", path)));
    }
    if !candidate.is_dir() {
        return Err(GitError(format!("not a directory: {}", path)));
    }
    let resolved = fs::canonicalize(&candidate)
        .map_err(|_| GitError(format!("not a git repository: {}", path)))?;
    let output = git_cmd(&resolved, &["rev-parse", "--git-dir"])
        .output()
        .map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                GitError("git executable not found on PATH".to_string())
            } else {
                GitError(err.to_string())
            }
        })?;
    if !output.status.success() {
        return Err(GitError(format!("not a git repository: {}", path)));
    }
    Ok(resolved)
}

/// Where HEAD points. ``sha`` is ``None`` for an unborn branch (no commits yet).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadState {
    pub sha: Option<String>,
    pub branch: Option<String>,
}

pub fn head_state(repo: &Path) -> Result<HeadState, GitError> {
    let sha_out = git_cmd(repo, &["rev-parse", "--verify", "--quiet", "HEAD"])
        .output()
        .map_err(|_| GitError("git executable not found on PATH".to_string()))?;
    let sha = if sha_out.status.success() {
        strip_stdout(&sha_out.stdout)
    } else {
        String::new()
    };
    let branch_out = git_cmd(repo, &["symbolic-ref", "--quiet", "--short", "HEAD"])
        .output()
        .map_err(|_| GitError("git executable not found on PATH".to_string()))?;
    let branch = if branch_out.status.success() {
        strip_stdout(&branch_out.stdout)
    } else {
        String::new()
    };
    Ok(HeadState {
        sha: if sha.is_empty() { None } else { Some(sha) },
        branch: if branch.is_empty() {
            None
        } else {
            Some(branch)
        },
    })
}

/// Result of listing every object reachable from any ref: object ids in git's order plus
/// the recorded path per object id (only non-empty paths are recorded; later ones overwrite).
pub struct RevListObjects {
    pub oids: Vec<String>,
    pub paths: HashMap<String, String>,
}

/// List every object reachable from any ref (``git rev-list --objects --all``).
pub fn rev_list_objects(repo: &Path) -> Result<RevListObjects, GitError> {
    let output = git_cmd(repo, &["rev-list", "--objects", "--all"])
        .output()
        .map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                GitError("git executable not found on PATH".to_string())
            } else {
                GitError(err.to_string())
            }
        })?;
    if !output.status.success() {
        let stderr = strip_stdout(&output.stderr);
        let detail = if !stderr.is_empty() {
            stderr
        } else {
            format!("exit code {}", output.status.code().unwrap_or(-1))
        };
        return Err(GitError(format!(
            "git rev-list --objects --all failed: {}",
            detail
        )));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut oids: Vec<String> = Vec::new();
    let mut paths: HashMap<String, String> = HashMap::new();
    for raw_line in stdout.split('\n') {
        // Python text mode translates a trailing \r\n; strip a trailing \r to match.
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line.is_empty() {
            continue;
        }
        let (oid, path) = match line.split_once(' ') {
            Some((a, b)) => (a, b),
            None => (line, ""),
        };
        if !path.is_empty() {
            paths.insert(oid.to_string(), path.to_string());
        }
        oids.push(oid.to_string());
    }
    Ok(RevListObjects { oids, paths })
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn spool_file(oids: &[String]) -> Result<File, GitError> {
    let n = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
    let path =
        std::env::temp_dir().join(format!("git-size-audit-{}-{}.spool", std::process::id(), n));
    let mut writer: File = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .read(true)
        .open(&path)
        .map_err(|err| GitError(format!("cannot create spool file: {}", err)))?;
    for oid in oids {
        writer
            .write_all(oid.as_bytes())
            .and_then(|_| writer.write_all(b"\n"))
            .map_err(|err| GitError(format!("cannot write spool file: {}", err)))?;
    }
    writer
        .flush()
        .map_err(|err| GitError(format!("cannot write spool file: {}", err)))?;
    let reader = File::open(&path).map_err(|err| GitError(err.to_string()))?;
    // Best-effort unlink while the open handle keeps the data alive (Python TemporaryFile).
    let _ = fs::remove_file(&path);
    Ok(reader)
}

/// ``(object_id, object_type, size)`` from ``git cat-file --batch-check``.
///
/// The ids are spooled to an unlinked temporary file that becomes git's stdin, so large
/// repositories never deadlock on a full pipe and object contents are never loaded.
/// Lines for missing objects (``<id> missing``) are skipped.
pub fn batch_check(repo: &Path, oids: &[String]) -> Result<Vec<(String, String, i64)>, GitError> {
    let stdin_file = spool_file(oids)?;
    let output = git_cmd(
        repo,
        &[
            "cat-file",
            "--batch-check=%(objectname) %(objecttype) %(objectsize)",
        ],
    )
    .stdin(Stdio::from(stdin_file))
    .output()
    .map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            GitError("git executable not found on PATH".to_string())
        } else {
            GitError(err.to_string())
        }
    })?;
    if !output.status.success() {
        let stderr = strip_stdout(&output.stderr);
        let detail = if !stderr.is_empty() {
            stderr
        } else {
            format!("exit code {}", output.status.code().unwrap_or(-1))
        };
        return Err(GitError(format!(
            "git cat-file --batch-check failed: {}",
            detail
        )));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut results = Vec::new();
    for raw_line in stdout.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() != 3 || !matches!(parts[1], "blob" | "tree" | "commit" | "tag") {
            continue;
        }
        if let Ok(size) = parts[2].parse::<i64>() {
            results.push((parts[0].to_string(), parts[1].to_string(), size));
        }
    }
    Ok(results)
}

/// Map blob id → list of paths reachable from ``head_sha`` (``git ls-tree -r -z``).
pub fn head_tree_blobs(
    repo: &Path,
    head_sha: &str,
) -> Result<HashMap<String, Vec<String>>, GitError> {
    let output = run_git(repo, &["ls-tree", "-r", "-z", head_sha])?;
    let mut blobs: HashMap<String, Vec<String>> = HashMap::new();
    for entry in output.split('\0') {
        if entry.is_empty() {
            continue;
        }
        let Some((meta, path)) = entry.split_once('\t') else {
            continue;
        };
        let fields: Vec<&str> = meta.split_whitespace().collect();
        if fields.len() < 3 {
            continue;
        }
        let obj_type = fields[1];
        let oid = fields[2];
        if obj_type != "blob" {
            continue; // submodules (type "commit")
        }
        blobs
            .entry(oid.to_string())
            .or_default()
            .push(path.to_string());
    }
    Ok(blobs)
}
