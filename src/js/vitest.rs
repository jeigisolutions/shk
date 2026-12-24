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
                failures.push(extract_failure(
                    test_name,
                    file.clone(),
                    a.location,
                    &a.failure_messages,
                    cwd,
                ));
            }

            // Suite failed to load/compile (syntax error, missing import) before running assertions
            if suite.status == "failed"
                && !suite_had_assertion_failure
                && !suite.message.trim().is_empty()
            {
                suite_errors += 1;
                failures.push(extract_failure(
                    file.clone().unwrap_or_else(|| "suite".to_string()),
                    file,
                    None,
                    &[suite.message],
                    cwd,
                ));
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

/// A V8 frame has a source location, optionally wrapped in a function call.
fn stack_location(line: &str) -> Option<(&str, u32)> {
    let frame = line.trim().strip_prefix("at ")?;
    let source = frame
        .strip_suffix(')')
        .and_then(|call| call.split_once(" (").map(|(_, path)| path))
        .unwrap_or(frame);
    let source = source.strip_prefix("async ").unwrap_or(source);
    let (path_line, column) = source.rsplit_once(':')?;
    column.parse::<u32>().ok()?;
    let (path, line) = path_line.rsplit_once(':')?;
    Some((
        path.strip_prefix("file://").unwrap_or(path),
        line.parse().ok()?,
    ))
}

fn runner_frame(path: &str) -> bool {
    let path = path.replace('\\', "/");
    let Some((_, module)) = path.rsplit_once("/node_modules/") else {
        return false;
    };
    [
        "jest-circus/",
        "jest-runner/",
        "jest-jasmine2/",
        "@jest/core/",
        "@vitest/runner/",
        "vitest/dist/",
    ]
    .iter()
    .any(|prefix| module.starts_with(prefix))
}

/// Only promote an adjacent pair of complete values at the end of the diagnostic.
/// Multiline comparisons and diffs stay intact in the message.
fn comparison(lines: &[&str]) -> Option<(String, String)> {
    let [.., expected, actual] = lines else {
        return None;
    };
    let expected = expected.trim().strip_prefix("Expected:")?.trim();
    let actual = actual.trim();
    let actual = actual
        .strip_prefix("Received:")
        .or_else(|| actual.strip_prefix("Actual:"))?
        .trim();
    if expected.is_empty() || actual.is_empty() {
        return None;
    }
    Some((expected.to_owned(), actual.to_owned()))
}

fn extract_failure(
    test: String,
    file: Option<String>,
    location: Option<Location>,
    messages: &[String],
    cwd: Option<&Path>,
) -> TestFailure {
    let mut result = TestFailure {
        test,
        file,
        line: None,
        actual: None,
        expected: None,
        assertion: None,
        message: None,
        output: None,
    };
    let mut retained = Vec::new();
    for message in messages {
        let clean = strip_ansi(message);
        let mut lines: Vec<_> = clean.trim_end().lines().collect();
        // Inspect only the stack suffix. Paths in a diff or arbitrary message are data.
        let start = lines
            .iter()
            .rposition(|line| !line.trim_start().starts_with("at "))
            .map_or(0, |i| i + 1);
        let stack = lines.split_off(start);
        while lines.last().is_some_and(|s| s.trim().is_empty()) {
            lines.pop();
        }
        if messages.len() == 1
            && let Some((expected, actual)) = comparison(&lines)
        {
            result.expected = Some(expected);
            result.actual = Some(actual);
            lines.truncate(lines.len() - 2);
        }
        let has_runner = stack
            .iter()
            .filter_map(|line| stack_location(line))
            .any(|(path, _)| runner_frame(path));
        for frame in stack {
            if let Some((path, line)) = stack_location(frame) {
                if runner_frame(path) || (has_runner && path.starts_with("node:internal/")) {
                    continue;
                }
                if result.line.is_none() && result.file.as_deref() == Some(&relativize(path, cwd)) {
                    result.line = Some(line);
                    continue;
                }
            } else if has_runner && frame.trim() == "at new Promise (<anonymous>)" {
                continue;
            }
            lines.push(frame);
        }
        let text = lines.join("\n");
        if !text.trim().is_empty() {
            retained.push(text.trim_end().to_owned());
        } else if result.expected.is_none() && !clean.trim().is_empty() {
            retained.push(clean);
        }
    }
    result.line = result.line.or_else(|| location.and_then(|loc| loc.line));
    result.message = (!retained.is_empty()).then(|| retained.join("\n"));
    result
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

    fn failure(message: &str) -> TestFailure {
        let report = serde_json::json!({"numFailedTests": 1, "testResults": [{
            "name": "/repo/cart.test.ts", "assertionResults": [{
                "fullName": "cart", "status": "failed", "location":{"line":1},
                "failureMessages": [message]
            }]
        }]});
        parse_jest_vitest_json(
            &report.to_string(),
            "",
            1,
            0.1,
            Some(Path::new("/repo")),
            None,
        )
        .failures
        .remove(0)
    }

    #[test]
    fn jest_emits_values_and_failure_site_once() {
        let result = failure(
            "Error: expect(received).toBe(expected)\n\nExpected: 42\nReceived: 41\n    at Object.toBe (/repo/cart.test.ts:14:5)\n    at fn (/repo/node_modules/jest-circus/build/run.js:2:8)\n    at new Promise (<anonymous>)\n    at run (/repo/node_modules/jest-runner/run.js:8:3)",
        );
        assert_eq!(result.line, Some(14));
        assert_eq!(result.expected.as_deref(), Some("42"));
        assert_eq!(result.actual.as_deref(), Some("41"));
        assert_eq!(
            result.message.as_deref(),
            Some("Error: expect(received).toBe(expected)")
        );
    }

    #[test]
    fn vitest_keeps_helpers_and_unknown_dependencies_but_skips_runner_frames() {
        let result = failure(
            "AssertionError: expected 4 to be 5\n    at file:///repo/node_modules/@vitest/runner/dist/index.js:2:4\n    at /repo/helper.ts:6:2\n    at /repo/cart.test.ts:27:3\n    at processTicksAndRejections (node:internal/process/task_queues:104:5)\n    at /repo/node_modules/app/index.js:33:1",
        );
        assert_eq!(result.line, Some(27));
        assert_eq!(
            result.message.as_deref(),
            Some(
                "AssertionError: expected 4 to be 5\n    at /repo/helper.ts:6:2\n    at /repo/node_modules/app/index.js:33:1"
            )
        );
    }

    #[test]
    fn keeps_multiline_diffs_and_never_uses_a_helper_line_for_the_suite() {
        let message = "Error: diff\nExpected: Object {\n  value: 42\n}\nReceived: Object {\n  value: 41\n}\n    at /repo/helper.ts:87:2";
        let result = failure(message);
        assert_eq!(result.line, Some(1));
        assert_eq!(result.message.as_deref(), Some(message));
        assert!(result.expected.is_none() && result.actual.is_none());
    }

    #[test]
    fn keeps_separate_comparisons_and_paths_in_failure_text() {
        let first =
            "Expected: 1\nReceived: 2\n    at /repo/node_modules/jest-circus/build/run.js:2:8";
        let second = "Error: cannot load /repo/node_modules/jest-circus/module.js:2:8\nExpected: 3\nReceived: 4";
        let result = extract_failure(
            "cart".into(),
            None,
            None,
            &[first.into(), second.into()],
            None,
        );
        assert!(result.expected.is_none() && result.actual.is_none());
        assert_eq!(
            result.message.unwrap(),
            format!("Expected: 1\nReceived: 2\n{second}")
        );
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
