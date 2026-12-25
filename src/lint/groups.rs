use serde_json::{Value, json};
use std::collections::HashMap;
/// Preserve first-seen order and every occurrence, even for identical positions.
#[derive(Default)]
pub(super) struct Groups {
    files: Vec<String>,
    file_ids: HashMap<String, usize>,
    indices: HashMap<Vec<String>, usize>,
    rows: Vec<(Vec<String>, Vec<Vec<Value>>)>,
    count: usize,
}

impl Groups {
    pub(super) fn push(&mut self, fields: Vec<String>, path: String, mut position: Vec<Value>) {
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

    pub(super) fn finish(self, cols: &[&str]) -> Option<Value> {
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
