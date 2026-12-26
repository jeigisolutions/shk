pub(crate) mod command;

use crate::extraction::diagnostics::unparsed_diagnostic;
use std::collections::HashMap;

use serde::Serialize;

use crate::contracts::captured::CapturedOutput;
use crate::contracts::schema::Status;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DockerBuildTotals {
    #[serde(skip_serializing_if = "is_zero")]
    pub steps: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub cached: usize,
    pub duration_s: f64,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DockerBuildReport {
    pub status: Status,
    pub totals: DockerBuildTotals,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed_step: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl DockerBuildReport {
    pub fn fail_single(msg: String) -> Self {
        Self {
            status: Status::Fail,
            totals: DockerBuildTotals {
                steps: 0,
                cached: 0,
                duration_s: 0.0,
            },
            image: None,
            failed_step: None,
            error: Some(msg),
        }
    }
}

pub fn extract(captured: &CapturedOutput) -> DockerBuildReport {
    parse_buildkit_plain(
        &captured.stdout,
        &captured.stderr,
        captured.exit_code,
        captured.duration_s,
    )
}

/// Parses BuildKit `--progress=plain` output (which Docker writes primarily to stderr).
pub fn parse_buildkit_plain(
    stdout: &str,
    stderr: &str,
    exit_code: i32,
    duration_s: f64,
) -> DockerBuildReport {
    let mut step_headers: HashMap<u32, String> = HashMap::new();
    let mut step_logs: HashMap<u32, Vec<&str>> = HashMap::new();
    let mut cached_steps = 0usize;
    let mut image: Option<String> = None;
    let mut failed_id: Option<u32> = None;
    let mut error_headline = None;

    for raw in stderr.lines().chain(stdout.lines()) {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }

        // Capture image sha: `#12 writing image sha256:abc... done`
        if let Some(pos) = line.find("writing image sha256:") {
            let after = &line[pos + "writing image ".len()..];
            if let Some(sha) = after.split_whitespace().next() {
                image = Some(sha.to_string());
            }
        } else if let Some(sha) = line.strip_prefix("Successfully built ") {
            image = Some(sha.trim().to_string());
        }

        // BuildKit plain format: `#<id> <content>`
        if let Some((id, rest)) = parse_buildkit_step_line(line) {
            if rest == "CACHED" {
                cached_steps += 1;
                continue;
            }
            if rest.starts_with("DONE ") {
                continue;
            }
            if let Some(err_msg) = rest.strip_prefix("ERROR: ") {
                failed_id = Some(id);
                error_headline = Some(err_msg.trim());
                continue;
            }
            // Step header: `#5 [2/8] RUN apt-get update`
            if rest.starts_with('[') && !step_headers.contains_key(&id) {
                step_headers.insert(id, rest.to_string());
                continue;
            }
            // Step log line: `#5 1.234 E: Unable to locate package foo`
            let log_text = strip_buildkit_timestamp(rest);
            if !log_text.is_empty() {
                step_logs.entry(id).or_default().push(log_text);
            }
        }
    }

    let status = if exit_code == 0 && failed_id.is_none() {
        Status::Pass
    } else {
        Status::Fail
    };

    let failed_step = failed_id.and_then(|id| step_headers.get(&id).cloned());

    let error = if status == Status::Fail {
        let mut parts = failed_id
            .and_then(|id| step_logs.remove(&id))
            .unwrap_or_default();
        parts.extend(error_headline);
        if parts.is_empty() {
            Some(unparsed_diagnostic(
                stderr,
                stdout,
                format!("docker build exited with code {exit_code}"),
            ))
        } else {
            Some(parts.join("\n"))
        }
    } else {
        None
    };

    DockerBuildReport {
        status,
        totals: DockerBuildTotals {
            steps: step_headers.len(),
            cached: cached_steps,
            duration_s,
        },
        image,
        failed_step,
        error,
    }
}

fn parse_buildkit_step_line(line: &str) -> Option<(u32, &str)> {
    let rest = line.strip_prefix('#')?;
    let (id_str, body) = rest.split_once(' ')?;
    let id = id_str.parse::<u32>().ok()?;
    Some((id, body.trim()))
}

/// Strips BuildKit's leading elapsed seconds token (e.g. `0.423 msg` -> `msg`).
fn strip_buildkit_timestamp(s: &str) -> &str {
    if let Some((first, rest)) = s.split_once(' ')
        && first.contains('.')
        && first.chars().all(|c| c.is_ascii_digit() || c == '.')
    {
        return rest.trim();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_passing_buildkit_output() {
        let stderr = "\
#4 [1/3] FROM docker.io/library/python:3.12-slim
#4 DONE 0.1s
#5 [2/3] COPY requirements.txt .
#5 CACHED
#6 [3/3] RUN pip install -r requirements.txt
#6 0.421 Collecting requests
#6 DONE 2.1s
#7 exporting to image
#7 writing image sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef done
#7 DONE 0.3s
";
        let r = parse_buildkit_plain("", stderr, 0, 2.5);
        assert_eq!(r.status, Status::Pass);
        assert_eq!(r.totals.steps, 3);
        assert_eq!(r.totals.cached, 1);
        assert_eq!(
            r.image.as_deref(),
            Some("sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert!(r.error.is_none());
    }

    #[test]
    fn parses_failing_buildkit_step_and_logs() {
        let stderr = "\
#4 [1/3] FROM docker.io/library/python:3.12-slim
#4 CACHED
#5 [2/3] RUN pip install nonexistent-pkg-xyz
#5 0.101 Collecting dependencies
#5 0.301 Checking package index
#5 0.401 Retrying connection
#5 1.102 ERROR: Could not find a version that satisfies the requirement nonexistent-pkg-xyz
#5 1.103 ERROR: No matching distribution found for nonexistent-pkg-xyz
#5 ERROR: process \"/bin/sh -c pip install nonexistent-pkg-xyz\" did not complete successfully: exit code: 1
";
        let r = parse_buildkit_plain("", stderr, 1, 1.3);
        assert_eq!(r.status, Status::Fail);
        assert_eq!(
            r.failed_step.as_deref(),
            Some("[2/3] RUN pip install nonexistent-pkg-xyz")
        );
        let error = r.error.as_deref().unwrap();
        for detail in [
            "Collecting dependencies",
            "Checking package index",
            "Retrying connection",
            "Could not find a version",
            "No matching distribution found",
            "did not complete successfully: exit code: 1",
        ] {
            assert!(error.contains(detail), "missing {detail} in {error}");
        }
    }
}
