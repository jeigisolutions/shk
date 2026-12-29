pub(crate) mod command;

pub mod compiler;
mod extra;
pub use extra::FmtReport;
pub mod test_out;

use crate::contracts::captured::CapturedOutput;
use crate::contracts::schema::{
    CheckReport, CheckTotals, Diagnostic, Status, TestReport, TestTotals,
};
use crate::tools::cargo::compiler::{CompilerDiagnostics, extract_stderr_error};
use crate::tools::cargo::test_out::parse_libtest_output;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CargoMode {
    Check,
    Test,
    FmtCheck,
    DenyCheck,
    NextestRun,
}

pub enum Report {
    Check(CheckReport),
    Tests(TestReport),
    TestsWithFallback(TestReport, String),
    Format(FmtReport),
}

pub fn extract(captured: &CapturedOutput, mode: CargoMode) -> Report {
    match mode {
        CargoMode::FmtCheck => return Report::Format(extra::extract_fmt(captured)),
        CargoMode::DenyCheck => return Report::Check(extra::extract_deny(captured)),
        CargoMode::NextestRun => return Report::Tests(extra::extract_nextest(captured)),
        CargoMode::Check | CargoMode::Test => {}
    }
    let duration_s = captured.duration_s;
    let exit_code = captured.exit_code;
    let stdout = &captured.stdout;
    let stderr = &captured.stderr;

    let mut compiler = CompilerDiagnostics::default();
    let mut non_json_lines = Vec::new();

    for line in stdout.lines() {
        if !compiler.ingest_json_line(line) {
            non_json_lines.push(line.to_string());
        }
    }

    match mode {
        CargoMode::Check => {
            if exit_code != 0 && compiler.errors.is_empty() {
                let msg = extract_stderr_error(stderr)
                    .unwrap_or_else(|| format!("cargo exited with code {exit_code}"));
                compiler.errors.push(Diagnostic {
                    code: None,
                    file: None,
                    line: None,
                    msg,
                    label: None,
                    help: None,
                    suggestion: None,
                });
            }

            let status = if exit_code == 0 && compiler.errors.is_empty() {
                Status::Pass
            } else {
                Status::Fail
            };

            let grouped_warnings = compiler.grouped_warnings();
            let report = CheckReport {
                status,
                phase: None,
                totals: CheckTotals {
                    errors: compiler.errors.len(),
                    warnings: compiler.warnings.len(),
                    duration_s,
                },
                errors: compiler.errors,
                warnings: grouped_warnings,
            };
            Report::Check(report)
        }
        CargoMode::Test => {
            let test_summary = parse_libtest_output(&non_json_lines);

            // Compile failure before tests ran
            if !compiler.errors.is_empty() && !test_summary.saw_summary {
                let report = CheckReport {
                    status: Status::Fail,
                    phase: Some("compile"),
                    totals: CheckTotals {
                        errors: compiler.errors.len(),
                        warnings: compiler.warnings.len(),
                        duration_s,
                    },
                    warnings: compiler.grouped_warnings(),
                    errors: compiler.errors,
                };
                return Report::Check(report);
            }

            // Cargo failed before compilation/tests (e.g. bad manifest or invalid flag)
            if exit_code != 0 && !test_summary.saw_summary && test_summary.failures.is_empty() {
                let msg = extract_stderr_error(stderr)
                    .unwrap_or_else(|| format!("cargo test exited with code {exit_code}"));
                let report = CheckReport {
                    status: Status::Fail,
                    phase: Some("compile"),
                    totals: CheckTotals {
                        errors: 1,
                        warnings: compiler.warnings.len(),
                        duration_s,
                    },
                    errors: vec![Diagnostic {
                        code: None,
                        file: None,
                        line: None,
                        msg,
                        label: None,
                        help: None,
                        suggestion: None,
                    }],
                    warnings: compiler.grouped_warnings(),
                };
                return Report::Check(report);
            }

            let total_tests = test_summary.passed + test_summary.failed + test_summary.ignored;
            let status = if exit_code == 0 && test_summary.failed == 0 {
                Status::Pass
            } else {
                Status::Fail
            };

            let report = TestReport {
                status,
                totals: TestTotals {
                    tests: total_tests,
                    failed: test_summary.failed,
                    ignored: test_summary.ignored,
                    warnings: compiler.warnings.len(),
                    duration_s,
                    ..TestTotals::default()
                },
                failures: test_summary.failures,
            };
            if report.status == Status::Fail
                && !report.failures.is_empty()
                && !non_json_lines.is_empty()
            {
                let mut fallback = non_json_lines.join("\n");
                fallback.push('\n');
                Report::TestsWithFallback(report, fallback)
            } else {
                Report::Tests(report)
            }
        }
        CargoMode::FmtCheck | CargoMode::DenyCheck | CargoMode::NextestRun => unreachable!(),
    }
}
