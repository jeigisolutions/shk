pub mod parser;

use std::env;

use crate::ansible::parser::{AnsibleReport, parse_ansible_json};
use crate::util::{emit_json, has_help_or_version, spawn_or_emit_fail, unwrap_python_runner};

/// Detects `ansible-playbook ...` directly or via `uv run [flags...] ansible-playbook ...`.
/// Returns `false` (pass-through) if `ANSIBLE_STDOUT_CALLBACK` is already set in `env_vars`
/// or the process environment, or if informational/interactive flags are passed.
pub fn detect_ansible_playbook(
    program: &str,
    args: &[String],
    env_vars: &[(String, String)],
) -> bool {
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

pub fn run_ansible_playbook(
    program: &str,
    env_vars: &[(String, String)],
    args: &[String],
    pretty: bool,
) -> i32 {
    let mut full_env = env_vars.to_vec();
    full_env.push(("ANSIBLE_STDOUT_CALLBACK".to_string(), "json".to_string()));

    let Ok(captured) = spawn_or_emit_fail(program, &full_env, args, pretty, |msg| {
        AnsibleReport::fail_single(msg, 0.0)
    }) else {
        return 127;
    };

    let report = parse_ansible_json(
        &captured.stdout,
        &captured.stderr,
        captured.exit_code,
        captured.duration_s,
    );
    emit_json(&report, pretty);
    captured.exit_code
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::str_vec;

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
