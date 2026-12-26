use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::contracts::schema::{CheckReport, Diagnostic, Status, WarningGroup};
use crate::extraction::diagnostics::{
    build_check_report, group_warnings, relativize, unparsed_diagnostic,
};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TerraformTotals {
    pub add: usize,
    pub change: usize,
    pub destroy: usize,
    pub duration_s: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TerraformChange {
    pub addr: String,
    pub action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TerraformReport {
    pub status: Status,
    pub totals: TerraformTotals,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<TerraformChange>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<Diagnostic>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<WarningGroup>,
}

impl TerraformReport {
    pub fn fail_single(msg: String, duration_s: f64) -> Self {
        Self {
            status: Status::Fail,
            totals: TerraformTotals {
                add: 0,
                change: 0,
                destroy: 0,
                duration_s,
            },
            changes: Vec::new(),
            errors: vec![Diagnostic {
                code: None,
                file: None,
                line: None,
                msg,
                label: None,
                help: None,
                suggestion: None,
            }],
            warnings: Vec::new(),
        }
    }
}

#[derive(Deserialize)]
struct ValidateOutput {
    #[serde(default)]
    valid: bool,
    #[serde(default)]
    diagnostics: Vec<TfDiag>,
}

#[derive(Deserialize)]
struct TfDiag {
    #[serde(default)]
    severity: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    detail: String,
    #[serde(default)]
    address: Option<String>,
    #[serde(default)]
    range: Option<TfRange>,
}

#[derive(Deserialize)]
struct TfRange {
    #[serde(default)]
    filename: String,
    #[serde(default)]
    start: Option<TfPos>,
}

#[derive(Deserialize)]
struct TfPos {
    line: u32,
}

type WarnTuple = (Option<String>, String, String, Option<u32>);

fn push_tf_diag(
    d: TfDiag,
    cwd: Option<&Path>,
    errors: &mut Vec<Diagnostic>,
    warn_raw: &mut Vec<WarnTuple>,
) {
    let summary = d.summary.trim();
    let detail = d.detail.trim();
    let (code, msg) = if !detail.is_empty() {
        (
            (!summary.is_empty()).then(|| summary.to_string()),
            detail.to_string(),
        )
    } else {
        (None, summary.to_string())
    };

    let file = d
        .range
        .as_ref()
        .map(|r| r.filename.trim())
        .filter(|f| !f.is_empty())
        .map(|f| relativize(f, cwd));
    let line = d.range.and_then(|r| r.start).map(|s| s.line);
    let label = d
        .address
        .map(|a| a.trim().to_string())
        .filter(|a| !a.is_empty());

    if d.severity.eq_ignore_ascii_case("warning") {
        let loc_file = file.or(label).unwrap_or_else(|| "terraform".to_string());
        warn_raw.push((code, msg, loc_file, line));
    } else {
        errors.push(Diagnostic {
            code,
            file,
            line,
            msg,
            label,
            help: None,
            suggestion: None,
        });
    }
}

/// Parses `terraform validate -json` (or `tofu validate -json`) stdout into a `CheckReport`.
pub fn parse_validate_json(
    stdout: &str,
    stderr: &str,
    exit_code: i32,
    duration_s: f64,
    cwd: Option<&Path>,
) -> CheckReport {
    if let Ok(parsed) = serde_json::from_str::<ValidateOutput>(stdout.trim()) {
        let mut errors = Vec::new();
        let mut warn_raw = Vec::new();

        for d in parsed.diagnostics {
            push_tf_diag(d, cwd, &mut errors, &mut warn_raw);
        }

        if !parsed.valid && errors.is_empty() {
            let msg = unparsed_diagnostic(
                stderr,
                stdout,
                format!("terraform validate failed (exit code {exit_code})"),
            );
            errors.push(Diagnostic {
                code: None,
                file: None,
                line: None,
                msg,
                label: None,
                help: None,
                suggestion: None,
            });
        }

        let effective_exit = if parsed.valid && exit_code == 0 { 0 } else { 1 };
        return build_check_report(effective_exit, duration_s, errors, warn_raw);
    }

    if exit_code == 0 {
        return CheckReport::pass_empty(duration_s);
    }

    let msg = unparsed_diagnostic(
        stderr,
        stdout,
        format!("terraform validate exited with code {exit_code}"),
    );
    CheckReport::fail_single(msg, duration_s)
}

/// Parses `terraform plan -json` or `terraform apply -auto-approve -json` NDJSON stream.
pub fn parse_stream_json(
    stdout: &str,
    stderr: &str,
    exit_code: i32,
    duration_s: f64,
    is_apply: bool,
    detailed_exitcode: bool,
    cwd: Option<&Path>,
) -> TerraformReport {
    let mut add = 0usize;
    let mut change = 0usize;
    let mut destroy = 0usize;
    let mut changes: Vec<TerraformChange> = Vec::new();
    let mut errors: Vec<Diagnostic> = Vec::new();
    let mut warn_raw: Vec<WarnTuple> = Vec::new();

    for line in stdout.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let Some(msg_type) = val.get("type").and_then(Value::as_str) else {
            continue;
        };

        match msg_type {
            "change_summary" => {
                if let Some(c) = val.get("changes") {
                    add = c.get("add").and_then(Value::as_u64).unwrap_or(0) as usize;
                    change = c.get("change").and_then(Value::as_u64).unwrap_or(0) as usize;
                    destroy = c
                        .get("remove")
                        .or_else(|| c.get("destroy"))
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize;
                }
            }
            "planned_change" if !is_apply => {
                if let Some(ch) = parse_planned_change(&val) {
                    changes.push(ch);
                }
            }
            "apply_complete" if is_apply => {
                if let Some(ch) = parse_apply_hook(&val, false) {
                    changes.push(ch);
                }
            }
            "apply_errored" if is_apply => {
                if let Some(ch) = parse_apply_hook(&val, true) {
                    changes.push(ch);
                }
            }
            "diagnostic" => {
                if let Some(diag_val) = val.get("diagnostic")
                    && let Ok(diag) = serde_json::from_value::<TfDiag>(diag_val.clone())
                {
                    push_tf_diag(diag, cwd, &mut errors, &mut warn_raw);
                }
            }
            _ => {}
        }
    }

    let ok_exit = exit_code == 0 || (!is_apply && detailed_exitcode && exit_code == 2);
    let status = if ok_exit && errors.is_empty() {
        Status::Pass
    } else {
        Status::Fail
    };

    if status == Status::Fail && errors.is_empty() {
        let cmd = if is_apply { "apply" } else { "plan" };
        let msg = unparsed_diagnostic(
            stderr,
            stdout,
            format!("terraform {cmd} exited with code {exit_code}"),
        );
        errors.push(Diagnostic {
            code: None,
            file: None,
            line: None,
            msg,
            label: None,
            help: None,
            suggestion: None,
        });
    }

    let warnings = group_warnings(warn_raw);

    TerraformReport {
        status,
        totals: TerraformTotals {
            add,
            change,
            destroy,
            duration_s,
        },
        changes,
        errors,
        warnings,
    }
}

fn parse_planned_change(val: &Value) -> Option<TerraformChange> {
    let ch = val.get("change")?;
    let action = ch.get("action").and_then(Value::as_str)?.trim();
    if action.is_empty() || matches!(action, "noop" | "read") {
        return None;
    }
    let addr = ch
        .get("resource")
        .and_then(|r| r.get("addr"))
        .and_then(Value::as_str)?
        .trim()
        .to_string();
    let reason = ch
        .get("reason")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    Some(TerraformChange {
        addr,
        action: action.to_string(),
        reason,
        id: None,
    })
}

fn parse_apply_hook(val: &Value, errored: bool) -> Option<TerraformChange> {
    let hook = val.get("hook")?;
    let addr = hook
        .get("resource")
        .and_then(|r| r.get("addr"))
        .and_then(Value::as_str)?
        .trim()
        .to_string();
    let raw_action = hook
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("apply")
        .trim();
    let action = if errored {
        format!("{raw_action} (errored)")
    } else {
        raw_action.to_string()
    };
    let id = hook
        .get("id_value")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    Some(TerraformChange {
        addr,
        action,
        reason: None,
        id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_validate_pass() {
        let raw = r#"{"format_version":"1.0","valid":true,"error_count":0,"warning_count":0,"diagnostics":[]}"#;
        let r = parse_validate_json(raw, "", 0, 0.21, None);
        assert_eq!(r.status, Status::Pass);
        assert_eq!(r.totals.errors, 0);
        assert_eq!(r.totals.warnings, 0);
        assert!(r.errors.is_empty());
    }

    #[test]
    fn parses_validate_errors_and_warnings() {
        let raw = r#"{
            "format_version": "1.0",
            "valid": false,
            "error_count": 1,
            "warning_count": 2,
            "diagnostics": [
                {
                    "severity": "error",
                    "summary": "Reference to undeclared input variable",
                    "detail": "An input variable with the name \"foo\" has not been declared.",
                    "range": {
                        "filename": "/repo/main.tf",
                        "start": { "line": 12, "column": 15, "byte": 240 }
                    }
                },
                {
                    "severity": "warning",
                    "summary": "Deprecated attribute",
                    "detail": "Use new_attr instead.",
                    "range": {
                        "filename": "/repo/a.tf",
                        "start": { "line": 5, "column": 3, "byte": 90 }
                    }
                },
                {
                    "severity": "warning",
                    "summary": "Deprecated attribute",
                    "detail": "Use new_attr instead.",
                    "range": {
                        "filename": "/repo/b.tf",
                        "start": { "line": 9, "column": 3, "byte": 150 }
                    }
                }
            ]
        }"#;
        let r = parse_validate_json(raw, "", 1, 0.34, Some(Path::new("/repo")));
        assert_eq!(r.status, Status::Fail);
        assert_eq!(r.totals.errors, 1);
        assert_eq!(r.totals.warnings, 2);
        assert_eq!(
            r.errors[0].code.as_deref(),
            Some("Reference to undeclared input variable")
        );
        assert_eq!(r.errors[0].file.as_deref(), Some("main.tf"));
        assert_eq!(r.errors[0].line, Some(12));
        assert!(r.errors[0].msg.contains("\"foo\" has not been declared"));
        assert_eq!(r.warnings.len(), 1);
        assert_eq!(r.warnings[0].count, 2);
        assert_eq!(r.warnings[0].locations, vec!["a.tf:5", "b.tf:9"]);
    }

    #[test]
    fn parses_plan_ndjson_changes_and_summary() {
        let ndjson = "\
{\"@level\":\"info\",\"type\":\"version\",\"terraform\":\"1.9.0\"}
{\"@level\":\"info\",\"type\":\"planned_change\",\"change\":{\"resource\":{\"addr\":\"data.local_file.cfg\"},\"action\":\"read\"}}
{\"@level\":\"info\",\"type\":\"planned_change\",\"change\":{\"resource\":{\"addr\":\"terraform_data.app\"},\"action\":\"create\"}}
{\"@level\":\"info\",\"type\":\"planned_change\",\"change\":{\"resource\":{\"addr\":\"terraform_data.db\"},\"action\":\"replace\",\"reason\":\"tainted\"}}
{\"@level\":\"info\",\"type\":\"planned_change\",\"change\":{\"resource\":{\"addr\":\"terraform_data.same\"},\"action\":\"noop\"}}
{\"@level\":\"info\",\"type\":\"change_summary\",\"changes\":{\"add\":2,\"change\":0,\"remove\":1,\"operation\":\"plan\"}}
";
        let r = parse_stream_json(ndjson, "", 0, 1.12, false, false, None);
        assert_eq!(r.status, Status::Pass);
        assert_eq!(r.totals.add, 2);
        assert_eq!(r.totals.change, 0);
        assert_eq!(r.totals.destroy, 1);
        assert_eq!(r.changes.len(), 2);
        assert_eq!(r.changes[0].addr, "terraform_data.app");
        assert_eq!(r.changes[0].action, "create");
        assert_eq!(r.changes[1].addr, "terraform_data.db");
        assert_eq!(r.changes[1].action, "replace");
        assert_eq!(r.changes[1].reason.as_deref(), Some("tainted"));
    }

    #[test]
    fn handles_plan_detailed_exitcode_two_as_pass() {
        let ndjson = r#"{"type":"change_summary","changes":{"add":1,"change":0,"remove":0,"operation":"plan"}}"#;
        let r = parse_stream_json(ndjson, "", 2, 0.5, false, true, None);
        assert_eq!(r.status, Status::Pass);
        assert_eq!(r.totals.add, 1);
    }

    #[test]
    fn parses_apply_complete_and_diagnostic_error() {
        let ndjson = "\
{\"type\":\"planned_change\",\"change\":{\"resource\":{\"addr\":\"terraform_data.a\"},\"action\":\"create\"}}
{\"type\":\"change_summary\",\"changes\":{\"add\":2,\"change\":0,\"remove\":0,\"operation\":\"plan\"}}
{\"type\":\"apply_complete\",\"hook\":{\"resource\":{\"addr\":\"terraform_data.a\"},\"action\":\"create\",\"id_value\":\"abc-123\"}}
{\"type\":\"apply_errored\",\"hook\":{\"resource\":{\"addr\":\"terraform_data.b\"},\"action\":\"create\"}}
{\"type\":\"diagnostic\",\"diagnostic\":{\"severity\":\"error\",\"summary\":\"Provisioner failed\",\"detail\":\"exit status 1\",\"address\":\"terraform_data.b\",\"range\":{\"filename\":\"main.tf\",\"start\":{\"line\":22}}}}
{\"type\":\"change_summary\",\"changes\":{\"add\":1,\"change\":0,\"remove\":0,\"operation\":\"apply\"}}
";
        let r = parse_stream_json(ndjson, "", 1, 2.4, true, false, None);
        assert_eq!(r.status, Status::Fail);
        assert_eq!(r.totals.add, 1);
        assert_eq!(r.changes.len(), 2);
        assert_eq!(r.changes[0].addr, "terraform_data.a");
        assert_eq!(r.changes[0].id.as_deref(), Some("abc-123"));
        assert_eq!(r.changes[1].action, "create (errored)");
        assert_eq!(r.errors.len(), 1);
        assert_eq!(r.errors[0].code.as_deref(), Some("Provisioner failed"));
        assert_eq!(r.errors[0].file.as_deref(), Some("main.tf"));
        assert_eq!(r.errors[0].line, Some(22));
        assert_eq!(r.errors[0].label.as_deref(), Some("terraform_data.b"));
    }

    #[test]
    fn falls_back_on_non_json_failure() {
        let r = parse_stream_json(
            "",
            "Error: Backend initialization required",
            1,
            0.1,
            false,
            false,
            None,
        );
        assert_eq!(r.status, Status::Fail);
        assert_eq!(r.errors.len(), 1);
        assert!(r.errors[0].msg.contains("Backend initialization required"));
    }

    #[test]
    fn keeps_long_diagnostics_and_every_warning_group_and_location() {
        let detail = "é".repeat(2048);
        let mut diagnostics = vec![serde_json::json!({
            "severity": "error", "summary": "Invalid expression", "detail": detail
        })];
        for group in 1..=21 {
            for line in [1, 2, 3, 4, 4] {
                diagnostics.push(serde_json::json!({
                    "severity": "warning",
                    "summary": format!("Deprecated setting {group}"),
                    "detail": format!("Replace setting {group}"),
                    "range": {"filename": "main.tf", "start": {"line": line, "column": 1}}
                }));
            }
        }
        let raw = serde_json::json!({
            "format_version": "1.0", "valid": false, "error_count": 1, "warning_count": 105,
            "diagnostics": diagnostics
        });
        let result = parse_validate_json(&raw.to_string(), "", 1, 0.1, None);
        assert!(result.errors[0].msg.contains(&detail));
        assert_eq!(result.warnings.len(), 21);
        for warning in result.warnings {
            assert_eq!(warning.count, 5);
            assert_eq!(
                warning.locations,
                ["main.tf:1", "main.tf:2", "main.tf:3", "main.tf:4"]
            );
        }
    }
}
