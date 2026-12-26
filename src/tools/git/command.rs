use crate::commands::adapter::{Adapter, Capture, Invocation};
use crate::commands::arguments::{has_help_flag, skip_leading_flags};
use crate::contracts::schema::Outcome;
use crate::tools::git::log::LOG_FORMAT_ARG;
use crate::tools::git::{self, GitMode};

#[derive(Clone, Copy)]
pub(crate) struct Git {
    mode: GitMode,
    index: usize,
}

impl Adapter for Git {
    type Detail<'a> = git::Report;

    fn recognize(input: Invocation<'_>) -> Option<Self> {
        let (mode, index) = detect_git_mode(input.args)?;
        Some(Self { mode, index })
    }

    fn arguments(self, args: &[String], _path: Option<&str>) -> Option<Vec<String>> {
        Some(build_git_args(args, self.mode, self.index))
    }

    fn extract(self, capture: Capture<'_>) -> Outcome<Self::Detail<'_>> {
        git::extract(capture.out, self.mode).map_or_else(Outcome::CommandError, Outcome::Report)
    }

    fn spawn_error<'a>(self, _program: &str, msg: String) -> Outcome<Self::Detail<'a>> {
        Outcome::CommandError(msg)
    }
}

/// Detects whether a `git` invocation should be reduced by `shk`.
/// Handles global git flags like `-C <dir>`, `-c key=val`, `--no-pager`.
fn detect_git_mode(args: &[String]) -> Option<(GitMode, usize)> {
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

#[cfg(test)]
mod git_tests {
    use super::*;
    use crate::commands::arguments::str_vec as s;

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
