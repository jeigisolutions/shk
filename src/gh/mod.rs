pub mod parser;

use serde::Serialize;

use crate::gh::parser::{
    parse_issue_list, parse_issue_view, parse_pr_checks, parse_pr_list, parse_pr_view,
    parse_run_list, parse_run_view,
};
use crate::schema::to_json;
use crate::util::{
    emit_json, fallback_error_msg, has_help_flag, insert_flags_at, spawn_or_emit_fail,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GhMode {
    PrList,
    PrView,
    PrChecks,
    RunList,
    RunView,
    IssueList,
    IssueView,
}

impl GhMode {
    fn json_fields(self) -> &'static str {
        match self {
            Self::PrList => "number,title,state,author,isDraft,headRefName",
            Self::PrView => {
                "number,title,state,author,headRefName,baseRefName,mergeable,statusCheckRollup"
            }
            Self::PrChecks => "name,state,bucket,workflow",
            Self::RunList => {
                "databaseId,displayTitle,workflowName,status,conclusion,headBranch,event"
            }
            Self::RunView => "databaseId,displayTitle,workflowName,status,conclusion,jobs",
            Self::IssueList | Self::IssueView => "number,title,state,author,labels",
        }
    }
}

#[derive(Serialize)]
struct GhErrorReport {
    status: &'static str,
    msg: String,
}

/// Detects whether a `gh` invocation should be reduced by `shk`.
/// Passes through untouched if the user already specified `--json`, `--jq`,
/// `--template`, `--web`/`-w`, `--log`/`--log-failed`, `--watch`, `--comments`,
/// `-h`/`--help`, or an unsupported `gh` subcommand.
pub fn detect_gh_mode(args: &[String]) -> Option<GhMode> {
    if args.len() < 2 || has_help_flag(args) {
        return None;
    }

    let mode = match (args[0].as_str(), args[1].as_str()) {
        ("pr", "list") => GhMode::PrList,
        ("pr", "view") => GhMode::PrView,
        ("pr", "checks") => GhMode::PrChecks,
        ("run", "list") => GhMode::RunList,
        ("run", "view") => GhMode::RunView,
        ("issue", "list") => GhMode::IssueList,
        ("issue", "view") => GhMode::IssueView,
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

fn render_mode(mode: GhMode, stdout: &str, pretty: bool) -> Result<String, String> {
    match mode {
        GhMode::PrList => parse_pr_list(stdout).map(|r| to_json(&r, pretty)),
        GhMode::PrView => parse_pr_view(stdout).map(|r| to_json(&r, pretty)),
        GhMode::PrChecks => parse_pr_checks(stdout).map(|r| to_json(&r, pretty)),
        GhMode::RunList => parse_run_list(stdout).map(|r| to_json(&r, pretty)),
        GhMode::RunView => parse_run_view(stdout).map(|r| to_json(&r, pretty)),
        GhMode::IssueList => parse_issue_list(stdout).map(|r| to_json(&r, pretty)),
        GhMode::IssueView => parse_issue_view(stdout).map(|r| to_json(&r, pretty)),
    }
}

pub fn run_gh(
    gh_bin: &str,
    env_vars: &[(String, String)],
    args: &[String],
    mode: GhMode,
    pretty: bool,
) -> i32 {
    let gh_args = build_gh_args(args, mode);

    let Ok(captured) =
        spawn_or_emit_fail(gh_bin, env_vars, &gh_args, pretty, |msg| GhErrorReport {
            status: "fail",
            msg,
        })
    else {
        return 127;
    };

    let exit_code = captured.exit_code;
    let stdout = captured.stdout;
    let stderr = captured.stderr;

    // `gh pr checks` returns non-zero (1 or 8) when checks fail/pending while still emitting valid JSON.
    if !stdout.trim().is_empty()
        && let Ok(rendered) = render_mode(mode, &stdout, pretty)
    {
        println!("{rendered}");
        return exit_code;
    }

    if exit_code != 0 {
        let msg = fallback_error_msg(&stderr, &stdout, format!("gh exited with code {exit_code}"));
        emit_json(
            &GhErrorReport {
                status: "fail",
                msg,
            },
            pretty,
        );
        return exit_code;
    }

    match render_mode(mode, &stdout, pretty) {
        Ok(rendered) => println!("{rendered}"),
        Err(msg) => {
            let r = GhErrorReport {
                status: "fail",
                msg,
            };
            println!("{}", to_json(&r, pretty));
            return 1;
        }
    }

    exit_code
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::str_vec;

    #[test]
    fn detects_supported_gh_subcommands() {
        assert_eq!(
            detect_gh_mode(&str_vec(&[
                "pr",
                "list",
                "-R",
                "rust-lang/cargo",
                "-L",
                "15"
            ])),
            Some(GhMode::PrList)
        );
        assert_eq!(
            detect_gh_mode(&str_vec(&["pr", "view", "42"])),
            Some(GhMode::PrView)
        );
        assert_eq!(
            detect_gh_mode(&str_vec(&["pr", "checks", "42"])),
            Some(GhMode::PrChecks)
        );
        assert_eq!(
            detect_gh_mode(&str_vec(&["run", "list", "-L", "10"])),
            Some(GhMode::RunList)
        );
        assert_eq!(
            detect_gh_mode(&str_vec(&["run", "view", "12345"])),
            Some(GhMode::RunView)
        );
        assert_eq!(
            detect_gh_mode(&str_vec(&["issue", "list", "--state", "open"])),
            Some(GhMode::IssueList)
        );
        assert_eq!(
            detect_gh_mode(&str_vec(&["issue", "view", "7"])),
            Some(GhMode::IssueView)
        );
    }

    #[test]
    fn skips_passthrough_flags_and_unsupported_subcommands() {
        assert!(detect_gh_mode(&str_vec(&["pr", "list", "--json", "number"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["pr", "list", "--json=number"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["pr", "view", "1", "--jq", ".title"])).is_none());
        assert!(
            detect_gh_mode(&str_vec(&["pr", "view", "1", "--template", "{{.title}}"])).is_none()
        );
        assert!(detect_gh_mode(&str_vec(&["pr", "view", "1", "--web"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["pr", "view", "1", "-w"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["run", "view", "1", "--log"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["run", "view", "1", "--log-failed"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["pr", "checks", "1", "--watch"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["pr", "list", "--help"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["pr", "list", "-h"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["api", "repos/cli/cli"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["pr", "create", "--title", "x"])).is_none());
        assert!(detect_gh_mode(&str_vec(&["repo", "view"])).is_none());
    }

    #[test]
    fn injects_json_fields_before_double_dash() {
        let args = str_vec(&["pr", "list", "-R", "cli/cli", "-L", "5"]);
        let built = build_gh_args(&args, GhMode::PrList);
        assert_eq!(
            built,
            str_vec(&[
                "pr",
                "list",
                "-R",
                "cli/cli",
                "-L",
                "5",
                "--json",
                "number,title,state,author,isDraft,headRefName",
            ])
        );
    }
}
