//! Only consume complete reports written by this test execution in the default directory.
use super::{Tests, count, document};
use crate::util::MAX_CAPTURE_BYTES;
use roxmltree::Node;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub(super) struct Snapshot {
    dir: &'static str,
    files: BTreeMap<PathBuf, SystemTime>,
}

impl Snapshot {
    pub fn take(dir: &'static str) -> Option<Self> {
        let mut files = BTreeMap::new();
        let mut path = PathBuf::new();
        for part in Path::new(dir).components() {
            path.push(part);
            match fs::symlink_metadata(&path) {
                Ok(meta) if meta.is_dir() => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    return Some(Self { dir, files });
                }
                _ => return None,
            }
        }
        let mut budget = MAX_CAPTURE_BYTES as u64;
        for entry in fs::read_dir(dir).ok()? {
            let entry = entry.ok()?;
            let name = entry.file_name();
            let name = name.to_str()?;
            if !name.starts_with("TEST-") || !name.ends_with(".xml") {
                continue;
            }
            let meta = entry.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            budget = budget.checked_sub(meta.len())?;
            files.insert(entry.path(), meta.modified().ok()?);
        }
        Some(Self { dir, files })
    }

    pub fn reports(&self) -> Option<Tests> {
        let current = Self::take(self.dir)?;
        let mut tests = Tests::default();
        for (path, time) in &current.files {
            // Includes up-to-date tasks and leftovers from partial or failed runs.
            if self.files.get(path).is_some_and(|before| time <= before) {
                return None;
            }
            let xml = fs::read_to_string(path).ok()?;
            let doc = document(&xml)?;
            parse_suite(doc.root_element(), &mut tests)?;
        }
        if tests.total == 0 || Self::take(self.dir)?.files != current.files {
            return None;
        }
        Some(tests)
    }
}

fn parse_suite(suite: Node<'_, '_>, tests: &mut Tests) -> Option<()> {
    let mut cases = 0;
    let mut skipped = 0;
    let mut errors = 0;
    let mut failed = 0;
    for test in suite.children().filter(|n| n.has_tag_name("testcase")) {
        cases += 1;
        let mut outcome = None;
        for node in test.children().filter(Node::is_element) {
            let tag = node.tag_name().name();
            if matches!(tag, "system-out" | "system-err" | "properties") {
                continue;
            }
            if outcome.replace(tag).is_some() {
                return None;
            }
            match tag {
                "skipped" => skipped += 1,
                "failure" | "error" => {
                    if tag == "error" {
                        errors += 1;
                    } else {
                        failed += 1;
                    }
                    tests.failures.push(failure(test, node, &mut tests.traces)?);
                }
                _ => return None,
            }
        }
    }
    if count(suite, "tests")? != cases
        || count(suite, "failures")? != failed
        || count(suite, "errors")? != errors
        || count(suite, "skipped")? != skipped
    {
        return None;
    }
    tests.total += cases;
    tests.skipped += skipped;
    tests.errors += errors;
    Some(())
}

fn failure(test: Node<'_, '_>, node: Node<'_, '_>, traces: &mut Vec<String>) -> Option<Value> {
    let id = format!(
        "{}#{}",
        test.attribute("classname")?,
        test.attribute("name")?
    );
    let kind = node.attribute("type")?;
    let text: String = node
        .children()
        .filter(|n| n.is_text())
        .filter_map(|n| n.text())
        .collect();
    let message = node.attribute("message").unwrap_or_default();
    let message = message
        .strip_prefix(&format!("{kind}: "))
        .unwrap_or(message);
    let mut detail = Vec::new();
    for line in text.lines() {
        let s = line.trim();
        if s == kind || s.strip_prefix(kind).and_then(|v| v.strip_prefix(": ")) == Some(message) {
            continue;
        }
        if let Some(frame) = s.strip_prefix("at ")
            && ((frame.starts_with("jdk.proxy")
                && (frame.ends_with(".processTestClass(Unknown Source)")
                    || frame.ends_with(".processTestDefinition(Unknown Source)")))
                || [
                    "org.junit.",
                    "junit.framework.",
                    "java.base/",
                    "jdk.internal.",
                    "org.gradle.",
                    "worker.org.gradle.process.internal.worker.GradleWorkerMain.",
                    "org.apache.maven.surefire.",
                    "org.apache.tools.ant.",
                ]
                .iter()
                .any(|prefix| frame.starts_with(prefix)))
        {
            continue;
        }
        detail.push(line);
    }
    if message.is_empty() && detail.is_empty() {
        return None;
    }
    let mut value = json!({"test":id,"type":kind,"kind":node.tag_name().name()});
    if !message.is_empty() {
        value["message"] = message.into();
    }
    if !detail.is_empty() {
        value["detail"] = detail.join("\n").into();
    }
    if !text.trim().is_empty() {
        traces.push(text.trim_end().to_owned());
    }
    Some(value)
}
