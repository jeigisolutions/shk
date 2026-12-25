pub mod parser;

use serde::Serialize;

use crate::python::pytest::parser::parse_pytest_output;
use crate::schema::{Status, TestFailure, TestReport, TestTotals, is_zero};
use crate::util::{
    emit_json, fallback_error_msg, has_help_or_version, spawn_or_emit_fail, unwrap_python_runner,
};

/// Detects whether `(program, args)` invokes pytest directly or via `python -m pytest`
/// or `uv run [flags...] pytest`. Returns the index in `args` right after the `pytest`
/// token (where pytest flags can be safely inserted), or `None` for pass-through.
pub fn detect_pytest_insert_idx(program: &str, args: &[String]) -> Option<usize> {
    let (_, insert_idx) = unwrap_python_runner(program, args, &["pytest"])?;

    let pytest_args = &args[insert_idx..];
    if has_help_or_version(pytest_args)
        || pytest_args
            .iter()
            .any(|a| matches!(a.as_str(), "--collect-only" | "--co" | "--fixtures"))
    {
        return None;
    }

    Some(insert_idx)
}

fn build_pytest_args(args: &[String], insert_idx: usize) -> Vec<String> {
    let pytest_args = &args[insert_idx..];
    let has_tb = pytest_args
        .iter()
        .any(|a| a == "--tb" || a.starts_with("--tb="));
    let has_r = pytest_args
        .iter()
        .any(|a| a == "-r" || (a.starts_with("-r") && a.len() > 2 && !a.starts_with("--")));
    let has_color = pytest_args.iter().any(|a| a.starts_with("--color"));
    let has_no_header = pytest_args.iter().any(|a| a == "--no-header");

    let mut out = Vec::with_capacity(args.len() + 5);
    out.extend_from_slice(&args[..insert_idx]);
    if !has_tb {
        out.push("--tb=short".to_string());
    }
    // With --tb=no pytest omits phase headings. Its progress counter still
    // records each test once, including when both the call and teardown fail.
    if pytest_args.iter().any(|a| a == "--tb=no")
        || pytest_args.windows(2).any(|args| args == ["--tb", "no"])
    {
        out.push("-o".to_string());
        out.push("console_output_style=count".to_string());
    }
    if !has_r {
        out.push("-r".to_string());
        out.push("fE".to_string());
    }
    if !has_no_header {
        out.push("--no-header".to_string());
    }
    if !has_color {
        out.push("--color=no".to_string());
    }
    out.extend_from_slice(pytest_args);
    out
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

pub fn run_pytest(
    program: &str,
    env_vars: &[(String, String)],
    args: &[String],
    insert_idx: usize,
    pretty: bool,
) -> i32 {
    let full_args = build_pytest_args(args, insert_idx);
    let Ok(captured) = spawn_or_emit_fail(program, env_vars, &full_args, pretty, |msg| {
        PytestFailureReport::from(TestReport::fail_single("pytest", msg, 0.0))
    }) else {
        return 127;
    };

    let mut parsed = parse_pytest_output(&captured.stdout, &captured.stderr);

    if captured.exit_code != 0
        && parsed.failures.is_empty()
        && parsed.failed == 0
        && parsed.errors == 0
    {
        let msg = fallback_error_msg(
            &captured.stderr,
            &captured.stdout,
            format!("pytest exited with code {}", captured.exit_code),
        );
        parsed.errors = 1;
        parsed.failures.push(TestFailure {
            test: "pytest".to_string(),
            file: None,
            line: None,
            assertion: None,
            actual: None,
            expected: None,
            message: Some(msg),
            output: None,
        });
    }

    // A teardown error belongs to a test already counted by its call or setup.
    let total_tests = parsed.passed
        + parsed.failed
        + parsed.errors.saturating_sub(parsed.teardown_errors)
        + parsed.skipped
        + parsed.xfailed
        + parsed.xpassed;
    let status = if captured.exit_code == 0 && parsed.failed == 0 && parsed.errors == 0 {
        Status::Pass
    } else {
        Status::Fail
    };

    let report = TestReport {
        status,
        totals: TestTotals {
            tests: total_tests,
            failed: parsed.failed,
            errors: parsed.errors,
            xfailed: parsed.xfailed,
            xpassed: parsed.xpassed,
            skipped: parsed.skipped,
            warnings: parsed.warnings,
            duration_s: parsed.duration_s.unwrap_or(captured.duration_s),
            ..TestTotals::default()
        },
        failures: parsed.failures,
    };
    match status {
        Status::Pass => report.emit(pretty),
        Status::Fail => emit_json(&PytestFailureReport::from(report), pretty),
    }

    captured.exit_code
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::str_vec;

    #[test]
    fn inserts_pytest_options_after_the_module_and_before_test_paths() {
        for command in [
            "uv run --no-group dev pytest tests",
            "uv run --with-editable . python -X dev -m pytest tests",
            "poetry run python3 -B -m pytest tests",
            "pipenv run pytest tests",
            "uvx --from pytest pytest tests",
        ] {
            let mut words = command.split_whitespace();
            let program = words.next().unwrap();
            let args: Vec<String> = words.map(String::from).collect();
            let idx = detect_pytest_insert_idx(program, &args).unwrap();
            let actual = build_pytest_args(&args, idx);
            assert_eq!(&actual[..idx], &args[..args.len() - 1], "{command}");
            assert_eq!(actual[idx], "--tb=short");
            assert_eq!(actual.last().unwrap(), "tests");
        }
    }

    #[test]
    fn detects_pytest_python_and_uv_invocations() {
        assert_eq!(
            detect_pytest_insert_idx("pytest", &str_vec(&["tests/"])),
            Some(0)
        );
        assert_eq!(
            detect_pytest_insert_idx("/repo/.venv/bin/pytest", &str_vec(&["-q"])),
            Some(0)
        );
        assert_eq!(
            detect_pytest_insert_idx("python3", &str_vec(&["-m", "pytest", "tests/"])),
            Some(2)
        );
        assert_eq!(
            detect_pytest_insert_idx(
                "uv",
                &str_vec(&[
                    "run",
                    "--no-project",
                    "--python",
                    "3.12",
                    "pytest",
                    "tests/"
                ])
            ),
            Some(5)
        );
        assert_eq!(
            detect_pytest_insert_idx("uv", &str_vec(&["run", "python", "-m", "pytest"])),
            Some(4)
        );
    }

    #[test]
    fn skips_non_pytest_and_help() {
        assert!(detect_pytest_insert_idx("pytest", &str_vec(&["--help"])).is_none());
        assert!(detect_pytest_insert_idx("pytest", &str_vec(&["--collect-only"])).is_none());
        assert!(detect_pytest_insert_idx("uv", &str_vec(&["run", "ruff", "check"])).is_none());
        assert!(detect_pytest_insert_idx("python3", &str_vec(&["script.py"])).is_none());
    }
}
