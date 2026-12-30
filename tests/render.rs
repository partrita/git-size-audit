//! Renderer tests: text, Markdown and JSON reports.

mod common;

use common::RepoBuilder;
use git_size_audit::json;
use git_size_audit::render::{
    render, render_json, render_markdown, render_text, short_sha, to_dict,
};
use git_size_audit::scanner::{scan_repo, ScanResult};
use git_size_audit::VERSION;

fn sample() -> (RepoBuilder, ScanResult) {
    let repo = RepoBuilder::new("render");
    repo.write("README.md", "hello\n");
    repo.commit("init");
    repo.write("big/deleted.bin", vec![b'a'; 2_000_000]);
    repo.commit("add big");
    repo.rm("big/deleted.bin");
    repo.commit("remove big");
    repo.write("models/weights.npy", vec![b'w'; 3_000_000]);
    repo.commit("weights");
    let result = scan_repo(repo.path_str(), 1024 * 1024, 1, None).unwrap();
    (repo, result)
}

#[test]
fn text_report_contains_summary_tables_and_insights() {
    let (_repo, sample) = sample();
    let text = render_text(&sample);
    assert!(text.starts_with(&format!(
        "git-size-audit {} — repository size audit\n",
        VERSION
    )));
    assert!(text.contains(&format!("Repository      : {}\n", sample.repo)));
    assert!(text.contains(&format!(
        "HEAD            : {} (main)\n",
        short_sha(sample.head.as_deref().unwrap())
    )));
    assert!(text.contains("Scope           : all refs (git rev-list --objects --all)"));
    assert!(text.contains("Unique blob data:"));
    assert!(text.contains("history only  : 1 blobs, 1.9 MiB"));
    assert!(text.contains("Threshold       : 1.0 MiB (showing top 1 of 2 matching blobs)"));
    assert!(!text.contains("Fail-over gate"));
    assert!(text.contains("Largest blobs (>=1.0 MiB)"));
    assert!(text.contains("models/weights.npy"));
    assert!(!text.contains("big/deleted.bin")); // truncated by --top 1
    assert!(text.contains("top 1 of 2 matching blobs; use --top 0 for all"));
    assert!(text.contains("Bytes by extension (all 3 blobs)"));
    assert!(text.contains("Insights"));
    assert!(text.contains("reachable from history but not from HEAD"));
    assert!(text.ends_with('\n'));
    assert_eq!(render_text(&sample), text); // deterministic
}

#[test]
fn text_report_gate_pass_and_fail() {
    let repo = RepoBuilder::new("gate");
    repo.write("weights.npy", vec![b'w'; 3 * 1024 * 1024]);
    repo.commit("weights");

    let failing = scan_repo(repo.path_str(), 1024 * 1024, 10, Some(2_000_000)).unwrap();
    let text = render_text(&failing);
    assert!(text.contains("Fail-over gate  : FAIL (largest blob 3.0 MiB > 1.9 MiB: weights.npy)"));

    let passing = scan_repo(repo.path_str(), 1024 * 1024, 10, Some(4_000_000)).unwrap();
    assert!(
        render_text(&passing).contains("Fail-over gate  : PASS (largest blob 3.0 MiB <= 3.8 MiB)")
    );
}

#[test]
fn text_report_without_matches() {
    let repo = RepoBuilder::new("nomatch");
    repo.write("small.txt", "hello");
    repo.commit("small");
    let result = scan_repo(repo.path_str(), 1024 * 1024, 10, None).unwrap();
    let text = render_text(&result);
    assert!(text.contains("No blobs >= 1.0 MiB."));
    assert!(text.contains("all 0 matching blobs shown"));
    assert!(text.contains("No blob reaches the 1.0 MiB threshold"));
}

#[test]
fn empty_repo_text_report() {
    let repo = RepoBuilder::new("empty-text");
    let result = scan_repo(repo.path_str(), 1024 * 1024, 10, None).unwrap();
    let text = render_text(&result);
    assert!(text.contains("HEAD            : (no commits)"));
    assert!(text.contains("Objects scanned : 0 (0 blobs)"));
    assert!(text.contains("(no blobs)"));
    assert!(text.contains("No blobs found — this repository has no commits yet."));
}

