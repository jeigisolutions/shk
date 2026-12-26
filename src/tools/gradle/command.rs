use crate::commands::adapter::{Adapter, Capture, Invocation, candidate};
use crate::contracts::captured::ReportSource;
use crate::contracts::schema::Outcome;
use crate::tools::gradle;

#[derive(Clone, Copy)]
pub(crate) struct Gradle;

impl Adapter for Gradle {
    type Detail<'a> = serde_json::Value;

    fn recognize(input: Invocation<'_>) -> Option<Self> {
        gradle::supported(input.args).then_some(Self)
    }

    fn report_source(self) -> ReportSource {
        ReportSource::Directory(gradle::REPORT_DIR)
    }

    fn extract(self, capture: Capture<'_>) -> Outcome<Self::Detail<'_>> {
        candidate(gradle::extract(capture.reports, capture.out))
    }

    fn spawn_error<'a>(self, _program: &str, msg: String) -> Outcome<Self::Detail<'a>> {
        Outcome::SpawnError(msg)
    }
}
