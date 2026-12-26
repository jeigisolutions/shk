use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GitStatusReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "is_zero")]
    pub ahead: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub behind: usize,
    #[serde(skip_serializing_if = "is_false")]
    pub clean: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub staged: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub modified: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub deleted: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub untracked: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub conflicted: Vec<String>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Parses `git status --porcelain=v2 --branch` output into compact structured JSON.
pub fn parse_porcelain_v2(stdout: &str) -> GitStatusReport {
    let mut report = GitStatusReport {
        branch: None,
        ahead: 0,
        behind: 0,
        clean: false,
        staged: Vec::new(),
        modified: Vec::new(),
        deleted: Vec::new(),
        untracked: Vec::new(),
        conflicted: Vec::new(),
    };

    for line in stdout.lines() {
        if let Some(head) = line.strip_prefix("# branch.head ") {
            report.branch = Some(head.trim().to_string());
        } else if let Some(ab) = line.strip_prefix("# branch.ab ") {
            for part in ab.split_whitespace() {
                if let Some(n) = part.strip_prefix('+') {
                    report.ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = part.strip_prefix('-') {
                    report.behind = n.parse().unwrap_or(0);
                }
            }
        } else if let Some(path) = line.strip_prefix("? ") {
            report.untracked.push(path.to_string());
        } else if line.starts_with("u ") {
            // Unmerged entry: 10 space-separated fields, then path
            if let Some(path) = nth_field_tail(line, 10) {
                report.conflicted.push(path.to_string());
            }
        } else if line.starts_with("1 ") {
            // Ordinary changed entry: `1 XY sub mH mI mW hH hI path` (8 fields before path)
            let xy = line.get(2..4).unwrap_or("..");
            if let Some(path) = nth_field_tail(line, 8) {
                classify_xy(xy, path, &mut report);
            }
        } else if line.starts_with("2 ") {
            // Renamed/copied entry: `2 XY sub mH mI mW hH hI Xscore path\torigPath` (9 fields before path)
            let xy = line.get(2..4).unwrap_or("..");
            if let Some(paths) = nth_field_tail(line, 9) {
                let display = match paths.split_once('\t') {
                    Some((new_p, orig_p)) => format!("{orig_p} -> {new_p}"),
                    None => paths.to_string(),
                };
                classify_xy(xy, &display, &mut report);
            }
        }
    }

    report.clean = report.staged.is_empty()
        && report.modified.is_empty()
        && report.deleted.is_empty()
        && report.untracked.is_empty()
        && report.conflicted.is_empty();

    report
}

fn classify_xy(xy: &str, path: &str, report: &mut GitStatusReport) {
    let mut chars = xy.chars();
    let x = chars.next().unwrap_or('.');
    let y = chars.next().unwrap_or('.');

    if x != '.' {
        report.staged.push(path.to_string());
    }
    match y {
        'D' => report.deleted.push(path.to_string()),
        '.' => {}
        _ => report.modified.push(path.to_string()),
    }
}

/// Returns the remainder of `line` after skipping `count` whitespace-delimited fields.
fn nth_field_tail(line: &str, count: usize) -> Option<&str> {
    let bytes = line.as_bytes();
    let mut i = 0;
    for _ in 0..count {
        while i < bytes.len() && bytes[i] == b' ' {
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        while i < bytes.len() && bytes[i] != b' ' {
            i += 1;
        }
    }
    while i < bytes.len() && bytes[i] == b' ' {
        i += 1;
    }
    if i < bytes.len() {
        Some(&line[i..])
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_clean_status() {
        let out = "# branch.oid abcdef\n# branch.head main\n# branch.upstream origin/main\n# branch.ab +0 -0\n";
        let r = parse_porcelain_v2(out);
        assert_eq!(r.branch.as_deref(), Some("main"));
        assert!(r.clean);
        assert_eq!(r.ahead, 0);
        assert_eq!(r.behind, 0);
    }

    #[test]
    fn parses_dirty_status_with_rename_and_conflict() {
        let out = "\
# branch.head feat/shk
# branch.ab +2 -1
1 M. N... 100644 100644 100644 aaa bbb src/staged.rs
1 .M N... 100644 100644 100644 aaa bbb src/modified.rs
1 .D N... 100644 100644 000000 aaa bbb src/deleted.rs
2 R. N... 100644 100644 100644 aaa bbb R100 src/new.rs\tsrc/old.rs
u UU N... 100644 100644 100644 100644 aaa bbb ccc src/conflict.rs
? notes.txt
";
        let r = parse_porcelain_v2(out);
        assert!(!r.clean);
        assert_eq!(r.branch.as_deref(), Some("feat/shk"));
        assert_eq!(r.ahead, 2);
        assert_eq!(r.behind, 1);
        assert_eq!(r.staged, vec!["src/staged.rs", "src/old.rs -> src/new.rs"]);
        assert_eq!(r.modified, vec!["src/modified.rs"]);
        assert_eq!(r.deleted, vec!["src/deleted.rs"]);
        assert_eq!(r.conflicted, vec!["src/conflict.rs"]);
        assert_eq!(r.untracked, vec!["notes.txt"]);
    }
}
