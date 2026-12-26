pub(crate) mod command;

mod parse;

use crate::contracts::captured::CapturedOutput;
use crate::tools::kubectl::parse::{parse_apply_output, parse_get_output, parse_rollout_status};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KubectlMode {
    Get,
    Apply,
    RolloutStatus,
}

#[derive(serde::Serialize)]
#[serde(untagged)]
pub enum Report {
    Get(parse::KubectlGetReport),
    Apply(parse::KubectlApplyReport),
    Rollout(parse::KubectlRolloutReport),
}

impl Report {
    pub fn fail_single(msg: String) -> Self {
        Self::Rollout(parse::KubectlRolloutReport {
            status: crate::contracts::schema::Status::Fail,
            message: None,
            error: Some(msg),
            duration_s: 0.0,
        })
    }
}

pub fn extract(out: &CapturedOutput, mode: KubectlMode) -> Report {
    match mode {
        KubectlMode::Get => Report::Get(parse_get_output(&out.stdout, &out.stderr, out.exit_code)),
        KubectlMode::Apply => {
            Report::Apply(parse_apply_output(&out.stdout, &out.stderr, out.exit_code))
        }
        KubectlMode::RolloutStatus => Report::Rollout(parse_rollout_status(
            &out.stdout,
            &out.stderr,
            out.exit_code,
            out.duration_s,
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contracts::schema::Status;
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
