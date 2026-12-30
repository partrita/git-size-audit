//! Bundled demo checks: committed examples/ outputs must reproduce byte-for-byte with the
//! Rust binary, must not leak machine paths, and must match the documented figures.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use git_size_audit::json::{self, JsonValue};

const BIN: &str = env!("CARGO_BIN_EXE_git-size-audit");
const OUTPUTS: [&str; 4] = ["report.txt", "report.md", "report.json", "suggest.txt"];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn examples() -> PathBuf {
    root().join("examples")
}

#[test]
fn run_demo_reproduces_committed_examples() {
    let out_dir = std::env::temp_dir().join(format!("gsa_demo_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();
    let output = Command::new("bash")
        .arg(examples().join("run_demo.sh"))
        .env("GIT_SIZE_AUDIT_DEMO_OUT", &out_dir)
        .env("GIT_SIZE_AUDIT_BIN", BIN)
        .output()
        .expect("bash available");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "demo failed: {stdout}\n{stderr}");
    assert!(stdout.contains("examples regenerated"));
    for name in OUTPUTS {
        let fresh = fs::read_to_string(out_dir.join(name)).unwrap();
        let committed = fs::read_to_string(examples().join(name)).unwrap();
        assert_eq!(
            fresh, committed,
            "{name} is stale — rerun examples/run_demo.sh"
        );
    }
    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn committed_report_json() {
    let text = fs::read_to_string(examples().join("report.json")).unwrap();
    let payload = json::parse(&text).unwrap();
    assert_eq!(
        payload.get("tool"),
        Some(&JsonValue::Str("git-size-audit".to_string()))
    );
    assert_eq!(
        payload.get("version"),
        Some(&JsonValue::Str("0.2.0".to_string()))
    );
    assert_eq!(payload.get("repo"), Some(&JsonValue::Str(".".to_string())));
    assert_eq!(
        payload.get("branch"),
        Some(&JsonValue::Str("main".to_string()))
    );
    assert_eq!(payload.get("min_size"), Some(&JsonValue::Int(1024 * 1024)));
    assert_eq!(payload.get("top"), Some(&JsonValue::Int(3)));
    assert_eq!(payload.get("gate"), Some(&JsonValue::Null));

    let summary = payload.get("summary").unwrap();
    assert_eq!(summary.get("blobs"), Some(&JsonValue::Int(9)));
    assert_eq!(summary.get("matching_blobs"), Some(&JsonValue::Int(4)));
    assert_eq!(summary.get("live_blobs"), Some(&JsonValue::Int(6)));
    assert_eq!(summary.get("history_only_blobs"), Some(&JsonValue::Int(3)));
    assert_eq!(
        summary.get("history_only_bytes"),
        Some(&JsonValue::Int(5_452_608))
    );
    assert_eq!(summary.get("duplicate_blobs"), Some(&JsonValue::Int(1)));
    assert_eq!(
        summary.get("duplicate_wasted_bytes"),
        Some(&JsonValue::Int(1_572_864))
    );

    let top = payload.get("largest_blobs").unwrap().as_array().unwrap();
    let paths: Vec<&str> = top
        .iter()
        .map(|b| b.get("path").unwrap().as_str().unwrap())
        .collect();
    assert_eq!(
        paths,
        vec![
            "models/weights.npy",
            "data/training_dump.bin",
            "docs/report.pdf"
        ]
    );
    assert_eq!(
        top[0].get("status"),
        Some(&JsonValue::Str("live".to_string()))
    );
    assert_eq!(top[0].get("size"), Some(&JsonValue::Int(6_291_456)));
    assert_eq!(
        top[1].get("status"),
        Some(&JsonValue::Str("deleted".to_string()))
    );
    assert_eq!(top[1].get("size"), Some(&JsonValue::Int(3_145_728)));
    assert_eq!(
        top[2].get("status"),
        Some(&JsonValue::Str("deleted".to_string()))
    );
    assert_eq!(top[2].get("size"), Some(&JsonValue::Int(2_306_864)));

    let extensions = payload.get("extensions").unwrap().as_array().unwrap();
    assert_eq!(
        extensions[0].get("ext"),
        Some(&JsonValue::Str(".npy".to_string()))
    );
    assert_eq!(extensions[0].get("bytes"), Some(&JsonValue::Int(6_291_456)));
    let insights = payload.get("insights").unwrap().as_array().unwrap();
    let joined: Vec<&str> = insights.iter().map(|v| v.as_str().unwrap()).collect();
    assert!(joined
        .iter()
        .any(|i| i.contains("reachable from history but not from HEAD")));
    assert!(joined
        .iter()
        .any(|i| i.contains("more than one path in HEAD")));
}

#[test]
fn committed_reports_do_not_leak_temp_paths() {
    for name in OUTPUTS {
        let text = fs::read_to_string(examples().join(name)).unwrap();
        assert!(!text.contains("/tmp"), "{name} leaks a temp path");
        assert!(
            !text.contains("demo-repo"),
            "{name} leaks the temp repo name"
        );
        assert!(
            !text.contains("/workspace"),
            "{name} leaks the workspace path"
        );
    }
}

#[test]
fn committed_text_and_markdown_reports() {
    let text = fs::read_to_string(examples().join("report.txt")).unwrap();
    assert!(text.contains("showing top 3 of 4 matching blobs"));
    assert!(text.contains("6.0 MiB") && text.contains("models/weights.npy"));
    assert!(text.contains("history only  : 3 blobs, 5.2 MiB"));
    assert!(text.contains("Duplicate blobs : 1 blob(s), 1.5 MiB wasted on extra paths in HEAD"));
    assert!(text.contains("Bytes by extension (all 9 blobs)"));

    let md = fs::read_to_string(examples().join("report.md")).unwrap();
    assert!(md.starts_with("# git-size-audit report"));
    assert!(md.contains("| 6.0 MiB | live | `.npy` | 1 |"));
    assert!(md.contains("top 3 of 4 matching blobs"));
}

#[test]
fn committed_suggestions() {
    let text = fs::read_to_string(examples().join("suggest.txt")).unwrap();
    assert!(text.contains("READ-ONLY"));
    assert!(text.contains("git filter-repo --strip-blobs-bigger-than 1M"));
    assert!(text.contains("git filter-repo --strip-blobs-with-ids strip-ids.txt"));
    assert!(text.contains("git filter-repo --invert-paths --path data/training_dump.bin"));
    assert!(text.contains("git filter-repo --invert-paths --path docs/report.pdf"));
    assert!(text.contains("git rm --cached models/weights.npy"));
    assert!(text.contains("assets/logo-copy.png  (1.5 MiB, referenced by 2 paths in HEAD)"));
    assert!(text.contains("git-size-audit scan . --fail-over 1M"));
}
