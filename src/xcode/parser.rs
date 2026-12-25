use std::collections::HashSet;
use std::path::Path;

use crate::schema::{
    CheckReport, CheckTotals, Diagnostic, Status, TestFailure, TestReport, TestTotals,
};
use crate::util::{fallback_error_msg, group_warnings, relativize};

// SwiftPM reports the same failure at the source, compiler step and build levels.
fn swift_failure_summary(msg: &str) -> bool {
    if matches!(
        msg,
        "Build failed" | "emit-module command failed with exit code 1 (use -v to see invocation)"
    ) {
        return true;
    }
    let Some((arch, tail)) = msg
        .strip_prefix("SwiftCompile normal ")
        .and_then(|s| s.split_once(' '))
    else {
        return false;
    };
    !arch.is_empty()
        && (tail == "failed with a nonzero exit code."
            || tail.starts_with("failed with a nonzero exit code. Command line:"))
}

pub fn parse_xcode_build(
    stdout: &str,
    stderr: &str,
    exit_code: i32,
    duration_s: f64,
    cwd: Option<&Path>,
) -> CheckReport {
    let mut errors = Vec::new();
    let mut seen_errors: HashSet<Diagnostic> = HashSet::new();
    let mut warn_raw: Vec<(Option<String>, String, String, Option<u32>)> = Vec::new();
    let mut seen_warnings: HashSet<(Option<String>, String, String, Option<u32>)> = HashSet::new();

    let all_lines: Vec<&str> = stdout.lines().chain(stderr.lines()).collect();
    let mut i = 0;

    while i < all_lines.len() {
        let trimmed = all_lines[i].trim();

        if let Some((is_err, diag)) = parse_clang_swift_diag(trimmed, cwd) {
            if is_err {
                if seen_errors.insert(diag.clone()) {
                    errors.push(diag);
                }
            } else {
                let key = (
                    diag.code.clone(),
                    diag.msg.clone(),
                    diag.file.clone().unwrap_or_default(),
                    diag.line,
                );
                if seen_warnings.insert(key.clone()) {
                    warn_raw.push(key);
                }
            }
            i += 1;
            continue;
        }

        // Top-level xcodebuild / signing / linker errors
        if let Some(msg) = trimmed
            .strip_prefix("xcodebuild: error: ")
            .or_else(|| trimmed.strip_prefix("error: "))
        {
            let diag = Diagnostic {
                code: None,
                file: None,
                line: None,
                msg: msg.trim().to_string(),
                label: None,
                help: None,
                suggestion: None,
            };
            if seen_errors.insert(diag.clone()) {
                errors.push(diag);
            }
            i += 1;
            continue;
        }

        if trimmed.starts_with("Undefined symbols for architecture ") {
            let mut detail = vec![trimmed];
            let mut j = i + 1;
            while j < all_lines.len() {
                let next = all_lines[j].trim();
                if next.is_empty() || next.starts_with("ld:") {
                    break;
                }
                detail.push(all_lines[j]);
                j += 1;
            }
            let diag = Diagnostic {
                code: Some("ld".to_string()),
                file: None,
                line: None,
                msg: detail.join("\n"),
                label: None,
                help: None,
                suggestion: None,
            };
            if seen_errors.insert(diag.clone()) {
                errors.push(diag);
            }
            i = j;
            continue;
        }

        if let Some(ld_msg) = trimmed.strip_prefix("ld: ")
            && !ld_msg.starts_with("warning:")
        {
            let diag = Diagnostic {
                code: Some("ld".to_string()),
                file: None,
                line: None,
                msg: ld_msg.trim().to_string(),
                label: None,
                help: None,
                suggestion: None,
            };
            if seen_errors.insert(diag.clone()) {
                errors.push(diag);
            }
        }

        i += 1;
    }

    // Wait until both streams are parsed. A summary can precede its diagnostic.
    if errors.iter().any(|e| {
        e.file
            .as_deref()
            .is_some_and(|path| path.ends_with(".swift"))
    }) {
        errors.retain(|e| e.file.is_some() || e.code.is_some() || !swift_failure_summary(&e.msg));
    }

    if exit_code != 0 && errors.is_empty() {
        errors.push(Diagnostic {
            code: None,
            file: None,
            line: None,
            msg: fallback_error_msg(
                stderr,
                stdout,
                format!("xcodebuild exited with code {exit_code}"),
            ),
            label: None,
            help: None,
            suggestion: None,
        });
    }

    let total_warnings = warn_raw.len();
    let warnings = group_warnings(warn_raw);
    let status = if exit_code == 0 && errors.is_empty() {
        Status::Pass
    } else {
        Status::Fail
    };

    CheckReport {
        status,
        phase: None,
        totals: CheckTotals {
            errors: errors.len(),
            warnings: total_warnings,
            duration_s,
        },
        errors,
        warnings,
    }
}

