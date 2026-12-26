pub(crate) mod command;

use crate::contracts::captured::CapturedOutput;
use crate::extraction::junit_xml::{Tests, java::parse_reports};
use serde_json::Value;

pub(crate) const REPORT_DIR: &str = "build/test-results/test";

pub(crate) fn supported(args: &[String]) -> bool {
    let mut tasks = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--console=plain"
            | "--offline"
            | "--no-daemon"
            | "--rerun-tasks"
            | "--no-build-cache"
            | "--no-configuration-cache" => {}
            "--tests" => {
                if args.next().is_none_or(|s| s.starts_with('-')) {
                    return false;
                }
            }
            "test" | ":test" | "clean" | ":clean" => tasks.push(arg.trim_start_matches(':')),
            s if s.starts_with("--tests=") => {}
            _ => return false,
        }
    }
    matches!(tasks.as_slice(), ["test"] | ["clean", "test"])
}

// Consume stderr only when it is entirely Gradle's test failure summary.
// Any other cause, extra warning or mismatched count keeps both streams native.
fn failed_report(tests: &Tests, stderr: &str) -> Option<&'static str> {
    let mut lines = stderr.lines().map(str::trim).filter(|s| !s.is_empty());
    let plural = if tests.total == 1 { "" } else { "s" };
    let mut expected = format!(
        "{} test{plural} completed, {} failed",
        tests.total,
        tests.failures.len()
    );
    if tests.skipped > 0 {
        expected.push_str(&format!(", {} skipped", tests.skipped));
    }
    for line in [
        expected.as_str(),
        "FAILURE: Build failed with an exception.",
        "* What went wrong:",
        "Execution failed for task ':test'.",
    ] {
        if lines.next()? != line {
            return None;
        }
    }
    let report = "build/reports/tests/test/index.html";
    let url = lines
        .next()?
        .strip_prefix("> There were failing tests. See the report at: file:")?;
    if !url.ends_with("/build/reports/tests/test/index.html")
        || lines.next()? != "* Try:"
        || !matches!(
            lines.next()?,
            "> Run with --scan to get full insights."
                | "> Run with --scan to get full insights from a Build Scan (powered by Develocity)."
        )
        || !lines.next()?.starts_with("BUILD FAILED in ")
        || lines.next().is_some()
    {
        return None;
    }
    Some(report)
}

pub(crate) fn extract(reports: &[String], out: &CapturedOutput) -> Option<(Value, bool)> {
    let tests = parse_reports(reports)?;
    let failed = out.exit_code != 0;
    let mut ran = false;
    let mut success = false;
    let mut extra = Vec::new();
    let mut problems = false;
    for line in out.stdout.lines().map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(task) = line.strip_prefix("> Task ") {
            let path = task.split_whitespace().next()?;
            if path.matches(':').count() != 1 {
                return None;
            }
            if path == ":test" {
                if ran || task != if failed { ":test FAILED" } else { ":test" } {
                    return None;
                }
                ran = true;
            } else if task.ends_with(" FAILED") {
                return None;
            }
        } else if line.starts_with("BUILD SUCCESSFUL in ") {
            success = true;
        } else if line.starts_with("[Incubating] Problems report is available at: file:")
            && line.ends_with("/build/reports/problems/problems-report.html")
        {
            problems = true;
        } else if line.contains(" actionable tasks: ")
            || line.contains(" actionable task: ")
            || line.starts_with("Consider enabling configuration cache to speed up this build: ")
            || line.starts_with("You can use '--warning-mode all'")
            || line.starts_with("For more on this, please refer to https://docs.gradle.org/")
        {
            continue;
        } else if failed && line.ends_with(" FAILED") && line.contains(" > ") {
            let (class, test) = line.strip_suffix(" FAILED")?.split_once(" > ")?;
            if !tests.failures.iter().any(|f| {
                f["test"]
                    .as_str()
                    .is_some_and(|id| id.ends_with(&format!("{class}#{test}")))
            }) {
                return None;
            }
        } else if failed
            && line.split_once(" at ").is_some_and(|(kind, at)| {
                tests.failures.iter().any(|f| {
                    f["type"] == kind && f["detail"].as_str().is_some_and(|s| s.contains(at))
                })
            })
        {
            continue;
        } else {
            extra.push(line);
        }
    }
    if !ran || success == failed {
        return None;
    }
    let report = if failed {
        Some(failed_report(&tests, &out.stderr)?)
    } else {
        None
    };
    let mut value = tests.summary(out.exit_code)?;
    if let Some(path) = report {
        value["report"] = path.into();
    }
    if problems {
        value["problems"] = "build/reports/problems/problems-report.html".into();
    }
    if !extra.is_empty() {
        value["output"] = extra.join("\n").into();
    }
    Some((value, failed))
}
