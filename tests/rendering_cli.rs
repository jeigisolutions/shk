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
