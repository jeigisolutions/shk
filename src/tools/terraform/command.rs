use crate::commands::adapter::{Adapter, Capture, Invocation};
use crate::commands::arguments::{has_help_or_version, insert_flags_at, skip_leading_flags};
use crate::contracts::schema::Outcome;
use crate::tools::terraform::{self, Report, TerraformMode, TerraformReport};

#[derive(Clone, Copy)]
pub(crate) struct Terraform {
    mode: TerraformMode,
    insert: usize,
}

impl Adapter for Terraform {
    type Detail<'a> = TerraformReport;

    fn recognize(input: Invocation<'_>) -> Option<Self> {
        let (mode, insert) = detect_terraform_mode(input.args)?;
        Some(Self { mode, insert })
    }

    fn arguments(self, args: &[String], _path: Option<&str>) -> Option<Vec<String>> {
        Some(if has_json_flag(&args[self.insert..]) {
            args.to_vec()
        } else {
            insert_flags_at(args, self.insert, &["-json"])
        })
    }

    fn extract(self, capture: Capture<'_>) -> Outcome<Self::Detail<'_>> {
        let detailed = capture.args[self.insert..]
            .iter()
            .any(|a| matches!(a.as_str(), "-detailed-exitcode" | "--detailed-exitcode"));
        match terraform::extract(capture.out, self.mode, detailed) {
            Report::Validate(report) => Outcome::Check(report),
            Report::Changes(report) => Outcome::Report(report),
        }
    }

    fn spawn_error<'a>(self, _program: &str, msg: String) -> Outcome<Self::Detail<'a>> {
        match self.mode {
            TerraformMode::Validate => {
                Outcome::Check(crate::contracts::schema::CheckReport::fail_single(msg, 0.0))
            }
            TerraformMode::Plan | TerraformMode::Apply => {
                Outcome::Report(TerraformReport::fail_single(msg, 0.0))
            }
        }
    }
}

/// Detects `terraform` / `tofu` invocations for `validate`, `plan`, and non-interactive
/// `apply -auto-approve`. Handles leading global flags like `-chdir=<dir>`.
/// Returns `(mode, insert_idx)` where `-json` can be inserted if not already present.
fn detect_terraform_mode(args: &[String]) -> Option<(TerraformMode, usize)> {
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

#[cfg(test)]
mod terraform_tests {
    use super::*;
    use crate::commands::arguments::str_vec;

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
