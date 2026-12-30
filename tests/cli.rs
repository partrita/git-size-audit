//! End-to-end CLI tests against the compiled binary (stdout, stderr, exit codes, files).

mod common;

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use common::{temp_dir, RepoBuilder};
use git_size_audit::helptext::{SCAN_HELP, SUGGEST_HELP, TOP_HELP, TOP_USAGE, VERSION_HELP};
use git_size_audit::json;
use git_size_audit::VERSION;

const BIN: &str = env!("CARGO_BIN_EXE_git-size-audit");

fn run(args: &[&str]) -> Output {
    Command::new(BIN).args(args).output().expect("run binary")
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn code(out: &Output) -> i32 {
    out.status.code().unwrap_or(-1)
}

fn repo_with_big() -> RepoBuilder {
    let repo = RepoBuilder::new("cli");
    repo.write("README.md", "hello\n");
    repo.commit("init");
    repo.write("models/weights.npy", vec![b'w'; 3 * 1024 * 1024]);
    repo.commit("weights");
    repo
}

#[test]
fn version_command() {
    let out = run(&["version"]);
    assert_eq!(code(&out), 0);
    assert_eq!(stdout(&out), format!("git-size-audit {}\n", VERSION));
}

#[test]
fn dash_dash_version_flag() {
    let out = run(&["--version"]);
    assert_eq!(code(&out), 0);
    assert_eq!(stdout(&out), format!("git-size-audit {}\n", VERSION));
}

#[test]
fn help_texts_match_argparse() {
    let out = run(&["--help"]);
    assert_eq!(code(&out), 0);
    assert_eq!(stdout(&out), TOP_HELP);

    let out = run(&["-h"]);
    assert_eq!(stdout(&out), TOP_HELP);

    let out = run(&["scan", "--help"]);
    assert_eq!(code(&out), 0);
    assert_eq!(stdout(&out), SCAN_HELP);

    let out = run(&["suggest", "--help"]);
    assert_eq!(code(&out), 0);
    assert_eq!(stdout(&out), SUGGEST_HELP);

    let out = run(&["version", "--help"]);
    assert_eq!(code(&out), 0);
    assert_eq!(stdout(&out), VERSION_HELP);

    let out = run(&["-h", "extra"]);
    assert_eq!(code(&out), 0);
    assert_eq!(stdout(&out), TOP_HELP);

    let out = run(&["--version", "extra"]);
    assert_eq!(code(&out), 0);
    assert_eq!(stdout(&out), format!("git-size-audit {}\n", VERSION));
}

#[test]
fn scan_text_stdout() {
    let repo = repo_with_big();
    let out = run(&["scan", repo.path_str()]);
    assert_eq!(code(&out), 0);
    let text = stdout(&out);
    assert!(text.contains("repository size audit"));
    assert!(text.contains("models/weights.npy"));
    assert!(text.contains("3.0 MiB"));
}

#[test]
fn scan_defaults_to_current_directory() {
    let repo = repo_with_big();
    let out = Command::new(BIN)
        .arg("scan")
        .current_dir(&repo.path)
        .output()
        .unwrap();
    assert_eq!(code(&out), 0);
    let text = stdout(&out);
    assert!(text.contains("Repository      : ."));
    assert!(text.contains("models/weights.npy"));
}

#[test]
fn scan_json_stdout() {
    let repo = repo_with_big();
    let out = run(&["scan", repo.path_str(), "--format", "json", "--top", "0"]);
    assert_eq!(code(&out), 0);
    let payload = json::parse(&stdout(&out)).unwrap();
    assert_eq!(
        payload.get("tool"),
        Some(&json::JsonValue::Str("git-size-audit".to_string()))
    );
    let largest = payload.get("largest_blobs").unwrap().as_array().unwrap();
    assert_eq!(
        largest[0].get("path"),
        Some(&json::JsonValue::Str("models/weights.npy".to_string()))
    );
    assert_eq!(payload.get("top"), Some(&json::JsonValue::Int(0)));
}

#[test]
fn scan_markdown_stdout() {
    let repo = repo_with_big();
    let out = run(&["scan", repo.path_str(), "--format", "markdown"]);
    assert_eq!(code(&out), 0);
    assert!(stdout(&out).starts_with("# git-size-audit report"));
}

#[test]
fn scan_output_file() {
    let repo = repo_with_big();
    let dir = temp_dir("cli-out");
    let out_file = dir.join("report.json");
    let out = run(&[
        "scan",
        repo.path_str(),
        "--format",
        "json",
        "--output",
        out_file.to_str().unwrap(),
    ]);
    assert_eq!(code(&out), 0);
    assert_eq!(stdout(&out), "");
    assert!(stderr(&out).contains(&format!("wrote {}", out_file.display())));
    let payload = json::parse(&fs::read_to_string(&out_file).unwrap()).unwrap();
    assert_eq!(
        payload.get("summary").unwrap().get("blobs"),
        Some(&json::JsonValue::Int(2))
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn scan_fail_over_exits_1() {
    let repo = repo_with_big();
    let out = run(&["scan", repo.path_str(), "--fail-over", "1M"]);
    assert_eq!(code(&out), 1);
    assert!(stdout(&out).contains("Fail-over gate  : FAIL"));
    assert!(stderr(&out).contains(
        "git-size-audit: fail-over exceeded: largest blob 3.0 MiB > 1.0 MiB (models/weights.npy)"
    ));
}

#[test]
fn scan_fail_over_passes() {
    let repo = repo_with_big();
    let out = run(&["scan", repo.path_str(), "--fail-over", "4M"]);
    assert_eq!(code(&out), 0);
    assert!(stdout(&out).contains("Fail-over gate  : PASS"));
    assert_eq!(stderr(&out), "");
}

#[test]
fn scan_fail_over_with_output_still_exits_1() {
    let repo = repo_with_big();
    let dir = temp_dir("cli-gate");
    let out_file = dir.join("report.md");
    let out = run(&[
        "scan",
        repo.path_str(),
        "--fail-over",
        "1M",
        "--format",
        "markdown",
        "--output",
        out_file.to_str().unwrap(),
    ]);
    assert_eq!(code(&out), 1);
    assert!(fs::read_to_string(&out_file).unwrap().contains("FAIL"));
    assert!(stderr(&out).contains("fail-over exceeded"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn scan_errors_exit_2() {
    let repo = repo_with_big();
    let base = temp_dir("cli-errors");
    let missing = base.join("missing-repo");
    let out = run(&["scan", missing.to_str().unwrap()]);
    assert_eq!(code(&out), 2);
    assert!(stderr(&out).contains("does not exist"));

    let plain = base.join("plain");
    fs::create_dir_all(&plain).unwrap();
    let out = run(&["scan", plain.to_str().unwrap()]);
    assert_eq!(code(&out), 2);
    assert!(stderr(&out).contains("not a git repository"));

    // unwritable output (a directory)
    let out = run(&["scan", repo.path_str(), "--output", repo.path_str()]);
    assert_eq!(code(&out), 2);
    assert!(stderr(&out).contains("cannot write"));
    assert!(stderr(&out).contains("Is a directory"));
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn bad_options_exit_2_via_argparse_messages() {
    let cases: &[(&[&str], &str)] = &[
        (
            &["scan", ".", "--format", "yaml"],
            "git-size-audit scan: error: argument --format: invalid choice: 'yaml' (choose from text, json, markdown)",
        ),
        (
            &["scan", ".", "--min-size", "bogus"],
            "git-size-audit scan: error: argument --min-size: invalid size: 'bogus' (examples: 1024, 512K, 1.5M, 2GiB)",
        ),
        (
            &["scan", ".", "--fail-over", "10XB"],
            "git-size-audit scan: error: argument --fail-over: unknown size unit 'XB' (use B, K/KiB, M/MiB, G/GiB, T/TiB)",
        ),
        (
            &["scan", ".", "--top", "-1"],
            "git-size-audit scan: error: argument --top: --top must be 0 (all) or a positive number",
        ),
        (
            &["scan", ".", "--top", "abc"],
            "git-size-audit scan: error: argument --top: invalid count: 'abc'",
        ),
        (
            &["suggest", ".", "--min-size", "nope"],
            "git-size-audit suggest: error: argument --min-size: invalid size: 'nope' (examples: 1024, 512K, 1.5M, 2GiB)",
        ),
        (
            &["scan", "--min-size"],
            "git-size-audit scan: error: argument --min-size: expected one argument",
        ),
        (
            &["nope"],
            "git-size-audit: error: argument command: invalid choice: 'nope' (choose from scan, suggest, version)",
        ),
        (
            &["scan", ".", "--bogus"],
            "git-size-audit: error: unrecognized arguments: --bogus",
        ),
        (&["scan", "a", "b"], "git-size-audit: error: unrecognized arguments: b"),
    ];
    for (args, expected_err) in cases {
        let out = run(args);
        assert_eq!(code(&out), 2, "args {:?}", args);
        assert!(
            stderr(&out).contains(expected_err),
            "args {:?}: stderr was {:?}",
            args,
            stderr(&out)
        );
    }
    let out = run(&[]);
    assert_eq!(code(&out), 2);
    assert_eq!(
        stderr(&out),
        format!(
            "{}\ngit-size-audit: error: the following arguments are required: command\n",
            TOP_USAGE
        )
    );
}

#[test]
fn options_accept_equals_and_interspersed_order() {
    let repo = repo_with_big();
    let out = run(&[
        "scan",
        "--format=json",
        "--min-size=1M",
        repo.path_str(),
        "--top=1",
    ]);
    assert_eq!(code(&out), 0);
    let payload = json::parse(&stdout(&out)).unwrap();
    assert_eq!(payload.get("top"), Some(&json::JsonValue::Int(1)));
    assert_eq!(
        payload.get("min_size"),
        Some(&json::JsonValue::Int(1024 * 1024))
    );
}

#[test]
fn suggest_stdout_and_output() {
    let repo = repo_with_big();
    let out = run(&["suggest", repo.path_str()]);
    assert_eq!(code(&out), 0);
    let text = stdout(&out);
    assert!(text.contains("git filter-repo --strip-blobs-bigger-than 1M"));

    let dir = temp_dir("cli-suggest");
    let out_file: PathBuf = dir.join("suggest.txt");
    let out = run(&[
        "suggest",
        repo.path_str(),
        "--output",
        out_file.to_str().unwrap(),
    ]);
    assert_eq!(code(&out), 0);
    assert_eq!(stdout(&out), "");
    assert_eq!(fs::read_to_string(&out_file).unwrap(), text);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn suggest_errors_exit_2() {
    let base = temp_dir("cli-suggest-err");
    let missing = base.join("nope");
    let out = run(&["suggest", missing.to_str().unwrap()]);
    assert_eq!(code(&out), 2);
    assert!(stderr(&out).contains("does not exist"));
    let _ = fs::remove_dir_all(&base);
}
