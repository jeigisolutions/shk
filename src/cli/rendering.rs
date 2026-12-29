//! The only output boundary for captured commands.
use crate::contracts::captured::ExecutionResult;
use crate::contracts::schema::{CheckReport, Outcome, Status, TestFailure, TestReport, is_zero};
use serde::Serialize;
use std::borrow::Cow;

fn to_json<T: Serialize>(value: &T, pretty: bool) -> String {
    if pretty {
        serde_json::to_string_pretty(value).expect("serialize report")
    } else {
        serde_json::to_string(value).expect("serialize report")
    }
}

/// Counts are disjoint. A warning does not reduce the passed count.
#[derive(Serialize)]
struct PassingTests {
    passed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    ignored: usize,
    #[serde(skip_serializing_if = "is_zero")]
    skipped: usize,
    #[serde(skip_serializing_if = "is_zero")]
    todo: usize,
    #[serde(skip_serializing_if = "is_zero")]
    xfailed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    xpassed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    warnings: usize,
}

/// A failed invocation already communicates its status through the exit code.
#[derive(Serialize)]
struct PytestFailureReport {
    tests: usize,
    #[serde(skip_serializing_if = "is_zero")]
    failed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    errors: usize,
    #[serde(skip_serializing_if = "is_zero")]
    skipped: usize,
    #[serde(skip_serializing_if = "is_zero")]
    xfailed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    xpassed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    warnings: usize,
    failures: Vec<TestFailure>,
}

impl From<TestReport> for PytestFailureReport {
    fn from(report: TestReport) -> Self {
        let mut failures = report.failures;
        for failure in &mut failures {
            // A helper or fixture can fail outside the test's own source file.
            let node_file = failure.test.split("::").next();
            if failure.file.as_deref() == node_file {
                failure.file = None;
            }
        }
        let totals = report.totals;
        Self {
            tests: totals.tests,
            failed: totals.failed,
            errors: totals.errors,
            skipped: totals.skipped,
            xfailed: totals.xfailed,
            xpassed: totals.xpassed,
            warnings: totals.warnings,
            failures,
        }
    }
}

fn check(report: &CheckReport, pretty: bool) -> String {
    let clean = report.status == Status::Pass
        && report.totals.errors == 0
        && report.totals.warnings == 0
        && report.errors.is_empty()
        && report.warnings.is_empty();
    if clean && !pretty {
        "OK".to_owned()
    } else {
        to_json(report, pretty)
    }
}

fn tests(report: &TestReport, pretty: bool) -> String {
    let t = &report.totals;
    if pretty
        || report.status != Status::Pass
        || !report.failures.is_empty()
        || t.failed != 0
        || t.errors != 0
    {
        return to_json(report, pretty);
    }
    let passed = [t.ignored, t.skipped, t.todo, t.xfailed, t.xpassed]
        .into_iter()
        .try_fold(t.tests, usize::checked_sub);
    let Some(passed) = passed else {
        // Inconsistent upstream totals cannot establish a passed count.
        return to_json(report, false);
    };
    to_json(
        &PassingTests {
            passed,
            ignored: t.ignored,
            skipped: t.skipped,
            todo: t.todo,
            xfailed: t.xfailed,
            xpassed: t.xpassed,
            warnings: t.warnings,
        },
        false,
    )
}

#[derive(Serialize)]
struct CommandError {
    status: Status,
    msg: String,
}

struct Output<'a> {
    stdout: Cow<'a, str>,
    stderr: Cow<'a, str>,
    code: i32,
}

pub fn render<T: Serialize>(execution: &ExecutionResult, result: Outcome<T>, pretty: bool) -> i32 {
    let output = present(execution, result, pretty);
    print!("{}", output.stdout);
    eprint!("{}", output.stderr);
    output.code
}

fn present<T: Serialize>(
    execution: &ExecutionResult,
    result: Outcome<T>,
    pretty: bool,
) -> Output<'_> {
    let (code, stdout, stderr, duration_s) = match execution {
        ExecutionResult::Native(code) => (*code, "", "", 0.0),
        ExecutionResult::SpawnError(_) => (127, "", "", 0.0),
        ExecutionResult::Captured { output, .. } => (
            output.exit_code,
            output.stdout.as_str(),
            output.stderr.as_str(),
            output.duration_s,
        ),
    };
    let native = || Output {
        stdout: stdout.into(),
        stderr: stderr.into(),
        code,
    };
    let mut output = Output {
        stdout: "".into(),
        stderr: "".into(),
        code,
    };
    let mut text = match result {
        Outcome::Native => return native(),
        Outcome::Check(report) => check(&report, pretty),
        Outcome::Tests(report) => tests(&report, pretty),
        Outcome::TestsWithFallback {
            report,
            fallback_stdout,
        } => {
            let text = tests(&report, pretty);
            if !pretty && report.status == Status::Fail && !fallback_stdout.is_empty() {
                let fallback = fallback_with_warnings(fallback_stdout, report.totals.warnings);
                if text.len() + 1 > fallback.len() {
                    output.stdout = fallback.into();
                    return output;
                }
            }
            text
        }
        Outcome::Pytest(report) if report.status == Status::Pass => tests(&report, pretty),
        Outcome::Pytest(report) => to_json(&PytestFailureReport::from(report), pretty),
        Outcome::CleanBuild | Outcome::CleanLint => {
            if matches!(result, Outcome::CleanLint) {
                output.stderr = stderr.into();
            }
            if !pretty {
                return output;
            }
            to_json(&CheckReport::pass_empty(duration_s), true)
        }
        Outcome::CleanFormat(_) if !pretty => return native(),
        Outcome::CleanFormat(report) | Outcome::Report(report) => to_json(&report, pretty),
        Outcome::Candidate {
            report,
            includes_stderr,
        } => {
            let text = to_json(&report, pretty);
            if !includes_stderr {
                output.stderr = stderr.into();
            }
            if !worthwhile(
                stdout.len() + stderr.len(),
                text.len() + 1 + output.stderr.len(),
            ) {
                return native();
            }
            text
        }
        Outcome::CommandError(msg) => {
            if code == 0 {
                output.code = 1;
            }
            to_json(
                &CommandError {
                    status: Status::Fail,
                    msg,
                },
                pretty,
            )
        }
        Outcome::SpawnError(msg) => {
            output.stderr = format!("shk: {msg}\n").into();
            return output;
        }
    };
    text.push('\n');
    output.stdout = text.into();
    output
}

