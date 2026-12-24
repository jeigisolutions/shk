pub mod eslint;
pub mod node_test;
pub mod tsc;
pub mod vitest;

use std::env;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::js::eslint::parse_eslint_json;
use crate::js::node_test::parse_node_tap;
use crate::js::tsc::parse_tsc_output;
use crate::js::vitest::parse_jest_vitest_json;
use crate::schema::{CheckReport, TestReport};
use crate::util::{
    emit_json, has_help_or_version, program_basename, spawn_or_emit_fail, unwrap_js_runner,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsMode {
    Tsc,
    Eslint,
    Vitest,
    Jest,
    NodeTest,
}

/// Detects JS/TS check & test tools (`tsc`, `eslint`, `vitest run`, `jest`, `node --test`)
/// directly or via `npx`, `pnpm exec`, `pnpm dlx`, `bunx`, `yarn`.
/// Returns `(mode, insert_idx)` where machine-readable flags can be injected into `args`.
pub fn detect_js_mode(program: &str, args: &[String]) -> Option<(JsMode, usize)> {
    let base = program_basename(program);

    // Special case: `node --test ...`
    if base == "node" {
        let test_idx = args.iter().position(|a| a == "--test")?;
        if args.iter().any(|a| {
            matches!(a.as_str(), "-h" | "--help" | "-v" | "--version" | "--watch")
                || a.starts_with("--test-reporter")
        }) {
            return None;
        }
        return Some((JsMode::NodeTest, test_idx + 1));
    }

    let (tool, start_idx) = unwrap_js_runner(program, args, &["tsc", "eslint", "vitest", "jest"])?;

    let tool_args = &args[start_idx..];
    if has_help_or_version(tool_args)
        || tool_args
            .iter()
            .any(|a| matches!(a.as_str(), "-v" | "-w" | "--watch" | "--watchAll"))
    {
        return None;
    }

    match tool {
        "tsc" => {
            if tool_args.iter().any(|a| {
                matches!(
                    a.as_str(),
                    "--showConfig" | "--listFiles" | "--listFilesOnly" | "--init"
                )
            }) {
                return None;
            }
            Some((JsMode::Tsc, start_idx))
        }
        "eslint" => {
            if tool_args.iter().any(|a| {
                matches!(a.as_str(), "-f" | "--format" | "--print-config")
                    || a.starts_with("--format=")
            }) {
                return None;
            }
            Some((JsMode::Eslint, start_idx))
        }
        "vitest" => {
            // Only intercept non-interactive runs (`vitest run ...` or `vitest --run ...`)
            let has_run = tool_args.first().is_some_and(|a| a == "run")
                || tool_args.iter().any(|a| a == "--run");
            if !has_run {
                return None;
            }
            if tool_args.iter().any(|a| {
                a == "--reporter"
                    || a.starts_with("--reporter=")
                    || a == "--outputFile"
                    || a.starts_with("--outputFile=")
                    || a == "--ui"
            }) {
                return None;
            }
            let insert = if tool_args.first().is_some_and(|a| a == "run") {
                start_idx + 1
            } else {
                start_idx
            };
            Some((JsMode::Vitest, insert))
        }
        "jest" => {
            if tool_args.iter().any(|a| {
                matches!(a.as_str(), "--json" | "--listTests" | "--showConfig")
                    || a.starts_with("--reporters")
            }) {
                return None;
            }
            Some((JsMode::Jest, start_idx))
        }
        _ => None,
    }
}

struct TempReportFile(PathBuf);

impl Drop for TempReportFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn new_vitest_report_path() -> TempReportFile {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    TempReportFile(env::temp_dir().join(format!("shk-vitest-{pid}-{nanos}.json")))
}

pub fn run_js(
    program: &str,
    env_vars: &[(String, String)],
    args: &[String],
    mode: JsMode,
    insert_idx: usize,
    pretty: bool,
) -> i32 {
    let mut full_args = Vec::with_capacity(args.len() + 4);
    full_args.extend_from_slice(&args[..insert_idx]);

    let mut vitest_report_file: Option<TempReportFile> = None;

    match mode {
        JsMode::Tsc => {
            let has_pretty = args[insert_idx..]
                .iter()
                .any(|a| a == "--pretty" || a.starts_with("--pretty="));
            if !has_pretty {
                full_args.push("--pretty".to_string());
                full_args.push("false".to_string());
            }
        }
        JsMode::Eslint => {
            full_args.push("--format".to_string());
            full_args.push("json".to_string());
        }
        JsMode::Vitest => {
            let tmp = new_vitest_report_path();
            full_args.push("--reporter=json".to_string());
            full_args.push(format!("--outputFile={}", tmp.0.display()));
            vitest_report_file = Some(tmp);
        }
        JsMode::Jest => {
            full_args.push("--json".to_string());
        }
        JsMode::NodeTest => {
            full_args.push("--test-reporter=tap".to_string());
        }
    }

    full_args.extend_from_slice(&args[insert_idx..]);

    let Ok(captured) = (match mode {
        JsMode::Tsc | JsMode::Eslint => {
            spawn_or_emit_fail(program, env_vars, &full_args, pretty, |msg| {
                CheckReport::fail_single(msg, 0.0)
            })
        }
        JsMode::Vitest | JsMode::Jest | JsMode::NodeTest => {
            spawn_or_emit_fail(program, env_vars, &full_args, pretty, |msg| {
                TestReport::fail_single(program, msg, 0.0)
            })
        }
    }) else {
        return 127;
    };

    let cwd = env::current_dir().ok();
    match mode {
        JsMode::Tsc => {
            let report = parse_tsc_output(
                &captured.stdout,
                &captured.stderr,
                captured.exit_code,
                captured.duration_s,
                cwd.as_deref(),
            );
            emit_json(&report, pretty);
        }
        JsMode::Eslint => {
            let report = parse_eslint_json(
                &captured.stdout,
                &captured.stderr,
                captured.exit_code,
                captured.duration_s,
                cwd.as_deref(),
            );
            emit_json(&report, pretty);
        }
        JsMode::Vitest | JsMode::Jest => {
            let report = parse_jest_vitest_json(
                &captured.stdout,
                &captured.stderr,
                captured.exit_code,
                captured.duration_s,
                cwd.as_deref(),
                vitest_report_file.as_ref().map(|f| f.0.as_path()),
            );
            emit_json(&report, pretty);
        }
        JsMode::NodeTest => {
            let report = parse_node_tap(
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

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn detects_js_ts_tools_and_wrappers() {
        assert_eq!(
            detect_js_mode("tsc", &s(&["--noEmit"])),
            Some((JsMode::Tsc, 0))
        );
        assert_eq!(
            detect_js_mode("npx", &s(&["--no-install", "eslint", "src/"])),
            Some((JsMode::Eslint, 2))
        );
        assert_eq!(
            detect_js_mode("pnpm", &s(&["exec", "vitest", "run", "tests/"])),
            Some((JsMode::Vitest, 3))
        );
        assert_eq!(
            detect_js_mode("npx", &s(&["jest", "src/cart.test.ts"])),
            Some((JsMode::Jest, 1))
        );
        assert_eq!(
            detect_js_mode("node", &s(&["--test", "tests/a.test.mjs"])),
            Some((JsMode::NodeTest, 1))
        );
    }

    #[test]
    fn skips_watch_mode_and_interactive_vitest() {
        assert!(detect_js_mode("vitest", &s(&[])).is_none());
        assert!(detect_js_mode("vitest", &s(&["tests/"])).is_none());
        assert!(detect_js_mode("jest", &s(&["--watch"])).is_none());
        assert!(detect_js_mode("tsc", &s(&["--watch"])).is_none());
        assert!(detect_js_mode("eslint", &s(&["--format", "stylish", "."])).is_none());
        assert!(detect_js_mode("node", &s(&["server.mjs"])).is_none());
    }
}
