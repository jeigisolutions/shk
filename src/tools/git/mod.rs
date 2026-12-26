pub(crate) mod command;

pub mod log;
pub mod merge;
pub mod status;

use crate::extraction::diagnostics::unparsed_diagnostic;
use serde::Serialize;

use crate::contracts::captured::CapturedOutput;
use crate::tools::git::log::parse_log_output;
use crate::tools::git::merge::parse_merge_output;
use crate::tools::git::status::parse_porcelain_v2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitMode {
    Status,
    Log,
    Merge,
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum Report {
    Merge(merge::GitMergeReport),
    Status(status::GitStatusReport),
    Log(log::GitLogReport),
}

pub fn extract(out: &CapturedOutput, mode: GitMode) -> Result<Report, String> {
    match mode {
        GitMode::Merge => Ok(Report::Merge(parse_merge_output(
            &out.stdout,
            &out.stderr,
            out.exit_code,
        ))),
        _ if out.exit_code != 0 => Err(unparsed_diagnostic(
            &out.stderr,
            &out.stdout,
            format!("git exited with code {}", out.exit_code),
        )),
        GitMode::Status => Ok(Report::Status(parse_porcelain_v2(&out.stdout))),
        GitMode::Log => Ok(Report::Log(parse_log_output(&out.stdout))),
    }
}
