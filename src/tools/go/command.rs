use crate::commands::adapter::{Adapter, Capture, Invocation, stdout_candidate};
use crate::commands::arguments::{has_help_or_version, insert_flags_at};
use crate::contracts::captured::{CapturedOutput, Prerequisite, ReportSource};
use crate::contracts::schema::Outcome;
use crate::tools::go::{GoCommand, Report, golangci};
use serde_json::Value;

#[derive(Clone, Copy)]
pub(crate) struct Go(GoCommand);

impl Adapter for Go {
    type Detail<'a> = Value;

    fn recognize(input: Invocation<'_>) -> Option<Self> {
        detect_go(input.args, input.vars).map(Self)
    }

    fn arguments(self, args: &[String], _path: Option<&str>) -> Option<Vec<String>> {
        Some(insert_flags_at(args, self.0.insert, &["-json"]))
    }

    fn retry_if(self) -> Option<fn(&CapturedOutput) -> bool> {
        self.0.retry_if()
    }

    fn extract(self, capture: Capture<'_>) -> Outcome<Self::Detail<'_>> {
        match self.0.extract(capture.out) {
            Some(Report::CleanBuild) => Outcome::CleanBuild,
            Some(Report::Events(data)) => Outcome::Report(data),
            None => Outcome::Native,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Golangci {
    configs: &'static [String],
}

impl Adapter for Golangci {
    type Detail<'a> = Value;

    fn recognize(input: Invocation<'_>) -> Option<Self> {
        supports_golangci(input.args).then_some(Self {
            configs: input.configs,
        })
    }

    fn report_source(self) -> ReportSource {
        ReportSource::Private("report.json")
    }

    fn retry_if(self) -> Option<fn(&CapturedOutput) -> bool> {
        Some(golangci::rejects_reporter)
    }

    fn prerequisite(self, args: &[String]) -> Prerequisite {
        golangci::output_guard(args).map_or(Prerequisite::Always, |guard| {
            Prerequisite::Unconfigured {
                files: self.configs,
                guard,
            }
        })
    }

    fn arguments(self, args: &[String], path: Option<&str>) -> Option<Vec<String>> {
        let path = path.filter(|path| !path.contains(','))?;
        Some(insert_flags_at(
            args,
            1,
            &[
                "--output.text.path=stdout",
                &format!("--output.json.path={path}"),
            ],
        ))
    }

    fn extract(self, capture: Capture<'_>) -> Outcome<Self::Detail<'_>> {
        stdout_candidate(
            capture
                .report
                .and_then(|json| golangci::extract(capture.out, json)),
        )
    }

    fn spawn_error<'a>(self, _program: &str, msg: String) -> Outcome<Self::Detail<'a>> {
        Outcome::SpawnError(msg)
    }
}

fn after_dir(args: &[String], i: usize) -> Option<usize> {
    match args.get(i).map(String::as_str) {
        Some("-C" | "--C") => args.get(i + 1).map(|_| i + 2),
        Some(s) if s.starts_with("-C=") || s.starts_with("--C=") => Some(i + 1),
        _ => Some(i),
    }
}

fn detect_go(args: &[String], vars: &[(String, String)]) -> Option<GoCommand> {
    let sub = after_dir(args, 0)?;
    let test = match args.get(sub)?.as_str() {
        "test" => true,
        "build" => false,
        _ => return None,
    };
    let insert = after_dir(args, sub + 1)?;
    let flags = vars
        .iter()
        .rev()
        .find(|(k, _)| k == "GOFLAGS")
        .map(|(_, v)| v.clone())
        .or_else(|| std::env::var("GOFLAGS").ok())
        .unwrap_or_default();
    if has_help_or_version(args)
        || args[insert..]
            .iter()
            .map(String::as_str)
            .chain(flags.split_whitespace())
            .any(|a| {
                if !a.starts_with('-') {
                    return false;
                }
                let key = a.split('=').next().unwrap().trim_start_matches('-');
                matches!(key, "" | "json" | "x" | "n" | "work" | "help" | "version")
                    || (test
                        && (matches!(
                            key,
                            "args" | "list" | "c" | "bench" | "benchmem" | "trace" | "o" | "exec"
                        ) || key.starts_with("cover")
                            || key.starts_with("fuzz")
                            || key.starts_with("test.")
                            || key.ends_with("profile")))
                    || (!test && a == "-o=-")
            })
        || args.windows(2).any(|p| p[0] == "-o" && p[1] == "-")
    {
        return None;
    }
    Some(GoCommand { test, insert })
}
fn supports_golangci(args: &[String]) -> bool {
    args.first().is_some_and(|s| s == "run")
        && !has_help_or_version(args)
        && !args.iter().any(|a| {
            let key = a.split('=').next().unwrap_or_default();
            key.starts_with("--output")
                || key.starts_with("-c")
                || matches!(
                    key,
                    "--" | "--out-format"
                        | "--config"
                        | "--fix"
                        | "--verbose"
                        | "-v"
                        | "--color"
                        | "--show-stats"
                        | "--print-issued-lines"
                        | "--print-linter-name"
                        | "--json"
                        | "--format"
                        | "--watch"
                        | "--help"
                        | "--version"
                )
        })
}
