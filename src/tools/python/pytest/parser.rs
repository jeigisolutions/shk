use crate::extraction::diagnostics::unparsed_diagnostic;
use std::collections::{HashMap, VecDeque};

use crate::contracts::schema::TestFailure;

#[derive(Debug, Default)]
pub struct PytestSummary {
    pub passed: usize,
    pub failed: usize,
    pub errors: usize,
    pub teardown_errors: usize,
    pub skipped: usize,
    pub xfailed: usize,
    pub xpassed: usize,
    pub warnings: usize,
    pub duration_s: Option<f64>,
    pub failures: Vec<TestFailure>,
}

pub fn parse_pytest_output(stdout: &str, stderr: &str) -> PytestSummary {
    let mut summary = PytestSummary::default();
    let lines: Vec<&str> = stdout.lines().collect();

    // 1. Parse `short test summary info` to map short test names -> full nodeids
    //    and collect any failures/errors that had no detailed block.
    let mut summary_entries = Vec::new();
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
                let (nodeid, msg) = match split_summary_entry(rest) {
                    Some((id, m)) => (id.trim().to_string(), Some(m.trim().to_string())),
                    None => (rest.trim().to_string(), None),
                };
                summary_entries.push((nodeid, msg, t.starts_with("ERROR ")));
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

    // Failure and error sections may be printed in a different order than the summary.
    let mut candidates: HashMap<_, VecDeque<&str>> = HashMap::new();
    for (nodeid, _, is_error) in &summary_entries {
        let Some((_, name)) = nodeid.split_once("::") else {
            continue;
        };
        // Class separators belong to the test name, never to the parameter value.
        let (base, params) = name.split_at(name.find('[').unwrap_or(name.len()));
        let header = base.replace("::", ".") + params;
        candidates
            .entry((*is_error, header))
            .or_default()
            .push_back(nodeid);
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
                let teardown = header_name.strip_prefix("ERROR at teardown of ");
                if teardown.is_some() {
                    summary.teardown_errors += 1;
                }
                let phase_name =
                    teardown.or_else(|| header_name.strip_prefix("ERROR at setup of "));
                let name = phase_name
                    .or_else(|| header_name.strip_prefix("ERROR collecting "))
                    .unwrap_or(header_name);
                let nodeid = candidates
                    .get_mut(&(phase_name.is_some(), name.to_owned()))
                    .and_then(|ids| take_nodeid(ids, &block))
                    .unwrap_or(name);
                summary.failures.push(parse_failure_block(nodeid, &block));
                continue;
            }
        }
        i += 1;
    }

    if summary.errors > 0 && summary.failures.is_empty() {
        // With --tb=no use the last native [executed/selected] counter.
        // Never reduce the number of ordinary outcomes, even on early exit.
        let executed = lines
            .iter()
            .take_while(|line| !is_section_banner(line.trim(), "short test summary info"))
            .filter_map(|line| progress_count(line.trim()))
            .last();
        if let Some(executed) = executed {
            let outcomes = summary.passed
                + summary.failed
                + summary.skipped
                + summary.xfailed
                + summary.xpassed;
            if executed >= outcomes {
                summary.teardown_errors = summary.errors.saturating_sub(executed - outcomes);
            }
        }
    }

    // 3. Fallback: if summary_entries had items not found in detail blocks (e.g. `--tb=no`)
    if summary.failures.is_empty() && !summary_entries.is_empty() {
        for (nodeid, msg, _) in summary_entries {
            summary.failures.push(TestFailure {
                test: nodeid,
                file: None,
                line: None,
                assertion: None,
                actual: None,
                expected: None,
                message: msg,
                output: None,
            });
        }
    }

    // 4. Fallback for early errors in stderr (e.g. invalid flag, missing module)
    if summary.failures.is_empty()
        && summary.errors == 0
        && summary.failed == 0
        && stderr
            .lines()
            .chain(stdout.lines())
            .map(str::trim)
            .any(|l| l.starts_with("ERROR:") || l.starts_with("pytest: error:"))
    {
        summary.errors = 1;
        summary.failures.push(TestFailure {
            test: "pytest".to_string(),
            file: None,
            line: None,
            assertion: None,
            actual: None,
            expected: None,
            message: Some(unparsed_diagnostic(stderr, stdout, String::new())),
            output: None,
        });
    }

    summary
}

