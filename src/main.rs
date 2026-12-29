mod cli;
mod commands;
mod contracts;
mod extraction;
mod runtime;
mod tools;

use crate::cli::{dispatch, hook, init, rendering};
use crate::commands::adapter::{Adapter, Handler, Invocation};
use crate::commands::arguments::unwrap_env_prefix;
use crate::runtime::execution;
use crate::runtime::process::passthrough;
use std::env;
use std::process::ExitCode;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn print_help() {
    let supported = dispatch::format_supported_tools();
    println!(
        "\
Shrink (shk) {VERSION} - semantic CLI output extractor for coding agents

USAGE:
  shk [--pretty] [env VAR=VAL ...] <command> [args...]
  shk init [--all] [--dry-run] [--uninstall]   (wire coding agent hooks)
  shk update [--check] [--version <vX.Y.Z>]    (self-update binary & agent setup)
  shk hook                                     (PreToolUse stdin/stdout JSON rewriter)

SUPPORTED (compact JSON, `OK` for clean checks, silent for clean ESLint, rustfmt and go build):
{supported}

  Works with `env VAR=VAL ...` prefixes and full paths (e.g. `/path/to/cargo`).

OTHER COMMANDS:
  Passed through transparently with original stdout/stderr and exit code."
    );
}

struct Run {
    pretty: bool,
}

impl Handler for Run {
    type Output = i32;

    fn handle<A: Adapter>(&self, input: Invocation<'_>, adapter: A) -> i32 {
        let result = execution::run(input.plan(adapter));
        let outcome = input.outcome(adapter, &result);
        rendering::render(&result, outcome, self.pretty)
    }
}

fn main() -> ExitCode {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    let mut pretty = false;
    let mut idx = 0;

    while idx < raw_args.len() {
        match raw_args[idx].as_str() {
            "--pretty" => {
                pretty = true;
                idx += 1;
            }
            "-h" | "--help" => {
                print_help();
                return ExitCode::SUCCESS;
            }
            "-V" | "--version" => {
                println!("shk {VERSION}");
                return ExitCode::SUCCESS;
            }
            "--" => {
                idx += 1;
                break;
            }
            _ => break,
        }
    }

    let remaining = &raw_args[idx..];
    if remaining.is_empty() {
        print_help();
        return ExitCode::from(2);
    }

    if remaining.len() == 1 && remaining[0] == "hook" {
        return ExitCode::from(hook::run_hook().clamp(0, 255) as u8);
    }

    if remaining[0] == "init" {
        return ExitCode::from(
            init::run_init(&remaining[1..], init::patchers::apply).clamp(0, 255) as u8,
        );
    }

    if remaining[0] == "update" {
        return ExitCode::from(
            init::run_update(
                &remaining[1..],
                init::patchers::inspect_instructions,
                init::patchers::resolve_latest_tag,
                init::patchers::install_release,
            )
            .clamp(0, 255) as u8,
        );
    }

    let (env_vars, cmd_tokens) = unwrap_env_prefix(remaining);
    let program = &cmd_tokens[0];
    let rest = &cmd_tokens[1..];

    let code = dispatch::resolve(program, rest, &env_vars, &Run { pretty })
        .unwrap_or_else(|| passthrough(program, &env_vars, rest));

    ExitCode::from(code.clamp(0, 255) as u8)
}
