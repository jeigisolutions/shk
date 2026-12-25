mod ansible;
mod cargo;
mod dispatch;
mod docker;
mod gh;
mod git;
mod go;
mod hook;
mod init;
mod js;
mod kubectl;
mod python;
mod schema;
mod terraform;
mod util;
mod xcode;

use std::env;
use std::process::{Command, ExitCode, Stdio};

use crate::util::unwrap_env_prefix;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn print_help() {
    let supported = dispatch::format_supported_tools();
    println!(
        "\
Shrink (shk) {VERSION} - semantic CLI output extractor for coding agents

USAGE:
  shk [--pretty] [env VAR=VAL ...] <command> [args...]
  shk init [--all] [--dry-run] [--uninstall]   (wire coding agent hooks)
  shk hook                                     (PreToolUse stdin/stdout JSON rewriter)

SUPPORTED (compact JSON, `OK` for clean checks, silent for clean ESLint, rustfmt and go build):
{supported}

  Works with `env VAR=VAL ...` prefixes and full paths (e.g. `/path/to/cargo`).

OTHER COMMANDS:
  Passed through transparently with original stdout/stderr and exit code."
    );
}

fn passthrough(program: &str, env_vars: &[(String, String)], args: &[String]) -> i32 {
    let mut cmd = Command::new(program);
    for (k, v) in env_vars {
        cmd.env(k, v);
    }
    match cmd
        .args(args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
    {
        Ok(status) => status.code().unwrap_or(1),
        Err(err) => {
            eprintln!("shk: failed to execute `{program}`: {err}");
            127
        }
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
        return ExitCode::from(init::run_init(&remaining[1..]).clamp(0, 255) as u8);
    }

    let (env_vars, cmd_tokens) = unwrap_env_prefix(remaining);
    let program = &cmd_tokens[0];
    let rest = &cmd_tokens[1..];

    let code = match dispatch::resolve(program, rest, &env_vars) {
        Some(cmd) => cmd.run(program, &env_vars, rest, pretty),
        None => passthrough(program, &env_vars, rest),
    };

    ExitCode::from(code.clamp(0, 255) as u8)
}
