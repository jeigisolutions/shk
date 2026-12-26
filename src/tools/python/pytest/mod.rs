pub mod parser;

use crate::extraction::diagnostics::unparsed_diagnostic;

use crate::contracts::schema::{Status, TestFailure, TestReport, TestTotals};
use crate::tools::python::pytest::parser::parse_pytest_output;

pub fn extract(captured: &crate::contracts::captured::CapturedOutput) -> TestReport {
    let mut parsed = parse_pytest_output(&captured.stdout, &captured.stderr);

    if captured.exit_code != 0
        && parsed.failures.is_empty()
        && parsed.failed == 0
        && parsed.errors == 0
    {
        let msg = unparsed_diagnostic(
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

    TestReport {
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extraction_keeps_the_file_even_when_the_node_id_includes_it() {
        let out = crate::contracts::captured::CapturedOutput {
            exit_code: 1,
            stdout: "================ FAILURES ================\n\
            ____________ test_id ____________\n\
            test_id.py:3: in test_id\n    assert 0\nE   assert 0\n\
            ================ short test summary info ================\n\
            FAILED test_id.py::test_id - assert 0\n1 failed in 0.02s"
                .into(),
            stderr: String::new(),
            duration_s: 1.0,
        };
        let report = extract(&out);
        assert_eq!(report.status, Status::Fail);
        assert_eq!(report.totals.duration_s, 0.02);
        let failure = &report.failures[0];
        assert_eq!(failure.test, "test_id.py::test_id");
        assert_eq!(failure.file.as_deref(), Some("test_id.py"));
        assert_eq!(failure.line, Some(3));
    }
}
