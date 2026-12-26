use crate::commands::adapter::{Adapter, Capture, Invocation, candidate};
use crate::contracts::schema::Outcome;
use crate::tools::npm;

#[derive(Clone, Copy)]
pub(crate) struct Npm;

impl Adapter for Npm {
    type Detail<'a> = serde_json::Value;

    fn recognize(input: Invocation<'_>) -> Option<Self> {
        npm::supported(input.args).then_some(Self)
    }

    fn extract(self, capture: Capture<'_>) -> Outcome<Self::Detail<'_>> {
        candidate(npm::extract(capture.out))
    }

    fn spawn_error<'a>(self, _program: &str, msg: String) -> Outcome<Self::Detail<'a>> {
        Outcome::SpawnError(msg)
    }
}
