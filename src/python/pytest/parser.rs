use std::collections::HashMap;

use crate::schema::TestFailure;
use crate::util::{MAX_MSG_CHARS, MAX_VAL_CHARS, truncate_chars};

#[derive(Debug, Default)]
pub struct PytestSummary {
    pub passed: usize,
    pub failed: usize,
    pub errors: usize,
    pub skipped: usize,
    pub warnings: usize,
    pub duration_s: Option<f64>,
    pub failures: Vec<TestFailure>,
}

pub fn parse_pytest_output(stdout: &str, stderr: &str) -> PytestSummary {
    let mut summary = PytestSummary::default();
    let lines: Vec<&str> = stdout.lines().collect();

    // 1. Parse `short test summary info` to map short test names -> full nodeids
    //    and collect any failures/errors that had no detailed block.
    let mut summary_entries: Vec<(String, Option<String>)> = Vec::new();
    let mut in_short_summary = false;

    for &line in &lines {
        let t = line.trim();
        if is_section_banner(t, "short test summary info") {
            in_short_summary = true;
            continue;
        }
        if in_short_summary {
            if t.starts_with('=') && t.ends_with('=') && t.len() >= 10 {
                in_short_summary = false;
                parse_final_counts(t, &mut summary);
                continue;
            }
            if let Some(rest) = t
                .strip_prefix("FAILED ")
                .or_else(|| t.strip_prefix("ERROR "))
            {
                let (nodeid, msg) = match rest.split_once(" - ") {
                    Some((id, m)) => (id.trim().to_string(), Some(m.trim().to_string())),
                    None => (rest.trim().to_string(), None),
                };
                summary_entries.push((nodeid, msg));
            }
        } else if t.starts_with('=') && t.ends_with('=') && t.contains(" in ") {
            parse_final_counts(t, &mut summary);
        }
    }

    // Also check last non-empty line in case pytest ran with `-q` (no `===` banner on summary line)
    if summary.duration_s.is_none() {
        for &line in lines.iter().rev() {
            let t = line.trim();
            if !t.is_empty() && t.contains(" in ") && t.ends_with('s') {
                parse_final_counts(t, &mut summary);
                if summary.duration_s.is_some() {
                    break;
                }
            }
        }
    }

    // Build lookup from short header name (e.g. `test_b` or `TestFoo.test_b`) -> full nodeid
    let mut short_to_nodeid: HashMap<String, String> = HashMap::new();
    for (nodeid, _) in &summary_entries {
        if let Some(short) = nodeid.rsplit("::").next() {
            short_to_nodeid
                .entry(short.to_string())
                .or_insert_with(|| nodeid.clone());
        }
        // Class-qualified: `test_x.py::TestCls::test_b` -> `TestCls.test_b`
        let parts: Vec<&str> = nodeid.split("::").collect();
        if parts.len() >= 3 {
            let cls_short = format!("{}.{}", parts[parts.len() - 2], parts[parts.len() - 1]);
            short_to_nodeid
                .entry(cls_short)
                .or_insert_with(|| nodeid.clone());
        }
    }

    // 2. Parse `=== FAILURES ===` and `=== ERRORS ===` sections
    let mut in_detail_section = false;
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim();
        if is_section_banner(t, "FAILURES") || is_section_banner(t, "ERRORS") {
            in_detail_section = true;
            i += 1;
            continue;
        }
        if in_detail_section {
            if t.starts_with('=') && t.ends_with('=') && t.len() >= 10 {
                in_detail_section = false;
                i += 1;
                continue;
            }
            if let Some(header_name) = parse_underscore_header(t) {
                i += 1;
                let mut block = Vec::new();
                while i < lines.len() {
                    let next = lines[i].trim();
                    if parse_underscore_header(next).is_some()
                        || (next.starts_with('=') && next.ends_with('=') && next.len() >= 10)
                    {
                        break;
                    }
                    block.push(lines[i]);
                    i += 1;
                }
                let nodeid = resolve_nodeid(header_name, &short_to_nodeid);
                summary.failures.push(parse_failure_block(&nodeid, &block));
                continue;
            }
        }
        i += 1;
    }

    // 3. Fallback: if summary_entries had items not found in detail blocks (e.g. `--tb=no`)
    if summary.failures.is_empty() && !summary_entries.is_empty() {
        for (nodeid, msg) in summary_entries {
            summary.failures.push(TestFailure {
                test: nodeid,
                file: None,
                line: None,
                assertion: None,
                actual: None,
                expected: None,
                message: msg.map(|m| truncate_chars(&m, MAX_MSG_CHARS)),
                output: None,
            });
        }
    }

    // 4. Fallback for early errors in stderr (e.g. invalid flag, missing module)
    if summary.failures.is_empty() && summary.errors == 0 && summary.failed == 0 {
        let err_lines: Vec<&str> = stderr
            .lines()
            .chain(stdout.lines())
            .map(str::trim)
            .filter(|l| l.starts_with("ERROR:") || l.starts_with("pytest: error:"))
            .take(3)
            .collect();
        if !err_lines.is_empty() {
            summary.errors = 1;
            summary.failures.push(TestFailure {
                test: "pytest".to_string(),
                file: None,
                line: None,
                assertion: None,
                actual: None,
                expected: None,
                message: Some(truncate_chars(&err_lines.join(" | "), MAX_MSG_CHARS)),
                output: None,
            });
        }
    }

    summary
}

