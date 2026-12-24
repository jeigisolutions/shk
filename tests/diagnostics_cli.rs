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
    let failure = report(&["eslint"], "bad configuration", 2);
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

#[test]
fn tsc_and_workflow_lists_keep_native_output_and_exit_codes() {
    for command in ["tsc --noEmit", "npx tsc --build", "gh run list -L 10"] {
        let cmd: Vec<_> = command.split_whitespace().collect();
        for code in [0, 2] {
            assert_eq!(
                tool_stdout(&cmd, "one\ntwo", code),
                b"one\ntwo\n",
                "{command}"
            );
        }
    }
}

#[test]
fn eslint_groups_by_rule_message_and_severity_with_exact_locations() {
    let input = r#"[
        {"filePath":"src/a.ts","messages":[
            {"ruleId":"no-console","severity":2,"message":"Unexpected console","line":8,"column":3},
            {"ruleId":"no-console","severity":2,"message":"Unexpected console","line":8,"column":15},
            {"ruleId":"no-console","severity":1,"message":"Unexpected console","line":9,"column":5}
        ]},
        {"filePath":"src/b.ts","messages":[
            {"ruleId":"no-console","severity":2,"message":"Unexpected console","line":42,"column":1},
            {"ruleId":"no-console","severity":1,"message":"Unexpected console","line":5}
        ]}
    ]"#;
    let expected = serde_json::json!({
        "errors":[{"rule":"no-console","msg":"Unexpected console",
                   "locations":["src/a.ts:8:3","src/a.ts:8:15","src/b.ts:42:1"]}],
        "warnings":[{"rule":"no-console","msg":"Unexpected console",
                     "locations":["src/a.ts:9:5","src/b.ts:5"]}]
    });
    for cmd in [
        &["eslint"][..],
        &["--pretty", "eslint"],
        &["npx", "eslint", "src"],
    ] {
        let result: Value = serde_json::from_slice(&tool_stdout(cmd, input, 1)).unwrap();
        assert_eq!(result, expected);
    }
}

#[test]
fn eslint_keeps_distinct_rules_messages_and_file_only_errors() {
    let input = r#"[{"filePath":"a.js","messages":[
        {"ruleId":"one","severity":2,"message":"first","line":1},
        {"ruleId":"one","severity":2,"message":"second","line":2},
        {"ruleId":"two","severity":2,"message":"first","line":3},
        {"ruleId":null,"severity":2,"message":"parse failed"}
    ]}]"#;
    let result: Value = serde_json::from_slice(&tool_stdout(&["eslint"], input, 1)).unwrap();
    let errors = result["errors"].as_array().unwrap();
    assert_eq!(errors.len(), 4);
    assert!(errors.contains(&serde_json::json!({"msg":"parse failed","locations":["a.js"]})));
    assert!(result.get("warnings").is_none());
}
