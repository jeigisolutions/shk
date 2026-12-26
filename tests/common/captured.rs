use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

pub fn prepared(
    tool: &str,
    args: &[&str],
    script: &str,
    stdout: &str,
    xml: &str,
    code: i32,
    setup: impl FnOnce(&std::path::Path),
) -> Output {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("shk junit {}-{id}", std::process::id()));
    fs::create_dir(&root).unwrap();
    setup(&root);
    let bin = root.join(tool);
    fs::write(&bin,format!("#!/bin/sh\nset -eu\necho once >> calls\n{script}\nprintf '%s' \"$NATIVE\"\nexit {code}\n")).unwrap();
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o700)).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_shk"))
        .current_dir(&root)
        .arg(bin)
        .args(args)
        .env_remove("ANSIBLE_STDOUT_CALLBACK")
        .env_remove("GOFLAGS")
        .env("TMPDIR", &root)
        .env("NATIVE", stdout)
        .env("XML", xml)
        .output()
        .unwrap();
    assert_eq!(fs::read_to_string(root.join("calls")).unwrap(), "once\n");
    assert_eq!(out.status.code(), Some(code), "{out:?}");
    assert!(fs::read_dir(&root).unwrap().all(|e| {
        !e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("shk-report-")
    }));
    fs::remove_dir_all(root).unwrap();
    out
}
