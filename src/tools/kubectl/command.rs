use crate::commands::adapter::{Adapter, Capture, Invocation};
use crate::commands::arguments::{has_help_flag, insert_flags_at, skip_leading_flags};
use crate::contracts::schema::Outcome;
use crate::tools::kubectl::{self, KubectlMode, Report};

#[derive(Clone, Copy)]
pub(crate) struct Kubectl {
    mode: KubectlMode,
    index: usize,
}

impl Adapter for Kubectl {
    type Detail<'a> = Report;

    fn recognize(input: Invocation<'_>) -> Option<Self> {
        let (mode, index) = detect_kubectl_mode(input.args)?;
        Some(Self { mode, index })
    }

    fn arguments(self, args: &[String], _path: Option<&str>) -> Option<Vec<String>> {
        Some(build_kubectl_args(args, self.mode, self.index))
    }

    fn extract(self, capture: Capture<'_>) -> Outcome<Self::Detail<'_>> {
        Outcome::Report(kubectl::extract(capture.out, self.mode))
    }

    fn spawn_error<'a>(self, _program: &str, msg: String) -> Outcome<Self::Detail<'a>> {
        Outcome::Report(Report::fail_single(msg))
    }
}

const VALUE_FLAGS: &[&str] = &[
    "-n",
    "--namespace",
    "--context",
    "--cluster",
    "--user",
    "--kubeconfig",
    "--request-timeout",
    "-s",
    "--server",
    "--token",
    "--as",
    "--as-group",
    "--as-uid",
    "--certificate-authority",
    "--client-certificate",
    "--client-key",
    "--cache-dir",
    "-v",
    "--v",
];

fn has_output_flag(args: &[String]) -> bool {
    args.iter().any(|a| {
        a == "-o"
            || a == "--output"
            || a.starts_with("--output=")
            || a.starts_with("-o=")
            || (a.starts_with("-o") && a.len() > 2)
    })
}

fn has_watch_flag(args: &[String]) -> bool {
    args.iter().any(|a| {
        matches!(a.as_str(), "-w" | "--watch" | "--watch-only")
            || a.starts_with("--watch=")
            || a.starts_with("--watch-only=")
    })
}

/// Detects whether a `kubectl` invocation should be reduced by `shk`.
/// Supports `get`, `apply`, and `rollout status` while leaving `logs`, `exec`,
/// `describe`, interactive/watch modes, and explicit `-o`/`--output` untouched.
fn detect_kubectl_mode(args: &[String]) -> Option<(KubectlMode, usize)> {
    if has_help_flag(args) {
        return None;
    }

    let i = skip_leading_flags(args, VALUE_FLAGS);

    let sub = args.get(i)?.as_str();
    let rest = &args[i + 1..];

    match sub {
        "get" => {
            if rest.is_empty()
                || has_output_flag(args)
                || has_watch_flag(rest)
                || rest
                    .iter()
                    .any(|a| a == "--raw" || a == "--show-managed-fields")
            {
                return None;
            }
            Some((KubectlMode::Get, i))
        }
        "apply" => {
            if has_output_flag(args)
                || rest.iter().any(|a| {
                    matches!(
                        a.as_str(),
                        "view-last-applied" | "set-last-applied" | "edit-last-applied"
                    )
                })
            {
                return None;
            }
            Some((KubectlMode::Apply, i))
        }
        "rollout" => {
            let next_idx = i + 1;
            if args.get(next_idx).map(String::as_str) != Some("status") || has_output_flag(args) {
                return None;
            }
            Some((KubectlMode::RolloutStatus, next_idx))
        }
        _ => None,
    }
}

fn build_kubectl_args(args: &[String], mode: KubectlMode, sub_idx: usize) -> Vec<String> {
    if mode != KubectlMode::Get {
        return args.to_vec();
    }
    insert_flags_at(args, sub_idx + 1, &["-o", "json"])
}

#[cfg(test)]
mod kubectl_tests {
    use super::*;
    use crate::commands::arguments::str_vec;

    #[test]
    fn detects_supported_kubectl_modes_and_global_flags() {
        assert_eq!(
            detect_kubectl_mode(&str_vec(&["get", "pods", "-A"])),
            Some((KubectlMode::Get, 0))
        );
        assert_eq!(
            detect_kubectl_mode(&str_vec(&[
                "--context",
                "prod",
                "-n",
                "app",
                "get",
                "deploy"
            ])),
            Some((KubectlMode::Get, 4))
        );
        assert_eq!(
            detect_kubectl_mode(&str_vec(&["apply", "-f", "deploy.yaml"])),
            Some((KubectlMode::Apply, 0))
        );
        assert_eq!(
            detect_kubectl_mode(&str_vec(&["-n", "prod", "rollout", "status", "deploy/api"])),
            Some((KubectlMode::RolloutStatus, 3))
        );
    }

    #[test]
    fn skips_unsupported_subcommands_and_passthrough_flags() {
        assert!(detect_kubectl_mode(&str_vec(&["logs", "pod/api"])).is_none());
        assert!(detect_kubectl_mode(&str_vec(&["exec", "-it", "api", "--", "sh"])).is_none());
        assert!(detect_kubectl_mode(&str_vec(&["describe", "pod", "api"])).is_none());
        assert!(detect_kubectl_mode(&str_vec(&["get", "pods", "-o", "yaml"])).is_none());
        assert!(detect_kubectl_mode(&str_vec(&["get", "pods", "-ojson"])).is_none());
        assert!(detect_kubectl_mode(&str_vec(&["get", "pods", "--output=wide"])).is_none());
        assert!(detect_kubectl_mode(&str_vec(&["get", "pods", "-w"])).is_none());
        assert!(detect_kubectl_mode(&str_vec(&["get", "pods", "--watch"])).is_none());
        assert!(detect_kubectl_mode(&str_vec(&["get", "--help"])).is_none());
        assert!(detect_kubectl_mode(&str_vec(&["get"])).is_none());
        assert!(detect_kubectl_mode(&str_vec(&["rollout", "restart", "deploy/api"])).is_none());
        assert!(
            detect_kubectl_mode(&str_vec(&["apply", "edit-last-applied", "deploy/a"])).is_none()
        );
        assert!(detect_kubectl_mode(&str_vec(&["apply", "-f", "a.yaml", "-o", "json"])).is_none());
    }

    #[test]
    fn injects_json_output_only_for_get() {
        let args = str_vec(&["-n", "prod", "get", "pods"]);
        assert_eq!(
            build_kubectl_args(&args, KubectlMode::Get, 2),
            str_vec(&["-n", "prod", "get", "-o", "json", "pods"])
        );
        let apply_args = str_vec(&["apply", "-f", "k8s.yaml"]);
        assert_eq!(
            build_kubectl_args(&apply_args, KubectlMode::Apply, 0),
            apply_args
        );
    }
}
