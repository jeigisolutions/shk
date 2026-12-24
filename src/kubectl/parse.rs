use serde::Serialize;
use serde_json::Value;

use crate::schema::Status;
use crate::util::{MAX_VAL_CHARS, fallback_error_msg, truncate_chars};

fn is_zero<T: Default + PartialEq>(n: &T) -> bool {
    *n == T::default()
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KubectlItem {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ns: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ready: Option<String>,
    #[serde(skip_serializing_if = "is_zero")]
    pub restarts: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KubectlGetReport {
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    pub count: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<KubectlItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KubectlApplyReport {
    pub status: Status,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub created: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub configured: Vec<String>,
    #[serde(skip_serializing_if = "is_zero")]
    pub unchanged: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pruned: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub other: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dry_run: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KubectlRolloutReport {
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub duration_s: f64,
}

fn str_field<'a>(val: &'a Value, key: &str) -> Option<&'a str> {
    val.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

fn u64_field(val: &Value, key: &str) -> Option<u64> {
    val.get(key).and_then(Value::as_u64)
}

fn base_item(obj: &Value) -> KubectlItem {
    let meta = obj.get("metadata").unwrap_or(&Value::Null);
    KubectlItem {
        kind: None,
        name: str_field(meta, "name").unwrap_or("<unnamed>").to_string(),
        ns: str_field(meta, "namespace").map(str::to_string),
        phase: None,
        status: None,
        ready: None,
        restarts: 0,
        reason: None,
        detail: None,
    }
}

fn find_condition<'a>(status: &'a Value, cond_type: &str) -> Option<&'a Value> {
    status
        .get("conditions")
        .and_then(Value::as_array)?
        .iter()
        .find(|c| str_field(c, "type") == Some(cond_type))
}

fn parse_pod(obj: &Value) -> KubectlItem {
    let mut item = base_item(obj);
    let meta = obj.get("metadata").unwrap_or(&Value::Null);
    let spec = obj.get("spec").unwrap_or(&Value::Null);
    let status = obj.get("status").unwrap_or(&Value::Null);

    item.phase = str_field(status, "phase").map(str::to_string);

    let init_statuses = status
        .get("initContainerStatuses")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let container_statuses = status
        .get("containerStatuses")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let total_containers = if !container_statuses.is_empty() {
        container_statuses.len()
    } else {
        spec.get("containers")
            .and_then(Value::as_array)
            .map_or(0, Vec::len)
    };
    let ready_containers = container_statuses
        .iter()
        .filter(|cs| cs.get("ready").and_then(Value::as_bool) == Some(true))
        .count();
    if total_containers > 0 {
        item.ready = Some(format!("{ready_containers}/{total_containers}"));
    }

    let mut restarts = 0u64;
    let mut reason: Option<String> = None;
    let mut detail: Option<String> = None;

    for cs in init_statuses.iter().chain(container_statuses.iter()) {
        restarts += u64_field(cs, "restartCount").unwrap_or(0);
        if reason.is_none() {
            if let Some(waiting) = cs.get("state").and_then(|s| s.get("waiting"))
                && let Some(r) = str_field(waiting, "reason")
            {
                reason = Some(r.to_string());
                if let Some(m) = str_field(waiting, "message") {
                    detail = Some(truncate_chars(m, MAX_VAL_CHARS));
                }
            } else if let Some(term) = cs.get("state").and_then(|s| s.get("terminated")) {
                let exit = term.get("exitCode").and_then(Value::as_i64).unwrap_or(0);
                let term_reason = str_field(term, "reason");
                if exit != 0 || term_reason.is_some_and(|r| r != "Completed") {
                    reason = term_reason
                        .map(str::to_string)
                        .or_else(|| Some(format!("ExitCode:{exit}")));
                    if let Some(m) = str_field(term, "message") {
                        detail = Some(truncate_chars(m, MAX_VAL_CHARS));
                    }
                }
            } else if cs.get("ready").and_then(Value::as_bool) != Some(true)
                && let Some(last_term) = cs.get("lastState").and_then(|s| s.get("terminated"))
                && let Some(r) = str_field(last_term, "reason")
            {
                reason = Some(r.to_string());
            }
        }
    }

    if meta.get("deletionTimestamp").is_some() {
        reason = Some("Terminating".to_string());
    } else if reason.is_none() {
        if let Some(r) = str_field(status, "reason") {
            reason = Some(r.to_string());
            if let Some(m) = str_field(status, "message") {
                detail = Some(truncate_chars(m, MAX_VAL_CHARS));
            }
        } else if let Some(cond) = find_condition(status, "PodScheduled")
            && str_field(cond, "status") == Some("False")
        {
            reason = str_field(cond, "reason").map(str::to_string);
            if let Some(m) = str_field(cond, "message") {
                detail = Some(truncate_chars(m, MAX_VAL_CHARS));
            }
        }
    }

    item.restarts = restarts;
    item.reason = reason;
    item.detail = detail;
    item
}

fn parse_workload(obj: &Value) -> KubectlItem {
    let mut item = base_item(obj);
    let spec = obj.get("spec").unwrap_or(&Value::Null);
    let status = obj.get("status").unwrap_or(&Value::Null);

    let desired = u64_field(spec, "replicas")
        .or_else(|| u64_field(status, "replicas"))
        .unwrap_or(1);
    let ready = u64_field(status, "readyReplicas").unwrap_or(0);
    let unavailable = u64_field(status, "unavailableReplicas").unwrap_or(0);

    item.ready = Some(format!("{ready}/{desired}"));
    item.status = Some(if ready >= desired && unavailable == 0 {
        "Ready".to_string()
    } else {
        "Degraded".to_string()
    });

    if let Some(conds) = status.get("conditions").and_then(Value::as_array) {
        for cond in conds {
            let ctype = str_field(cond, "type").unwrap_or("");
            let cstatus = str_field(cond, "status").unwrap_or("");
            let unhealthy = (matches!(ctype, "Available" | "Progressing") && cstatus == "False")
                || (ctype == "ReplicaFailure" && cstatus == "True");
            if unhealthy {
                item.reason = str_field(cond, "reason").map(str::to_string);
                if let Some(m) = str_field(cond, "message") {
                    item.detail = Some(truncate_chars(m, MAX_VAL_CHARS));
                }
                break;
            }
        }
    }

    item
}

fn parse_daemonset(obj: &Value) -> KubectlItem {
    let mut item = base_item(obj);
    let status = obj.get("status").unwrap_or(&Value::Null);
    let desired = u64_field(status, "desiredNumberScheduled").unwrap_or(0);
    let ready = u64_field(status, "numberReady").unwrap_or(0);
    item.ready = Some(format!("{ready}/{desired}"));
    item.status = Some(if ready >= desired {
        "Ready".to_string()
    } else {
        "NotReady".to_string()
    });
    item
}

fn parse_service(obj: &Value) -> KubectlItem {
    let mut item = base_item(obj);
    let spec = obj.get("spec").unwrap_or(&Value::Null);
    let status = obj.get("status").unwrap_or(&Value::Null);

    item.status = str_field(spec, "type").map(str::to_string);

    let mut parts = Vec::new();
    if let Some(ip) = str_field(spec, "clusterIP") {
        parts.push(ip.to_string());
    }
    if let Some(ing) = status
        .get("loadBalancer")
        .and_then(|lb| lb.get("ingress"))
        .and_then(Value::as_array)
        && let Some(first) = ing.first()
        && let Some(ext) = str_field(first, "ip").or_else(|| str_field(first, "hostname"))
    {
        parts.push(format!("ext:{ext}"));
    }
    if let Some(ports) = spec.get("ports").and_then(Value::as_array) {
        let port_list: Vec<String> = ports
            .iter()
            .filter_map(|p| {
                let port = u64_field(p, "port")?;
                let proto = str_field(p, "protocol").unwrap_or("TCP");
                if let Some(np) = u64_field(p, "nodePort") {
                    Some(format!("{port}:{np}/{proto}"))
                } else {
                    Some(format!("{port}/{proto}"))
                }
            })
            .collect();
        if !port_list.is_empty() {
            parts.push(port_list.join(","));
        }
    }
    if !parts.is_empty() {
        item.detail = Some(parts.join(" "));
    }
    item
}

fn parse_node(obj: &Value) -> KubectlItem {
    let mut item = base_item(obj);
    let spec = obj.get("spec").unwrap_or(&Value::Null);
    let status = obj.get("status").unwrap_or(&Value::Null);

    let ready_cond = find_condition(status, "Ready");
    let is_ready = ready_cond.and_then(|c| str_field(c, "status")) == Some("True");
    let mut node_status = if is_ready { "Ready" } else { "NotReady" }.to_string();
    if spec.get("unschedulable").and_then(Value::as_bool) == Some(true) {
        node_status.push_str(",SchedulingDisabled");
    }
    item.status = Some(node_status);

    let mut pressures = Vec::new();
    if let Some(conds) = status.get("conditions").and_then(Value::as_array) {
        for cond in conds {
            let ctype = str_field(cond, "type").unwrap_or("");
            if ctype != "Ready" && str_field(cond, "status") == Some("True") {
                pressures.push(ctype);
            }
        }
    }
    if !pressures.is_empty() {
        item.reason = Some(pressures.join(","));
    } else if !is_ready {
        item.reason = ready_cond
            .and_then(|c| str_field(c, "reason"))
            .map(str::to_string);
    }

    if let Some(ver) = status
        .get("nodeInfo")
        .and_then(|ni| str_field(ni, "kubeletVersion"))
    {
        item.detail = Some(ver.to_string());
    }
    item
}

fn parse_event(obj: &Value) -> KubectlItem {
    let mut item = base_item(obj);
    if let Some(involved) = obj.get("involvedObject")
        && let Some(obj_name) = str_field(involved, "name")
    {
        item.name = match str_field(involved, "kind") {
            Some(k) => format!("{k}/{obj_name}"),
            None => obj_name.to_string(),
        };
    }
    item.status = str_field(obj, "type").map(str::to_string);
    item.reason = str_field(obj, "reason").map(str::to_string);

    let count = u64_field(obj, "count").unwrap_or(1);
    if let Some(msg) = str_field(obj, "message") {
        let formatted = if count > 1 {
            format!("(x{count}) {msg}")
        } else {
            msg.to_string()
        };
        item.detail = Some(truncate_chars(&formatted, MAX_VAL_CHARS));
    }
    item
}

fn parse_job(obj: &Value) -> KubectlItem {
    let mut item = base_item(obj);
    let spec = obj.get("spec").unwrap_or(&Value::Null);
    let status = obj.get("status").unwrap_or(&Value::Null);

    let completions = u64_field(spec, "completions").unwrap_or(1);
    let succeeded = u64_field(status, "succeeded").unwrap_or(0);
    let failed = u64_field(status, "failed").unwrap_or(0);
    item.ready = Some(format!("{succeeded}/{completions}"));

    if let Some(cond) = find_condition(status, "Failed")
        && str_field(cond, "status") == Some("True")
    {
        item.status = Some("Failed".to_string());
        item.reason = str_field(cond, "reason").map(str::to_string);
    } else if succeeded >= completions {
        item.status = Some("Complete".to_string());
    } else if failed > 0 {
        item.status = Some(format!("Active(failed:{failed})"));
    } else {
        item.status = Some("Active".to_string());
    }
    item
}

fn parse_generic(obj: &Value) -> KubectlItem {
    let mut item = base_item(obj);
    if let Some(status) = obj.get("status") {
        item.phase = str_field(status, "phase").map(str::to_string);
        if let Some(cond) = find_condition(status, "Ready") {
            let ready = str_field(cond, "status") == Some("True");
            item.status = Some(if ready { "Ready" } else { "NotReady" }.to_string());
            if !ready {
                item.reason = str_field(cond, "reason").map(str::to_string);
            }
        }
    }
    item
}

fn parse_single_object(obj: &Value, include_kind: bool) -> KubectlItem {
    let kind = str_field(obj, "kind").unwrap_or("");
    let mut item = match kind {
        "Pod" => parse_pod(obj),
        "Deployment" | "StatefulSet" | "ReplicaSet" => parse_workload(obj),
        "DaemonSet" => parse_daemonset(obj),
        "Service" => parse_service(obj),
        "Node" => parse_node(obj),
        "Event" => parse_event(obj),
        "Job" => parse_job(obj),
        _ => parse_generic(obj),
    };
    if include_kind && !kind.is_empty() {
        item.kind = Some(kind.to_string());
    }
    item
}

pub fn parse_get_output(stdout: &str, stderr: &str, exit_code: i32) -> KubectlGetReport {
    if exit_code != 0 {
        let msg = fallback_error_msg(
            stderr,
            stdout,
            format!("kubectl get exited with code {exit_code}"),
        );
        return KubectlGetReport {
            status: Status::Fail,
            kind: None,
            count: 0,
            items: Vec::new(),
            error: Some(msg),
        };
    }

    let Ok(val) = serde_json::from_str::<Value>(stdout) else {
        let msg = fallback_error_msg(stderr, stdout, "invalid JSON from kubectl get".to_string());
        return KubectlGetReport {
            status: Status::Fail,
            kind: None,
            count: 0,
            items: Vec::new(),
            error: Some(msg),
        };
    };

    if let Some(raw_items) = val.get("items").and_then(Value::as_array) {
        let first_kind = raw_items.first().and_then(|o| str_field(o, "kind"));
        let homogeneous =
            first_kind.is_some() && raw_items.iter().all(|o| str_field(o, "kind") == first_kind);

        let top_kind = if homogeneous {
            first_kind.map(str::to_string)
        } else {
            str_field(&val, "kind").map(|k| {
                k.strip_suffix("List")
                    .filter(|s| !s.is_empty())
                    .unwrap_or(k)
                    .to_string()
            })
        };

        let items: Vec<KubectlItem> = raw_items
            .iter()
            .map(|o| parse_single_object(o, !homogeneous))
            .collect();

        KubectlGetReport {
            status: Status::Pass,
            kind: top_kind,
            count: items.len(),
            items,
            error: None,
        }
    } else {
        let top_kind = str_field(&val, "kind").map(str::to_string);
        let item = parse_single_object(&val, false);
        KubectlGetReport {
            status: Status::Pass,
            kind: top_kind,
            count: 1,
            items: vec![item],
            error: None,
        }
    }
}

pub fn parse_apply_output(stdout: &str, stderr: &str, exit_code: i32) -> KubectlApplyReport {
    let mut created = Vec::new();
    let mut configured = Vec::new();
    let mut unchanged = 0usize;
    let mut pruned = Vec::new();
    let mut other = Vec::new();
    let mut dry_run: Option<String> = None;

    for raw in stdout.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let clean = if let Some(stripped) = line.strip_suffix(" (server dry run)") {
            dry_run = Some("server".to_string());
            stripped
        } else if let Some(stripped) = line.strip_suffix(" (dry run)") {
            dry_run = Some("client".to_string());
            stripped
        } else {
            line
        };

        if let Some((resource, action)) = clean.rsplit_once(' ') {
            match action {
                "created" => created.push(resource.to_string()),
                "configured" => configured.push(resource.to_string()),
                "unchanged" => unchanged += 1,
                "pruned" => pruned.push(resource.to_string()),
                _ => other.push(line.to_string()),
            }
        } else {
            other.push(line.to_string());
        }
    }

    let (status, error) = if exit_code == 0 {
        (Status::Pass, None)
    } else {
        let msg = fallback_error_msg(
            stderr,
            stdout,
            format!("kubectl apply exited with code {exit_code}"),
        );
        (Status::Fail, Some(msg))
    };

    KubectlApplyReport {
        status,
        created,
        configured,
        unchanged,
        pruned,
        other,
        dry_run,
        error,
    }
}

pub fn parse_rollout_status(
    stdout: &str,
    stderr: &str,
    exit_code: i32,
    duration_s: f64,
) -> KubectlRolloutReport {
    let last_stdout = stdout
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .map(str::to_string);

    if exit_code == 0 {
        KubectlRolloutReport {
            status: Status::Pass,
            message: last_stdout,
            error: None,
            duration_s,
        }
    } else {
        let msg = fallback_error_msg(
            stderr,
            stdout,
            format!("kubectl rollout status exited with code {exit_code}"),
        );
        KubectlRolloutReport {
            status: Status::Fail,
            message: last_stdout,
            error: Some(msg),
            duration_s,
        }
    }
}
