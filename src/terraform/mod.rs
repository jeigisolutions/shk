pub mod parse;

use std::env;

use crate::schema::CheckReport;
use crate::terraform::parse::{TerraformReport, parse_stream_json, parse_validate_json};
use crate::util::{
    emit_json, has_help_or_version, insert_flags_at, skip_leading_flags, spawn_or_emit_fail,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerraformMode {
    Validate,
    Plan,
    Apply,
}

/// Detects `terraform` / `tofu` invocations for `validate`, `plan`, and non-interactive
/// `apply -auto-approve`. Handles leading global flags like `-chdir=<dir>`.
/// Returns `(mode, insert_idx)` where `-json` can be inserted if not already present.
pub fn detect_terraform_mode(args: &[String]) -> Option<(TerraformMode, usize)> {
    if has_help_or_version(args) || args.iter().any(|a| a == "-v") {
        return None;
    }

    let i = skip_leading_flags(args, &["-chdir"]);

    let sub = args.get(i)?.as_str();
    let sub_args = &args[i + 1..];

    let mode = match sub {
        "validate" => TerraformMode::Validate,
        "plan" => TerraformMode::Plan,
        "apply" => {
            if !has_auto_approve(sub_args) {
                return None;
            }
            TerraformMode::Apply
        }
        _ => return None,
    };

    Some((mode, i + 1))
}

fn has_auto_approve(args: &[String]) -> bool {
    args.iter().any(|a| {
        matches!(
            a.as_str(),
            "-auto-approve" | "--auto-approve" | "-auto-approve=true" | "--auto-approve=true"
        )
    })
}

fn has_json_flag(args: &[String]) -> bool {
    args.iter()
        .any(|a| matches!(a.as_str(), "-json" | "--json"))
}

pub fn run_terraform(
    tf_bin: &str,
    env_vars: &[(String, String)],
    args: &[String],
    mode: TerraformMode,
    insert_idx: usize,
    pretty: bool,
) -> i32 {
    let full_args = if has_json_flag(&args[insert_idx..]) {
        args.to_vec()
    } else {
        insert_flags_at(args, insert_idx, &["-json"])
    };

    let Ok(captured) = (match mode {
        TerraformMode::Validate => {
            spawn_or_emit_fail(tf_bin, env_vars, &full_args, pretty, |msg| {
                CheckReport::fail_single(msg, 0.0)
            })
        }
        TerraformMode::Plan | TerraformMode::Apply => {
            spawn_or_emit_fail(tf_bin, env_vars, &full_args, pretty, |msg| {
                TerraformReport::fail_single(msg, 0.0)
            })
        }
    }) else {
        return 127;
    };

    let cwd = env::current_dir().ok();
    match mode {
        TerraformMode::Validate => {
            let report = parse_validate_json(
                &captured.stdout,
                &captured.stderr,
                captured.exit_code,
                captured.duration_s,
                cwd.as_deref(),
            );
            emit_json(&report, pretty);
        }
        TerraformMode::Plan | TerraformMode::Apply => {
            let detailed_exitcode = args[insert_idx..]
                .iter()
                .any(|a| matches!(a.as_str(), "-detailed-exitcode" | "--detailed-exitcode"));
            let report = parse_stream_json(
                &captured.stdout,
                &captured.stderr,
                captured.exit_code,
                captured.duration_s,
                mode == TerraformMode::Apply,
                detailed_exitcode,
                cwd.as_deref(),
            );
            emit_json(&report, pretty);
        }
    }

    captured.exit_code
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::str_vec;

    #[test]
    fn detects_validate_plan_and_auto_approve_apply() {
        assert_eq!(
            detect_terraform_mode(&str_vec(&["validate"])),
            Some((TerraformMode::Validate, 1))
        );
        assert_eq!(
            detect_terraform_mode(&str_vec(&["-chdir=infra", "validate", "-json"])),
            Some((TerraformMode::Validate, 2))
        );
        assert_eq!(
            detect_terraform_mode(&str_vec(&["plan", "-out=tfplan"])),
            Some((TerraformMode::Plan, 1))
        );
        assert_eq!(
            detect_terraform_mode(&str_vec(&[
                "-chdir=envs/prod",
                "plan",
                "-detailed-exitcode"
            ])),
            Some((TerraformMode::Plan, 2))
        );
        assert_eq!(
            detect_terraform_mode(&str_vec(&["apply", "-auto-approve"])),
            Some((TerraformMode::Apply, 1))
        );
        assert_eq!(
            detect_terraform_mode(&str_vec(&[
                "apply",
                "-auto-approve=true",
                "-var",
                "env=dev"
            ])),
            Some((TerraformMode::Apply, 1))
        );
    }

    #[test]
    fn skips_interactive_apply_help_and_other_subcommands() {
        assert!(detect_terraform_mode(&str_vec(&["apply"])).is_none());
        assert!(detect_terraform_mode(&str_vec(&["apply", "tfplan"])).is_none());
        assert!(detect_terraform_mode(&str_vec(&["plan", "--help"])).is_none());
        assert!(detect_terraform_mode(&str_vec(&["plan", "-h"])).is_none());
        assert!(detect_terraform_mode(&str_vec(&["validate", "-help"])).is_none());
        assert!(detect_terraform_mode(&str_vec(&["-version"])).is_none());
        assert!(detect_terraform_mode(&str_vec(&["init"])).is_none());
        assert!(detect_terraform_mode(&str_vec(&["destroy", "-auto-approve"])).is_none());
        assert!(detect_terraform_mode(&str_vec(&["fmt", "-check"])).is_none());
    }
}
