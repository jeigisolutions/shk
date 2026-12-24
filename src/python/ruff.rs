use std::path::Path;

use serde::Deserialize;

use crate::schema::{CheckReport, CheckTotals, Diagnostic, Status};
use crate::util::{fallback_error_msg, relativize};

#[derive(Deserialize)]
struct RuffViolation {
    code: Option<String>,
    message: String,
    filename: Option<String>,
    location: Option<RuffLocation>,
    fix: Option<RuffFix>,
}

#[derive(Deserialize)]
struct RuffLocation {
    row: u32,
}

#[derive(Deserialize)]
struct RuffFix {
    message: Option<String>,
}

pub fn parse_ruff_json(
    stdout: &str,
    stderr: &str,
    exit_code: i32,
    duration_s: f64,
    cwd: Option<&Path>,
) -> CheckReport {
    let trimmed = stdout.trim();
    if let Ok(items) = serde_json::from_str::<Vec<RuffViolation>>(trimmed) {
        let errors: Vec<Diagnostic> = items
            .into_iter()
            .map(|v| Diagnostic {
                code: v.code,
                file: v.filename.map(|f| relativize(&f, cwd)),
                line: v.location.map(|l| l.row),
                msg: v.message.trim().to_string(),
                label: None,
                help: v
                    .fix
                    .and_then(|fx| fx.message)
                    .map(|m| m.trim().to_string())
                    .filter(|m| !m.is_empty()),
                suggestion: None,
            })
            .collect();

        let status = if exit_code == 0 && errors.is_empty() {
            Status::Pass
        } else {
            Status::Fail
        };

        return CheckReport {
            status,
            phase: None,
            totals: CheckTotals {
                errors: errors.len(),
                warnings: 0,
                duration_s,
            },
            errors,
            warnings: Vec::new(),
        };
    }

    if exit_code == 0 {
        return CheckReport::pass_empty(duration_s);
    }

    let msg = fallback_error_msg(stderr, stdout, format!("ruff exited with code {exit_code}"));
    CheckReport::fail_single(msg, duration_s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ruff_violations_and_relativizes_paths() {
        let raw = r#"[
            {
                "code": "F401",
                "message": "`os` imported but unused",
                "filename": "/repo/src/app.py",
                "location": {"row": 1, "column": 8},
                "fix": {"message": "Remove unused import: `os`"}
            }
        ]"#;
        let r = parse_ruff_json(raw, "", 1, 0.02, Some(Path::new("/repo")));
        assert_eq!(r.status, Status::Fail);
        assert_eq!(r.totals.errors, 1);
        assert_eq!(r.errors[0].code.as_deref(), Some("F401"));
        assert_eq!(r.errors[0].file.as_deref(), Some("src/app.py"));
        assert_eq!(r.errors[0].line, Some(1));
        assert_eq!(
            r.errors[0].help.as_deref(),
            Some("Remove unused import: `os`")
        );
    }

    #[test]
    fn parses_clean_ruff_run() {
        let r = parse_ruff_json("[]", "", 0, 0.01, None);
        assert_eq!(r.status, Status::Pass);
        assert_eq!(r.totals.errors, 0);
        assert!(r.errors.is_empty());
    }
}
