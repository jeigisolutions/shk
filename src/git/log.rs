use serde::Serialize;

pub const LOG_FORMAT_ARG: &str = "--format=%h%x1f%cs%x1f%an%x1f%s";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GitLogReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cols: Vec<&'static str>,
    pub rows: Vec<Vec<String>>,
}

pub fn parse_log_output(stdout: &str) -> GitLogReport {
    let mut raw_rows: Vec<(String, String, String, String)> = Vec::new();
    for line in stdout.lines() {
        let mut parts = line.splitn(4, '\x1f');
        let (Some(sha), Some(date), Some(author), Some(subject)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if sha.is_empty() {
            continue;
        }
        raw_rows.push((
            sha.to_string(),
            date.to_string(),
            author.to_string(),
            subject.to_string(),
        ));
    }

    if raw_rows.is_empty() {
        return GitLogReport {
            author: None,
            cols: Vec::new(),
            rows: Vec::new(),
        };
    }

    let first_author = &raw_rows[0].2;
    let single_author = raw_rows.iter().all(|r| &r.2 == first_author);

    if single_author {
        let author = first_author.clone();
        let rows = raw_rows
            .into_iter()
            .map(|(sha, date, _a, subject)| vec![sha, date, subject])
            .collect();
        GitLogReport {
            author: Some(author),
            cols: vec!["sha", "date", "subject"],
            rows,
        }
    } else {
        let rows = raw_rows
            .into_iter()
            .map(|(sha, date, author, subject)| vec![sha, date, author, subject])
            .collect();
        GitLogReport {
            author: None,
            cols: vec!["sha", "date", "author", "subject"],
            rows,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hoists_single_author_into_compact_rows() {
        let raw = "a1b2c3d\x1f2026-12-20\x1fjeigi.solutions\x1fAdd git reducer\n\
                   e4f5a6b\x1f2026-12-19\x1fjeigi.solutions\x1fInitial shk\n";
        let r = parse_log_output(raw);
        assert_eq!(r.author.as_deref(), Some("jeigi.solutions"));
        assert_eq!(r.cols, vec!["sha", "date", "subject"]);
        assert_eq!(r.rows.len(), 2);
        assert_eq!(r.rows[0], vec!["a1b2c3d", "2026-12-20", "Add git reducer"]);
    }

    #[test]
    fn keeps_author_column_when_multiple_authors() {
        let raw = "a1b2c3d\x1f2026-12-20\x1falice\x1fFeat A\n\
                   e4f5a6b\x1f2026-12-19\x1fbob\x1fFeat B\n";
        let r = parse_log_output(raw);
        assert!(r.author.is_none());
        assert_eq!(r.cols, vec!["sha", "date", "author", "subject"]);
        assert_eq!(r.rows[1], vec!["e4f5a6b", "2026-12-19", "bob", "Feat B"]);
    }
}
