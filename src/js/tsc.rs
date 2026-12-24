use std::path::Path;

use crate::schema::{CheckReport, CheckTotals, Diagnostic, Status};
use crate::util::{fallback_error_msg, relativize};

/// Parses `tsc --pretty false` output:
/// `src/app.ts(14,5): error TS2322: Type 'string' is not assignable to type 'number'.`
/// Also supports colon style `src/app.ts:14:5 - error TS2322: ...`.
pub fn parse_tsc_output(
    stdout: &str,
    stderr: &str,
    exit_code: i32,
    duration_s: f64,
    cwd: Option<&Path>,
) -> CheckReport {
    let mut errors = Vec::new();

    for stream in [stdout, stderr] {
        let mut lines = stream.lines().peekable();
        while let Some(raw) = lines.next() {
            if let Some(mut diag) = parse_tsc_line(raw.trim(), cwd) {
                while let Some(detail) = lines.next_if(|s| s.starts_with(char::is_whitespace)) {
                    diag.msg.push('\n');
                    diag.msg.push_str(detail);
                }
                errors.push(diag);
            }
        }
    }

    if exit_code != 0 && errors.is_empty() {
        let msg = fallback_error_msg(stderr, stdout, format!("tsc exited with code {exit_code}"));
        return CheckReport::fail_single(msg, duration_s);
    }

    let status = if exit_code == 0 && errors.is_empty() {
        Status::Pass
    } else {
        Status::Fail
    };

    CheckReport {
        status,
        phase: None,
        totals: CheckTotals {
            errors: errors.len(),
            warnings: 0,
            duration_s,
        },
        errors,
        warnings: Vec::new(),
    }
}

fn parse_tsc_line(line: &str, cwd: Option<&Path>) -> Option<Diagnostic> {
    let (file, line_num, rest) = if let Some((loc, rest)) = line.split_once("): error ")
        && let Some((file, coords)) = loc.rsplit_once('(')
        && let Some((line_str, _col)) = coords.split_once(',')
        && let Ok(line_num) = line_str.parse::<u32>()
    {
        (file, line_num, rest)
    } else if let Some((loc, rest)) = line.split_once(" - error ")
        && let Some((file_line, _col)) = loc.rsplit_once(':')
        && let Some((file, line_str)) = file_line.rsplit_once(':')
        && let Ok(line_num) = line_str.parse::<u32>()
    {
        (file, line_num, rest)
    } else {
        return None;
    };

    let (code, msg) = rest.split_once(": ")?;
    Some(Diagnostic {
        code: Some(code.trim().to_string()),
        file: Some(relativize(file.trim(), cwd)),
        line: Some(line_num),
        msg: msg.trim().to_string(),
        label: None,
        help: None,
        suggestion: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tsc_errors() {
        let out = "src/app.ts(14,5): error TS2322: Type 'string' is not assignable to type 'number'.\n  Types of property 'id' are incompatible.\n\
                   src/util.ts:9:3 - error TS2304: Cannot find name 'foo'.\n";
        let r = parse_tsc_output(out, "", 2, 0.35, None);
        assert_eq!(r.status, Status::Fail);
        assert_eq!(r.totals.errors, 2);
        assert_eq!(r.errors[0].code.as_deref(), Some("TS2322"));
        assert_eq!(r.errors[0].file.as_deref(), Some("src/app.ts"));
        assert_eq!(r.errors[0].line, Some(14));
        assert!(
            r.errors[0]
                .msg
                .contains("Types of property 'id' are incompatible.")
        );
        assert!(!r.errors[0].msg.contains("Cannot find name"));
        assert_eq!(r.errors[1].code.as_deref(), Some("TS2304"));
        assert_eq!(r.errors[1].line, Some(9));
    }

    #[test]
    fn parses_clean_tsc() {
        let r = parse_tsc_output("", "", 0, 0.2, None);
        assert_eq!(r.status, Status::Pass);
        assert_eq!(r.totals.errors, 0);
    }
}
