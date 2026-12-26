use crate::commands::adapter::{Adapter, Capture, Invocation};
use crate::commands::arguments::{has_help_or_version, insert_flags_at, unwrap_js_runner};
use crate::contracts::captured::ReportSource;
use crate::contracts::schema::{CheckReport, Outcome, TestReport};
use crate::tools::js::{self, JsMode, Report, biome, tsc};
use serde::Serialize;

#[derive(Serialize)]
#[serde(untagged)]
pub(crate) enum Detail<'a> {
    Types(js::TscReport<'a>),
    Eslint(js::EslintReport),
    Biome(serde_json::Value),
}

#[derive(Clone, Copy)]
pub(crate) struct Js {
    mode: JsMode,
    insert: usize,
}

impl Adapter for Js {
    type Detail<'a> = Detail<'a>;

    fn recognize(input: Invocation<'_>) -> Option<Self> {
        let (mode, insert) = detect_js_mode(input.program, input.args)?;
        Some(Self { mode, insert })
    }

    fn report_source(self) -> ReportSource {
        if self.mode == JsMode::Vitest {
            ReportSource::Private("report.json")
        } else {
            ReportSource::Streams
        }
    }

    fn arguments(self, args: &[String], path: Option<&str>) -> Option<Vec<String>> {
        let i = self.insert;
        Some(match self.mode {
            JsMode::Tsc => args.to_vec(),
            JsMode::Biome => insert_flags_at(args, i, biome::reporter_flags(&args[i - 1..])),
            JsMode::Eslint => insert_flags_at(args, i, &["--format", "json"]),
            JsMode::Vitest => insert_flags_at(
                args,
                i,
                &["--reporter=json", &format!("--outputFile={}", path?)],
            ),
            JsMode::Jest => insert_flags_at(args, i, &["--json"]),
            JsMode::NodeTest => insert_flags_at(args, i, &["--test-reporter=tap"]),
        })
    }

    fn extract(self, capture: Capture<'_>) -> Outcome<Self::Detail<'_>> {
        match js::extract(capture.out, self.mode, capture.report) {
            Report::Types(r) => Outcome::Candidate {
                report: Detail::Types(r),
                includes_stderr: false,
            },
            Report::Biome(r) => Outcome::Report(Detail::Biome(r)),
            Report::Eslint(r) => Outcome::Report(Detail::Eslint(r)),
            Report::CleanLint => Outcome::CleanLint,
            Report::Check(r) => Outcome::Check(r),
            Report::Tests(r) => Outcome::Tests(r),
            Report::Unrecognized => Outcome::Native,
        }
    }

    fn spawn_error<'a>(self, program: &str, msg: String) -> Outcome<Self::Detail<'a>> {
        match self.mode {
            JsMode::Jest | JsMode::Vitest | JsMode::NodeTest => {
                Outcome::Tests(TestReport::fail_single(program, msg, 0.0))
            }
            JsMode::Tsc | JsMode::Biome | JsMode::Eslint => {
                Outcome::Check(CheckReport::fail_single(msg, 0.0))
            }
        }
    }
}

/// Detects JS/TS check & test tools (`tsc --noEmit`, `biome lint|check`, `eslint`, `vitest run`, `jest`, `node --test`)
/// directly or via `npx`, `pnpm exec`, `pnpm dlx`, `bunx`, `yarn`.
/// Returns `(mode, insert_idx)` where machine-readable flags can be injected into `args`.
fn detect_js_mode(program: &str, args: &[String]) -> Option<(JsMode, usize)> {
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

#[cfg(test)]
mod js_tests {
    use super::*;
    use crate::commands::arguments::str_vec as s;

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
