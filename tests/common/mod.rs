use std::fs;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Keep the executable private to this process and forward the fake tool's exit status.
pub fn tool_stdout(cmd: &[&str], summary: &str, code: i32) -> Vec<u8> {
    tool_output(cmd, summary, code).stdout
}

pub fn tool_output(cmd: &[&str], summary: &str, code: i32) -> std::process::Output {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("shk-tool-{}-{id}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let (flags, cmd) = cmd.split_at(usize::from(cmd[0] == "--pretty"));
    let tool = dir.join(cmd[0]);
    fs::write(
        &tool,
        "#!/bin/sh\n[ -z \"$REPORT\" ] || printf '%s\\n' \"$REPORT\"\nexit \"$CODE\"\n",
    )
    .unwrap();
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o700)).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_shk"))
        .args(flags)
        .arg(&tool)
        .args(&cmd[1..])
        .env("REPORT", summary)
        .env("CODE", code.to_string())
        .output()
        .unwrap();
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    output
}
