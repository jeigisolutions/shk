pub(crate) mod command;

pub mod biome;
mod eslint;
pub use eslint::EslintReport;
pub mod node_test;
pub mod tsc;
pub use tsc::Report as TscReport;
pub mod vitest;

use std::env;

use crate::contracts::captured::CapturedOutput;
use crate::contracts::schema::{CheckReport, TestReport};
use crate::tools::js::node_test::parse_node_tap;
use crate::tools::js::vitest::parse_jest_vitest_json;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsMode {
    Tsc,
    Biome,
    Eslint,
    Vitest,
    Jest,
    NodeTest,
}

pub enum Report<'a> {
    Types(TscReport<'a>),
    Biome(serde_json::Value),
    Eslint(EslintReport),
    CleanLint,
    Check(CheckReport),
    Tests(TestReport),
    Unrecognized,
}

pub fn extract<'a>(captured: &'a CapturedOutput, mode: JsMode, report: Option<&str>) -> Report<'a> {
    let cwd = env::current_dir().ok();
    match mode {
        JsMode::Tsc => tsc::extract(captured).map_or(Report::Unrecognized, Report::Types),
        JsMode::Biome => match biome::extract(captured) {
            Some(data) if data == serde_json::json!({"status":"pass"}) => {
                Report::Check(CheckReport::pass_empty(captured.duration_s))
            }
            Some(data) => Report::Biome(data),
            None => Report::Unrecognized,
        },
        JsMode::Eslint => match eslint::extract(
            &captured.stdout,
            &captured.stderr,
            captured.exit_code,
            captured.duration_s,
            cwd.as_deref(),
        ) {
            eslint::Findings::Clean => Report::CleanLint,
            eslint::Findings::Diagnostics(data) => Report::Eslint(data),
            eslint::Findings::Failure(check) => Report::Check(check),
            eslint::Findings::Unrecognized => Report::Unrecognized,
        },
        JsMode::Vitest | JsMode::Jest => {
            let report = parse_jest_vitest_json(
                &captured.stdout,
                &captured.stderr,
                captured.exit_code,
                captured.duration_s,
                cwd.as_deref(),
                report,
            );
            Report::Tests(report)
        }
        JsMode::NodeTest => {
            let report = parse_node_tap(
                &captured.stdout,
                &captured.stderr,
                captured.exit_code,
                captured.duration_s,
            );
            Report::Tests(report)
        }
    }
}
