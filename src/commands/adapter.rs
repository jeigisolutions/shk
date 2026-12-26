//! A matched command owns the invocation policy and the concrete report type.
//! Recognition is also used by the hook, before any execution or report allocation.
use crate::contracts::captured::{
    CapturedOutput, ExecutionPlan, ExecutionResult, Prerequisite, ReportSource,
};
use crate::contracts::schema::{CheckReport, Outcome};
use serde::Serialize;
use std::borrow::Cow;

#[derive(Clone, Copy)]
pub struct Invocation<'a> {
    pub id: &'static str,
    pub program: &'a str,
    pub args: &'a [String],
    pub vars: &'a [(String, String)],
    pub configs: &'static [String],
}

pub struct Capture<'a> {
    pub out: &'a CapturedOutput,
    pub args: &'a [String],
    pub report: Option<&'a str>,
    pub reports: &'a [String],
}

pub trait Adapter: Copy + 'static {
    /// Reports may borrow the captured streams until the renderer finishes.
    type Detail<'a>: Serialize;

    fn recognize(input: Invocation<'_>) -> Option<Self>;
    fn extract(self, capture: Capture<'_>) -> Outcome<Self::Detail<'_>>;

    fn spawn_error<'a>(self, _program: &str, msg: String) -> Outcome<Self::Detail<'a>> {
        Outcome::Check(CheckReport::fail_single(msg, 0.0))
    }

    fn report_source(self) -> ReportSource {
        ReportSource::Streams
    }

    fn prerequisite(self, _args: &[String]) -> Prerequisite {
        Prerequisite::Always
    }

    fn retry_if(self) -> Option<fn(&CapturedOutput) -> bool> {
        None
    }

    fn environment(self, vars: &[(String, String)]) -> Cow<'_, [(String, String)]> {
        Cow::Borrowed(vars)
    }

    fn arguments(self, args: &[String], _path: Option<&str>) -> Option<Vec<String>> {
        Some(args.to_vec())
    }
}

impl Invocation<'_> {
    pub fn plan<A: Adapter>(
        &self,
        adapter: A,
    ) -> ExecutionPlan<'_, impl FnOnce(Option<&str>) -> Option<Vec<String>> + '_> {
        ExecutionPlan {
            program: self.program,
            original_args: self.args,
            original_env: self.vars,
            child_env: adapter.environment(self.vars),
            prerequisite: adapter.prerequisite(self.args),
            report: adapter.report_source(),
            retry_if: adapter.retry_if(),
            build_args: move |path: Option<&str>| adapter.arguments(self.args, path),
        }
    }

    pub fn outcome<'a, A: Adapter>(
        &self,
        adapter: A,
        result: &'a ExecutionResult,
    ) -> Outcome<A::Detail<'a>> {
        match result {
            ExecutionResult::Native(_) => Outcome::Native,
            ExecutionResult::SpawnError(message) => {
                adapter.spawn_error(self.program, message.clone())
            }
            ExecutionResult::Captured {
                output,
                args,
                report,
                reports,
            } => adapter.extract(Capture {
                out: output,
                args,
                report: report.as_deref(),
                reports,
            }),
        }
    }
}

/// A hook only probes. The CLI can build a plan and pass the typed result to rendering.
pub trait Handler {
    type Output;
    fn handle<A: Adapter>(&self, input: Invocation<'_>, adapter: A) -> Self::Output;
}

pub fn candidate<T>(value: Option<(T, bool)>) -> Outcome<T> {
    match value {
        Some((report, includes_stderr)) => Outcome::Candidate {
            report,
            includes_stderr,
        },
        None => Outcome::Native,
    }
}

pub fn stdout_candidate<T>(value: Option<T>) -> Outcome<T> {
    candidate(value.map(|report| (report, false)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy)]
    struct Borrowed;

    impl Adapter for Borrowed {
        type Detail<'a> = &'a str;

        fn recognize(_: Invocation<'_>) -> Option<Self> {
            Some(Self)
        }

        fn extract(self, capture: Capture<'_>) -> Outcome<Self::Detail<'_>> {
            Outcome::Report(capture.report.expect("only captured results get extracted"))
        }
    }

    fn input() -> Invocation<'static> {
        Invocation {
            id: "test",
            program: "test",
            args: &[],
            vars: &[],
            configs: &[],
        }
    }

    #[test]
    fn native_and_spawn_errors_bypass_extraction() {
        let input = input();
        assert!(matches!(
            input.outcome(Borrowed, &ExecutionResult::Native(23)),
            Outcome::Native
        ));
        let error = ExecutionResult::SpawnError("no executable".into());
        let Outcome::Check(check) = input.outcome(Borrowed, &error) else {
            panic!("expected a failed check")
        };
        assert_eq!(check.totals.errors, 1);
        assert_eq!(check.errors[0].msg, "no executable");
    }

    #[test]
    fn report_can_borrow_from_the_capture_without_reserialization() {
        let report = String::from("a complete private report");
        let original = report.as_ptr();
        let result = ExecutionResult::Captured {
            output: CapturedOutput {
                exit_code: 1,
                stdout: String::new(),
                stderr: String::new(),
                duration_s: 0.0,
            },
            args: vec![],
            report: Some(report),
            reports: vec![],
        };
        let Outcome::Report(data) = input().outcome(Borrowed, &result) else {
            panic!("missing report")
        };
        assert_eq!(data.as_ptr(), original);
        assert_eq!(data, "a complete private report");
    }
}
