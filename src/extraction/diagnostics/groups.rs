use crate::contracts::captured::CapturedOutput;
use serde_json::{Value, json};
use std::collections::HashMap;

/// Only group diagnostics when the complete native text can be verified against a report.
pub(crate) fn diagnostic_text(out: &CapturedOutput) -> Option<&str> {
    if out.exit_code == 0 || !out.stderr.is_empty() || out.stdout.contains(['\x1b', '\u{fffd}']) {
        return None;
    }
    Some(&out.stdout)
}

/// Preserve first-seen order and every occurrence, even for identical positions.
#[derive(Default)]
pub(crate) struct Groups {
    files: Vec<String>,
    file_ids: HashMap<String, usize>,
    indices: HashMap<Vec<String>, usize>,
    rows: Vec<(Vec<String>, Vec<Vec<Value>>)>,
    count: usize,
}

impl Groups {
    pub(crate) fn push(&mut self, fields: Vec<String>, path: String, mut position: Vec<Value>) {
        let id = *self.file_ids.entry(path.clone()).or_insert_with(|| {
            self.files.push(path);
            self.files.len() - 1
        });
        position.insert(0, json!(id));
        let index = *self.indices.entry(fields.clone()).or_insert_with(|| {
            self.rows.push((fields, Vec::new()));
            self.rows.len() - 1
        });
        self.rows[index].1.push(position);
        self.count += 1;
    }

    pub(crate) fn finish(self, cols: &[&str]) -> Option<Value> {
        if self.count == 0 {
            return None;
        }
        let rows: Vec<_> = self
            .rows
            .into_iter()
            .map(|(fields, points)| {
                let mut row: Vec<Value> = fields.into_iter().map(Value::String).collect();
                row.push(json!(points));
                row
            })
            .collect();
        Some(json!({"count":self.count,"files":self.files,"cols":cols,"issues":rows}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interleaved_groups_preserve_file_order_and_duplicate_positions() {
        let mut groups = Groups::default();
        for (code, file, line) in [("B", "z", 8), ("A", "a", 3), ("B", "z", 8), ("B", "a", 5)] {
            groups.push(vec![code.into()], file.into(), vec![json!(line)]);
        }
        assert_eq!(
            groups.finish(&["code", "locations"]).unwrap(),
            json!({
                "count":4, "files":["z","a"], "cols":["code","locations"],
                "issues":[["B",[[0,8],[0,8],[1,5]]],["A",[[1,3]]]]
            })
        );
    }

    #[test]
    fn unverified_native_text_is_never_grouped() {
        for (exit_code, stdout, stderr) in [
            (0, "clean", ""),
            (1, "warning", "unaccounted detail"),
            (1, "\x1b[31merror", ""),
            (1, "invalid \u{fffd}", ""),
        ] {
            let out = CapturedOutput {
                exit_code,
                stdout: stdout.into(),
                stderr: stderr.into(),
                duration_s: 0.0,
            };
            assert!(diagnostic_text(&out).is_none());
        }
    }
}
