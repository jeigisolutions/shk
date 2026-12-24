pub mod pyright;
pub mod pytest;
pub mod ruff;

use std::env;

use crate::python::pyright::parse_pyright_json;
use crate::python::ruff::parse_ruff_json;
use crate::schema::CheckReport;
use crate::util::{
    emit_json, has_help_or_version, insert_flags_at, spawn_or_emit_fail, unwrap_js_runner,
    unwrap_python_runner,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PythonCheckMode {
    RuffCheck,
    Pyright,
}

/// Detects `ruff check ...`, `pyright ...`, `basedpyright ...` directly or via
/// `uv run [flags...] ...`, `python -m ...`, or `npx pyright ...`.
/// Returns `(mode, insert_idx)` where the JSON flag can be inserted into `args`.
pub fn detect_python_check(program: &str, args: &[String]) -> Option<(PythonCheckMode, usize)> {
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

pub fn run_python_check(
    program: &str,
    env_vars: &[(String, String)],
    args: &[String],
    mode: PythonCheckMode,
    insert_idx: usize,
    pretty: bool,
) -> i32 {
    let flag = match mode {
        PythonCheckMode::RuffCheck => "--output-format=json",
        PythonCheckMode::Pyright => "--outputjson",
    };
    let full_args = insert_flags_at(args, insert_idx, &[flag]);

    let Ok(captured) = spawn_or_emit_fail(program, env_vars, &full_args, pretty, |msg| {
        CheckReport::fail_single(msg, 0.0)
    }) else {
        return 127;
    };

    let cwd = env::current_dir().ok();
    let report = match mode {
        PythonCheckMode::RuffCheck => parse_ruff_json(
            &captured.stdout,
            &captured.stderr,
            captured.exit_code,
            captured.duration_s,
            cwd.as_deref(),
        ),
        PythonCheckMode::Pyright => parse_pyright_json(
            &captured.stdout,
            &captured.stderr,
            captured.exit_code,
            captured.duration_s,
            cwd.as_deref(),
        ),
    };

    emit_json(&report, pretty);
    captured.exit_code
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|x| x.to_string()).collect()
    }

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
