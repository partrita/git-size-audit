//! Scanner behaviour: live/deleted/duplicate classification, totals, gates, edge-case repositories.

mod common;

use common::{run_git_in, RepoBuilder};
use git_size_audit::gitio::GitError;
use git_size_audit::scanner::{extension_of, scan_repo, ScanError};
use git_size_audit::sizes::format_size;
use std::process::Command;

fn scan(
    repo: &RepoBuilder,
    min_size: i64,
    top: usize,
    fail_over: Option<i64>,
) -> git_size_audit::scanner::ScanResult {
    scan_repo(repo.path_str(), min_size, top, fail_over).unwrap()
}

fn ext_stat<'a>(
    result: &'a git_size_audit::scanner::ScanResult,
    ext: &str,
) -> &'a git_size_audit::scanner::ExtensionStat {
    result
        .extensions
        .iter()
        .find(|s| s.ext == ext)
        .unwrap_or_else(|| panic!("extension {:?} missing", ext))
}

#[test]
fn extension_of_cases() {
    assert_eq!(extension_of("models/weights.npy"), ".npy");
    assert_eq!(extension_of("PHOTO.PNG"), ".png");
    assert_eq!(extension_of("archive.tar.gz"), ".gz");
    assert_eq!(extension_of("Makefile"), "");
    assert_eq!(extension_of(".gitignore"), "");
    assert_eq!(extension_of(""), "");
}

#[test]
fn scan_separates_live_deleted_and_duplicates() {
    let repo = RepoBuilder::new("repo");
    repo.write("README.md", "hello\n");
    repo.commit("init");

    repo.write("big/deleted.bin", vec![b'a'; 2 * 1024 * 1024]);
    repo.commit("add big");

    repo.rm("big/deleted.bin");
    repo.write("small.txt", "after\n");
    repo.commit("remove big");

    repo.write("assets/logo.png", vec![b'L'; 1_200_000]);
    repo.write("assets/logo-copy.png", vec![b'L'; 1_200_000]);
    repo.commit("logo twice");

    repo.write("models/weights.npy", vec![b'w'; 3 * 1024 * 1024]);
    let head = repo.commit("weights");

    let result = scan(&repo, 1024 * 1024, 10, None);

    assert_eq!(result.repo, repo.path_str());
    assert_eq!(result.head.as_deref(), Some(head.as_str()));
    assert_eq!(result.branch.as_deref(), Some("main"));
    assert!(result.object_count > result.blob_count);
    assert_eq!(result.blob_count, 5); // README, deleted.bin, small.txt, logo, weights
    assert_eq!(result.blob_bytes, 6_442_892);
    assert_eq!(format_size(result.blob_bytes), "6.1 MiB");

    assert_eq!(result.live_blob_count, 4);
    assert_eq!(result.history_only_blob_count, 1);
    assert_eq!(result.history_only_blob_bytes, 2 * 1024 * 1024);

    assert_eq!(result.duplicate_blob_count, 1);
    assert_eq!(result.duplicate_wasted_bytes, 1_200_000);

    assert_eq!(result.min_size, 1024 * 1024);
    assert_eq!(result.matching_blob_count, 3);
    let paths: Vec<&str> = result
        .largest_blobs
        .iter()
        .map(|e| e.path.as_str())
        .collect();
    assert_eq!(
        paths,
        vec![
            "models/weights.npy",
            "big/deleted.bin",
            "assets/logo-copy.png"
        ]
    );

    let weights = &result.largest_blobs[0];
    let deleted = &result.largest_blobs[1];
    let logo = &result.largest_blobs[2];
    assert!(weights.live && weights.status() == "live" && weights.paths == 1);
    assert_eq!(weights.ext, ".npy");
    assert_eq!(weights.size_human(), "3.0 MiB");

    assert!(!deleted.live && deleted.status() == "deleted" && deleted.paths == 0);
    assert_eq!(deleted.ext, ".bin");
    assert_eq!(deleted.size, 2 * 1024 * 1024);

    assert!(logo.live && logo.paths == 2 && logo.size == 1_200_000);
    assert_eq!(result.largest_blob.as_ref().unwrap().sha, weights.sha);

    // extension totals cover every blob, not only the ones above the threshold
    assert_eq!(result.extensions[0].ext, ".npy");
    assert_eq!(result.extensions[0].bytes, 3 * 1024 * 1024);
    assert_eq!(result.extensions[0].blobs, 1);
    let png = ext_stat(&result, ".png");
    assert_eq!((png.blobs, png.bytes), (1, 1_200_000)); // duplicate blob counted once
    assert_eq!(ext_stat(&result, ".bin").bytes, 2 * 1024 * 1024);

    let joined = result.insights.join("\n");
    assert!(joined.contains("reachable from history but not from HEAD"));
    assert!(joined.contains("more than one path in HEAD"));
    assert!(joined.contains("A single blob"));
    assert!(result.gate.is_none());
}