pub enum XcodeTestOutcome {
    CompileFailure(CheckReport),
    TestResult(TestReport),
}

pub fn parse_xcode_test(
    stdout: &str,
    stderr: &str,
    exit_code: i32,
    duration_s: f64,
    cwd: Option<&Path>,
) -> XcodeTestOutcome {
    let mut passed = 0usize;
    let mut skipped = 0usize;
    let mut failed = 0usize;
    let mut failures: Vec<TestFailure> = Vec::new();
    let mut seen_test_names: HashSet<String> = HashSet::new();

    for raw in stdout.lines().chain(stderr.lines()) {
        let t = raw.trim();

        // XCTest case status lines
        if t.starts_with("Test Case '") {
            if t.contains("' passed (") {
                passed += 1;
            } else if t.contains("' skipped (") {
                skipped += 1;
            } else if t.contains("' failed (") {
                failed += 1;
                if let Some(name) = extract_quoted_between(t, "Test Case '", "' failed (")
                    && !seen_test_names.contains(name)
                {
                    seen_test_names.insert(name.to_string());
                    failures.push(TestFailure {
                        test: name.to_string(),
                        file: None,
                        line: None,
                        assertion: None,
                        actual: None,
                        expected: None,
                        message: None,
                        output: None,
                    });
                }
            }
            continue;
        }

        // Swift Testing also prints an aggregate "Test run with ... passed" line.
        if t.starts_with("✔ Test run with ") || t.starts_with("✘ Test run with ") {
            continue;
        }
        if t.starts_with("✳ Test ") && t.contains(" skipped") {
            skipped += 1;
            continue;
        }
        if t.starts_with("✔ Test ") && t.contains(" passed after ") {
            passed += 1;
            continue;
        }
        if t.starts_with("✘ Test ") && t.contains(" failed after ") {
            failed += 1;
            if let Some(name) = extract_quoted_between(t, "✘ Test \"", "\" failed after ")
                && !seen_test_names.contains(name)
            {
                seen_test_names.insert(name.to_string());
                failures.push(TestFailure {
                    test: name.to_string(),
                    file: None,
                    line: None,
                    assertion: None,
                    actual: None,
                    expected: None,
                    message: None,
                    output: None,
                });
            }
            continue;
        }

        // XCTest failure detail line:
        // `/path/MyTests.swift:28: error: -[MyTests testFoo] : XCTAssertEqual failed: ("a") is not equal to ("b")`
        if let Some(tf) = parse_xctest_error_line(t, cwd) {
            if let Some(existing) = failures.iter_mut().find(|f| f.test == tf.test) {
                *existing = tf;
            } else {
                seen_test_names.insert(tf.test.clone());
                failures.push(tf);
            }
        }
    }

    // If no tests ran and exit != 0, it's a build/compile failure!
    if passed == 0 && failed == 0 && failures.is_empty() && exit_code != 0 {
        let mut build_report = parse_xcode_build(stdout, stderr, exit_code, duration_s, cwd);
        build_report.phase = Some("compile");
        return XcodeTestOutcome::CompileFailure(build_report);
    }

    let status = if exit_code == 0 && failed == 0 && failures.is_empty() {
        Status::Pass
    } else {
        Status::Fail
    };

    let total_tests = passed + skipped + failed.max(failures.len());
    XcodeTestOutcome::TestResult(TestReport {
        status,
        totals: TestTotals {
            tests: total_tests,
            skipped,
            failed: failed.max(failures.len()),
            duration_s,
            ..TestTotals::default()
        },
        failures,
    })
}

