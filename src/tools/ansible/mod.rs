pub(crate) mod command;

mod parser;
use crate::contracts::captured::CapturedOutput;
use crate::tools::ansible::parser::parse_ansible_json;
pub use parser::AnsibleReport;

pub fn extract(captured: &CapturedOutput) -> AnsibleReport {
    parse_ansible_json(
        &captured.stdout,
        &captured.stderr,
        captured.exit_code,
        captured.duration_s,
    )
}
