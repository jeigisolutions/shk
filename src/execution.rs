use crate::report::worthwhile;
use crate::util::{CapturedOutput, spawn_captured};
use serde_json::Value;

/// Run once and retain the original streams unless the complete result saves at least 20%.
pub(crate) fn execute(
    program: &str,
    vars: &[(String, String)],
    args: &[String],
    pretty: bool,
    extract: impl FnOnce(&CapturedOutput) -> Option<(Value, bool)>,
) -> i32 {
    let out = match spawn_captured(program, vars, args) {
        Ok(out) => out,
        Err(err) => {
            eprintln!("shk: {err}");
            return 127;
        }
    };
    if let Some((value, consumes_stderr)) = extract(&out) {
        let text = crate::schema::to_json(&value, pretty);
        let err = if consumes_stderr { "" } else { &out.stderr };
        if worthwhile(
            out.stdout.len() + out.stderr.len(),
            text.len() + 1 + err.len(),
        ) {
            println!("{text}");
            eprint!("{err}");
            return out.exit_code;
        }
    }
    print!("{}", out.stdout);
    eprint!("{}", out.stderr);
    out.exit_code
}
