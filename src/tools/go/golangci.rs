use crate::contracts::captured::{CapturedOutput, OutputGuard};
use crate::extraction::diagnostics::groups::{Groups, diagnostic_text};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(crate) fn output_guard(args: &[String]) -> Option<OutputGuard> {
    if args.iter().any(|arg| arg == "--no-config") {
        return None;
    }
    Some(OutputGuard {
        env: None,
        marker: "output",
    })
}

/// Version 1 rejects the newer dual reporter flags before running any checks.
pub(crate) fn rejects_reporter(out: &CapturedOutput) -> bool {
    out.stdout.is_empty()
        && out.stderr.lines().any(|line| {
            matches!(
                line,
                "Error: unknown flag: --output.text.path"
                    | "Error: unknown flag: --output.json.path"
            )
        })
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Report {
    issues: Vec<Issue>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Issue {
    from_linter: String,
    text: String,
    #[serde(default)]
    severity: String,
    pos: Position,
    #[serde(default)]
    source_lines: Vec<String>,
    line_range: Option<Range>,
    suggested_fixes: Option<Vec<Value>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Position {
    filename: String,
    line: usize,
    column: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Range {
    from: usize,
    to: usize,
}

pub(crate) fn extract(out: &CapturedOutput, data: &str) -> Option<Value> {
    let native = diagnostic_text(out)?;
    let report: Report = serde_json::from_str(data).ok()?;
    let count = report.issues.len();
    let mut groups = Groups::default();
    let mut lines = native.lines().peekable();
    let mut stats = BTreeMap::<String, usize>::new();
    for issue in report.issues {
        let Position {
            filename,
            line,
            column,
        } = issue.pos;
        let rule = issue.from_linter;
        let msg = issue.text;
        if filename.is_empty() || rule.is_empty() || msg.is_empty() || line == 0 {
            return None;
        }
        // Validate the entire text, including excerpts, before replacing it.
        for expected in format!("{filename}:{line}:{column}: {} ({rule})", msg.trim()).lines() {
            if lines.next()? != expected {
                return None;
            }
        }
        for source in &issue.source_lines {
            if lines.next()? != source {
                return None;
            }
        }
        if lines.peek().is_some_and(|l| l.trim() == "^") {
            lines.next();
        }
        *stats.entry(rule.clone()).or_default() += 1;
        let mut pos = vec![json!(line), json!(column)];
        if let Some(range) = issue.line_range
            && (range.from != line || range.to != line)
        {
            pos.push(json!({"from":range.from,"to":range.to}));
        }
        if let Some(fixes) = issue.suggested_fixes
            && !fixes.is_empty()
        {
            pos.push(json!({"fixes":fixes}));
        }
        groups.push(vec![rule, issue.severity, msg], filename, pos);
    }
    if lines.peek().is_some() {
        if lines.next()? != format!("{count} issues:") {
            return None;
        }
        for line in lines {
            let (rule, n) = line.strip_prefix("* ")?.rsplit_once(": ")?;
            if stats.remove(rule)? != n.parse::<usize>().ok()? {
                return None;
            }
        }
        if !stats.is_empty() {
            return None;
        }
    }
    groups.finish(&["rule", "severity", "message", "locations"])
}
