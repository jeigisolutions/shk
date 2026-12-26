use crate::commands::adapter::{Adapter, Capture, Invocation, stdout_candidate};
use crate::commands::arguments::insert_flags_at;
use crate::contracts::captured::{Prerequisite, ReportSource};
use crate::contracts::schema::Outcome;
use crate::tools::cmake::{build, ctest};
use serde_json::Value;

#[derive(Clone, Copy)]
pub(crate) struct Build;

impl Adapter for Build {
    type Detail<'a> = Value;

    fn recognize(input: Invocation<'_>) -> Option<Self> {
        build::supported(input.args).then_some(Self)
    }

    fn prerequisite(self, args: &[String]) -> Prerequisite {
        build::prerequisite(args)
    }

    fn extract(self, capture: Capture<'_>) -> Outcome<Self::Detail<'_>> {
        stdout_candidate(build::extract(capture.out))
    }

    fn spawn_error<'a>(self, _program: &str, msg: String) -> Outcome<Self::Detail<'a>> {
        Outcome::SpawnError(msg)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Ctest;

impl Adapter for Ctest {
    type Detail<'a> = Value;

    fn recognize(input: Invocation<'_>) -> Option<Self> {
        ctest::supported(input.args).then_some(Self)
    }

    fn report_source(self) -> ReportSource {
        ReportSource::Private("junit.xml")
    }

    fn arguments(self, args: &[String], path: Option<&str>) -> Option<Vec<String>> {
        Some(insert_flags_at(
            args,
            args.len(),
            &["--output-junit", path?],
        ))
    }

    fn extract(self, capture: Capture<'_>) -> Outcome<Self::Detail<'_>> {
        stdout_candidate(
            capture
                .report
                .and_then(|xml| ctest::extract(xml, capture.out)),
        )
    }

    fn spawn_error<'a>(self, _program: &str, msg: String) -> Outcome<Self::Detail<'a>> {
        Outcome::SpawnError(msg)
    }
}
