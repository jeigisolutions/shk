use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckDetail {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChecksSummary {
    pub total: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub passed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub failed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub pending: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub skipped: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub failures: Vec<CheckDetail>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pending_checks: Vec<CheckDetail>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JobSummary {
    pub name: String,
    pub state: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub failed_steps: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunViewReport {
    pub id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub state: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub jobs_total: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub jobs_passed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub jobs_failed: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub jobs: Vec<JobSummary>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

fn non_empty_str(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn lower_str(v: &Value, key: &str) -> Option<String> {
    non_empty_str(v, key).map(|s| s.to_ascii_lowercase())
}

fn resolve_run_state(v: &Value) -> String {
    lower_str(v, "conclusion")
        .or_else(|| lower_str(v, "status"))
        .unwrap_or_else(|| "unknown".to_string())
}

fn distinct_title(v: &Value, workflow: Option<&str>) -> Option<String> {
    let title = non_empty_str(v, "displayTitle")?;
    if workflow.is_some_and(|w| w == title) {
        None
    } else {
        Some(title)
    }
}

fn record_check(
    summary: &mut ChecksSummary,
    bucket: &str,
    name: String,
    workflow: Option<String>,
    state: String,
) {
    summary.total += 1;
    match bucket {
        "pass" => summary.passed += 1,
        "skipping" | "skipped" | "neutral" => summary.skipped += 1,
        "pending" => {
            summary.pending += 1;
            summary.pending_checks.push(CheckDetail {
                name,
                workflow,
                state,
            });
        }
        _ => {
            summary.failed += 1;
            summary.failures.push(CheckDetail {
                name,
                workflow,
                state,
            });
        }
    }
}

pub fn parse_pr_checks(stdout: &str) -> Result<ChecksSummary, String> {
    let val: Value = serde_json::from_str(stdout).map_err(|e| format!("invalid gh json: {e}"))?;
    let arr = val
        .as_array()
        .ok_or_else(|| "expected JSON array".to_string())?;
    let mut summary = ChecksSummary {
        total: 0,
        passed: 0,
        failed: 0,
        pending: 0,
        skipped: 0,
        failures: Vec::new(),
        pending_checks: Vec::new(),
    };
    for item in arr {
        let name = non_empty_str(item, "name").unwrap_or_else(|| "check".to_string());
        let workflow = non_empty_str(item, "workflow");
        let state = lower_str(item, "state").unwrap_or_else(|| "unknown".to_string());
        let bucket = lower_str(item, "bucket").unwrap_or_else(|| state.clone());
        record_check(&mut summary, &bucket, name, workflow, state);
    }
    Ok(summary)
}

pub fn parse_run_view(stdout: &str) -> Result<RunViewReport, String> {
    let val: Value = serde_json::from_str(stdout).map_err(|e| format!("invalid gh json: {e}"))?;
    let workflow = non_empty_str(&val, "workflowName");
    let title = distinct_title(&val, workflow.as_deref());
    let mut jobs_passed = 0usize;
    let mut jobs_failed = 0usize;
    let jobs: Vec<JobSummary> = val
        .get("jobs")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|j| {
                    let state = resolve_run_state(j);
                    match state.as_str() {
                        "success" => jobs_passed += 1,
                        "failure" | "cancelled" | "timed_out" | "startup_failure" => {
                            jobs_failed += 1;
                        }
                        _ => {}
                    }
                    let failed_steps = j
                        .get("steps")
                        .and_then(Value::as_array)
                        .map(|steps| {
                            steps
                                .iter()
                                .filter(|s| {
                                    matches!(
                                        lower_str(s, "conclusion").as_deref(),
                                        Some("failure" | "cancelled" | "timed_out")
                                    )
                                })
                                .filter_map(|s| non_empty_str(s, "name"))
                                .collect()
                        })
                        .unwrap_or_default();
                    JobSummary {
                        name: non_empty_str(j, "name").unwrap_or_else(|| "job".to_string()),
                        state,
                        failed_steps,
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let jobs_total = jobs.len();
    Ok(RunViewReport {
        id: val.get("databaseId").and_then(Value::as_u64).unwrap_or(0),
        workflow,
        title,
        state: resolve_run_state(&val),
        jobs_total,
        jobs_passed,
        jobs_failed,
        jobs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pr_checks_compactly() {
        let raw = r#"[
            {"name":"rustfmt","state":"SUCCESS","bucket":"pass","workflow":"CI"},
            {"name":"clippy","state":"FAILURE","bucket":"fail","workflow":"CI"},
            {"name":"docs","state":"SKIPPED","bucket":"skipping","workflow":"CI"}
        ]"#;
        let r = parse_pr_checks(raw).unwrap();
        assert_eq!(r.total, 3);
        assert_eq!(r.passed, 1);
        assert_eq!(r.failed, 1);
        assert_eq!(r.skipped, 1);
        assert_eq!(r.failures[0].name, "clippy");
        assert_eq!(r.failures[0].workflow.as_deref(), Some("CI"));
    }

    #[test]
    fn parses_run_view_with_failed_steps() {
        let raw = r#"{
            "databaseId": 555,
            "displayTitle": "Build",
            "workflowName": "CI",
            "status": "completed",
            "conclusion": "failure",
            "jobs": [
                {"name":"lint","status":"completed","conclusion":"success","steps":[{"name":"fmt","conclusion":"success"}]},
                {"name":"test","status":"completed","conclusion":"failure","steps":[{"name":"setup","conclusion":"success"},{"name":"cargo test","conclusion":"failure"}]}
            ]
        }"#;
        let r = parse_run_view(raw).unwrap();
        assert_eq!(r.jobs_total, 2);
        assert_eq!(r.jobs_passed, 1);
        assert_eq!(r.jobs_failed, 1);
        assert!(r.jobs[0].failed_steps.is_empty());
        assert_eq!(r.jobs[1].failed_steps, vec!["cargo test"]);
    }
}
