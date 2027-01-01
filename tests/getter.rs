//! End-to-end tests: run the `cleanup-next-issue-getter` binary with a stub `gh`
//! that prints the JSON in $STUB_JSON, in a temp folder that holds the state file.
#![cfg(unix)]

use std::{
    ffi::OsStr,
    fs,
    os::fd::OwnedFd,
    os::unix::{ffi::OsStrExt, fs::PermissionsExt, net::UnixStream},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant, SystemTime},
};

const I: &str = "https://github.com/o/r/issues";

/// A stub gh: prints $STUB_JSON, and fails when $STUB_FAIL is set. It appends a line to $STUB_CALLS when set.
const GH_STUB: &str = r#"#!/bin/sh
[ -z "${STUB_CALLS:-}" ] || echo call >> "$STUB_CALLS"
[ -z "${STUB_FAIL:-}" ] || exit 1
cat "$STUB_JSON"
"#;

/// A stub gh that answers by target, reading `<target>.json` from $STUB_DIR. It sleeps for target o1,
/// so o1 finishes last. It fails for each target listed in $STUB_FAIL, and logs each call to $STUB_CALLS.
const TARGET_STUB: &str = r#"#!/bin/sh
t=""
prev=""
for a in "$@"; do
  case "$prev" in -R|--owner) t="$a" ;; esac
  prev="$a"
done
[ -z "${STUB_CALLS:-}" ] || echo "$t" >> "$STUB_CALLS"
[ "$t" != o1 ] || sleep 1
case " ${STUB_FAIL:-} " in *" $t "*) printf 'boom %s' "$t" >&2; exit 1 ;; esac
cat "$STUB_DIR/$t.json"
"#;

/// One temp folder per test. It is removed when the test ends.
struct Sandbox {
    dir: PathBuf,
}

