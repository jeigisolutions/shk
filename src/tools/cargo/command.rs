use crate::commands::adapter::{Adapter, Capture, Invocation};
use crate::commands::arguments::{has_help_flag, insert_flags_at};
use crate::contracts::schema::Outcome;
use crate::tools::cargo::{self, CargoMode, Report};

#[derive(Clone, Copy)]
pub(crate) struct Cargo {
    mode: CargoMode,
    sub_idx: usize,
}

impl Adapter for Cargo {
    type Detail<'a> = cargo::FmtReport;

    fn recognize(input: Invocation<'_>) -> Option<Self> {
        let (mode, sub_idx) = detect_cargo_mode(input.args)?;
        Some(Self { mode, sub_idx })
    }

    fn arguments(self, args: &[String], _path: Option<&str>) -> Option<Vec<String>> {
        Some(match self.mode {
            CargoMode::DenyCheck => insert_flags_at(args, self.sub_idx + 1, &["--format", "json"]),
            CargoMode::FmtCheck | CargoMode::NextestRun => args.to_vec(),
            CargoMode::Check | CargoMode::Test => build_cargo_args(args, self.sub_idx),
        })
    }

    fn extract(self, capture: Capture<'_>) -> Outcome<Self::Detail<'_>> {
        match cargo::extract(capture.out, self.mode) {
            Report::Check(report) => Outcome::Check(report),
            Report::Tests(report) => Outcome::Tests(report),
            Report::TestsWithFallback(report, fallback_stdout) => Outcome::TestsWithFallback {
                report,
                fallback_stdout,
            },
            Report::Format(report) if report.status == crate::contracts::schema::Status::Pass => {
                Outcome::CleanFormat(report)
            }
            Report::Format(report) => Outcome::Report(report),
        }
    }
}

/// Inspects `cargo` arguments to determine whether `shk` should shrink this invocation.
/// Returns `None` when the command should pass through untouched (e.g., plain `cargo fmt`, `--help`).
fn detect_cargo_mode(args: &[String]) -> Option<(CargoMode, usize)> {
    if has_help_flag(args) {
        return None;
    }
    let mut sub_idx = usize::from(args.first()?.starts_with('+'));
    while let Some(flag) = args.get(sub_idx) {
        match flag.as_str() {
            "-q" | "--quiet" | "-v" | "-vv" | "--verbose" | "--offline" | "--locked"
            | "--frozen" => sub_idx += 1,
            "--color" | "--config" | "-Z" | "-C" => sub_idx += 2,
            value if value.starts_with("--color=") || value.starts_with("--config=") => {
                sub_idx += 1
            }
            _ => break,
        }
    }
    // Respect an explicitly requested Cargo stream, including non-JSON formats.
    if cargo_format_requested(args) {
        return None;
    }
    let sub = args.get(sub_idx)?.as_str();
    let rest = &args[sub_idx + 1..];
    if matches!(sub, "test" | "t" | "fmt")
        && rest
            .iter()
            .any(|arg| arg == "--format" || arg.starts_with("--format="))
    {
        return None;
    }
    let mode = match sub {
        "check" | "c" | "build" | "b" | "clippy" | "doc" => CargoMode::Check,
        "test" | "t" => CargoMode::Test,
        "fmt" => {
            if rest.iter().any(|a| a == "--check")
                && !rest.iter().any(|a| a == "--files-with-diff" || a == "-l")
            {
                CargoMode::FmtCheck
            } else {
                return None;
            }
        }
        "deny" => {
            if rest.iter().any(|a| a == "check")
                && !rest
                    .iter()
                    .any(|a| a == "--format" || a.starts_with("--format=") || a == "-f")
            {
                CargoMode::DenyCheck
            } else {
                return None;
            }
        }
        "nextest" if rest.iter().any(|a| a == "run") => CargoMode::NextestRun,
        _ => return None,
    };
    Some((mode, sub_idx))
}

fn cargo_format_requested(args: &[String]) -> bool {
    args.iter()
        .take_while(|a| a.as_str() != "--")
        .any(|a| a == "--message-format" || a.starts_with("--message-format="))
}

/// Inject Cargo JSON only when the caller has not chosen an output format.
fn build_cargo_args(args: &[String], sub_idx: usize) -> Vec<String> {
    let has_message_format = cargo_format_requested(args);
    let mut out = Vec::with_capacity(args.len() + 1);
    for (i, arg) in args.iter().enumerate() {
        out.push(arg.clone());
        if i == sub_idx && !has_message_format {
            out.push("--message-format=json".to_string());
        }
    }
    out
}

#[cfg(test)]
mod cargo_tests {
    use super::*;

    #[test]
    fn injects_message_format_after_subcommand() {
        let args: Vec<String> = ["test", "--lib", "--", "--nocapture"]
            .into_iter()
            .map(String::from)
            .collect();
        let (mode, idx) = detect_cargo_mode(&args).unwrap();
        assert_eq!(mode, CargoMode::Test);
        assert_eq!(idx, 0);
        assert_eq!(
            build_cargo_args(&args, idx),
            vec![
                "test",
                "--message-format=json",
                "--lib",
                "--",
                "--nocapture"
            ]
        );
    }

    #[test]
    fn supports_toolchain_prefix_and_skips_help() {
        let args: Vec<String> = ["+nightly", "clippy", "--all-targets"]
            .into_iter()
            .map(String::from)
            .collect();
        let (mode, idx) = detect_cargo_mode(&args).unwrap();
        assert_eq!(mode, CargoMode::Check);
        assert_eq!(idx, 1);

        let help: Vec<String> = ["test", "--help"].into_iter().map(String::from).collect();
        assert!(detect_cargo_mode(&help).is_none());
    }
}
