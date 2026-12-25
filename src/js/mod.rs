pub mod biome;
pub mod eslint;
pub mod node_test;
pub mod tsc;
pub mod vitest;

use std::env;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::js::eslint::emit_eslint;
use crate::js::node_test::parse_node_tap;
use crate::js::vitest::parse_jest_vitest_json;
use crate::schema::{CheckReport, TestReport};
use crate::util::{has_help_or_version, spawn_or_emit_fail, unwrap_js_runner};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsMode {
    Tsc,
    Biome,
    Eslint,
    Vitest,
    Jest,
    NodeTest,
}

/// Detects JS/TS check & test tools (`tsc --noEmit`, `biome lint|check`, `eslint`, `vitest run`, `jest`, `node --test`)
/// directly or via `npx`, `pnpm exec`, `pnpm dlx`, `bunx`, `yarn`.
/// Returns `(mode, insert_idx)` where machine-readable flags can be injected into `args`.
pub fn detect_js_mode(program: &str, args: &[String]) -> Option<(JsMode, usize)> {
    let (tool, start_idx) = unwrap_js_runner(
        program,
        args,
        &["tsc", "biome", "eslint", "vitest", "jest", "node"],
    )?;
    if tool == "node" {
        let options = &args[start_idx..];
        let mut test_idx = 0;
        loop {
            match options.get(test_idx)?.as_str() {
                "--test" => break,
                "-r"
                | "--require"
                | "--import"
                | "--loader"
                | "--experimental-loader"
                | "-C"
                | "--conditions"
                | "--env-file" => test_idx += 2,
                "--" | "-e" | "--eval" | "-p" | "--print" => return None,
                flag if flag.starts_with('-') => test_idx += 1,
                _ => return None,
            }
        }
        if options.iter().any(|a| {
            matches!(a.as_str(), "-h" | "--help" | "-v" | "--version" | "--watch")
                || a.starts_with("--test-reporter")
        }) {
            return None;
        }
        return Some((JsMode::NodeTest, start_idx + test_idx + 1));
    }

    let tool_args = &args[start_idx..];
    if has_help_or_version(tool_args)
        || tool_args
            .iter()
            .any(|a| matches!(a.as_str(), "-v" | "-w" | "--watch" | "--watchAll"))
    {
        return None;
    }

    match tool {
        "tsc" => tsc::supported(tool_args).then_some((JsMode::Tsc, start_idx)),
        "biome" => biome::detect(tool_args).map(|offset| (JsMode::Biome, start_idx + offset)),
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
                    || a.starts_with("--outputFile")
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
        JsMode::Tsc => {}
        JsMode::Biome => full_args.extend(
            biome::reporter_flags(&args[insert_idx - 1..])
                .iter()
                .map(|s| s.to_string()),
        ),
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
        JsMode::Tsc | JsMode::Biome | JsMode::Eslint => {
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
        JsMode::Tsc => tsc::emit(&captured, pretty),
        JsMode::Biome => biome::emit(&captured, pretty),
        JsMode::Eslint => {
            emit_eslint(
                &captured.stdout,
                &captured.stderr,
                captured.exit_code,
                captured.duration_s,
                cwd.as_deref(),
                pretty,
            );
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
            report.emit(pretty);
        }
        JsMode::NodeTest => {
            let report = parse_node_tap(
                &captured.stdout,
                &captured.stderr,
                captured.exit_code,
                captured.duration_s,
            );
            report.emit(pretty);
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
    fn runner_insertion_points_preserve_options_and_test_arguments() {
        for (command, idx) in [
            ("npm exec -- vitest run src", 4),
            ("npx vitest@3 run src", 2),
            ("pnpm --filter app exec vitest run src", 5),
            ("yarn run jest src", 2),
            ("pnpm exec node --import tsx --test src", 5),
        ] {
            let mut words = command.split_whitespace();
            let program = words.next().unwrap();
            let args: Vec<String> = words.map(String::from).collect();
            let (_, actual) = detect_js_mode(program, &args).unwrap();
            assert_eq!(actual, idx, "{command}");
            assert_eq!(args[actual], "src");
        }
    }

    #[test]
    fn detects_js_ts_tools_and_wrappers() {
        assert!(detect_js_mode("tsc", &s(&["--noEmit"])).is_some());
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
        assert!(detect_js_mode("npx", &s(&["tsc", "--noEmit", "--watch"])).is_none());
        assert!(detect_js_mode("eslint", &s(&["--format", "stylish", "."])).is_none());
        assert!(detect_js_mode("node", &s(&["server.mjs"])).is_none());
    }
}
