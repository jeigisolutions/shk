//! Exercise the CLI boundary, including the exit code and exact clean response.
#![cfg(unix)]
mod common;

use common::tool_stdout;
use serde_json::Value;

#[test]
fn clean_diagnostics_are_explicit_and_compact() {
    for (command, output) in [
        ("cargo check", ""),
        ("cargo build", ""),
        ("cargo clippy", ""),
        ("cargo doc", ""),
        ("cargo fmt --check", ""),
        ("cargo deny check", ""),
        ("ruff check", "[]"),
        ("pyright", r#"{"generalDiagnostics":[]}"#),
        ("basedpyright", r#"{"generalDiagnostics":[]}"#),
        ("tsc --noEmit", ""),
        ("eslint", "[]"),
        ("swift build", ""),
        ("xcodebuild build", "** BUILD SUCCEEDED **"),
        ("terraform validate", r#"{"valid":true,"diagnostics":[]}"#),
        ("tofu validate", r#"{"valid":true,"diagnostics":[]}"#),
    ] {
        let cmd: Vec<_> = command.split_whitespace().collect();
        assert_eq!(tool_stdout(&cmd, output, 0), b"no error\n", "{command}");
    }
}

#[test]
fn pretty_preserves_json_for_clean_checks() {
    for command in ["cargo check", "cargo fmt --check", "eslint"] {
        let args = format!("--pretty {command}");
        let cmd: Vec<_> = args.split_whitespace().collect();
        let data = tool_stdout(&cmd, if command == "eslint" { "[]" } else { "" }, 0);
        let report: Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(report["status"], "pass");
        assert!(report["totals"].is_object());
    }
}

#[test]
fn warnings_errors_and_test_counts_stay_structured() {
    let report = |cmd: &[&str], output, code| -> Value {
        serde_json::from_slice(&tool_stdout(cmd, output, code)).unwrap()
    };
    let warning = report(
        &["eslint"],
        r#"[{"filePath":"a.js","messages":[{"severity":1,"message":"unused","line":2}]}]"#,
        0,
    );
    assert_eq!(warning["warnings"][0]["msg"], "unused");
    let failure = report(&["tsc", "--noEmit"], "bad configuration", 2);
    assert_eq!(failure["status"], "fail");
    assert_eq!(failure["errors"][0]["msg"], "bad configuration");
    let pass = report(&["jest"], r#"{"numTotalTests":3,"testResults":[]}"#, 0);
    assert_eq!(pass["totals"]["tests"], 3);
}

#[test]
fn github_lists_and_views_forward_raw_output_and_exit_code() {
    for object in ["issue", "pr"] {
        for action in ["list", "view"] {
            let cmd = ["gh", object, action];
            assert_eq!(tool_stdout(&cmd, "native text", 0), b"native text\n");
            assert_eq!(tool_stdout(&cmd, "native error", 4), b"native error\n");
        }
    }
}
