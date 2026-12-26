use crate::commands::adapter::{Adapter, Capture, Invocation, stdout_candidate};
use crate::commands::arguments::{
    has_help_or_version, insert_flags_at, unwrap_js_runner, unwrap_python_runner,
};
use crate::contracts::captured::{Prerequisite, ReportSource};
use crate::contracts::schema::{CheckOutcome, Outcome, TestReport};
use crate::tools::python::{self, PythonCheckMode, pylint, pytest};

#[derive(Clone, Copy)]
pub(crate) struct Python {
    mode: PythonCheckMode,
    insert: usize,
}

impl Adapter for Python {
    type Detail<'a> = python::RuffTable;

    fn recognize(input: Invocation<'_>) -> Option<Self> {
        let (mode, insert) = detect_python_check(input.program, input.args)?;
        Some(Self { mode, insert })
    }

    fn arguments(self, args: &[String], _path: Option<&str>) -> Option<Vec<String>> {
        Some(insert_flags_at(
            args,
            self.insert,
            &[match self.mode {
                PythonCheckMode::RuffCheck => "--output-format=json",
                PythonCheckMode::Pyright => "--outputjson",
            }],
        ))
    }

    fn extract(self, capture: Capture<'_>) -> Outcome<Self::Detail<'_>> {
        match python::extract(capture.out, self.mode) {
            CheckOutcome::Check(r) => Outcome::Check(r),
            CheckOutcome::Findings(r) => Outcome::Report(r),
            CheckOutcome::Unrecognized => Outcome::Native,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Pytest {
    insert: usize,
}

impl Adapter for Pytest {
    type Detail<'a> = ();

    fn recognize(input: Invocation<'_>) -> Option<Self> {
        let insert = detect_pytest_insert_idx(input.program, input.args)?;
        Some(Self { insert })
    }

    fn arguments(self, args: &[String], _path: Option<&str>) -> Option<Vec<String>> {
        Some(build_pytest_args(args, self.insert))
    }

    fn extract(self, capture: Capture<'_>) -> Outcome<Self::Detail<'_>> {
        Outcome::Pytest(pytest::extract(capture.out))
    }

    fn spawn_error<'a>(self, _program: &str, msg: String) -> Outcome<Self::Detail<'a>> {
        Outcome::Pytest(TestReport::fail_single("pytest", msg, 0.0))
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Pylint {
    insert: usize,
    configs: &'static [String],
}

impl Adapter for Pylint {
    type Detail<'a> = serde_json::Value;

    fn recognize(input: Invocation<'_>) -> Option<Self> {
        let insert = detect_pylint(input.program, input.args)?;
        Some(Self {
            insert,
            configs: input.configs,
        })
    }

    fn report_source(self) -> ReportSource {
        ReportSource::Private("report.json")
    }

    fn prerequisite(self, _args: &[String]) -> Prerequisite {
        Prerequisite::Unconfigured {
            files: self.configs,
            guard: pylint::OUTPUT_GUARD,
        }
    }

    fn arguments(self, args: &[String], path: Option<&str>) -> Option<Vec<String>> {
        let path = path.filter(|path| !path.contains(','))?;
        Some(insert_flags_at(
            args,
            self.insert,
            &[&format!("--output-format=text,json2:{path}")],
        ))
    }

    fn extract(self, capture: Capture<'_>) -> Outcome<Self::Detail<'_>> {
        stdout_candidate(
            capture
                .report
                .and_then(|json| pylint::extract(capture.out, json)),
        )
    }

    fn spawn_error<'a>(self, _program: &str, msg: String) -> Outcome<Self::Detail<'a>> {
        Outcome::SpawnError(msg)
    }
}

/// Detects `ruff check ...`, `pyright ...`, `basedpyright ...` directly or via
/// `uv run [flags...] ...`, `python -m ...`, or `npx pyright ...`.
/// Returns `(mode, insert_idx)` where the JSON flag can be inserted into `args`.
fn detect_python_check(program: &str, args: &[String]) -> Option<(PythonCheckMode, usize)> {
    let (tool, start_idx) =
        unwrap_python_runner(program, args, &["ruff", "pyright", "basedpyright"])
            .or_else(|| unwrap_js_runner(program, args, &["pyright", "basedpyright"]))?;

    let tool_args = &args[start_idx..];
    if has_help_or_version(tool_args) {
        return None;
    }

    match tool {
        "ruff" => {
            if tool_args.first().map(String::as_str) != Some("check") {
                return None;
            }
            let sub_args = &tool_args[1..];
            if sub_args.iter().any(|a| {
                matches!(
                    a.as_str(),
                    "-w" | "--watch"
                        | "--diff"
                        | "--show-files"
                        | "--show-settings"
                        | "--statistics"
                        | "--output-format"
                ) || a.starts_with("--output-format=")
            }) {
                return None;
            }
            Some((PythonCheckMode::RuffCheck, start_idx + 1))
        }
        "pyright" | "basedpyright" => {
            if tool_args.iter().any(|a| {
                matches!(
                    a.as_str(),
                    "-w" | "--watch" | "--outputjson" | "--stats" | "--createstub"
                )
            }) {
                return None;
            }
            Some((PythonCheckMode::Pyright, start_idx))
        }
        _ => None,
    }
}

/// Detects whether `(program, args)` invokes pytest directly or via `python -m pytest`
/// or `uv run [flags...] pytest`. Returns the index in `args` right after the `pytest`
/// token (where pytest flags can be safely inserted), or `None` for pass-through.
fn detect_pytest_insert_idx(program: &str, args: &[String]) -> Option<usize> {
    let (_, insert_idx) = unwrap_python_runner(program, args, &["pytest"])?;

    let pytest_args = &args[insert_idx..];
    if has_help_or_version(pytest_args)
        || pytest_args
            .iter()
            .any(|a| matches!(a.as_str(), "--collect-only" | "--co" | "--fixtures"))
    {
        return None;
    }

    Some(insert_idx)
}

fn build_pytest_args(args: &[String], insert_idx: usize) -> Vec<String> {
    let pytest_args = &args[insert_idx..];
    let has_tb = pytest_args
        .iter()
        .any(|a| a == "--tb" || a.starts_with("--tb="));
    let has_r = pytest_args
        .iter()
        .any(|a| a == "-r" || (a.starts_with("-r") && a.len() > 2 && !a.starts_with("--")));
    let has_color = pytest_args.iter().any(|a| a.starts_with("--color"));
    let has_no_header = pytest_args.iter().any(|a| a == "--no-header");

    let mut out = Vec::with_capacity(args.len() + 5);
    out.extend_from_slice(&args[..insert_idx]);
    if !has_tb {
        out.push("--tb=short".to_string());
    }
    // With --tb=no pytest omits phase headings. Its progress counter still
    // records each test once, including when both the call and teardown fail.
    if pytest_args.iter().any(|a| a == "--tb=no")
        || pytest_args.windows(2).any(|args| args == ["--tb", "no"])
    {
        out.push("-o".to_string());
        out.push("console_output_style=count".to_string());
    }
    if !has_r {
        out.push("-r".to_string());
        out.push("fE".to_string());
    }
    if !has_no_header {
        out.push("--no-header".to_string());
    }
    if !has_color {
        out.push("--color=no".to_string());
    }
    out.extend_from_slice(pytest_args);
    out
}

fn detect_pylint(program: &str, args: &[String]) -> Option<usize> {
    let (_, start) = unwrap_python_runner(program, args, &["pylint"])?;
    let tool = &args[start..];
    if tool.is_empty()
        || has_help_or_version(tool)
        || tool.iter().any(|arg| {
            let key = arg.split('=').next().unwrap_or_default();
            key.starts_with("-f")
                || key.starts_with("-o")
                || key.starts_with("-r")
                || key.starts_with("--output")
                || key.starts_with("--list-")
                || key.starts_with("--generate-")
                || matches!(
                    key,
                    "--" | "--rcfile"
                        | "--msg-template"
                        | "--reports"
                        | "--exit-zero"
                        | "--from-stdin"
                        | "--help-msg"
                        | "--help"
                        | "--version"
                        | "--verbose"
                        | "-v"
                        | "--watch"
                        | "--json"
                        | "--format"
                        | "--full-documentation"
                        | "--long-help"
                        | "--init-hook"
                        | "--load-plugins"
                )
        })
    {
        return None;
    }
    Some(start)
}

#[cfg(test)]
mod python_tests {
    use super::*;
    use crate::commands::arguments::str_vec as s;

    #[test]
    fn detects_ruff_and_pyright_variants() {
        assert_eq!(
            detect_python_check("ruff", &s(&["check", "src/"])),
            Some((PythonCheckMode::RuffCheck, 1))
        );
        assert_eq!(
            detect_python_check("uv", &s(&["run", "--no-project", "ruff", "check", "."])),
            Some((PythonCheckMode::RuffCheck, 4))
        );
        assert_eq!(
            detect_python_check("pyright", &s(&["src/"])),
            Some((PythonCheckMode::Pyright, 0))
        );
        assert_eq!(
            detect_python_check("basedpyright", &s(&["src/"])),
            Some((PythonCheckMode::Pyright, 0))
        );
        assert_eq!(
            detect_python_check("npx", &s(&["--no-install", "pyright", "src/"])),
            Some((PythonCheckMode::Pyright, 2))
        );
        assert_eq!(
            detect_python_check("uv", &s(&["run", "pyright"])),
            Some((PythonCheckMode::Pyright, 2))
        );
    }

    #[test]
    fn skips_ruff_format_watch_and_existing_json_flag() {
        assert!(detect_python_check("ruff", &s(&["format", "."])).is_none());
        assert!(detect_python_check("ruff", &s(&["check", "--diff"])).is_none());
        assert!(detect_python_check("ruff", &s(&["check", "--output-format=json"])).is_none());
        assert!(detect_python_check("pyright", &s(&["--watch"])).is_none());
        assert!(detect_python_check("pyright", &s(&["--outputjson"])).is_none());
    }
}

#[cfg(test)]
mod pytest_tests {
    use super::*;
    use crate::commands::arguments::str_vec;

    #[test]
    fn inserts_pytest_options_after_the_module_and_before_test_paths() {
        for command in [
            "uv run --no-group dev pytest tests",
            "uv run --with-editable . python -X dev -m pytest tests",
            "poetry run python3 -B -m pytest tests",
            "pipenv run pytest tests",
            "uvx --from pytest pytest tests",
        ] {
            let mut words = command.split_whitespace();
            let program = words.next().unwrap();
            let args: Vec<String> = words.map(String::from).collect();
            let idx = detect_pytest_insert_idx(program, &args).unwrap();
            let actual = build_pytest_args(&args, idx);
            assert_eq!(&actual[..idx], &args[..args.len() - 1], "{command}");
            assert_eq!(actual[idx], "--tb=short");
            assert_eq!(actual.last().unwrap(), "tests");
        }
    }

    #[test]
    fn detects_pytest_python_and_uv_invocations() {
        assert_eq!(
            detect_pytest_insert_idx("pytest", &str_vec(&["tests/"])),
            Some(0)
        );
        assert_eq!(
            detect_pytest_insert_idx("/repo/.venv/bin/pytest", &str_vec(&["-q"])),
            Some(0)
        );
        assert_eq!(
            detect_pytest_insert_idx("python3", &str_vec(&["-m", "pytest", "tests/"])),
            Some(2)
        );
        assert_eq!(
            detect_pytest_insert_idx(
                "uv",
                &str_vec(&[
                    "run",
                    "--no-project",
                    "--python",
                    "3.12",
                    "pytest",
                    "tests/"
                ])
            ),
            Some(5)
        );
        assert_eq!(
            detect_pytest_insert_idx("uv", &str_vec(&["run", "python", "-m", "pytest"])),
            Some(4)
        );
    }

    #[test]
    fn skips_non_pytest_and_help() {
        assert!(detect_pytest_insert_idx("pytest", &str_vec(&["--help"])).is_none());
        assert!(detect_pytest_insert_idx("pytest", &str_vec(&["--collect-only"])).is_none());
        assert!(detect_pytest_insert_idx("uv", &str_vec(&["run", "ruff", "check"])).is_none());
        assert!(detect_pytest_insert_idx("python3", &str_vec(&["script.py"])).is_none());
    }
}
