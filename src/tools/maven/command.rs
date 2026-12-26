use crate::commands::adapter::{Adapter, Capture, Invocation, stdout_candidate};
use crate::contracts::captured::ReportSource;
use crate::contracts::schema::Outcome;
use crate::tools::maven;

#[derive(Clone, Copy)]
pub(crate) struct Maven;

impl Adapter for Maven {
    type Detail<'a> = serde_json::Value;

    fn recognize(input: Invocation<'_>) -> Option<Self> {
        maven::supported(input.args).then_some(Self)
    }

    fn report_source(self) -> ReportSource {
        ReportSource::Directory(maven::REPORT_DIR)
    }

    fn extract(self, capture: Capture<'_>) -> Outcome<Self::Detail<'_>> {
        stdout_candidate(maven::extract(capture.reports, capture.out))
    }

    fn spawn_error<'a>(self, _program: &str, msg: String) -> Outcome<Self::Detail<'a>> {
        Outcome::SpawnError(msg)
    }
}
