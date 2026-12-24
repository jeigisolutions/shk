pub mod parse;

use crate::kubectl::parse::{parse_apply_output, parse_get_output, parse_rollout_status};
use crate::schema::Status;
use crate::util::{
    emit_json, has_help_flag, insert_flags_at, skip_leading_flags, spawn_or_emit_fail,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KubectlMode {
    Get,
    Apply,
    RolloutStatus,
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
pub fn detect_kubectl_mode(args: &[String]) -> Option<(KubectlMode, usize)> {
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

pub fn run_kubectl(
    kubectl_bin: &str,
    env_vars: &[(String, String)],
    args: &[String],
    mode: KubectlMode,
    sub_idx: usize,
    pretty: bool,
) -> i32 {
    let full_args = build_kubectl_args(args, mode, sub_idx);

    let Ok(captured) = spawn_or_emit_fail(kubectl_bin, env_vars, &full_args, pretty, |msg| {
        parse::KubectlRolloutReport {
            status: Status::Fail,
            message: None,
            error: Some(msg),
            duration_s: 0.0,
        }
    }) else {
        return 127;
    };

    match mode {
        KubectlMode::Get => {
            let report = parse_get_output(&captured.stdout, &captured.stderr, captured.exit_code);
            emit_json(&report, pretty);
        }
        KubectlMode::Apply => {
            let report = parse_apply_output(&captured.stdout, &captured.stderr, captured.exit_code);
            emit_json(&report, pretty);
        }
        KubectlMode::RolloutStatus => {
            let report = parse_rollout_status(
                &captured.stdout,
                &captured.stderr,
                captured.exit_code,
                captured.duration_s,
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

    #[test]
    fn parses_pod_list_with_healthy_and_crashing_pods() {
        let json = r#"{
            "apiVersion": "v1",
            "kind": "List",
            "items": [
                {
                    "kind": "Pod",
                    "metadata": { "name": "api-1", "namespace": "prod" },
                    "status": {
                        "phase": "Running",
                        "containerStatuses": [
                            { "name": "api", "ready": true, "restartCount": 0, "state": { "running": {} } }
                        ]
                    }
                },
                {
                    "kind": "Pod",
                    "metadata": { "name": "worker-2", "namespace": "prod" },
                    "status": {
                        "phase": "Running",
                        "containerStatuses": [
                            {
                                "name": "worker",
                                "ready": false,
                                "restartCount": 7,
                                "state": {
                                    "waiting": {
                                        "reason": "CrashLoopBackOff",
                                        "message": "back-off 5m0s restarting failed container"
                                    }
                                }
                            }
                        ]
                    }
                }
            ]
        }"#;
        let detail = format!(
            "back-off 5m0s restarting failed container {}",
            "界".repeat(2048)
        );
        let json = json.replace("back-off 5m0s restarting failed container", &detail);
        let r = parse_get_output(&json, "", 0);
        assert_eq!(r.status, Status::Pass);
        assert_eq!(r.kind.as_deref(), Some("Pod"));
        assert_eq!(r.count, 2);
        assert_eq!(r.items[0].name, "api-1");
        assert_eq!(r.items[0].ns.as_deref(), Some("prod"));
        assert_eq!(r.items[0].phase.as_deref(), Some("Running"));
        assert_eq!(r.items[0].ready.as_deref(), Some("1/1"));
        assert_eq!(r.items[0].restarts, 0);
        assert!(r.items[0].reason.is_none());

        assert_eq!(r.items[1].name, "worker-2");
        assert_eq!(r.items[1].ready.as_deref(), Some("0/1"));
        assert_eq!(r.items[1].restarts, 7);
        assert_eq!(r.items[1].reason.as_deref(), Some("CrashLoopBackOff"));
        assert!(r.items[1].detail.as_deref().unwrap().contains(&detail));
    }

    #[test]
    fn parses_mixed_list_deployments_services_nodes_events() {
        let json = r#"{
            "kind": "List",
            "items": [
                {
                    "kind": "Deployment",
                    "metadata": { "name": "web", "namespace": "default" },
                    "spec": { "replicas": 3 },
                    "status": {
                        "readyReplicas": 1,
                        "unavailableReplicas": 2,
                        "conditions": [
                            { "type": "Progressing", "status": "False", "reason": "ProgressDeadlineExceeded" }
                        ]
                    }
                },
                {
                    "kind": "Service",
                    "metadata": { "name": "web-svc", "namespace": "default" },
                    "spec": {
                        "type": "ClusterIP",
                        "clusterIP": "10.96.0.10",
                        "ports": [{ "port": 80, "protocol": "TCP" }]
                    }
                },
                {
                    "kind": "Node",
                    "metadata": { "name": "node-1" },
                    "status": {
                        "conditions": [
                            { "type": "Ready", "status": "True" },
                            { "type": "DiskPressure", "status": "True" }
                        ],
                        "nodeInfo": { "kubeletVersion": "v1.31.2" }
                    }
                },
                {
                    "kind": "Event",
                    "metadata": { "name": "ev-1", "namespace": "default" },
                    "involvedObject": { "kind": "Pod", "name": "worker-2" },
                    "type": "Warning",
                    "reason": "BackOff",
                    "count": 5,
                    "message": "Back-off restarting failed container"
                }
            ]
        }"#;
        let r = parse_get_output(json, "", 0);
        assert_eq!(r.status, Status::Pass);
        assert_eq!(r.kind.as_deref(), Some("List"));
        assert_eq!(r.count, 4);

        assert_eq!(r.items[0].kind.as_deref(), Some("Deployment"));
        assert_eq!(r.items[0].ready.as_deref(), Some("1/3"));
        assert_eq!(r.items[0].status.as_deref(), Some("Degraded"));
        assert_eq!(
            r.items[0].reason.as_deref(),
            Some("ProgressDeadlineExceeded")
        );

        assert_eq!(r.items[1].kind.as_deref(), Some("Service"));
        assert_eq!(r.items[1].status.as_deref(), Some("ClusterIP"));
        assert_eq!(r.items[1].detail.as_deref(), Some("10.96.0.10 80/TCP"));

        assert_eq!(r.items[2].kind.as_deref(), Some("Node"));
        assert_eq!(r.items[2].status.as_deref(), Some("Ready"));
        assert_eq!(r.items[2].reason.as_deref(), Some("DiskPressure"));
        assert_eq!(r.items[2].detail.as_deref(), Some("v1.31.2"));

        assert_eq!(r.items[3].kind.as_deref(), Some("Event"));
        assert_eq!(r.items[3].name, "Pod/worker-2");
        assert_eq!(r.items[3].status.as_deref(), Some("Warning"));
        assert_eq!(r.items[3].reason.as_deref(), Some("BackOff"));
        assert_eq!(
            r.items[3].detail.as_deref(),
            Some("(x5) Back-off restarting failed container")
        );
    }

    #[test]
    fn parses_get_failure() {
        let r = parse_get_output(
            "",
            "Error from server (NotFound): pods \"nope\" not found\n",
            1,
        );
        assert_eq!(r.status, Status::Fail);
        assert_eq!(r.count, 0);
        assert!(r.error.as_deref().unwrap().contains("NotFound"));
    }

    #[test]
    fn parses_apply_pass_dry_run_and_fail() {
        let stdout = "\
configmap/app-cfg created (dry run)
deployment.apps/api configured (dry run)
service/api unchanged (dry run)
service/metrics unchanged (dry run)
";
        let r = parse_apply_output(stdout, "", 0);
        assert_eq!(r.status, Status::Pass);
        assert_eq!(r.created, vec!["configmap/app-cfg"]);
        assert_eq!(r.configured, vec!["deployment.apps/api"]);
        assert_eq!(r.unchanged, 2);
        assert_eq!(r.dry_run.as_deref(), Some("client"));
        assert!(r.error.is_none());

        let fail = parse_apply_output("", "error: error parsing bad.yaml: invalid YAML\n", 1);
        assert_eq!(fail.status, Status::Fail);
        assert!(fail.error.as_deref().unwrap().contains("invalid YAML"));
    }

    #[test]
    fn parses_rollout_status_pass_and_fail() {
        let stdout = "\
Waiting for deployment \"api\" rollout to finish: 1 of 3 updated replicas are available...
Waiting for deployment \"api\" rollout to finish: 2 of 3 updated replicas are available...
deployment \"api\" successfully rolled out
";
        let ok = parse_rollout_status(stdout, "", 0, 4.2);
        assert_eq!(ok.status, Status::Pass);
        assert_eq!(
            ok.message.as_deref(),
            Some("deployment \"api\" successfully rolled out")
        );
        assert!(ok.error.is_none());

        let fail = parse_rollout_status(
            "Waiting for deployment \"api\" rollout to finish: 0 of 3 updated replicas are available...\n",
            "error: deployment \"api\" exceeded its progress deadline\n",
            1,
            60.0,
        );
        assert_eq!(fail.status, Status::Fail);
        assert!(
            fail.error
                .as_deref()
                .unwrap()
                .contains("exceeded its progress deadline")
        );
    }
}
