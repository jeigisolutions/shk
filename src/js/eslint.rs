use std::path::Path;

use serde::Deserialize;

use crate::schema::{CheckReport, Diagnostic};
use crate::util::{build_check_report, fallback_error_msg, relativize};

#[derive(Deserialize)]
struct EslintFileResult {
    #[serde(rename = "filePath")]
    file_path: String,
    #[serde(default)]
    messages: Vec<EslintMessage>,
}

#[derive(Deserialize)]
struct EslintMessage {
    #[serde(rename = "ruleId")]
    rule_id: Option<String>,
    severity: u8,
    message: String,
    line: Option<u32>,
}

pub fn parse_eslint_json(
    stdout: &str,
    stderr: &str,
    exit_code: i32,
    duration_s: f64,
    cwd: Option<&Path>,
) -> CheckReport {
    if let Ok(files) = serde_json::from_str::<Vec<EslintFileResult>>(stdout.trim()) {
        let mut errors = Vec::new();
        let mut warn_raw = Vec::new();

        for f in files {
            let rel = relativize(&f.file_path, cwd);
            for m in f.messages {
                let msg = m.message.trim().to_string();
                if m.severity >= 2 {
                    errors.push(Diagnostic {
                        code: m.rule_id,
                        file: Some(rel.clone()),
                        line: m.line,
                        msg,
                        label: None,
                        help: None,
                        suggestion: None,
                    });
                } else if m.severity == 1 {
                    warn_raw.push((m.rule_id, msg, rel.clone(), m.line));
                }
            }
        }

        return build_check_report(exit_code, duration_s, errors, warn_raw);
    }

    if exit_code == 0 {
        return CheckReport::pass_empty(duration_s);
    }

    let msg = fallback_error_msg(
        stderr,
        stdout,
        format!("eslint exited with code {exit_code}"),
    );
    CheckReport::fail_single(msg, duration_s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::Status;

    #[test]
    fn parses_eslint_errors_and_grouped_warnings() {
        let raw = r#"[
            {
                "filePath": "/repo/src/index.ts",
                "messages": [
                    {"ruleId": "no-undef", "severity": 2, "message": "'x' is not defined.", "line": 4},
                    {"ruleId": "no-console", "severity": 1, "message": "Unexpected console statement.", "line": 8},
                    {"ruleId": "no-console", "severity": 1, "message": "Unexpected console statement.", "line": 12}
                ]
            }
        ]"#;
        let r = parse_eslint_json(raw, "", 1, 0.15, Some(Path::new("/repo")));
        assert_eq!(r.status, Status::Fail);
        assert_eq!(r.totals.errors, 1);
        assert_eq!(r.totals.warnings, 2);
        assert_eq!(r.errors[0].code.as_deref(), Some("no-undef"));
        assert_eq!(r.errors[0].file.as_deref(), Some("src/index.ts"));
        assert_eq!(r.warnings[0].count, 2);
        assert_eq!(
            r.warnings[0].locations,
            vec!["src/index.ts:8", "src/index.ts:12"]
        );
    }
}