fn progress_count(line: &str) -> Option<usize> {
    let (progress, counter) = line.strip_suffix(']')?.rsplit_once('[')?;
    if !progress.ends_with(' ') {
        return None;
    }
    let (done, total) = counter.split_once('/')?;
    let done = done.trim().parse().ok()?;
    (done <= total.trim().parse::<usize>().ok()?).then_some(done)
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

// A parameter ID can itself contain the summary separator, e.g. [small - case].
fn split_summary_entry(entry: &str) -> Option<(&str, &str)> {
    let mut depth = 0usize;
    for (index, ch) in entry.char_indices() {
        match ch {
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            ' ' if depth == 0 && entry[index..].starts_with(" - ") => {
                return Some((&entry[..index], &entry[index + 3..]));
            }
            _ => {}
        }
    }
    None
}

// Prefer the test frame to a later helper or fixture frame. When pytest omits
// frames, consume matching IDs in summary order rather than reusing the first.
fn take_nodeid<'a>(ids: &mut VecDeque<&'a str>, block: &[&str]) -> Option<&'a str> {
    if ids.len() > 1 {
        for line in block {
            if let Some((file, _)) = parse_tb_short_frame(line.trim())
                && let Some(index) = ids
                    .iter()
                    .position(|id| id.split_once("::").is_some_and(|(path, _)| path == file))
            {
                return ids.remove(index);
            }
        }
    }
    ids.pop_front()
}

