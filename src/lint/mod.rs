//! Request native text and a private JSON report in the same process.
//! The text remains authoritative if a diagnostic cannot be accounted for.
mod golangci;
mod groups;
mod pylint;
mod sidecar;
use sidecar::{ReportFile, configured_output};

use crate::schema::to_json;
use crate::util::{insert_flags_at, spawn_captured};

pub enum Linter {
    Golangci,
    Pylint(usize),
}

impl Linter {
    pub fn golangci(args: &[String]) -> Option<Self> {
        golangci::supported(args).then_some(Self::Golangci)
    }

    pub fn pylint(program: &str, args: &[String]) -> Option<Self> {
        pylint::detect(program, args).map(Self::Pylint)
    }

    fn args(&self, args: &[String], file: &ReportFile) -> Option<Vec<String>> {
        let path = file.0.to_str()?;
        if !file.0.is_absolute() || path.contains(',') {
            return None;
        }
        Some(match self {
            Self::Pylint(start) => insert_flags_at(
                args,
                *start,
                &[&format!("--output-format=text,json2:{path}")],
            ),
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
        configs: &[String],
    ) -> i32 {
        let configured = match self {
            Self::Pylint(_) => sidecar::has_pylint_config(configs, vars),
            Self::Golangci => {
                !args.iter().any(|a| a == "--no-config")
                    && configured_output(configs, "output", vars)
            }
        };
        if configured {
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
        if matches!(self, Self::Golangci)
            && captured.stdout.is_empty()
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
                Self::Pylint(_) => pylint::grouped(native, &data),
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
