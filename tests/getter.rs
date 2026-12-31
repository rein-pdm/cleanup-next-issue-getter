//! End-to-end tests: run the `cleanup-next-issue-getter` binary with a stub `gh`
//! that prints the JSON in $STUB_JSON, in a temp folder that holds the state file.
#![cfg(unix)]

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const I: &str = "https://github.com/o/r/issues";

/// A stub gh: prints $STUB_JSON, and fails when $STUB_FAIL is set.
const GH_STUB: &str = r#"#!/bin/sh
[ -z "${STUB_FAIL:-}" ] || exit 1
cat "$STUB_JSON"
"#;

/// One temp folder per test. It is removed when the test ends.
struct Sandbox {
    dir: PathBuf,
}

impl Sandbox {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let n = COUNT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("cleanup-next-issue-getter-test-{}-{n}", std::process::id()));
        fs::create_dir_all(dir.join("bin")).unwrap();
        fs::create_dir_all(dir.join("state")).unwrap();
        let gh = dir.join("bin/gh");
        fs::write(&gh, GH_STUB).unwrap();
        fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
        Sandbox { dir }
    }

    /// The getter with the stub gh and this folder's state.
    fn command(&self, args: &[&str]) -> Command {
        let path = format!("{}:{}", self.dir.join("bin").display(), std::env::var("PATH").unwrap_or_default());
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_cleanup-next-issue-getter"));
        cmd.args(args)
            .env("PATH", path)
            .env("STUB_JSON", self.dir.join("issues.json"))
            .env("REIN_PROJECT_CLEANUP_STATE", self.dir.join("state"));
        cmd
    }

    /// Write today's state file, then run the getter with the stub issue list.
    fn run(&self, state: &str, issues: &str, args: &[&str], fail: bool) -> Output {
        // A fresh run marker pins the state day, so the test does not depend on the clock.
        fs::write(self.dir.join("state/run"), "2000-01-01\n").unwrap();
        fs::write(self.dir.join("state/2000-01-01.json"), state).unwrap();
        let json = self.dir.join("issues.json");
        fs::write(&json, issues).unwrap();
        let mut cmd = self.command(args);
        if fail {
            cmd.env("STUB_FAIL", "1");
        }
        cmd.output().unwrap()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn stdout(out: &Output) -> serde_json::Value {
    serde_json::from_slice(&out.stdout).expect("stdout is JSON")
}

fn issue(url: &str, labels: &[&str], body: &str) -> serde_json::Value {
    let labels: Vec<_> = labels.iter().map(|n| serde_json::json!({"name": n})).collect();
    serde_json::json!({"url": url, "labels": labels, "body": body})
}

#[test]
fn new_issue_comes_before_stuck() {
    let s = Sandbox::new();
    let issues = serde_json::json!([issue(&format!("{I}/1"), &[], ""), issue(&format!("{I}/2"), &[], "")]).to_string();
    let out = s.run(&format!(r#"{{"{I}/1":"started"}}"#), &issues, &["o"], false);
    assert!(out.status.success());
    assert_eq!(stdout(&out), serde_json::json!({"issue": format!("{I}/2"), "retry": false, "none": false}));
}

#[test]
fn stuck_issue_is_picked_as_retry() {
    let s = Sandbox::new();
    let issues = serde_json::json!([issue(&format!("{I}/1"), &[], "")]).to_string();
    let out = s.run(&format!(r#"{{"{I}/1":"started"}}"#), &issues, &["o"], false);
    assert_eq!(stdout(&out), serde_json::json!({"issue": format!("{I}/1"), "retry": true, "none": false}));
}

#[test]
fn retry_outcome_gives_none() {
    let s = Sandbox::new();
    let issues = serde_json::json!([issue(&format!("{I}/1"), &[], "")]).to_string();
    let out = s.run(&format!(r#"{{"{I}/1":"retry"}}"#), &issues, &["o"], false);
    assert_eq!(stdout(&out), serde_json::json!({"issue": "-", "retry": false, "none": true}));
}

#[test]
fn wip_and_design_issues_are_skipped() {
    let s = Sandbox::new();
    let issues = serde_json::json!([
        issue(&format!("{I}/1"), &["wip"], ""),
        issue(&format!("{I}/2"), &["design"], ""),
        issue(&format!("{I}/3"), &[], "🚧 Work in progress: a design under discussion."),
        issue(&format!("{I}/4"), &["bug"], "Fix it."),
    ])
    .to_string();
    let out = s.run("{}", &issues, &["o"], false);
    assert_eq!(stdout(&out), serde_json::json!({"issue": format!("{I}/4"), "retry": false, "none": false}));
}

#[test]
fn only_designs_gives_none() {
    let s = Sandbox::new();
    let issues = serde_json::json!([issue(&format!("{I}/1"), &["design", "wip"], "")]).to_string();
    let out = s.run("{}", &issues, &["o"], false);
    assert_eq!(stdout(&out), serde_json::json!({"issue": "-", "retry": false, "none": true}));
}

#[test]
fn pull_request_urls_are_not_picked() {
    let s = Sandbox::new();
    let issues = serde_json::json!([issue("https://github.com/o/r/pull/5", &[], "")]).to_string();
    let out = s.run("{}", &issues, &["o/r"], false);
    assert_eq!(stdout(&out), serde_json::json!({"issue": "-", "retry": false, "none": true}));
}

#[test]
fn no_arguments_exit_2() {
    let s = Sandbox::new();
    let out = s.run("{}", "[]", &[], false);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).starts_with("cleanup-next-issue-getter: no target given"));
    assert!(String::from_utf8_lossy(&out.stderr).contains("(E_USAGE)"));
}

#[test]
fn bad_target_exits_1_with_no_stdout() {
    let s = Sandbox::new();
    let out = s.run("{}", "[]", &["version=v0.5.0"], false);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("(E_BAD_TARGET)"));
}

#[test]
fn gh_bad_json_exits_1_with_code_on_stderr() {
    let s = Sandbox::new();
    let out = s.run("{}", "not json", &["o"], false);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("(E_GH_PARSE)"));
}

#[test]
fn gh_failure_exits_1_with_no_stdout() {
    let s = Sandbox::new();
    let out = s.run("{}", "[]", &["o"], true);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("cleanup-next-issue-getter: gh failed for o, see the gh message above (E_GH)"));
}

#[test]
fn future_run_mtime_is_ignored_not_an_error() {
    let s = Sandbox::new();
    let run = s.dir.join("state/run");
    fs::write(&run, "2000-01-01\n").unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(86_400);
    fs::File::options().write(true).open(&run).unwrap().set_modified(later).unwrap();
    fs::write(s.dir.join("issues.json"), "[]").unwrap();
    let out = s.command(&["o"]).output().unwrap();
    assert!(out.status.success());
    assert_eq!(stdout(&out), serde_json::json!({"issue": "-", "retry": false, "none": true}));
}

#[test]
fn unreadable_run_file_means_no_active_run() {
    let s = Sandbox::new();
    fs::create_dir(s.dir.join("state/run")).unwrap();
    fs::write(s.dir.join("issues.json"), "[]").unwrap();
    let out = s.command(&["o"]).output().unwrap();
    assert!(out.status.success());
    assert_eq!(stdout(&out), serde_json::json!({"issue": "-", "retry": false, "none": true}));
}

#[test]
fn missing_home_exits_1_with_code_on_stderr() {
    let s = Sandbox::new();
    let out = s.command(&["o"]).env_remove("REIN_PROJECT_CLEANUP_STATE").env_remove("HOME").output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("(E_NO_HOME)"));
}

#[test]
fn non_object_state_exits_1_with_code_on_stderr() {
    let s = Sandbox::new();
    let out = s.run("[]", "[]", &["o"], false);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("(E_STATE_NOT_OBJECT)"));
}
