//! Factor repeated fields out of npm's default outdated table in one invocation.
pub(crate) mod command;

use crate::contracts::captured::CapturedOutput;
use serde_json::{Value, json};

pub fn supported(args: &[String]) -> bool {
    let Some((cmd, rest)) = args.split_first() else {
        return false;
    };
    if cmd != "outdated" {
        return false;
    }
    let mut flags = rest.iter();
    while let Some(arg) = flags.next() {
        match arg.as_str() {
            "--omit=dev" | "--omit=optional" | "--omit=peer" => {}
            "--omit"
                if matches!(
                    flags.next().map(String::as_str),
                    Some("dev" | "optional" | "peer")
                ) => {}
            s if !s.is_empty() && !s.starts_with('-') => {}
            _ => return false,
        }
    }
    true
}

pub fn extract(out: &CapturedOutput) -> Option<(Value, bool)> {
    // Exit 1 also covers registry errors. Only accept a complete, unambiguous table.
    if out.exit_code != 1 || !out.stderr.is_empty() || !out.stdout.ends_with('\n') {
        return None;
    }
    let mut lines = out.stdout.lines();
    if !lines.next()?.split_ascii_whitespace().eq([
        "Package", "Current", "Wanted", "Latest", "Location", "Depended", "by",
    ]) {
        return None;
    }
    let mut dependent = None;
    let mut rows = Vec::new();
    for line in lines {
        if line.chars().any(char::is_control) {
            return None;
        }
        let mut fields = line.split_ascii_whitespace();
        let row = [
            fields.next()?,
            fields.next()?,
            fields.next()?,
            fields.next()?,
        ];
        let location = fields.next()?;
        let parent = fields.next()?;
        if fields.next().is_some()
            || location.strip_prefix("node_modules/")? != row[0]
            || *dependent.get_or_insert(parent) != parent
        {
            return None;
        }
        rows.push(row);
    }
    Some((
        json!({
            "dependent": dependent?,
            "location":"node_modules/{package}",
            "columns":["package","current","wanted","latest"],
            "rows":rows
        }),
        false,
    ))
}
