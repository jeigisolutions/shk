use crate::js::vitest::strip_ansi;
use crate::schema::{Status, TestFailure, TestReport, TestTotals};
use crate::util::{MAX_MSG_CHARS, MAX_VAL_CHARS, fallback_error_msg, truncate_chars};

/// Parses Node.js built-in test runner TAP v13 output (`node --test --test-reporter=tap`).
pub fn parse_node_tap(stdout: &str, stderr: &str, exit_code: i32, duration_s: f64) -> TestReport {
    let clean = strip_ansi(stdout);
    let lines: Vec<&str> = clean.lines().collect();

    let mut total_tests = 0usize;
    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut skipped = 0usize;
    let mut failures = Vec::new();

    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim();
        if let Some(rest) = t.strip_prefix("# tests ") {
            if let Ok(n) = rest.trim().parse::<usize>() {
                total_tests = n;
            }
        } else if let Some(rest) = t.strip_prefix("# pass ") {
            if let Ok(n) = rest.trim().parse::<usize>() {
                passed = n;
            }
        } else if let Some(rest) = t.strip_prefix("# fail ") {
            if let Ok(n) = rest.trim().parse::<usize>() {
                failed = n;
            }
        } else if let Some(rest) = t.strip_prefix("# skipped ") {
            if let Ok(n) = rest.trim().parse::<usize>() {
                skipped = n;
            }
        } else if t.starts_with("not ok ") {
            let test_name = parse_tap_test_name(t);
            i += 1;
            let mut yaml_lines = Vec::new();
            let mut in_yaml = false;
            while i < lines.len() {
                let nt = lines[i].trim();
                if nt == "---" {
                    in_yaml = true;
                    i += 1;
                    continue;
                }
                if nt == "..." {
                    i += 1;
                    break;
                }
                if in_yaml {
                    yaml_lines.push(nt);
                    i += 1;
                } else {
                    break;
                }
            }
            failures.push(parse_tap_failure(&test_name, &yaml_lines));
            continue;
        }
        i += 1;
    }

    if total_tests == 0 && (passed + failed + skipped) > 0 {
        total_tests = passed + failed + skipped;
    }
    if failed == 0 && !failures.is_empty() {
        failed = failures.len();
    }

    if exit_code != 0 && failures.is_empty() && failed == 0 {
        let msg = fallback_error_msg(stderr, stdout, "node --test failed".to_string());
        return TestReport::fail_single("node --test", msg, duration_s);
    }

    let status = if exit_code == 0 && failed == 0 {
        Status::Pass
    } else {
        Status::Fail
    };

    TestReport {
        status,
        totals: TestTotals {
            tests: total_tests,
            failed,
            errors: 0,
            ignored: 0,
            skipped,
            warnings: 0,
            duration_s,
        },
        failures,
    }
}

fn parse_tap_test_name(line: &str) -> String {
    // `not ok 2 - test name` -> `test name`
    if let Some((_, name)) = line.split_once(" - ") {
        name.trim().to_string()
    } else {
        line.trim_start_matches("not ok ").trim().to_string()
    }
}

fn parse_tap_failure(test_name: &str, yaml_lines: &[&str]) -> TestFailure {
    let mut message = None;
    let mut actual = None;
    let mut expected = None;
    let mut file = None;
    let mut line_num = None;

    for &l in yaml_lines {
        if let Some(val) = l.strip_prefix("error:") {
            let v = val.trim().trim_matches('\'').trim_matches('"');
            if !v.is_empty() && v != "|-" && v != "|" {
                message = Some(v.to_string());
            }
        } else if let Some(val) = l.strip_prefix("actual:") {
            let v = val.trim();
            if !v.is_empty() {
                actual = Some(v.to_string());
            }
        } else if let Some(val) = l.strip_prefix("expected:") {
            let v = val.trim();
            if !v.is_empty() {
                expected = Some(v.to_string());
            }
        } else if file.is_none()
            && let Some(val) = l.strip_prefix("location:")
        {
            let loc = val.trim().trim_matches('\'').trim_matches('"');
            if let Some((f_l, _col)) = loc.rsplit_once(':')
                && let Some((f, l_s)) = f_l.rsplit_once(':')
                && let Ok(n) = l_s.parse::<u32>()
            {
                file = Some(f.to_string());
                line_num = Some(n);
            }
        }
    }

    TestFailure {
        test: test_name.to_string(),
        file,
        line: line_num,
        assertion: None,
        actual: actual.map(|s| truncate_chars(&s, MAX_VAL_CHARS)),
        expected: expected.map(|s| truncate_chars(&s, MAX_VAL_CHARS)),
        message: message.map(|s| truncate_chars(&s, MAX_MSG_CHARS)),
        output: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_node_tap_failure_and_totals() {
        let tap = "\
TAP version 13
ok 1 - adds numbers
not ok 2 - empties list
  ---
  duration_ms: 1.2
  location: 'tests/list.test.mjs:7:3'
  error: 'Expected values to be strictly equal'
  actual: 'List emptied'
  expected: 'DUXList emptied'
  ...
1..2
# tests 2
# pass 1
# fail 1
# skipped 0
";
        let r = parse_node_tap(tap, "", 1, 0.04);
        assert_eq!(r.status, Status::Fail);
        assert_eq!(r.totals.tests, 2);
        assert_eq!(r.totals.failed, 1);
        assert_eq!(r.failures.len(), 1);
        let f = &r.failures[0];
        assert_eq!(f.test, "empties list");
        assert_eq!(f.file.as_deref(), Some("tests/list.test.mjs"));
        assert_eq!(f.line, Some(7));
        assert_eq!(f.actual.as_deref(), Some("'List emptied'"));
        assert_eq!(f.expected.as_deref(), Some("'DUXList emptied'"));
    }
}
