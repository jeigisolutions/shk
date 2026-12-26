pub(crate) mod command;

use crate::contracts::captured::CapturedOutput;
use crate::extraction::junit_xml::java::parse_reports;
use serde_json::{Value, json};

pub(crate) const REPORT_DIR: &str = "target/surefire-reports";

pub(crate) fn supported(args: &[String]) -> bool {
    let mut goals = Vec::new();
    for arg in args {
        match arg.as_str() {
            "-B"
            | "--batch-mode"
            | "-o"
            | "--offline"
            | "-ntp"
            | "--no-transfer-progress"
            | "-U"
            | "--update-snapshots" => {}
            "clean" | "test" => goals.push(arg.as_str()),
            s if s.starts_with("-Dtest=") || s == "-Dstyle.color=never" => {}
            _ => return false,
        }
    }
    matches!(goals.as_slice(), ["test"] | ["clean", "test"])
}

pub(crate) fn extract(reports: &[String], out: &CapturedOutput) -> Option<Value> {
    let tests = parse_reports(reports)?;
    let failed = out.exit_code != 0;
    let mut output = out.stdout.replace("\r\n", "\n");
    for trace in &tests.traces {
        output = output.replacen(trace, "", 1);
    }
    let end = if failed {
        "[INFO] BUILD FAILURE"
    } else {
        "[INFO] BUILD SUCCESS"
    };
    let expected = format!(
        "Tests run: {}, Failures: {}, Errors: {}, Skipped: {}",
        tests.total,
        tests.failures.len() - tests.errors,
        tests.errors,
        tests.skipped
    );
    let mut summaries = 0;
    let mut projects = 0;
    let mut surefire = false;
    let mut extra = Vec::new();
    let mut plugins = json!({});
    let mut lines = output.lines();
    while let Some(line) = lines.next() {
        let line = line.trim_end();
        if let Some((plugin, version, required, current)) = incompatible(line, &mut lines) {
            plugins[plugin]["requires"][version] = required.into();
            plugins[plugin]["running"] = current.into();
            continue;
        }
        if let Some((plugin, v)) = line
            .strip_prefix("[INFO] Selected plugin ")
            .and_then(|s| s.rsplit_once(':'))
            && plugins.get(plugin).is_some()
        {
            plugins[plugin]["selected"] = v.into();
        }
        if line == end || (failed && line == "[ERROR] BUILD FAILURE") {
            projects += 1;
        }
        if line.starts_with("[INFO] Reactor Summary")
            || line.contains("<<< FLAKY")
            || line.contains("Flakes:")
        {
            return None;
        }
        if let Some((level, text)) = line.split_once("] ")
            && matches!(level, "[INFO" | "[WARNING" | "[ERROR")
            && text.starts_with("Tests run: ")
        {
            if !text.contains(" -- in ") {
                if text != expected {
                    return None;
                }
                summaries += 1;
            }
            continue;
        }
        if line.starts_with("[ERROR] Failed to execute goal ") {
            if !(line.contains(":maven-surefire-plugin:")
                && line.contains("There are test failures."))
            {
                return None;
            }
            surefire = true;
            continue;
        }
        if line.is_empty() || line == "[INFO]" || line.starts_with("[INFO] ") {
            continue;
        }
        if failed
            && (line == "[ERROR]"
                || line.starts_with("[ERROR] See ")
                || line.starts_with("[ERROR] -> [Help")
                || line.starts_with("[ERROR] [Help")
                || line.starts_with("[ERROR] To see the full stack trace")
                || line.starts_with("[ERROR] Re-run Maven")
                || line.starts_with("[ERROR] For more information")
                || line.contains(" -- Time elapsed: ") && line.starts_with("[ERROR] ")
                || line == "[ERROR] Failures:"
                || line == "[ERROR] Errors:"
                || line.starts_with("[ERROR]   ")
                    && tests.failures.iter().any(|f| {
                        f["test"]
                            .as_str()
                            .and_then(|s| s.split_once('#'))
                            .is_some_and(|(_, name)| line.contains(name))
                    }))
        {
            continue;
        }
        extra.push(line);
    }
    if projects != 1 || summaries != 1 || failed != surefire {
        return None;
    }
    let mut value = tests.summary(out.exit_code)?;
    if plugins != json!({}) {
        value["incompatiblePlugins"] = plugins;
    }
    if !extra.is_empty() {
        value["output"] = extra.join("\n").into();
    }
    Some(value)
}
// Maven lists rejected plugin versions in three-line warning blocks.
fn incompatible<'a>(
    line: &'a str,
    lines: &mut std::str::Lines<'a>,
) -> Option<(&'a str, &'a str, &'a str, &'a str)> {
    let version = line
        .strip_prefix("[WARNING] Ignoring incompatible plugin version ")?
        .strip_suffix(':')?;
    let mut look = lines.clone();
    let plugin = look
        .next()?
        .trim_end()
        .strip_prefix("The plugin ")?
        .strip_suffix(" has unmet prerequisites:")?
        .strip_suffix(version)?
        .strip_suffix(':')?;
    let (required, current) = look
        .next()?
        .trim()
        .strip_prefix("Required Maven version ")?
        .split_once(" is not met by current version ")?;
    *lines = look;
    Some((plugin, version, required, current))
}
