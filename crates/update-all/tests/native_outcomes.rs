#![cfg(target_os = "linux")]

use nix::{
    sys::signal::{kill, Signal},
    unistd::Pid,
};
use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;
use wait_timeout::ChildExt;

fn read(path: impl AsRef<Path>) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn native_attempts_keep_transaction_and_wrapper_outcomes_independent() {
    let bin = TempDir::new().unwrap();
    let yay = bin.path().join("yay");
    assert!(Command::new("rustc")
        .args(["--edition=2024", "-C", "debuginfo=0"])
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/native_outcomes.rs"
        ))
        .arg("-o")
        .arg(&yay)
        .status()
        .unwrap()
        .success());
    for case in [
        "warning",
        "failure",
        "signal",
        "second",
        "before",
        "after",
        "missing",
        "conflict",
        "conflict-cancel",
    ] {
        let home = TempDir::new().unwrap();
        let root = home.path();
        let config = root.join("config/update-all");
        fs::create_dir_all(config.join("catalog.d/local")).unwrap();
        fs::write(root.join("one"), "1.0-1").unwrap();
        fs::write(config.join("config.toml"), "[install]\nauto_update=false\n[engine]\nmode=\"sync\"\n[updaters]\nprivilege_mode=\"skip\"\n[tasks.tool_update]\nretries=0\ntimeout_secs=6\n").unwrap();
        let program = if case == "missing" {
            "missing-yay"
        } else {
            "yay"
        };
        fs::write(
            config.join("catalog.d/local/native.toml"),
            format!(
                r#"
[tasks."local/native"]
label="Native"
category="system"
os=["linux"]
detect_mode="always"
command="{program}"
args=["-Syu","--noconfirm"]
policy_key="tool_update"
report_parser="yay"
resource_locks=["system-packages"]
[tasks."local/independent"]
label="Independent"
category="system"
os=["linux"]
detect_mode="always"
command="yay"
resource_locks=["system-packages"]
args=["independent"]
policy_key="tool_update"
"#
            ),
        )
        .unwrap();
        let selection = if case == "warning" {
            "local/native,local/independent"
        } else {
            "local/native"
        };
        let mut child = Command::new(env!("CARGO_BIN_EXE_update-all"))
            .env_clear()
            .current_dir(root)
            .env("HOME", root)
            .env("PATH", bin.path())
            .env("CASE", case)
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env("XDG_STATE_HOME", root.join("state"))
            .args(["--plain", "--completions", "off", "--only", selection])
            .args(if case == "warning" {
                vec!["--engine-mode", "async", "--jobs", "2"]
            } else {
                vec![]
            })
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let canceled = matches!(case, "before" | "after" | "conflict-cancel");
        if canceled || matches!(case, "signal" | "second") {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !root.join("ready").exists()
                && Instant::now() < deadline
                && child.try_wait().unwrap().is_none()
            {
                thread::sleep(Duration::from_millis(5));
            }
            if root.join("ready").exists() {
                if canceled {
                    kill(Pid::from_raw(child.id() as i32), Signal::SIGINT).unwrap();
                } else {
                    let pid = fs::read_to_string(root.join("ready"))
                        .unwrap()
                        .parse()
                        .unwrap();
                    kill(Pid::from_raw(pid), Signal::SIGTERM).unwrap();
                }
            }
        }
        let status = child
            .wait_timeout(Duration::from_secs(12))
            .unwrap()
            .unwrap_or_else(|| {
                let _ = child.kill();
                let _ = child.wait();
                panic!("timeout: {case}")
            });
        let dir = fs::read_dir(root.join("state/update-all/runs"))
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|p| p.is_dir())
            .unwrap();
        let run = read(dir.join("run.json"));
        let task = read(dir.join("task-local%2Fnative.json"));
        let exit = if canceled {
            3
        } else if case == "conflict" {
            0
        } else {
            1
        };
        assert_eq!(status.code(), Some(exit), "{case} {run}");
        assert_eq!(run["exit_code"], exit);
        assert!(
            run["tasks"].as_array().unwrap().contains(&task),
            "{case} {run}"
        );
        for timing in [
            "startup_approval_ms",
            "run_lock_ms",
            "ui_wait_ms",
            "report_ms",
        ] {
            assert!(run[timing].is_u64());
        }
        let execution = &task["execution"];
        assert!(execution["resource_wait_ms"].is_u64() && execution["approval_ms"].is_u64());
        let attempts = execution["attempts"].as_array().unwrap();
        assert_eq!(
            attempts.len(),
            if case.starts_with("conflict") { 2 } else { 1 },
            "{case} {task}"
        );
        let first = &attempts[0];
        assert_eq!(first["phase"], "primary");
        if case != "missing" {
            assert!(first["elapsed_ms"].is_u64());
        }
        if case.starts_with("conflict") {
            assert_eq!(attempts[1]["phase"], "recovery_resume");
            assert_eq!(first["exit_code"], 13);
            assert_eq!(
                attempts[0]["transactions"]["completed"],
                serde_json::json!([])
            );
        }
        let completed = matches!(
            case,
            "warning" | "after" | "second" | "failure" | "conflict" | "conflict-cancel"
        );
        assert_eq!(
            fs::read_to_string(root.join("one")).unwrap(),
            if completed { "2.0-1" } else { "1.0-1" }
        );
        let last = attempts.last().unwrap();
        assert_eq!(
            last["transactions"]["completed"].as_array().unwrap().len(),
            usize::from(completed),
            "{case} {task}"
        );
        if completed {
            assert_eq!(last["transactions"]["completed"][0][0], "upgrading one...");
        }
        if matches!(case, "signal" | "second") {
            let row = &task["report_sections"][0]["rows"][0];
            assert_eq!(row["status"], "blocked", "{task}");
            assert!(row["after"].is_null());
            assert_eq!(last["transactions"]["unconfirmed"][0], "upgrading one...");
        }
        if canceled || matches!(case, "signal" | "second") {
            assert_eq!(last["outcome"], "signaled", "{case} {task}");
            assert_eq!(last["signal"], libc::SIGTERM);
            assert!(last["exit_code"].is_null());
            assert_eq!(task["status"], if canceled { "canceled" } else { "failed" });
        } else if case == "missing" {
            assert_eq!(first["outcome"], "unknown");
            assert!(first["exit_code"].is_null() && first["signal"].is_null());
            assert_eq!(task["status"], "failed");
        } else if case == "failure" {
            assert_eq!(first["exit_code"], 17);
            assert_eq!(task["report_sections"][0]["rows"][0]["status"], "updated");
            assert_eq!(task["status"], "failed");
            assert!(task["report_sections"]
                .to_string()
                .contains("invalid signature"));
        } else {
            assert_eq!(task["status"], "completed");
            assert_eq!(task["completed_with_issues"], true);
            assert_eq!(last["exit_code"], 0);
            if case == "conflict" {
                assert!(task["advisories"].to_string().contains("demo-debug"));
            } else {
                assert_eq!(run["failed_task_count"], 1);
                assert!(
                    execution["resource_wait_ms"].as_u64().unwrap() >= 25,
                    "{run}"
                );
                assert_eq!(run["tasks"][0]["execution"]["attempts"][0]["exit_code"], 23);
                assert_eq!(task["report_sections"][0]["rows"][1]["status"], "skipped");
                assert!(task["report_sections"]
                    .to_string()
                    .contains("ignoring package upgrade"));
                assert!(!task["report_sections"]
                    .to_string()
                    .contains("not a diagnostic"));
            }
        }
    }
}