/// Parses Swift / Clang diagnostics:
///   `/abs/File.swift:42:13: error: msg`
///   `/abs/File.m:18:5: warning: unused variable 'x' [-Wunused-variable]`
///   `/abs/File.swift:42: error: msg`
fn parse_clang_swift_diag(line: &str, cwd: Option<&Path>) -> Option<(bool, Diagnostic)> {
    let (is_err, loc_part, rest) = if let Some((l, r)) = line.split_once(": error: ") {
        (true, l, r)
    } else if let Some((l, r)) = line.split_once(": fatal error: ") {
        (true, l, r)
    } else if let Some((l, r)) = line.split_once(": warning: ") {
        (false, l, r)
    } else {
        return None;
    };

    // Ignore XCTest assertion lines (`-[MyTests testFoo] : ...`) in compiler parser
    if rest.starts_with("-[") {
        return None;
    }

    // Parse `path:line:col` or `path:line`
    let (file_raw, line_num) = parse_file_and_line(loc_part)?;
    if file_raw.contains(' ') && !file_raw.starts_with('/') {
        return None;
    }

    // Extract optional trailing `[-Wflag]` warning code
    let (msg_clean, code) = if !is_err
        && let Some((m, flag)) = rest.rsplit_once(" [-W")
        && let Some(flag_name) = flag.strip_suffix(']')
    {
        (m.trim(), Some(format!("-W{flag_name}")))
    } else {
        (rest.trim(), None)
    };

    Some((
        is_err,
        Diagnostic {
            code,
            file: Some(relativize(file_raw, cwd)),
            line: Some(line_num),
            msg: msg_clean.to_string(),
            label: None,
            help: None,
            suggestion: None,
        },
    ))
}

fn parse_file_and_line(loc: &str) -> Option<(&str, u32)> {
    let (before_last, last) = loc.rsplit_once(':')?;
    let last_num = last.parse::<u32>().ok()?;
    // Could be `file:line:col` (check if before_last also ends in `:line`)
    if let Some((file, line_str)) = before_last.rsplit_once(':')
        && let Ok(line_num) = line_str.parse::<u32>()
        && !file.is_empty()
    {
        return Some((file, line_num));
    }
    if !before_last.is_empty() {
        Some((before_last, last_num))
    } else {
        None
    }
}

fn parse_xctest_error_line(line: &str, cwd: Option<&Path>) -> Option<TestFailure> {
    let (loc, rest) = line.split_once(": error: ")?;
    if !rest.starts_with("-[") {
        return None;
    }
    let (test_name, msg_part) = rest.split_once(" : ")?;
    let (file_raw, line_num) = parse_file_and_line(loc)?;

    let mut actual = None;
    let mut expected = None;
    if let Some(eq_body) = msg_part.strip_prefix("XCTAssertEqual failed: ")
        && let Some((lhs, rhs)) = eq_body.split_once(" is not equal to ")
    {
        actual = Some(
            lhs.trim()
                .trim_start_matches('(')
                .trim_end_matches(')')
                .to_string(),
        );
        expected = Some(
            rhs.trim()
                .trim_start_matches('(')
                .trim_end_matches(')')
                .to_string(),
        );
    }

    Some(TestFailure {
        test: test_name.trim().to_string(),
        file: Some(relativize(file_raw, cwd)),
        line: Some(line_num),
        assertion: None,
        actual,
        expected,
        message: Some(msg_part.trim().to_string()),
        output: None,
    })
}

