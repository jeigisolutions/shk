//! Exercise pytest totals through the actual CLI with controlled pytest output.
#![cfg(unix)]

use serde_json::Value;
use std::fs;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::process::Command;

/// Keep the executable private to this process and forward the fake tool's exit status.
fn run_pytest(summary: &str, code: i32) -> Value {
    let dir = std::env::temp_dir().join(format!("shk-pytest-{}-{code}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let pytest = dir.join("pytest");
    fs::write(
        &pytest,
        "#!/bin/sh\nprintf '%s\\n' \"$REPORT\"\nexit \"$CODE\"\n",
    )
    .unwrap();
    fs::set_permissions(&pytest, fs::Permissions::from_mode(0o700)).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_shk"))
        .arg(&pytest)
        .env("REPORT", summary)
        .env("CODE", code.to_string())
        .output()
        .unwrap();
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn one_expected_failure_counts_as_one_successful_run() {
    let report = run_pytest("x [100%]\n1 xfailed in 0.02s", 0);
    assert_eq!(report["status"], "pass");
    let totals = &report["totals"];
    assert_eq!(totals["tests"], 1);
    assert_eq!(totals["xfailed"], 1);
    assert!(totals.get("xpassed").is_none());

    let pass = run_pytest(". [100%]\n1 passed in 0.01s", 0);
    assert!(pass["totals"].get("xfailed").is_none());
    assert!(pass["totals"].get("xpassed").is_none());
}

#[test]
fn counts_both_xfail_outcomes_and_excludes_deselected_tests() {
    let report = run_pytest(
        "F..sxxX [100%]\n\
         =========================== short test summary info ============================\n\
         FAILED test_math.py::test_zero - assert 1 == 0\n\
         1 failed, 2 passed, 1 skipped, 4 deselected, 2 xfailed, 1 xpassed in 0.12s",
        1,
    );
    assert_eq!(report["status"], "fail");
    let totals = &report["totals"];
    assert_eq!(totals["tests"], 7);
    assert_eq!(totals["failed"], 1);
    assert_eq!(totals["skipped"], 1);
    assert_eq!(totals["xfailed"], 2);
    assert_eq!(totals["xpassed"], 1);
}
