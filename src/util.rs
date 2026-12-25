use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Instant;

use serde::Serialize;

use crate::schema::{WarningGroup, emit_json as schema_emit_json, round_duration_s};

/// Maximum bytes captured per child output stream (`stdout` or `stderr`).
pub const MAX_CAPTURE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug)]
pub struct CapturedOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub duration_s: f64,
}

fn read_stream_bounded<R: Read>(mut reader: R, max_bytes: usize) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let n = reader
            .read(&mut chunk)
            .map_err(|err| format!("failed to read child output: {err}"))?;
        if n == 0 {
            return Ok(buf);
        }
        if buf.len().saturating_add(n) > max_bytes {
            return Err(format!("exceeded {max_bytes}-byte output capture limit"));
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

fn bytes_to_string_lossy_zero_copy(bytes: Vec<u8>) -> String {
    match String::from_utf8(bytes) {
        Ok(s) => s,
        Err(err) => String::from_utf8_lossy(err.as_bytes()).into_owned(),
    }
}

pub fn passthrough(program: &str, env_vars: &[(String, String)], args: &[String]) -> i32 {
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

pub fn spawn_captured(
    program: &str,
    env_vars: &[(String, String)],
    args: &[String],
) -> Result<CapturedOutput, String> {
    spawn_captured_with_limit(program, env_vars, args, MAX_CAPTURE_BYTES)
}

fn spawn_captured_with_limit(
    program: &str,
    env_vars: &[(String, String)],
    args: &[String],
    max_bytes: usize,
) -> Result<CapturedOutput, String> {
    let start = Instant::now();
    let mut cmd = Command::new(program);
    for (k, v) in env_vars {
        cmd.env(k, v);
    }
    let mut child = cmd
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("failed to execute `{program}`: {err}"))?;

    let child_stdout = child
        .stdout
        .take()
        .ok_or_else(|| format!("failed to capture stdout for `{program}`"))?;
    let child_stderr = child
        .stderr
        .take()
        .ok_or_else(|| format!("failed to capture stderr for `{program}`"))?;

    let (tx, rx) = mpsc::channel::<(bool, Result<Vec<u8>, String>)>();
    let tx_err = tx.clone();

    let out_handle = std::thread::spawn(move || {
        let _ = tx.send((true, read_stream_bounded(child_stdout, max_bytes)));
    });
    let err_handle = std::thread::spawn(move || {
        let _ = tx_err.send((false, read_stream_bounded(child_stderr, max_bytes)));
    });

    let mut stdout_bytes = None;
    let mut stderr_bytes = None;
    let mut stream_err = None;

    for _ in 0..2 {
        match rx.recv() {
            Ok((is_stdout, Ok(bytes))) => {
                if is_stdout {
                    stdout_bytes = Some(bytes);
                } else {
                    stderr_bytes = Some(bytes);
                }
            }
            Ok((_, Err(reason))) => {
                stream_err = Some(reason);
                let _ = child.kill();
                break;
            }
            Err(_) => {
                stream_err = Some("output reader terminated unexpectedly".to_string());
                let _ = child.kill();
                break;
            }
        }
    }

    let status = child
        .wait()
        .map_err(|err| format!("failed waiting for `{program}`: {err}"))?;
    let _ = out_handle.join();
    let _ = err_handle.join();

    if let Some(reason) = stream_err {
        return Err(format!("output from `{program}` {reason}"));
    }

    Ok(CapturedOutput {
        exit_code: status.code().unwrap_or(1),
        stdout: bytes_to_string_lossy_zero_copy(stdout_bytes.unwrap_or_default()),
        stderr: bytes_to_string_lossy_zero_copy(stderr_bytes.unwrap_or_default()),
        duration_s: round_duration_s(start.elapsed().as_secs_f64()),
    })
}

pub use crate::schema::emit_json;

pub fn spawn_or_emit_fail<R, F>(
    program: &str,
    env_vars: &[(String, String)],
    args: &[String],
    pretty: bool,
    make_fail: F,
) -> Result<CapturedOutput, i32>
where
    R: Serialize,
    F: FnOnce(String) -> R,
{
    spawn_captured(program, env_vars, args).map_err(|msg| {
        schema_emit_json(&make_fail(msg), pretty);
        127
    })
}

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

pub fn relativize(path: &str, cwd: Option<&Path>) -> String {
    if let Some(base) = cwd
        && let Ok(rel) = Path::new(path).strip_prefix(base)
        && let Some(s) = rel.to_str()
    {
        return s.to_string();
    }
    path.to_string()
}

/// Graceful degradation for unseen error formats: whenever `exit_code != 0` and
/// structured parsing extracts 0 errors/failures, surface full raw `stderr`/`stdout`
/// so an unrecognized upstream error never hides the root cause.
pub fn fallback_error_msg(stderr: &str, stdout: &str, default_msg: String) -> String {
    let err_t = stderr.trim();
    let out_t = stdout.trim();
    match (err_t.is_empty(), out_t.is_empty()) {
        (true, true) => default_msg,
        (false, true) => err_t.to_string(),
        (true, false) => out_t.to_string(),
        (false, false) => format!("{err_t}\n{out_t}"),
    }
}

pub fn group_warnings(
    items: Vec<(Option<String>, String, String, Option<u32>)>,
) -> Vec<WarningGroup> {
    group_diagnostics(items.into_iter().map(|(code, msg, file, line)| {
        let location = match line {
            Some(l) if !file.is_empty() => format!("{file}:{l}"),
            _ => file,
        };
        (code, msg, location)
    }))
}

pub fn group_diagnostics(
    items: impl IntoIterator<Item = (Option<String>, String, String)>,
) -> Vec<WarningGroup> {
    let mut by_key: HashMap<(Option<String>, String), (usize, Vec<String>)> = HashMap::new();
    for (code, msg, location) in items {
        let entry = by_key.entry((code, msg)).or_insert_with(|| (0, Vec::new()));
        entry.0 += 1;
        if !location.is_empty() {
            entry.1.push(location);
        }
    }

    let mut groups: Vec<WarningGroup> = by_key
        .into_iter()
        .map(|((code, msg), (count, mut locations))| {
            if locations.len() > 1 {
                let mut seen = HashSet::new();
                locations.retain(|loc| seen.insert(loc.clone()));
            }
            WarningGroup {
                code,
                msg,
                count,
                locations,
            }
        })
        .collect();
    groups.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.msg.cmp(&b.msg))
            .then_with(|| a.code.cmp(&b.code))
    });
    groups
}

