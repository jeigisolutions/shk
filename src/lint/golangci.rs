use super::groups::Groups;
use crate::util::has_help_or_version;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) fn supported(args: &[String]) -> bool {
    args.first().is_some_and(|s| s == "run")
        && !has_help_or_version(args)
        && !args.iter().any(|a| {
            let key = a.split('=').next().unwrap_or_default();
            key.starts_with("--output")
                || key.starts_with("-c")
                || matches!(
                    key,
                    "--" | "--out-format"
                        | "--config"
                        | "--fix"
                        | "--verbose"
                        | "-v"
                        | "--color"
                        | "--show-stats"
                        | "--print-issued-lines"
                        | "--print-linter-name"
                        | "--json"
                        | "--format"
                        | "--watch"
                        | "--help"
                        | "--version"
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

pub(super) fn grouped(native: &str, data: &str) -> Option<Value> {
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
