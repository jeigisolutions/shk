use crate::contracts::schema::TestFailure;

#[derive(Debug, Default)]
pub struct TestRunSummary {
    pub passed: usize,
    pub failed: usize,
    pub ignored: usize,
    pub saw_summary: bool,
    pub failures: Vec<TestFailure>,
}

pub fn parse_libtest_output(lines: &[String]) -> TestRunSummary {
    let mut summary = TestRunSummary::default();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i].trim_end();

        if let Some((passed, failed, ignored)) = parse_test_result_line(line) {
            summary.saw_summary = true;
            summary.passed += passed;
            summary.failed += failed;
            summary.ignored += ignored;
            i += 1;
            continue;
        }

        if let Some(test_name) = parse_failure_header(line) {
            i += 1;
            let mut block = Vec::new();
            while i < lines.len() {
                let next = lines[i].trim_end();
                if parse_failure_header(next).is_some()
                    || next == "failures:"
                    || parse_test_result_line(next).is_some()
                {
                    break;
                }
                block.push(next);
                i += 1;
            }
            summary
                .failures
                .push(parse_failure_block(test_name, &block));
            continue;
        }

        i += 1;
    }

    summary
}

fn parse_failure_header(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("---- ")?;
    let name = rest.strip_suffix(" stdout ----")?;
    if name.is_empty() { None } else { Some(name) }
}

fn parse_test_result_line(line: &str) -> Option<(usize, usize, usize)> {
    let rest = line.strip_prefix("test result: ")?;
    let (_, counts) = rest.split_once(". ")?;

    let mut passed = 0;
    let mut failed = 0;
    let mut ignored = 0;

    for part in counts.split(';') {
        let part = part.trim();
        let mut tokens = part.split_whitespace();
        let Some(num_str) = tokens.next() else {
            continue;
        };
        let Some(label) = tokens.next() else {
            continue;
        };
        let Ok(n) = num_str.parse::<usize>() else {
            continue;
        };
        match label {
            "passed" => passed = n,
            "failed" => failed = n,
            "ignored" => ignored = n,
            _ => {}
        }
    }

    Some((passed, failed, ignored))
}

pub(crate) fn parse_failure_block(test_name: &str, block: &[&str]) -> TestFailure {
    let mut file = None;
    let mut line_num = None;
    let mut pre_panic_output = Vec::new();
    let mut panic_lines = Vec::new();
    let mut in_panic = false;

    for &raw in block {
        let trimmed = raw.trim();
        if trimmed.starts_with("note: run with `RUST_BACKTRACE=1`") {
            continue;
        }

        if !in_panic {
            if let Some((f, l, inline_msg)) = parse_panic_header(trimmed) {
                in_panic = true;
                file = Some(f);
                line_num = Some(l);
                if let Some(m) = inline_msg {
                    panic_lines.push(m);
                }
                continue;
            }
            if !trimmed.is_empty() {
                pre_panic_output.push(raw.trim_end());
            }
        } else if !trimmed.is_empty() {
            panic_lines.push(raw.trim_end().to_string());
        }
    }

    let mut assertion = None;
    let mut actual = None;
    let mut expected = None;
    let mut message = None;

    if !panic_lines.is_empty() {
        let first = panic_lines[0].trim();
        let mut left = None;
        let mut right = None;
        let mut extra = Vec::new();

        for l in &panic_lines[1..] {
            let t = l.trim();
            if let Some(val) = t.strip_prefix("left:") {
                left = Some(val.trim().to_string());
            } else if let Some(val) = t.strip_prefix("right:") {
                right = Some(val.trim().to_string());
            } else {
                extra.push(t);
            }
        }

        if first.starts_with("assertion ") || first.starts_with("assertion`") {
            assertion = Some(first.to_string());
            actual = left;
            expected = right;
            if !extra.is_empty() {
                message = Some(extra.join(" | "));
            }
        } else {
            let mut full = vec![first];
            full.extend(extra);
            message = Some(full.join(" | "));
            actual = left;
            expected = right;
        }
    } else if !pre_panic_output.is_empty() {
        // Non-panic failure, e.g., `Error: ...` from `fn test() -> Result<...>`
        // or `note: test did not panic as expected`
        message = Some(pre_panic_output.join(" | "));
        pre_panic_output.clear();
    }

    let output = if pre_panic_output.is_empty() {
        None
    } else {
        Some(pre_panic_output.join("\n"))
    };

    TestFailure {
        test: test_name.to_string(),
        file,
        line: line_num,
        assertion,
        actual,
        expected,
        message,
        output,
    }
}

