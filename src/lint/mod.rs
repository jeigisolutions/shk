//! Request native text and a private JSON report in the same process.
//! The text remains authoritative if a diagnostic cannot be accounted for.
mod golangci;
mod groups;
mod sidecar;
use sidecar::{ReportFile, configured_output};

use crate::schema::to_json;
use crate::util::{insert_flags_at, spawn_captured};
pub enum Linter {
    Golangci,
}

impl Linter {
    pub fn golangci(args: &[String]) -> Option<Self> {
        golangci::supported(args).then_some(Self::Golangci)
    }

    fn args(&self, args: &[String], file: &ReportFile) -> Option<Vec<String>> {
        let path = file.0.to_str()?;
        if !file.0.is_absolute() || path.contains(',') {
            return None;
        }
        Some(match self {
            Self::Golangci => insert_flags_at(
                args,
                1,
                &[
                    "--output.text.path=stdout",
                    &format!("--output.json.path={path}"),
                ],
            ),
        })
    }

    pub fn run(
        self,
        program: &str,
        vars: &[(String, String)],
        args: &[String],
        pretty: bool,
    ) -> i32 {
        if !args.iter().any(|a| a == "--no-config")
            && configured_output(
                &[
                    ".golangci.yml",
                    ".golangci.yaml",
                    ".golangci.toml",
                    ".golangci.json",
                ],
                "output",
                vars,
            )
        {
            return crate::util::passthrough(program, vars, args);
        }
        let Some(file) = ReportFile::new() else {
            return crate::util::passthrough(program, vars, args);
        };
        let Some(dual) = self.args(args, &file) else {
            return crate::util::passthrough(program, vars, args);
        };
        let captured = match spawn_captured(program, vars, &dual) {
            Ok(out) => out,
            Err(err) => {
                eprintln!("shk: {err}");
                return 127;
            }
        };
        // v1 rejects v2 reporter flags before it runs a single check.
        if captured.stdout.is_empty()
            && captured.stderr.lines().any(|line| {
                matches!(
                    line,
                    "Error: unknown flag: --output.text.path"
                        | "Error: unknown flag: --output.json.path"
                )
            })
        {
            return crate::util::passthrough(program, vars, args);
        }
        let native = &captured.stdout;
        let mut rendered = None;
        if captured.exit_code != 0
            && captured.stderr.is_empty()
            && !native.contains(['\x1b', '\u{fffd}'])
            && let Some(data) = file.read()
        {
            let grouped = match self {
                Self::Golangci => golangci::grouped(native, &data),
            };
            rendered = grouped.map(|value| to_json(&value, pretty));
        }
        if let Some(text) = rendered.filter(|s| worthwhile(native.len(), s.len() + 1)) {
            println!("{text}");
        } else {
            print!("{native}");
        }
        eprint!("{}", captured.stderr);
        captured.exit_code
    }
}

// Measure exactly what will be written, including the final newline and pretty printing.
fn worthwhile(native: usize, grouped: usize) -> bool {
    native > 0 && grouped <= native - native.div_ceil(5)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn savings_include_the_newline_and_round_up() {
        assert!(worthwhile(100, 80));
        assert!(!worthwhile(100, 81));
        assert!(!worthwhile(101, 81));
        assert!(!worthwhile(0, 0));
    }
}
