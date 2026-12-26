use crate::commands::adapter::{Adapter, Capture, Invocation};
use crate::commands::arguments::{has_help_flag, insert_flags_at};
use crate::contracts::schema::Outcome;
use crate::tools::gh::{self, GhMode};

#[derive(Clone, Copy)]
pub(crate) struct Gh {
    mode: GhMode,
}

impl Adapter for Gh {
    type Detail<'a> = gh::Report;

    fn recognize(input: Invocation<'_>) -> Option<Self> {
        detect_gh_mode(input.args).map(|mode| Self { mode })
    }

    fn arguments(self, args: &[String], _path: Option<&str>) -> Option<Vec<String>> {
        Some(build_gh_args(args, self.mode))
    }

    fn extract(self, capture: Capture<'_>) -> Outcome<Self::Detail<'_>> {
        gh::extract(capture.out, self.mode).map_or_else(Outcome::CommandError, Outcome::Report)
    }

    fn spawn_error<'a>(self, _program: &str, msg: String) -> Outcome<Self::Detail<'a>> {
        Outcome::CommandError(msg)
    }
}

/// Detects whether a `gh` invocation should be reduced by `shk`.
/// Passes through untouched if the user already specified `--json`, `--jq`,
/// `--template`, `--web`/`-w`, `--log`/`--log-failed`, `--watch`, `--comments`,
/// `-h`/`--help`, or an unsupported `gh` subcommand.
fn detect_gh_mode(args: &[String]) -> Option<GhMode> {
    if args.len() < 2 || has_help_flag(args) {
        return None;
    }

    let mode = match (args[0].as_str(), args[1].as_str()) {
        ("pr", "checks") => GhMode::PrChecks,
        ("run", "view") => GhMode::RunView,
        _ => return None,
    };

    let rest = &args[2..];
    let double_dash = rest.iter().position(|a| a == "--").unwrap_or(rest.len());
    let flags = &rest[..double_dash];

    if flags.iter().any(|f| {
        matches!(
            f.as_str(),
            "--json"
                | "--jq"
                | "-q"
                | "--template"
                | "-t"
                | "--web"
                | "-w"
                | "--log"
                | "--log-failed"
                | "--watch"
                | "--comments"
                | "-c"
        ) || f.starts_with("--json=")
            || f.starts_with("--jq=")
            || f.starts_with("--template=")
    }) {
        return None;
    }

    Some(mode)
}

fn build_gh_args(args: &[String], mode: GhMode) -> Vec<String> {
    let double_dash = args.iter().position(|a| a == "--").unwrap_or(args.len());
    insert_flags_at(args, double_dash, &["--json", mode.json_fields()])
}

#[cfg(test)]
mod gh_tests {
    use super::*;
    use crate::commands::arguments::str_vec;

    #[test]
    fn detects_supported_gh_subcommands() {
        assert_eq!(
            detect_gh_mode(&str_vec(&["pr", "checks", "42"])),
            Some(GhMode::PrChecks)
        );
        assert!(detect_gh_mode(&str_vec(&["run", "list", "-L", "10"])).is_none());
        assert_eq!(
            detect_gh_mode(&str_vec(&["run", "view", "12345"])),
            Some(GhMode::RunView)
        );
    }

    #[test]
    fn skips_passthrough_flags_and_unsupported_subcommands() {
        assert!(detect_gh_mode(&str_vec(&["pr", "list", "-R", "org/repo"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["issue", "list", "--state", "open"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["pr", "view", "42"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["issue", "view", "7"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["pr", "checks", "--json", "number"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["pr", "checks", "--json=number"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["pr", "checks", "--jq", ".title"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["pr", "checks", "--template", "{{.title}}"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["pr", "checks", "--web"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["pr", "checks", "-w"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["run", "view", "1", "--log"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["run", "view", "1", "--log-failed"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["pr", "checks", "1", "--watch"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["pr", "checks", "--help"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["pr", "checks", "-h"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["api", "repos/cli/cli"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["pr", "create", "--title", "x"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["repo", "view"])).is_none());
    }

    #[test]
    fn injects_json_fields_before_double_dash() {
        let args = str_vec(&["pr", "checks", "42", "--", "more"]);
        let built = build_gh_args(&args, GhMode::PrChecks);
        assert_eq!(
            built,
            str_vec(&[
                "pr",
                "checks",
                "42",
                "--json",
                "name,state,bucket,workflow",
                "--",
                "more"
            ])
        );
    }
}