pub fn parse_count_pairs(s: &str) -> Vec<(usize, &str)> {
    s.split(',')
        .filter_map(|part| {
            let mut tokens = part.split_whitespace();
            let n = tokens.next()?.parse::<usize>().ok()?;
            let label = tokens.next()?;
            Some((n, label))
        })
        .collect()
}

pub fn build_check_report(
    exit_code: i32,
    duration_s: f64,
    errors: Vec<crate::schema::Diagnostic>,
    warn_raw: Vec<(Option<String>, String, String, Option<u32>)>,
) -> crate::schema::CheckReport {
    let total_warnings = warn_raw.len();
    let warnings = group_warnings(warn_raw);
    let status = if exit_code == 0 && errors.is_empty() {
        crate::schema::Status::Pass
    } else {
        crate::schema::Status::Fail
    };
    crate::schema::CheckReport {
        status,
        phase: None,
        totals: crate::schema::CheckTotals {
            errors: errors.len(),
            warnings: total_warnings,
            duration_s,
        },
        errors,
        warnings,
    }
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
            "/Users/dev/.cargo/bin/cargo",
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
        assert_eq!(rest[0], "/Users/dev/.cargo/bin/cargo");
        assert_eq!(program_basename(&rest[0]), "cargo");
        assert_eq!(&rest[1..], &["check", "--offline"]);
    }

    #[test]
    fn fallback_preserves_multiline_unseen_error() {
        let stderr = (1..=15)
            .map(|i| format!("unseen error line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let detail = "界".repeat(16_001);
        let stderr = format!("{stderr}\n{detail}\nlast stderr detail");
        let msg = fallback_error_msg(&stderr, "stdout detail", "default".to_string());
        assert!(msg.contains("unseen error line 1"));
        assert!(msg.contains("unseen error line 15"));
        assert!(msg.contains(&detail));
        assert!(msg.contains("last stderr detail"));
        assert!(msg.contains("stdout detail"));
    }

    #[test]
    fn bounded_capture_rejects_oversized_stream() {
        let data = vec![b'a'; 1024];
        let err = read_stream_bounded(&data[..], 512).unwrap_err();
        assert!(err.contains("512-byte output capture limit"));

        let ok = read_stream_bounded(&data[..256], 512).unwrap();
        assert_eq!(ok.len(), 256);
    }

    #[cfg(unix)]
    #[test]
    fn spawn_captured_with_limit_terminates_oversized_child() {
        let args = str_vec(&["-c", "yes 0123456789abcdef"]);
        let err = spawn_captured_with_limit("/bin/sh", &[], &args, 1024).unwrap_err();
        assert!(err.contains("1024-byte output capture limit"));
    }
}
