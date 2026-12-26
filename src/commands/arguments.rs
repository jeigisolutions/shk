//! Recognize programs, environment prefixes and runner boundaries in the original argv.

use std::path::Path;

pub fn insert_flags_at(args: &[String], insert_idx: usize, flags: &[&str]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len() + flags.len());
    out.extend_from_slice(&args[..insert_idx]);
    out.extend(flags.iter().map(|f| (*f).to_string()));
    out.extend_from_slice(&args[insert_idx..]);
    out
}

pub fn has_help_flag(args: &[String]) -> bool {
    args.iter()
        .any(|a| matches!(a.as_str(), "-h" | "-help" | "--help"))
}

pub fn has_help_or_version(args: &[String]) -> bool {
    args.iter().any(|a| {
        matches!(
            a.as_str(),
            "-h" | "-help" | "--help" | "-V" | "-version" | "--version"
        )
    })
}

/// Skips leading flags (and the following value token for any flag listed in `value_flags`)
/// and returns the index of the first positional subcommand token.
pub fn skip_leading_flags(args: &[String], value_flags: &[&str]) -> usize {
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if value_flags.contains(&a) {
            i += 2;
        } else if a.starts_with('-') {
            i += 1;
        } else {
            break;
        }
    }
    i
}

/// Locate the executable inside a supported Python runner. Indices always
/// refer to the original argv so the caller can forward every runner option.
pub fn unwrap_python_runner<'a>(
    program: &'a str,
    args: &'a [String],
    tools: &[&str],
) -> Option<(&'a str, usize)> {
    let base = program_basename(program);
    let runner = match base {
        "uv" => {
            let sub = runner_flags(
                args,
                0,
                &["--directory", "--project", "--config-file", "--cache-dir"],
            )?;
            if args.get(sub)? != "run" {
                return None;
            }
            Some(runner_flags(
                args,
                sub + 1,
                &[
                    "--python",
                    "-p",
                    "--with",
                    "-w",
                    "--with-requirements",
                    "--with-editable",
                    "--directory",
                    "--project",
                    "--package",
                    "--group",
                    "--no-group",
                    "--only-group",
                    "--extra",
                    "--no-extra",
                    "--env-file",
                    "--config-file",
                    "--index",
                    "--default-index",
                    "--index-url",
                    "--extra-index-url",
                    "--cache-dir",
                ],
            )?)
        }
        "poetry" | "pipenv" if args.first()? == "run" => Some(1),
        "uvx" => Some(runner_flags(
            args,
            0,
            &["--from", "--with", "--python", "-p"],
        )?),
        _ => None,
    };
    let (target, mut i) = match runner {
        None => (base, 0),
        Some(i) => (program_basename(args.get(i)?), i + 1),
    };
    if tools.contains(&target) {
        return Some((target, i));
    }
    if !is_python_bin(target) {
        return None;
    }
    loop {
        match args.get(i)?.as_str() {
            "-m" => {
                let module = args.get(i + 1)?.as_str();
                return tools.contains(&module).then_some((module, i + 2));
            }
            "-X" | "-W" | "--check-hash-based-pycs" => i += 2,
            "-B" | "-E" | "-I" | "-O" | "-OO" | "-s" | "-S" | "-u" | "-q" | "-P" => i += 1,
            arg if arg.starts_with("-X") || arg.starts_with("-W") => i += 1,
            _ => return None,
        }
    }
}

/// Stop at the command boundary. Never search arbitrary script bodies or
/// option values for a recognizable tool name.
pub fn runner_flags(args: &[String], mut i: usize, takes_value: &[&str]) -> Option<usize> {
    while let Some(arg) = args.get(i) {
        match arg.as_str() {
            "--" => return Some(i + 1),
            flag if takes_value.contains(&flag) => i += 2,
            "-h" | "--help" | "--version" | "-c" | "--call" | "--script" | "--module" | "-m"
            | "--show" | "--show-sdk-path" => return None,
            flag if flag.starts_with("--call=")
                || flag.starts_with("--script=")
                || flag.starts_with("--module=") =>
            {
                return None;
            }
            flag if flag.starts_with('-') => i += 1,
            _ => break,
        }
    }
    (i < args.len()).then_some(i)
}

/// Resolve the tool after the package manager without altering its argv.
pub fn unwrap_js_runner<'a>(
    program: &'a str,
    args: &'a [String],
    tools: &[&str],
) -> Option<(&'a str, usize)> {
    let base = program_basename(program);
    if tools.contains(&base) {
        return Some((base, 0));
    }
    let i = match base {
        "npx" | "bunx" => runner_flags(args, 0, &["-p", "--package", "--cache", "--registry"])?,
        "npm" => {
            let sub = runner_flags(args, 0, &["--workspace", "-w", "--prefix"])?;
            if !matches!(args.get(sub)?.as_str(), "exec" | "x") {
                return None;
            }
            // Without --, npm may consume the injected reporter flags itself.
            let i = runner_flags(args, sub + 1, &["--package", "-p", "--workspace", "-w"])?;
            if args.get(i - 1)? != "--" {
                return None;
            }
            i
        }
        "pnpm" | "yarn" => {
            let sub = runner_flags(
                args,
                0,
                &[
                    "--filter",
                    "-F",
                    "--dir",
                    "-C",
                    "--cwd",
                    "--workspace-root-dir",
                ],
            )?;
            match (base, args.get(sub)?.as_str()) {
                ("pnpm", "exec" | "dlx") => runner_flags(args, sub + 1, &["--package"])?,
                ("yarn", "run") => sub + 1,
                _ => sub,
            }
        }
        _ => return None,
    };
    let target = program_basename(args.get(i)?);
    let name = match target.split_once('@') {
        Some((tool, version)) if !version.is_empty() && !tool.is_empty() => tool,
        _ => target,
    };
    tools.contains(&name).then_some((name, i + 1))
}

