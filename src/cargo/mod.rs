pub mod compiler;
pub mod extra;
pub mod test_out;

use crate::cargo::compiler::{CompilerDiagnostics, extract_stderr_error};
use crate::cargo::extra::{run_cargo_deny_check, run_cargo_fmt_check, run_cargo_nextest};
use crate::cargo::test_out::parse_libtest_output;
use crate::schema::{
    CheckReport, CheckTotals, Diagnostic, Status, TestReport, TestTotals, to_json,
};
use crate::util::{has_help_flag, spawn_or_emit_fail};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CargoMode {
    Check,
    Test,
    FmtCheck,
    DenyCheck,
    NextestRun,
}

/// Inspects `cargo` arguments to determine whether `shk` should shrink this invocation.
/// Returns `None` when the command should pass through untouched (e.g., plain `cargo fmt`, `--help`).
pub fn detect_cargo_mode(args: &[String]) -> Option<(CargoMode, usize)> {
    if has_help_flag(args) {
        return None;
    }
    // Find subcommand index, skipping an optional `+toolchain` prefix.
    let sub_idx = args
        .first()
        .map(|a| if a.starts_with('+') { 1 } else { 0 })?;
    let sub = args.get(sub_idx)?.as_str();
    let rest = &args[sub_idx + 1..];
    let mode = match sub {
        "check" | "c" | "build" | "b" | "clippy" | "doc" => CargoMode::Check,
        "test" | "t" => CargoMode::Test,
        "fmt" => {
            if rest.iter().any(|a| a == "--check")
                && !rest.iter().any(|a| a == "--files-with-diff" || a == "-l")
            {
                CargoMode::FmtCheck
            } else {
                return None;
            }
        }
        "deny" => {
            if rest.iter().any(|a| a == "check")
                && !rest
                    .iter()
                    .any(|a| a == "--format" || a.starts_with("--format=") || a == "-f")
            {
                CargoMode::DenyCheck
            } else {
                return None;
            }
        }
        "nextest" => {
            if rest.iter().any(|a| a == "run")
                && !rest
                    .iter()
                    .any(|a| a == "--message-format" || a.starts_with("--message-format="))
            {
                CargoMode::NextestRun
            } else {
                return None;
            }
        }
        _ => return None,
    };
    Some((mode, sub_idx))
}

/// Injects `--message-format=json` right after the cargo subcommand unless already provided
/// before `--`.
pub fn build_cargo_args(args: &[String], sub_idx: usize) -> Vec<String> {
    let double_dash = args.iter().position(|a| a == "--").unwrap_or(args.len());
    let has_message_format = args[..double_dash]
        .iter()
        .any(|a| a == "--message-format" || a.starts_with("--message-format="));

    let mut out = Vec::with_capacity(args.len() + 1);
    for (i, arg) in args.iter().enumerate() {
        out.push(arg.clone());
        if i == sub_idx && !has_message_format {
            out.push("--message-format=json".to_string());
        }
    }
    out
}

pub fn run_cargo(
    cargo_bin: &str,
    env_vars: &[(String, String)],
    args: &[String],
    mode: CargoMode,
    sub_idx: usize,
    pretty: bool,
) -> i32 {
    match mode {
        CargoMode::FmtCheck => return run_cargo_fmt_check(cargo_bin, env_vars, args, pretty),
        CargoMode::DenyCheck => {
            return run_cargo_deny_check(cargo_bin, env_vars, args, sub_idx, pretty);
        }
        CargoMode::NextestRun => return run_cargo_nextest(cargo_bin, env_vars, args, pretty),
        CargoMode::Check | CargoMode::Test => {}
    }

    let cargo_args = build_cargo_args(args, sub_idx);
    let Ok(captured) = spawn_or_emit_fail(cargo_bin, env_vars, &cargo_args, pretty, |msg| {
        CheckReport::fail_single(msg, 0.0)
    }) else {
        return 127;
    };

    let duration_s = captured.duration_s;
    let exit_code = captured.exit_code;
    let stdout = captured.stdout;
    let stderr = captured.stderr;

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
                let msg = extract_stderr_error(&stderr)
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
            println!("{}", to_json(&report, pretty));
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
                println!("{}", to_json(&report, pretty));
                return exit_code;
            }

            // Cargo failed before compilation/tests (e.g. bad manifest or invalid flag)
            if exit_code != 0 && !test_summary.saw_summary && test_summary.failures.is_empty() {
                let msg = extract_stderr_error(&stderr)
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
                println!("{}", to_json(&report, pretty));
                return exit_code;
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
            println!("{}", to_json(&report, pretty));
        }
        CargoMode::FmtCheck | CargoMode::DenyCheck | CargoMode::NextestRun => unreachable!(),
    }

    exit_code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn injects_message_format_after_subcommand() {
        let args: Vec<String> = ["test", "--lib", "--", "--nocapture"]
            .into_iter()
            .map(String::from)
            .collect();
        let (mode, idx) = detect_cargo_mode(&args).unwrap();
        assert_eq!(mode, CargoMode::Test);
        assert_eq!(idx, 0);
        assert_eq!(
            build_cargo_args(&args, idx),
            vec![
                "test",
                "--message-format=json",
                "--lib",
                "--",
                "--nocapture"
            ]
        );
    }

    #[test]
    fn supports_toolchain_prefix_and_skips_help() {
        let args: Vec<String> = ["+nightly", "clippy", "--all-targets"]
            .into_iter()
            .map(String::from)
            .collect();
        let (mode, idx) = detect_cargo_mode(&args).unwrap();
        assert_eq!(mode, CargoMode::Check);
        assert_eq!(idx, 1);

        let help: Vec<String> = ["test", "--help"].into_iter().map(String::from).collect();
        assert!(detect_cargo_mode(&help).is_none());
    }
}
