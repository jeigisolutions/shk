//! Exercise the same entry point for reporter injection, native fallback and spawn errors.
#![cfg(unix)]
#[path = "common/captured.rs"]
mod captured;
use captured::prepared;
use serde_json::{Value, json};
use std::process::Command;

#[test]
fn command_options_and_paths_survive_the_capture_boundary() {
    let output = prepared(
        "uv",
        &[
            "run", "--with", "ruff", "python", "-m", "ruff", "check", "a b",
        ],
        r#"test "$#" = 9
test "$3" = ruff
test "$6" = ruff
test "$7" = check
test "$8" = --output-format=json
test "$9" = 'a b'"#,
        "[]\n",
        "",
        0,
        |_| {},
    );
    assert_eq!(output.stdout, b"OK\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn injected_callback_is_scoped_to_the_ansible_child() {
    let out = prepared(
        "ansible-playbook",
        &["site.yml"],
        r#"test "$ANSIBLE_STDOUT_CALLBACK" = json
test "$#" = 1 && test "$1" = site.yml
echo 'failed to connect' >&2"#,
        "",
        "",
        4,
        |_| {},
    );
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["status"], "fail");
    assert!(report.to_string().contains("failed to connect"));
}

#[test]
fn vitest_uses_only_its_private_report_and_cleans_up() {
    let out = prepared(
        "vitest",
        &["run", "a b"],
        r#"test "$2" = --reporter=json
test "$1" = run && test "$4" = 'a b'
path="${3#--outputFile=}"
case "$path" in "$TMPDIR"/*) ;; *) exit 99;; esac
printf '%s' "$XML" > "$path""#,
        r#"{"numTotalTests":10,"numFailedTests":0,"testResults":[]}"#,
        r#"{"numTotalTests":3,"numFailedTests":0,"testResults":[]}"#,
        0,
        |_| {},
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap(),
        json!({"passed":3})
    );
}

#[test]
fn failed_capture_keeps_each_adapter_error_shape_and_exit_127() {
    for (tool, args, pointer) in [
        ("cargo", &["check"][..], "/errors/0/msg"),
        ("pytest", &["-q"], "/failures/0/message"),
        ("git", &["status"], "/msg"),
        ("docker", &["build", "."], "/error"),
        ("kubectl", &["get", "pods"], "/error"),
        ("jest", &["--runInBand"], "/failures/0/message"),
    ] {
        let path = std::env::temp_dir()
            .join(format!("shk-missing-{}", std::process::id()))
            .join(tool);
        let output = Command::new(env!("CARGO_BIN_EXE_shk"))
            .arg("--pretty")
            .arg(&path)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(127), "{tool}");
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(
            report
                .pointer(pointer)
                .and_then(Value::as_str)
                .is_some_and(|s| s.contains("failed to execute") && s.contains(tool)),
            "{tool}: {report}"
        );
        assert!(output.stderr.is_empty());
    }
}

#[test]
fn genuine_build_failure_keeps_both_streams_without_a_retry() {
    let out = prepared(
        "go",
        &["build", "./..."],
        r#"test "$2" = -json
echo 'package failed' >&2"#,
        "unparsed\n",
        "",
        2,
        |_| {},
    );
    assert_eq!(out.stdout, b"unparsed\n");
    assert_eq!(out.stderr, b"package failed\n");
}

#[test]
fn preserves_gh_pending_status_when_a_valid_report_is_available() {
    let out = prepared(
        "gh",
        &["pr", "checks", "42"],
        r#"test "$4" = --json"#,
        r#"[{"name":"compile","state":"PENDING","bucket":"pending","workflow":"build"}]"#,
        "",
        8,
        |_| {},
    );
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(report.to_string().contains("pending"), "{report}");
}

#[test]
fn symlinked_vitest_report_is_ignored_and_stdout_is_used() {
    let output = prepared(
        "vitest",
        &["run"],
        r#"printf '%s' "$XML" > "$TMPDIR/other.json"
ln -s "$TMPDIR/other.json" "${3#--outputFile=}""#,
        r#"{"numTotalTests":4,"testResults":[]}"#,
        r#"{"numTotalTests":99,"testResults":[]}"#,
        0,
        |_| {},
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap(),
        json!({"passed":4})
    );
}

#[test]
fn rejected_go_flag_retries_once_with_original_arguments_and_environment() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    let dir = std::env::temp_dir().join(format!("shk-go-legacy-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let bin = dir.join("go");
    fs::write(
        &bin,
        r#"#!/bin/sh
set -eu
printf '%s\n' "$*" >> calls
if [ "$2" = "-json" ]; then
    echo 'flag provided but not defined: -json' >&2
    exit 2
fi
test "$#" = 2 && test "$2" = "some path"
printf '%s\n' "$BUILD_VAR"
echo 'native failure' >&2
exit 3
"#,
    )
    .unwrap();
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o700)).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_shk"))
        .current_dir(&dir)
        .env_remove("GOFLAGS")
        .args(["env", "BUILD_VAR=retained"])
        .arg(bin)
        .args(["build", "some path"])
        .output()
        .unwrap();
    let calls = fs::read_to_string(dir.join("calls")).unwrap();
    fs::remove_dir_all(dir).unwrap();
    assert_eq!(calls, "build -json some path\nbuild some path\n");
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(out.stdout, b"retained\n");
    assert_eq!(out.stderr, b"native failure\n");
}
