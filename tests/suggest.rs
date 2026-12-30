//! Suggestion-draft tests: commands are printed for review and never executed.

mod common;

use common::RepoBuilder;
use git_size_audit::scanner::scan_repo;
use git_size_audit::suggest::{render_suggestions, shlex_quote, suggest_cleanup};
use git_size_audit::VERSION;

fn sample() -> RepoBuilder {
    let repo = RepoBuilder::new("suggest");
    repo.write("README.md", "hello\n");
    repo.commit("init");
    repo.write("data/deleted.bin", vec![b'a'; 2_000_000]);
    repo.commit("add big");
    repo.rm("data/deleted.bin");
    repo.commit("remove big");
    repo.write("models/weights.npy", vec![b'w'; 3_000_000]);
    repo.commit("weights");
    repo
}

#[test]
fn suggest_drafts_filter_repo_commands_without_running_anything() {
    let repo = sample();
    let before = repo.git(&["rev-parse", "HEAD"]).trim().to_string();
    let text = suggest_cleanup(repo.path_str(), 1024 * 1024).unwrap();

    assert!(text.starts_with(&format!(
        "git-size-audit {} — cleanup suggestions for ",
        VERSION
    )));
    assert!(text.contains("READ-ONLY"));
    assert!(text.contains("git clone --mirror <repo-url> repo-backup.git"));
    assert!(text.contains("pipx install git-filter-repo"));
    assert!(text.contains("git filter-repo --strip-blobs-bigger-than 1M"));
    assert!(text.contains("git filter-repo --strip-blobs-with-ids strip-ids.txt"));
    assert!(text.contains("git filter-repo --invert-paths --path data/deleted.bin"));
    assert!(text.contains("git filter-repo --invert-paths --path models/weights.npy"));
    assert!(text.contains("git rm --cached models/weights.npy"));
    assert!(text.contains("git commit -m 'Stop tracking large file models/weights.npy'"));
    assert!(
        text.contains("git reflog expire --expire=now --all && git gc --prune=now --aggressive")
    );
    assert!(text.contains("git-size-audit scan . --fail-over 1M"));
    assert!(text.contains("git push --force --all"));
    assert!(text.contains("git push --force --tags"));
    assert!(text.contains("java -jar bfg.jar --strip-blobs-bigger-than 1M"));
    assert!(text.contains("Every collaborator must re-clone"));

    // full blob ids of every matching blob are listed for the exact cut
    let result = scan_repo(repo.path_str(), 1024 * 1024, 0, None).unwrap();
    for entry in &result.largest_blobs {
        assert!(text.contains(&entry.sha));
    }

    // the live file is handled in step 4, the deleted one is not
    let step4 = text
        .split("4. Large files still tracked in HEAD")
        .nth(1)
        .unwrap()
        .split("5. Prune locally")
        .next()
        .unwrap();
    assert!(step4.contains("models/weights.npy"));
    assert!(!step4.contains("data/deleted.bin"));

    // the repository was not modified
    assert_eq!(repo.git(&["rev-parse", "HEAD"]).trim(), before);
    assert_eq!(repo.git(&["status", "--porcelain"]), "");
    assert!(repo.path.join("models/weights.npy").exists());
}

#[test]
fn suggest_quotes_paths_with_spaces() {
    let repo = sample();
    repo.write("my dir/big file.bin", vec![b'b'; 2_000_000]);
    repo.commit("spaced path");
    let text = suggest_cleanup(repo.path_str(), 1024 * 1024).unwrap();
    assert!(text.contains("git filter-repo --invert-paths --path 'my dir/big file.bin'"));
    assert!(text.contains("git rm --cached 'my dir/big file.bin'"));
    assert!(text.contains("echo 'my dir/big file.bin' >> .gitignore"));
}

#[test]
fn shlex_quote_cases() {
    assert_eq!(shlex_quote("models/weights.npy"), "models/weights.npy");
    assert_eq!(shlex_quote(""), "''");
    assert_eq!(shlex_quote("my dir/a.b"), "'my dir/a.b'");
    assert_eq!(shlex_quote("it's"), "'it'\"'\"'s'");
}

#[test]
fn suggest_with_no_live_blobs_notes_that() {
    let repo = RepoBuilder::new("suggest-deleted");
    repo.write("big.bin", vec![b'b'; 2_000_000]);
    repo.commit("add");
    repo.rm("big.bin");
    repo.commit("remove");
    let text = suggest_cleanup(repo.path_str(), 1024 * 1024).unwrap();
    let step4 = text
        .split("4. Large files still tracked in HEAD")
        .nth(1)
        .unwrap()
        .split("5. Prune locally")
        .next()
        .unwrap();
    assert!(step4.contains("none — every big blob is already deleted from HEAD"));
    assert!(!text.contains("git rm --cached"));
}

#[test]
fn suggest_with_nothing_above_threshold() {
    let repo = RepoBuilder::new("suggest-none");
    repo.write("small.txt", "hello");
    repo.commit("small");
    let text = suggest_cleanup(repo.path_str(), 1024 * 1024).unwrap();
    assert!(text.contains("Nothing to suggest"));
    assert!(text.contains("no blob reachable from any ref is >= 1.0 MiB"));
    assert!(text.contains("small.txt"));
    assert!(!text.contains("git filter-repo"));
    assert!(text.contains("shallow clones"));
}

#[test]
fn suggest_on_empty_repository() {
    let repo = RepoBuilder::new("suggest-empty");
    let text = suggest_cleanup(repo.path_str(), 1024 * 1024).unwrap();
    assert!(text.contains("no blobs yet"));
    assert!(!text.contains("git filter-repo"));
}

#[test]
fn suggest_custom_min_size() {
    let repo = RepoBuilder::new("suggest-custom");
    repo.write("a.bin", vec![b'a'; 1_200_000]);
    repo.write("b.bin", vec![b'b'; 2_000_000]);
    repo.commit("two");
    let text = suggest_cleanup(repo.path_str(), 1_500_000).unwrap();
    assert!(text.contains("blobs >= 1.4 MiB (1 matching)"));
    assert!(text.contains("git filter-repo --strip-blobs-bigger-than 1500000"));
    assert!(text.contains("b.bin"));
    assert!(!text.contains("a.bin"));
}

#[test]
fn suggest_duplicate_blob_mentions_extra_paths() {
    let repo = RepoBuilder::new("suggest-dup");
    repo.write("assets/logo.png", vec![b'L'; 1_200_000]);
    repo.write("assets/logo-copy.png", vec![b'L'; 1_200_000]);
    repo.commit("logo twice");
    let text = suggest_cleanup(repo.path_str(), 1024 * 1024).unwrap();
    assert!(text.contains("Duplicate in HEAD: 1 blob(s), 1.1 MiB wasted on extra paths"));
    assert!(text.contains("referenced by 2 paths in HEAD"));
}

#[test]
fn suggest_negative_min_size() {
    let repo = RepoBuilder::new("suggest-neg");
    let err = suggest_cleanup(repo.path_str(), -1).unwrap_err();
    assert!(err.to_string().contains("min_size must not be negative"));
}

#[test]
fn render_suggestions_accepts_scan_result() {
    let repo = sample();
    let result = scan_repo(repo.path_str(), 1024 * 1024, 0, None).unwrap();
    let text = render_suggestions(&result);
    assert_eq!(text, suggest_cleanup(repo.path_str(), 1024 * 1024).unwrap());
}
