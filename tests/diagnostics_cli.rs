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
        ("cargo deny check", ""),
        ("ruff check", "[]"),
        ("pyright", r#"{"generalDiagnostics":[]}"#),
        ("basedpyright", r#"{"generalDiagnostics":[]}"#),
        ("swift build", ""),
        ("xcodebuild build", "** BUILD SUCCEEDED **"),
        ("terraform validate", r#"{"valid":true,"diagnostics":[]}"#),
        ("tofu validate", r#"{"valid":true,"diagnostics":[]}"#),
    ] {
        let cmd: Vec<_> = command.split_whitespace().collect();
        assert_eq!(tool_stdout(&cmd, output, 0), b"OK\n", "{command}");
    }
}

#[test]
fn silent_native_checks_emit_no_bytes() {
    for (command, output) in [
        ("cargo fmt --check", ""),
        ("eslint", "[]"),
        ("npx eslint src", r#"[{"filePath":"a.js","messages":[]}]"#),
    ] {
        let cmd: Vec<_> = command.split_whitespace().collect();
        let result = common::tool_output(&cmd, output, 0);
        assert!(
            result.stdout.is_empty() && result.stderr.is_empty(),
            "{command}: {result:?}"
        );
    }
}

#[test]
fn silent_success_policy_keeps_failures_visible() {
    for (command, output) in [
        ("cargo fmt --check", "Diff in src/lib.rs:3:"),
        ("eslint", "[]"),
    ] {
        let cmd: Vec<_> = command.split_whitespace().collect();
        let data = tool_stdout(&cmd, output, 1);
        let report: Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(report["status"], "fail");
        assert!(report.get("files").is_some() || report.get("errors").is_some());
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
    assert_eq!(pass, serde_json::json!({"passed":3}));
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

#[test]
fn passing_suites_count_only_tests_that_passed() {
    let jest = r#"{"numTotalTests":3,"numPendingTests":1,"numTodoTests":1,"testResults":[]}"#;
    for (command, output, expected) in [
        (
            "cargo test",
            "test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.01s",
            r#"{"passed":1,"ignored":1}"#,
        ),
        (
            "cargo nextest run",
            "Summary [  0.5s] 1 test run: 1 passed, 2 skipped",
            r#"{"passed":1,"skipped":2}"#,
        ),
        ("jest", jest, r#"{"passed":1,"skipped":2}"#),
        ("vitest run", jest, r#"{"passed":1,"skipped":2}"#),
        (
            "node --test",
            "# tests 3\n# pass 1\n# skipped 1\n# todo 1",
            r#"{"passed":1,"skipped":1,"todo":1}"#,
        ),
        (
            "swift test",
            "✔ Test example() passed after 0.001 seconds.\n✔ Test run with 1 test in 0 suites passed after 0.001 seconds.",
            r#"{"passed":1}"#,
        ),
        (
            "xcodebuild test",
            "Test Case 'testA' passed (0.01 seconds).\nTest Case 'testB' skipped (0.01 seconds).",
            r#"{"passed":1,"skipped":1}"#,
        ),
    ] {
        let cmd: Vec<_> = command.split_whitespace().collect();
        let data = tool_stdout(&cmd, output, 0);
        assert_eq!(
            String::from_utf8(data).unwrap(),
            format!("{expected}\n"),
            "{command}"
        );
    }
}

#[test]
fn pretty_pass_retains_timing_and_failures_never_become_passes() {
    let out = tool_stdout(&["--pretty", "pytest"], "2 passed in 0.55s", 0);
    let r: Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(r["totals"]["duration_s"], 0.55);
    assert_eq!(r["totals"]["tests"], 2);
    let failed = tool_stdout(&["jest"], r#"{"numTotalTests":1,"numFailedTests":1}"#, 1);
    let r: Value = serde_json::from_slice(&failed).unwrap();
    assert_eq!(r["status"], "fail");
    assert!(r.get("passed").is_none());
}

#[test]
fn ruff_keeps_columns_and_help_and_handles_mixed_files() {
    let a = serde_json::json!({"filename":"a.py","code":"F401","location":{"row":2,"column":3},"message":"unused","fix":{"message":"remove it"}});
    let b = serde_json::json!({"filename":"b.py","message":"syntax error"});
    let check = |items: Value| -> Value {
        serde_json::from_slice(&tool_stdout(&["ruff", "check"], &items.to_string(), 1)).unwrap()
    };
    let one = check(serde_json::json!([a]));
    assert_eq!(
        one,
        serde_json::json!({"file":"a.py","cols":["code","line","col","msg","help"],"rows":[["F401",2,3,"unused","remove it"]]})
    );
    let mixed = check(serde_json::json!([a, b]));
    assert_eq!(
        mixed["cols"],
        serde_json::json!(["file", "code", "line", "col", "msg", "help"])
    );
    assert_eq!(
        mixed["rows"][1],
        serde_json::json!(["b.py", null, null, null, "syntax error", null])
    );
    assert_eq!(check(serde_json::json!([]))["status"], "fail");
}

#[test]
fn run_view_groups_named_jobs_and_keeps_failed_steps() {
    let data = tool_stdout(
        &["gh", "run", "view", "123"],
        r#"{"databaseId":123,"workflowName":"CI","conclusion":"failure","jobs":[
        {"name":"build","conclusion":"success"},{"name":"lint","conclusion":"success"},
        {"name":"test","conclusion":"failure","steps":[{"name":"setup","conclusion":"success"},{"name":"check","conclusion":"failure"}]},
        {"name":"docs","status":"queued"},{"name":"verify","conclusion":"cancelled"}]}"#,
        0,
    );
    let report: Value = serde_json::from_slice(&data).unwrap();
    assert_eq!(
        report,
        serde_json::json!({"id":123,"workflow":"CI","state":"failure","passed":["build","lint"],"failed":[{"name":"test","failed_steps":["check"]}],"queued":["docs"],"cancelled":["verify"]})
    );
}
