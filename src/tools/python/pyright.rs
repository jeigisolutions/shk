use std::path::Path;

use serde::Deserialize;

use crate::contracts::schema::{CheckReport, Diagnostic, round_duration_s};
use crate::extraction::diagnostics::{build_check_report, relativize, unparsed_diagnostic};

#[derive(Deserialize)]
struct PyrightOutput {
    #[serde(rename = "generalDiagnostics", default)]
    general_diagnostics: Vec<PyrightDiag>,
    summary: Option<PyrightSummary>,
}

#[derive(Deserialize)]
struct PyrightDiag {
    file: String,
    severity: String,
    message: String,
    rule: Option<String>,
    range: Option<PyrightRange>,
}

#[derive(Deserialize)]
struct PyrightRange {
    start: PyrightPos,
}

#[derive(Deserialize)]
struct PyrightPos {
    line: u32,
}

#[derive(Deserialize)]
struct PyrightSummary {
    #[serde(rename = "timeInSec")]
    time_in_sec: Option<f64>,
}

pub fn parse_pyright_json(
    stdout: &str,
    stderr: &str,
    exit_code: i32,
    wall_s: f64,
    cwd: Option<&Path>,
) -> CheckReport {
    if let Ok(parsed) = serde_json::from_str::<PyrightOutput>(stdout.trim()) {
        let mut errors = Vec::new();
        let mut warn_raw = Vec::new();

        for d in parsed.general_diagnostics {
            let file = relativize(&d.file, cwd);
            // Pyright lines are 0-indexed.
            let line = d.range.map(|r| r.start.line + 1);
            let msg = d.message;

            match d.severity.as_str() {
                "error" => errors.push(Diagnostic {
                    code: d.rule,
                    file: Some(file),
                    line,
                    msg,
                    label: None,
                    help: None,
                    suggestion: None,
                }),
                "warning" => warn_raw.push((d.rule, msg, file, line)),
                _ => {}
            }
        }

        let duration_s = parsed
            .summary
            .and_then(|s| s.time_in_sec)
            .map(round_duration_s)
            .unwrap_or(wall_s);
        return build_check_report(exit_code, duration_s, errors, warn_raw);
    }

    if exit_code == 0 {
        return CheckReport::pass_empty(wall_s);
    }

    let msg = unparsed_diagnostic(
        stderr,
        stdout,
        format!("pyright exited with code {exit_code}"),
    );
    CheckReport::fail_single(msg, wall_s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contracts::schema::Status;

    #[test]
    fn parses_pyright_errors_and_groups_warnings() {
        let raw = r#"{
            "generalDiagnostics": [
                {
                    "file": "/repo/src/app.py",
                    "severity": "error",
                    "message": "Argument of type \"str\" cannot be assigned to parameter \"x\" of type \"int\"\n  \"str\" is incompatible with \"int\"",
                    "rule": "reportArgumentType",
                    "range": {"start": {"line": 9, "character": 4}}
                },
                {
                    "file": "/repo/src/a.py",
                    "severity": "warning",
                    "message": "Import \"os\" is not accessed",
                    "rule": "reportUnusedImport",
                    "range": {"start": {"line": 0, "character": 7}}
                },
                {
                    "file": "/repo/src/b.py",
                    "severity": "warning",
                    "message": "Import \"os\" is not accessed",
                    "rule": "reportUnusedImport",
                    "range": {"start": {"line": 2, "character": 7}}
                }
            ],
            "summary": {"errorCount": 1, "warningCount": 2, "timeInSec": 0.42}
        }"#;
        let r = parse_pyright_json(raw, "", 1, 0.5, Some(Path::new("/repo")));
        assert_eq!(r.status, Status::Fail);
        assert_eq!(r.totals.errors, 1);
        assert_eq!(r.totals.warnings, 2);
        assert_eq!(r.totals.duration_s, 0.42);
        assert_eq!(r.errors[0].file.as_deref(), Some("src/app.py"));
        assert_eq!(r.errors[0].line, Some(10));
        assert!(
            r.errors[0]
                .msg
                .contains("\"str\" is incompatible with \"int\"")
        );
        assert_eq!(r.warnings.len(), 1);
        assert_eq!(r.warnings[0].count, 2);
        assert_eq!(r.warnings[0].locations, vec!["src/a.py:1", "src/b.py:3"]);
    }
}
