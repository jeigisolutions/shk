use serde::Serialize;

pub const LOG_FORMAT_ARG: &str = "--format=%h%x1f%cs%x1f%an%x1f%s";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GitLogReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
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

    let Some(first) = raw_rows.first() else {
        return GitLogReport {
            author: None,
            date: None,
            cols: Vec::new(),
            rows: Vec::new(),
        };
    };
    let author = raw_rows
        .iter()
        .all(|r| r.2 == first.2)
        .then(|| first.2.clone());
    let date =
        (raw_rows.len() > 1 && raw_rows.iter().all(|r| r.1 == first.1)).then(|| first.1.clone());
    let mut cols = vec!["sha"];
    if date.is_none() {
        cols.push("date");
    }
    if author.is_none() {
        cols.push("author");
    }
    cols.push("subject");
    let rows = raw_rows
        .into_iter()
        .map(|(sha, day, name, subject)| {
            let mut row = vec![sha];
            if date.is_none() {
                row.push(day);
            }
            if author.is_none() {
                row.push(name);
            }
            row.push(subject);
            row
        })
        .collect();
    GitLogReport {
        author,
        date,
        cols,
        rows,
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

    #[test]
    fn shares_dates_independently_of_authors_without_shortening_subjects() {
        let input = "a\x1f2026-12-20\x1fA\x1ffirst\nb\x1f2026-12-20\x1fB\x1fsecond — café";
        let value = serde_json::to_value(parse_log_output(input)).unwrap();
        assert_eq!(
            value,
            serde_json::json!({"date":"2026-12-20","cols":["sha","author","subject"],"rows":[["a","A","first"],["b","B","second — café"]]})
        );
        let shared =
            serde_json::to_value(parse_log_output(&input.replace("\x1fB", "\x1fA"))).unwrap();
        assert_eq!(shared["cols"], serde_json::json!(["sha", "subject"]));
        assert_eq!(shared["rows"][1][1], "second — café");
        assert_eq!(
            serde_json::to_value(parse_log_output("")).unwrap(),
            serde_json::json!({"rows":[]})
        );
    }
}
