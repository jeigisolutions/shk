//! JUnit XML primitives and test totals. Callers validate their own report dialect.
pub mod java;

use roxmltree::{Document, Node, ParsingOptions};
use serde_json::{Value, json};

pub(crate) fn document(xml: &str) -> Option<Document<'_>> {
    let doc = Document::parse_with_options(
        xml,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: 1_000_000,
        },
    )
    .ok()?;
    doc.root_element().has_tag_name("testsuite").then_some(doc)
}

pub(crate) fn count(suite: Node<'_, '_>, key: &str) -> Option<usize> {
    suite.attribute(key)?.parse().ok()
}

#[derive(Default)]
pub(crate) struct Tests {
    pub(crate) total: usize,
    pub(crate) skipped: usize,
    pub(crate) errors: usize,
    pub(crate) traces: Vec<String>,
    pub(crate) failures: Vec<Value>,
}

impl Tests {
    pub(crate) fn summary(self, code: i32) -> Option<Value> {
        if self.total == 0 || (code == 0) != self.failures.is_empty() {
            return None;
        }
        let passed = self.total.checked_sub(self.skipped + self.failures.len())?;
        let mut value = json!({"passed":passed});
        if self.skipped != 0 {
            value["skipped"] = self.skipped.into();
        }
        if !self.failures.is_empty() {
            value["failed"] = self.failures.len().into();
            value["failures"] = self.failures.into();
        }
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn require_a_suite_root_and_reject_document_types() {
        assert!(document("<testsuite/>").is_some());
        assert!(document("<testsuites><testsuite/></testsuites>").is_none());
        assert!(
            document(r#"<!DOCTYPE testsuite [<!ENTITY x "test">]><testsuite>&x;</testsuite>"#)
                .is_none()
        );
    }
}
