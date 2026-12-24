use serde::Serialize;
use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PrListReport {
    pub count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cols: Vec<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Vec<Value>>,
}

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
pub struct PrViewReport {
    pub number: u64,
    pub title: String,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mergeable: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checks: Option<ChecksSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunListReport {
    pub count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cols: Vec<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Vec<Value>>,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IssueSummary {
    pub number: u64,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IssueListReport {
    pub count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cols: Vec<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Vec<Value>>,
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

fn extract_author(v: &Value) -> Option<String> {
    v.get("author")
        .and_then(|a| {
            a.get("login")
                .and_then(Value::as_str)
                .or_else(|| a.as_str())
        })
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn extract_labels(v: &Value) -> Vec<String> {
    v.get("labels")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|l| l.get("name").and_then(Value::as_str).or_else(|| l.as_str()))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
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

fn uniform_value<'a>(
    mut iter: impl Iterator<Item = Option<&'a str>>,
    len: usize,
) -> Option<String> {
    if len <= 1 {
        return None;
    }
    let first = iter.next()??;
    if iter.all(|item| item == Some(first)) {
        Some(first.to_string())
    } else {
        None
    }
}

fn opt_str_val(s: Option<String>) -> Value {
    match s {
        Some(v) => Value::String(v),
        None => Value::String(String::new()),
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

fn classify_rollup_bucket(
    status: Option<&str>,
    conclusion: Option<&str>,
    state: Option<&str>,
) -> (&'static str, String) {
    if let Some(c) = conclusion {
        let bucket = match c {
            "success" => "pass",
            "skipped" | "neutral" | "stale" => "skipped",
            _ => "fail",
        };
        return (bucket, c.to_string());
    }
    if let Some(st) = status {
        let bucket = match st {
            "completed" => "pass",
            _ => "pending",
        };
        return (bucket, st.to_string());
    }
    if let Some(st) = state {
        let bucket = match st {
            "success" => "pass",
            "pending" | "expected" => "pending",
            _ => "fail",
        };
        return (bucket, st.to_string());
    }
    ("pending", "unknown".to_string())
}

fn summarize_rollup(items: &[Value]) -> Option<ChecksSummary> {
    if items.is_empty() {
        return None;
    }
    let mut summary = ChecksSummary {
        total: 0,
        passed: 0,
        failed: 0,
        pending: 0,
        skipped: 0,
        failures: Vec::new(),
        pending_checks: Vec::new(),
    };
    for item in items {
        let name = non_empty_str(item, "name")
            .or_else(|| non_empty_str(item, "context"))
            .unwrap_or_else(|| "check".to_string());
        let workflow = non_empty_str(item, "workflowName");
        let status = lower_str(item, "status");
        let conclusion = lower_str(item, "conclusion");
        let state_field = lower_str(item, "state");
        let (bucket, state) = classify_rollup_bucket(
            status.as_deref(),
            conclusion.as_deref(),
            state_field.as_deref(),
        );
        record_check(&mut summary, bucket, name, workflow, state);
    }
    Some(summary)
}

pub fn parse_pr_list(stdout: &str) -> Result<PrListReport, String> {
    let val: Value = serde_json::from_str(stdout).map_err(|e| format!("invalid gh json: {e}"))?;
    let arr = val
        .as_array()
        .ok_or_else(|| "expected JSON array".to_string())?;
    if arr.is_empty() {
        return Ok(PrListReport {
            count: 0,
            state: None,
            cols: Vec::new(),
            rows: Vec::new(),
        });
    }

    let items: Vec<_> = arr
        .iter()
        .map(|item| {
            (
                item.get("number").and_then(Value::as_u64).unwrap_or(0),
                non_empty_str(item, "title").unwrap_or_default(),
                lower_str(item, "state"),
                extract_author(item),
                non_empty_str(item, "headRefName"),
                item.get("isDraft")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            )
        })
        .collect();

    let state = uniform_value(items.iter().map(|i| i.2.as_deref()), items.len());
    let has_draft = items.iter().any(|i| i.5);
    let mut cols = vec!["number", "title", "author", "branch"];
    if state.is_none() {
        cols.push("state");
    }
    if has_draft {
        cols.push("draft");
    }

    let rows = items
        .into_iter()
        .map(|(number, title, st, author, branch, draft)| {
            let mut row = vec![
                json!(number),
                Value::String(title),
                opt_str_val(author),
                opt_str_val(branch),
            ];
            if state.is_none() {
                row.push(opt_str_val(st));
            }
            if has_draft {
                row.push(Value::Bool(draft));
            }
            row
        })
        .collect();

    Ok(PrListReport {
        count: arr.len(),
        state,
        cols,
        rows,
    })
}

pub fn parse_pr_view(stdout: &str) -> Result<PrViewReport, String> {
    let val: Value = serde_json::from_str(stdout).map_err(|e| format!("invalid gh json: {e}"))?;
    let mergeable = lower_str(&val, "mergeable").filter(|m| m != "unknown");
    let checks = val
        .get("statusCheckRollup")
        .and_then(Value::as_array)
        .and_then(|arr| summarize_rollup(arr));
    Ok(PrViewReport {
        number: val.get("number").and_then(Value::as_u64).unwrap_or(0),
        title: non_empty_str(&val, "title").unwrap_or_default(),
        state: lower_str(&val, "state").unwrap_or_else(|| "unknown".to_string()),
        author: extract_author(&val),
        head: non_empty_str(&val, "headRefName"),
        base: non_empty_str(&val, "baseRefName"),
        mergeable,
        checks,
    })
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

pub fn parse_run_list(stdout: &str) -> Result<RunListReport, String> {
    let val: Value = serde_json::from_str(stdout).map_err(|e| format!("invalid gh json: {e}"))?;
    let arr = val
        .as_array()
        .ok_or_else(|| "expected JSON array".to_string())?;
    if arr.is_empty() {
        return Ok(RunListReport {
            count: 0,
            workflow: None,
            branch: None,
            cols: Vec::new(),
            rows: Vec::new(),
        });
    }

    let items: Vec<_> = arr
        .iter()
        .map(|item| {
            let workflow = non_empty_str(item, "workflowName");
            let title = distinct_title(item, workflow.as_deref());
            (
                item.get("databaseId").and_then(Value::as_u64).unwrap_or(0),
                workflow,
                title,
                resolve_run_state(item),
                non_empty_str(item, "headBranch"),
                non_empty_str(item, "event"),
            )
        })
        .collect();

    let workflow = uniform_value(items.iter().map(|i| i.1.as_deref()), items.len());
    let branch = uniform_value(items.iter().map(|i| i.4.as_deref()), items.len());
    let has_title = items.iter().any(|i| i.2.is_some());

    let mut cols = vec!["id", "state", "event"];
    if workflow.is_none() {
        cols.push("workflow");
    }
    if has_title {
        cols.push("title");
    }
    if branch.is_none() {
        cols.push("branch");
    }

    let rows = items
        .into_iter()
        .map(|(id, wf, title, state, br, event)| {
            let mut row = vec![json!(id), Value::String(state), opt_str_val(event)];
            if workflow.is_none() {
                row.push(opt_str_val(wf));
            }
            if has_title {
                row.push(opt_str_val(title));
            }
            if branch.is_none() {
                row.push(opt_str_val(br));
            }
            row
        })
        .collect();

    Ok(RunListReport {
        count: arr.len(),
        workflow,
        branch,
        cols,
        rows,
    })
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

fn parse_issue_item(item: &Value) -> IssueSummary {
    IssueSummary {
        number: item.get("number").and_then(Value::as_u64).unwrap_or(0),
        title: non_empty_str(item, "title").unwrap_or_default(),
        state: lower_str(item, "state"),
        author: extract_author(item),
        labels: extract_labels(item),
    }
}

pub fn parse_issue_list(stdout: &str) -> Result<IssueListReport, String> {
    let val: Value = serde_json::from_str(stdout).map_err(|e| format!("invalid gh json: {e}"))?;
    let arr = val
        .as_array()
        .ok_or_else(|| "expected JSON array".to_string())?;
    if arr.is_empty() {
        return Ok(IssueListReport {
            count: 0,
            state: None,
            cols: Vec::new(),
            rows: Vec::new(),
        });
    }

    let issues: Vec<IssueSummary> = arr.iter().map(parse_issue_item).collect();
    let state = uniform_value(issues.iter().map(|i| i.state.as_deref()), issues.len());
    let has_labels = issues.iter().any(|i| !i.labels.is_empty());

    let mut cols = vec!["number", "title", "author"];
    if state.is_none() {
        cols.push("state");
    }
    if has_labels {
        cols.push("labels");
    }

    let rows = issues
        .into_iter()
        .map(|issue| {
            let mut row = vec![
                json!(issue.number),
                Value::String(issue.title),
                opt_str_val(issue.author),
            ];
            if state.is_none() {
                row.push(opt_str_val(issue.state));
            }
            if has_labels {
                row.push(Value::String(issue.labels.join(",")));
            }
            row
        })
        .collect();

    Ok(IssueListReport {
        count: arr.len(),
        state,
        cols,
        rows,
    })
}

pub fn parse_issue_view(stdout: &str) -> Result<IssueSummary, String> {
    let val: Value = serde_json::from_str(stdout).map_err(|e| format!("invalid gh json: {e}"))?;
    Ok(parse_issue_item(&val))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pr_list_and_hoists_uniform_state() {
        let raw = r#"[
            {"number":10,"title":"Fix bug","state":"OPEN","author":{"login":"alice","name":"Alice"},"isDraft":false,"headRefName":"fix/bug"},
            {"number":11,"title":"WIP feat","state":"OPEN","author":{"login":"bob"},"isDraft":true,"headRefName":"feat/wip"}
        ]"#;
        let r = parse_pr_list(raw).unwrap();
        assert_eq!(r.count, 2);
        assert_eq!(r.state.as_deref(), Some("open"));
        assert_eq!(r.cols, vec!["number", "title", "author", "branch", "draft"]);
        assert_eq!(r.rows[0][0], json!(10));
        assert_eq!(r.rows[0][2], json!("alice"));
        assert_eq!(r.rows[0][4], json!(false));
        assert_eq!(r.rows[1][4], json!(true));
    }

    #[test]
    fn parses_pr_view_with_mixed_rollup_checks() {
        let raw = r#"{
            "number": 42,
            "title": "Add gh adapter",
            "state": "OPEN",
            "author": {"login": "julien"},
            "headRefName": "feat/gh",
            "baseRefName": "main",
            "mergeable": "MERGEABLE",
            "statusCheckRollup": [
                {"__typename":"CheckRun","name":"clippy","workflowName":"CI","status":"COMPLETED","conclusion":"SUCCESS"},
                {"__typename":"CheckRun","name":"test","workflowName":"CI","status":"COMPLETED","conclusion":"FAILURE"},
                {"__typename":"StatusContext","context":"codecov","state":"PENDING"}
            ]
        }"#;
        let r = parse_pr_view(raw).unwrap();
        assert_eq!(r.number, 42);
        assert_eq!(r.author.as_deref(), Some("julien"));
        assert_eq!(r.mergeable.as_deref(), Some("mergeable"));
        let checks = r.checks.unwrap();
        assert_eq!(checks.total, 3);
        assert_eq!(checks.passed, 1);
        assert_eq!(checks.failed, 1);
        assert_eq!(checks.pending, 1);
        assert_eq!(checks.failures.len(), 1);
        assert_eq!(checks.failures[0].name, "test");
        assert_eq!(checks.pending_checks.len(), 1);
        assert_eq!(checks.pending_checks[0].name, "codecov");
    }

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
    fn parses_run_list_and_hoists_common_workflow_and_branch() {
        let raw = r#"[
            {"databaseId":100,"displayTitle":"CI","workflowName":"CI","status":"completed","conclusion":"success","headBranch":"main","event":"push"},
            {"databaseId":101,"displayTitle":"Fix tests","workflowName":"CI","status":"in_progress","conclusion":"","headBranch":"main","event":"pull_request"}
        ]"#;
        let r = parse_run_list(raw).unwrap();
        assert_eq!(r.count, 2);
        assert_eq!(r.workflow.as_deref(), Some("CI"));
        assert_eq!(r.branch.as_deref(), Some("main"));
        assert_eq!(r.cols, vec!["id", "state", "event", "title"]);
        assert_eq!(
            r.rows[0],
            vec![json!(100), json!("success"), json!("push"), json!("")]
        );
        assert_eq!(
            r.rows[1],
            vec![
                json!(101),
                json!("in_progress"),
                json!("pull_request"),
                json!("Fix tests")
            ]
        );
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

    #[test]
    fn parses_issue_list_and_view_with_labels() {
        let raw = r#"[
            {"number":1,"title":"Bug","state":"OPEN","author":{"login":"u1"},"labels":[{"name":"bug","color":"red"},{"name":"p1"}]},
            {"number":2,"title":"Closed","state":"CLOSED","author":{"login":"u2"},"labels":[]}
        ]"#;
        let list = parse_issue_list(raw).unwrap();
        assert_eq!(list.count, 2);
        assert_eq!(list.state, None);
        assert_eq!(
            list.cols,
            vec!["number", "title", "author", "state", "labels"]
        );
        assert_eq!(list.rows[0][4], json!("bug,p1"));
        assert_eq!(list.rows[1][3], json!("closed"));

        let single = r#"{"number":9,"title":"Feature","state":"OPEN","author":{"login":"u3"},"labels":[{"name":"enhancement"}]}"#;
        let view = parse_issue_view(single).unwrap();
        assert_eq!(view.number, 9);
        assert_eq!(view.author.as_deref(), Some("u3"));
        assert_eq!(view.labels, vec!["enhancement"]);
    }
}
