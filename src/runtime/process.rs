//! Forward a child process or capture both output streams with independent limits.

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Instant;

use crate::contracts::captured::{CapturedOutput, MAX_CAPTURE_BYTES};
use crate::contracts::schema::round_duration_s;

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

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use crate::commands::arguments::str_vec;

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

    #[cfg(unix)]
    #[test]
    fn bounded_capture_keeps_streams_separate_and_forwards_the_child_status() {
        let args = str_vec(&[
            "-c",
            r#"printf '%s' "$SHK_TEST"; printf '%s' "warn" >&2; exit 23"#,
        ]);
        let env = [("SHK_TEST".into(), "a =b".into())];
        let result = spawn_captured_with_limit("/bin/sh", &env, &args, 4).unwrap();
        assert_eq!(result.stdout, "a =b");
        assert_eq!(result.stderr, "warn");
        assert_eq!(result.exit_code, 23);
    }

    #[test]
    fn bounded_reader_enforces_the_limit_across_chunks() {
        let input = vec![b'x'; 8193];
        assert_eq!(read_stream_bounded(&input[..], 8193).unwrap(), input);
        assert!(read_stream_bounded(&input[..], 8192).is_err());
    }
}
