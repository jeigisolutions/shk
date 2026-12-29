//! Exercise the two presentation modes through the same command boundary.
#![cfg(unix)]
#[path = "common/captured.rs"]
mod captured;
mod common;

use common::tool_stdout;

#[test]
fn pretty_printing_can_change_the_savings_decision() {
    let source = (1..=4)
        .map(|i| {
            format!(
                "example.ts({i},5): error TS2322: Type 'string' is not assignable to type 'number'."
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let compact = tool_stdout(&["tsc", "--noEmit"], &source, 2);
    assert_eq!(compact,b"{\"errors\":[{\"code\":\"TS2322\",\"msg\":\"Type 'string' is not assignable to type 'number'.\",\"locations\":{\"example.ts\":[[1,5],[2,5],[3,5],[4,5]]}}]}\n");
    let pretty = tool_stdout(&["--pretty", "tsc", "--noEmit"], &source, 2);
    assert_eq!(pretty, format!("{source}\n").as_bytes());
}

#[test]
fn silent_success_only_suppresses_the_injected_report() {
    for (tool, args, stdout, expected) in [
        ("eslint", &["src"][..], "[]", ""),
        ("eslint", &["src"], "unknown", "unknown"),
        (
            "cargo",
            &["fmt", "--check"],
            "caller output",
            "caller output",
        ),
    ] {
        let out = captured::prepared(
            tool,
            args,
            "printf 'warning without newline' >&2",
            stdout,
            "",
            0,
            |_| {},
        );
        assert_eq!(out.stdout, expected.as_bytes());
        assert_eq!(out.stderr, b"warning without newline");
    }
}

#[test]
fn pending_checks_have_a_report_even_on_exit_eight() {
    let input = r#"[{"name":"build","state":"PENDING","bucket":"pending"}]"#;
    let out = tool_stdout(&["gh", "pr", "checks"], input, 8);
    assert_eq!(out,b"{\"total\":1,\"pending\":1,\"pending_checks\":[{\"name\":\"build\",\"state\":\"pending\"}]}\n");
}

#[test]
fn passing_tests_keep_disjoint_counts_and_warnings() {
    let summary = "3 passed, 1 skipped, 2 xfailed, 1 xpassed, 5 warnings in 0.02s";
    let compact = tool_stdout(&["pytest"], summary, 0);
    assert_eq!(
        compact,
        b"{\"passed\":3,\"skipped\":1,\"xfailed\":2,\"xpassed\":1,\"warnings\":5}\n"
    );
    let pretty = tool_stdout(&["--pretty", "pytest"], summary, 0);
    assert!(pretty.starts_with(b"{\n  \"status\": \"pass\",\n"));
    let v: serde_json::Value = serde_json::from_slice(&pretty).unwrap();
    assert_eq!(v["totals"]["tests"], 7);
    assert_eq!(v["totals"]["warnings"], 5);
}

#[test]
fn cargo_test_fallback_preserves_compiler_warning_count() {
    let compiler_warning = r#"{"reason":"compiler-message","message":{"message":"unused variable: `marker`","code":{"code":"unused_variables"},"level":"warning","spans":[{"file_name":"src/lib.rs","line_start":3,"is_primary":true}],"children":[]}}"#;
    let payload = r#""quoted value", "#.repeat(200);
    let libtest = format!(
        "running 2 tests\ntest ok_case ... ok\ntest big_case ... FAILED\n\nfailures:\n\n---- big_case stdout ----\nthread 'big_case' panicked at src/lib.rs:4:5:\nassertion `left == right` failed\n  left: [{payload}]\n right: []\n\nfailures:\n    big_case\n\ntest result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s"
    );
    let stream = format!("{compiler_warning}\n{libtest}");

    let compact = common::tool_output(&["cargo", "test"], &stream, 101);
    assert!(compact.stderr.is_empty());
    let text = String::from_utf8(compact.stdout).unwrap();
    assert!(
        !text.starts_with('{'),
        "expected plain-text fallback, got JSON"
    );
    assert!(text.contains("src/lib.rs:4:5:"));
    assert_eq!(text.matches("quoted value").count(), 200);
    assert!(
        text.ends_with("warning: 1 compiler warning\n"),
        "missing compiler warning summary: {text}"
    );

    let pretty = tool_stdout(&["--pretty", "cargo", "test"], &stream, 101);
    let parsed: serde_json::Value = serde_json::from_slice(&pretty).unwrap();
    assert_eq!(parsed["status"], "fail");
    assert_eq!(parsed["totals"]["warnings"], 1);
    assert_eq!(parsed["totals"]["failed"], 1);
}
