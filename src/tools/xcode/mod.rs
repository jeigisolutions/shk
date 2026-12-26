pub(crate) mod command;

mod parser;
pub use parser::XcodeOutcome;

use std::env;

use crate::contracts::captured::CapturedOutput;
use crate::tools::xcode::parser::{parse_xcode_build, parse_xcode_test};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XcodeMode {
    Build,
    Test,
}

pub fn extract(captured: &CapturedOutput, mode: XcodeMode) -> XcodeOutcome {
    let cwd = env::current_dir().ok();
    match mode {
        XcodeMode::Build => {
            let report = parse_xcode_build(
                &captured.stdout,
                &captured.stderr,
                captured.exit_code,
                captured.duration_s,
                cwd.as_deref(),
            );
            XcodeOutcome::Build(report)
        }
        XcodeMode::Test => parse_xcode_test(
            &captured.stdout,
            &captured.stderr,
            captured.exit_code,
            captured.duration_s,
            cwd.as_deref(),
        ),
    }
}