pub fn is_python_bin(base: &str) -> bool {
    base == "python"
        || base == "python3"
        || base
            .strip_prefix("python3.")
            .is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit()))
}

pub fn is_assignment(word: &str) -> bool {
    let Some((key, _)) = word.split_once('=') else {
        return false;
    };
    !key.is_empty()
        && !key.as_bytes()[0].is_ascii_digit()
        && key.bytes().all(|c| c == b'_' || c.is_ascii_alphanumeric())
}

/// Leave env options with side effects (e.g. -i, -C, -u) to the real executable.
pub fn unwrap_env_prefix(tokens: &[String]) -> (Vec<(String, String)>, &[String]) {
    let mut vars = Vec::new();
    let mut rest = tokens;
    let mut seen_env = false;
    while let Some((word, tail)) = rest.split_first() {
        if !seen_env && program_basename(word) == "env" {
            seen_env = true;
            rest = if tail.first().is_some_and(|s| s == "--") {
                &tail[1..]
            } else {
                tail
            };
        } else if is_assignment(word) {
            let (key, value) = word.split_once('=').unwrap();
            vars.push((key.to_owned(), value.to_owned()));
            rest = tail;
        } else {
            break;
        }
    }
    if rest.is_empty() || rest[0].starts_with('-') {
        return (Vec::new(), tokens);
    }
    (vars, rest)
}

pub fn program_basename(program: &str) -> &str {
    Path::new(program)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(program)
}

#[cfg(test)]
pub fn str_vec(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unwraps_env_vars_and_full_cargo_path() {
        let tokens = str_vec(&[
            "env",
            "CARGO_TARGET_DIR=/tmp/t",
            "RUST_LOG=info",
            "/opt/bin/cargo",
            "check",
            "--offline",
        ]);
        let (envs, rest) = unwrap_env_prefix(&tokens);
        assert_eq!(
            envs,
            vec![
                ("CARGO_TARGET_DIR".to_string(), "/tmp/t".to_string()),
                ("RUST_LOG".to_string(), "info".to_string()),
            ]
        );
        assert_eq!(rest[0], "/opt/bin/cargo");
        assert_eq!(program_basename(&rest[0]), "cargo");
        assert_eq!(&rest[1..], &["check", "--offline"]);
    }

    #[test]
    fn runner_insertion_preserves_options_and_separator() {
        let args = str_vec(&[
            "--workspace",
            "tools",
            "exec",
            "--",
            "vitest@3",
            "run",
            "a b",
        ]);
        let (tool, index) = unwrap_js_runner("npm", &args, &["vitest"]).unwrap();
        assert_eq!((tool, index), ("vitest", 5));
        assert_eq!(
            insert_flags_at(&args, index, &["--reporter=json"]),
            [
                "--workspace",
                "tools",
                "exec",
                "--",
                "vitest@3",
                "--reporter=json",
                "run",
                "a b"
            ]
        );
        let ambiguous = str_vec(&["exec", "vitest", "run"]);
        assert!(unwrap_js_runner("npm", &ambiguous, &["vitest"]).is_none());
    }

    #[test]
    fn distinguishes_python_runner_values_from_the_executable() {
        let args = str_vec(&[
            "run",
            "--with",
            "ruff",
            "python3.13",
            "-W",
            "error",
            "-m",
            "pytest",
            "-q",
        ]);
        assert_eq!(
            unwrap_python_runner("uv", &args, &["ruff", "pytest"]),
            Some(("pytest", 8))
        );
        let script = str_vec(&["-c", "pytest"]);
        assert_eq!(unwrap_python_runner("python", &script, &["pytest"]), None);
    }

    #[test]
    fn env_prefix_preserves_values_and_defers_env_options() {
        let cmd = str_vec(&["env", "--", "FLAGS=a b=c", "EMPTY=", "go", "test"]);
        let (vars, rest) = unwrap_env_prefix(&cmd);
        assert_eq!(
            vars,
            [
                ("FLAGS".into(), "a b=c".into()),
                ("EMPTY".into(), String::new())
            ]
        );
        assert_eq!(rest, ["go", "test"]);
        for words in [&["env", "-i", "go"][..], &["env", "X=y"]] {
            let cmd = str_vec(words);
            assert_eq!(unwrap_env_prefix(&cmd), (vec![], cmd.as_slice()));
        }
    }
}
