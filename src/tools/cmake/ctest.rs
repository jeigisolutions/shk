use crate::contracts::captured::CapturedOutput;
use crate::extraction::junit_xml::{Tests, count, document};
use serde_json::{Value, json};

pub(crate) fn supported(args: &[String]) -> bool {
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--output-on-failure"
            | "--rerun-failed"
            | "--stop-on-failure"
            | "--schedule-random" => {}
            "--test-dir" | "-C" | "--build-config" | "-R" | "--tests-regex" | "-E"
            | "--exclude-regex" | "-L" | "--label-regex" | "-LE" | "--label-exclude"
            | "--timeout" | "-j" | "--parallel" => {
                if args.next().is_none_or(|v| v.starts_with('-')) {
                    return false;
                }
            }
            s if s
                .strip_prefix("-j")
                .is_some_and(|v| v.parse::<usize>().is_ok()) => {}
            _ => return false,
        }
    }
    true
}

pub(crate) fn extract(xml: &str, out: &CapturedOutput) -> Option<Value> {
    let doc = document(xml)?;
    let suite = doc.root_element();
    let mut tests = Tests::default();
    let mut console = out.stdout.replace("\r\n", "\n");
    for test in suite.children().filter(|n| n.has_tag_name("testcase")) {
        tests.total += 1;
        let name = test.attribute("name")?;
        let failure = test.children().find(|n| n.has_tag_name("failure"));
        match (test.attribute("status")?, failure) {
            ("run", None)
                if !test
                    .children()
                    .any(|n| n.has_tag_name("skipped") || n.has_tag_name("error")) => {}
            ("fail", Some(fail)) => {
                let output = test
                    .children()
                    .find(|n| n.has_tag_name("system-out"))?
                    .text()?;
                if output.trim().is_empty() {
                    return None;
                }
                console = console.replacen(output.trim_end(), "", 1);
                tests.failures.push(
                    json!({"test":name,"message":fail.attribute("message")?,"output":output}),
                );
            }
            _ => return None,
        }
    }
    let failed = tests.failures.len();
    if tests.total != count(suite, "tests")?
        || failed != count(suite, "failures")?
        || count(suite, "disabled")? != 0
        || count(suite, "skipped")? != 0
    {
        return None;
    }
    let suffix = format!(
        "% tests passed, {failed} tests failed out of {}",
        tests.total
    );
    let mut results = 0;
    let mut summary = false;
    for line in console.lines().map(str::trim) {
        if line.ends_with(&suffix)
            || (failed == 0 && line == format!("100% tests passed out of {}", tests.total))
        {
            summary = true;
        } else if line.split_whitespace().nth(1) == Some("Test")
            && line
                .split_whitespace()
                .nth(2)
                .is_some_and(|s| s.starts_with('#'))
            && line
                .split_once('/')
                .is_some_and(|(i, _)| i.parse::<usize>().is_ok())
        {
            results += 1;
        } else if !(line.is_empty()
            || line.starts_with("Test project ")
            || line.starts_with("Start ")
            || line.starts_with("Total Test time (real) =")
            || line == "The following tests FAILED:"
            || (line.ends_with("(Failed)") && line.contains(" - ")))
        {
            return None;
        }
    }
    if !summary || results != tests.total {
        return None;
    }
    tests.summary(out.exit_code)
}