#[test]
fn scan_extension_summary_sorted_by_bytes() {
    let repo = RepoBuilder::new("ext");
    repo.write("Makefile", "all:\n");
    repo.write("a.txt", vec![b'x'; 500]);
    repo.write("b.bin", vec![b'b'; 3000]);
    repo.write("c.tar.gz", vec![b'g'; 2000]);
    repo.write("D.PNG", vec![b'p'; 1000]);
    repo.commit("files");

    let result = scan(&repo, 0, 10, None);
    let exts: Vec<&str> = result.extensions.iter().map(|s| s.ext.as_str()).collect();
    assert_eq!(exts[0], ".bin");
    assert_eq!(exts[1], ".gz");
    assert_eq!(exts[2], ".png");
    assert!(exts.contains(&""));
    assert!(!exts.contains(&".PNG"));
    for stat in &result.extensions {
        let entry = result
            .largest_blobs
            .iter()
            .find(|e| e.ext == stat.ext)
            .unwrap();
        assert_eq!(stat.bytes, entry.size);
    }
}

#[test]
fn min_size_and_top_truncation() {
    let repo = RepoBuilder::new("sizes");
    repo.write("tiny.txt", vec![b't'; 100]);
    repo.write("medium.bin", vec![b'm'; 2000]);
    repo.write("large.npy", vec![b'l'; 2_000_000]);
    repo.write("huge.bin", vec![b'h'; 3_000_000]);
    repo.commit("sizes");

    let everything = scan(&repo, 1, 0, None);
    assert_eq!(everything.matching_blob_count, 4);
    assert_eq!(everything.largest_blobs.len(), 4);
    let sizes: Vec<i64> = everything.largest_blobs.iter().map(|e| e.size).collect();
    assert_eq!(sizes, vec![3_000_000, 2_000_000, 2000, 100]);

    let default_cut = scan(&repo, 1024 * 1024, 10, None);
    assert_eq!(default_cut.matching_blob_count, 2);
    let paths: Vec<&str> = default_cut
        .largest_blobs
        .iter()
        .map(|e| e.path.as_str())
        .collect();
    assert_eq!(paths, vec!["huge.bin", "large.npy"]);

    let top_one = scan(&repo, 1, 1, None);
    assert_eq!(top_one.matching_blob_count, 4);
    assert_eq!(top_one.largest_blobs.len(), 1);
    assert_eq!(top_one.largest_blobs[0].path, "huge.bin");

    let above = scan(&repo, 10_000_000, 10, None);
    assert_eq!(above.matching_blob_count, 0);
    assert!(above.largest_blobs.is_empty());
    assert_eq!(above.largest_blob.as_ref().unwrap().path, "huge.bin");
    assert!(above.insights.iter().any(|i| i.contains("No blob reaches")));
}

#[test]
fn small_repo_insight_and_largest_blob_below_threshold() {
    let repo = RepoBuilder::new("small");
    repo.write("a.txt", vec![b'a'; 2048]);
    repo.commit("small");

    let result = scan(&repo, 1024 * 1024, 10, None);
    assert_eq!(result.matching_blob_count, 0);
    assert!(result.largest_blobs.is_empty());
    assert_eq!(result.largest_blob.as_ref().unwrap().size, 2048);
    assert!(result
        .insights
        .iter()
        .any(|i| i.contains("No blob reaches the 1.0 MiB threshold")));
}

#[test]
fn empty_repository() {
    let repo = RepoBuilder::new("empty");
    let result = scan(&repo, 1024 * 1024, 10, None);
    assert!(result.head.is_none());
    assert_eq!(result.branch.as_deref(), Some("main"));
    assert_eq!(result.blob_count, 0);
    assert_eq!(result.blob_bytes, 0);
    assert!(result.largest_blob.is_none());
    assert!(result.largest_blobs.is_empty());
    assert!(result.extensions.is_empty());
    assert_eq!(
        result.insights,
        vec!["No blobs found — this repository has no commits yet.".to_string()]
    );
    assert!(result.gate.is_none());

    let gated = scan(&repo, 1024 * 1024, 10, Some(1024));
    let gate = gated.gate.unwrap();
    assert!(gate.passed);
    assert_eq!(gate.largest_size, 0);
}

#[test]
fn detached_head_has_no_branch() {
    let repo = RepoBuilder::new("detached");
    repo.write("root.txt", "r");
    let sha = repo.commit("root");
    repo.git(&["checkout", "-q", "--detach", &sha]);

    let result = scan(&repo, 1024 * 1024, 10, None);
    assert_eq!(result.head.as_deref(), Some(sha.as_str()));
    assert!(result.branch.is_none());
    assert_eq!(result.live_blob_count, 1);
}

