//! Parse JVM test suites and validate their declared counts against individual test cases.
use super::{Tests, count, document};
use roxmltree::Node;
use serde_json::{Value, json};

pub(crate) fn parse_reports(reports: &[String]) -> Option<Tests> {
    let mut tests = Tests::default();
    for xml in reports {
        parse_suite(document(xml)?.root_element(), &mut tests)?;
    }
    (tests.total > 0).then_some(tests)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_the_entire_batch_if_a_later_suite_has_conflicting_outcomes() {
        let valid = r#"<testsuite tests="1" failures="0" errors="0" skipped="0"><testcase name="first"/></testsuite>"#;
        let invalid = r#"<testsuite tests="1" failures="0" errors="0" skipped="1"><testcase name="second"><skipped/><skipped/></testcase></testsuite>"#;
        assert!(parse_reports(&[valid.into(), invalid.into()]).is_none());
        assert_eq!(
            parse_reports(&[valid.into()]).unwrap().summary(0),
            Some(json!({"passed":1}))
        );
    }
}
