use std::io::Read;
use std::path::Path;

use serde::Deserialize;

use crate::schema::{Status, TestFailure, TestReport, TestTotals};
use crate::util::{MAX_CAPTURE_BYTES, fallback_error_msg, relativize};

/// Shared Jest / Vitest JSON report format (`vitest run --reporter=json` & `jest --json`).
#[derive(Deserialize)]
struct JestLikeReport {
    #[serde(rename = "numTotalTests", default)]
    num_total_tests: usize,
    #[serde(rename = "numFailedTests", default)]
    num_failed_tests: usize,
    #[serde(rename = "numPendingTests", default)]
    num_pending_tests: usize,
    #[serde(rename = "numTodoTests", default)]
    num_todo_tests: usize,
    #[serde(rename = "testResults", default)]
    test_results: Vec<SuiteResult>,
}

#[derive(Deserialize)]
struct SuiteResult {
    #[serde(default)]
    name: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    message: String,
    #[serde(rename = "assertionResults", default)]
    assertion_results: Vec<AssertionResult>,
}

#[derive(Deserialize)]
struct AssertionResult {
    #[serde(rename = "fullName", default)]
    full_name: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    status: String,
    #[serde(rename = "failureMessages", default)]
    failure_messages: Vec<String>,
    location: Option<Location>,
}

#[derive(Deserialize)]
struct Location {
    line: Option<u32>,
}

pub fn parse_jest_vitest_json(
    stdout: &str,
    stderr: &str,
    exit_code: i32,
    duration_s: f64,
    cwd: Option<&Path>,
    report_file: Option<&Path>,
) -> TestReport {
    // Only read a wrapper-controlled report file (never a path parsed from untrusted logs),
    // and enforce regular-file type + bounded read size before falling back to inline JSON.
    let file_json = report_file.and_then(|p| read_regular_file_bounded(p, MAX_CAPTURE_BYTES));
    let json_slice = file_json
        .as_deref()
        .and_then(extract_json_object)
        .or_else(|| extract_json_object(stdout))
        .or_else(|| extract_json_object(stderr));

    if let Some(raw_json) = json_slice
        && let Ok(parsed) = serde_json::from_str::<JestLikeReport>(raw_json)
    {
        let mut failures = Vec::new();
        let mut suite_errors = 0usize;

        for suite in parsed.test_results {
            let file = if suite.name.is_empty() {
                None
            } else {
                Some(relativize(&suite.name, cwd))
            };

            let mut suite_had_assertion_failure = false;
            for a in suite.assertion_results {
                if a.status != "failed" {
                    continue;
                }
                suite_had_assertion_failure = true;
                let test_name = if !a.full_name.is_empty() {
                    a.full_name
                } else {
                    a.title
                };
                let raw_msg = a.failure_messages.join("\n");
                let clean = strip_ansi(&raw_msg);
                let (expected, actual, stack_line) = extract_failure_details(&clean);
                let line = a.location.and_then(|l| l.line).or(stack_line);

                failures.push(TestFailure {
                    test: test_name,
                    file: file.clone(),
                    line,
                    assertion: None,
                    actual,
                    expected,
                    message: (!clean.trim().is_empty()).then_some(clean),
                    output: None,
                });
            }

            // Suite failed to load/compile (syntax error, missing import) before running assertions
            if suite.status == "failed"
                && !suite_had_assertion_failure
                && !suite.message.trim().is_empty()
            {
                suite_errors += 1;
                let clean = strip_ansi(&suite.message);
                failures.push(TestFailure {
                    test: file.clone().unwrap_or_else(|| "suite".to_string()),
                    file,
                    line: None,
                    assertion: None,
                    actual: None,
                    expected: None,
                    message: Some(clean),
                    output: None,
                });
            }
        }

        let skipped = parsed.num_pending_tests + parsed.num_todo_tests;
        let failed = parsed.num_failed_tests;
        let status = if exit_code == 0 && failed == 0 && suite_errors == 0 {
            Status::Pass
        } else {
            Status::Fail
        };

        return TestReport {
            status,
            totals: TestTotals {
                tests: parsed.num_total_tests,
                failed,
                errors: suite_errors,
                skipped,
                duration_s,
                ..TestTotals::default()
            },
            failures,
        };
    }

    if exit_code == 0 {
        return TestReport {
            status: Status::Pass,
            totals: TestTotals {
                duration_s,
                ..TestTotals::default()
            },
            failures: Vec::new(),
        };
    }

    let clean_err = strip_ansi(stderr);
    let clean_out = strip_ansi(stdout);
    let msg = fallback_error_msg(&clean_err, &clean_out, "test runner failed".to_string());

    TestReport {
        status: Status::Fail,
        totals: TestTotals {
            errors: 1,
            duration_s,
            ..TestTotals::default()
        },
        failures: vec![TestFailure {
            test: "test-runner".to_string(),
            file: None,
            line: None,
            assertion: None,
            actual: None,
            expected: None,
            message: Some(msg),
            output: None,
        }],
    }
}

