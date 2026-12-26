pub(crate) mod command;

pub mod parser;

use crate::extraction::diagnostics::unparsed_diagnostic;
use serde::Serialize;

use crate::contracts::captured::CapturedOutput;
use crate::tools::gh::parser::{parse_pr_checks, parse_run_view};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GhMode {
    PrChecks,
    RunView,
}

impl GhMode {
    pub fn json_fields(self) -> &'static str {
        match self {
            Self::PrChecks => "name,state,bucket,workflow",
            Self::RunView => "databaseId,displayTitle,workflowName,status,conclusion,jobs",
        }
    }
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum Report {
    Checks(parser::ChecksSummary),
    Run(parser::RunViewReport),
}

pub fn extract(out: &CapturedOutput, mode: GhMode) -> Result<Report, String> {
    // Pending or failing checks can produce valid JSON with exit 8 or 1.
    match mode {
        GhMode::PrChecks => parse_pr_checks(&out.stdout).map(Report::Checks),
        GhMode::RunView => parse_run_view(&out.stdout).map(Report::Run),
    }
    .map_err(|error| {
        if out.exit_code == 0 {
            error
        } else {
            unparsed_diagnostic(
                &out.stderr,
                &out.stdout,
                format!("gh exited with code {}", out.exit_code),
            )
        }
    })
}
