//! Biome reports source ranges and related advice as JSON. Its default
//! reporter also includes patches for formatting and import organization.
use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::schema::{CheckReport, emit_json};
use crate::util::{CapturedOutput, relativize};

pub fn detect(args: &[String]) -> Option<usize> {
    if !matches!(args.first()?.as_str(), "lint" | "check") {
        return None;
    }
    for arg in &args[1..] {
        let key = arg.split('=').next()?;
        if matches!(
            key,
            "--reporter"
                | "--reporter-file"
                | "--write"
                | "--fix"
                | "--unsafe"
                | "--apply"
                | "--apply-unsafe"
                | "--stdin-file-path"
                | "--verbose"
                | "--log-file"
                | "--log-level"
                | "--log-kind"
                | "--colors"
                | "--watch"
                | "--help"
                | "--version"
                | "--format"
                | "--json"
                | "--debug"
                | "--explain"
                | "--"
                | "-"
        ) || (key == "--max-diagnostics" && arg != "--max-diagnostics=none")
        {
            return None;
        }
    }
    Some(1)
}

/// Enabling JSON lifts Biome's limit even with an explicit numeric cap.
/// Unlimited checks use both reporters in one process to include proposed edits.
pub fn reporter_flags(args: &[String]) -> &'static [&'static str] {
    if !args.iter().any(|a| a == "--max-diagnostics=none") {
        &["--colors=off"]
    } else if args[0] == "check" {
        &["--colors=off", "--reporter=json", "--reporter=default"]
    } else {
        &["--colors=off", "--reporter=json"]
    }
}

#[derive(Deserialize)]
struct Report {
    summary: Summary,
    diagnostics: Vec<Diagnostic>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Summary {
    errors: usize,
    warnings: usize,
    #[serde(default)]
    infos: usize,
    #[serde(default)]
    diagnostics_not_printed: usize,
    #[serde(default)]
    skipped: usize,
}
#[derive(Deserialize)]
struct Diagnostic {
    severity: String,
    category: String,
    message: String,
    location: Location,
    #[serde(default)]
    advices: Vec<Value>,
}
#[derive(Deserialize)]
struct Location {
    path: String,
    start: Point,
    end: Point,
}
#[derive(Deserialize)]
struct Point {
    line: u32,
    column: u32,
}

type Locations = BTreeMap<String, Vec<Value>>;

fn group(diagnostics: Vec<Diagnostic>) -> Vec<Value> {
    let cwd = std::env::current_dir().ok();
    let mut groups = BTreeMap::<_, Locations>::new();
    for d in diagnostics {
        let loc = d.location;
        let mut range = json!([
            loc.start.line,
            loc.start.column,
            loc.end.line,
            loc.end.column
        ]);
        if !d.advices.is_empty() {
            range = json!({"range":range,"advice":d.advices});
        }
        let file = relativize(&loc.path, cwd.as_deref());
        groups
            .entry((d.severity, d.category, d.message))
            .or_default()
            .entry(file)
            .or_default()
            .push(range);
    }
    groups
        .into_iter()
        .map(|((severity, rule, msg), locations)| {
            json!({
                "severity":severity,"rule":rule,"msg":msg,"locations":locations
            })
        })
        .collect()
}

/// Biome's JSON reporter disables the default diagnostic limit. Parse the
/// displayed sections for ordinary runs and keep the native omitted count.
#[derive(Default)]
struct DisplayReport<'a> {
    sections: Vec<(&'a str, Vec<&'a str>)>,
    summary: Vec<&'a str>,
}

fn display_report(text: &str) -> DisplayReport<'_> {
    let mut report = DisplayReport::default();
    let mut in_section = false;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        if let Some((title, _)) = line
            .split_once(" ━━")
            .filter(|(_, r)| r.chars().all(|c| c == '━'))
        {
            in_section = !matches!(title.trim(), "lint" | "check");
            if in_section {
                report.sections.push((
                    title.trim_end().trim_end_matches(" FIXABLE").trim_end(),
                    vec![],
                ));
            }
        } else if line.starts_with(char::is_whitespace) && in_section {
            report.sections.last_mut().unwrap().1.push(line);
        } else {
            in_section = false;
            report.summary.push(line);
        }
    }
    report
}

fn patch_line(line: &str) -> bool {
    line.contains('│') || line.trim() == "..." || line.ends_with("more lines truncated")
}

fn patches(display: &DisplayReport<'_>) -> Vec<Value> {
    display
        .sections
        .iter()
        .filter_map(|(title, lines)| {
            if !(title.ends_with(" format") || title.contains(" assist/")) {
                return None;
            }
            let diff = lines
                .iter()
                .copied()
                .filter(|l| patch_line(l))
                .collect::<Vec<_>>()
                .join("\n");
            (!diff.is_empty()).then(|| json!({"source":title,"diff":diff}))
        })
        .collect()
}

