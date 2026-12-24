//! Exercise pytest totals through the actual CLI with controlled pytest output.
#![cfg(unix)]

use serde_json::Value;
mod common;

fn pytest_stdout(summary: &str, code: i32) -> Vec<u8> {
    common::tool_stdout(&["pytest"], summary, code)
}

fn run_pytest(summary: &str, code: i32) -> Value {
    serde_json::from_slice(&pytest_stdout(summary, code)).unwrap()
}

#[test]
fn one_expected_failure_counts_as_one_successful_run() {
    let report = run_pytest("x [100%]\n1 xfailed in 0.02s", 0);
    assert_eq!(report, serde_json::json!({"passed":0, "xfailed":1}));
    assert_eq!(
        pytest_stdout(". [100%]\n1 passed in 0.01s", 0),
        b"{\"passed\":1}\n"
    );
    let mixed = run_pytest(
        "2 passed, 1 skipped, 2 xfailed, 1 xpassed, 3 warnings in 1.5s",
        0,
    );
    assert_eq!(
        mixed,
        serde_json::json!({"passed":2,"skipped":1,"xfailed":2,"xpassed":1,"warnings":3})
    );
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
    assert_eq!(report["tests"], 7);
    assert_eq!(report["failed"], 1);
    assert_eq!(report["skipped"], 1);
    assert_eq!(report["xfailed"], 2);
    assert_eq!(report["xpassed"], 1);
    assert!(report.get("totals").is_none());
    assert!(report.get("status").is_none());
}

#[test]
fn compact_failure_keeps_the_assertion_and_rendered_values() {
    let output = pytest_stdout(
        "================ FAILURES ================\n\
         ________________ test_price ________________\n\
         test_roles.py:6: in test_price\n    assert expected_price == actual_price\n\
         E   assert 42 == 41\n\
         ================ short test summary info ================\n\
         FAILED test_roles.py::test_price - assert 42 == 41\n\
         1 failed in 0.01s",
        1,
    );
    let expected = r#"{"tests":1,"failed":1,"failures":[{"test":"test_roles.py::test_price","line":6,"assertion":"assert expected_price == actual_price","message":"assert 42 == 41"}]}"#;
    assert_eq!(output, format!("{expected}\n").as_bytes());
    assert_eq!(output.len(), 162);
}

#[test]
fn retains_distinct_traceback_file_and_error_count() {
    let report = run_pytest(
        "================ ERRORS ================\n\
         ________ ERROR at setup of test_price ________\n\
         conftest.py:18: in fixture\n    setup()\nE   RuntimeError: missing price\n\
         ================ short test summary info ================\n\
         ERROR test_roles.py::test_price - RuntimeError: missing price\n\
         1 error in 0.02s",
        1,
    );
    assert_eq!(report["errors"], 1);
    assert_eq!(report["failures"][0]["test"], "test_roles.py::test_price");
    assert_eq!(report["failures"][0]["file"], "conftest.py");
    assert_eq!(report["failures"][0]["line"], 18);
}
