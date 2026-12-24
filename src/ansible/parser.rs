use serde::Serialize;
use serde_json::Value;

use crate::schema::{Status, is_zero};
use crate::util::{MAX_MSG_CHARS, fallback_error_msg, truncate_chars};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AnsibleTotals {
    #[serde(skip_serializing_if = "is_zero")]
    pub hosts: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub ok: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub changed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub failed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub unreachable: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub skipped: usize,
    pub duration_s: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AnsibleFailure {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    pub msg: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AnsibleReport {
    pub status: Status,
    pub totals: AnsibleTotals,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub failures: Vec<AnsibleFailure>,
}

impl AnsibleReport {
    pub fn fail_single(msg: String, duration_s: f64) -> Self {
        Self {
            status: Status::Fail,
            totals: AnsibleTotals {
                hosts: 0,
                ok: 0,
                changed: 0,
                failed: 0,
                unreachable: 0,
                skipped: 0,
                duration_s,
            },
            failures: vec![AnsibleFailure {
                host: None,
                task: None,
                msg,
            }],
        }
    }
}

pub fn parse_ansible_json(
    stdout: &str,
    stderr: &str,
    exit_code: i32,
    duration_s: f64,
) -> AnsibleReport {
    let Some(root) = parse_json_payload(stdout) else {
        if exit_code == 0 {
            return AnsibleReport {
                status: Status::Pass,
                totals: AnsibleTotals {
                    hosts: 0,
                    ok: 0,
                    changed: 0,
                    failed: 0,
                    unreachable: 0,
                    skipped: 0,
                    duration_s,
                },
                failures: Vec::new(),
            };
        }
        let msg = fallback_error_msg(
            stderr,
            stdout,
            format!("ansible-playbook exited with code {exit_code}"),
        );
        return AnsibleReport::fail_single(msg, duration_s);
    };

    let mut totals = AnsibleTotals {
        hosts: 0,
        ok: 0,
        changed: 0,
        failed: 0,
        unreachable: 0,
        skipped: 0,
        duration_s,
    };

    if let Some(stats) = root.get("stats").and_then(Value::as_object) {
        totals.hosts = stats.len();
        for host_stats in stats.values() {
            totals.ok += usize_field(host_stats, "ok");
            totals.changed += usize_field(host_stats, "changed");
            totals.failed += usize_field(host_stats, "failures");
            totals.unreachable += usize_field(host_stats, "unreachable");
            totals.skipped += usize_field(host_stats, "skipped");
        }
    }

    let mut failures = Vec::new();
    if let Some(plays) = root.get("plays").and_then(Value::as_array) {
        for play in plays {
            let Some(tasks) = play.get("tasks").and_then(Value::as_array) else {
                continue;
            };
            for task_entry in tasks {
                let task_name = task_entry
                    .get("task")
                    .and_then(|t| t.get("name"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);

                let Some(hosts_map) = task_entry.get("hosts").and_then(Value::as_object) else {
                    continue;
                };
                for (host, res) in hosts_map {
                    let is_failed = res.get("failed").and_then(Value::as_bool).unwrap_or(false);
                    let is_unreachable = res
                        .get("unreachable")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let is_ignored = res.get("ignored").and_then(Value::as_bool).unwrap_or(false);

                    if (is_failed || is_unreachable) && !is_ignored {
                        failures.push(AnsibleFailure {
                            host: Some(host.clone()),
                            task: task_name.clone(),
                            msg: extract_failure_msg(res, is_unreachable),
                        });
                    }
                }
            }
        }
    }

    let status = if exit_code == 0 && totals.failed == 0 && totals.unreachable == 0 {
        // When Ansible exits 0 with 0 unrecovered failures/unreachable hosts, any
        // `failed: true` task in `plays[]` was recovered by a `block`/`rescue` block.
        failures.clear();
        Status::Pass
    } else {
        Status::Fail
    };

    if status == Status::Fail && failures.is_empty() {
        let msg = fallback_error_msg(
            stderr,
            stdout,
            format!("ansible-playbook exited with code {exit_code}"),
        );
        failures.push(AnsibleFailure {
            host: None,
            task: None,
            msg,
        });
    }

    AnsibleReport {
        status,
        totals,
        failures,
    }
}

fn parse_json_payload(stdout: &str) -> Option<Value> {
    let trimmed = stdout.trim();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        return Some(v);
    }
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if start < end {
        serde_json::from_str::<Value>(&trimmed[start..=end]).ok()
    } else {
        None
    }
}

fn usize_field(obj: &Value, key: &str) -> usize {
    obj.get(key).and_then(Value::as_u64).unwrap_or(0) as usize
}

fn compact_lines(s: &str) -> String {
    s.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" | ")
}

fn extract_single_msg(obj: &Value) -> Option<String> {
    let msg = obj
        .get("msg")
        .and_then(Value::as_str)
        .map(compact_lines)
        .filter(|s| !s.is_empty());
    let stderr = obj
        .get("stderr")
        .and_then(Value::as_str)
        .map(compact_lines)
        .filter(|s| !s.is_empty());
    let stdout = obj
        .get("stdout")
        .and_then(Value::as_str)
        .map(compact_lines)
        .filter(|s| !s.is_empty());

    match (msg, stderr, stdout) {
        (Some(m), Some(e), _) if m.eq_ignore_ascii_case("non-zero return code") => {
            Some(format!("{m}: {e}"))
        }
        (Some(m), None, Some(o)) if m.eq_ignore_ascii_case("non-zero return code") => {
            Some(format!("{m}: {o}"))
        }
        (Some(m), _, _) => Some(m),
        (None, Some(e), _) => Some(e),
        (None, None, Some(o)) => Some(o),
        (None, None, None) => None,
    }
}

fn extract_failure_msg(res: &Value, is_unreachable: bool) -> String {
    // For looped tasks, extract per-item failure messages when top-level msg is generic.
    if let Some(items) = res.get("results").and_then(Value::as_array) {
        let item_msgs: Vec<String> = items
            .iter()
            .filter(|item| {
                item.get("failed").and_then(Value::as_bool).unwrap_or(false)
                    || item
                        .get("unreachable")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
            })
            .filter_map(extract_single_msg)
            .take(3)
            .collect();
        if !item_msgs.is_empty() {
            return truncate_chars(&item_msgs.join(" | "), MAX_MSG_CHARS);
        }
    }

    let raw = extract_single_msg(res).unwrap_or_else(|| {
        if is_unreachable {
            "host unreachable".to_string()
        } else {
            "task failed".to_string()
        }
    });
    truncate_chars(&raw, MAX_MSG_CHARS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::to_json;

    #[test]
    fn parses_passing_playbook_and_omits_zero_fields() {
        let stdout = r#"{
            "plays": [
                {
                    "play": {"name": "Setup"},
                    "tasks": [
                        {
                            "task": {"name": "Say hi"},
                            "hosts": {
                                "localhost": {"changed": false, "msg": "hi"}
                            }
                        }
                    ]
                }
            ],
            "stats": {
                "localhost": {
                    "changed": 2,
                    "failures": 0,
                    "ignored": 0,
                    "ok": 5,
                    "rescued": 0,
                    "skipped": 0,
                    "unreachable": 0
                }
            }
        }"#;

        let report = parse_ansible_json(stdout, "", 0, 1.23);
        assert_eq!(report.status, Status::Pass);
        assert_eq!(report.totals.hosts, 1);
        assert_eq!(report.totals.ok, 5);
        assert_eq!(report.totals.changed, 2);
        assert_eq!(report.totals.failed, 0);
        assert_eq!(report.totals.unreachable, 0);
        assert_eq!(report.totals.skipped, 0);
        assert!(report.failures.is_empty());

        let json = to_json(&report, false);
        assert_eq!(
            json,
            r#"{"status":"pass","totals":{"hosts":1,"ok":5,"changed":2,"duration_s":1.23}}"#
        );
    }

    #[test]
    fn parses_failed_and_unreachable_tasks_across_hosts() {
        let stdout = r#"{
            "plays": [
                {
                    "play": {"name": "Deploy"},
                    "tasks": [
                        {
                            "task": {"name": "Ignored check"},
                            "hosts": {
                                "web1": {"failed": true, "ignored": true, "msg": "ignored"}
                            }
                        },
                        {
                            "task": {"name": "Run migration"},
                            "hosts": {
                                "web1": {
                                    "failed": true,
                                    "msg": "non-zero return code",
                                    "stderr": "relation users does not exist"
                                },
                                "web2": {
                                    "unreachable": true,
                                    "msg": "Failed to connect to the host via ssh"
                                }
                            }
                        }
                    ]
                }
            ],
            "stats": {
                "web1": {"changed": 1, "failures": 1, "ignored": 1, "ok": 3, "rescued": 0, "skipped": 1, "unreachable": 0},
                "web2": {"changed": 0, "failures": 0, "ignored": 0, "ok": 0, "rescued": 0, "skipped": 0, "unreachable": 1}
            }
        }"#;

        let report = parse_ansible_json(stdout, "", 2, 4.5);
        assert_eq!(report.status, Status::Fail);
        assert_eq!(report.totals.hosts, 2);
        assert_eq!(report.totals.ok, 3);
        assert_eq!(report.totals.changed, 1);
        assert_eq!(report.totals.failed, 1);
        assert_eq!(report.totals.unreachable, 1);
        assert_eq!(report.totals.skipped, 1);
        assert_eq!(report.failures.len(), 2);
        assert_eq!(report.failures[0].host.as_deref(), Some("web1"));
        assert_eq!(report.failures[0].task.as_deref(), Some("Run migration"));
        assert_eq!(
            report.failures[0].msg,
            "non-zero return code: relation users does not exist"
        );
        assert_eq!(report.failures[1].host.as_deref(), Some("web2"));
        assert!(report.failures[1].msg.contains("Failed to connect"));
    }

    #[test]
    fn parses_looped_task_item_failures() {
        let stdout = r#"{
            "plays": [{
                "tasks": [{
                    "task": {"name": "Verify services"},
                    "hosts": {
                        "localhost": {
                            "failed": true,
                            "msg": "One or more items failed",
                            "results": [
                                {"failed": false, "msg": "ok"},
                                {"failed": true, "msg": "nginx is stopped"}
                            ]
                        }
                    }
                }]
            }],
            "stats": {
                "localhost": {"changed": 0, "failures": 1, "ok": 0, "skipped": 0, "unreachable": 0}
            }
        }"#;

        let report = parse_ansible_json(stdout, "", 2, 0.8);
        assert_eq!(report.status, Status::Fail);
        assert_eq!(report.failures.len(), 1);
        assert_eq!(report.failures[0].msg, "nginx is stopped");
    }

    #[test]
    fn falls_back_to_stderr_on_non_json_error() {
        let stderr = "ERROR! the playbook: missing.yml could not be found\n";
        let report = parse_ansible_json("", stderr, 1, 0.12);
        assert_eq!(report.status, Status::Fail);
        assert_eq!(report.failures.len(), 1);
        assert!(report.failures[0].host.is_none());
        assert!(report.failures[0].task.is_none());
        assert!(report.failures[0].msg.contains("missing.yml"));
    }

    #[test]
    fn rescued_block_task_does_not_mark_playbook_failed() {
        let out = r#"{
            "plays": [{
                "tasks": [{
                    "task": { "name": "Intentional rescued error" },
                    "hosts": {
                        "localhost": { "failed": true, "msg": "transient" }
                    }
                }]
            }],
            "stats": {
                "localhost": { "ok": 4, "changed": 0, "failures": 0, "unreachable": 0, "skipped": 0, "rescued": 1 }
            }
        }"#;
        let r = parse_ansible_json(out, "", 0, 0.42);
        assert_eq!(r.status, Status::Pass);
        assert!(r.failures.is_empty());
    }
}
