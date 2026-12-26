//! Own child execution, private reports and fallback for every resolved command.
use crate::contracts::captured::{ExecutionPlan, ExecutionResult, Prerequisite, ReportSource};
use crate::runtime::process::{passthrough, spawn_captured};
use crate::runtime::report::{ReportFile, Snapshot};
use std::fs;
use std::path::PathBuf;

fn configured_output(files: &[String], marker: &str, vars: &[(String, String)]) -> bool {
    let Ok(cwd) = std::env::current_dir() else {
        return true;
    };
    let home = vars
        .iter()
        .rev()
        .find(|(k, _)| k == "HOME")
        .map(|(_, v)| PathBuf::from(v))
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from));
    cwd.ancestors().chain(home.as_deref()).any(|dir| {
        files.iter().any(|name| {
            let path = dir.join(name);
            path.is_file() && fs::read_to_string(path).map_or(true, |text| text.contains(marker))
        })
    })
}

/// Inspect the effective child configuration before creating reports or injecting flags.
fn capture_allowed(prerequisite: &Prerequisite, vars: &[(String, String)]) -> bool {
    match prerequisite {
        Prerequisite::Always => true,
        Prerequisite::File { path, accepts } => {
            path.is_file() && fs::read_to_string(path).is_ok_and(|text| accepts(&text))
        }
        Prerequisite::Unconfigured { files, guard } => {
            let overridden = guard.env.is_some_and(|key| {
                vars.iter().any(|(k, _)| k == key) || std::env::var_os(key).is_some()
            });
            !overridden && !configured_output(files, guard.marker, vars)
        }
    }
}

/// A capture uses at most one extra source. Keep it alive until the handler finishes.
enum Capture {
    Streams,
    Private(ReportFile),
    Directory(Snapshot),
}

impl Capture {
    fn prepare(source: ReportSource) -> Option<Self> {
        Some(match source {
            ReportSource::Streams => Self::Streams,
            ReportSource::Private(name) => Self::Private(ReportFile::new(name)?),
            ReportSource::Directory(dir) => Self::Directory(Snapshot::take(dir)?),
        })
    }
}

pub fn run(
    plan: ExecutionPlan<'_, impl FnOnce(Option<&str>) -> Option<Vec<String>>>,
) -> ExecutionResult {
    let native = || {
        ExecutionResult::Native(passthrough(
            plan.program,
            plan.original_env,
            plan.original_args,
        ))
    };
    if !capture_allowed(&plan.prerequisite, plan.original_env) {
        return native();
    }
    let Some(capture) = Capture::prepare(plan.report) else {
        return native();
    };
    let (report, snapshot) = match &capture {
        Capture::Streams => (None, None),
        Capture::Private(file) => (Some(file), None),
        Capture::Directory(snapshot) => (None, Some(snapshot)),
    };
    let path = report.and_then(ReportFile::path);
    let Some(child_args) = (plan.build_args)(path) else {
        return native();
    };
    let out = match spawn_captured(plan.program, &plan.child_env, &child_args) {
        Ok(out) => out,
        Err(message) => return ExecutionResult::SpawnError(message),
    };
    // Only retry a known rejection of an injected flag before any work began.
    // Unknown output, parse failures and ordinary nonzero exits never rerun the tool.
    if plan.retry_if.is_some_and(|rejects| rejects(&out)) {
        return native();
    }
    let data = report.and_then(ReportFile::read);
    let reports = snapshot.and_then(Snapshot::reports).unwrap_or_default();
    ExecutionResult::Captured {
        output: out,
        args: child_args,
        report: data,
        reports,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::borrow::Cow;

    #[test]
    fn file_prerequisites_use_the_supplied_predicate_and_require_readable_text() {
        let file = ReportFile::new("settings").unwrap();
        let path = PathBuf::from(file.path().unwrap());
        let requirement = Prerequisite::File {
            path: path.clone(),
            accepts: |value| value == "enabled",
        };
        assert!(!capture_allowed(&requirement, &[]));
        for (contents, expected) in [
            (b"enabled".as_slice(), true),
            (b"other", false),
            (b"\xff", false),
        ] {
            fs::write(&path, contents).unwrap();
            assert_eq!(capture_allowed(&requirement, &[]), expected);
        }
    }

    #[cfg(unix)]
    #[test]
    fn refused_capture_skips_argument_preparation_and_preserves_native_environment() {
        let args = [
            "-c".into(),
            r#"test "$MODE" = native || exit 99; exit 23"#.into(),
        ];
        let vars = [("MODE".into(), "native".into())];
        let plan = ExecutionPlan {
            program: "/bin/sh",
            original_args: &args,
            original_env: &vars,
            child_env: Cow::Owned(vec![("MODE".into(), "injected".into())]),
            prerequisite: Prerequisite::Unconfigured {
                files: &[],
                guard: crate::contracts::captured::OutputGuard {
                    env: Some("MODE"),
                    marker: "format",
                },
            },
            report: ReportSource::Private("result.txt"),
            build_args: |_: Option<&str>| -> Option<Vec<String>> {
                panic!("preparation must be skipped")
            },
            retry_if: None,
        };
        assert!(matches!(run(plan), ExecutionResult::Native(23)));
    }

    #[cfg(unix)]
    #[test]
    fn standalone_plan_receives_private_path_and_returns_captured_data() {
        let plan = ExecutionPlan {
            program: "/bin/sh",
            original_args: &[],
            original_env: &[],
            child_env: Cow::Owned(vec![("MODE".into(), "injected".into())]),
            prerequisite: Prerequisite::Always,
            report: ReportSource::Private("details.txt"),
            build_args: |path: Option<&str>| {
                Some(vec![
                    "-c".into(),
                    r#"printf '%s' "$MODE" > "$1"; echo note >&2; exit 7"#.into(),
                    "probe".into(),
                    path?.into(),
                ])
            },
            retry_if: None,
        };
        let ExecutionResult::Captured {
            output,
            args,
            report,
            reports,
        } = run(plan)
        else {
            panic!("expected captured output")
        };
        assert_eq!(output.exit_code, 7);
        assert_eq!(output.stderr, "note\n");
        assert_eq!(report.as_deref(), Some("injected"));
        assert!(reports.is_empty());
        assert!(!std::path::Path::new(&args[3]).exists());
    }
}
