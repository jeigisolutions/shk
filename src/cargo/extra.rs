use std::collections::BTreeSet;
use std::env;

use serde::Serialize;
use serde_json::Value;

use crate::cargo::test_out::parse_failure_block;
use crate::schema::{
    CheckReport, Diagnostic, Status, TestFailure, TestReport, TestTotals, emit_json,
};
use crate::util::{
    build_check_report, fallback_error_msg, parse_count_pairs, relativize, spawn_or_emit_fail,
};

#[derive(Debug, Serialize)]
struct FmtTotals {
    files: usize,
    duration_s: f64,
}

#[derive(Debug, Serialize)]
struct FmtReport {
    status: Status,
    totals: FmtTotals,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    files: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

fn capture_or_fail(
    cargo_bin: &str,
    env_vars: &[(String, String)],
    args: &[String],
    pretty: bool,
) -> Result<crate::util::CapturedOutput, i32> {
    spawn_or_emit_fail(cargo_bin, env_vars, args, pretty, |msg| {
        CheckReport::fail_single(msg, 0.0)
    })
}

pub fn run_cargo_fmt_check(
    cargo_bin: &str,
    env_vars: &[(String, String)],
    args: &[String],
    pretty: bool,
) -> i32 {
    let Ok(captured) = capture_or_fail(cargo_bin, env_vars, args, pretty) else {
        return 127;
    };

    let cwd = env::current_dir().ok();
    let files = parse_fmt_diff_files(&captured.stdout, &captured.stderr, cwd.as_deref());
    let status = if captured.exit_code == 0 && files.is_empty() {
        Status::Pass
    } else {
        Status::Fail
    };
    let error = if status == Status::Fail && files.is_empty() {
        Some(fallback_error_msg(
            &captured.stderr,
            &captured.stdout,
            format!("cargo fmt --check exited with code {}", captured.exit_code),
        ))
    } else {
        None
    };

    if status == Status::Pass && !pretty {
        // rustfmt is normally silent. Preserve any output requested by the caller.
        print!("{}", captured.stdout);
        eprint!("{}", captured.stderr);
        return captured.exit_code;
    }

    let report = FmtReport {
        status,
        totals: FmtTotals {
            files: files.len(),
            duration_s: captured.duration_s,
        },
        files,
        error,
    };
    emit_json(&report, pretty);
    captured.exit_code
}

pub fn parse_fmt_diff_files(
    stdout: &str,
    stderr: &str,
    cwd: Option<&std::path::Path>,
) -> Vec<String> {
    let mut files = BTreeSet::new();
    for line in stdout.lines().chain(stderr.lines()) {
        if let Some(rest) = line.strip_prefix("Diff in ") {
            let mut path = rest
                .split(" at line ")
                .next()
                .unwrap_or(rest)
                .trim()
                .trim_end_matches(':');
            // Modern rustfmt prints `Diff in /path/file.rs:12:` — strip trailing `:line`
            if let Some((prefix, suffix)) = path.rsplit_once(':')
                && !suffix.is_empty()
                && suffix.chars().all(|c| c.is_ascii_digit())
            {
                path = prefix;
            }
            if !path.is_empty() {
                files.insert(relativize(path, cwd));
            }
        }
    }
    files.into_iter().collect()
}

pub fn run_cargo_deny_check(
    cargo_bin: &str,
    env_vars: &[(String, String)],
    args: &[String],
    sub_idx: usize,
    pretty: bool,
) -> i32 {
    let has_format = args
        .iter()
        .any(|a| a == "--format" || a.starts_with("--format=") || a == "-f");
    let mut final_args = Vec::with_capacity(args.len() + 2);
    for (i, arg) in args.iter().enumerate() {
        final_args.push(arg.clone());
        if i == sub_idx && !has_format {
            final_args.push("--format".to_string());
            final_args.push("json".to_string());
        }
    }

    let Ok(captured) = capture_or_fail(cargo_bin, env_vars, &final_args, pretty) else {
        return 127;
    };

    let (mut errors, warn_raw) = parse_deny_json(&captured.stdout, &captured.stderr);
    if captured.exit_code != 0 && errors.is_empty() {
        errors.push(Diagnostic {
            code: None,
            file: None,
            line: None,
            msg: fallback_error_msg(
                &captured.stderr,
                &captured.stdout,
                format!("cargo deny check exited with code {}", captured.exit_code),
            ),
            label: None,
            help: None,
            suggestion: None,
        });
    }

    let report = build_check_report(captured.exit_code, captured.duration_s, errors, warn_raw);
    report.emit(pretty);
    captured.exit_code
}

pub type RawWarning = (Option<String>, String, String, Option<u32>);

pub fn parse_deny_json(stdout: &str, stderr: &str) -> (Vec<Diagnostic>, Vec<RawWarning>) {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    for line in stdout.lines().chain(stderr.lines()) {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if val.get("type").and_then(Value::as_str) != Some("diagnostic") {
            continue;
        }
        let Some(fields) = val.get("fields").and_then(Value::as_object) else {
            continue;
        };
        let severity = fields
            .get("severity")
            .and_then(Value::as_str)
            .unwrap_or("info");
        if severity != "error" && severity != "warning" {
            continue;
        }
        let code = fields
            .get("code")
            .and_then(Value::as_str)
            .map(str::to_string);
        let msg = fields
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let label = fields
            .get("labels")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|l| l.get("message"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let crate_name = fields
            .get("graphs")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|g| g.get("Krate"))
            .and_then(|k| k.get("name"))
            .and_then(Value::as_str)
            .map(str::to_string);

        if severity == "error" {
            errors.push(Diagnostic {
                code,
                file: crate_name,
                line: None,
                msg,
                label,
                help: None,
                suggestion: None,
            });
        } else {
            warnings.push((code, msg, crate_name.unwrap_or_default(), None));
        }
    }

    (errors, warnings)
}

pub fn run_cargo_nextest(
    cargo_bin: &str,
    env_vars: &[(String, String)],
    args: &[String],
    pretty: bool,
) -> i32 {
    let Ok(captured) = capture_or_fail(cargo_bin, env_vars, args, pretty) else {
        return 127;
    };

    let report = parse_nextest_output(
        &captured.stdout,
        &captured.stderr,
        captured.exit_code,
        captured.duration_s,
    );
    report.emit(pretty);
    captured.exit_code
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.next() == Some('[') {
                for next in chars.by_ref() {
                    if next.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn parse_nextest_output(
    stdout: &str,
    stderr: &str,
    exit_code: i32,
    duration_s: f64,
) -> TestReport {
    let combined = format!("{stderr}\n{stdout}");
    let lines: Vec<String> = combined.lines().map(strip_ansi).collect();

    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut skipped = 0usize;
    let mut saw_summary = false;
    let mut failures: Vec<TestFailure> = Vec::new();
    let mut i = 0;

    let mut current_fail_test: Option<String> = None;

    while i < lines.len() {
        let trimmed = lines[i].trim();
        if let Some(rest) = trimmed.strip_prefix("Summary [")
            && let Some((_, after_bracket)) = rest.split_once("] ")
            && let Some((_, counts_part)) = after_bracket.split_once(": ")
        {
            saw_summary = true;
            for (n, label) in parse_count_pairs(counts_part) {
                match label {
                    "passed" => passed += n,
                    "failed" => failed += n,
                    "skipped" => skipped += n,
                    _ => {}
                }
            }
            i += 1;
            continue;
        }

        // Modern nextest 0.9.x: `FAIL [   0.013s] (1/1) pkg test_name` followed by `stdout ───` / `stderr ───`
        if let Some(test_name) = parse_nextest_fail_line(trimmed) {
            current_fail_test = Some(test_name.to_string());
            i += 1;
            continue;
        }

        if let Some(test_name) = parse_nextest_section_header(trimmed)
            .map(str::to_string)
            .or_else(|| {
                if trimmed == "stderr ───" || trimmed == "stderr ---" {
                    current_fail_test.clone()
                } else {
                    None
                }
            })
        {
            i += 1;
            let mut block: Vec<&str> = Vec::new();
            while i < lines.len() {
                let next = lines[i].trim();
                if parse_nextest_section_header(next).is_some()
                    || parse_nextest_fail_line(next).is_some()
                    || next == "stdout ───"
                    || next == "stderr ───"
                    || next.starts_with("Summary [")
                    || next.starts_with("Cancelling ")
                    || next.starts_with("PASS [")
                    || next == "error: test run failed"
                {
                    break;
                }
                block.push(lines[i].trim_end());
                i += 1;
            }
            if !block.iter().all(|l| l.trim().is_empty()) {
                failures.push(parse_failure_block(&test_name, &block));
            }
            continue;
        }

        i += 1;
    }

    if exit_code != 0 && !saw_summary && failures.is_empty() {
        let msg = fallback_error_msg(
            stderr,
            stdout,
            format!("cargo nextest run exited with code {exit_code}"),
        );
        failures.push(TestFailure {
            test: "cargo nextest".to_string(),
            file: None,
            line: None,
            assertion: None,
            actual: None,
            expected: None,
            message: Some(msg),
            output: None,
        });
    }

    let status = if exit_code == 0 && failed == 0 {
        Status::Pass
    } else {
        Status::Fail
    };

    TestReport {
        status,
        totals: TestTotals {
            tests: passed + failed + skipped,
            failed,
            skipped,
            duration_s,
            ..TestTotals::default()
        },
        failures,
    }
}

fn parse_nextest_fail_line(trimmed: &str) -> Option<&str> {
    let rest = trimmed.strip_prefix("FAIL [")?;
    let (_, after_bracket) = rest.split_once("] ")?;
    let mut s = after_bracket.trim();
    if let Some(rem) = s.strip_prefix('(')
        && let Some((_, after_paren)) = rem.split_once(") ")
    {
        s = after_paren.trim();
    }
    if s.is_empty() { None } else { Some(s) }
}

fn parse_nextest_section_header(trimmed: &str) -> Option<&str> {
    let rest = trimmed
        .strip_prefix("--- STDOUT:")
        .or_else(|| trimmed.strip_prefix("--- STDERR:"))?;
    let inner = rest.strip_suffix("---")?.trim();
    if inner.is_empty() { None } else { Some(inner) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn parses_fmt_diff_files_and_deduplicates() {
        let out = "\
Diff in /repo/src/main.rs at line 10:
-let x=1;
+let x = 1;
Diff in /repo/src/main.rs:42:
-foo()
+foo();
Diff in /repo/src/util.rs at line 3:
";
        let files = parse_fmt_diff_files(out, "", Some(Path::new("/repo")));
        assert_eq!(files, vec!["src/main.rs", "src/util.rs"]);
    }

    #[test]
    fn parses_cargo_deny_json_diagnostics() {
        let out = r#"{"type":"diagnostic","fields":{"severity":"error","code":"A001","message":"license not allowed","labels":[{"message":"GPL-3.0"}],"graphs":[{"Krate":{"name":"evil-crate"}}]}}
{"type":"summary","fields":{}}"#;
        let (errors, warnings) = parse_deny_json(out, "");
        assert_eq!(errors.len(), 1);
        assert!(warnings.is_empty());
        assert_eq!(errors[0].code.as_deref(), Some("A001"));
        assert_eq!(errors[0].file.as_deref(), Some("evil-crate"));
        assert_eq!(errors[0].label.as_deref(), Some("GPL-3.0"));
    }

    #[test]
    fn parses_nextest_summary_and_failure_block() {
        let stderr = "\
        PASS [   0.002s] shk::bin/shk tests::ok
        FAIL [   0.004s] shk::bin/shk tests::bad
--- STDOUT:              shk::bin/shk tests::bad ---
thread 'tests::bad' panicked at src/lib.rs:12:5:
assertion `left == right` failed
  left: 1
 right: 2
------------
     Summary [   0.010s] 2 tests run: 1 passed, 1 failed, 0 skipped
";
        let r = parse_nextest_output("", stderr, 100, 0.01);
        assert_eq!(r.status, Status::Fail);
        assert_eq!(r.totals.tests, 2);
        assert_eq!(r.totals.failed, 1);
        assert_eq!(r.failures.len(), 1);
        assert_eq!(r.failures[0].file.as_deref(), Some("src/lib.rs"));
        assert_eq!(r.failures[0].line, Some(12));
        assert_eq!(r.failures[0].actual.as_deref(), Some("1"));
        assert_eq!(r.failures[0].expected.as_deref(), Some("2"));
    }

    #[test]
    fn parses_modern_nextest_0_9_unicode_stderr_block() {
        let stderr = "\
     Summary [   0.014s] 1 test run: 0 passed, 1 failed, 0 skipped
        FAIL [   0.013s] (1/1) nxdemo bad_one
  stdout ───
    running 1 test
  stderr ───
    thread 'bad_one' (847112) panicked at src/lib.rs:1:24:
    assertion `left == right` failed
      left: \"actual\"
     right: \"expected\"
error: test run failed
";
        let r = parse_nextest_output("", stderr, 100, 0.01);
        assert_eq!(r.status, Status::Fail);
        assert_eq!(r.totals.tests, 1);
        assert_eq!(r.totals.failed, 1);
        assert_eq!(r.failures.len(), 1);
        assert_eq!(r.failures[0].test, "nxdemo bad_one");
        assert_eq!(r.failures[0].file.as_deref(), Some("src/lib.rs"));
        assert_eq!(r.failures[0].line, Some(1));
        assert_eq!(r.failures[0].actual.as_deref(), Some("\"actual\""));
        assert_eq!(r.failures[0].expected.as_deref(), Some("\"expected\""));
    }
}