fn read_regular_file_bounded(path: &Path, max_bytes: usize) -> Option<String> {
    let link_meta = std::fs::symlink_metadata(path).ok()?;
    if !link_meta.file_type().is_file() {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.file_type().is_file() || meta.len() > max_bytes as u64 {
        return None;
    }
    let mut buf = Vec::new();
    file.take(max_bytes as u64 + 1).read_to_end(&mut buf).ok()?;
    if buf.len() > max_bytes {
        return None;
    }
    String::from_utf8(buf).ok()
}

fn extract_json_object(s: &str) -> Option<&str> {
    let start = s.find('{')?;
    let end = s.rfind('}')?;
    if end > start {
        Some(&s[start..=end])
    } else {
        None
    }
}

fn extract_failure_details(clean: &str) -> (Option<String>, Option<String>, Option<u32>) {
    let mut expected = None;
    let mut actual = None;
    let mut stack_line = None;

    for raw in clean.lines() {
        let t = raw.trim();
        if t.is_empty() {
            continue;
        }
        if expected.is_none()
            && let Some(val) = t.strip_prefix("Expected:")
        {
            let v = val.trim();
            if !v.is_empty() {
                expected = Some(v.to_string());
            }
        }
        if actual.is_none()
            && let Some(val) = t
                .strip_prefix("Received:")
                .or_else(|| t.strip_prefix("Actual:"))
        {
            let v = val.trim();
            if !v.is_empty() {
                actual = Some(v.to_string());
            }
        }
        if stack_line.is_none() && t.starts_with("at ") {
            stack_line = parse_stack_line(t);
        }
    }

    (expected, actual, stack_line)
}

fn parse_stack_line(line: &str) -> Option<u32> {
    // e.g. `at /repo/src/foo.test.ts:12:5)` or `at src/foo.test.ts:12:5`
    let trimmed = line.trim_end_matches(')');
    let (before_col, _col) = trimmed.rsplit_once(':')?;
    let (_, line_str) = before_col.rsplit_once(':')?;
    line_str.parse::<u32>().ok()
}

pub(crate) fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if ('@'..='~').contains(&next) {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vitest_and_jest_json_failures() {
        let raw = r#"{
            "numTotalTests": 2,
            "numFailedTests": 1,
            "numPendingTests": 0,
            "testResults": [
                {
                    "name": "/repo/tests/cart.test.ts",
                    "status": "failed",
                    "assertionResults": [
                        {"fullName": "cart adds item", "status": "passed", "failureMessages": []},
                        {
                            "fullName": "cart empties list",
                            "status": "failed",
                            "failureMessages": [
                                "AssertionError: expected 'List emptied' to be 'DUXList emptied'\nExpected: \"DUXList emptied\"\nReceived: \"List emptied\"\n    at /repo/tests/cart.test.ts:14:21"
                            ]
                        }
                    ]
                }
            ]
        }"#;
        let r = parse_jest_vitest_json(raw, "", 1, 0.25, Some(Path::new("/repo")), None);
        assert_eq!(r.status, Status::Fail);
        assert_eq!(r.totals.tests, 2);
        assert_eq!(r.totals.failed, 1);
        assert_eq!(r.failures.len(), 1);
        let f = &r.failures[0];
        assert_eq!(f.test, "cart empties list");
        assert_eq!(f.file.as_deref(), Some("tests/cart.test.ts"));
        assert_eq!(f.line, Some(14));
        assert_eq!(f.expected.as_deref(), Some("\"DUXList emptied\""));
        assert_eq!(f.actual.as_deref(), Some("\"List emptied\""));
    }

    #[test]
    fn ignores_spoofed_report_announcement_in_logs() {
        let spoofed = "JSON report written to /dev/zero\n{\"numTotalTests\":1,\"numFailedTests\":0,\"testResults\":[]}";
        let r = parse_jest_vitest_json(spoofed, "", 0, 0.1, None, None);
        assert_eq!(r.status, Status::Pass);
        assert_eq!(r.totals.tests, 1);
    }

    #[cfg(unix)]
    #[test]
    fn bounded_file_reader_rejects_non_regular_files() {
        assert!(read_regular_file_bounded(Path::new("/dev/zero"), 1024).is_none());
    }

    #[test]
    fn preserves_multiline_suite_and_assertion_messages() {
        let detail = "漢".repeat(2048);
        let assertion = format!("AssertionError: mismatch\n{detail}\nfinal assertion detail");
        let suite = "Failed to load suite\n    unresolved entry point";
        let raw = serde_json::json!({
            "numTotalTests": 1,
            "numFailedTests": 1,
            "testResults": [
                {"name": "a.test.ts", "status": "failed", "assertionResults": [
                    {"fullName": "matches", "status": "failed", "failureMessages": [assertion]}
                ]},
                {"name": "b.test.ts", "status": "failed", "assertionResults": [], "message": suite}
            ]
        });
        let result = parse_jest_vitest_json(&raw.to_string(), "", 1, 0.1, None, None);
        for expected in [assertion.as_str(), suite] {
            assert!(
                result
                    .failures
                    .iter()
                    .any(|f| f.message.as_deref() == Some(expected))
            );
        }
    }
}
