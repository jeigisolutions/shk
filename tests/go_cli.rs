//! Go event streams cross the real CLI boundary with the original exit status.
#![cfg(unix)]
mod common;
use common::tool_stdout;
use serde_json::{Value, json};

#[test]
fn packages_are_not_tests_and_repeated_runs_count_separately() {
    let events = r#"{"Action":"pass","Package":"a","Test":"TestA"}
{"Action":"pass","Package":"a","Test":"TestA"}
{"Action":"skip","Package":"a","Test":"TestB"}
{"Action":"pass","Package":"a"}
{"Action":"skip","Package":"b"}"#;
    let bytes = tool_stdout(&["go", "-C", "src", "test", "-v", "./..."], events, 0);
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        json!({"passed":2,"skipped":1})
    );
}

#[test]
fn interleaved_failures_retain_exact_test_output_and_identity() {
    let long = "detail".repeat(300);
    let events=[
        json!({"Action":"output","Package":"a","Test":"TestA/sub","Output":"    price_test.go:12: want "}),
        json!({"Action":"output","Package":"b","Test":"TestA/sub","Output":"b.go:9: unrelated\n"}),
        json!({"Action":"output","Package":"a","Test":"TestA/sub","Output":format!("42\n{long}\n")}),
        json!({"Action":"pass","Package":"b","Test":"TestA/sub"}),
        json!({"Action":"fail","Package":"a","Test":"TestA/sub"}),
        json!({"Action":"fail","Package":"a"}),
        json!({"Action":"pass","Package":"b"}),
    ].map(|v|v.to_string()).join("\n");
    let bytes = tool_stdout(&["go", "test", "-count=2"], &events, 1);
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["failed"], 1);
    assert_eq!(value["passed"], 1);
    assert_eq!(
        value["failures"],
        json!([{"package":"a","test":"TestA/sub","file":"price_test.go","line":12,"msg":format!("want 42\n{long}")}])
    );
}

#[test]
fn build_diagnostics_survive_test_setup_failures_and_windows_paths() {
    let events = r##"{"Action":"build-output","ImportPath":"p","Output":"# p\nC:\\src\\main.go:7:8: bad call\n\twant (int)\n"}
{"Action":"build-fail","ImportPath":"p"}
{"Action":"fail","Package":"p","FailedBuild":"p"}"##;
    let bytes = tool_stdout(&["go", "test"], events, 2);
    let v: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(v["status"], "fail");
    assert_eq!(
        v["errors"]["p"][0],
        json!({"file":"C:\\src\\main.go","line":7,"column":8,"msg":"bad call\n\twant (int)"})
    );
    assert!(v.get("failures").is_none());
    let build = events.lines().take(2).collect::<Vec<_>>().join("\n");
    let v: Value = serde_json::from_slice(&tool_stdout(&["go", "build"], &build, 1)).unwrap();
    assert_eq!(v["errors"]["p"][0]["column"], 8);
}

#[test]
fn go_keeps_custom_output_silence_and_unrecognized_failures() {
    assert!(tool_stdout(&["go", "build"], "", 0).is_empty());
    assert_eq!(
        tool_stdout(&["go", "test"], "broken toolchain", 7),
        b"broken toolchain\n"
    );
    let msg = r#"{"Action":"pass","Package":"p","Test":"TestOne"}"#;
    for args in [
        &["go", "test", "-json"][..],
        &["go", "test", "--json=false"],
        &["go", "test", "-list", "."],
        &["go", "test", "-fuzz=Fuzz"],
        &["go", "test", "-bench=."],
        &["go", "run", "."],
        &["go", "build", "-o", "-"],
        &["go", "build", "-json"],
    ] {
        assert_eq!(tool_stdout(args, msg, 0), format!("{msg}\n").as_bytes());
    }
}

#[test]
fn failed_package_without_test_events_retains_the_panic() {
    let events = r#"{"Action":"output","Package":"example","Output":"panic: TestMain\nstack\n"}
{"Action":"fail","Package":"example"}"#;
    let v: Value = serde_json::from_slice(&tool_stdout(&["go", "test"], events, 1)).unwrap();
    assert_eq!(v["status"], "fail");
    assert_eq!(v["failures"][0]["msg"], "panic: TestMain\nstack");
    assert!(v.get("failed").is_none());
}

#[test]
fn repeated_compiler_messages_retain_all_positions_and_notes() {
    let output = (1..=16)
        .map(|i| format!("src.go:{i}:3: bad type\n\twant int\n"))
        .collect::<String>();
    let events = format!(
        "{}\n{}",
        json!({"Action":"build-output","ImportPath":"p","Output":output}),
        json!({"Action":"build-fail","ImportPath":"p"})
    );
    let bytes = tool_stdout(&["go", "build"], &events, 1);
    let v: Value = serde_json::from_slice(&bytes).unwrap();
    let errors = &v["errors"]["p"];
    assert_eq!(errors.as_array().unwrap().len(), 1);
    assert_eq!(errors[0]["positions"][15], json!([16, 3]));
    assert_eq!(errors[0]["msg"], "bad type\n\twant int");
}
