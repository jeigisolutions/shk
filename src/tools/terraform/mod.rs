pub(crate) mod command;

mod parse;
pub use parse::TerraformReport;

use std::env;

use crate::contracts::captured::CapturedOutput;
use crate::contracts::schema::CheckReport;
use crate::tools::terraform::parse::{parse_stream_json, parse_validate_json};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerraformMode {
    Validate,
    Plan,
    Apply,
}

pub enum Report {
    Validate(CheckReport),
    Changes(TerraformReport),
}

pub fn extract(captured: &CapturedOutput, mode: TerraformMode, detailed_exitcode: bool) -> Report {
    let cwd = env::current_dir().ok();
    match mode {
        TerraformMode::Validate => {
            let report = parse_validate_json(
                &captured.stdout,
                &captured.stderr,
                captured.exit_code,
                captured.duration_s,
                cwd.as_deref(),
            );
            Report::Validate(report)
        }
        TerraformMode::Plan | TerraformMode::Apply => {
            let report = parse_stream_json(
                &captured.stdout,
                &captured.stderr,
                captured.exit_code,
                captured.duration_s,
                mode == TerraformMode::Apply,
                detailed_exitcode,
                cwd.as_deref(),
            );
            Report::Changes(report)
        }
    }
}