#[derive(PartialEq)]
enum Literal<'a> {
    Text(&'a str),
    Scalar(&'a str),
}

// Match only literal spellings we can compare without evaluating Python.
// Reading a quoted token first keeps operators inside strings intact.
fn literal(input: &str) -> Option<(Literal<'_>, &str)> {
    let input = input.trim_start();
    if let Some(quote @ ('\'' | '"')) = input.chars().next() {
        let (text, rest) = input[1..].split_once(quote)?;
        return (!text.contains('\\')).then_some((Literal::Text(text), rest));
    }
    let end = input
        .find([' ', '\t', '=', '!', '<', '>'])
        .unwrap_or(input.len());
    let (token, rest) = input.split_at(end);
    let digits = token.strip_prefix('-').unwrap_or(token);
    let integer = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
    (integer || matches!(token, "True" | "False" | "None"))
        .then_some((Literal::Scalar(token), rest))
}

fn literal_comparison(expr: &str) -> Option<(Literal<'_>, &str, Literal<'_>)> {
    if expr.contains('\n') {
        return None;
    }
    let (left, rest) = literal(expr.strip_prefix("assert ")?)?;
    let rest = rest.trim_start();
    let op = ["==", "!=", "<=", ">=", "<", ">"]
        .into_iter()
        .find(|op| rest.starts_with(op))?;
    let (right, tail) = literal(&rest[op.len()..])?;
    tail.is_empty().then_some((left, op, right))
}

fn remove_repeated_comparison(source: &str, lines: &mut Vec<&str>) {
    let Some(first) = lines.first() else { return };
    let rendered = first.strip_prefix("AssertionError: ").unwrap_or(first);
    let Some(comparison) = literal_comparison(source) else {
        return;
    };
    if literal_comparison(rendered) != Some(comparison) {
        return;
    }

    lines.remove(0);
    if lines.first().is_some_and(|line| line.trim().is_empty()) {
        lines.remove(0);
    }
    // Remove only pytest's shared margin. Keep the diff markers and spacing.
    if lines.first().is_some_and(|line| line.starts_with(" - "))
        && lines.iter().all(|line| line.starts_with(' '))
    {
        for line in lines {
            *line = &line[1..];
        }
    }
}

fn parse_failure_block(nodeid: &str, block: &[&str]) -> TestFailure {
    let mut file = None;
    let mut line_num = None;
    let mut source = Vec::new();
    let mut e_lines = Vec::new();
    let mut in_source = false;

    for &raw in block {
        if let Some(e_text) = raw.strip_prefix("E   ") {
            in_source = false;
            e_lines.push(e_text.strip_prefix(' ').unwrap_or(e_text));
        } else if raw == "E" {
            in_source = false;
            e_lines.push("");
        } else if let Some((f, l)) = parse_tb_short_frame(raw.trim()) {
            file = Some(f);
            line_num = Some(l);
            source.clear();
            in_source = true;
        } else if let Some(expr) = raw.strip_prefix(">   ") {
            source.clear();
            source.push(expr);
            in_source = true;
        } else if in_source && let Some(expr) = raw.strip_prefix("    ") {
            source.push(expr);
        } else {
            in_source = false;
        }
    }

    // A fallback assertion copied from the traceback is not independent source evidence.
    let assertion = if source.is_empty() {
        e_lines
            .iter()
            .map(|s| s.trim())
            .map(|s| s.strip_prefix("AssertionError: ").unwrap_or(s))
            .find(|s| s.starts_with("assert "))
            .map(str::to_string)
    } else {
        let expr = source.join("\n").trim().to_string();
        remove_repeated_comparison(&expr, &mut e_lines);
        Some(expr)
    };

    TestFailure {
        test: nodeid.to_string(),
        file,
        line: line_num,
        assertion,
        actual: None,
        expected: None,
        message: (!e_lines.is_empty()).then(|| e_lines.join("\n")),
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

    for (n, label) in crate::extraction::diagnostics::parse_count_pairs(counts_part) {
        match label {
            "passed" => summary.passed = n,
            "failed" => summary.failed = n,
            "error" | "errors" => summary.errors = n,
            "skipped" => summary.skipped = n,
            "xfailed" => summary.xfailed = n,
            "xpassed" => summary.xpassed = n,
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
    fn keeps_literal_diff_without_guessing_operand_roles() {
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
        assert_eq!(
            f.message.as_deref(),
            Some("- DUXList emptied\n+ List emptied")
        );
        assert!(f.actual.is_none() && f.expected.is_none());
    }

    #[test]
    fn preserves_expected_on_left_and_operators_inside_quoted_values() {
        let value = "界".repeat(2048);
        for (source, rendered) in [
            (
                "assert expected == response.text".to_owned(),
                "assert 'left' == 'right'".to_owned(),
            ),
            (
                format!("assert '{value} == b' == text"),
                format!("assert '{value} == b' == 'end != c'"),
            ),
            (
                "assert name != 'x != y'".to_owned(),
                "assert 'x != y' != 'x != y'".to_owned(),
            ),
        ] {
            let out = format!(
                "\
=================================== FAILURES ===================================
___________________________________ test_body __________________________________
test_http.py:3: in test_body
    {source}
E   {rendered}
=========================== short test summary info ============================
FAILED test_http.py::test_body - AssertionError
============================== 1 failed in 0.02s ===============================
"
            );
            let summary = parse_pytest_output(&out, "");
            let failure = &summary.failures[0];
            assert_eq!(failure.assertion.as_deref(), Some(source.as_str()));
            assert!(failure.message.as_deref().unwrap().contains(&rendered));
            assert!(failure.actual.is_none() && failure.expected.is_none());
        }
    }

    #[test]
    fn preserves_exception_details_beyond_the_short_summary() {
        let detail = "é界".repeat(1024);
        let out = format!(
            "\
=================================== FAILURES ===================================
___________________________________ test_load __________________________________
test_data.py:9: in test_load
    load()
E   ValueError: {detail}
E   invalid final record
=========================== short test summary info ============================
FAILED test_data.py::test_load - ValueError: ...
============================== 1 failed in 0.02s ===============================
"
        );
        let summary = parse_pytest_output(&out, "");
        let message = summary.failures[0].message.as_deref().unwrap();
        assert!(message.contains(&detail));
        assert!(message.contains("invalid final record"));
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