#[test]
fn json_report_structure() {
    let (_repo, sample) = sample();
    let payload = json::parse(&render_json(&sample)).unwrap();
    assert_eq!(
        payload.get("tool"),
        Some(&json::JsonValue::Str("git-size-audit".to_string()))
    );
    assert_eq!(
        payload.get("version"),
        Some(&json::JsonValue::Str(VERSION.to_string()))
    );
    assert_eq!(
        payload.get("repo"),
        Some(&json::JsonValue::Str(sample.repo.clone()))
    );
    assert_eq!(
        payload.get("head"),
        Some(&json::JsonValue::Str(sample.head.clone().unwrap()))
    );
    assert_eq!(
        payload.get("branch"),
        Some(&json::JsonValue::Str("main".to_string()))
    );
    assert_eq!(
        payload.get("min_size"),
        Some(&json::JsonValue::Int(1024 * 1024))
    );
    assert_eq!(payload.get("top"), Some(&json::JsonValue::Int(1)));
    let summary = payload.get("summary").unwrap();
    assert_eq!(summary.get("blobs"), Some(&json::JsonValue::Int(3)));
    assert_eq!(summary.get("live_blobs"), Some(&json::JsonValue::Int(2)));
    assert_eq!(
        summary.get("history_only_blobs"),
        Some(&json::JsonValue::Int(1))
    );
    assert_eq!(
        summary.get("history_only_bytes"),
        Some(&json::JsonValue::Int(2_000_000))
    );
    assert_eq!(
        summary.get("duplicate_blobs"),
        Some(&json::JsonValue::Int(0))
    );
    assert_eq!(
        summary.get("matching_blobs"),
        Some(&json::JsonValue::Int(2))
    );

    let largest = payload.get("largest_blobs").unwrap().as_array().unwrap();
    assert_eq!(largest.len(), 1);
    let expected = json::parse(&format!(
        r#"{{"sha": "{}", "size": 3000000, "size_human": "2.9 MiB", "status": "live", "ext": ".npy", "paths": 1, "path": "models/weights.npy"}}"#,
        sample.largest_blobs[0].sha
    ))
    .unwrap();
    assert_eq!(largest[0], expected);
    let extensions = payload.get("extensions").unwrap().as_array().unwrap();
    assert_eq!(
        extensions[0].get("ext"),
        Some(&json::JsonValue::Str(".npy".to_string()))
    );
    let insights = payload.get("insights").unwrap().as_array().unwrap();
    assert_eq!(insights.len(), sample.insights.len());
    assert_eq!(payload.get("gate"), Some(&json::JsonValue::Null));
    assert_eq!(render_json(&sample), render_json(&sample));
}

#[test]
fn json_report_gate_block() {
    let repo = RepoBuilder::new("gate-json");
    repo.write("weights.npy", vec![b'w'; 3_000_000]);
    repo.commit("weights");
    let result = scan_repo(repo.path_str(), 1024 * 1024, 10, Some(2_000_000)).unwrap();
    let payload = json::parse(&render_json(&result)).unwrap();
    let expected = json::parse(
        r#"{"fail_over": 2000000, "fail_over_human": "1.9 MiB", "largest_blob": 3000000, "largest_blob_human": "2.9 MiB", "largest_path": "weights.npy", "passed": false}"#,
    )
    .unwrap();
    assert_eq!(payload.get("gate"), Some(&expected));
}

#[test]
fn to_dict_matches_render_json() {
    let (_repo, sample) = sample();
    let roundtrip = json::parse(&render_json(&sample)).unwrap();
    assert_eq!(to_dict(&sample), roundtrip);
}

#[test]
fn markdown_report() {
    let (_repo, sample) = sample();
    let md = render_markdown(&sample);
    assert!(md.starts_with("# git-size-audit report\n"));
    assert!(md.contains("| Fact | Value |"));
    assert!(md.contains(&format!(
        "`{} (main)`",
        short_sha(sample.head.as_deref().unwrap())
    )));
    assert!(md.contains("## Largest blobs (>=1.0 MiB)"));
    assert!(md.contains("| Size | Status | Ext | Paths | Blob | Path |"));
    assert!(md.contains("| 2.9 MiB | live | `.npy` | 1 |"));
    assert!(md.contains("`models/weights.npy`"));
    assert!(md.contains("top 1 of 2 matching blobs"));
    assert!(md.contains("## Bytes by extension"));
    assert!(md.contains("| `.npy` | 1 | 2.9 MiB |"));
    assert!(md.contains("## Insights"));
    assert!(!md.contains("Fail-over gate"));
    assert_eq!(render_markdown(&sample), md);
}

#[test]
fn markdown_gate_and_empty() {
    let repo = RepoBuilder::new("md-gate");
    repo.write("weights.npy", vec![b'w'; 3_000_000]);
    repo.commit("weights");
    let result = scan_repo(repo.path_str(), 1024 * 1024, 10, Some(2_000_000)).unwrap();
    let md = render_markdown(&result);
    assert!(md.contains(
        "| Fail-over gate | **FAIL** — largest blob 2.9 MiB > 1.9 MiB (`weights.npy`) |"
    ));

    let empty_repo = RepoBuilder::new("md-empty");
    let empty = scan_repo(empty_repo.path_str(), 1024 * 1024, 10, None).unwrap();
    let md = render_markdown(&empty);
    assert!(md.contains("| HEAD | `(no commits)` |"));
    assert!(md.contains("No blobs found — this repository has no commits yet."));
    assert!(md.contains("No blobs >= 1.0 MiB."));
    assert!(md.contains("No blobs."));
}

#[test]
fn markdown_escapes_pipe_in_paths() {
    let repo = RepoBuilder::new("md-pipe");
    repo.write("a|b.bin", vec![b'x'; 2_000_000]);
    repo.commit("pipe in path");
    let result = scan_repo(repo.path_str(), 1024 * 1024, 10, None).unwrap();
    let md = render_markdown(&result);
    assert!(md.contains(r"`a\|b.bin`"));
}

#[test]
fn render_dispatch() {
    let (_repo, sample) = sample();
    assert_eq!(render(&sample, "text").unwrap(), render_text(&sample));
    assert_eq!(render(&sample, "json").unwrap(), render_json(&sample));
    assert_eq!(
        render(&sample, "markdown").unwrap(),
        render_markdown(&sample)
    );
    assert!(render(&sample, "yaml").is_err());
}