fn extract_quoted_between<'a>(s: &'a str, prefix: &str, suffix: &str) -> Option<&'a str> {
    let rest = s.strip_prefix(prefix)?;
    let (inner, _) = rest.split_once(suffix)?;
    Some(inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SWIFT_ERROR: &str = "Sources/Probe/Price.swift:1:25: error: cannot convert value of type 'String' to specified type 'Int'";
    const EMIT_MODULE: &str =
        "error: emit-module command failed with exit code 1 (use -v to see invocation)";
    const COMPILE: &str = "error: SwiftCompile normal arm64 failed with a nonzero exit code. Command line:     cd /repo";

    #[test]
    fn swift_build_counts_the_source_error_once_across_toolchains() {
        for summary in [
            EMIT_MODULE.to_owned(),
            format!("{COMPILE}\nerror: Build failed"),
        ] {
            let build = parse_xcode_build(&summary, SWIFT_ERROR, 1, 0.1, None);
            assert_eq!(build.status, Status::Fail);
            assert_eq!(build.totals.errors, 1);
            let d = &build.errors[0];
            assert_eq!(d.file.as_deref(), Some("Sources/Probe/Price.swift"));
            assert_eq!(d.line, Some(1));
            assert_eq!(
                d.msg,
                "cannot convert value of type 'String' to specified type 'Int'"
            );
        }
    }

    #[test]
    fn swift_test_retains_independent_failures_alongside_source_diagnostics() {
        let log = format!(
            "{SWIFT_ERROR}\n{COMPILE}\nld: library not found\nxcodebuild: error: signing failed\nerror: no such module\nerror: Build failed\nerror: Build failed during configuration"
        );
        let XcodeTestOutcome::CompileFailure(report) = parse_xcode_test(&log, "", 1, 0.0, None)
        else {
            panic!("expected compile failure");
        };
        assert_eq!(report.totals.errors, 5);
        assert_eq!(report.errors[1].code.as_deref(), Some("ld"));
        for msg in [
            "library not found",
            "signing failed",
            "no such module",
            "Build failed during configuration",
        ] {
            assert!(report.errors.iter().any(|e| e.msg == msg));
        }
    }

    #[test]
    fn swift_summaries_remain_when_no_swift_source_error_explains_them() {
        for msg in [EMIT_MODULE, COMPILE, "error: Build failed"] {
            let build = parse_xcode_build("test.swift:8: warning: deprecated", msg, 1, 0.0, None);
            assert_eq!(build.totals.errors, 1);
            assert_eq!(build.errors[0].msg, msg.strip_prefix("error: ").unwrap());
        }
        let other = "other.c:1: error: unrelated";
        assert_eq!(
            parse_xcode_build(other, COMPILE, 1, 0.0, None)
                .totals
                .errors,
            2
        );
    }

    #[test]
    fn parses_swift_and_objc_build_diagnostics() {
        let out = "\
CompileSwift normal arm64 /repo/Sources/App.swift
/repo/Sources/App.swift:42:13: error: cannot convert value of type 'String' to expected argument type 'Int'
/repo/Pods/Foo/Bar.m:18:5: warning: unused variable 'x' [-Wunused-variable]
/repo/Pods/Foo/Baz.m:22:5: warning: unused variable 'x' [-Wunused-variable]
** BUILD FAILED **
";
        let r = parse_xcode_build(out, "", 65, 3.2, Some(Path::new("/repo")));
        assert_eq!(r.status, Status::Fail);
        assert_eq!(r.totals.errors, 1);
        assert_eq!(r.totals.warnings, 2);
        assert_eq!(r.errors[0].file.as_deref(), Some("Sources/App.swift"));
        assert_eq!(r.errors[0].line, Some(42));
        assert_eq!(r.warnings.len(), 1);
        assert_eq!(r.warnings[0].code.as_deref(), Some("-Wunused-variable"));
        assert_eq!(r.warnings[0].count, 2);
    }

    #[test]
    fn parses_xctest_failures_with_actual_and_expected() {
        let out = "\
Test Case '-[MyTests testPass]' passed (0.001 seconds).
/repo/MyTests.swift:28: error: -[MyTests testFail] : XCTAssertEqual failed: (\"List emptied\") is not equal to (\"DUXList emptied\")
Test Case '-[MyTests testFail]' failed (0.002 seconds).
** TEST FAILED **
";
        let XcodeTestOutcome::TestResult(r) =
            parse_xcode_test(out, "", 65, 1.5, Some(Path::new("/repo")))
        else {
            panic!("expected TestResult");
        };
        assert_eq!(r.status, Status::Fail);
        assert_eq!(r.totals.tests, 2);
        assert_eq!(r.totals.failed, 1);
        assert_eq!(r.failures[0].test, "-[MyTests testFail]");
        assert_eq!(r.failures[0].file.as_deref(), Some("MyTests.swift"));
        assert_eq!(r.failures[0].line, Some(28));
        assert_eq!(r.failures[0].actual.as_deref(), Some("\"List emptied\""));
        assert_eq!(
            r.failures[0].expected.as_deref(),
            Some("\"DUXList emptied\"")
        );
    }

    #[test]
    fn keeps_every_undefined_symbol_from_the_linker() {
        let out = r#"Undefined symbols for architecture arm64:
  "_open_session", referenced from:
  "_send_request", referenced from:
  "_read_reply", referenced from:
  "_check_result", referenced from:
  "_save_result", referenced from:
  "_close_session", referenced from:
ld: symbol(s) not found for architecture arm64
** BUILD FAILED **
"#;
        let result = parse_xcode_build(out, "", 65, 1.5, None);
        for symbol in [
            "_open_session",
            "_send_request",
            "_read_reply",
            "_check_result",
            "_save_result",
            "_close_session",
        ] {
            assert!(
                result.errors.iter().any(|error| error.msg.contains(symbol)),
                "missing {symbol}"
            );
        }
    }
}