// Measure exactly what will be written, including the final newline and pretty printing.
fn worthwhile(native: usize, grouped: usize) -> bool {
    native > 0 && grouped <= native - native.div_ceil(5)
}

fn fallback_with_warnings(mut fallback: String, warnings: usize) -> String {
    if warnings > 0 {
        if !fallback.ends_with('\n') {
            fallback.push('\n');
        }
        let noun = if warnings == 1 { "warning" } else { "warnings" };
        fallback.push_str(&format!("warning: {warnings} compiler {noun}\n"));
    }
    fallback
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_gate_accounts_for_stderr_exactly_once() {
        let execution = ExecutionResult::Captured {
            output: crate::contracts::captured::CapturedOutput {
                exit_code: 2,
                stdout: "abc".into(),
                stderr: "1234567".into(),
                duration_s: 0.0,
            },
            args: vec![],
            report: None,
            reports: vec![],
        };
        let candidate = |includes_stderr| Outcome::Candidate {
            report: "12345",
            includes_stderr,
        };
        let native = present(&execution, candidate(false), false);
        assert_eq!(native.stdout, "abc");
        assert_eq!(native.stderr, "1234567");
        let grouped = present(&execution, candidate(true), false);
        assert_eq!(grouped.stdout, "\"12345\"\n");
        assert_eq!(grouped.stderr, "");
        assert_eq!(grouped.code, 2);
    }

    #[test]
    fn inconsistent_counts_preserve_the_original_report() {
        let mut report = TestReport {
            status: Status::Pass,
            totals: Default::default(),
            failures: vec![],
        };
        report.totals.skipped = 1;
        assert_eq!(tests(&report, false), to_json(&report, false));
    }

    #[test]
    fn malformed_success_is_an_error_and_nonzero_codes_survive() {
        for (code, expected) in [(0, 1), (8, 8)] {
            let output = ExecutionResult::Captured {
                output: crate::contracts::captured::CapturedOutput {
                    exit_code: code,
                    stdout: String::new(),
                    stderr: String::new(),
                    duration_s: 0.0,
                },
                args: vec![],
                report: None,
                reports: vec![],
            };
            let result = present(
                &output,
                Outcome::<()>::CommandError("invalid".into()),
                false,
            );
            assert_eq!(result.code, expected);
            assert_eq!(result.stdout, "{\"status\":\"fail\",\"msg\":\"invalid\"}\n");
        }
    }

    #[test]
    fn savings_include_the_newline_and_round_up() {
        assert!(worthwhile(100, 80));
        assert!(!worthwhile(100, 81));
        assert!(!worthwhile(101, 81));
        assert!(!worthwhile(0, 0));
    }

    #[test]
    fn failing_test_falls_back_to_clean_output_and_preserves_warnings() {
        let quoted_blob =
            r#"[Fact { relation: "able", values: [Text("a"), Text("b")] }]"#.repeat(80);
        let fallback = format!(
            "---- big_test stdout ----\nassertion `left == right` failed\n  left: {quoted_blob}\n right: []\ntest result: FAILED. 0 passed; 1 failed; 0 ignored\n"
        );
        let execution = ExecutionResult::Captured {
            output: crate::contracts::captured::CapturedOutput {
                exit_code: 101,
                stdout: String::new(),
                stderr: String::new(),
                duration_s: 0.1,
            },
            args: vec![],
            report: None,
            reports: vec![],
        };
        for (warnings, suffix) in [
            (0, ""),
            (1, "warning: 1 compiler warning\n"),
            (3, "warning: 3 compiler warnings\n"),
        ] {
            let report = TestReport {
                status: Status::Fail,
                totals: crate::contracts::schema::TestTotals {
                    tests: 1,
                    failed: 1,
                    warnings,
                    ..Default::default()
                },
                failures: vec![TestFailure {
                    test: "big_test".into(),
                    file: Some("tests/acquisition.rs".into()),
                    line: Some(471),
                    assertion: Some("assertion `left == right` failed".into()),
                    actual: Some(quoted_blob.clone()),
                    expected: Some("[]".into()),
                    message: None,
                    output: None,
                }],
            };
            let compact = present(
                &execution,
                Outcome::<()>::TestsWithFallback {
                    report: report.clone(),
                    fallback_stdout: fallback.clone(),
                },
                false,
            );
            assert_eq!(compact.stdout, format!("{fallback}{suffix}"));
            assert_eq!(compact.code, 101);

            let pretty = present(
                &execution,
                Outcome::<()>::TestsWithFallback {
                    report,
                    fallback_stdout: fallback.clone(),
                },
                true,
            );
            assert!(pretty.stdout.starts_with("{\n  \"status\": \"fail\","));
        }
    }
}
