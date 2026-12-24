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

fn pytest_comparison(source: &str, detail: &str) -> Vec<u8> {
    let detail = detail.replace('\n', "\nE    ");
    let output = format!(
        "================ FAILURES ================\n\
         ________________ test_b ________________\n\
         test_fail.py:5: in test_b\n    {source}\n\
         E   {detail}\n\
         ================ short test summary info ================\n\
         FAILED test_fail.py::test_b - AssertionError\n\
         1 failed, 1 passed in 0.01s"
    );
    pytest_stdout(&output, 1)
}

#[test]
fn literal_failure_keeps_the_source_and_complete_diff_once() {
    let output = pytest_comparison(
        r#"assert "List emptied" == "DUXList emptied""#,
        "AssertionError: assert 'List emptied' == 'DUXList emptied'\n \n - DUXList emptied\n ? ---\n + List emptied",
    );
    let expected = r#"{"tests":2,"failed":1,"failures":[{"test":"test_fail.py::test_b","line":5,"assertion":"assert \"List emptied\" == \"DUXList emptied\"","message":"- DUXList emptied\n? ---\n+ List emptied"}]}"#;
    assert_eq!(output, format!("{expected}\n").as_bytes());
    assert_eq!(output.len(), 191);
}

#[test]
fn exact_literal_comparisons_need_no_second_copy() {
    for (source, rendered) in [
        ("assert 42 == 41", "assert 42 == 41"),
        (r#"assert "a == b" == "界""#, "assert 'a == b' == '界'"),
    ] {
        let out: Value = serde_json::from_slice(&pytest_comparison(source, rendered)).unwrap();
        let failure = &out["failures"][0];
        assert_eq!(failure["assertion"], source);
        assert!(failure.get("message").is_none());
    }
}

#[test]
fn distinct_values_types_operators_and_custom_messages_survive() {
    for (source, rendered) in [
        ("assert 'a' == 'b'", "assert 'b' == 'a'"),
        ("assert 'a' == 'b'", "assert 'a' != 'b'"),
        ("assert '1' == '2'", "assert 1 == 2"),
        (
            "assert 'a' == 'b', 'different'",
            "AssertionError: different\nassert 'a' == 'b'",
        ),
        ("assert 'a' == 'b'", "ValueError: assert 'a' == 'b'"),
        ("assert value == 'b'", "assert 'a' == 'b'\n - b\n + a"),
        (r#"assert "a\n" == "b""#, "assert 'a' == 'b'"),
    ] {
        let out: Value = serde_json::from_slice(&pytest_comparison(source, rendered)).unwrap();
        let failure = &out["failures"][0];
        assert_eq!(failure["assertion"], source);
        assert_eq!(failure["message"], rendered);
    }
}