/// Parses both modern Rust panic headers:
///   `thread 'foo' panicked at src/lib.rs:42:9:`
///   `thread 'foo' (12345) panicked at src/lib.rs:42:9:`
/// and legacy Rust panic headers:
///   `thread 'foo' panicked at 'msg', src/lib.rs:42:9`
fn parse_panic_header(line: &str) -> Option<(String, u32, Option<String>)> {
    if !line.starts_with("thread '") {
        return None;
    }
    let (_, after) = line.split_once(" panicked at ")?;

    // Modern format: `path/to/file.rs:42:9:`
    if let Some(loc) = after.strip_suffix(':')
        && let Some((file, line_num)) = parse_file_line_col(loc)
    {
        return Some((file, line_num, None));
    }

    // Legacy format: `'message', path/to/file.rs:42:9`
    if let Some((msg_part, loc)) = after.rsplit_once(", ")
        && let Some((file, line_num)) = parse_file_line_col(loc)
    {
        let msg = msg_part
            .strip_prefix('\'')
            .and_then(|s| s.strip_suffix('\''))
            .unwrap_or(msg_part)
            .to_string();
        return Some((file, line_num, Some(msg)));
    }

    None
}

fn parse_file_line_col(loc: &str) -> Option<(String, u32)> {
    let (rest, _col) = loc.rsplit_once(':')?;
    let (file, line_str) = rest.rsplit_once(':')?;
    let line_num = line_str.parse::<u32>().ok()?;
    if file.is_empty() {
        return None;
    }
    Some((file.to_string(), line_num))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_passing_suite() {
        let lines: Vec<String> = [
            "running 2 tests",
            "test a ... ok",
            "test b ... ok",
            "",
            "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        let summary = parse_libtest_output(&lines);
        assert!(summary.saw_summary);
        assert_eq!(summary.passed, 2);
        assert_eq!(summary.failed, 0);
        assert!(summary.failures.is_empty());
    }

    #[test]
    fn parses_assert_eq_and_unwrap_failures() {
        let lines: Vec<String> = [
            "running 2 tests",
            "test tests::test_eq ... FAILED",
            "test tests::test_unwrap ... FAILED",
            "",
            "failures:",
            "",
            "---- tests::test_eq stdout ----",
            "debug line before panic",
            "thread 'tests::test_eq' (9876) panicked at src/lib.rs:42:9:",
            "assertion `left == right` failed",
            "  left: \"List emptied\"",
            " right: \"DUXList emptied\"",
            "note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace",
            "",
            "---- tests::test_unwrap stdout ----",
            "thread 'tests::test_unwrap' panicked at src/lib.rs:55:21:",
            "called `Option::unwrap()` on a `None` value",
            "note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace",
            "",
            "failures:",
            "    tests::test_eq",
            "    tests::test_unwrap",
            "",
            "test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        let summary = parse_libtest_output(&lines);
        assert_eq!(summary.failed, 2);
        assert_eq!(summary.failures.len(), 2);

        let f0 = &summary.failures[0];
        assert_eq!(f0.test, "tests::test_eq");
        assert_eq!(f0.file.as_deref(), Some("src/lib.rs"));
        assert_eq!(f0.line, Some(42));
        assert_eq!(
            f0.assertion.as_deref(),
            Some("assertion `left == right` failed")
        );
        assert_eq!(f0.actual.as_deref(), Some("\"List emptied\""));
        assert_eq!(f0.expected.as_deref(), Some("\"DUXList emptied\""));
        assert_eq!(f0.output.as_deref(), Some("debug line before panic"));

        let f1 = &summary.failures[1];
        assert_eq!(f1.test, "tests::test_unwrap");
        assert_eq!(f1.file.as_deref(), Some("src/lib.rs"));
        assert_eq!(f1.line, Some(55));
        assert_eq!(
            f1.message.as_deref(),
            Some("called `Option::unwrap()` on a `None` value")
        );
    }

    #[test]
    fn parses_result_err_test_failure() {
        let lines: Vec<String> = [
            "---- tests::test_io stdout ----",
            "Error: Os { code: 2, kind: NotFound }",
            "",
            "failures:",
            "    tests::test_io",
            "",
            "test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        let summary = parse_libtest_output(&lines);
        assert_eq!(summary.failures.len(), 1);
        assert_eq!(
            summary.failures[0].message.as_deref(),
            Some("Error: Os { code: 2, kind: NotFound }")
        );
    }

    #[test]
    fn retains_long_panic_output_and_comparison_values() {
        let value = "界".repeat(4096);
        let output = format!("payload {value} end");
        let left = format!("\"{value}A\"");
        let right = format!("\"{value}B\"");
        let lines = [
            "---- test_payload stdout ----".to_string(),
            output.clone(),
            "thread 'test_payload' panicked at src/lib.rs:3:7:".into(),
            "assertion `left == right` failed".into(),
            format!("  left: {left}"),
            format!(" right: {right}"),
            String::new(),
            "failures:".into(),
            "    test_payload".into(),
            "test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s".into(),
        ];
        let summary = parse_libtest_output(&lines);
        let failure = &summary.failures[0];
        assert_eq!(failure.output.as_deref(), Some(output.as_str()));
        assert_eq!(failure.actual.as_deref(), Some(left.as_str()));
        assert_eq!(failure.expected.as_deref(), Some(right.as_str()));
    }
}
