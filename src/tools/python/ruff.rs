use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::contracts::captured::CapturedOutput;
use crate::contracts::schema::{CheckOutcome, CheckReport};
use crate::extraction::diagnostics::{relativize, unparsed_diagnostic};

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
    column: Option<u32>,
}

#[derive(Deserialize)]
struct RuffFix {
    message: Option<String>,
}

#[derive(Serialize)]
pub struct RuffTable {
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<String>,
    cols: Vec<&'static str>,
    rows: Vec<Vec<Value>>,
}

fn violation_table(items: Vec<RuffViolation>, cwd: Option<&Path>) -> RuffTable {
    let file = items
        .first()
        .and_then(|first| first.filename.as_deref())
        .filter(|path| items.iter().all(|v| v.filename.as_deref() == Some(path)))
        .map(|path| relativize(path, cwd));
    let has_help = items
        .iter()
        .any(|v| v.fix.as_ref().and_then(|f| f.message.as_ref()).is_some());
    let mut cols = vec!["code", "line", "col", "msg"];
    if file.is_none() {
        cols.insert(0, "file");
    }
    if has_help {
        cols.push("help");
    }
    let rows = items
        .into_iter()
        .map(|v| {
            let mut row = Vec::with_capacity(cols.len());
            if file.is_none() {
                row.push(Value::from(v.filename.map(|path| relativize(&path, cwd))));
            }
            row.push(Value::from(v.code));
            row.push(Value::from(v.location.as_ref().map(|loc| loc.row)));
            row.push(Value::from(v.location.and_then(|loc| loc.column)));
            row.push(Value::String(v.message));
            if has_help {
                row.push(Value::from(v.fix.and_then(|f| f.message)));
            }
            row
        })
        .collect();
    RuffTable { file, cols, rows }
}

pub fn extract(captured: &CapturedOutput, cwd: Option<&Path>) -> CheckOutcome<RuffTable> {
    match serde_json::from_str::<Vec<RuffViolation>>(&captured.stdout) {
        Ok(items) if !items.is_empty() => CheckOutcome::Findings(violation_table(items, cwd)),
        Ok(_) if captured.exit_code == 0 => {
            CheckOutcome::Check(CheckReport::pass_empty(captured.duration_s))
        }
        Err(_) if captured.exit_code == 0 => CheckOutcome::Unrecognized,
        _ => {
            let msg = unparsed_diagnostic(
                &captured.stderr,
                &captured.stdout,
                format!("ruff exited with code {}", captured.exit_code),
            );
            CheckOutcome::Check(CheckReport::fail_single(msg, captured.duration_s))
        }
    }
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
        let r = violation_table(serde_json::from_str(raw).unwrap(), Some(Path::new("/repo")));
        assert_eq!(r.file.as_deref(), Some("src/app.py"));
        assert_eq!(r.rows[0][0], "F401");
        assert_eq!(r.rows[0][1], 1);
        assert_eq!(r.rows[0][2], 8);
        assert_eq!(r.rows[0][4], "Remove unused import: `os`");
    }

    #[test]
    fn keeps_every_row_without_an_empty_help_column() {
        let input: Vec<_> = (1..=200)
            .map(|row| {
                serde_json::json!({
                    "filename":"f.py","code":"X1","location":{"row":row},"message":"detail"
                })
            })
            .collect();
        let table = violation_table(
            serde_json::from_value(serde_json::json!(input)).unwrap(),
            None,
        );
        assert_eq!(table.cols, ["code", "line", "col", "msg"]);
        assert_eq!(table.rows.len(), 200);
        assert_eq!(table.rows[199][1], 200);
        assert_eq!(table.rows[199][2], Value::Null);
    }
}
