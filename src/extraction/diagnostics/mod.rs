//! Normalize paths, count occurrences and group diagnostics without discarding locations.

pub mod groups;

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::contracts::schema::WarningGroup;

pub fn relativize(path: &str, cwd: Option<&Path>) -> String {
    if let Some(base) = cwd
        && let Ok(rel) = Path::new(path).strip_prefix(base)
        && let Some(s) = rel.to_str()
    {
        return s.to_string();
    }
    path.to_string()
}

pub fn group_warnings(
    items: Vec<(Option<String>, String, String, Option<u32>)>,
) -> Vec<WarningGroup> {
    group_diagnostics(items.into_iter().map(|(code, msg, file, line)| {
        let location = match line {
            Some(l) if !file.is_empty() => format!("{file}:{l}"),
            _ => file,
        };
        (code, msg, location)
    }))
}

pub fn group_diagnostics(
    items: impl IntoIterator<Item = (Option<String>, String, String)>,
) -> Vec<WarningGroup> {
    let mut by_key: HashMap<(Option<String>, String), (usize, Vec<String>)> = HashMap::new();
    for (code, msg, location) in items {
        let entry = by_key.entry((code, msg)).or_insert_with(|| (0, Vec::new()));
        entry.0 += 1;
        if !location.is_empty() {
            entry.1.push(location);
        }
    }

    let mut groups: Vec<WarningGroup> = by_key
        .into_iter()
        .map(|((code, msg), (count, mut locations))| {
            if locations.len() > 1 {
                let mut seen = HashSet::new();
                locations.retain(|loc| seen.insert(loc.clone()));
            }
            WarningGroup {
                code,
                msg,
                count,
                locations,
            }
        })
        .collect();
    groups.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.msg.cmp(&b.msg))
            .then_with(|| a.code.cmp(&b.code))
    });
    groups
}

pub fn parse_count_pairs(s: &str) -> Vec<(usize, &str)> {
    s.split(',')
        .filter_map(|part| {
            let mut tokens = part.split_whitespace();
            let n = tokens.next()?.parse::<usize>().ok()?;
            let label = tokens.next()?;
            Some((n, label))
        })
        .collect()
}

pub fn build_check_report(
    exit_code: i32,
    duration_s: f64,
    errors: Vec<crate::contracts::schema::Diagnostic>,
    warn_raw: Vec<(Option<String>, String, String, Option<u32>)>,
) -> crate::contracts::schema::CheckReport {
    let total_warnings = warn_raw.len();
    let warnings = group_warnings(warn_raw);
    let status = if exit_code == 0 && errors.is_empty() {
        crate::contracts::schema::Status::Pass
    } else {
        crate::contracts::schema::Status::Fail
    };
    crate::contracts::schema::CheckReport {
        status,
        phase: None,
        totals: crate::contracts::schema::CheckTotals {
            errors: errors.len(),
            warnings: total_warnings,
            duration_s,
        },
        errors,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostics_keep_occurrence_counts_separate_from_distinct_locations() {
        let warning = |code: &str, file: &str, line| {
            (
                Some(code.to_owned()),
                "unused".into(),
                file.to_owned(),
                line,
            )
        };
        let report = build_check_report(
            2,
            0.25,
            vec![],
            vec![
                warning("B", "a.rs", Some(3)),
                warning("A", "b.rs", Some(9)),
                warning("A", "b.rs", Some(9)),
                warning("A", "a.rs", None),
                warning("B", "", None),
            ],
        );
        assert_eq!(report.status, crate::contracts::schema::Status::Fail);
        assert_eq!(report.totals.warnings, 5);
        assert_eq!(report.warnings.len(), 2);
        let first = &report.warnings[0];
        assert_eq!(first.code.as_deref(), Some("A"));
        assert_eq!(first.count, 3);
        assert_eq!(first.locations, ["b.rs:9", "a.rs"]);
        assert_eq!(report.warnings[1].locations, ["a.rs:3"]);
    }

    #[test]
    fn relativize_respects_directory_boundaries() {
        let base = Some(Path::new("pkg"));
        assert_eq!(relativize("pkg/main.rs", base), "main.rs");
        assert_eq!(relativize("pkg-extra/main.rs", base), "pkg-extra/main.rs");
        assert_eq!(relativize("pkg/main.rs", None), "pkg/main.rs");
    }
}

/// Preserve both diagnostic streams when no structured error was recognized.
pub fn unparsed_diagnostic(stderr: &str, stdout: &str, default_msg: String) -> String {
    let err_t = stderr.trim();
    let out_t = stdout.trim();
    match (err_t.is_empty(), out_t.is_empty()) {
        (true, true) => default_msg,
        (false, true) => err_t.to_string(),
        (true, false) => out_t.to_string(),
        (false, false) => format!("{err_t}\n{out_t}"),
    }
}

#[cfg(test)]
mod fallback_tests {
    use super::*;

    #[test]
    fn fallback_preserves_multiline_unseen_error() {
        let stderr = (1..=15)
            .map(|i| format!("unseen error line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let detail = "界".repeat(16_001);
        let stderr = format!("{stderr}\n{detail}\nlast stderr detail");
        let msg = unparsed_diagnostic(&stderr, "stdout detail", "default".to_string());
        assert!(msg.contains("unseen error line 1"));
        assert!(msg.contains("unseen error line 15"));
        assert!(msg.contains(&detail));
        assert!(msg.contains("last stderr detail"));
        assert!(msg.contains("stdout detail"));
    }

    #[test]
    fn fallback_orders_both_streams_and_only_defaults_if_both_are_blank() {
        for (err, out, expected) in [
            (" err\n", " out\n", "err\nout"),
            (" ", "out", "out"),
            ("err", "", "err"),
            ("\n", " ", "default"),
        ] {
            assert_eq!(unparsed_diagnostic(err, out, "default".into()), expected);
        }
    }
}
