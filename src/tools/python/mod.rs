pub(crate) mod command;

pub mod pylint;
pub mod pyright;
pub mod pytest;
mod ruff;
pub use ruff::RuffTable;

use std::env;

use crate::contracts::captured::CapturedOutput;
use crate::contracts::schema::CheckOutcome;
use crate::tools::python::pyright::parse_pyright_json;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PythonCheckMode {
    RuffCheck,
    Pyright,
}

pub fn extract(captured: &CapturedOutput, mode: PythonCheckMode) -> CheckOutcome<RuffTable> {
    let cwd = env::current_dir().ok();
    match mode {
        PythonCheckMode::RuffCheck => ruff::extract(captured, cwd.as_deref()),
        PythonCheckMode::Pyright => CheckOutcome::Check(parse_pyright_json(
            &captured.stdout,
            &captured.stderr,
            captured.exit_code,
            captured.duration_s,
            cwd.as_deref(),
        )),
    }
}