fn native(text: &str, code: i32) -> Option<Value> {
    let display = display_report(text);
    let mut checked = false;
    let mut count = 0usize;
    let mut omitted = 0usize;
    let mut result = json!({"status":if code == 0 {"pass"} else {"fail"}});
    for line in &display.summary {
        if line.starts_with("Checked ") && line.ends_with("No fixes applied.") {
            checked = true;
        } else if let Some(rest) = line.strip_prefix("Found ") {
            let (n, kind) = rest.split_once(' ')?;
            let field = match kind {
                "error." | "errors." => "errors",
                "warning." | "warnings." => "warnings",
                "info." | "infos." => "infos",
                _ => return None,
            };
            let n = n.parse::<usize>().ok()?;
            count = count.checked_add(n)?;
            result[field] = n.into();
        } else if let Some(n) = line.strip_prefix("Diagnostics not shown: ") {
            omitted = n.trim_end_matches('.').parse().ok()?;
            result["unreported"] = omitted.into();
        } else if !line.starts_with("The number of diagnostics exceeds the limit")
            && !line.trim_start().starts_with("× Some errors were emitted")
        {
            return None;
        }
    }
    if !checked
        || count.checked_sub(omitted)? != display.sections.len()
        || (count == 0 && code != 0)
    {
        return None;
    }
    let mut groups = BTreeMap::<_, Locations>::new();
    for (title, lines) in &display.sections {
        let (source, rule) = title.rsplit_once(' ')?;
        let (first, rest) = lines.split_first()?;
        let (marker, msg) = first.trim().split_once(' ')?;
        let severity = match marker {
            "×" => "error",
            "!" => "warning",
            "i" => "info",
            _ => return None,
        };
        let advice = rest
            .iter()
            .copied()
            .filter(|l| !patch_line(l))
            .map(|l| l.trim().trim_start_matches("i "))
            .collect::<Vec<_>>();
        let locations = groups.entry((severity, rule, msg, advice)).or_default();
        if rule == "format" {
            locations.entry(source.to_owned()).or_default();
        } else {
            let (file_line, col) = source.rsplit_once(':')?;
            let (file, line) = file_line.rsplit_once(':')?;
            locations
                .entry(file.to_owned())
                .or_default()
                .push(json!([line.parse::<u32>().ok()?, col.parse::<u32>().ok()?]));
        }
    }
    if !groups.is_empty() {
        let diagnostics = groups
            .into_iter()
            .map(|((severity, rule, msg, advice), locations)| {
                let mut d =
                    json!({"severity":severity,"rule":rule,"msg":msg,"locations":locations});
                if !advice.is_empty() {
                    d["advice"] = advice.into();
                }
                d
            })
            .collect::<Vec<_>>();
        result["diagnostics"] = diagnostics.into();
    }
    let changes = patches(&display);
    if !changes.is_empty() {
        result["patches"] = changes.into();
    }
    Some(result)
}

fn compact(data: Report, stderr: &str, code: i32) -> Value {
    let s = data.summary;
    let mut result = json!({"status":if code==0 {"pass"} else {"fail"}});
    for (field, n) in [
        ("errors", s.errors),
        ("warnings", s.warnings),
        ("infos", s.infos),
        ("skipped", s.skipped),
        ("unreported", s.diagnostics_not_printed),
    ] {
        if n > 0 {
            result[field] = n.into();
        }
    }
    let changes = patches(&display_report(stderr));
    if !changes.is_empty() {
        result["patches"] = changes.into();
    }
    if !data.diagnostics.is_empty() {
        result["diagnostics"] = group(data.diagnostics).into();
    } else if code != 0 || s.errors + s.warnings + s.infos > 0 {
        result["message"] = stderr.trim().into();
    }
    result
}

pub fn emit(out: &CapturedOutput, pretty: bool) {
    let Some(report) = serde_json::from_str::<Report>(&out.stdout)
        .ok()
        .map(|data| compact(data, &out.stderr, out.exit_code))
        .or_else(|| native(&format!("{}{}", out.stdout, out.stderr), out.exit_code))
    else {
        // Unknown reporter schema or a failure before Biome produced a report.
        print!("{}", out.stdout);
        eprint!("{}", out.stderr);
        return;
    };

    if report == json!({"status":"pass"}) {
        CheckReport::pass_empty(out.duration_s).emit(pretty);
    } else {
        emit_json(&report, pretty);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_unlimited_runs_enable_json_reporting() {
        for cmd in ["lint", "check"] {
            assert_eq!(
                reporter_flags(&[cmd.into(), "src".into()]),
                ["--colors=off"]
            );
            let flags = reporter_flags(&[cmd.into(), "--max-diagnostics=none".into()]);
            assert!(flags.contains(&"--reporter=json"));
            assert_eq!(flags.contains(&"--reporter=default"), cmd == "check");
        }
    }
}
