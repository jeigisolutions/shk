use crate::contracts::schema::{Status, TestFailure, TestReport, TestTotals};
use crate::extraction::diagnostics::unparsed_diagnostic;
use crate::tools::js::vitest::strip_ansi;

/// Parses Node.js built-in test runner TAP v13 output (`node --test --test-reporter=tap`).
pub fn parse_node_tap(stdout: &str, stderr: &str, exit_code: i32, duration_s: f64) -> TestReport {
    let clean = strip_ansi(stdout);
    let lines: Vec<&str> = clean.lines().collect();

    let mut total_tests = 0usize;
    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut skipped = 0usize;
    let mut todo = 0usize;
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
        } else if let Some(rest) = t.strip_prefix("# todo ") {
            todo = rest.trim().parse().unwrap_or(0);
        } else if t.starts_with("not ok ") && !t.contains(" # TODO") {
            let test_name = parse_tap_test_name(t);
            i += 1;
            let mut yaml_lines = Vec::new();
            if let Some(indent) = lines
                .get(i)
                .and_then(|line| line.trim_end().strip_suffix("---"))
                && indent.trim().is_empty()
            {
                i += 1;
                while let Some(&raw) = lines.get(i) {
                    i += 1;
                    let field = raw.strip_prefix(indent).unwrap_or(raw).trim_end();
                    if field == "..." {
                        break;
                    }
                    yaml_lines.push(field);
                }
            }
            failures.push(parse_tap_failure(&test_name, &yaml_lines));
            continue;
        }
        i += 1;
    }

    if total_tests == 0 && (passed + failed + skipped + todo) > 0 {
        total_tests = passed + failed + skipped + todo;
    }
    if failed == 0 && !failures.is_empty() {
        failed = failures.len();
    }

    if exit_code != 0 && failures.is_empty() && failed == 0 {
        let msg = unparsed_diagnostic(stderr, stdout, "node --test failed".to_string());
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
            skipped,
            todo,
            duration_s,
            ..TestTotals::default()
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

    // Node indents literal blocks and nested values beneath their field.
    for field in yaml_lines.chunk_by(|_, next| next.is_empty() || next.starts_with(' ')) {
        let Some((key, raw)) = field[0].split_once(':') else {
            continue;
        };
        let value = raw.trim();
        if key == "location" && file.is_none() {
            let loc = value.trim_matches('\'').trim_matches('"');
            if let Some((f_l, _col)) = loc.rsplit_once(':')
                && let Some((f, l_s)) = f_l.rsplit_once(':')
                && let Ok(n) = l_s.parse::<u32>()
            {
                file = Some(f.to_string());
                line_num = Some(n);
            }
            continue;
        }
        let target = match key {
            "error" => &mut message,
            "actual" => &mut actual,
            "expected" => &mut expected,
            _ => continue,
        };
        if matches!(value, "" | "|" | "|-" | "|+") {
            let block = field[1..]
                .iter()
                .map(|line| line.strip_prefix("  ").unwrap_or(line))
                .collect::<Vec<_>>()
                .join("\n");
            *target = (!block.is_empty()).then_some(block);
        } else if key == "error" {
            *target = Some(value.trim_matches('\'').trim_matches('"').to_string());
        } else {
            *target = Some(value.to_string());
        }
    }

    TestFailure {
        test: test_name.to_string(),
        file,
        line: line_num,
        assertion: None,
        actual,
        expected,
        message,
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

    #[test]
    fn keeps_multiline_tap_errors_and_long_quoted_values() {
        let text = "界".repeat(2048);
        let actual = format!("'{text}A'");
        let expected = format!("'{text}B'");
        let tap = format!(
            "\
TAP version 13
not ok 1 - compares payload
  ---
  error: |-
    Expected equal payloads
    {text}
    last diff line
  actual: {actual}
  expected: {expected}
  ...
1..1
# tests 1
# pass 0
# fail 1
"
        );
        let report = parse_node_tap(&tap, "", 1, 0.1);
        let failure = &report.failures[0];
        let message = failure.message.as_deref().unwrap();
        assert!(message.contains("Expected equal payloads"));
        assert!(message.contains(&text));
        assert!(message.contains("last diff line"));
        assert_eq!(failure.actual.as_deref(), Some(actual.as_str()));
        assert_eq!(failure.expected.as_deref(), Some(expected.as_str()));
    }
}
