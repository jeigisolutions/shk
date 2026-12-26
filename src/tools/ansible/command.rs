use crate::commands::adapter::{Adapter, Capture, Invocation};
use crate::commands::arguments::{has_help_or_version, unwrap_python_runner};
use crate::contracts::schema::Outcome;
use crate::tools::ansible::{self, AnsibleReport};
use std::{borrow::Cow, env};

#[derive(Clone, Copy)]
pub(crate) struct Ansible;

impl Adapter for Ansible {
    type Detail<'a> = AnsibleReport;

    fn recognize(input: Invocation<'_>) -> Option<Self> {
        detect_ansible_playbook(input.program, input.args, input.vars).then_some(Self)
    }

    fn environment(self, vars: &[(String, String)]) -> Cow<'_, [(String, String)]> {
        let mut env = vars.to_vec();
        env.push(("ANSIBLE_STDOUT_CALLBACK".into(), "json".into()));
        Cow::Owned(env)
    }

    fn extract(self, capture: Capture<'_>) -> Outcome<Self::Detail<'_>> {
        Outcome::Report(ansible::extract(capture.out))
    }

    fn spawn_error<'a>(self, _program: &str, msg: String) -> Outcome<Self::Detail<'a>> {
        Outcome::Report(AnsibleReport::fail_single(msg, 0.0))
    }
}

/// Detects `ansible-playbook ...` directly or via `uv run [flags...] ansible-playbook ...`.
/// Returns `false` (pass-through) if `ANSIBLE_STDOUT_CALLBACK` is already set in `env_vars`
/// or the process environment, or if informational/interactive flags are passed.
fn detect_ansible_playbook(program: &str, args: &[String], env_vars: &[(String, String)]) -> bool {
    let has_env_callback = env::var_os("ANSIBLE_STDOUT_CALLBACK").is_some();
    detect_ansible_playbook_inner(program, args, env_vars, has_env_callback)
}

fn detect_ansible_playbook_inner(
    program: &str,
    args: &[String],
    env_vars: &[(String, String)],
    has_env_callback: bool,
) -> bool {
    if has_env_callback || env_vars.iter().any(|(k, _)| k == "ANSIBLE_STDOUT_CALLBACK") {
        return false;
    }

    let Some((_, start_idx)) = unwrap_python_runner(program, args, &["ansible-playbook"]) else {
        return false;
    };
    let tool_args = &args[start_idx..];

    if has_help_or_version(tool_args)
        || tool_args.iter().any(|a| {
            matches!(
                a.as_str(),
                "--list-tasks" | "--list-hosts" | "--list-tags" | "--syntax-check" | "--step"
            )
        })
    {
        return false;
    }

    true
}

#[cfg(test)]
mod ansible_tests {
    use super::*;
    use crate::commands::arguments::str_vec;

    #[test]
    fn detects_direct_full_path_and_uv_run_ansible_playbook() {
        assert!(detect_ansible_playbook_inner(
            "ansible-playbook",
            &str_vec(&["site.yml"]),
            &[],
            false
        ));
        assert!(detect_ansible_playbook_inner(
            "/opt/homebrew/bin/ansible-playbook",
            &str_vec(&["-i", "hosts", "deploy.yml"]),
            &[],
            false
        ));
        assert!(detect_ansible_playbook_inner(
            "uv",
            &str_vec(&[
                "run",
                "--with",
                "ansible-core",
                "ansible-playbook",
                "site.yml"
            ]),
            &[],
            false
        ));
        assert!(detect_ansible_playbook_inner(
            "uv",
            &str_vec(&["run", "ansible-playbook", "site.yml"]),
            &[],
            false
        ));
    }

    #[test]
    fn skips_info_flags_and_existing_callback_env() {
        for flag in [
            "-h",
            "--help",
            "--version",
            "--list-tasks",
            "--list-hosts",
            "--list-tags",
            "--syntax-check",
            "--step",
        ] {
            assert!(
                !detect_ansible_playbook_inner(
                    "ansible-playbook",
                    &str_vec(&[flag, "site.yml"]),
                    &[],
                    false
                ),
                "expected passthrough for {flag}"
            );
        }

        assert!(!detect_ansible_playbook_inner(
            "ansible-playbook",
            &str_vec(&["site.yml"]),
            &[("ANSIBLE_STDOUT_CALLBACK".to_string(), "yaml".to_string())],
            false
        ));
        assert!(!detect_ansible_playbook_inner(
            "ansible-playbook",
            &str_vec(&["site.yml"]),
            &[],
            true
        ));
        assert!(!detect_ansible_playbook_inner(
            "ansible",
            &str_vec(&["all", "-m", "ping"]),
            &[],
            false
        ));
        assert!(!detect_ansible_playbook_inner(
            "uv",
            &str_vec(&["run", "pytest"]),
            &[],
            false
        ));
    }
}
