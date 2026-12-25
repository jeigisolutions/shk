//! CLI boundaries for test reporters. Tools execute once and keep their original exit codes.
#![cfg(unix)]
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

fn invoke(tool: &str, args: &[&str], script: &str, stdout: &str, xml: &str, code: i32) -> Output {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("shk junit {}-{id}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let bin = root.join(tool);
    fs::write(&bin,format!("#!/bin/sh\nset -eu\necho once >> calls\n{script}\nprintf '%s' \"$NATIVE\"\nexit {code}\n")).unwrap();
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o700)).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_shk"))
        .current_dir(&root)
        .arg(bin)
        .args(args)
        .env("TMPDIR", &root)
        .env("NATIVE", stdout)
        .env("XML", xml)
        .output()
        .unwrap();
    assert_eq!(fs::read_to_string(root.join("calls")).unwrap(), "once\n");
    assert_eq!(out.status.code(), Some(code), "{out:?}");
    assert!(fs::read_dir(&root).unwrap().all(|e| {
        !e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("shk-report-")
    }));
    fs::remove_dir_all(root).unwrap();
    out
}
const WRITE: &str = r#"test "$1" = --output-junit
printf '%s' "$XML" > "$2"
echo diagnostic >&2"#;
const NATIVE: &str = "Test project build\nStart 1: sample\n1/1 Test  #1: sample .......... Passed 0.01 sec\n100% tests passed, 0 tests failed out of 1\nTotal Test time (real) = 0.01 sec\n";
const REPORT: &str = r#"<testsuite tests="1" failures="0" disabled="0" skipped="0"><testcase name="sample" status="run"/></testsuite>"#;

#[test]
fn ctest_private_report_and_padded_test_numbers() {
    let out = invoke("ctest", &[], WRITE, NATIVE, REPORT, 0);
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap(),
        json!({"passed":1})
    );
    assert_eq!(out.stderr, b"diagnostic\n");
}
#[test]
fn ctest_retains_failure_output_and_entities() {
    let xml = r#"<testsuite tests="1" failures="1" skipped="0" disabled="0"><testcase name="sample" status="fail"><failure message="Failed"/><system-out>expected &lt;42&gt;
got 41</system-out></testcase></testsuite>"#;
    let native = NATIVE.replace("Passed", "***Failed").replace(
        "100% tests passed, 0",
        "expected <42>\ngot 41\n0% tests passed, 1",
    );
    let out = invoke("ctest", &[], WRITE, &native, xml, 8);
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["failures"][0]["output"], "expected <42>\ngot 41");
    assert_eq!(report["failed"], 1);
}
#[test]
fn ctest_preserves_untrusted_inconsistent_or_expensive_reports() {
    for (native, data, exit) in [
        (NATIVE, "", 0),
        (NATIVE, "<invalid", 0),
        (NATIVE, REPORT, 8),
        (NATIVE, &REPORT.replace("tests=\"1", "tests=\"2"), 0),
        (&format!("{NATIVE}unrecognized warning\n"), REPORT, 0),
    ] {
        let out = invoke("ctest", &[], WRITE, native, data, exit);
        assert_eq!(out.stdout, native.as_bytes());
    }
    let xml = REPORT.replace("failures=\"0", "failures=\"1").replace(
        "status=\"run\"/>",
        &format!(
            "status=\"fail\"><failure message=\"Failed\"/><system-out>{}</system-out></testcase>",
            "x".repeat(900)
        ),
    );
    let native = NATIVE
        .replace("0 tests failed", "1 tests failed")
        .replace("Passed", "***Failed");
    assert_eq!(
        invoke("ctest", &[], WRITE, &native, &xml, 8).stdout,
        native.as_bytes()
    );
}
#[test]
fn ctest_respects_explicit_report_paths() {
    let out = invoke(
        "ctest",
        &["--output-junit", "mine.xml"],
        "test \"$#\" = 2 && test \"$2\" = mine.xml",
        "already reporting",
        "",
        0,
    );
    assert_eq!(out.stdout, b"already reporting");
}