fn is_section_banner(trimmed: &str, name: &str) -> bool {
    trimmed.starts_with('=') && trimmed.ends_with('=') && trimmed.trim_matches('=').trim() == name
}

fn parse_underscore_header(trimmed: &str) -> Option<&str> {
    if trimmed.len() < 6 || !trimmed.starts_with("__") || !trimmed.ends_with("__") {
        return None;
    }
    let inner = trimmed.trim_matches('_').trim();
    if inner.is_empty() { None } else { Some(inner) }
}

fn resolve_nodeid(header: &str, map: &HashMap<String, String>) -> String {
    // Handle `ERROR collecting tests/test_bad.py`
    if let Some(rest) = header.strip_prefix("ERROR collecting ") {
        return rest.trim().to_string();
    }
    if let Some(rest) = header.strip_prefix("ERROR at setup of ") {
        let k = rest.trim();
        return map.get(k).cloned().unwrap_or_else(|| k.to_string());
    }
    map.get(header)
        .cloned()
        .unwrap_or_else(|| header.to_string())
}

fn parse_failure_block(nodeid: &str, block: &[&str]) -> TestFailure {
    let mut file = None;
    let mut line_num = None;
    let mut assertion = None;
    let mut e_lines: Vec<&str> = Vec::new();
    let mut last_was_frame = false;

    for &raw in block {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }

        // `--tb=short` frame line: `test_x.py:2: in test_b`
        if let Some((f, l)) = parse_tb_short_frame(trimmed) {
            file = Some(f);
            line_num = Some(l);
            last_was_frame = true;
            continue;
        }

        if let Some(e_text) = raw.strip_prefix("E   ") {
            last_was_frame = false;
            e_lines.push(e_text.trim());
            continue;
        }

        if last_was_frame && raw.starts_with("    ") {
            assertion = Some(trimmed.to_string());
            last_was_frame = false;
        }
    }

    let mut actual = None;
    let mut expected = None;
    let mut message = None;

    if let Some(&first_e) = e_lines.first() {
        // Try extracting `actual == expected` from `AssertionError: assert X == Y` or `assert X == Y`
        let expr = first_e.strip_prefix("AssertionError: ").unwrap_or(first_e);
        if let Some(assert_body) = expr.strip_prefix("assert ") {
            if let Some((lhs, rhs)) = split_equality(assert_body) {
                actual = Some(truncate_chars(lhs, MAX_VAL_CHARS));
                expected = Some(truncate_chars(rhs, MAX_VAL_CHARS));
            } else if assertion.is_none() {
                assertion = Some(truncate_chars(expr, MAX_MSG_CHARS));
            } else {
                message = Some(truncate_chars(first_e, MAX_MSG_CHARS));
            }
        } else {
            // Non-assertion exception: e.g. `KeyError: 'missing'`, `ZeroDivisionError: ...`
            message = Some(truncate_chars(first_e, MAX_MSG_CHARS));
        }
    }

    // If we didn't get `assertion` from the frame line, check if first_e had `assert ...`
    if assertion.is_none()
        && let Some(&first_e) = e_lines.first()
    {
        let expr = first_e.strip_prefix("AssertionError: ").unwrap_or(first_e);
        if expr.starts_with("assert ") {
            assertion = Some(truncate_chars(expr, MAX_MSG_CHARS));
        }
    }

    TestFailure {
        test: nodeid.to_string(),
        file,
        line: line_num,
        assertion: assertion.map(|s| truncate_chars(&s, MAX_MSG_CHARS)),
        actual,
        expected,
        message,
        output: None,
    }
}