#[test]
fn other_branch_blobs_are_scanned_as_history_only() {
    let repo = RepoBuilder::new("branch");
    repo.write("main.txt", "main");
    repo.commit("main");
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.write("feature.bin", vec![b'f'; 3_000_000]);
    repo.commit("feature big file");
    repo.git(&["checkout", "-q", "main"]);

    let result = scan(&repo, 1024 * 1024, 10, None);
    assert_eq!(result.blob_count, 2);
    assert_eq!(result.live_blob_count, 1);
    assert_eq!(result.history_only_blob_count, 1);
    assert_eq!(result.history_only_blob_bytes, 3_000_000);
    let largest = result.largest_blob.unwrap();
    assert_eq!(largest.path, "feature.bin");
    assert!(!largest.live);
}

#[test]
fn fail_over_gate_boundaries() {
    let repo = RepoBuilder::new("gate");
    repo.write("exact.bin", vec![b'x'; 1024 * 1024]);
    repo.commit("exact 1 MiB");

    let at_limit = scan(&repo, 1024 * 1024, 10, Some(1024 * 1024));
    let gate = at_limit.gate.unwrap();
    assert!(gate.passed);
    assert_eq!(gate.largest_size, 1024 * 1024);
    assert_eq!(gate.fail_over_human(), "1.0 MiB");

    let below = scan(&repo, 1024 * 1024, 10, Some(1024 * 1024 - 1));
    let gate = below.gate.unwrap();
    assert!(!gate.passed);
    assert_eq!(gate.largest_path, "exact.bin");
}

#[test]
fn bare_repository_is_supported() {
    let repo = RepoBuilder::new("bare-src");
    repo.write("data.bin", vec![b'd'; 2_000_000]);
    let head = repo.commit("data");
    let bare = common::temp_dir("bare-parent").join("clone.git");
    let out = Command::new("git")
        .arg("clone")
        .arg("-q")
        .arg("--bare")
        .arg(&repo.path)
        .arg(&bare)
        .output()
        .unwrap();
    assert!(out.status.success());

    let result = scan_repo(bare.to_str().unwrap(), 1024 * 1024, 10, None).unwrap();
    assert_eq!(result.head.as_deref(), Some(head.as_str()));
    assert_eq!(result.blob_count, 1);
    assert_eq!(result.live_blob_count, 1);
    assert_eq!(result.largest_blob.unwrap().path, "data.bin");
    let _ = std::fs::remove_dir_all(bare.parent().unwrap());
}

#[test]
fn errors_for_bad_paths() {
    let base = common::temp_dir("badpaths");
    let plain = base.join("not-a-repo");
    std::fs::create_dir_all(&plain).unwrap();
    let a_file = base.join("file.txt");
    std::fs::write(&a_file, "x").unwrap();

    let missing = scan_repo(base.join("missing").to_str().unwrap(), 1024, 10, None).unwrap_err();
    assert!(missing.to_string().contains("does not exist"));
    assert!(matches!(missing, ScanError::Git(GitError(_))));

    let not_dir = scan_repo(a_file.to_str().unwrap(), 1024, 10, None).unwrap_err();
    assert!(not_dir.to_string().contains("not a directory"));

    let not_repo = scan_repo(plain.to_str().unwrap(), 1024, 10, None).unwrap_err();
    assert!(not_repo.to_string().contains("not a git repository"));
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn negative_options_rejected() {
    let repo = RepoBuilder::new("negative");
    repo.write("a.txt", "a");
    repo.commit("a");
    let err = scan_repo(repo.path_str(), -1, 10, None).unwrap_err();
    assert!(err.to_string().contains("min_size must not be negative"));
    // top is unsigned in Rust; the CLI parser rejects negative counts (tested in cli.rs)
}

#[test]
fn scan_is_deterministic() {
    let repo = RepoBuilder::new("deterministic");
    repo.write("a.bin", vec![b'a'; 1_100_000]);
    repo.write("b.bin", vec![b'b'; 1_100_000]);
    repo.commit("two equal-size blobs");

    let first = scan(&repo, 1024 * 1024, 10, None);
    let second = scan(&repo, 1024 * 1024, 10, None);
    assert_eq!(first, second);
    let paths: Vec<&str> = first
        .largest_blobs
        .iter()
        .map(|e| e.path.as_str())
        .collect();
    assert_eq!(paths, vec!["a.bin", "b.bin"]);
    let _ = run_git_in(&repo.path, &["status", "--porcelain"]);
}
