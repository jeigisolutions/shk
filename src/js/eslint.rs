use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::schema::{CheckReport, WarningGroup};
use crate::util::{emit_json, fallback_error_msg, group_diagnostics, relativize};

#[derive(Deserialize)]
struct EslintFileResult {
    #[serde(rename = "filePath")]
    file_path: String,
    messages: Vec<EslintMessage>,
}

#[derive(Deserialize)]
struct EslintMessage {
    #[serde(rename = "ruleId")]
    rule_id: Option<String>,
    severity: u8,
    message: String,
    line: Option<u32>,
    column: Option<u32>,
}

#[derive(Serialize)]
struct EslintGroup {
    #[serde(skip_serializing_if = "Option::is_none")]
    rule: Option<String>,
    msg: String,
    locations: Vec<String>,
    // Distinct locations normally give the exact number of occurrences.
    #[serde(skip_serializing_if = "Option::is_none")]
    count: Option<usize>,
}

impl From<WarningGroup> for EslintGroup {
    fn from(group: WarningGroup) -> Self {
        Self {
            rule: group.code,
            msg: group.msg,
            count: (group.count != group.locations.len()).then_some(group.count),
            locations: group.locations,
        }
    }
}

#[derive(Serialize)]
struct EslintReport {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    errors: Vec<EslintGroup>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<EslintGroup>,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
}

fn parse_eslint_json(stdout: &str, cwd: Option<&Path>) -> Option<EslintReport> {
    let files: Vec<EslintFileResult> = serde_json::from_str(stdout).ok()?;
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    for file in files {
        let path = relativize(&file.file_path, cwd);
        for m in file.messages {
            let entries = match m.severity {
                0 => continue,
                1 => &mut warnings,
                _ => &mut errors,
            };
            let location = match (m.line, m.column) {
                (Some(line), Some(col)) => format!("{path}:{line}:{col}"),
                (Some(line), None) => format!("{path}:{line}"),
                (None, _) => path.clone(),
            };
            entries.push((m.rule_id, m.message, location));
        }
    }
    let grouped = |items| {
        group_diagnostics(items)
            .into_iter()
            .map(EslintGroup::from)
            .collect()
    };
    Some(EslintReport {
        errors: grouped(errors),
        warnings: grouped(warnings),
        message: None,
    })
}

pub fn emit_eslint(
    stdout: &str,
    stderr: &str,
    exit_code: i32,
    duration_s: f64,
    cwd: Option<&Path>,
    pretty: bool,
) {
    if let Some(mut report) = parse_eslint_json(stdout, cwd) {
        if !report.errors.is_empty() || !report.warnings.is_empty() {
            // ESLint explains --max-warnings failures on stderr.
            if exit_code != 0 && !stderr.trim().is_empty() {
                report.message = Some(stderr.trim().to_owned());
            }
            emit_json(&report, pretty);
            return;
        }
        if exit_code == 0 {
            // Only our injected JSON formatter produces a report for clean files.
            if pretty {
                emit_json(&CheckReport::pass_empty(duration_s), true);
            }
            eprint!("{stderr}");
            return;
        }
    }
    if exit_code == 0 {
        // Unrecognized successful output must not become a false clean check.
        print!("{stdout}");
        eprint!("{stderr}");
        return;
    }
    let msg = fallback_error_msg(
        stderr,
        stdout,
        format!("eslint exited with code {exit_code}"),
    );
    CheckReport::fail_single(msg, duration_s).emit(pretty);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_duplicate_counts_and_all_distinct_locations() {
        let mut messages: Vec<_> = (1..=100).map(|column| serde_json::json!({
            "ruleId":"no-console", "severity":1, "message":"Unexpected console", "line":8, "column":column
        })).collect();
        messages.push(messages[0].clone());
        let raw = serde_json::json!([{"filePath":"/repo/src/index.ts","messages":messages}]);
        let report = parse_eslint_json(&raw.to_string(), Some(Path::new("/repo"))).unwrap();
        assert_eq!(report.warnings.len(), 1);
        let warning = &report.warnings[0];
        assert_eq!(warning.count, Some(101));
        assert_eq!(warning.locations.len(), 100);
        assert_eq!(warning.locations[99], "src/index.ts:8:100");
    }
}