/// Parses `path/to/test_x.py:42: in test_b` -> `("path/to/test_x.py", 42)`
fn parse_tb_short_frame(trimmed: &str) -> Option<(String, u32)> {
    let (file_line, _func) = trimmed.split_once(": in ")?;
    let (file, line_str) = file_line.rsplit_once(':')?;
    let line_num = line_str.parse::<u32>().ok()?;
    if file.is_empty() {
        return None;
    }
    Some((file.to_string(), line_num))
}

/// Splits `X == Y` or `X != Y` at the top-level comparison operator.
fn split_equality(s: &str) -> Option<(&str, &str)> {
    for op in [" == ", " != "] {
        if let Some((lhs, rhs)) = s.split_once(op) {
            let l = lhs.trim();
            let r = rhs.trim();
            if !l.is_empty() && !r.is_empty() {
                return Some((l, r));
            }
        }
    }
    None
}

fn parse_final_counts(line: &str, summary: &mut PytestSummary) {
    let inner = line.trim_matches('=').trim();
    let Some((counts_part, dur_part)) = inner.rsplit_once(" in ") else {
        return;
    };

    // Parse duration like `0.01s` or `1.23s (0:00:01)`
    if let Some(secs_token) = dur_part.split_whitespace().next()
        && let Some(num_s) = secs_token.strip_suffix('s')
        && let Ok(d) = num_s.parse::<f64>()
    {
        summary.duration_s = Some((d * 100.0).round() / 100.0);
    }

    for (n, label) in crate::util::parse_count_pairs(counts_part) {
        match label {
            "passed" => summary.passed = n,
            "failed" => summary.failed = n,
            "error" | "errors" => summary.errors = n,
            "skipped" => summary.skipped = n,
            "warning" | "warnings" => summary.warnings = n,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_passing_pytest() {
        let out = "..\n2 passed in 0.01s\n";
        let s = parse_pytest_output(out, "");
        assert_eq!(s.passed, 2);
        assert_eq!(s.failed, 0);
        assert_eq!(s.duration_s, Some(0.01));
        assert!(s.failures.is_empty());
    }

    #[test]
    fn parses_failing_assertion_with_actual_and_expected() {
        let out = "\
=================================== FAILURES ===================================
____________________________________ test_b ____________________________________
test_x.py:2: in test_b
    assert \"List emptied\" == \"DUXList emptied\"
E   AssertionError: assert 'List emptied' == 'DUXList emptied'
E     - DUXList emptied
E     + List emptied
=========================== short test summary info ============================
FAILED test_x.py::test_b - AssertionError: assert 'List emptied' == 'DUXList emptied'
========================= 1 failed, 1 passed in 0.02s ==========================
";
        let s = parse_pytest_output(out, "");
        assert_eq!(s.passed, 1);
        assert_eq!(s.failed, 1);
        assert_eq!(s.duration_s, Some(0.02));
        assert_eq!(s.failures.len(), 1);
        let f = &s.failures[0];
        assert_eq!(f.test, "test_x.py::test_b");
        assert_eq!(f.file.as_deref(), Some("test_x.py"));
        assert_eq!(f.line, Some(2));
        assert_eq!(
            f.assertion.as_deref(),
            Some("assert \"List emptied\" == \"DUXList emptied\"")
        );
        assert_eq!(f.actual.as_deref(), Some("'List emptied'"));
        assert_eq!(f.expected.as_deref(), Some("'DUXList emptied'"));
    }

    #[test]
    fn parses_non_assertion_exception() {
        let out = "\
=================================== FAILURES ===================================
__________________________________ test_boom ___________________________________
tests/test_api.py:14: in test_boom
    return data[\"missing\"]
E   KeyError: 'missing'
=========================== short test summary info ============================
FAILED tests/test_api.py::test_boom - KeyError: 'missing'
========================= 1 failed, 3 passed, 1 skipped in 0.15s ===============
";
        let s = parse_pytest_output(out, "");
        assert_eq!(s.passed, 3);
        assert_eq!(s.failed, 1);
        assert_eq!(s.skipped, 1);
        assert_eq!(s.failures.len(), 1);
        let f = &s.failures[0];
        assert_eq!(f.test, "tests/test_api.py::test_boom");
        assert_eq!(f.file.as_deref(), Some("tests/test_api.py"));
        assert_eq!(f.line, Some(14));
        assert_eq!(f.message.as_deref(), Some("KeyError: 'missing'"));
    }
}