impl Sandbox {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let n = COUNT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "cleanup-next-issue-getter-test-{}-{n}",
            std::process::id()
        ));
        fs::create_dir_all(dir.join("bin")).unwrap();
        fs::create_dir_all(dir.join("state")).unwrap();
        // A fresh run marker pins the state day, so the test does not depend on the clock. Tests change it.
        fs::write(dir.join("state/run"), "2000-01-01\n").unwrap();
        let gh = dir.join("bin/gh");
        fs::write(&gh, GH_STUB).unwrap();
        fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
        Sandbox { dir }
    }

    /// The getter with the stub gh and this folder's state.
    fn command(&self, args: &[&str]) -> Command {
        let path = format!(
            "{}:{}",
            self.dir.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_cleanup-next-issue-getter"));
        cmd.args(args)
            .env("PATH", path)
            .env("STUB_JSON", self.dir.join("issues.json"))
            .env("REIN_PROJECT_CLEANUP_STATE", self.dir.join("state"));
        cmd
    }

    fn run_file(&self) -> PathBuf {
        self.dir.join("state/run")
    }

    /// The getter with the target stub gh. Each target's rows are in `<target>.json`.
    fn target_command(&self, args: &[&str]) -> Command {
        fs::write(self.dir.join("bin/gh"), TARGET_STUB).unwrap();
        let mut cmd = self.command(args);
        cmd.env("STUB_DIR", &self.dir);
        cmd
    }

    fn write_target(&self, target: &str, rows: Vec<serde_json::Value>) {
        let json = serde_json::Value::Array(rows).to_string();
        fs::write(self.dir.join(format!("{target}.json")), json).unwrap();
    }

    /// Write the state file for 2000-01-01, then run the getter with the stub issue list.
    fn run(&self, state: &str, issues: &str, args: &[&str], fail: bool) -> Output {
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
    let labels: Vec<_> = labels
        .iter()
        .map(|n| serde_json::json!({"name": n}))
        .collect();
    serde_json::json!({"url": url, "labels": labels, "body": body})
}

#[test]
fn new_issue_comes_before_stuck() {
    let s = Sandbox::new();
    let issues = serde_json::json!([
        issue(&format!("{I}/1"), &[], ""),
        issue(&format!("{I}/2"), &[], "")
    ])
    .to_string();
    let out = s.run(&format!(r#"{{"{I}/1":"started"}}"#), &issues, &["o"], false);
    assert!(out.status.success());
    assert_eq!(
        stdout(&out),
        serde_json::json!({"issue": format!("{I}/2"), "retry": false, "none": false})
    );
}

#[test]
fn stuck_issue_is_picked_as_retry() {
    let s = Sandbox::new();
    let issues = serde_json::json!([issue(&format!("{I}/1"), &[], "")]).to_string();
    let out = s.run(&format!(r#"{{"{I}/1":"started"}}"#), &issues, &["o"], false);
    assert_eq!(
        stdout(&out),
        serde_json::json!({"issue": format!("{I}/1"), "retry": true, "none": false})
    );
}

#[test]
fn retry_outcome_gives_none() {
    let s = Sandbox::new();
    let issues = serde_json::json!([issue(&format!("{I}/1"), &[], "")]).to_string();
    let out = s.run(&format!(r#"{{"{I}/1":"retry"}}"#), &issues, &["o"], false);
    assert_eq!(
        stdout(&out),
        serde_json::json!({"issue": "-", "retry": false, "none": true})
    );
}

#[test]
fn many_issues_pick_the_first_unseen_with_one_gh_call() {
    let s = Sandbox::new();
    let urls: Vec<String> = (1..=120).map(|n| format!("{I}/{n}")).collect();
    let rows: Vec<_> = urls.iter().map(|u| issue(u, &[], "")).collect();
    fs::write(
        s.dir.join("issues.json"),
        serde_json::Value::Array(rows).to_string(),
    )
    .unwrap();
    let seen: serde_json::Map<String, serde_json::Value> = urls[..99]
        .iter()
        .map(|u| (u.clone(), "done".into()))
        .collect();
    fs::write(
        s.dir.join("state/2000-01-01.json"),
        serde_json::Value::Object(seen).to_string(),
    )
    .unwrap();
    let calls = s.dir.join("calls");
    let out = s
        .command(&["o"])
        .env("STUB_CALLS", &calls)
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        stdout(&out),
        serde_json::json!({"issue": format!("{I}/100"), "retry": false, "none": false})
    );
    assert_eq!(fs::read_to_string(&calls).unwrap().lines().count(), 1);
}

#[test]
fn pick_follows_target_order_not_finish_order() {
    let s = Sandbox::new();
    s.write_target(
        "o1",
        vec![issue("https://github.com/a/r/issues/1", &[], "")],
    );
    s.write_target(
        "o2",
        vec![issue("https://github.com/b/r/issues/1", &[], "")],
    );
    let out = s.target_command(&["o1", "o2"]).output().unwrap();
    assert!(out.status.success());
    assert_eq!(
        stdout(&out),
        serde_json::json!({"issue": "https://github.com/a/r/issues/1", "retry": false, "none": false})
    );
}

#[test]
fn every_failed_target_is_reported_in_target_order() {
    let s = Sandbox::new();
    s.write_target("o1", vec![]);
    s.write_target("o2", vec![]);
    let out = s
        .target_command(&["o1", "o2"])
        .env("STUB_FAIL", "o1 o2")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("gh failed for o1, see the gh message above (E_GH)"),
        "stderr: {err}"
    );
    for t in ["o1", "o2"] {
        let block = format!("gh messages for {t}:\nboom {t}\n");
        assert!(err.contains(&block), "stderr: {err}");
    }
    let first = err.find("gh failed for o1").unwrap();
    let second = err.find("gh failed for o2, see").expect("o2 line");
    assert!(first < second, "stderr: {err}");
}

#[test]
fn more_targets_than_one_batch_are_all_listed_in_order() {
    let s = Sandbox::new();
    let targets: Vec<String> = (0..10).map(|n| format!("o{n}")).collect();
    for (n, t) in targets.iter().enumerate() {
        let url = format!("https://github.com/{t}/r/issues/{n}");
        s.write_target(t, vec![issue(&url, &[], "")]);
    }
    // Every target but the last is done, so the pick proves that all batches were read.
    let seen: serde_json::Map<String, serde_json::Value> = (0..9)
        .map(|n| {
            (
                format!("https://github.com/o{n}/r/issues/{n}"),
                "done".into(),
            )
        })
        .collect();
    fs::write(
        s.dir.join("state/2000-01-01.json"),
        serde_json::Value::Object(seen).to_string(),
    )
    .unwrap();
    let calls = s.dir.join("calls");
    let args: Vec<&str> = targets.iter().map(String::as_str).collect();
    let out = s
        .target_command(&args)
        .env("STUB_CALLS", &calls)
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(stdout(&out)["issue"], "https://github.com/o9/r/issues/9");
    assert_eq!(fs::read_to_string(&calls).unwrap().lines().count(), 10);
}

#[test]
fn two_large_targets_take_one_gh_call_each() {
    let s = Sandbox::new();
    let a: Vec<String> = (1..=120)
        .map(|n| format!("https://github.com/a/r/issues/{n}"))
        .collect();
    let b: Vec<String> = (1..=120)
        .map(|n| format!("https://github.com/b/r/issues/{n}"))
        .collect();
    s.write_target("o1", a.iter().map(|u| issue(u, &[], "")).collect());
    s.write_target("o2", b.iter().map(|u| issue(u, &[], "")).collect());
    let seen: serde_json::Map<String, serde_json::Value> =
        a.iter().map(|u| (u.clone(), "done".into())).collect();
    fs::write(
        s.dir.join("state/2000-01-01.json"),
        serde_json::Value::Object(seen).to_string(),
    )
    .unwrap();
    let calls = s.dir.join("calls");
    let out = s
        .target_command(&["o1", "o2"])
        .env("STUB_CALLS", &calls)
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        stdout(&out),
        serde_json::json!({"issue": b[0], "retry": false, "none": false})
    );
    assert_eq!(fs::read_to_string(&calls).unwrap().lines().count(), 2);
}

#[test]
fn wip_and_design_issues_are_skipped() {
    let s = Sandbox::new();
    let issues = serde_json::json!([
        issue(&format!("{I}/1"), &["wip"], ""),
        issue(&format!("{I}/2"), &["design"], ""),
        issue(
            &format!("{I}/3"),
            &[],
            "🚧 Work in progress: a design under discussion."
        ),
        issue(&format!("{I}/4"), &["bug"], "Fix it."),
    ])
    .to_string();
    let out = s.run("{}", &issues, &["o"], false);
    assert_eq!(
        stdout(&out),
        serde_json::json!({"issue": format!("{I}/4"), "retry": false, "none": false})
    );
}

#[test]
fn only_designs_gives_none() {
    let s = Sandbox::new();
    let issues = serde_json::json!([issue(&format!("{I}/1"), &["design", "wip"], "")]).to_string();
    let out = s.run("{}", &issues, &["o"], false);
    assert_eq!(
        stdout(&out),
        serde_json::json!({"issue": "-", "retry": false, "none": true})
    );
}

#[test]
fn pull_request_urls_are_not_picked() {
    let s = Sandbox::new();
    let issues = serde_json::json!([issue("https://github.com/o/r/pull/5", &[], "")]).to_string();
    let out = s.run("{}", &issues, &["o/r"], false);
    assert_eq!(
        stdout(&out),
        serde_json::json!({"issue": "-", "retry": false, "none": true})
    );
}

#[test]
fn no_arguments_exit_2() {
    let s = Sandbox::new();
    let out = s.run("{}", "[]", &[], false);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&out.stderr)
            .starts_with("cleanup-next-issue-getter: no target given")
    );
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
fn non_utf8_argument_exits_1_with_bad_target() {
    let s = Sandbox::new();
    let out = s
        .command(&[])
        .arg(OsStr::from_bytes(b"o\xff"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("(E_BAD_TARGET)"));
}

#[test]
fn stdout_without_reader_exits_1_with_output_code() {
    let s = Sandbox::new();
    fs::write(s.dir.join("state/2000-01-01.json"), "{}").unwrap();
    fs::write(
        s.dir.join("issues.json"),
        serde_json::json!([issue(&format!("{I}/1"), &[], "")]).to_string(),
    )
    .unwrap();
    let (reader, writer) = UnixStream::pair().unwrap();
    drop(reader);
    let out = s
        .command(&["o"])
        .stdout(Stdio::from(OwnedFd::from(writer)))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("(E_OUTPUT)"));
}

#[test]
fn non_utf8_state_file_exits_1_with_code_on_stderr() {
    let s = Sandbox::new();
    fs::write(s.dir.join("state/2000-01-01.json"), b"\xff").unwrap();
    let out = s.command(&["o"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("(E_STATE_NOT_OBJECT)"), "stderr: {err}");
    assert!(err.contains("not UTF-8 text"), "stderr: {err}");
    assert_eq!(
        fs::read(s.dir.join("state/2000-01-01.json")).unwrap(),
        b"\xff"
    );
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
fn truncated_state_file_names_the_category_on_stderr() {
    let s = Sandbox::new();
    let out = s.run("{", "[]", &["o"], false);
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("(E_STATE_NOT_OBJECT)"), "stderr: {err}");
    assert!(
        err.contains("JSON ends too early at line 1 column"),
        "stderr: {err}"
    );
}

#[test]
fn gh_failure_exits_1_with_no_stdout() {
    let s = Sandbox::new();
    let out = s.run("{}", "[]", &["o"], true);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    let err = String::from_utf8_lossy(&out.stderr);
    for line in [
        "gh messages for o:\ngh printed no message, run `gh auth status` and run again (E_GH)\n",
        "cleanup-next-issue-getter: gh failed for o, see the gh message above (E_GH)",
    ] {
        assert!(err.contains(line), "stderr: {err}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn failure_with_unwritable_stderr_exits_1() {
    let s = Sandbox::new();
    let full = fs::File::options().write(true).open("/dev/full").unwrap();
    let status = s.command(&["a b"]).stderr(full).status().unwrap();
    assert_eq!(status.code(), Some(1));
}

#[test]
fn missing_home_exits_1_with_code_on_stderr() {
    let s = Sandbox::new();
    let out = s
        .command(&["o"])
        .env_remove("REIN_PROJECT_CLEANUP_STATE")
        .env_remove("HOME")
        .output()
        .unwrap();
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

/// A run file error exits 1, prints nothing to stdout, names the run file and gives `code`.
fn assert_run_file_error(out: &Output, run: &Path, code: &str) {
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains(&run.display().to_string()), "stderr: {err}");
    assert!(err.contains(&format!("({code})")), "stderr: {err}");
}

#[test]
fn missing_run_file_means_no_run() {
    let s = Sandbox::new();
    fs::remove_file(s.run_file()).unwrap();
    let issues = serde_json::json!([issue(&format!("{I}/1"), &[], "")]).to_string();
    let out = s.run("{}", &issues, &["o"], false);
    assert!(out.status.success());
    assert_eq!(
        stdout(&out),
        serde_json::json!({"issue": format!("{I}/1"), "retry": false, "none": false})
    );
}

#[test]
fn run_file_symlink_loop_exits_1() {
    let s = Sandbox::new();
    let run = s.run_file();
    fs::remove_file(&run).unwrap();
    std::os::unix::fs::symlink(&run, &run).unwrap();
    let out = s.run("{}", "[]", &["o"], false);
    assert_run_file_error(&out, &run, "E_IO");
}

#[test]
fn run_file_directory_exits_1() {
    let s = Sandbox::new();
    let run = s.run_file();
    fs::remove_file(&run).unwrap();
    fs::create_dir(&run).unwrap();
    let out = s.run("{}", "[]", &["o"], false);
    assert_run_file_error(&out, &run, "E_NOT_FILE");
}

#[test]
fn run_file_fifo_exits_1_without_hanging() {
    let s = Sandbox::new();
    let run = s.run_file();
    fs::remove_file(&run).unwrap();
    assert!(Command::new("mkfifo").arg(&run).status().unwrap().success());
    let mut child = s
        .command(&["o"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("the getter hung on a FIFO run file");
        }
        thread::sleep(Duration::from_millis(20));
    }
    let out = child.wait_with_output().unwrap();
    assert_run_file_error(&out, &run, "E_NOT_FILE");
}

#[test]
fn old_run_file_directory_exits_1() {
    let s = Sandbox::new();
    let run = s.run_file();
    fs::remove_file(&run).unwrap();
    fs::create_dir(&run).unwrap();
    let old = SystemTime::now() - Duration::from_secs(7 * 3600);
    fs::File::open(&run).unwrap().set_modified(old).unwrap();
    let out = s.run("{}", "[]", &["o"], false);
    assert_run_file_error(&out, &run, "E_NOT_FILE");
}

#[test]
fn run_file_modified_in_future_exits_1() {
    let s = Sandbox::new();
    let run = s.run_file();
    let file = fs::File::options().write(true).open(&run).unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(3600))
        .unwrap();
    let out = s.run("{}", "[]", &["o"], false);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains(&run.display().to_string()), "stderr: {err}");
    assert!(err.contains("(E_RUN_FILE_FUTURE)"), "stderr: {err}");
    assert!(err.contains("in the future"), "stderr: {err}");
}

#[test]
fn run_file_text_not_a_day_exits_1() {
    let s = Sandbox::new();
    let run = s.run_file();
    fs::write(&run, "../x\n").unwrap();
    fs::write(s.dir.join("issues.json"), "[]").unwrap();
    let out = s.command(&["o"]).output().unwrap();
    assert_run_file_error(&out, &run, "E_RUN_FILE_DAY");
    assert!(!s.dir.join("x.json").exists());
}

#[test]
fn non_utf8_run_file_exits_1_and_keeps_the_bytes() {
    let s = Sandbox::new();
    let run = s.run_file();
    let bytes = [0xff, 0xfe, b'\n'];
    fs::write(&run, bytes).unwrap();
    let out = s.run("{}", "[]", &["o"], false);
    assert_run_file_error(&out, &run, "E_NOT_TEXT");
    assert_eq!(fs::read(&run).unwrap(), bytes);
}

#[cfg(target_os = "linux")]
#[test]
fn non_utf8_state_folder_is_used() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let s = Sandbox::new();
    let folder = s.dir.join(OsStr::from_bytes(b"state-\xff"));
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("run"), "2000-01-01\n").unwrap();
    let issues = serde_json::json!([issue(&format!("{I}/1"), &[], "")]).to_string();
    fs::write(s.dir.join("issues.json"), issues).unwrap();
    let out = s
        .command(&["o"])
        .env("REIN_PROJECT_CLEANUP_STATE", &folder)
        .env("HOME", &s.dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(folder.join("2000-01-01.json").is_file());
    assert!(!s.dir.join(".config").exists(), "the HOME folder was used");
}

#[test]
fn every_bad_target_is_reported() {
    let s = Sandbox::new();
    let out = s.run("{}", "[]", &["a b", "o", "c d"], false);
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    for t in ["a b", "c d"] {
        assert!(
            err.contains(&format!("target \"{t}\" is not an owner")),
            "stderr: {err}"
        );
    }
}
