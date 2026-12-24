pub mod log;
pub mod merge;
pub mod status;

use serde::Serialize;

use crate::git::log::{LOG_FORMAT_ARG, parse_log_output};
use crate::git::merge::parse_merge_output;
use crate::git::status::parse_porcelain_v2;
use crate::util::{
    emit_json, fallback_error_msg, has_help_flag, skip_leading_flags, spawn_or_emit_fail,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitMode {
    Status,
    Log,
    Merge,
}

#[derive(Serialize)]
struct GitErrorReport {
    status: &'static str,
    msg: String,
}

/// Detects whether a `git` invocation should be reduced by `shk`.
/// Handles global git flags like `-C <dir>`, `-c key=val`, `--no-pager`.
pub fn detect_git_mode(args: &[String]) -> Option<(GitMode, usize)> {
    if has_help_flag(args) {
        return None;
    }

    let i = skip_leading_flags(
        args,
        &["-C", "-c", "--git-dir", "--work-tree", "--namespace"],
    );

    let sub = args.get(i)?.as_str();
    let rest = &args[i + 1..];
    let double_dash = rest.iter().position(|a| a == "--").unwrap_or(rest.len());
    let flags = &rest[..double_dash];

    let mode = match sub {
        "status" => {
            if flags
                .iter()
                .any(|f| f == "--porcelain" || f.starts_with("--porcelain=") || f == "-z")
            {
                return None;
            }
            GitMode::Status
        }
        "log" => {
            if flags.iter().any(|f| {
                matches!(
                    f.as_str(),
                    "--oneline"
                        | "--stat"
                        | "--numstat"
                        | "--shortstat"
                        | "--name-only"
                        | "--name-status"
                        | "-p"
                        | "--patch"
                        | "--graph"
                ) || f.starts_with("--format")
                    || f.starts_with("--pretty")
            }) {
                return None;
            }
            GitMode::Log
        }
        "merge" => {
            if flags
                .iter()
                .any(|f| matches!(f.as_str(), "--abort" | "--continue" | "--quit"))
            {
                return None;
            }
            GitMode::Merge
        }
        _ => return None,
    };

    Some((mode, i))
}

fn build_git_args(args: &[String], mode: GitMode, sub_idx: usize) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len() + 3);
    out.push("--no-pager".to_string());

    for (idx, arg) in args.iter().enumerate() {
        if idx == sub_idx {
            out.push(arg.clone());
            match mode {
                GitMode::Status => {
                    out.push("--porcelain=v2".to_string());
                    out.push("--branch".to_string());
                }
                GitMode::Log => {
                    out.push(LOG_FORMAT_ARG.to_string());
                }
                GitMode::Merge => {}
            }
            continue;
        }

        if mode == GitMode::Status
            && idx > sub_idx
            && matches!(
                arg.as_str(),
                "-s" | "--short" | "-b" | "--branch" | "--long"
            )
        {
            continue;
        }

        out.push(arg.clone());
    }

    out
}

pub fn run_git(
    git_bin: &str,
    env_vars: &[(String, String)],
    args: &[String],
    mode: GitMode,
    sub_idx: usize,
    pretty: bool,
) -> i32 {
    let git_args = build_git_args(args, mode, sub_idx);

    let Ok(captured) =
        spawn_or_emit_fail(git_bin, env_vars, &git_args, pretty, |msg| GitErrorReport {
            status: "fail",
            msg,
        })
    else {
        return 127;
    };

    let exit_code = captured.exit_code;
    let stdout = captured.stdout;
    let stderr = captured.stderr;

    if mode == GitMode::Merge {
        let report = parse_merge_output(&stdout, &stderr, exit_code);
        emit_json(&report, pretty);
        return exit_code;
    }

    if exit_code != 0 {
        let msg = fallback_error_msg(
            &stderr,
            &stdout,
            format!("git exited with code {exit_code}"),
        );
        emit_json(
            &GitErrorReport {
                status: "fail",
                msg,
            },
            pretty,
        );
        return exit_code;
    }

    match mode {
        GitMode::Status => {
            let report = parse_porcelain_v2(&stdout);
            emit_json(&report, pretty);
        }
        GitMode::Log => {
            let report = parse_log_output(&stdout);
            emit_json(&report, pretty);
        }
        GitMode::Merge => unreachable!(),
    }

    exit_code
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn detects_supported_git_subcommands_with_global_flags() {
        assert_eq!(
            detect_git_mode(&s(&["-C", "/tmp/repo", "status", "-sb"])),
            Some((GitMode::Status, 2))
        );
        assert_eq!(
            detect_git_mode(&s(&["log", "-n", "10"])),
            Some((GitMode::Log, 0))
        );
        assert_eq!(
            detect_git_mode(&s(&["merge", "--ff-only", "feat"])),
            Some((GitMode::Merge, 0))
        );
    }

    #[test]
    fn skips_diff_show_and_already_compact_flags() {
        assert!(detect_git_mode(&s(&["diff", "main"])).is_none());
        assert!(detect_git_mode(&s(&["show", "HEAD"])).is_none());
        assert!(detect_git_mode(&s(&["log", "--oneline", "-5"])).is_none());
        assert!(detect_git_mode(&s(&["status", "--porcelain"])).is_none());
        assert!(detect_git_mode(&s(&["commit", "-m", "hi"])).is_none());
    }
}
