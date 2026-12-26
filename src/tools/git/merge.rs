use crate::extraction::diagnostics::unparsed_diagnostic;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GitMergeReport {
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strategy: Option<&'static str>,
    #[serde(skip_serializing_if = "is_zero")]
    pub files_changed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub insertions: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub deletions: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub msg: Option<String>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

pub fn parse_merge_output(stdout: &str, stderr: &str, exit_code: i32) -> GitMergeReport {
    let combined = format!("{stdout}\n{stderr}");

    if exit_code == 0 && combined.contains("Already up to date.") {
        return GitMergeReport {
            status: "up_to_date",
            strategy: None,
            files_changed: 0,
            insertions: 0,
            deletions: 0,
            conflicts: Vec::new(),
            msg: None,
        };
    }

    let mut conflicts = Vec::new();
    let mut strategy = None;
    let mut files_changed = 0;
    let mut insertions = 0;
    let mut deletions = 0;

    for line in combined.lines() {
        let trimmed = line.trim();
        if trimmed == "Fast-forward" {
            strategy = Some("fast-forward");
        } else if trimmed.starts_with("Merge made by ") {
            strategy = Some("merge");
        } else if trimmed.starts_with("CONFLICT (") {
            if let Some(path) = extract_conflict_path(trimmed) {
                conflicts.push(path);
            } else {
                conflicts.push(trimmed.to_string());
            }
        } else if trimmed.contains(" file changed") || trimmed.contains(" files changed") {
            parse_diffstat_summary(trimmed, &mut files_changed, &mut insertions, &mut deletions);
        }
    }

    if !conflicts.is_empty() {
        return GitMergeReport {
            status: "conflict",
            strategy,
            files_changed,
            insertions,
            deletions,
            conflicts,
            msg: None,
        };
    }

    if exit_code == 0 {
        return GitMergeReport {
            status: "ok",
            strategy,
            files_changed,
            insertions,
            deletions,
            conflicts: Vec::new(),
            msg: None,
        };
    }

    let err_msg = unparsed_diagnostic(
        stderr,
        stdout,
        format!("git merge exited with code {exit_code}"),
    );

    GitMergeReport {
        status: "fail",
        strategy,
        files_changed: 0,
        insertions: 0,
        deletions: 0,
        conflicts: Vec::new(),
        msg: Some(err_msg),
    }
}

fn extract_conflict_path(line: &str) -> Option<String> {
    if let Some((_, rest)) = line.rsplit_once(" in ") {
        let p = rest.trim();
        if !p.is_empty() {
            return Some(p.to_string());
        }
    }
    None
}

fn parse_diffstat_summary(
    line: &str,
    files_changed: &mut usize,
    insertions: &mut usize,
    deletions: &mut usize,
) {
    for (n, label) in crate::extraction::diagnostics::parse_count_pairs(line) {
        if label.starts_with("file") {
            *files_changed = n;
        } else if label.starts_with("insertion") {
            *insertions = n;
        } else if label.starts_with("deletion") {
            *deletions = n;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fast_forward_merge() {
        let out = "\
Updating a1b2c3d..e4f5a6b
Fast-forward
 src/a.rs | 12 ++++++------
 src/b.rs |  4 ++++
 2 files changed, 10 insertions(+), 6 deletions(-)
";
        let r = parse_merge_output(out, "", 0);
        assert_eq!(r.status, "ok");
        assert_eq!(r.strategy, Some("fast-forward"));
        assert_eq!(r.files_changed, 2);
        assert_eq!(r.insertions, 10);
        assert_eq!(r.deletions, 6);
    }

    #[test]
    fn parses_conflict_merge() {
        let out = "\
Auto-merging src/ui.rs
CONFLICT (content): Merge conflict in src/ui.rs
Automatic merge failed; fix conflicts and then commit the result.
";
        let r = parse_merge_output(out, "", 1);
        assert_eq!(r.status, "conflict");
        assert_eq!(r.conflicts, vec!["src/ui.rs"]);
    }
}
