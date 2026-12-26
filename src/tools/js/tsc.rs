//! Group repeated TypeScript diagnostics only when the entire report is understood.
use std::collections::{BTreeMap, HashMap};

use serde::Serialize;

use crate::contracts::captured::CapturedOutput;

pub fn supported(args: &[String]) -> bool {
    let mut check = false;
    for (i, arg) in args.iter().enumerate() {
        let lower = arg.to_ascii_lowercase();
        match lower.split('=').next().unwrap_or_default() {
            "--noemit" if lower == "--noemit" => {
                if args
                    .get(i + 1)
                    .is_some_and(|s| s.eq_ignore_ascii_case("false"))
                {
                    return false;
                }
                check = true;
            }
            "--noemit"
            | "--pretty"
            | "-b"
            | "--build"
            | "--watch"
            | "-w"
            | "--help"
            | "-h"
            | "--version"
            | "-v"
            | "--init"
            | "--all"
            | "--showconfig"
            | "--listfiles"
            | "--listfilesonly"
            | "--listemittedfiles"
            | "--explainfiles"
            | "--traceresolution"
            | "--diagnostics"
            | "--extendeddiagnostics"
            | "--generatetrace"
            | "--locale"
            | "--format"
            | "--json"
            | "--" => return false,
            _ if arg.starts_with('@') => return false,
            _ => {}
        }
    }
    check
}

#[derive(Serialize)]
struct Error<'a> {
    code: &'a str,
    msg: String,
    locations: BTreeMap<&'a str, Vec<[u32; 2]>>,
}

#[derive(Serialize)]
pub struct Report<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    root: Option<&'a str>,
    errors: Vec<Error<'a>>,
}

struct Diagnostic<'a> {
    file: &'a str,
    position: [u32; 2],
    code: &'a str,
    message: String,
}

fn diagnostic(line: &str) -> Option<Diagnostic<'_>> {
    let (source, rest) = line.split_once("): error ")?;
    let (file, position) = source.rsplit_once('(')?;
    let (line, column) = position.split_once(',')?;
    let (code, message) = rest.split_once(": ")?;
    let number = code.strip_prefix("TS")?;
    if file.is_empty()
        || number.is_empty()
        || !number.bytes().all(|b| b.is_ascii_digit())
        || message.is_empty()
    {
        return None;
    }
    Some(Diagnostic {
        file,
        position: [line.parse().ok()?, column.parse().ok()?],
        code,
        message: message.to_owned(),
    })
}

fn common_dir<'a>(rows: &[Diagnostic<'a>]) -> Option<&'a str> {
    let first = rows.first()?.file;
    let mut dir = first.rsplit_once('/')?.0;
    for row in rows {
        while !row
            .file
            .strip_prefix(dir)
            .is_some_and(|tail| tail.starts_with('/'))
        {
            dir = dir.rsplit_once('/')?.0;
        }
    }
    if dir.is_empty() || rows.iter().all(|row| row.file == first) {
        return None;
    }
    Some(dir)
}

pub fn extract(out: &CapturedOutput) -> Option<Report<'_>> {
    if out.exit_code == 0 || !out.stderr.is_empty() {
        return None;
    }
    let text = &out.stdout;
    if text.contains(['\x1b', '\u{fffd}']) {
        return None;
    }
    let mut rows = Vec::<Diagnostic>::new();
    for line in text.lines() {
        if let Some(row) = diagnostic(line) {
            rows.push(row);
        } else if line.starts_with("  ") && !line.trim().is_empty() {
            let msg = &mut rows.last_mut()?.message;
            msg.push('\n');
            msg.push_str(line);
        } else {
            return None;
        }
    }
    let root = common_dir(&rows);
    let mut indices = HashMap::new();
    let mut errors = Vec::<Error>::new();
    for row in &rows {
        let index = *indices.entry((row.code, &row.message)).or_insert_with(|| {
            errors.push(Error {
                code: row.code,
                msg: row.message.clone(),
                locations: BTreeMap::new(),
            });
            errors.len() - 1
        });
        let file = match root {
            Some(dir) => row.file.strip_prefix(dir)?.strip_prefix('/')?,
            None => row.file,
        };
        errors[index]
            .locations
            .entry(file)
            .or_default()
            .push(row.position);
    }
    if errors.len() == rows.len() {
        return None;
    }
    Some(Report { root, errors })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_repetitions_are_extracted_before_the_size_decision() {
        let out = CapturedOutput {
            exit_code: 2,
            stdout: "a.ts(1,1): error TS1: x\na.ts(2,1): error TS1: x\n".into(),
            stderr: String::new(),
            duration_s: 0.0,
        };
        let report = extract(&out).unwrap();
        assert_eq!(report.errors.len(), 1);
        assert_eq!(report.errors[0].locations["a.ts"], [[1, 1], [2, 1]]);
    }
}
